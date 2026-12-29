import { byteLength } from "../chat/text";
import { displayLabels } from "../labels";
import {
  flag,
  invalid,
  list,
  record,
  request,
  RequestError,
  text,
  type Json,
} from "../connection/http";
import { isBotImportPath } from "./botImport";
import { hermesJournalProblem, INVALID_HERMES_DATABASE } from "./hermesHistory";
import { isMausBot, isMausPath, MAUS_ROOT, mausLabel } from "./openMausBot";

const MIB = 1024 * 1024;
const REQUEST_MS = 185_000;

export function nodeImportProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 409:
        return hermesJournalProblem("node");
      case 410:
        return "The Hermes preview expired. Choose Load from node again.";
      case 413:
        return "Choose a smaller export or turn off chat history. Limits: 4,096 files, 128 MiB total, 10 MiB per file except state.db. For state.db over 64 MiB and up to 8 GiB, update and restart the node.";
      case 422:
        return INVALID_HERMES_DATABASE;
      case 403:
        return "Check Files access or copy the export to a visible folder in the node user’s home folder.";
      case 503:
        return "The node could not load this bot. Check that it’s connected, update and restart the node, or try again without chat history.";
    }
  }
  return "Could not read the node files. Check the connection and try again.";
}

const EXCLUDED =
  /^(?:auth|backup|backups|config|credentials|profiles|secrets)$/iu;
// Windows reserves these names even before a file extension.
const DEVICE =
  /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³])\s*(?:\.|$)/iu;

// These exact home folders are valid selections, never path components
// within another export or a file path in a manifest.
function hiddenBotName(folder: string): string | null {
  if (folder === ".hermes") return "Hermes Agent";
  if (folder === ".openclaw") return "OpenClaw";
  if (folder === ".openmanus") return "OpenManus (hidden install)";
  return null;
}

function botName(folder: string): string {
  return (
    hiddenBotName(folder) ??
    (folder.slice(folder.lastIndexOf("/") + 1) || "Home folder")
  );
}

export function validPath(path: string, prefixBytes = 0, prefixDepth = 0) {
  if (
    path.length + prefixBytes > 1024 ||
    byteLength(path) + prefixBytes > 1024 ||
    /[\\:*?"<>|\p{Cc}\p{Cs}]/u.test(path)
  )
    return false;
  const parts = path.split("/");
  return (
    parts.length + prefixDepth <= 32 &&
    parts.every(
      (part) =>
        part !== "" &&
        byteLength(part) <= 255 &&
        !/[. ]$/u.test(part) &&
        !EXCLUDED.test(part) &&
        !DEVICE.test(part) &&
        !part.startsWith("."),
    )
  );
}

function validFolder(folder: string): boolean {
  return (
    folder === "" ||
    hiddenBotName(folder) !== null ||
    isMausBot(folder) ||
    validPath(folder)
  );
}

export interface NodeBot {
  /** Its import folder. */
  readonly id: string;
  readonly label: string;
}

/** A discovery reply names bots only and is never a file manifest. */
export async function discoverNodeBots(
  key: string,
  node: number,
  signal: AbortSignal,
) {
  const result = record(
    await request(
      "POST",
      `/api/nodes/${String(node)}/bot-import`,
      key,
      { discover: true },
      128 * 1024,
      35_000,
      signal,
    ),
  );
  const entries = result["folders"];
  const named = result["names"];
  if (
    entries === undefined ||
    Object.keys(result).length !== (named === undefined ? 2 : 3)
  )
    throw invalid();
  const truncated = flag(result["truncated"]);
  // Only OpenMausBot bots have names here: their folders end in an ID.
  const names = named === undefined ? {} : record(named);
  let unnamed = Object.keys(names).length;
  const seen = new Set<string>();
  const bots = list(entries, 128).map((entry): NodeBot => {
    const id = text(entry);
    if (
      seen.has(id) ||
      !validFolder(id) ||
      id.indexOf("/") !== id.lastIndexOf("/")
    )
      throw invalid();
    seen.add(id);
    if (!isMausBot(id)) return { id, label: botName(id) };
    const label = mausLabel(names[id]);
    if (label === null) throw invalid();
    unnamed--;
    return { id, label };
  });
  if (unnamed !== 0) throw invalid();
  const labels = displayLabels(bots, (bot) => bot.label);
  return {
    bots: bots.map(({ id, label }) => ({ id, label: labels.get(id) ?? label })),
    truncated,
  };
}

/** Validate the complete plan before asking for any file, even its first one. */
function manifest(reply: Json, folder: string, history: boolean) {
  const entries = record(reply)["files"];
  if (entries === undefined) throw invalid();
  const paths = new Set<string>();
  // Count the validated folder and separator toward the full path limits.
  const prefixBytes = folder === "" ? 0 : byteLength(folder) + 1;
  const prefixDepth = folder === "" ? 0 : folder.split("/").length;
  const maus = isMausBot(folder);
  let total = 0;
  return list(entries, 4096).map((value) => {
    const entry = record(value);
    const path = text(entry["path"]);
    const size = entry["size"];
    const snapshot = entry["snapshot"];
    if (
      snapshot !== undefined &&
      (!history ||
        path !== "state.db" ||
        typeof snapshot !== "string" ||
        !/^[0-9a-f]{32}$/u.test(snapshot))
    )
      throw invalid();
    if (
      paths.has(path) ||
      !validPath(path, prefixBytes, prefixDepth) ||
      !(maus ? isMausPath(path) : isBotImportPath(path, history)) ||
      typeof size !== "bigint" ||
      size < 0n
    )
      throw invalid();
    paths.add(path);
    total += Number(size);
    if (size > (path === "state.db" ? 64 : 10) * MIB || total > 128 * MIB) {
      throw new RequestError(413, "payload_too_large");
    }
    return { path, size: Number(size), snapshot };
  });
}

/** Count actual bytes even when the response has no Content-Length. */
async function readFile(
  response: Response,
  root: string,
  path: string,
  size: number,
): Promise<File> {
  const length = response.headers.get("Content-Length");
  if (
    !response.ok ||
    response.headers.get("Content-Type") !== "application/octet-stream" ||
    (length !== null && Number(length) !== size)
  ) {
    await response.body?.cancel();
    throw new RequestError(response.status, "unavailable");
  }
  const chunks: BlobPart[] = [];
  let remaining = size;
  const reader = response.body?.getReader();
  if (reader) {
    for (;;) {
      const chunk = await reader.read();
      if (chunk.done) break;
      remaining -= chunk.value.byteLength;
      if (remaining < 0) {
        await reader.cancel();
        throw invalid();
      }
      chunks.push(chunk.value);
    }
  }
  if (remaining !== 0) throw invalid();
  const file = new File(chunks, path.slice(path.lastIndexOf("/") + 1));
  // Match a directory picker without exposing the user's real home path.
  Object.defineProperty(file, "webkitRelativePath", {
    value: `${root}/${path}`,
  });
  return file;
}

export async function loadNodeFiles(
  key: string,
  node: number,
  folder: string,
  history: boolean,
  signal: AbortSignal,
): Promise<File[]> {
  if (!validFolder(folder)) throw invalid();
  const endpoint = `/api/nodes/${String(node)}/bot-import`;
  const reply = await request(
    "POST",
    endpoint,
    key,
    { folder, history },
    512 * 1024,
    REQUEST_MS,
    signal,
  );
  const root = isMausBot(folder) ? MAUS_ROOT : "node";
  const files: File[] = [];
  for (const { path, size, snapshot } of manifest(reply, folder, history)) {
    signal.throwIfAborted();
    const response = await fetch(endpoint, {
      method: "POST",
      headers: new Headers({
        Accept: "application/octet-stream",
        "Content-Type": "application/json",
        Authorization: `Bearer ${key}`,
      }),
      body: JSON.stringify({ folder, history, path, snapshot }),
      cache: "no-store",
      credentials: "same-origin",
      redirect: "error",
      referrerPolicy: "no-referrer",
      signal: AbortSignal.any([signal, AbortSignal.timeout(REQUEST_MS)]),
    });
    files.push(await readFile(response, root, path, size));
  }
  return files;
}
