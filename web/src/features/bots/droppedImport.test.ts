import { describe, expect, it, vi } from "vitest";

import { MAX_PATHS, readBotImport } from "./botImport";
import { droppedImportFiles } from "./droppedImport";
import { warningText } from "./importWarning";
import { discoverLocalImports } from "./localImport";

function leaf(file: File): FileSystemEntry {
  return {
    name: file.name,
    isFile: true,
    isDirectory: false,
    file(receive: FileCallback) {
      receive(file);
    },
  } as unknown as FileSystemFileEntry;
}

function folder(
  name: string,
  ...batches: FileSystemEntry[][]
): FileSystemEntry {
  return {
    name,
    isDirectory: true,
    isFile: false,
    createReader() {
      let index = 0;
      return {
        readEntries(receive: FileSystemEntriesCallback) {
          receive(batches[index++] ?? []);
        },
      };
    },
  } as unknown as FileSystemDirectoryEntry;
}

function drop(...entries: FileSystemEntry[]): DataTransfer {
  return {
    items: entries.map((entry) => ({
      kind: "file",
      webkitGetAsEntry: () => entry,
    })),
    files: [],
  } as unknown as DataTransfer;
}

describe("droppedImportFiles", () => {
  it("keeps a rollback journal from a later batch with the dropped database", async () => {
    const db = new File(["database"], "state.db");
    const journal = new File(["changes"], "state.db-journal");
    const files = await droppedImportFiles(
      drop(folder(".hermes", [leaf(db)], [leaf(journal)])),
    );
    const [group] = discoverLocalImports(files);
    const { warnings } = await readBotImport(group?.files ?? []);
    expect(warnings.map(warningText).join(" ")).toContain("state.db-journal");
  });

  it("captures the whole drop before it expires and groups files across batches without reading them", async () => {
    const soul = new File(["Hello"], "SOUL.md");
    const skill = new File(["Skill"], "SKILL.md");
    const session = new File(["Chat"], "log.jsonl");
    const reads = [soul, skill, session].map((file) =>
      vi.spyOn(file, "arrayBuffer"),
    );
    const transfer = drop(
      folder("Exports", [
        folder(
          ".hermes",
          [leaf(soul)],
          [folder("skills", [folder("writing", [leaf(skill)])])],
        ),
      ]),
      folder("Claw", [
        folder("agents", [
          folder("main", [folder("sessions", [leaf(session)])]),
        ]),
      ]),
    );
    const result = droppedImportFiles(transfer);
    Object.defineProperty(transfer.items, "length", { value: 0 });
    const files = await result;
    expect(files.map((file) => file.webkitRelativePath)).toEqual([
      "Exports/.hermes/SOUL.md",
      "Exports/.hermes/skills/writing/SKILL.md",
      "Claw/agents/main/sessions/log.jsonl",
    ]);
    const groups = discoverLocalImports(files);
    expect(groups.map(({ folder }) => folder)).toEqual([
      "Claw",
      "Exports/.hermes",
    ]);
    expect(groups[0]?.files[0]).toBe(session);
    expect(groups[1]?.files[0]).toBe(soul);
    expect(groups[1]?.files[1]).toBe(skill);
    for (const read of reads) expect(read).not.toHaveBeenCalled();
  });

  it("accepts loose files from entries, ordinary items and older file lists without changing them", async () => {
    const file = new File(["Chat"], "my-export.json");
    for (const transfer of [
      drop(leaf(file)),
      { items: [{ kind: "file", getAsFile: () => file }] },
      { files: [file] },
    ]) {
      const files = await droppedImportFiles(transfer as DataTransfer);
      expect(files[0]).toBe(file);
      expect(files[0]?.webkitRelativePath).toBeFalsy();
    }
  });

  it("prunes inaccessible and unrelated subtrees before opening them", async () => {
    const blocked = [
      ".ssh",
      "credentials",
      "node_modules",
      "Backups",
      "Library",
    ].map((name) => folder(name) as FileSystemDirectoryEntry);
    const deep = folder("third") as FileSystemDirectoryEntry;
    const junk = leaf(new File([], "auth.json")) as FileSystemFileEntry;
    const readers = [...blocked, deep].map((dir) =>
      vi.spyOn(dir, "createReader"),
    );
    const open = vi.spyOn(junk, "file");
    const file = new File([], "manus.py");
    const files = await droppedImportFiles(
      drop(
        folder("Exports", [
          ...blocked,
          junk,
          folder("team", [
            folder("agent", [
              deep,
              folder("app", [folder("prompt", [leaf(file)])]),
            ]),
          ]),
        ]),
      ),
    );
    expect(files[0]?.webkitRelativePath).toBe(
      "Exports/team/agent/app/prompt/manus.py",
    );
    for (const reader of readers) expect(reader).not.toHaveBeenCalled();
    expect(open).not.toHaveBeenCalled();
  });

  it("rejects ambiguous roots and injected segments instead of merging profiles", async () => {
    await expect(
      droppedImportFiles(drop(folder("Export"), folder("export"))),
    ).rejects.toThrow(/same name/iu);
    await expect(
      droppedImportFiles(drop(folder("agent"), leaf(new File([], "SOUL.md")))),
    ).rejects.toThrow(/separately/iu);
    await expect(
      droppedImportFiles(drop(folder("agent", [folder("../sessions")]))),
    ).rejects.toThrow(/safe/iu);
  });

  it("never returns a partial selection when enumeration exceeds its limit", async () => {
    const agent = folder(
      "agent",
      [leaf(new File([], "SOUL.md"))],
      Array<FileSystemEntry>(MAX_PATHS).fill(folder("cache")),
    );
    await expect(droppedImportFiles(drop(agent))).rejects.toThrow(/100,000/u);
  });

  it("rejects empty drops and folders without an import", async () => {
    await expect(droppedImportFiles(drop())).rejects.toThrow(
      /No supported files/u,
    );
    await expect(
      droppedImportFiles(
        drop(folder("agent", [leaf(new File([], "config.json"))])),
      ),
    ).rejects.toThrow(/No supported files/u);
  });
});
