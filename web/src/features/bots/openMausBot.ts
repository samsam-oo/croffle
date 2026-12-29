import { byteLength } from "../chat/text";

/** Its files get a root of their own, as only its notes may have any name. */
export const MAUS_ROOT = "openmausbot";

const BOT = /^\.openmausbot(?:-server)?\/[A-Za-z0-9_-]{1,128}$/u;
const NOTE = /^memory\/(?:log\/\d{4}-\d{2}-\d{2}|[^/]+)\.md$/u;
const PROFILE =
  /^(?:SOUL\.md|MEMORY\.md|skills\/(?!(?:assets|examples|references|scripts)\/)[a-z0-9-]{1,64}\/SKILL\.md)$/u;

/** One bot of an installation, never the installation: it also holds secrets
 * and every other bot. This names the bot and isn't its path on disk. */
export function isMausBot(folder: string): boolean {
  return BOT.test(folder);
}

/** Callers also check that the path is portable and hides nothing. */
export function isMausPath(path: string): boolean {
  return PROFILE.test(path) || NOTE.test(path);
}

export function isMausNote(source: string): boolean {
  return (
    source.startsWith(`${MAUS_ROOT}/`) &&
    NOTE.test(source.slice(MAUS_ROOT.length + 1))
  );
}

/** Null for a name that a node or the desktop app must not send. */
export function mausLabel(name: unknown): string | null {
  if (
    typeof name !== "string" ||
    name === "" ||
    byteLength(name) > 200 ||
    /[\p{Cc}\p{Cs}]/u.test(name)
  )
    return null;
  return `OpenMausBot · ${name}`;
}
