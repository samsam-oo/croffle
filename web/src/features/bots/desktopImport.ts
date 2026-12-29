import { invoke, isTauri } from "@tauri-apps/api/core";

import { inAndroidApp } from "../../android";
import { inDesktopApp } from "../../desktop";
import { inIosApp } from "../../ios";
import { displayLabels } from "../labels";
import { isBotImportPath } from "./botImport";
import { hermesJournalProblem, INVALID_HERMES_DATABASE } from "./hermesHistory";
import { validPath } from "./nodeImport";
import { isMausBot, isMausPath, MAUS_ROOT, mausLabel } from "./openMausBot";

export interface DesktopBot {
  readonly id: string;
  readonly label: string;
}

const LABELS = new Map([
  ["openclaw", "OpenClaw"],
  ["hermes", "Hermes Agent"],
  ["openmanus", "OpenManus"],
  ["openmanus-hidden", "OpenManus (hidden install)"],
]);
const MIB = 1024 * 1024;

export function hasDesktopImport(): boolean {
  if (inAndroidApp() || inIosApp()) return false;
  if (
    document.documentElement.dataset["croffleBotImport"] === "true" ||
    inDesktopApp()
  )
    return true;

  // Initialization scripts can run before the document element exists.
  // Probe only desktop shells, including Linux and not desktop-mode iPads.
  if (!isTauri()) return false;
  const { userAgent, maxTouchPoints } = navigator;
  return (
    !/Android|iPhone|iPad|iPod/u.test(userAgent) &&
    !(userAgent.includes("Macintosh") && maxTouchPoints > 1)
  );
}

function mausBots(reply: unknown): DesktopBot[] {
  if (!Array.isArray(reply) || reply.length > 128) throw new Error("invalid");
  const seen = new Set<string>();
  return reply.map((entry: unknown) => {
    if (
      typeof entry !== "object" ||
      entry === null ||
      !("id" in entry) ||
      !("name" in entry) ||
      Object.keys(entry).length !== 2
    )
      throw new Error("invalid");
    const { id } = entry;
    const label = mausLabel(entry.name);
    if (
      typeof id !== "string" ||
      !isMausBot(id) ||
      seen.has(id) ||
      label === null
    )
      throw new Error("invalid");
    seen.add(id);
    return { id, label };
  });
}

export async function discoverDesktopBots(): Promise<readonly DesktopBot[]> {
  if (!hasDesktopImport()) throw new Error("unavailable");
  const [ids, maus] = await Promise.all([
    invoke<unknown>("discover_local_bots"),
    // Older desktop apps don't have this command.
    invoke<unknown>("discover_local_openmausbots").catch((): unknown => []),
  ]);
  if (!Array.isArray(ids) || ids.length > LABELS.size)
    throw new Error("invalid");
  const bots: DesktopBot[] = [];
  for (const id of ids) {
    if (typeof id !== "string") throw new Error("invalid");
    const label = LABELS.get(id);
    if (!label || bots.some((bot) => bot.id === id)) throw new Error("invalid");
    bots.push({ id, label });
  }
  bots.push(...mausBots(maus));
  const labels = displayLabels(bots, (bot) => bot.label);
  return bots.map(({ id, label }) => ({ id, label: labels.get(id) ?? label }));
}

export async function loadDesktopBot(
  { id }: DesktopBot,
  history: boolean,
): Promise<readonly File[]> {
  const maus = isMausBot(id);
  if (!hasDesktopImport() || !(maus || LABELS.has(id)))
    throw new Error("unavailable");
  const reply = await invoke<unknown>("load_local_bot", { bot: id, history });
  if (!(reply instanceof ArrayBuffer)) throw new Error("invalid");
  // A history-only installation has no records until the user opts in.
  if (reply.byteLength === 0) {
    if (maus) throw new Error("empty");
    return [];
  }

  // Validate every record before File takes a snapshot of any private bytes.
  const data = new DataView(reply);
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  const records = new Map<string, Uint8Array<ArrayBuffer>>();
  let offset = 0;
  let paths = 0;
  let total = 0;
  while (offset < data.byteLength) {
    if (data.byteLength - offset < 8) throw new Error("invalid");
    const length = data.getUint32(offset, true);
    const size = data.getUint32(offset + 4, true);
    offset += 8;
    paths += length;
    total += size;
    if (records.size >= 4096 || paths > 512 * 1024 || total > 128 * MIB)
      throw new Error("large");
    if (!length || length > 1024 || offset + length > data.byteLength)
      throw new Error("invalid");
    const path = decoder.decode(new Uint8Array(reply, offset, length));
    offset += length;
    if (
      records.has(path) ||
      !validPath(path) ||
      !(maus ? isMausPath(path) : isBotImportPath(path, history))
    )
      throw new Error("invalid");
    if (size > (path === "state.db" ? 64 : 10) * MIB) throw new Error("large");
    if (offset + size > data.byteLength) throw new Error("invalid");
    records.set(path, new Uint8Array(reply, offset, size));
    offset += size;
  }
  return Array.from(records, ([path, bytes]) => {
    const file = new File([bytes], path.slice(path.lastIndexOf("/") + 1));
    Object.defineProperty(file, "webkitRelativePath", {
      value: `${maus ? MAUS_ROOT : "local"}/${path}`,
    });
    return file;
  });
}

export function desktopImportProblem(
  reason: unknown,
  stage: "discovery" | "load" = "load",
): string | null {
  if (stage === "discovery")
    return "Could not search this computer. Update and relaunch the desktop app or choose files manually.";
  if (reason === "cancelled") return null;
  if (reason === "database") return INVALID_HERMES_DATABASE;
  if (reason === "journal") return hermesJournalProblem("desktop app");
  if (reason instanceof Error && reason.message === "empty")
    return "No supported files found for this bot.";
  if (
    reason === "large" ||
    (reason instanceof Error && reason.message === "large")
  )
    return "Choose a smaller export or turn off chat history. Load up to 4,096 files and 128 MiB total, 10 MiB per file except state.db. For state.db over 64 MiB and up to 8 GiB, update and relaunch the desktop app.";
  return "Could not read the local bot. Try again, update and relaunch the desktop app, or choose files manually.";
}
