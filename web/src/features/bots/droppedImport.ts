import { fileKind, MAX_PATHS, safeImportPath } from "./botImport";

export class DropImportError extends Error {}

const IGNORED =
  /^(?:appdata|applications|assets|bin|cache|examples|library|node_modules|references|scripts|vimfiles|.*\.app)$/iu;
const SECTION =
  /^(?:agents|app|memory|memories|prompt|sessions|skills|workspace)$/iu;
// Beyond a candidate export root, visit only directories that can contain
// recognized files. In particular, don't crawl an entire source checkout.
const LAYOUT =
  /^(?:agents(?:\/[^/]+(?:\/sessions)?)?|app(?:\/prompt)?|memories|prompt|sessions|workspace|(?:workspace\/)?(?:memory|skills(?:\/.*)?))$/u;

function checkCount(count: number) {
  if (count > MAX_PATHS) {
    throw new DropImportError(
      "More than 100,000 files and folders. Drop fewer files or a smaller folder.",
    );
  }
}

function checkName(name: string) {
  if (!name || /[/\\:\p{Cc}\p{Bidi_Control}]|^\.{1,2}$/u.test(name)) {
    throw new DropImportError("A dropped name isn't safe to import.");
  }
}

// Older browsers expose only files, or items without the Entries API.
interface DropData {
  readonly files: FileList;
  readonly items?: Iterable<{
    readonly kind: string;
    getAsFile(): File | null;
    webkitGetAsEntry?(): FileSystemEntry | null;
  }>;
}

/** Capture every item before yielding: the drag data store closes after drop. */
function capture(transfer: DropData): (FileSystemEntry | File)[] {
  const roots: (FileSystemEntry | File)[] = [];
  for (const item of transfer.items ?? []) {
    if (item.kind !== "file") continue;
    checkCount(roots.length + 1);
    const root = item.webkitGetAsEntry?.() ?? item.getAsFile();
    if (!root)
      throw new DropImportError(
        "Couldn't open that drop. Choose files instead.",
      );
    roots.push(root);
  }
  if (roots.length) return roots;
  checkCount(transfer.files.length);
  return Array.from(transfer.files);
}

async function entryFile(entry: FileSystemEntry): Promise<File> {
  const source = entry as FileSystemFileEntry;
  const file = await new Promise<File>(source.file.bind(source));
  if (file.name !== entry.name) {
    throw new DropImportError("A dropped file changed. Drop it again.");
  }
  return file;
}

export async function droppedImportFiles(
  transfer: DataTransfer,
): Promise<readonly File[]> {
  const roots = capture(transfer);
  const files: File[] = [];
  const folders = new Set<string>();
  let count = roots.length;

  async function visit(
    directory: FileSystemDirectoryEntry,
    path: string,
    depth: number,
    root: string,
    section: string,
  ) {
    if (depth > 16) {
      throw new DropImportError(
        "Too many nested folders. Drop a smaller folder.",
      );
    }
    const reader = directory.createReader();
    for (;;) {
      const batch = await new Promise<FileSystemEntry[]>(
        reader.readEntries.bind(reader),
      );
      if (!batch.length) return;
      count += batch.length;
      checkCount(count);
      for (const entry of batch) {
        const { name } = entry;
        checkName(name);
        const next = section ? `${section}/${name}` : name;
        if (entry.isDirectory) {
          if (IGNORED.test(name) || !safeImportPath(`${name}/`)) continue;
          const profile = !section && !SECTION.test(name);
          if (profile ? depth >= 2 : name.startsWith(".") || !LAYOUT.test(next))
            continue;
          await visit(
            entry as FileSystemDirectoryEntry,
            `${path}/${name}`,
            depth + 1,
            profile ? name : root,
            profile ? "" : next,
          );
        } else if (
          entry.isFile &&
          fileKind(root ? `${root}/${next}` : next, false)
        ) {
          const file = await entryFile(entry);
          Object.defineProperty(file, "webkitRelativePath", {
            value: `${path}/${name}`,
          });
          files.push(file);
        }
      }
    }
  }

  for (const root of roots) {
    checkName(root.name);
    if ("isDirectory" in root && root.isDirectory) {
      const key = root.name.normalize().toLowerCase();
      if (folders.has(key))
        throw new DropImportError(
          "Drop folders with the same name separately.",
        );
      folders.add(key);
    }
  }
  if (folders.size && folders.size !== roots.length) {
    throw new DropImportError("Drop individual files and folders separately.");
  }
  for (const root of roots) {
    if ("isDirectory" in root && root.isDirectory) {
      const { name } = root;
      if (IGNORED.test(name) || !safeImportPath(`${name}/`)) continue;
      const section = SECTION.test(name);
      await visit(
        root as FileSystemDirectoryEntry,
        name,
        0,
        section ? "" : name,
        section ? name : "",
      );
    } else {
      files.push("isFile" in root ? await entryFile(root) : root);
    }
  }
  if (!files.length)
    throw new DropImportError(
      "No supported files found. Drop an agent export or choose files.",
    );
  return files;
}
