import { create } from "@bufbuild/protobuf";
import { render, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { buildTimeline } from "./timeline";
import { ToolCall } from "./ToolCall";

const SELF = 3n;
const SESSION = 10n;

function events(...log: readonly (readonly [string, string?])[]): ChatEvent[] {
  return log.map(([kind, text = ""], index) =>
    create(EventSchema, {
      cursor: BigInt(index + 1),
      kind,
      botId: 1n,
      sessionId: SESSION,
      text,
      actorId: SELF,
    }),
  );
}

/**
 * Renders the first tool call of a turn logged as `log`, after `ai_started`:
 * a disclosure when it has something to inspect, else a plain line.
 */
function show(
  log: readonly (readonly [string, string?])[],
  clipped = false,
): HTMLElement {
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

/** What opening the call shows below its line. */
function body(details: HTMLElement): HTMLElement {
  const found = summary(details).nextElementSibling;
  if (!(found instanceof HTMLElement)) {
    throw new Error("nothing below the summary");
  }
  return found;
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
      expect(summary(stopped)).toHaveTextContent(
        new RegExp(`^${base} · stopped$`, "u"),
      );
    },
  );

  it("never claims a result that was not logged", () => {
    const details = show([
      ["ai_tool", "/read notes.txt"],
      ["ai_tool", "/doc read"],
    ]);
    expect(summary(details).textContent).toBe(
      "Read file notes.txt · no result",
    );
    expect(details).toHaveTextContent("No result was recorded.");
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
      expect(summary(stopped)).toHaveTextContent(
        new RegExp(`^${base} · stopped$`, "u"),
      );
      expect(stopped).toHaveTextContent(
        "The reply was stopped before a result was recorded.",
      );
      expect(stopped).not.toHaveTextContent("Done");

      const failed = show([
        ["ai_tool", action],
        ["ai_failed", "unavailable"],
      ]);
      expect(summary(failed)).toHaveTextContent(
        new RegExp(`^${base} · reply failed$`, "u"),
      );
      expect(failed).toHaveTextContent(
        "The reply failed before a result was recorded.",
      );

      // A new turn starting means the one before was cut off.
      const cut = show([["ai_tool", action], ["ai_started"]]);
      expect(summary(cut)).toHaveTextContent(
        new RegExp(`^${base} · reply failed$`, "u"),
      );
    },
  );

  it("keeps the whole line for a pointer when it is cut to fit", () => {
    const path = `${"/var/log/very/long/path/".repeat(8)}app.log`;
    const details = show([["ai_tool", `/read ${path}`]]);
    expect(summary(details)).toHaveAttribute("title", `Reading file… ${path}`);
    // The visible parts give way with an ellipsis instead of widening the chat.
    expect(within(summary(details)).getByText(path)).toHaveClass(
      "min-w-0",
      "truncate",
    );
  });

  it("shows no progress for a call whose end was not loaded", () => {
    const details = show([["ai_tool", "/schedule now"]], true);
    expect(summary(details)).toHaveTextContent(/^Check time$/u);
    expect(details).toHaveTextContent(
      "Its result is past the loaded messages.",
    );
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
    const inside = body(details);
    expect(inside).not.toBeVisible();

    await user.click(summary(details));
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
    expect(summary(stopped).textContent).toBe(`${base} ${noun} · stopped`);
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

  it("opens to what is known when the command was refused or its end is not known", () => {
    const call = ["ai_tool", "/shell tests"] as const;
    expectOpens(
      show([call, ["error", "forbidden"]]),
      "Couldn't run tests",
      "Error · Not allowed. The node does not grant the scope this action needs.",
    );
    expectOpens(
      show([call, ["result", "Command finished"]]),
      "Ran tests · outcome unknown",
      "The command finished, but whether it succeeded was not recorded.",
    );
    expectOpens(
      show([call, ["ai_cancelled"]]),
      "Run tests · stopped",
      "The reply was stopped before a result was recorded.",
    );
    expectOpens(
      show([call], true),
      "Run tests",
      "Its result is past the loaded messages.",
    );
    expectNoLeak();
  });

  // Older logs still hold the command and its output.
  it.each<
    [
      state: string,
      after: readonly (readonly [string, string?])[],
      line: string,
      inside?: string,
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
      "The command finished, but whether it succeeded was not recorded.",
    ],
    [
      "refused for a reason that is no fault code",
      [["error", OUTPUT]],
      "Couldn't run a command",
    ],
    [
      "stopped",
      [["ai_cancelled"]],
      "Run a command · stopped",
      "The reply was stopped before a result was recorded.",
    ],
  ])(
    "hides a private command and its output in an old log: %s",
    (_state, after, line, inside) => {
      const call = show([["ai_tool", `/run@2 ${COMMAND}`], ...after]);
      if (inside === undefined) {
        expectPlain(call, line);
      } else {
        expectOpens(call, line, inside);
      }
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
    expect(summary(done).textContent).toBe("Ran a command · outcome unknown");
    expect(document.body.outerHTML).not.toContain("constructor");
    expectNoLeak();
  });
});
