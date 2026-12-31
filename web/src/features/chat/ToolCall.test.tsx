import { create } from "@bufbuild/protobuf";
import { fireEvent, render, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { buildTimeline } from "./timeline";
import { ToolCall } from "./ToolCall";

const SELF = 3n;
const SESSION = 10n;

/** An event's kind, text, and when it was logged, 0 for unknown. */
type Logged = readonly [kind: string, text?: string, at?: number];

function events(...log: readonly Logged[]): ChatEvent[] {
  return log.map(([kind, text = "", at = 0], index) =>
    create(EventSchema, {
      cursor: BigInt(index + 1),
      kind,
      botId: 1n,
      sessionId: SESSION,
      text,
      actorId: SELF,
      createdAtMs: BigInt(at),
    }),
  );
}

/**
 * Renders the first tool call of a turn logged as `log`, after `ai_started`:
 * a disclosure when it has something to inspect, else a plain line.
 */
function show(log: readonly Logged[], clipped = false): HTMLElement {
  const tool = buildTimeline(events(["ai_started"], ...log), SESSION).find(
    (item) => item.type === "tool",
  );
  if (tool?.type !== "tool") {
    throw new Error("no tool call in the log");
  }
  const { container } = render(<ToolCall tool={tool} clipped={clipped} />);
  const { firstElementChild: call } = container;
  if (!(call instanceof HTMLElement)) {
    throw new Error("the tool call shows nothing");
  }
  return call;
}

function summary(details: HTMLElement): HTMLElement {
  const found = details.querySelector("summary");
  if (found === null) {
    throw new Error("no summary");
  }
  return found;
}

/** Opens the call if needed and returns what it shows below its line. */
function body(details: HTMLElement): HTMLElement {
  const line = summary(details);
  if (!details.hasAttribute("open")) {
    fireEvent.click(line);
  }
  const found = line.nextElementSibling;
  if (!(found instanceof HTMLElement)) {
    throw new Error("nothing below the summary");
  }
  expect(found).toBeVisible();
  return found;
}

/** The facts an opened call lists, as "label: value", in order. */
function facts(details: HTMLElement): string[] {
  return Array.from(
    body(details).querySelectorAll("dt"),
    (term) =>
      `${term.textContent}: ${term.nextElementSibling?.textContent ?? ""}`,
  );
}

/** The call is only the line `text`: nothing to open, focus, or hover for. */
function expectPlain(call: HTMLElement, text: string) {
  expect(call.textContent).toBe(text);
  expect(call.matches("details")).toBe(false);
  expect(
    call.querySelector("details, summary, button, a, [tabindex], [title]"),
  ).toBeNull();
  expect(call).not.toHaveAttribute("title");
}

/** The names the engine logs calls under, which are not commands anyone ran. */
const INTERNAL = /\/(?:run|read|write|computer|browser|frobnicate|say)\b/u;

/** Obviously fake private text, in a long command of several lines. */
const COMMAND = [
  "export DEPLOY_KEY=fake-secret-7f3a",
  `curl https://vault.example/${"long/".repeat(80)}?key=fake-secret-7f3a \\`,
  "  -o out\u200B.log",
].join("\n");
const OUTPUT = "token=fake-secret-7f3a\nConnected to vault.example\ndisk full";

/** Nothing of a shell command, its output, or how it is logged. */
function expectNoLeak() {
  // The entire page, titles and every other attribute included.
  expect(document.body.outerHTML).not.toMatch(
    /fake-secret|DEPLOY_KEY|curl|vault\.example|long\/|out\S*\.log|disk full|exit status|terminated|U\+200B|\u200B|\/(?:run|shell)\b/u,
  );
}

/** The call reads `line`, whole for a pointer too, and opens to `inside`. */
function expectOpens(call: HTMLElement, line: string, inside: string) {
  expect(summary(call).textContent).toBe(line);
  expect(summary(call)).toHaveAttribute("title", line);
  expect(call).not.toHaveAttribute("open");
  expect(body(call).textContent).toBe(inside);
}

describe("ToolCall", () => {
  it("says that images were sent", () => {
    expectPlain(
      show([
        ["ai_tool", "/images send"],
        ["result", "ok"],
      ]),
      "Showed pictures",
    );
  });

  it("names the platform of a connection tool, also when it fails", () => {
    expectPlain(
      show([
        ["ai_tool", "/slack reply"],
        ["result", "ok"],
      ]),
      "Replied on Slack",
    );
    expect(
      summary(
        show([
          ["ai_tool", "/webhook send"],
          ["error", "unavailable"],
        ]),
      ),
    ).toHaveTextContent(/^Couldn't post to webhook/u);
  });

  it.each([
    ["/discord history", "Reading older Discord messages…"],
    ["/slack thread", "Reading a Slack thread…"],
    ["/discord message", "Reading a Discord message…"],
    ["/slack around", "Reading nearby Slack messages…"],
    ["/slack search", "Searching Slack messages…"],
  ])("says that %s looks messages up", (action, doing) => {
    expectPlain(show([["ai_tool", action]]), doing);
  });

  it.each([
    ["/discord upload", "Uploading files to Discord…"],
    ["/slack attachments", "Listing Slack attachments…"],
    ["/discord read_file", "Reading a file from Discord…"],
    ["/slack rich", "Sending a rich message to Slack…"],
    ["/discord edit", "Editing a Discord message…"],
    ["/slack delete", "Deleting a Slack message…"],
    ["/discord pin", "Pinning a Discord message…"],
    ["/slack unpin", "Unpinning a Slack message…"],
    ["/discord link", "Linking a Discord message…"],
    ["/discord info", "Checking Discord channel details…"],
    ["/slack api", "Calling the Slack bot API…"],
  ])("labels the managed platform operation %s", (action, expected) => {
    expectPlain(show([["ai_tool", action]]), expected);
  });

  it.each([
    [
      "/job start",
      "Starting a background command…",
      "Started a background command",
    ],
    ["/job list", "Listing background commands…", "Listed background commands"],
    [
      "/job read",
      "Checking a background command…",
      "Checked a background command",
    ],
    [
      "/job stop",
      "Stopping a background command…",
      "Stopped a background command",
    ],
  ])("labels %s", (action, doing, done) => {
    expectPlain(show([["ai_tool", action]]), doing);
    expectPlain(
      show([
        ["ai_tool", action],
        ["result", "ok"],
      ]),
      done,
    );
  });

  it("reads an agent tool as what it does, then what it did", () => {
    expectPlain(show([["ai_tool", "/schedule now"]]), "Checking time…");
    // The engine logs only `ok`, which adds nothing to the line.
    expectPlain(
      show([
        ["ai_tool", "/schedule list"],
        ["result", "ok"],
      ]),
      "Listed schedules",
    );
  });

  it("names a failed tool call and keeps its error", async () => {
    const user = userEvent.setup();
    const details = show([
      ["ai_tool", "/schedule create"],
      ["error", "limited"],
    ]);
    expect(summary(details)).toHaveTextContent(/^Couldn't create schedule$/u);
    await user.click(summary(details));
    // Agent faults are worded for the request, not for a node.
    const error = within(details).getByText(/Over a limit/u);
    expect(error).toBeVisible();
    expect(details).not.toHaveTextContent("node");
  });

  it("reads the AI naming its chat as done, and a refused name as not named", async () => {
    const user = userEvent.setup();
    const named = show([
      ["ai_tool", "/chat title"],
      ["result", "ok"],
    ]);
    expectPlain(named, "Named chat");

    // A chat already named, by the user or an earlier call, refuses it.
    const refused = show([
      ["ai_tool", "/chat title"],
      ["error", "conflict"],
    ]);
    expect(summary(refused)).toHaveTextContent(/^Couldn't name chat$/u);
    await user.click(summary(refused));
    expect(within(refused).getByText(/something changed first/u)).toBeVisible();
  });

  it("reads a document call as done once the turn moves on, since only failures are logged", () => {
    const pending = show([["ai_tool", "/doc search"]]);
    expectPlain(pending, "Searching documents…");

    const done = show([
      ["ai_tool", "/doc search"],
      ["ai_tool", "/doc read"],
    ]);
    expectPlain(done, "Searched documents");

    // An ordinary document edit is never taken for a memory step.
    const edited = show([
      ["ai_tool", "/doc edit"],
      ["assistant", "Hi"],
    ]);
    expectPlain(edited, "Edited document");
  });

  it.each([
    ["/doc context", "Recalling memory…", "Recalled memory"],
    ["/memory read", "Reading memory…", "Read memory"],
    ["/memory edit", "Updating memory…", "Updated memory"],
    ["/memory link", "Linking to memory…", "Linked to memory"],
  ])(
    "says what %s does in a plain line, then what it did",
    (action, doing, done) => {
      expectPlain(show([["ai_tool", action]]), doing);
      // A document call logs no answer, the notes of a chat only `ok`.
      expectPlain(
        show([
          ["ai_tool", action],
          ["assistant", "Hi"],
        ]),
        done,
      );
      expectPlain(
        show([
          ["ai_tool", action],
          ["result", "ok"],
        ]),
        done,
      );
    },
  );

  it("says what an MCP change without an approval did only once it answered", () => {
    const change = ["ai_tool", "/manage change_mcp"] as const;
    expectPlain(show([change]), "Changing MCP servers…");
    expectPlain(show([change, ["result", "ok"]]), "Changed MCP servers");
    expect(summary(show([change, ["error", "conflict"]]))).toHaveTextContent(
      /^Couldn't change MCP servers$/u,
    );
    // Unlike a memory step, it always logs how it went.
    expectPlain(
      show([change, ["assistant", "Hi"]]),
      "Change MCP servers · no result",
    );
  });

  it("tells what a change of Croffle without an approval changed", async () => {
    const user = userEvent.setup();
    const label = '/manage node_name {"id":4,"name":"Studio"}';
    const details = show([
      ["ai_tool", label],
      ["result", "ok"],
    ]);
    expect(summary(details)).toHaveTextContent(
      "Changed Croffle settings Rename a node · Studio",
    );
    await user.click(summary(details));
    expect(facts(details)).toContain("Change: Rename a node · Studio");
    expect(facts(details).join()).toMatch(/Request: .*"id": 4/su);
    expect(details.outerHTML).not.toContain("/manage");

    const removed = '/manage change_mcp {"op":"remove","id":"ab"}';
    const refused = show([
      ["ai_tool", removed],
      ["error", "conflict"],
    ]);
    expect(summary(refused)).toHaveTextContent(
      "Couldn't change MCP servers Remove an MCP server",
    );
    expectPlain(
      show([
        ["ai_tool", "/manage nodes"],
        ["result", "ok"],
      ]),
      "Checked Croffle settings",
    );
    // What the engine never writes tells nothing.
    expectPlain(show([["ai_tool", "/manage nope {x}"]]), "Running action…");
  });

  it.each([
    ["/doc context", "Couldn't recall memory", "Recall memory"],
    ["/memory read", "Couldn't read memory", "Read memory"],
    ["/memory edit", "Couldn't update memory", "Update memory"],
    ["/memory link", "Couldn't link to memory", "Link to memory"],
    ["/room call", "Couldn't bring in others", "Bring in others"],
    ["/room call 2 30", "Couldn't bring in others", "Bring in others"],
  ])(
    "names %s plainly when it fails or its reply stops first",
    async (action, failure, base) => {
      const user = userEvent.setup();
      const failed = show([
        ["ai_tool", action],
        ["error", "forbidden"],
      ]);
      expect(summary(failed)).toHaveTextContent(
        new RegExp(`^${failure}$`, "u"),
      );
      await user.click(summary(failed));
      expect(within(failed).getByText(/Not allowed/u)).toBeVisible();
      expect(failed).not.toHaveTextContent(/SOUL|MEMORY|USER|document/u);

      const stopped = show([["ai_tool", action], ["ai_cancelled"]]);
      expectPlain(stopped, `${base} · stopped`);
    },
  );

  it("never claims a result that was not logged", () => {
    const details = show([
      ["ai_tool", "/read notes.txt"],
      ["ai_tool", "/doc read"],
      ["ai_delta", "Here it is."],
    ]);
    expect(summary(details).textContent).toBe(
      "Read file notes.txt · no result",
    );
    body(details);
    expect(details).not.toHaveTextContent("Output");
  });

  it.each([
    ["/doc read", "Read document"],
    ["/recent slack", "Read Slack room"],
    ["/schedule now", "Check time"],
  ])(
    "never reads %s as done when its reply was stopped or failed first",
    (action, base) => {
      const stopped = show([["ai_tool", action], ["ai_cancelled"]]);
      expectPlain(stopped, `${base} · stopped`);

      const failed = show([
        ["ai_tool", action],
        ["ai_failed", "unavailable"],
      ]);
      expectPlain(failed, `${base} · reply failed`);

      // A new turn starting means the one before was cut off.
      const cut = show([["ai_tool", action], ["ai_started"]]);
      expectPlain(cut, `${base} · reply failed`);
    },
  );

  it("keeps the whole line for a pointer when it is cut to fit", () => {
    const path = `${"/var/log/very/long/path/".repeat(8)}app.log`;
    const details = show([["ai_tool", `/read ${path}`]]);
    expect(summary(details)).toHaveAttribute("title", `Reading file… ${path}`);
    // The visible parts give way with an ellipsis instead of widening the chat.
    expect(within(summary(details)).getByText(path).parentElement).toHaveClass(
      "min-w-0",
      "truncate",
    );
  });

  it("shows no progress for a call whose end was not loaded", () => {
    const details = show([["ai_tool", "/schedule now"]], true);
    expectPlain(details, "Check time");
    expect(details.querySelector(".sign-in-spinner")).toBeNull();
  });

  it("reveals hidden characters on the line and in the exact path", () => {
    const details = show([
      ["ai_tool", "/read@2 no\u200Btes.txt"],
      ["result", ""],
    ]);
    expect(summary(details)).toHaveTextContent("Read file noU+200Btes.txt");
    expect(summary(details)).toHaveAttribute(
      "title",
      "Read file noU+200Btes.txt",
    );
    expect(body(details)).toHaveTextContent("noU+200Btes.txt");
    expect(body(details)).toHaveTextContent("No output");
    expect(details.outerHTML).not.toContain("\u200B");
  });

  it("shows a file the AI read, and what it holds, only once opened", async () => {
    const user = userEvent.setup();
    // What the file holds may look like an internal call; it stays exact.
    const held = '/computer@7 {"type":"screenshot"}';
    const details = show([
      ["ai_tool", "/read@2 audit.log"],
      ["result", held],
    ]);
    expect(details).not.toHaveAttribute("open");
    expect(summary(details).textContent).toBe("Read file audit.log");
    expect(within(details).queryByText(held)).toBeNull();

    await user.click(summary(details));
    const inside = body(details);
    expect(within(inside).getByText("audit.log")).toBeVisible();
    expect(within(inside).getByText(held)).toBeVisible();
    expect(inside).toHaveTextContent("Output");
    expect(details.outerHTML).not.toContain("/read");
    expect(details).not.toHaveTextContent(/node 2|for you/u);
  });

  it("shows the exact contents while a file is still written", () => {
    const details = show([["ai_tool", "/write@2 out.txt\nmake\n  check"]]);
    expect(summary(details)).toHaveTextContent(/^Writing file… out\.txt$/u);
    expect(within(body(details)).getByText(/make/u).textContent).toBe(
      "out.txt\nmake\n  check",
    );
    expect(details.outerHTML).not.toContain("/write");
  });

  it("keeps a file's path and contents", () => {
    const read = show([
      ["ai_tool", "/read@2 notes.txt"],
      ["result", "remember the milk"],
    ]);
    expect(summary(read)).toHaveTextContent(/^Read file notes\.txt$/u);
    expect(body(read)).toHaveTextContent("remember the milk");
    expect(read.outerHTML).not.toMatch(INTERNAL);

    const written = show([
      ["ai_tool", "/write@2 out.txt\nline one\nline two"],
      ["result", "wrote 17 bytes"],
    ]);
    expect(summary(written)).toHaveTextContent(/^Wrote file out\.txt$/u);
    expect(body(written)).toHaveTextContent("line one line two");
    expect(body(written)).toHaveTextContent("wrote 17 bytes");
    expect(written.outerHTML).not.toMatch(INTERNAL);
  });

  it("says a looked-at screen in words, never as the call behind it", () => {
    const action = '/computer@7 {"type":"screenshot"}';
    expectPlain(show([["ai_tool", action]]), "Checking the screen…");
    expectPlain(
      show([
        ["ai_tool", action],
        ["result", "Screen observed"],
      ]),
      "Checked the screen",
    );
  });

  it("explains why the engine refused to look at the screen", async () => {
    const user = userEvent.setup();
    const details = show([
      ["ai_tool", '/computer@7 {"type":"screenshot"}'],
      ["error", "forbidden"],
    ]);
    expect(summary(details)).toHaveTextContent(/^Couldn't check the screen$/u);
    await user.click(summary(details));
    expect(within(body(details)).getByText(/Not allowed/u)).toBeVisible();
    expect(details.outerHTML).not.toMatch(/\/computer|screenshot/u);
  });

  it.each([
    [
      '/computer@7 {"type":"screenshot"}',
      "Screen observation failed",
      "Couldn't check the screen",
    ],
    ["/browser@7 open", "Browser action failed", "Couldn't open a web page"],
    ["/browser open", "Browser action failed", "Couldn't open a web page"],
  ])(
    "reads %s as failed when its logged result says so",
    (action, result, line) => {
      expectPlain(
        show([
          ["ai_tool", action],
          ["result", result],
        ]),
        line,
      );
    },
  );

  it("marks a room's messages untrusted, also ones that read like a confirmation", () => {
    const details = show([
      ["ai_tool", "/recent slack"],
      ["result", "sent"],
    ]);
    expect(summary(details)).toHaveTextContent(/^Read Slack room$/u);
    expect(body(details)).toHaveTextContent("External, untrusted");
    expect(within(body(details)).getByText("sent")).toBeInTheDocument();
    expect(details).not.toHaveTextContent("Sent to the linked room");
  });

  // What a file holds can say anything.
  it.each([
    ["/read last.log", "error: disk full", "Read file last.log"],
    ["/read last.log", "Browser action failed", "Read file last.log"],
    ["/read last.log", "Command failed", "Read file last.log"],
    ["/read last.log", "Screen observation failed", "Read file last.log"],
    ["/read last.log", "MCP tool failed", "Read file last.log"],
  ])(
    "never takes the output of %s, %j, for a failure",
    (action, text, line) => {
      const details = show([
        ["ai_tool", action],
        ["result", text],
      ]);
      expect(summary(details).textContent).toBe(line);
      expect(body(details)).toHaveTextContent("Output");
      expect(body(details)).toHaveTextContent(text.replace("\n", " "));
      expect(body(details)).not.toHaveTextContent("Error ·");
    },
  );

  it("says why the node could not act on the screen", () => {
    const details = show([
      ["ai_tool", '/computer@7 {"type":"click","x":4321,"y":20}'],
      ["result", "error: computer use is not configured"],
    ]);
    expect(summary(details)).toHaveTextContent(
      /^Couldn't click on the screen$/u,
    );
    expect(body(details)).toHaveTextContent(
      "Error · computer use is not configured",
    );
    expect(details.outerHTML).not.toMatch(/\/computer|4321/u);
  });

  it.each([
    ['/computer {"type":"type","text":"vault"}', "Typed text"],
    ['/computer@7 {"type":"key","key":"vault"}', "Pressed a key"],
    ['/computer {"type":"list_windows","app":"vault"}', "Checked open windows"],
    ["/browser@7 fill", "Filled in a field on the web page"],
    ["/browser@7 new_tab", "Opened a browser tab"],
    ["/browser type", "Typed on the web page"],
    ["/browser@7 select", "Chose an option on the web page"],
    ["/browser steps", "Worked on the web page"],
    ["/browser script", "Ran a browser script"],
    ["/browser new_tab", "Opened a browser tab"],
  ])("names what %s did without its input or answer", (action, line) => {
    expectPlain(
      show([
        ["ai_tool", action],
        ["result", "typed vault"],
      ]),
      line,
    );
  });

  it.each([
    ['/computer@7 {"type":"vault","x":1}', "computer"],
    ['/computer@7 {"type":"vault', "computer"],
    ['/computer@7 {"type":["screenshot"],"note":"vault"}', "computer"],
    ['/computer@7 {"type":"constructor","note":"vault"}', "computer"],
    ['/computer@7 {"note":"vault"}', "computer"],
    ["/browser@7 vault", "browser"],
    ["/browser vault", "browser"],
    ["/browser@7 constructor", "browser"],
    ['/browser@7 {"type":"open","url":"https://vault.example"}', "browser"],
    ["/computer vault", "action"],
    ["/frobnicate vault", "action"],
  ])("keeps the unknown or malformed %s out of sight", (action, noun) => {
    const done = noun === "action" ? "Ran" : "Used";
    const base = noun === "action" ? "Run" : "Use";
    expectPlain(
      show([
        ["ai_tool", action],
        ["result", "ok"],
      ]),
      `${done} ${noun}`,
    );

    const refused = show([
      ["ai_tool", action],
      ["error", "invalid"],
    ]);
    expect(summary(refused).textContent).toBe(
      `Couldn't ${base.toLowerCase()} ${noun}`,
    );
    const stopped = show([["ai_tool", action], ["ai_cancelled"]]);
    expectPlain(stopped, `${base} ${noun} · stopped`);
    body(refused);
    // Neither the opened call nor its title or other attributes hold it.
    for (const call of [refused, stopped]) {
      expect(call.outerHTML).not.toMatch(/vault|constructor/u);
      expect(call.outerHTML).not.toMatch(INTERNAL);
    }
  });

  it("keeps an answer to an unknown action, but not the action", () => {
    const details = show([
      ["ai_tool", "/frobnicate vault"],
      ["result", "42 frobs"],
    ]);
    expect(summary(details)).toHaveTextContent(/^Ran action$/u);
    expect(body(details)).toHaveTextContent("42 frobs");
    expect(details.outerHTML).not.toMatch(/frobnicate|vault/u);
  });
});

describe("ToolCall with what the engine logs about it", () => {
  const AT = 1_798_000_000_000;

  it("tells pages of a service's tools apart and opens to the facts", async () => {
    const user = userEvent.setup();
    const details = show([
      ["ai_tool", '/mcp tools {"service":"Gmail","page":2}', AT],
      ["result", "ok", AT + 640],
    ]);
    const line = "Listed MCP tools Gmail · page 2";
    expect(summary(details).textContent).toBe(line);
    expect(summary(details)).toHaveAttribute("title", line);
    expect(details).not.toHaveAttribute("open");
    await user.click(summary(details));
    expect(within(body(details)).getByText("640 ms")).toBeVisible();
    expect(facts(details)).toEqual([
      "Action: List MCP tools",
      "Service: Gmail",
      "Page: 2",
      "Status: Done",
      "Time: 640 ms",
    ]);
    // Only the facts: neither the label as logged nor the result.
    expect(body(details)).not.toHaveTextContent("Output");
    expect(details.outerHTML).not.toMatch(/\/mcp|[{}]/u);
  });

  it("says that a page follows one whose number is not known", () => {
    const details = show([
      ["ai_tool", '/mcp tools {"service":"Gmail","continued":true}'],
      ["result", "ok"],
    ]);
    expect(summary(details).textContent).toBe(
      "Listed MCP tools Gmail · continued",
    );
    expect(facts(details)).toContain("Page: Continued from an earlier one");
  });

  it.each<
    [state: string, after: readonly Logged[], line: string, status: string]
  >([
    ["runs", [], "Calling MCP tool… Gmail · GMAIL_FETCH_EMAILS", "Running"],
    [
      "answered",
      [["result", "ok"]],
      "Called MCP tool Gmail · GMAIL_FETCH_EMAILS",
      "Done",
    ],
    [
      "failed by itself",
      [["result", "MCP tool failed"]],
      "MCP tool failed Gmail · GMAIL_FETCH_EMAILS",
      "Failed",
    ],
    [
      "was refused",
      [["error", "forbidden"]],
      "Couldn't call MCP tool Gmail · GMAIL_FETCH_EMAILS",
      "Failed",
    ],
    [
      "was stopped",
      [["ai_cancelled"]],
      "Call MCP tool Gmail · GMAIL_FETCH_EMAILS · stopped",
      "Stopped",
    ],
  ])("names the MCP tool that %s", (_state, after, line, status) => {
    const details = show([
      ["ai_tool", '/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}'],
      ...after,
    ]);
    expect(summary(details).textContent).toBe(line);
    expect(facts(details)).toEqual([
      "Action: Call MCP tool",
      "Service: Gmail",
      "Tool: GMAIL_FETCH_EMAILS",
      `Status: ${status}`,
    ]);
    expect(body(details)).not.toHaveTextContent("Output");
  });

  it("says that a query reads a result of the service again", () => {
    const details = show([
      ["ai_tool", '/mcp query {"service":"Gmail"}'],
      ["result", "ok"],
    ]);
    expect(summary(details).textContent).toBe("Read MCP result Gmail");
    expect(facts(details)).toEqual([
      "Action: Read MCP result",
      "Service: Gmail",
      "Status: Done",
    ]);
  });

  it("reads an MCP tool's own failure as one also without its name", () => {
    expectPlain(
      show([
        ["ai_tool", "/mcp call"],
        ["result", "MCP tool failed"],
      ]),
      "MCP tool failed",
    );
  });

  it("keeps the reason of a refused call below its facts", () => {
    const details = show([
      ["ai_tool", '/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}'],
      ["error", "limited"],
    ]);
    expect(body(details)).toHaveTextContent(
      /Status\s*Failed\s*Error · Over a limit/u,
    );
  });

  it.each([
    ["/memory read", "soul", "Read memory", "Personality"],
    ["/memory edit", "user", "Updated memory", "Your profile"],
    ["/memory read", "memory", "Read memory", "Long-term memory"],
    ["/memory edit", "thread", "Updated memory", "This chat's notes"],
    ["/doc context", "context", "Recalled memory", "Bot context"],
  ])("says in words what %s of %s is about", (action, scope, done, name) => {
    const details = show([
      ["ai_tool", `${action} {"scope":"${scope}"}`],
      ["result", "ok"],
    ]);
    expect(summary(details).textContent).toBe(`${done} ${name}`);
    expect(facts(details)).toContain(`Memory: ${name}`);
  });

  it("shows the web query and sources without timing the log writes", () => {
    const details = show([
      [
        "ai_tool",
        '/web search {"query":"서울 날씨","sources":["example.com","www.example.org"]}',
        AT,
      ],
      ["result", "ok", AT],
    ]);
    expect(summary(details).textContent).toBe("Searched the web 서울 날씨");
    expect(facts(details)).toEqual([
      "Action: Search the web",
      "Query: 서울 날씨",
      "Sources: example.com, www.example.org",
      "Status: Done",
    ]);
    expect(details.outerHTML).not.toMatch(/\/web|[{}]|href=/u);
  });

  it("names the page's site even when the provider could not read it", () => {
    const call = [
      "ai_tool",
      '/web read {"sources":["example.com"]}',
      AT,
    ] as const;
    const failed = show([call, ["error", "unavailable", AT + 10]]);
    expect(summary(failed).textContent).toBe(
      "Couldn't read a web page example.com",
    );
    expect(facts(failed)).toEqual([
      "Action: Read a web page",
      "Sources: example.com",
      "Status: Failed",
    ]);
    expect(body(failed)).toHaveTextContent("Unavailable. Try again shortly.");
    expect(summary(show([call, ["result", "ok"]])).textContent).toBe(
      "Read a web page example.com",
    );
  });

  it("keeps web steps plain without safe details or a known result", () => {
    expectPlain(show([["ai_tool", "/web search"]]), "Searching the web…");
    expectPlain(
      show([
        ["ai_tool", '/web search {"query":"unsafe@example.com"}', AT],
        ["result", "ok", AT],
      ]),
      "Searched the web",
    );
    for (const kind of ["result", "error"]) {
      expectPlain(
        show([
          ["ai_tool", "/web read not JSON"],
          [kind, '{"body":"private"}'],
        ]),
        "Couldn't read a web page",
      );
    }
  });

  it("names the site a browser step was on, also when it failed", () => {
    const action = '/browser@3 open {"host":"example.com"}';
    const opened = show([
      ["ai_tool", action],
      ["result", "Browser action done"],
    ]);
    expect(summary(opened).textContent).toBe("Opened a web page example.com");
    expect(facts(opened)).toEqual([
      "Action: Open a web page",
      "Site: example.com",
      "Status: Done",
    ]);
    const failed = show([
      ["ai_tool", action],
      ["result", "Browser action failed"],
    ]);
    expect(summary(failed).textContent).toBe(
      "Couldn't open a web page example.com",
    );
    expect(facts(failed)).toContain("Status: Failed");
  });

  it.each([
    [0, "<1 ms"],
    [999, "999 ms"],
    [2340, "2.3 s"],
    [59_960, "1 min 0 s"],
    [125_400, "2 min 5 s"],
  ])("tells that a command took %i ms, and nothing of it", (ms, time) => {
    const details = show([
      ["ai_tool", "/shell status", AT],
      ["result", "Command succeeded", AT + ms],
    ]);
    expect(summary(details).textContent).toBe("Checked Git status");
    expect(facts(details)).toEqual([
      "Action: Check Git status",
      "Status: Done",
      `Time: ${time}`,
    ]);
    expectNoLeak();
  });
});

describe("ToolCall of a shell command", () => {
  it.each([
    ["tests", "Running tests…", "Ran tests", "Tests failed"],
    ["build", "Building the project…", "Built the project", "Build failed"],
    ["lint", "Running lint checks…", "Ran lint checks", "Lint checks failed"],
    [
      "status",
      "Checking Git status…",
      "Checked Git status",
      "Git status check failed",
    ],
    [
      "diff",
      "Reviewing changes…",
      "Reviewed changes",
      "Review of changes failed",
    ],
    ["search", "Searching files…", "Searched files", "File search failed"],
    ["list", "Listing files…", "Listed files", "File listing failed"],
    ["command", "Running a command…", "Ran a command", "Command failed"],
  ])("says how /shell %s went in a plain line", (op, doing, done, failure) => {
    const call = ["ai_tool", `/shell ${op}`] as const;
    expectPlain(show([call]), doing);
    expectPlain(show([call, ["result", "Command succeeded"]]), done);
    expectPlain(show([call, ["result", "Command failed"]]), failure);
  });

  it("says what a command was for, and its programs once opened", () => {
    const at = 1_798_000_000_000;
    const details = show([
      [
        "ai_tool",
        '/shell command {"purpose":"웹 의존성 설치","programs":["pnpm install","git commit"],"more":true}',
        at,
      ],
      ["result", "Command succeeded", at + 1500],
    ]);
    const line = "Ran a command 웹 의존성 설치";
    expect(summary(details).textContent).toBe(line);
    expect(summary(details)).toHaveAttribute("title", line);
    expect(
      within(summary(details)).getByText("웹 의존성 설치"),
    ).not.toHaveClass("font-mono");
    expect(details).not.toHaveAttribute("open");
    // "Run a command" would add nothing to these.
    expect(facts(details)).toEqual([
      "Purpose: 웹 의존성 설치",
      "Programs: pnpm install, git commit, …",
      "Status: Done",
      "Time: 1.5 s",
    ]);
    expect(
      within(body(details)).getByText("pnpm install, git commit, …"),
    ).toHaveClass("font-mono");
    expect(details.outerHTML).not.toMatch(/\/shell|[{}]/u);
  });

  it.each([
    ['{"programs":["pnpm install","git commit"]}', "pnpm install, git commit"],
    ['{"programs":["curl"],"more":true}', "curl, …"],
  ])("names the programs of %s without a purpose", (json, programs) => {
    const details = show([
      ["ai_tool", `/shell command ${json}`],
      ["result", "Command succeeded"],
    ]);
    expect(summary(details).textContent).toBe(`Ran a command ${programs}`);
    expect(summary(details)).toHaveAttribute(
      "title",
      `Ran a command ${programs}`,
    );
    expect(within(summary(details)).getByText(programs)).toHaveClass(
      "font-mono",
    );
    expect(facts(details)).toEqual([`Programs: ${programs}`, "Status: Done"]);
  });

  it.each<[state: string, after: readonly Logged[], line: string]>([
    ["runs", [], "Running tests… Check the login"],
    ["failed", [["result", "Command failed"]], "Tests failed Check the login"],
    [
      "was refused",
      [["error", "unavailable"]],
      "Couldn't run tests Check the login",
    ],
    ["was stopped", [["ai_cancelled"]], "Run tests Check the login · stopped"],
    [
      "overlapped another",
      [
        ["ai_tool", '/shell command {"programs":["rm"]}'],
        ["result", "Command failed"],
        ["result", "Command succeeded"],
        ["assistant", "Done."],
      ],
      "Ran tests Check the login · outcome unknown",
    ],
  ])("keeps what a command that %s was for", (_state, after, line) => {
    const details = show([
      ["ai_tool", '/shell tests {"purpose":"Check the login"}'],
      ...after,
    ]);
    expect(summary(details).textContent).toBe(line);
    expect(summary(details)).toHaveAttribute("title", line);
    // Its kind says more than that it was a command.
    expect(facts(details).slice(0, 2)).toEqual([
      "Action: Run tests",
      "Purpose: Check the login",
    ]);
  });

  it("shows a purpose as written, never as markup", () => {
    const purpose = "Fix **bold** `code` <b>tag</b> [l](x)";
    const details = show([
      ["ai_tool", `/shell command ${JSON.stringify({ purpose })}`],
      ["result", "Command succeeded"],
    ]);
    expect(summary(details).textContent).toBe(`Ran a command ${purpose}`);
    expect(facts(details)).toContain(`Purpose: ${purpose}`);
    expect(details.querySelector("b, strong, code, a")).toBeNull();
  });

  it.each([
    `{"purpose":"Clean fake-secret`,
    `{"purpose":"Clean fake-secret\u200B"}`,
    `{"purpose":"${"fake-secret ".repeat(21)}end"}`,
    `{"purpose":"Clean up","more":true}`,
    `{"purpose":"Clean up","command":"curl fake-secret"}`,
    `{"purpose":"Clean up","programs":["curl https://vault.example"]}`,
  ])("shows nothing of the untrustworthy details %j", (json) => {
    const call = ["ai_tool", `/shell command ${json}`] as const;
    expectPlain(show([call]), "Running a command…");
    expectPlain(show([call, ["result", "Command failed"]]), "Command failed");
    expect(document.body).not.toHaveTextContent("Clean up");
    expectNoLeak();
  });

  it("says what is known when the command was refused or its end is not known", () => {
    const call = ["ai_tool", "/shell tests"] as const;
    expectOpens(
      show([call, ["error", "forbidden"]]),
      "Couldn't run tests",
      "Error · Not allowed. The node does not grant the scope this action needs.",
    );
    expectPlain(
      show([call, ["result", "Command finished"]]),
      "Ran tests · outcome unknown",
    );
    expectPlain(show([call, ["ai_cancelled"]]), "Run tests · stopped");
    expectPlain(show([call], true), "Run tests");
    expectNoLeak();
  });

  // Older logs still hold the command and its output.
  it.each<
    [
      state: string,
      after: readonly (readonly [string, string?])[],
      line: string,
    ]
  >([
    ["running", [], "Running a command…"],
    ["done", [["result", `${OUTPUT}\n[exit status 0]`]], "Ran a command"],
    [
      "failed after printing a success",
      [["result", `[exit status 0]\n${OUTPUT}\n[exit status 127]`]],
      "Command failed",
    ],
    [
      "killed",
      [["result", `${OUTPUT}\n[terminated by signal 9]`]],
      "Command failed",
    ],
    ["not run by the node", [["result", `error: ${OUTPUT}`]], "Command failed"],
    [
      "over, with only its output saying so",
      [["result", `[exit status 0]\n${OUTPUT}`]],
      "Ran a command · outcome unknown",
    ],
    [
      "refused for a reason that is no fault code",
      [["error", OUTPUT]],
      "Couldn't run a command",
    ],
    ["stopped", [["ai_cancelled"]], "Run a command · stopped"],
  ])(
    "hides a private command and its output in an old log: %s",
    (_state, after, line) => {
      expectPlain(show([["ai_tool", `/run@2 ${COMMAND}`], ...after]), line);
      expectNoLeak();
    },
  );

  it.each([
    `/run@0 ${COMMAND}`,
    `/run@${COMMAND}`,
    `/shell tests ${COMMAND}`,
    `/shell@2 ${COMMAND}`,
    "/shell constructor",
  ])("reads the malformed %j as some command, and hides it", (action) => {
    expectPlain(show([["ai_tool", action]]), "Running a command…");
    const done = show([
      ["ai_tool", action],
      ["result", OUTPUT],
    ]);
    expectPlain(done, "Ran a command · outcome unknown");
    expect(document.body.outerHTML).not.toContain("constructor");
    expectNoLeak();
  });
});
