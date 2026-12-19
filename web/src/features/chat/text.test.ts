import { describe, expect, it } from "vitest";

import { byteLength, errorMessage, parseAction, reveal } from "./text";

describe("parseAction", () => {
  it("recognizes the node actions the engine runs", () => {
    expect(parseAction("/run ls -la")).toEqual({
      verb: "run",
      node: null,
      target: "ls -la",
      contents: null,
    });
    expect(parseAction("  /read@007 notes.txt")).toEqual({
      verb: "read",
      node: "7",
      target: "notes.txt",
      contents: null,
    });
    expect(parseAction("/write@2 out.txt\nline one\nline two")).toEqual({
      verb: "write",
      node: "2",
      target: "out.txt",
      contents: "line one\nline two",
    });
    expect(parseAction('/computer {"type":"click"}')).toMatchObject({
      verb: "computer",
      target: '{"type":"click"}',
    });
  });

  it("treats everything else as plain chat", () => {
    for (const text of [
      "run ls",
      "please /run ls",
      "/run",
      "/run   ",
      "/runs ls",
      "/run@0 ls",
      "/run@x ls",
      "/run@-1 ls",
      "/read a\nb",
      "/write out.txt",
      "/computer click",
    ]) {
      expect(parseAction(text), text).toBeNull();
    }
  });
});

describe("reveal", () => {
  it("shows bidirectional, zero-width, and control characters as code points", () => {
    expect(reveal("rm -rf \u202Etxt.exe\u200B\u0007")).toEqual([
      { hidden: false, text: "rm -rf " },
      { hidden: true, code: "U+202E" },
      { hidden: false, text: "txt.exe" },
      { hidden: true, code: "U+200B" },
      { hidden: true, code: "U+0007" },
    ]);
  });

  it("keeps newlines, tabs, and emoji joiners in prose", () => {
    const family = "\u{1F468}\u200D\u{1F469}";
    expect(reveal(`a\tb\n${family}`)).toEqual([
      { hidden: false, text: `a\tb\n${family}` },
    ]);
  });

  it("reveals joiners in strict mode", () => {
    expect(reveal("r\u200Dm", true)).toEqual([
      { hidden: false, text: "r" },
      { hidden: true, code: "U+200D" },
      { hidden: false, text: "m" },
    ]);
  });
});

describe("byteLength", () => {
  it("counts UTF-8 bytes, not characters", () => {
    expect(byteLength("abc")).toBe(3);
    expect(byteLength("é")).toBe(2);
    expect(byteLength("\u{1F600}")).toBe(4);
  });
});

describe("errorMessage", () => {
  it("keeps unknown codes visible", () => {
    expect(errorMessage("node_gone")).toBe("Failed (node_gone).");
    expect(errorMessage("forbidden")).toMatch(/scope/u);
  });
});
