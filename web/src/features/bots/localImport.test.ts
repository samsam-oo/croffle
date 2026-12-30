import { describe, expect, it, vi } from "vitest";

import { readBotImport } from "./botImport";
import { warningText } from "./importWarning";
import { discoverLocalImports } from "./localImport";

function picked(path: string, text = "Sample"): File {
  const file = new File([text], path.slice(path.lastIndexOf("/") + 1));
  Object.defineProperty(file, "webkitRelativePath", { value: path });
  return file;
}

describe("discoverLocalImports", () => {
  it("groups sibling exports and reads only the selected agent", async () => {
    const files = [
      picked("Exports/Hermes/SOUL.md"),
      picked("Exports/Claw/workspace/SOUL.md", "Hello"),
      picked("Exports/Claw/workspace/IDENTITY.md", "Bell"),
      picked("Exports/Claw/workspace/skills/notes/SKILL.md", "# Publish"),
      picked(
        "Exports/Claw/agents/main/sessions/log.jsonl",
        JSON.stringify({ role: "user", content: "Welcome" }),
      ),
      picked(
        "Exports/code/OpenManus/app/prompt/manus.py",
        'SYSTEM_PROMPT = "Hi"',
      ),
    ];
    const reads = files.map((file) => vi.spyOn(file, "arrayBuffer"));
    const groups = discoverLocalImports(files);
    expect(groups.map((group) => group.folder)).toEqual([
      "Exports/Claw",
      "Exports/code/OpenManus",
      "Exports/Hermes",
    ]);
    for (const read of reads) expect(read).not.toHaveBeenCalled();
    const claw = groups.find((group) => group.folder === "Exports/Claw");
    if (!claw) throw new Error("Missing Claw export");
    const { items } = await readBotImport(claw.files);
    expect(items).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ kind: "soul", content: "Bell\n\nHello" }),
        expect.objectContaining({
          kind: "skill",
          source: "Claw/workspace/skills/notes/SKILL.md",
        }),
        expect.objectContaining({
          kind: "chat",
          source: "Claw/agents/main/sessions/log.jsonl",
        }),
      ]),
    );
    expect(items).toHaveLength(3);
    expect(reads[0]).not.toHaveBeenCalled();
    expect(reads[5]).not.toHaveBeenCalled();
  });

  it("keeps root and nested profiles independent, including known dot folders", async () => {
    const groups = discoverLocalImports([
      picked("Home/SOUL.md", "Outer"),
      picked("Home/.hermes/memories/MEMORY.md", "Inner"),
      picked("Home/team/.openclaw/workspace/memory/2026-12-01.md", "Note"),
      picked("Home/team/old/third/SOUL.md"),
    ]);
    const previews = new Map<string, string[]>();
    for (const group of groups) {
      const { items } = await readBotImport(group.files);
      previews.set(
        group.folder,
        items.map((item) => item.source),
      );
    }
    expect(previews).toEqual(
      new Map([
        ["Home", ["Home/SOUL.md"]],
        ["Home/.hermes", [".hermes/memories/MEMORY.md"]],
        ["Home/team/.openclaw", [".openclaw/workspace/memory/2026-12-01.md"]],
      ]),
    );
  });

  it.each([
    "skills/research/notes/SKILL.md",
    "sessions/chat.json",
    "agents/main/sessions/log.jsonl",
    "workspace/SOUL.md",
    "memory/2026-12-01.md",
    "app/prompt/manus.py",
    "prompt/manus.py",
  ])("retains a direct folder pick for %s", (path) => {
    const file = picked(path);
    const [selection] = discoverLocalImports([file]);
    expect(selection?.folder).toBe(path.split("/")[0]);
    expect(selection?.files[0]).toBe(file);
  });

  it("never re-roots protected or incidental files and retains skip warnings", async () => {
    const ignored = [
      "credentials/agent/SOUL.md",
      "Backups/agent/SOUL.md",
      "profiles/other/history.json",
      "Library/agent/MEMORY.md",
      ".ssh/agent/SOUL.md",
      ".Hermes/SOUL.md",
      "../SOUL.md",
      "bad\\path/agent/SOUL.md",
      "agent/.cache/SOUL.md",
      "agent/skills/writer/scripts/SKILL.md",
      "agent/skills/writer/SOUL.md",
      "agents/main/sessions/private.json",
      "sessions/auth-profiles.json",
      "workspace/history.json",
      "app/prompt/SOUL.md",
      "memory/SOUL.md",
    ].map((path) => picked(`Exports/${path}`));
    const reads = ignored.map((file) => vi.spyOn(file, "arrayBuffer"));
    const groups = discoverLocalImports([
      ...ignored,
      picked("Exports/agent/SOUL.md"),
    ]);
    expect(groups.map((group) => group.folder)).toEqual(["Exports/agent"]);
    const { warnings } = await readBotImport(groups[0]?.files ?? []);
    expect(warnings.map(warningText).join(" ")).toMatch(
      /skipped .* other files/iu,
    );
    for (const read of reads) expect(read).not.toHaveBeenCalled();
  });

  it("requires evidence for nested databases and keeps journals with their own export", async () => {
    const groups = discoverLocalImports([
      picked("Exports/unrelated/state.db"),
      picked("Exports/orphan/state.db-wal"),
      picked("Exports/other/state.db-journal"),
      picked("Exports/Hermes/state.db"),
      picked("Exports/team/bot/state.db-journal"),
      picked("Exports/team/bot/SOUL.md"),
      picked("Exports/team/bot/state.db"),
    ]);
    expect(groups.map((group) => group.folder)).toEqual([
      "Exports/Hermes",
      "Exports/team/bot",
    ]);
    const { items, warnings } = await readBotImport(groups[1]?.files ?? []);
    expect(items).toMatchObject([{ kind: "soul", source: "bot/SOUL.md" }]);
    expect(warnings.map(warningText).join(" ")).toMatch(
      /state\.db-journal.*SQLite backup/u,
    );
  });

  it("does not bypass the full picker limit or reinterpret individual files", () => {
    const file = picked("Exports/agent/SOUL.md");
    expect(discoverLocalImports(Array<File>(100_001).fill(file))).toEqual([]);
    expect(discoverLocalImports([new File(["Hi"], "SOUL.md")])).toEqual([]);
  });
});
