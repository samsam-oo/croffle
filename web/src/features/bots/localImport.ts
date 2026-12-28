import {
  fileKind,
  type ImportFiles,
  MAX_PATHS,
  safeImportPath,
} from "./botImport";

export interface LocalImport {
  readonly folder: string;
  readonly files: ImportFiles;
}

// These belong to the enclosing export. Never retry a rejected file inside
// one as a standalone profile (e.g. agents/main/sessions/private.json).
const SECTION =
  /^(?:agents|app|memory|memories|prompt|sessions|skills|workspace)$/iu;
const PROTECTED =
  /^(?:appdata|applications|assets|bin|cache|examples|library|node_modules|references|scripts|vimfiles|.*\.app)$/iu;

/** Match the picker root first, then at most two more directory levels.
 * Keep original File handles: no Blob copies, reads or changes to the pick. */
export function discoverLocalImports(
  files: readonly File[],
): readonly LocalImport[] {
  if (files.length > MAX_PATHS) return [];
  const groups = new Map<
    string,
    { files: File[]; offset: number; recognized: boolean }
  >();
  for (const file of files) {
    const path = file.webkitRelativePath;
    if (!path) continue;
    let offset = 0;
    for (let depth = 0; depth <= 2; depth++) {
      const end = path.indexOf("/", offset);
      if (end <= offset) break;
      const root = path.slice(offset, end);
      const stop = SECTION.test(root) || PROTECTED.test(root);
      if (depth && stop) break;
      const kind = fileKind(path.slice(offset), false);
      if (kind !== null) {
        const folder = path.slice(0, end);
        let group = groups.get(folder);
        if (!group) {
          group = { files: [], offset, recognized: false };
          groups.set(folder, group);
        }
        group.files.push(file);
        if (
          kind !== "journal" &&
          (kind !== "database" || !depth || /^\.?hermes$/iu.test(root))
        ) {
          group.recognized = true;
        }
        break;
      }
      if (stop || !safeImportPath(`${root}/`)) break;
      offset = end + 1;
    }
  }

  let skipped = files.length;
  for (const group of groups.values()) {
    if (group.recognized) skipped -= group.files.length;
  }
  const imports: LocalImport[] = [];
  for (const [folder, group] of groups) {
    if (!group.recognized) continue;
    // Carry the prefix once for the whole preview, including journal checks.
    const selection = Object.assign(group.files, {
      importRoot: { offset: group.offset, skipped },
    });
    imports.push({ folder, files: selection });
  }
  return imports.sort((a, b) => a.folder.localeCompare(b.folder));
}
