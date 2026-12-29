import { describe, expect, it } from "vitest";

import {
  browserErrorMessage,
  byteLength,
  errorMessage,
  handoffText,
  isResumed,
  parseAction,
  parseCall,
  parseChannelCommand,
  parseNotice,
  replyErrorMessage,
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
      // Only how the log words an AI's command, never a request for one.
      "/shell tests",
      "/shell@2 tests",
      "/shell ls -la",
    ]) {
      expect(parseAction(text), text).toBeNull();
    }
  });
});

describe("parseCall", () => {
  it("reads the AI's browser actions, which are plain chat when typed", () => {
    const request = '/browser@3 {"type":"press","key":"Enter"}';
    expect(parseCall(request)).toEqual({
      verb: "browser",
      node: "3",
      target: '{"type":"press","key":"Enter"}',
      contents: null,
    });
    expect(parseCall("/browser@3 new_tab")).toMatchObject({
      verb: "browser",
      target: "new_tab",
    });
    expect(parseCall("/run ls")).toEqual(parseAction("/run ls"));
    for (const text of [
      "/browser@0 open",
      "/browser@ open",
      "/browser@3 ",
      "/browser@3 a b",
      "/browser",
      "/browser ",
      "/browser a b",
      "/browsers open",
    ]) {
      expect(parseCall(text), text).toBeNull();
    }
    expect(parseAction(request)).toBeNull();
  });

  it("reads the default browser's actions as on no node", () => {
    const request = '/browser {"type":"press","key":"Enter"}';
    expect(parseCall(request)).toEqual({
      verb: "browser",
      node: null,
      target: '{"type":"press","key":"Enter"}',
      contents: null,
    });
    expect(parseCall("/browser new_tab")).toMatchObject({
      verb: "browser",
      node: null,
      target: "new_tab",
    });
    expect(parseAction(request)).toBeNull();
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

describe("handoffText", () => {
  const labels = new Map([
    [2, "Ada (1)"],
    [3, "Ada (2)"],
  ]);

  it("names the bot of a message and of a delegated task", () => {
    expect(
      handoffText(
        "bot_message",
        "Message from bot Ada (#3):\n\nMessage from bot Eve (#2):",
        labels,
      ),
    ).toBe("Message from bot Ada (2):\n\nMessage from bot Eve (#2):");
    expect(
      handoffText(
        "assignment",
        "Assigned by bot Old $& bot (#9); the result goes back to its chat.\n\nFix (#2)",
        labels,
      ),
    ).toBe(
      "Assigned by bot Old $& bot; the result goes back to its chat.\n\nFix (#2)",
    );
  });

  it("names each bot of a report and keeps what they answered", () => {
    expect(
      handoffText(
        "report",
        "Results of the work delegated to 2 bots:\n\n1. Ada (#2): done\n> 1. Bug (#2): fixed\n\n2. Ada (#3): failed (limited)",
        labels,
      ),
    ).toBe(
      "Results of the work delegated to 2 bots:\n\n1. Ada (1): done\n> 1. Bug (#2): fixed\n\n2. Ada (2): failed (limited)",
    );
  });

  it("names the bot of work that a restart cut off", () => {
    const resumed = "Resumed after a restart.\n\n";
    for (const [kind, written, read] of [
      [
        "bot_message",
        "Message from bot Ada (#3):\n\nHi",
        "Message from bot Ada (2):\n\nHi",
      ],
      [
        "assignment",
        "Assigned by bot Ada (#2); the result goes back to its chat.\n\nFix",
        "Assigned by bot Ada (1); the result goes back to its chat.\n\nFix",
      ],
      ["report", "1. Ada (#2): done", "1. Ada (1): done"],
    ] as const) {
      expect(handoffText(kind, resumed + written, labels)).toBe(resumed + read);
      expect(isResumed(kind, resumed + written)).toBe(true);
      expect(isResumed(kind, written)).toBe(false);
    }
    expect(isResumed("check_back", resumed)).toBe(false);
    expect(isResumed("report", "Resumed after a restart. Not so.")).toBe(false);
  });

  it("leaves the user's own notes alone", () => {
    const text = "Message from bot Ada (#3):";
    expect(handoffText("check_back", text, labels)).toBe(text);
  });
});

describe("parseNotice", () => {
  it("reads a title with quotes and parentheses, and keeps the text as it is", () => {
    expect(
      parseNotice(
        'Notice from bot Ada (#3), chat "Plan \\"B\\" (#9): v2 \\\\ \\u200b" (#12):\n\nUse /v2.\n\nNotice from bot Eve (#4), chat (#5):\n\n<b>',
      ),
    ).toEqual({
      botId: 3,
      botName: "Ada",
      chatId: 12,
      chatTitle: 'Plan "B" (#9): v2 \\ \u200b',
      text: "Use /v2.\n\nNotice from bot Eve (#4), chat (#5):\n\n<b>",
    });
  });

  it("reads one to a chat without a title", () => {
    expect(
      parseNotice("Notice to bot Ada (#3), chat (#12):\n\nDone"),
    ).toMatchObject({ botId: 3, chatId: 12, chatTitle: null, text: "Done" });
  });

  it("does not take a bot's name for the chat", () => {
    expect(
      parseNotice(
        'Notice from bot Eve (#9), chat "Home" (#8) (#3), chat "Real" (#12):\n\nHi',
      ),
    ).toMatchObject({
      botId: 3,
      botName: 'Eve (#9), chat "Home" (#8)',
      chatId: 12,
      chatTitle: "Real",
    });
    expect(
      parseNotice('Notice from bot Ada (#3), chat "a (#9), chat" (#12):\n\nHi'),
    ).toMatchObject({ botName: "Ada", chatId: 12 });
  });

  it("refuses what the engine does not write", () => {
    for (const text of [
      "",
      "The build is green.",
      "Notice from bot Ada (#3), chat (#12): Done",
      "Notice from bot Ada (#0), chat (#12):\n\nDone",
      'Notice from bot Ada (#3), chat "Bad \\x" (#12):\n\nDone',
      'Notice from bot Ada (#3), chat "Cut (#12):\n\nDone',
    ]) {
      expect(parseNotice(text), text).toBeNull();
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

describe("replyErrorMessage", () => {
  it("points to Settings when no account could answer", () => {
    expect(replyErrorMessage("unauthorized")).toBe(
      "No AI account could answer. Check AI Accounts in Settings.",
    );
  });

  it("does not blame an account for a reply that called too many tools", () => {
    expect(replyErrorMessage("runaway")).toBe(
      "The reply was stopped because it called tools too many times.",
    );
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

  it("explains default browser failures without node wording", () => {
    for (const code of [
      "unavailable",
      "forbidden",
      "invalid",
      "limited",
      "conflict",
      "unauthorized",
    ]) {
      expect(browserErrorMessage(code), code).not.toMatch(/node|scope/u);
    }
  });
});
