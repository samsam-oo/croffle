import { describe, expect, it, vi } from "vitest";

import { isBotImportPath, readBotImport } from "./botImport";
import { warningText } from "./importWarning";

function file(path: string, content: BlobPart): File {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const selected = new File([content], name);
  if (path !== name) {
    Object.defineProperty(selected, "webkitRelativePath", { value: path });
  }
  return selected;
}

describe("readBotImport", () => {
  it("reads just the selected Hermes profile and the skill's own instructions", async () => {
    const ignored = [
      ".hermes/memories/USER.md",
      ".hermes/config.yaml",
      ".hermes/.env",
      ".hermes/other.db",
      ".hermes/profiles/other/state.db",
      ".hermes/profiles/other/sessions/notes.json",
      ".hermes/profiles/other/SOUL.md",
      ".hermes/profiles/other/memories/MEMORY.md",
      ".hermes/profiles/other/skills/notes/SKILL.md",
      ".hermes/cache/prompt/manus.py",
      ".hermes/skills/.trash/old/SKILL.md",
      ".hermes/skills/research/notes/scripts/run.py",
      ".hermes/skills/research/notes/references/example/SKILL.md",
    ].map((path) => file(path, "private"));
    const reads = ignored.map((entry) => vi.spyOn(entry, "arrayBuffer"));
    const source = ".hermes/skills/research/notes/SKILL.md";
    const { items, warnings } = await readBotImport([
      file(".hermes/SOUL.md", "\uFEFFWrite in Korean.\r\n"),
      ...ignored,
      file(".hermes/memories/MEMORY.md", "서울\n§\n부산"),
      file(
        source,
        `---
name: notes
description: "Compare notes: what's new?"
version: 1.0.0
metadata:
  hermes:
    tags: [notes]
    config:
      - name: other
        description: private
---

# Procedure
Compare headings.`,
      ),
    ]);
    expect(items).toEqual([
      {
        kind: "soul",
        source: ".hermes/SOUL.md",
        content: "Write in Korean.\n",
      },
      {
        kind: "memory",
        source: ".hermes/memories/MEMORY.md",
        content: "서울\n§\n부산",
      },
      {
        kind: "skill",
        source,
        title: "notes",
        summary: "Compare notes: what's new?",
        content: "# Procedure\nCompare headings.",
      },
    ]);
    expect(warnings.map(warningText).join(" ")).toMatch(/skipped/iu);
    for (const read of reads) expect(read).not.toHaveBeenCalled();
  });

  it("recognizes individually chosen files and common skill scalar forms", async () => {
    const { items, warnings } = await readBotImport([
      file("soul.md", "Welcome"),
      file("MEMORY.md", "Notes"),
      file(
        "SKILL.md",
        "---\nname: 'Sam''s checklist'\ndescription: >-\n  Keep a list\n  of changes.\n---\nSteps",
      ),
      file("SKILL.md", "# Sketch\nDraw first."),
    ]);
    expect(warnings).toEqual([]);
    expect(items).toMatchObject([
      { kind: "soul", content: "Welcome" },
      { kind: "memory", content: "Notes" },
      {
        kind: "skill",
        title: "Sam's checklist",
        summary: "Keep a list of changes.",
        content: "Steps",
      },
      { kind: "skill", title: "Sketch", summary: "Sketch" },
    ]);
  });

  it("combines OpenClaw identity before personality and keeps daily notes out of core memory", async () => {
    const root = ".openclaw/workspace";
    const { items, warnings } = await readBotImport([
      file(`${root}/SOUL.md`, "Listen first."),
      file(`${root}/MEMORY.md`, "Important"),
      file(`${root}/memory/2026-12-01-project.md`, "첫 줄\r\n둘째 줄"),
      file(`${root}/IDENTITY.md`, "I am Bell."),
      file(`${root}/skills/project/SKILL.md`, "# Publish"),
    ]);
    expect(warnings).toEqual([]);
    expect(items).toEqual([
      {
        kind: "soul",
        source: `${root}/IDENTITY.md + ${root}/SOUL.md`,
        content: "I am Bell.\n\nListen first.",
      },
      { kind: "memory", source: `${root}/MEMORY.md`, content: "Important" },
      {
        kind: "note",
        source: `${root}/memory/2026-12-01-project.md`,
        title: "2026-12-01-project",
        content: "첫 줄\n둘째 줄",
      },
      {
        kind: "skill",
        source: `${root}/skills/project/SKILL.md`,
        title: "Publish",
        summary: "Publish",
        content: "# Publish",
      },
    ]);
  });

  it("accepts a workspace or individual files but never joins across folders or ambiguous selections", async () => {
    for (const prefix of ["workspace/", ""]) {
      const { items } = await readBotImport([
        file(`${prefix}IDENTITY.md`, "Bell"),
        file(`${prefix}SOUL.md`, "Welcome"),
        file(`${prefix}${prefix ? "memory/" : ""}2026-12-01.md`, "A note"),
      ]);
      expect(items).toMatchObject([
        { kind: "soul", content: "Bell\n\nWelcome" },
        { kind: "note", title: "2026-12-01", content: "A note" },
      ]);
    }
    const { items, warnings } = await readBotImport([
      file("first/IDENTITY.md", "A"),
      file("second/SOUL.md", "B"),
      file("IDENTITY.md", "C"),
      file("SOUL.md", "D"),
      file("SOUL.md", "E"),
    ]);
    expect(items).toMatchObject(
      ["A", "B", "C", "D", "E"].map((content) => ({ kind: "soul", content })),
    );
    expect(warnings.map(warningText).join(" ")).toMatch(/duplicate soul/iu);
  });

  it("retains separate OpenClaw agent paths without reading indexes, unrelated sessions or credentials", async () => {
    const ignored = [
      ".openclaw/openclaw.json",
      ".openclaw/credentials/chat.json",
      ".openclaw/agents/main/agent/auth-profiles.json",
      ".openclaw/agents/main/sessions/sessions.json",
      ".openclaw/agents/main/sessions/private.json",
      ".openclaw/agents/main/sessions/old.jsonl.deleted",
      ".openclaw/agents/main/sessions/.hidden.jsonl",
      ".openclaw/backups/agents/main/sessions/old.jsonl",
      ".openclaw/workspace/USER.md",
      ".openclaw/workspace/memory/private.md",
      ".openclaw/workspace/skills/x/examples/SKILL.md",
      ".openclaw/workspace-other/SOUL.md",
      ".openclaw/unrelated.jsonl",
      "auth-profiles.json",
      "config.json",
    ].map((path) => file(path, "private"));
    const spies = ignored.map((entry) => vi.spyOn(entry, "arrayBuffer"));
    const paths = ["main", "other"].map(
      (id) => `.openclaw/agents/${id}/sessions/log.jsonl`,
    );
    const { items, warnings } = await readBotImport([
      ...ignored,
      ...paths.map((path) =>
        file(
          path,
          [
            JSON.stringify({ type: "session", id: "abc", version: 3 }),
            JSON.stringify({
              type: "message",
              id: "turn",
              parentId: null,
              message: {
                role: "user",
                content: [{ type: "text", text: " Hello! " }],
              },
            }),
          ].join("\n"),
        ),
      ),
    ]);
    expect(items).toMatchObject(
      paths.map((source) => ({
        kind: "chat",
        source,
        messages: [{ role: "user", text: " Hello! " }],
      })),
    );
    expect(warnings.map(warningText).join(" ")).toMatch(/OpenClaw agent/iu);
    for (const spy of spies) expect(spy).not.toHaveBeenCalled();
  });

  it("reads chosen JSON exports, standard session folders and history files without altering text", async () => {
    const paths = [
      "my chat.json",
      "chosen.jsonl",
      "sessions/a.json",
      ".hermes/sessions/b.jsonl",
      "project/messages.json",
      "project/conversations.jsonl",
    ];
    const message = {
      role: "assistant",
      content: "  안녕하세요\r\nNext line  ",
    };
    const { items } = await readBotImport(
      paths.map((path) =>
        file(
          path,
          JSON.stringify(
            path.endsWith(".jsonl") ? message : { messages: [message] },
          ),
        ),
      ),
    );
    expect(items).toMatchObject(
      paths.map((source) => ({
        kind: "chat",
        source,
        messages: [{ role: "assistant", text: message.content }],
      })),
    );
  });

  it.each(["state.db-wal", "state.db-journal"])(
    "skips a manual database accompanied by nonempty %s",
    async (name) => {
      const db = file(".hermes/state.db", "database");
      const journal = file(`.hermes/${name}`, "pending changes");
      const reads = [db, journal].map((entry) =>
        vi.spyOn(entry, "arrayBuffer"),
      );
      const { items, warnings } = await readBotImport([
        db,
        file(".hermes/SOUL.md", "Hello"),
        journal,
      ]);
      expect(items).toEqual([
        { kind: "soul", source: ".hermes/SOUL.md", content: "Hello" },
      ]);
      expect(warnings.map(warningText).join(" ")).toContain(name);
      expect(warnings.map(warningText).join(" ")).toContain(
        "consistent SQLite backup",
      );
      for (const read of reads) expect(read).not.toHaveBeenCalled();
    },
  );

  it("reserves profile and full conversations even after exhausting the skill preview", async () => {
    const skills = Array.from({ length: 513 }, (_, index) =>
      file(`agent/skills/${String(index)}/SKILL.md`, `# Task ${String(index)}`),
    );
    const { items, warnings } = await readBotImport([
      ...skills,
      file("agent/SOUL.md", "Welcome"),
      file(
        "agent/history.json",
        JSON.stringify([{ role: "user", content: "Last question" }]),
      ),
    ]);
    expect(items).toContainEqual({
      kind: "soul",
      source: "agent/SOUL.md",
      content: "Welcome",
    });
    expect(items.find((item) => item.kind === "chat")).toMatchObject({
      messages: [{ role: "user", text: "Last question" }],
    });
    expect(warnings.map(warningText).join(" ")).toMatch(/512.*preview/iu);
  });

  it("joins OpenManus literals without evaluating or substituting them", async () => {
    const source = "OpenManus/app/prompt/manus.py";
    const { items } = await readBotImport([
      file("OpenManus/app/agent/manus.py", 'SYSTEM_PROMPT = "wrong"'),
      file(
        source,
        `SYSTEM_PROMPT = (
    "It's a \\"test\\"."  # first half
    "Directory: {directory}"
)

NEXT_STEP_PROMPT = """
Choose a tool.
# Explain why.
"""`,
      ),
    ]);
    expect(items).toEqual([
      {
        kind: "soul",
        source,
        content: 'It\'s a "test".Directory: {directory}',
      },
      {
        kind: "skill",
        source,
        title: "OpenManus next step",
        summary: "How to choose and explain the next step.",
        content: "\nChoose a tool.\n# Explain why.\n",
      },
    ]);
  });

  it("accepts individual manus.py with single quotes and explicit joins", async () => {
    const { items } = await readBotImport([
      file("manus.py", "SYSTEM_PROMPT = 'Hi\\n' + '''there'''"),
    ]);
    expect(items).toEqual([
      { kind: "soul", source: "manus.py", content: "Hi\nthere" },
    ]);
  });

  it.each([
    'SYSTEM_PROMPT = "partial" + get_prompt()',
    'SYSTEM_PROMPT = "partial".format()',
    'SYSTEM_PROMPT = f"{directory}"',
    'SYSTEM_PROMPT = "partial"\nNEXT_STEP_PROMPT = other',
    'SYSTEM_PROMPT = ("unfinished"',
    'SYSTEM_PROMPT = """unfinished',
    '"""\nSYSTEM_PROMPT = "not an assignment"\n"""',
    'SYSTEM_PROMPT = "first"\nSYSTEM_PROMPT = "second"',
  ])("rejects nonliteral or malformed Python: %s", async (input) => {
    const { items, warnings } = await readBotImport([file("manus.py", input)]);
    expect(items).toEqual([]);
    expect(warnings.map(warningText).join(" ")).toMatch(/literal/iu);
  });

  it("leaves duplicate roles and skill names available to resolve", async () => {
    const { items, warnings } = await readBotImport([
      file("SOUL.md", "First"),
      file("manus.py", 'SYSTEM_PROMPT = "Second"'),
      file("SKILL.md", "---\nname: notes\n---\nA"),
      file("SKILL.md", "---\nname: ' notes '\n---\nB"),
    ]);
    expect(
      items.map((item) =>
        item.kind === "chat" ? item.messages : item.content,
      ),
    ).toEqual(["First", "Second", "A", "B"]);
    expect(warnings.map(warningText).join(" ")).toMatch(/duplicate soul/iu);
    expect(warnings.map(warningText).join(" ")).toMatch(/duplicate skill/iu);
  });

  it.each<[string, BlobPart, RegExp]>([
    ["SKILL.md", "---\nname: no end\nprivate", /front matter/iu],
    ["SKILL.md", "---\nname: [bad]\n---\nBody", /front matter/iu],
    ["SKILL.md", "---\nname: empty\n---\n  ", /empty/iu],
    ["SOUL.md", " \n", /empty/iu],
    ["MEMORY.md", Uint8Array.of(0xff), /utf-8/iu],
    ["MEMORY.md", "a\0b", /binary/iu],
    ["USER.md", "private", /no matching/iu],
  ])(
    "reports unusable %s without importing it (%#)",
    async (name, text, reason) => {
      const { items, warnings } = await readBotImport([file(name, text)]);
      expect(items).toEqual([]);
      expect(warnings.map(warningText).join(" ")).toMatch(reason);
    },
  );

  it("lets users choose from more than 64 installed skills", async () => {
    const files = Array.from({ length: 65 }, (_, index) =>
      file(`skills/task-${String(index)}/SKILL.md`, `# Task ${String(index)}`),
    );
    const { items, warnings } = await readBotImport(files);
    expect(items.at(-1)).toMatchObject({ kind: "skill", title: "Task 64" });
    expect(warnings).toEqual([]);
  });

  it("never reads history files beyond their separate limits", async () => {
    const selects = [file("state.db", ""), file("archive.jsonl", "")];
    const reads = selects.map((entry) => {
      Object.defineProperty(entry, "size", {
        value: (entry.name === "state.db" ? 64 : 10) * 1024 * 1024 + 1,
      });
      return vi.spyOn(entry, "arrayBuffer");
    });
    const { warnings } = await readBotImport(selects);
    for (const read of reads) expect(read).not.toHaveBeenCalled();
    expect(warnings.map(warningText).join(" ")).toMatch(/64 MiB.*10 MiB/u);
  });

  it("allows editing long items but never reads an oversized file", async () => {
    const tooBig = file("SOUL.md", "x".repeat(128 * 1024 + 1));
    const read = vi.spyOn(tooBig, "arrayBuffer");
    const long = "가".repeat(3000);
    const { items, warnings } = await readBotImport([
      tooBig,
      file("MEMORY.md", long),
    ]);
    expect(read).not.toHaveBeenCalled();
    expect(items).toMatchObject([{ kind: "memory", content: long }]);
    expect(warnings.map(warningText).join(" ")).toMatch(/128 KiB/u);
  });
});

describe("isBotImportPath", () => {
  it("allows node history only for known paths with explicit consent", () => {
    for (const path of [
      "workspace/IDENTITY.md",
      "memory/2026-12-01.md",
      "app/prompt/manus.py",
      "skills/writer/SKILL.md",
    ]) {
      expect(isBotImportPath(path, false)).toBe(true);
    }
    for (const path of [
      "state.db",
      "agents/main/sessions/abc.jsonl",
      "sessions/sample.json",
      "history.jsonl",
    ]) {
      expect(isBotImportPath(path, false)).toBe(false);
      expect(isBotImportPath(path, true)).toBe(true);
    }
    for (const path of [
      "state.db-wal",
      "state.db-journal",
      "/SOUL.md",
      "workspace/../MEMORY.md",
      "archive.json",
      "other/history.json",
      "sessions/config.json",
      "agents/other/sessions/sessions.json",
      "profiles/other/SOUL.md",
      "skills/.trash/x/SKILL.md",
      "skills/backups/x/SKILL.md",
      "workspace/USER.md",
    ]) {
      expect(isBotImportPath(path, true)).toBe(false);
    }
  });
});
