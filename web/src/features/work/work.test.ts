import { describe, expect, it } from "vitest";

import {
  commandIn,
  entriesOf,
  questionOf,
  requestOf,
  splitPath,
  type Step,
} from "./work";

let last = 0;
const step = (kind: string, summary = "", more: Partial<Step> = {}): Step => ({
  id: ++last,
  kind,
  summary,
  file: null,
  added: null,
  removed: null,
  size: summary.length,
  lines: null,
  cut: false,
  reason: null,
  ...more,
});

describe("what is to be allowed", () => {
  const request = (text: string) =>
    requestOf({ id: 1, kind: "approval", text });

  it("is a command with the agent's words for it", () => {
    expect(
      request('Bash {"command":"rm a\\nls","description":"Clean up"}'),
    ).toEqual({
      kind: "command",
      tool: "Bash",
      exact: "rm a\nls",
      note: "Clean up",
    });
  });

  it("leaves out nothing that has no place of its own", () => {
    const { exact, note } = request(
      'Bash {"command":"ls","dangerouslyDisableSandbox":true,"timeout":9}',
    );
    expect(exact).toBe("ls\n\ndangerouslyDisableSandbox: true\ntimeout: 9");
    expect(note).toBeNull();
    // Of another type than words, it is part of what is allowed.
    expect(request('Bash {"command":"ls","description":{"a":1}}').exact).toBe(
      'ls\n\ndescription: {"a":1}',
    );
  });

  it("is shown as it came where it has another form", () => {
    for (const text of ["Bash: make test", "Bash {broken", 'Bash ["ls"]']) {
      expect(request(text)).toMatchObject({ kind: "tool", exact: text });
    }
    expect(request('Write {"file_path":"a","content":"b"}')).toMatchObject({
      tool: "Write",
      exact: '{\n  "file_path": "a",\n  "content": "b"\n}',
    });
    // A command under another name is not taken for one in the shell.
    expect(request('Other {"command":"ls"}').kind).toBe("tool");
  });

  it("is named by its command in the start of a request", () => {
    expect(commandIn('Bash {"command":"echo \\"a\\"","x":1}')).toBe('echo "a"');
    expect(commandIn('Bash {"command":"echo \\')).toBe("echo ");
    expect(commandIn("Write {}")).toBe("Write {}");
  });
});

it("takes a question apart from what its agent offers", () => {
  expect(
    questionOf(
      "Which one?\nBoth work.\n- Red (Recommended): Loud\n- A: b: c\n- Blue: ",
    ),
  ).toEqual({
    title: "Which one?\nBoth work.",
    options: [
      {
        label: "Red",
        detail: "Loud",
        answer: "Red (Recommended)",
        recommended: true,
      },
      // Which colon ends the label is not known, so all of it is the answer.
      { label: "A", detail: "b: c", answer: "A: b: c", recommended: false },
      { label: "Blue", detail: "", answer: "Blue", recommended: false },
    ],
  });
  expect(questionOf("- Just text")).toEqual({
    title: "- Just text",
    options: [],
  });
});

it("reads a label of many spaces at once", () => {
  const label = `${" ".repeat(200_000)}x`;
  expect(questionOf(`Q\n- ${label}: d`).options[0]).toMatchObject({
    label,
    recommended: false,
  });
});

it("names a file within the folder of the work", () => {
  expect(splitPath("/home/dev/shop/web/src/a.ts", "./shop/")).toEqual({
    name: "a.ts",
    dir: "web/src",
  });
  expect(splitPath("C:\\work\\shop\\a.ts", "shop")).toEqual({
    name: "a.ts",
    dir: "",
  });
  expect(splitPath("/etc/a.ts", "shop")).toEqual({ name: "a.ts", dir: "/etc" });
});

describe("the timeline", () => {
  it("joins what came of a tool to it, and an answer to its question", () => {
    const steps = [
      step("step", "Edit a"),
      step("diff", "", { file: "a" }),
      step("output"),
      step("question", "Where?"),
      step("instruction", "Also lint"),
      step("bot_answer", "Here", { reason: "Guide" }),
      step("output"),
    ];
    const [edit, diff, output, question, instruction, answer, late] = steps;
    expect(entriesOf(steps)).toEqual([
      {
        kind: "tools",
        id: edit?.id,
        tools: [{ step: edit, output, edits: [diff] }],
      },
      {
        kind: "step",
        id: instruction?.id,
        step: instruction,
        about: null,
      },
      { kind: "step", id: answer?.id, step: answer, about: question },
      // Its tool came before what is shown.
      {
        kind: "tools",
        id: late?.id,
        tools: [{ step: null, output: late, edits: [] }],
      },
    ]);
  });

  it("leaves out what a plan has still to do", () => {
    const entries = entriesOf([
      step("step", "pending: Verify"),
      step("step", "in_progress: Edit"),
      step("step", "Read a"),
    ]);
    expect(entries.map(({ kind }) => kind)).toEqual(["step", "tools"]);
  });

  it("does not take a decision for the answer to a question", () => {
    const [question, denied] = [step("question", "?"), step("denied")];
    expect(entriesOf([question, denied])).toHaveLength(2);
  });
});
