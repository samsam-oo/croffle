import { invoke } from "@tauri-apps/api/core";

import { isBotImportPath } from "./botImport";
import { validPath } from "./nodeImport";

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
  return document.documentElement.dataset["croffleBotImport"] === "true";
}

export async function discoverDesktopBots(): Promise<readonly DesktopBot[]> {
  if (!hasDesktopImport()) throw new Error("unavailable");
  const ids = await invoke<unknown>("discover_local_bots");
  if (!Array.isArray(ids) || ids.length > LABELS.size)
    throw new Error("invalid");
  const bots: DesktopBot[] = [];
  for (const id of ids) {
    if (typeof id !== "string") throw new Error("invalid");
    const label = LABELS.get(id);
    if (!label || bots.some((bot) => bot.id === id)) throw new Error("invalid");
    bots.push({ id, label });
  }
  return bots;
}

export async function loadDesktopBot(
  { id }: DesktopBot,
  history: boolean,
): Promise<readonly File[]> {
  if (!hasDesktopImport() || !LABELS.has(id)) throw new Error("unavailable");
  const reply = await invoke<unknown>("load_local_bot", { bot: id, history });
  if (!(reply instanceof ArrayBuffer) || reply.byteLength === 0)
    throw new Error("invalid");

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
      !validPath(path, false) ||
      !isBotImportPath(path, history)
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
      value: `local/${path}`,
    });
    return file;
  });
}

export function desktopImportProblem(reason: unknown): string | null {
  if (reason === "cancelled") return null;
  if (reason === "journal")
    return "Close Hermes so it can finish saving state.db, then try again.";
  if (
    reason === "large" ||
    (reason instanceof Error && reason.message === "large")
  )
    return "Choose a smaller export. Load up to 4,096 files and 128 MiB at once.";
  return "Could not read the local bot. Try again or choose its files manually.";
}
