import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, type PlainKey } from "../../i18n";
import { invoke } from "../connection/domainRpc";
import { RpcError } from "../connection/rpc";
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
import { isMausBot, isMausPath, MAUS_ROOT, mausLabel } from "./openMausBot";

const MIB = 1024 * 1024;
const REQUEST_MS = 180_000;

export function nodeImportProblem(error: unknown): PlainKey {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 409:
        return "bots.load.journal";
      case 410:
        return "bots.load.expired";
      case 413:
        return "bots.load.large";
      case 422:
        return "bots.load.database";
      case 403:
        return "bots.load.forbidden";
      case 503:
        return "bots.load.unavailable";
    }
  }
  return "bots.load.nodeFailed";
}

const EXCLUDED =
  /^(?:auth|backup|backups|config|credentials|profiles|secrets)$/iu;
// Windows reserves these names even before a file extension.
const DEVICE =
  /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³])\s*(?:\.|$)/iu;

// These exact home folders are valid selections, never path components
// within another export or a file path in a manifest.
const HIDDEN_FOLDERS: readonly string[] = [
  ".hermes",
  ".openclaw",
  ".openmanus",
];

function folderLabel(folder: string): string {
  if (folder === "") return t("bots.source.homeFolder");
  if (folder === ".hermes") return "Hermes Agent";
  if (folder === ".openclaw") return "OpenClaw";
  if (folder === ".openmanus") return t("bots.source.openManusHidden");
  return folder.slice(folder.lastIndexOf("/") + 1);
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
    HIDDEN_FOLDERS.includes(folder) ||
    isMausBot(folder) ||
    validPath(folder)
  );
}

export interface NodeBot {
  /** Its import folder. */
  readonly id: string;
  /** Its own name if the node told one, else it goes by its folder. */
  readonly name?: string;
}

/** What each bot is called in a list, by its ID. */
export function nodeBotLabels(
  bots: readonly NodeBot[],
): ReadonlyMap<string, string> {
  return displayLabels(bots, ({ id, name }) => name ?? folderLabel(id));
}

/** A discovery reply names bots only and is never a file manifest. */
export async function discoverNodeBots(
  key: string,
  node: number,
  signal: AbortSignal,
) {
  const result = record(
    await request(
      RpcMethod.NODE_BOT_IMPORT,
      key,
      { discover: true },
      128 * 1024,
      35_000,
      signal,
      { target: BigInt(node) },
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
    if (!isMausBot(id)) return { id };
    const name = mausLabel(names[id]);
    if (name === null) throw invalid();
    unnamed--;
    return { id, name };
  });
  if (unnamed !== 0) throw invalid();
  return { bots, truncated };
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

export async function loadNodeFiles(
  key: string,
  node: number,
  folder: string,
  history: boolean,
  signal: AbortSignal,
): Promise<File[]> {
  if (!validFolder(folder)) throw invalid();
  const reply = await request(
    RpcMethod.NODE_BOT_IMPORT,
    key,
    { folder, history },
    512 * 1024,
    REQUEST_MS,
    signal,
    { target: BigInt(node) },
  );
  const root = isMausBot(folder) ? MAUS_ROOT : "node";
  const files: File[] = [];
  for (const { path, size, snapshot } of manifest(reply, folder, history)) {
    signal.throwIfAborted();
    const response = await invoke(key, RpcMethod.NODE_BOT_IMPORT, {
      target: BigInt(node),
      body: JSON.stringify({ folder, history, path, snapshot }),
      // Leave room for a bounded structured refusal, even for an empty file.
      maxBytes: Math.max(size, 4096),
      timeoutMs: REQUEST_MS,
      signal,
    }).catch((error: unknown) => {
      if (error instanceof RpcError)
        throw new RequestError(
          error.code === "unauthorized" ? 401 : 0,
          error.code,
        );
      throw error;
    });
    if (response.status < 200 || response.status >= 300) {
      throw new RequestError(response.status, "unavailable");
    }
    if (
      response.mime !== "application/octet-stream" ||
      response.bytes.byteLength !== size
    ) {
      throw invalid();
    }
    const file = new File(
      [response.bytes],
      path.slice(path.lastIndexOf("/") + 1),
    );
    // Match a directory picker without exposing the user's real home path.
    Object.defineProperty(file, "webkitRelativePath", {
      value: `${root}/${path}`,
    });
    files.push(file);
  }
  return files;
}
