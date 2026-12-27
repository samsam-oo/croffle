import { describe, expect, it, vi } from "vitest";

import { readBotImport } from "./botImport";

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
      ".hermes/state.db",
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
    expect(warnings.join(" ")).toMatch(/skipped/iu);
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
    expect(warnings.join(" ")).toMatch(/literal/iu);
  });

  it("leaves duplicate roles and skill names available to resolve", async () => {
    const { items, warnings } = await readBotImport([
      file("SOUL.md", "First"),
      file("manus.py", 'SYSTEM_PROMPT = "Second"'),
      file("SKILL.md", "---\nname: notes\n---\nA"),
      file("SKILL.md", "---\nname: ' notes '\n---\nB"),
    ]);
    expect(items.map((item) => item.content)).toEqual([
      "First",
      "Second",
      "A",
      "B",
    ]);
    expect(warnings.join(" ")).toMatch(/duplicate soul/iu);
    expect(warnings.join(" ")).toMatch(/duplicate skill/iu);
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
      expect(warnings.join(" ")).toMatch(reason);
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
    expect(warnings.join(" ")).toMatch(/128 KiB/u);
  });
});
