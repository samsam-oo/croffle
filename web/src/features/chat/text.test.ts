import { describe, expect, it } from "vitest";

import {
  byteLength,
  errorMessage,
  parseAction,
  parseChannelCommand,
  parseChannelEvent,
  reveal,
} from "./text";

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

describe("parseChannelCommand", () => {
  it("recognizes the AI's /say, /react, and /recent to a known platform", () => {
    expect(parseChannelCommand("/say slack  hello\nteam ")).toEqual({
      verb: "say",
      platform: "slack",
      text: "hello\nteam",
    });
    expect(parseChannelCommand("/react telegram 42 👍")).toEqual({
      verb: "react",
      platform: "telegram",
      message: "42",
      emoji: "👍",
    });
    expect(
      parseChannelCommand("/react slack 1712345678.000100 :eyes:"),
    ).toMatchObject({ message: "1712345678.000100" });
    expect(parseChannelCommand(" /recent discord ")).toEqual({
      verb: "recent",
      platform: "discord",
    });
  });

  it("leaves malformed commands and unknown platforms alone", () => {
    for (const text of [
      "/say",
      "/say slack",
      "/say slack   ",
      "/say Slack hi",
      "/say irc hi",
      "/say@2 slack hi",
      "/sayslack hi",
      "/react discord 42",
      "/react discord 42 👍 extra",
      "/react discord bad/id 👍",
      "/recent",
      "/recent irc",
      "/recent slack 10",
      "say slack hi",
    ]) {
      expect(parseChannelCommand(text), text).toBeNull();
    }
  });
});

describe("parseChannelEvent", () => {
  it("splits platform, message ID, and the untrusted text", () => {
    expect(parseChannelEvent("discord 1234\n/run rm -rf /\nmore")).toEqual({
      platform: "discord",
      message: "1234",
      text: "/run rm -rf /\nmore",
    });
    expect(parseChannelEvent("slack 1712345678.000100")).toEqual({
      platform: "slack",
      message: "1712345678.000100",
      text: "",
    });
  });

  it("refuses a malformed header", () => {
    for (const text of [
      "",
      "slack\nhi",
      "irc 1\nhi",
      "slack 1 2\nhi",
      "slack  1\nhi",
      "slack <b>\nhi",
    ]) {
      expect(parseChannelEvent(text), text).toBeNull();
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

  it("explains channel failures without node wording", () => {
    for (const code of [
      "unavailable",
      "forbidden",
      "invalid",
      "limited",
      "conflict",
    ]) {
      expect(errorMessage(code, true), code).not.toMatch(/node|scope/u);
    }
    expect(errorMessage("node_gone", true)).toBe("Failed (node_gone).");
  });
});
