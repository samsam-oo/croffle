import { create } from "@bufbuild/protobuf";
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import type { ComponentProps } from "react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import * as domainRpc from "../connection/domainRpc";
import { setLocale } from "../../i18n";
import { pressTwice } from "../../test/press";
import { PNG } from "../../test/socket";
import { Button, focusQuietly, Input } from "../../ui";
import type {
  Bot,
  ChatEvent,
  ChatRoom,
  Engine,
  PendingSend,
} from "../connection";
import { JobStore } from "../jobs/store";
import { JobsContext } from "../jobs/useJobs";
import { navigate, ProfileContext } from "../shell/navigation";
import { Conversation } from "./Conversation";

/** Tells whose avatar it is, however it looks. */
vi.mock(import("../bots/BotAvatar"), async (importOriginal) => {
  const { BotAvatar } = await importOriginal();
  return {
    BotAvatar: (props: ComponentProps<typeof BotAvatar>) => (
      <span data-avatar={props.name}>
        <BotAvatar {...props} />
      </span>
    ),
  };
});

const SELF = 3n;
const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

let cursor = 0n;

function event(
  kind: string,
  fields: {
    text?: string;
    actorId?: bigint;
    approvalId?: bigint;
    sessionId?: bigint;
    botId?: bigint;
    /** Local time it was logged, in milliseconds; 0 for unknown. */
    at?: number;
    imageCount?: number;
    callId?: bigint;
  } = {},
): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    botId: fields.botId ?? 1n,
    sessionId: fields.sessionId ?? bot.sessionId,
    text: fields.text ?? "",
    approvalId: fields.approvalId ?? 0n,
    callId: fields.callId ?? 0n,
    actorId: fields.actorId ?? SELF,
    createdAtMs: BigInt(fields.at ?? 0),
    imageCount: fields.imageCount ?? 0,
  });
}

/** Local time on a December 2026 day, so tests hold in any time zone. */
function december(day: number, hour: number, minute = 0): number {
  return new Date(2026, 11, day, hour, minute).getTime();
}

/** The dates the log shows between days, as `YYYY-MM-DD`. */
function dayDates(): (string | null)[] {
  return Array.from(log().querySelectorAll("ol > li > time"), (time) =>
    time.getAttribute("datetime"),
  );
}

function engineWith(overrides: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: SELF,
    key: "",
    bots: [bot],
    nodes: [],
    defaultBrowser: false,
    devices: [
      {
        id: 3,
        kind: "device",
        paired_at: 1_767_225_600_000,
        last_ip: "192.0.2.3",
        client: "Firefox on Linux",
        last_connected_at: 1_767_229_200_000,
      },
      {
        id: 4,
        kind: "device",
        paired_at: 1_767_225_600_000,
        last_ip: null,
        client: null,
        last_connected_at: null,
      },
    ],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...overrides,
  };
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Scout" });
}

/** The AI tool call with details to open whose line starts with `label`. */
function toolCall(label: string): HTMLElement {
  // Every call sits in the list of its run, which is a `details` as well.
  const found = within(log())
    .getByText(label)
    .closest("summary")?.parentElement;
  if (!found) {
    throw new Error("the label is not on a tool call that opens");
  }
  return found;
}

/** The lines that stand for a whole run of tool calls, open or not. */
function runLines(view: HTMLElement = log()): HTMLElement[] {
  return Array.from(view.querySelectorAll<HTMLElement>("summary")).filter(
    (line) => /^\d+ tool calls?\b/u.test(line.textContent),
  );
}

/** What the line of each run of tool calls reads, in order. */
function runTexts(view: HTMLElement = log()): string[] {
  return runLines(view).map((line) => line.textContent);
}

/** The line of the one run of tool calls in the log. */
function runLine(): HTMLElement {
  const [line, ...others] = runLines();
  if (line === undefined || others.length > 0) {
    throw new Error("the log does not hold exactly one run of tool calls");
  }
  return line;
}

/** Whether the line of the one run looks failed, whatever it reads. */
function looksFailed(): boolean {
  return runLine().querySelector(".text-destructive") !== null;
}

/** The steps actually on the page, in order, including any in a closed run. */
function shownCalls(view: HTMLElement = log()): string[] {
  return Array.from(
    view.querySelectorAll<HTMLElement>(
      '[data-slot="tool-calls"] ul summary, [data-slot="tool-status"]',
    ),
    (line) => line.textContent,
  );
}

/** Opens runs of tool calls, which start closed, by their lines. */
async function openRuns(
  user: UserEvent,
  lines: readonly HTMLElement[] = runLines(),
) {
  for (const line of lines) {
    expect(line.parentElement).not.toHaveAttribute("open");
    await user.click(line);
    expect(line.parentElement).toHaveAttribute("open");
  }
}

/** Inspect every step with details, including ones that must omit private text. */
async function openSteps(user: UserEvent, view: HTMLElement = log()) {
  for (const step of view.querySelectorAll<HTMLElement>(
    '[data-slot="tool-calls"] ul summary',
  )) {
    await user.click(step);
  }
}

/** The entries of the log in order, dates included. */
function entries(view: HTMLElement = log()): Element[] {
  return Array.from(view.querySelector("ol")?.children ?? []);
}

/** The bubbles that stand for a reply with nothing to show yet, in order. */
function waitingBubbles(view: HTMLElement = log()): HTMLElement[] {
  return Array.from(
    view.querySelectorAll<HTMLElement>('[data-slot="reply-waiting"]'),
  );
}

/** An image that is not a bot's drawn avatar. */
const PICTURE = "img:not([src^='data:image/svg+xml'])";

/** Whose avatar each entry of the log shows; null for none. */
function avatars(view: HTMLElement = log()): (string | null)[] {
  return entries(view).map(
    (entry) =>
      entry.querySelector("[data-avatar]")?.getAttribute("data-avatar") ?? null,
  );
}

/** A tool call of the AI that succeeded. */
function ran(
  action: string,
  fields: Omit<NonNullable<Parameters<typeof event>[1]>, "text"> = {},
): ChatEvent[] {
  return [
    event("ai_tool", { ...fields, text: action }),
    event("result", { ...fields, text: "ok" }),
  ];
}

/** Shows a chat whose log then grows, one event at a time or several. */
function growing(before: readonly ChatEvent[]) {
  let events = [...before];
  const engine = engineWith({ events });
  const { rerender } = render(<Conversation engine={engine} bot={bot} />);
  return (...more: ChatEvent[]) => {
    events = [...events, ...more];
    rerender(<Conversation engine={{ ...engine, events }} bot={bot} />);
  };
}

/** Obviously fake private text, in a long command of several lines. */
const PRIVATE_COMMAND = [
  "export DEPLOY_KEY=fake-secret-7f3a",
  `curl https://vault.example/${"long/".repeat(80)}?key=fake-secret-7f3a`,
].join("\n");
const PRIVATE_OUTPUT = "token=fake-secret-7f3a\nConnected to vault.example";
const PRIVATE = /fake-secret|DEPLOY_KEY|curl|vault\.example|long\//u;

/** Nothing on the page, attributes included, tells what the AI ran or read. */
function expectNothingPrivate() {
  expect(document.body.outerHTML).not.toMatch(PRIVATE);
  expect(document.body.outerHTML).not.toMatch(/exit status|\/(?:run|shell)\b/u);
}

/** The focusable bubble around shown `text`, however its Markdown is laid out. */
function bubble(text: string | RegExp): HTMLElement {
  const found = within(log())
    .getByText(text)
    .closest<HTMLElement>('[aria-keyshortcuts="Shift+F10"]');
  if (found === null) {
    throw new Error("the text is not in a message bubble");
  }
  return found;
}

/** Goes to the message with the keyboard, which shows the bar below it. */
function pointAt(text: string) {
  act(() => {
    bubble(text).focus();
  });
}

/** Opens the Quick actions of `target` from the keyboard and picks `name`. */
async function pickFromKeyboard(
  user: UserEvent,
  target: HTMLElement,
  name: string,
) {
  target.focus();
  await user.keyboard("{Shift>}{F10}{/Shift}");
  await user.click(
    within(screen.getByRole("menu", { name: "Quick actions" })).getByRole(
      "menuitem",
      { name },
    ),
  );
}

/** The address a link to the message `key` of the chat `session` has. */
function linkTo(session: bigint, key: bigint): string {
  return `${window.location.origin}/chats/${String(session)}/messages/${String(key)}`;
}

/** The browser on plain HTTP: no Clipboard API. Call after `userEvent.setup`. */
function withoutClipboard() {
  vi.spyOn(navigator, "clipboard", "get").mockReturnValue(
    undefined as unknown as Clipboard,
  );
}

/**
 * Gives jsdom, which has none, the older copy command, which ends as `answer`
 * does. Returns the selected text of each call.
 */
function withCopyCommand(answer: () => boolean): readonly string[] {
  const selected: string[] = [];
  Object.defineProperty(document, "execCommand", {
    configurable: true,
    value: (command: string) => {
      if (command === "copy") {
        selected.push(document.getSelection()?.toString() ?? "");
      }
      return answer();
    },
  });
  onTestFinished(() => {
    Reflect.deleteProperty(document, "execCommand");
  });
  return selected;
}

/** Markdown of every block and inline kind chat supports, and raw HTML. */
const MARKDOWN = [
  "**bold** <b>raw</b> <img src=x onerror=alert(1)> *italic* ~~struck~~ `code`",
  "",
  "> quoted",
  "",
  "- one",
  "- two",
  "",
  "1. first",
  "",
  "## Heading",
  "",
  "```",
  "<i>fenced</i> **not bold**",
  "```",
  "",
  "line one",
  "line two",
].join("\n");

describe("Conversation", () => {
  it("shows imported speakers, literal text and source times on arrival and on reopening", () => {
    const first = december(2, 10, 3);
    const second = december(2, 10, 4);
    const last = december(3, 9);
    const events = [
      event("import_assistant_part", { text: "  **시작**\n" }),
      event("import_assistant", { text: "끝  ", at: first }),
      event("import_assistant", { text: "Another answer", at: second }),
      event("import_user", { text: "No date", actorId: 4n }),
      event("import_user_part", { text: "/run " }),
      event("import_user", { text: "date", at: last, actorId: 4n }),
    ];
    const append = growing([]);
    append(...events);
    const transcript = () => {
      const bubbles = log().querySelectorAll("[aria-keyshortcuts]");
      expect(Array.from(bubbles, (bubble) => bubble.textContent)).toEqual([
        "  **시작**\n끝  ",
        "Another answer",
        "No date",
        "/run date",
      ]);
      expect(bubbles[0]?.closest("li")).toHaveTextContent("Scout");
      expect(bubbles[2]?.closest("li")).toHaveTextContent("You");
      expect(dayDates()).toEqual(["2026-12-02", "2026-12-03"]);
      expect(
        Array.from(log().querySelectorAll("span > time"), (stamp) =>
          stamp.getAttribute("datetime"),
        ),
      ).toEqual([second, last].map((time) => new Date(time).toISOString()));
      expect(log()).not.toHaveTextContent("From another device");
      expect(log()).toHaveAttribute("aria-busy", "false");
      expect(screen.queryByText("Running")).toBeNull();
    };
    transcript();
    cleanup();
    const engine = engineWith({ events });
    render(<Conversation engine={engine} bot={bot} />);
    transcript();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("keeps the reminder behind the reply but reveals it if the bot fails", async () => {
    const user = userEvent.setup();
    const first = event("check_back", { text: "Check the build again" });
    const events = [
      first,
      event("ai_started", { text: String(first.cursor) }),
      event("assistant", { text: "The build passed." }),
    ];
    const { rerender } = render(
      <Conversation engine={engineWith({ events })} bot={bot} />,
    );
    const chat = within(log());
    expect(chat.getByText("The build passed.")).toBeVisible();
    expect(chat.getByText("Check the build again")).not.toBeVisible();
    await user.click(chat.getByText("Reminder"));
    expect(chat.getByText("Check the build again")).toBeVisible();

    const second = event("check_back", { text: "Review the release" });
    const failed = engineWith({
      events: [
        ...events,
        second,
        event("ai_started", { text: String(second.cursor) }),
        event("ai_tool", { text: "/task list" }),
        event("error", { text: "unavailable" }),
        event("ai_failed", { text: "unavailable" }),
      ],
    });
    rerender(<Conversation engine={failed} bot={bot} />);
    expect(chat.getByText("Review the release")).toBeVisible();
  });

  it("says on one line above its reply how a background command ended", () => {
    const text = "Background command 7 succeeded";
    const done = event("job_done", { text });
    const events = [
      event("job_state", {
        text: JSON.stringify({
          id: 7,
          state: "succeeded",
          name: "Check\u202E links",
          started: 1_767_000_000_000,
          ended: 1_767_000_252_000,
        }),
      }),
      done,
      event("ai_started", { text: String(done.cursor) }),
    ];
    const { rerender } = render(
      <Conversation
        engine={engineWith({
          events: [...events, event("assistant", { text: "All is well." })],
        })}
        bot={bot}
      />,
    );
    const [note, reply] = within(log()).getAllByRole("listitem");
    expect(note).toHaveTextContent(/^CheckU\+202E links Done · 4m 12s$/u);
    expect(reply).toHaveTextContent("All is well.");
    rerender(
      <Conversation
        engine={engineWith({
          events: [
            ...events.slice(1),
            event("ai_failed", { text: "unavailable" }),
          ],
        })}
        bot={bot}
      />,
    );
    expect(within(log()).getAllByRole("listitem")[0]).toHaveTextContent(
      /^Background task 7 Done · Reply failed$/u,
    );
  });

  it("opens the log of a background command from its row, whose name says how it ended", async () => {
    const user = userEvent.setup();
    const ended = (id: number, state: string, name: string) =>
      event("job_state", {
        text: JSON.stringify({
          id,
          state,
          name,
          started: 1_767_000_000_000,
          ended: 1_767_000_252_000,
        }),
      });
    const events = [
      ended(7, "succeeded", "Links"),
      ended(8, "stopped", "Images"),
    ];
    const engine = engineWith({ events });
    const store = new JobStore("key");
    store.take(events, 0);
    render(
      <JobsContext value={store}>
        <Conversation engine={engine} bot={bot} />
      </JobsContext>,
    );
    const row = within(log()).getByRole("button", {
      name: "View log: Links · Done · 4m 12s",
    });
    expect(
      within(log()).getByRole("button", {
        name: "View log: Images · Stopped · 4m 12s",
      }),
    ).toBeVisible();
    await user.click(row);
    expect(await screen.findByRole("dialog", { name: "Links" })).toBeVisible();
  });

  it("joins activity in a row, up to a message or a new day, and shows compactions in a row once", () => {
    const before = { at: december(19, 23, 59) };
    const after = { at: december(20, 0, 1) };
    const show = growing([
      event("user", { text: "Check everything", ...before }),
      event("ai_started", before),
      event("context_compacted", before),
      event("context_compacted", before),
      ...ran("/schedule now", before),
      event("context_compacted", after),
      ...ran("/task list", after),
      event("assistant", { text: "All set.", ...after }),
    ]);
    /** Whether the line through the icons comes from above and goes on. */
    const joins = () =>
      Array.from(
        log().querySelectorAll<HTMLElement>(
          '[data-slot="context-compacted"], [data-slot="tool-calls"]',
        ),
        (row) => [
          row.dataset["slot"],
          row.hasAttribute("data-above"),
          row.hasAttribute("data-below") ||
            row.querySelector("summary[data-below]") !== null,
        ],
      );
    const rows = [
      ["context-compacted", false, true],
      ["tool-calls", true, false],
      ["context-compacted", false, true],
      ["tool-calls", true, false],
    ];
    expect(joins()).toEqual(rows);
    // One that comes in after a message starts a run of its own.
    show(event("context_compacted", after));
    expect(joins()).toEqual([...rows, ["context-compacted", false, false]]);
    show(event("context_compacted", after));
    expect(joins()).toEqual([...rows, ["context-compacted", false, false]]);
  });

  it("says that work between bots started once more after a restart", async () => {
    const user = userEvent.setup();
    const resumed = "Resumed after a restart.\n\n";
    const notes = [
      ["bot_message", "Message from another bot", "Message from bot Ada (#9):"],
      ["assignment", "Delegated task", "Assigned by bot Ada (#9); go."],
      ["report", "Task results", "Results of the work delegated to 1 bot:"],
    ] as const;
    const engine = engineWith({
      events: notes.flatMap(([kind, , text]) => [
        event(kind, { text }),
        event(kind, { text: resumed + text }),
      ]),
    });
    render(<Conversation engine={engine} bot={bot} />);
    const lines = Array.from(log().querySelectorAll("summary"));
    expect(lines.map((line) => line.textContent)).toEqual(
      notes.flatMap(([, title]) => [
        title,
        `${title} · resumed after a restart`,
      ]),
    );
    const [, line] = lines;
    if (line === undefined) {
      throw new Error("no note of the resumed message");
    }
    await user.click(line);
    expect(line.parentElement).toHaveTextContent(
      "Resumed after a restart. Message from bot Ada:",
    );
  });

  it("shows an old notification without a click or an assistant reply", () => {
    const engine = engineWith({
      events: [event("reminder", { text: "Stretch before lunch" })],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(within(log()).getByText("Stretch before lunch")).toBeVisible();
  });

  it("shows the session's messages from every device, raw HTML as text", () => {
    const engine = engineWith({
      events: [
        event("bot", { text: "Scout", sessionId: 0n }),
        event("session"),
        event("user", { text: "<b>hello</b>" }),
        event("assistant", { text: "hi\nthere" }),
        event("user", { text: "from the phone", actorId: 4n }),
        event("user", { text: "other bot", sessionId: 11n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("You<b>hello</b>");
    expect(log().querySelector("b")).toBeNull();
    expect(items[1]).toHaveTextContent("Scouthi there");
    expect(items[2]).toHaveTextContent("From another devicefrom the phone");
    expect(log()).not.toHaveTextContent("other bot");
  });

  it.each([
    ["you", "user"],
    ["the bot", "assistant"],
  ])("formats Markdown in messages from %s", (_sender, kind) => {
    render(
      <Conversation
        engine={engineWith({ events: [event(kind, { text: MARKDOWN })] })}
        bot={bot}
      />,
    );

    const message = bubble("bold");
    const shown = within(message);
    expect(shown.getByText("bold").closest("strong")).not.toBeNull();
    expect(shown.getByText("italic").closest("em")).not.toBeNull();
    expect(shown.getByText("struck").closest("del, s")).not.toBeNull();
    expect(shown.getByText("code").closest("code")).not.toBeNull();
    expect(shown.getByText("quoted").closest("blockquote")).not.toBeNull();
    expect(shown.getAllByRole("list")).toHaveLength(2);
    expect(shown.getAllByRole("listitem")).toHaveLength(3);
    expect(shown.getByText("Heading")).toBeInTheDocument();
    // Fenced code keeps its text, Markdown and tags included, as written.
    expect(
      shown.getByText("<i>fenced</i> **not bold**").closest("pre"),
    ).not.toBeNull();
    // Of the two, only the block has a button, not the code in the text.
    expect(shown.getAllByRole("button", { name: "Copy code" })).toHaveLength(1);
    // Raw HTML is shown, never made into elements, and nothing loads.
    expect(message).toHaveTextContent(
      "<b>raw</b> <img src=x onerror=alert(1)>",
    );
    expect(log().querySelector(`b, i, script, ${PICTURE}`)).toBeNull();
    // An ordinary line break stays a break, not a space.
    expect(message.textContent).toContain("line one\nline two");
    expect(message).not.toHaveTextContent(
      /\*\*bold|\*italic|~~|`code`|> quoted|## |```/u,
    );
  });

  it("copies the last reply that ended, not one still being written", async () => {
    const user = userEvent.setup();
    const show = growing([event("user", { text: "hi" })]);
    await user.click(screen.getByRole("textbox", { name: "Message" }));
    const copy = () => user.keyboard("{Control>}{Shift>}C{/Shift}{/Control}");
    await navigator.clipboard.writeText("before");
    await copy();
    await expect(navigator.clipboard.readText()).resolves.toBe("before");

    show(
      event("assistant", { text: "First **answer**" }),
      event("user", { text: "and now?" }),
      event("ai_started"),
      event("ai_delta", { text: "Let me look." }),
      event("ai_tool", { text: "/read notes.txt" }),
    );
    await copy();
    await expect(navigator.clipboard.readText()).resolves.toBe(
      "First **answer**",
    );
    expect(await screen.findByText("Copied.")).toBeVisible();
  });

  it("formats a streaming reply as it grows and once it is stored", async () => {
    const streamed = [
      event("user", { text: "tell me" }),
      event("ai_started"),
      event("ai_delta", { text: "**Part" }),
    ];
    const engine = engineWith({ events: streamed });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    // Unfinished Markdown shows as typed until it closes.
    expect(within(log()).getAllByRole("listitem")[1]).toHaveTextContent(
      "**Part",
    );

    const more = [
      ...streamed,
      event("ai_delta", { text: "ial** and `co" }),
      event("ai_delta", { text: "de`" }),
    ];
    rerender(<Conversation engine={{ ...engine, events: more }} bot={bot} />);
    // New pieces flow in shortly after they arrive.
    await waitFor(() => {
      expect(within(log()).getByText("code").closest("code")).not.toBeNull();
    });
    expect(within(log()).getByText("Partial").closest("strong")).not.toBeNull();
    expect(log()).not.toHaveTextContent("**");

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...more,
            event("assistant", { text: "**Partial** and `code`, done" }),
          ],
        }}
        bot={bot}
      />,
    );
    // The rest the stored reply adds flows in too.
    await waitFor(() => {
      expect(bubble("Partial")).toHaveTextContent("Partial and code, done");
    });
    expect(within(log()).getAllByText("Partial")).toHaveLength(1);
    expect(within(log()).getByText("Partial").closest("strong")).not.toBeNull();
    expect(bubble("Partial")).toHaveTextContent("Partial and code, done");
  });

  it("bolds a name in parentheses right before Korean, streaming and stored", async () => {
    const user = userEvent.setup();
    const reply =
      "AI 비서 **Codex(코덱스)**야. 지금 크로플을 통해 너랑 대화하고 있어.";
    const shown =
      "AI 비서 Codex(코덱스)야. 지금 크로플을 통해 너랑 대화하고 있어.";
    /** The reply's one bold run, checked to hold only the name. */
    const name = () => {
      const strong = within(log())
        .getByText("Codex(코덱스)")
        .closest<HTMLElement>("strong");
      expect(log().querySelectorAll("strong")).toHaveLength(1);
      expect(strong).toHaveProperty("textContent", "Codex(코덱스)");
      return strong;
    };
    const streamed = [
      event("user", { text: "누구야?" }),
      event("ai_started"),
      event("ai_delta", { text: "AI 비서 **Codex(코덱" }),
    ];
    const engine = engineWith({ events: streamed });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(within(log()).getAllByRole("listitem")[1]).toHaveTextContent(
      "AI 비서 **Codex(코덱",
    );

    const more = [
      ...streamed,
      event("ai_delta", { text: "스)**야. 지금 크로플을 통해 " }),
      event("ai_delta", { text: "너랑 대화하고 있어." }),
    ];
    rerender(<Conversation engine={{ ...engine, events: more }} bot={bot} />);
    // The name alone is bold, and the particle follows it with no space.
    await waitFor(() => {
      expect(name()?.closest("p")).toHaveProperty("textContent", shown);
    });
    expect(log()).not.toHaveTextContent("*");

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [...more, event("assistant", { text: reply })],
        }}
        bot={bot}
      />,
    );
    expect(within(log()).getAllByText("Codex(코덱스)")).toHaveLength(1);
    expect(name()?.closest("p")).toHaveProperty("textContent", shown);
    expect(log()).not.toHaveTextContent("*");

    // The source, markers included, is what gets copied.
    await pickFromKeyboard(user, bubble("Codex(코덱스)"), "Copy message");
    await expect(navigator.clipboard.readText()).resolves.toBe(reply);
  });

  it("strikes and italicizes parenthesized words right before Korean", () => {
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("user", { text: "~~취소(cancel)~~했다, 여기*(기울임)*도" }),
          ],
        })}
        bot={bot}
      />,
    );

    const shown = within(log());
    const struck = shown.getByText("취소(cancel)").closest("del, s");
    expect(struck).toHaveProperty("textContent", "취소(cancel)");
    expect(shown.getByText("(기울임)").closest("em")).not.toBeNull();
    expect(struck?.closest("p")).toHaveProperty(
      "textContent",
      "취소(cancel)했다, 여기(기울임)도",
    );
  });

  it("keeps escaped, coded, spaced-out, and single-tilde markers beside Korean literal", () => {
    const spaced = "값은 2 ** 3 ** 4야";
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("assistant", {
              text: [
                "\\*\\*Codex(코덱스)\\*\\*야",
                "`**Claude(클로드)**야`",
                "~취소(cancel)~했다",
                spaced,
              ].join("\n\n"),
            }),
          ],
        })}
        bot={bot}
      />,
    );

    const shown = within(log());
    expect(shown.getByText("**Codex(코덱스)**야").closest("code")).toBeNull();
    expect(
      shown.getByText("**Claude(클로드)**야").closest("code"),
    ).not.toBeNull();
    expect(shown.getByText(spaced)).toBeInTheDocument();
    expect(shown.getByText("~취소(cancel)~했다")).toBeInTheDocument();
    expect(log().querySelector("strong, em, del, s")).toBeNull();
  });

  it("links only safe absolute addresses and never loads images", () => {
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("assistant", {
              text: [
                "[docs](https://example.com/docs)",
                "[script](javascript:alert(1))",
                "[local](/settings)",
                "[mail](mailto:a@example.com)",
                "![chart](https://example.com/chart.png)",
                '<a href="javascript:alert(1)">html</a>',
              ].join(" "),
            }),
          ],
        })}
        bot={bot}
      />,
    );

    const docs = within(log()).getByRole("link", { name: "docs" });
    expect(within(log()).getAllByRole("link")).toHaveLength(2);
    expect(within(log()).getByRole("link", { name: "mail" })).toHaveAttribute(
      "href",
      "mailto:a@example.com",
    );
    expect(docs).toHaveAttribute("href", "https://example.com/docs");
    expect(docs).toHaveAttribute("target", "_blank");
    expect(docs.getAttribute("rel")?.split(" ")).toEqual(
      expect.arrayContaining(["noopener", "noreferrer"]),
    );
    // Whatever is not linked or loaded still shows, so nothing is hidden.
    const message = bubble("docs");
    for (const text of ["script", "local", "mail", "chart"]) {
      expect(message).toHaveTextContent(text);
    }
    expect(message).toHaveTextContent('<a href="javascript:alert(1)">html</a>');
    expect(log().querySelector(PICTURE)).toBeNull();
  });

  it("keeps commands, actions, and outputs literal", async () => {
    const user = userEvent.setup();
    const command = "/run echo **hi** `x` <b>y</b>";
    const engine = engineWith({
      events: [
        event("user", { text: command }),
        event("ai_started"),
        event("ai_tool", { text: "/write notes.md\n# Title **bold**" }),
        event("result", { text: "**out** [l](https://example.com)" }),
        event("approval_requested", {
          approvalId: 5n,
          text: "/run echo *y* [l](https://example.com)",
        }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(bubble(command)).toHaveTextContent(command);
    await openRuns(user);
    await user.click(within(log()).getByTitle("Wrote file notes.md"));
    expect(within(log()).getByText(/# Title \*\*bold\*\*/u)).toBeVisible();
    expect(
      within(log()).getByText("**out** [l](https://example.com)"),
    ).toBeVisible();
    expect(
      screen.getByRole("article", { name: "Approval needed" }),
    ).toHaveTextContent("echo *y* [l](https://example.com)");
    expect(log().querySelector("strong, em, a, b, blockquote")).toBeNull();
  });

  it("spells out hidden characters in Markdown, and copies its source", async () => {
    const user = userEvent.setup();
    const source =
      "**bold\u202Etxt** `co\u200Bde` x&#x200B;y [li\u200Bnk](https://example.com)";
    const spelled =
      "**boldU+202Etxt** `coU+200Bde` x&#x200B;y [liU+200Bnk](https://example.com)";
    render(
      <Conversation
        engine={engineWith({ events: [event("assistant", { text: source })] })}
        bot={bot}
      />,
    );

    const message = bubble(/^bold/u);
    expect(message).toHaveTextContent(
      "boldU+202Etxt coU+200Bde xU+200By liU+200Bnk",
    );
    expect(
      within(message).getByRole("link", { name: "liU+200Bnk" }),
    ).toBeInTheDocument();

    await pickFromKeyboard(user, message, "Copy message");
    await expect(navigator.clipboard.readText()).resolves.toBe(spelled);

    // The same by the shortcut.
    await navigator.clipboard.writeText("");
    await user.click(screen.getByRole("textbox", { name: "Message" }));
    await user.keyboard("{Control>}{Shift>}C{/Shift}{/Control}");
    await expect(navigator.clipboard.readText()).resolves.toBe(spelled);
  });

  it("streams the open reply in place and replaces it with the full stored reply", async () => {
    const streamed = [
      event("user", { text: "tell me" }),
      event("ai_started"),
      event("ai_delta", { text: "Partial " }),
      event("ai_delta", { text: "ans", sessionId: 11n }),
      event("ai_delta", { text: "ans" }),
    ];
    const engine = engineWith({ events: streamed });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    expect(log()).toHaveAttribute("aria-busy", "true");
    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("Scout · replyingPartial ans");
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeEnabled();
    // With nothing written, Stop takes the place of Send.
    expect(screen.queryByRole("button", { name: "Send message" })).toBeNull();

    // The reply overflowed into a part; together they are the full text.
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...streamed,
            event("assistant_part", { text: "Partial " }),
            event("assistant", { text: "answer" }),
          ],
        }}
        bot={bot}
      />,
    );

    // The stored rest flows in after the pieces.
    expect(
      await within(log()).findByText("Partial answer"),
    ).toBeInTheDocument();
    expect(within(log()).getAllByRole("listitem")).toHaveLength(2);
    expect(within(log()).getAllByText(/Partial/u)).toHaveLength(1);
    expect(within(log()).getByText("Partial answer")).toBeInTheDocument();
    expect(log()).not.toHaveTextContent("replying");
    expect(log()).toHaveAttribute("aria-busy", "false");
    // An idle bot shows no status line.
    expect(screen.queryByText(/^(?:Replying|Idle)$/u)).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    expect(
      screen.getByRole("button", { name: "Send message" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("textbox", { name: "Message" }),
    ).toHaveAccessibleDescription("Enter to send, Shift+Enter for a new line.");
  });

  it("shows streamed words in full once a tool call follows them, before any frame", () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }));
    let frames: FrameRequestCallback[] = [];
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
      frames.push(callback);
      return frames.length;
    });
    vi.stubGlobal("cancelAnimationFrame", () => undefined);
    const frame = (time: number) => {
      act(() => {
        const due = frames;
        frames = [];
        for (const callback of due) {
          callback(time);
        }
      });
    };
    const said = "연결된 맥에서 macOS 버전을 확인해 볼게.";
    const whole = /^연결된 맥에서 macOS 버전을 확인해 볼게\.$/u;
    const before = [event("user", { text: "맥 버전?" }), event("ai_started")];
    const engine = engineWith({ events: before });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    const show = (events: ChatEvent[]) => {
      rerender(<Conversation engine={{ ...engine, events }} bot={bot} />);
    };

    const streamed = [
      ...before,
      event("ai_delta", { text: "연결된 맥에서 macOS 버전을 확인해" }),
    ];
    show(streamed);
    // The words flow in on animation frames, none of which has run.
    expect(within(log()).queryByText(/연결된/u)).toBeNull();

    // The guard still holds " 볼게." back; the boundary counts it.
    const called = [
      ...streamed,
      event("ai_boundary", { text: String(said.length) }),
      event("ai_tool", { text: "/shell command" }),
    ];
    show(called);
    expect(bubble(/연결된/u)).toHaveTextContent(
      /^연결된 맥에서 macOS 버전을 확인해$/u,
    );
    expect(bubble(/연결된/u)).not.toHaveAttribute("data-revealing");
    expect(runTexts()).toEqual(["1 tool call · Running…"]);
    fireEvent.click(runLine());
    expect(within(log()).getByText("Running a command…")).toBeVisible();

    // Held words released after the call join the message before it at once.
    const released = [...called, event("ai_delta", { text: " 볼게." })];
    show(released);
    expect(bubble(/연결된/u)).toHaveTextContent(whole);

    // Words after the call still flow in as a new message below it.
    show([
      ...released,
      event("result", { text: "Command succeeded" }),
      event("ai_delta", { text: "macOS 26.1이에요." }),
    ]);
    expect(within(log()).queryByText(/이에요/u)).toBeNull();
    expect(bubble(/연결된/u)).toHaveTextContent(whole);
    frame(16);
    frame(16 + 1000);
    const after = bubble(/이에요/u);
    expect(after).toHaveTextContent(/^macOS 26\.1이에요\.$/u);
    expect(
      within(log()).getByText("Ran a command").compareDocumentPosition(after) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("ignores reply pieces for another session", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "tell me" }),
        event("ai_started", { sessionId: 11n }),
        event("ai_delta", { text: "elsewhere", sessionId: 11n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(log()).not.toHaveTextContent("elsewhere");
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
  });

  it("stops the open turn once and keeps what was said before", async () => {
    const user = userEvent.setup();
    const started = event("ai_started");
    const streamed = [
      event("user", { text: "write a poem" }),
      started,
      event("ai_delta", { text: "Roses are" }),
    ];
    let resolve: (accepted: boolean) => void = () => undefined;
    const cancel = vi.fn(
      () =>
        new Promise<boolean>((done) => {
          resolve = done;
        }),
    );
    const engine = engineWith({ events: streamed, cancel });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    expect(cancel).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      started.cursor,
    );
    const stop = screen.getByRole("button", { name: "Stop the reply" });
    expect(stop).toBeDisabled();

    // A failed request lets the user try again.
    resolve(false);
    await vi.waitFor(() => {
      expect(stop).toBeEnabled();
    });

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [...streamed, event("ai_cancelled", { actorId: 4n })],
        }}
        bot={bot}
      />,
    );
    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent("Roses are");
    expect(items[1]).toHaveTextContent("Reply stopped by another device");
    expect(screen.queryByText(/^(?:Replying|Idle)$/u)).toBeNull();
    expect(screen.getByRole("button", { name: "Send message" })).toBeVisible();
  });

  it("shows account fallbacks and why a reply failed", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "hello" }),
        event("ai_started"),
        event("ai_fallback", { text: "codex:12" }),
        event("ai_fallback", { text: "claude:34" }),
        event("ai_fallback", { text: "evil:1\nhttps://example.com" }),
        event("ai_failed", { text: "limited" }),
        event("user", { text: "again" }),
        event("ai_started"),
        event("ai_delta", { text: "Half" }),
        event("ai_failed", { text: "unavailable" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Switched to another Codex account");
    expect(items[1]).toHaveTextContent("Switched to another Claude account");
    expect(items[1]).not.toHaveTextContent(/12|34/u);
    expect(items[1]).toHaveTextContent(
      "Reply failed · Every account in this bot's order is rate limited or out of quota.",
    );
    // A malformed fallback stays a plain note and never a link.
    expect(items[2]).toHaveTextContent("ai_fallback · evil:1");
    expect(log().querySelector("a")).toBeNull();
    expect(items[4]).toHaveTextContent("Half");
    expect(items[4]).toHaveTextContent(
      "Reply failed · The reply was interrupted before it finished.",
    );
    expect(screen.queryByText(/^(?:Replying|Idle)$/u)).toBeNull();
  });

  it("shows the AI's actions, its approvals, and approvals that expired", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "check the disk" }),
        event("ai_started"),
        event("ai_tool", { text: "/read disk.txt" }),
        event("result", { text: "/dev/sda1 50%" }),
        event("approval_requested", {
          approvalId: 3n,
          text: "/run rm -rf /tmp/x",
        }),
        event("approval_denied", { approvalId: 3n, text: "expired" }),
        event("ai_cancelled"),
        event("ai_tool", { text: "/read /etc/hostname" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    // The approval between them parts the two actions.
    expect(runTexts()).toEqual(["1 tool call", "1 tool call · Running…"]);
    expect(shownCalls()).toEqual([]);
    await openRuns(user);
    // Each action is one closed line; opening it shows its file and outcome.
    const read = toolCall("Read file");
    expect(read).not.toHaveAttribute("open");
    expect(within(read).queryByText("/dev/sda1 50%")).toBeNull();
    await user.click(within(read).getByText("Read file"));
    expect(within(read).getByText("/dev/sda1 50%")).toBeVisible();
    expect(read).toHaveTextContent("Read file disk.txt");
    expect(read).not.toHaveTextContent(/\/read|Scout|online node|for you/u);
    const card = within(log()).getByRole("article", { name: "Expired" });
    // What was asked for stays exact, also once it can no longer run.
    expect(within(card).getByText("rm -rf /tmp/x")).toBeVisible();
    expect(
      within(card).getByText("Requested by the bot for you"),
    ).toBeInTheDocument();
    expect(within(card).queryByRole("button")).toBeNull();
    // An action still waiting for its outcome keeps the session running.
    expect(shownCalls().at(-1)).toBe("Reading file… /etc/hostname");
    expect(screen.getByText("Running")).toBeInTheDocument();
  });

  it("streams a turn whose start is no longer in memory, without Stop", () => {
    const engine = engineWith({
      events: [event("ai_delta", { text: "tail of a reply" })],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(within(log()).getByText("tail of a reply")).toBeInTheDocument();
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
  });

  it("asks to run a command in the background as that exact command", () => {
    const ask = (command: string, more = "", hours?: number) => {
      const { unmount } = render(
        <Conversation
          engine={engineWith({
            events: [
              event("ai_started"),
              event("approval_requested", {
                approvalId: 3n,
                text: `/job ${JSON.stringify({ op: "start", node: 7, command, hours })}${more}`,
              }),
            ],
          })}
          bot={bot}
        />,
      );
      const card = screen.getByRole("article", { name: "Approval needed" });
      const { textContent } = card;
      unmount();
      return textContent;
    };
    const plain = ask('make "all"');
    expect(plain).toContain("Run command in the background on an unknown node");
    expect(plain).toContain('make "all"');
    expect(plain).not.toContain("/job");
    for (const [hours, limit] of [
      [1, "on an unknown node for up to 1 hour"],
      [168, "on an unknown node for up to 168 hours"],
    ] as const) {
      const limited = ask("make", "", hours);
      expect(limited).toContain(limit);
      expect(limited).not.toContain("/job");
    }
    expect(ask("rm a\u0007b")).toContain("U+0007");
    // Whatever does not read as the engine writes it shows as it is.
    expect(ask("make", " ")).toContain(
      '/job {"op":"start","node":7,"command":"make"}',
    );
  });

  it("links an approval to who asked, who decided, and the result", async () => {
    const user = userEvent.setup();
    const request = [
      event("user", { text: "/run rm -f build.log", actorId: 4n }),
      event("approval_requested", {
        text: "/run rm -f build.log",
        approvalId: 9n,
        actorId: 4n,
      }),
    ];
    const engine = engineWith({ events: request });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(
      within(card).getByText("Requested by another device"),
    ).toBeInTheDocument();
    expect(card).toHaveTextContent("Run command on any online node");
    expect(card).toHaveTextContent("rm -f build.log");
    expect(screen.getByText("Needs approval")).toBeInTheDocument();

    await user.click(within(card).getByRole("button", { name: "Approve" }));

    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(9n, true);
    expect(card).toHaveFocus();
    expect(
      within(card).getByRole("button", { name: "Approve" }),
    ).toBeDisabled();
    expect(within(card).getByRole("button", { name: "Deny" })).toBeDisabled();

    const approved = [
      ...request,
      event("approval_approved", { approvalId: 9n, actorId: 5n }),
    ];
    rerender(
      <Conversation engine={{ ...engine, events: approved }} bot={bot} />,
    );
    const running = screen.getByRole("article", { name: "Approved" });
    expect(running).toHaveTextContent("Approved by another device · running");
    expect(within(running).queryByRole("button")).not.toBeInTheDocument();
    expect(screen.getByText("Running")).toBeInTheDocument();

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...approved,
            event("result", {
              text: "removed\n[exit status 0]",
              approvalId: 9n,
              actorId: 5n,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    const done = screen.getByRole("article", { name: "Approved" });
    expect(done).toHaveTextContent("Output · for another device");
    expect(done).toHaveTextContent("[exit status 0]");
    expect(done).not.toHaveTextContent("running");
    expect(within(log()).getAllByRole("listitem")).toHaveLength(2);
  });

  it("shows a denial by this device and no output", async () => {
    const user = userEvent.setup();
    const request = event("approval_requested", {
      text: "/read@2 .env",
      approvalId: 4n,
    });
    const engine = engineWith({
      events: [request],
      // Two computers of one name: the card tells which one it is.
      nodes: [
        { id: 1, scopes: 3, online: true, hostname: "studio" },
        { id: 2, scopes: 3, online: true, name: "studio" },
      ],
    });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await user.click(screen.getByRole("button", { name: "Deny" }));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(4n, false);

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [request, event("approval_denied", { approvalId: 4n })],
        }}
        bot={bot}
      />,
    );
    const card = screen.getByRole("article", { name: "Denied" });
    expect(card).toHaveTextContent("Requested by you");
    expect(within(card).getByText(/^on studio \(2\)$/u)).toBeInTheDocument();
    expect(card).toHaveTextContent("Denied by you");
    expect(within(card).queryByRole("button")).not.toBeInTheDocument();
  });

  it("allows a decision again after the connection was lost", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("approval_requested", { text: "/run sudo ls", approvalId: 2n }),
      ],
    });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    await user.click(screen.getByRole("button", { name: "Approve" }));
    expect(screen.getByRole("button", { name: "Approve" })).toBeDisabled();

    rerender(
      <Conversation engine={{ ...engine, status: "offline" }} bot={bot} />,
    );
    expect(screen.getByRole("button", { name: "Approve" })).toBeDisabled();

    rerender(<Conversation engine={engine} bot={bot} />);
    expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();
  });

  it("reveals hidden characters in an action awaiting approval", () => {
    const engine = engineWith({
      events: [
        event("approval_requested", {
          text: "/write notes\u202Etxt.sh\nr\u200Dm -rf .",
          approvalId: 1n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Write file on any online node");
    expect(card).toHaveTextContent("notesU+202Etxt.sh");
    expect(card).toHaveTextContent("rU+200Dm -rf .");
    expect(card).toHaveTextContent("Contains hidden characters");
  });

  it("keeps the exact request of a typed action and of one awaiting approval", () => {
    const request = '{"type":"click","x":4321,"y":20}';
    const engine = engineWith({
      events: [
        event("user", { text: `/computer@7 ${request}` }),
        event("approval_requested", {
          text: `/computer@7 ${request}`,
          approvalId: 6n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(bubble(`/computer@7 ${request}`)).toBeVisible();
    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Computer input on an unknown node");
    expect(within(card).getByText(request)).toBeVisible();
    expect(within(card).getByRole("button", { name: "Approve" })).toBeEnabled();
  });

  it("asks before getting images from the web, and tells a failure without a node", () => {
    const text =
      '/images send {"images":["example.com","(not shown)"],"caption":"Maps"}';
    const events = [event("approval_requested", { text, approvalId: 6n })];
    const engine = engineWith({ events });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Get images from the web");
    expect(within(card).getByText(text)).toBeVisible();

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...events,
            event("approval_approved", { approvalId: 6n }),
            event("error", { text: "unavailable", approvalId: 6n }),
          ],
        }}
        bot={bot}
      />,
    );
    const failed = screen.getByRole("article", { name: "Approved" });
    expect(failed).toHaveTextContent("Unavailable. Try again shortly.");
    expect(failed).not.toHaveTextContent(/node|scope/u);
  });

  it("asks for the default browser and tells its failure without a node", () => {
    const request = '{"type":"open","url":"https://example.com"}';
    const events = [
      event("approval_requested", {
        text: `/browser ${request}`,
        approvalId: 6n,
      }),
    ];
    const engine = engineWith({
      events,
      defaultBrowser: true,
      nodes: [{ id: 7, scopes: 15, online: true, name: "studio" }],
    });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Browser action in the default browser");
    expect(card).not.toHaveTextContent(/node|studio/u);
    expect(within(card).getByText(request)).toBeVisible();

    const approved = [
      ...events,
      event("approval_approved", { approvalId: 6n }),
    ];
    rerender(
      <Conversation engine={{ ...engine, events: approved }} bot={bot} />,
    );
    const running = screen.getByRole("article", { name: "Approved" });
    expect(running).toHaveTextContent(/in the default browser.*· running/u);

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...approved,
            event("error", { text: "unavailable", approvalId: 6n }),
          ],
        }}
        bot={bot}
      />,
    );
    const failed = screen.getByRole("article", { name: "Approved" });
    expect(failed).toHaveTextContent("The default browser is not running");
    expect(failed).not.toHaveTextContent(/node|scope/u);
  });

  it("shows results of allowed actions and readable errors", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "/run printf ok" }),
        event("result", { text: "ok\n[exit status 0]" }),
        event("user", { text: "/run@9 ls" }),
        event("error", { text: "unavailable" }),
        event("user", { text: "/run pwd" }),
        event("result", { text: "" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Output · for you");
    expect(items[1]?.querySelector("pre")).toHaveTextContent(
      "ok [exit status 0]",
    );
    expect(items[3]).toHaveTextContent(
      "Error · Unavailable. No online node with the needed scope replied.",
    );
    expect(items[5]).toHaveTextContent("No output");
  });

  it("words logged channel outcomes from before M6 for the linked room", () => {
    // Devices could type /say and /react until M6; such logs stay readable.
    const engine = engineWith({
      events: [
        event("user", { text: "/say slack ship it" }),
        event("result", { text: "sent" }),
        event("user", { text: "/react discord 42 👍" }),
        event("error", { text: "unavailable" }),
        event("user", { text: "/say telegram hi" }),
        event("approval_requested", {
          text: "/say telegram hi",
          approvalId: 7n,
        }),
        event("approval_approved", { approvalId: 7n, actorId: 4n }),
        event("error", { text: "conflict", approvalId: 7n }),
        event("user", { text: "/run ls" }),
        event("error", { text: "conflict" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = within(log()).getAllByRole("listitem");
    expect(items[1]).toHaveTextContent("Sent to the linked room · for you");
    expect(items[3]).toHaveTextContent(
      "Error · Not sent. No linked room could be reached.",
    );
    expect(items[5]).toHaveTextContent(
      "Error · Not sent. The linked room changed since the approval.",
    );
    expect(items[7]).toHaveTextContent(
      "Error · Another turn or decision got there first.",
    );
    expect(log()).not.toHaveTextContent("node");
  });

  it("sends with Enter, keeps Shift+Enter lines, and clears only when accepted", async () => {
    const user = userEvent.setup();
    const send = vi.fn().mockReturnValueOnce(false).mockReturnValue(true);
    render(<Conversation engine={engineWith({ send })} bot={bot} />);

    const field = screen.getByRole("textbox", { name: "Message" });
    const button = screen.getByRole("button", { name: "Send message" });
    expect(button).toBeDisabled();

    await user.type(field, "/write a.txt{Shift>}{Enter}{/Shift}body");
    expect(field).toHaveValue("/write a.txt\nbody");

    await user.keyboard("{Enter}");
    expect(send).toHaveBeenLastCalledWith(bot.sessionId, "/write a.txt\nbody");
    expect(field).toHaveValue("/write a.txt\nbody");
    expect(field).toHaveAccessibleDescription(
      "Not sent. Check the connection and try again.",
    );

    await user.click(button);
    expect(send).toHaveBeenCalledTimes(2);
    expect(field).toHaveValue("");
    expect(field).toHaveAccessibleDescription(
      "Enter to send, Shift+Enter for a new line.",
    );
  });

  it("blocks sending while offline and over the size limit, never for a reply", async () => {
    const user = userEvent.setup();
    const engine = engineWith({ status: "offline" });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "draft{Enter}");
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("draft");
    expect(field).toHaveAccessibleDescription(
      "Offline. You can send once the engine reconnects.",
    );

    // A reply on its way never holds a message back.
    rerender(
      <Conversation
        engine={{ ...engine, status: "online", events: [event("user")] }}
        bot={bot}
      />,
    );
    expect(field).toHaveAccessibleDescription(
      "Enter to send, Shift+Enter for a new line.",
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeEnabled();

    rerender(
      <Conversation engine={{ ...engine, status: "online" }} bot={bot} />,
    );
    await user.clear(field);
    await user.click(field);
    await user.paste("é".repeat(8193));
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription(
      "Too long: 16386 of 16384 bytes.",
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
  });

  it("sends follow-ups while a reply streams, without stopping it", async () => {
    const user = userEvent.setup();
    const started = event("ai_started");
    const streamed = [
      event("user", { text: "write a poem" }),
      started,
      event("ai_delta", { text: "Roses are" }),
    ];
    const engine = engineWith({ events: streamed });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    const field = screen.getByRole("textbox", { name: "Message" });
    expect(field).toHaveAccessibleDescription(
      "Enter to send, Shift+Enter for a new line.",
    );

    await user.type(field, "make it rhyme{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(
      bot.sessionId,
      "make it rhyme",
    );
    expect(field).toHaveValue("");

    await user.type(field, "and short");
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(engine.send).toHaveBeenCalledTimes(2);
    expect(engine.send).toHaveBeenLastCalledWith(bot.sessionId, "and short");
    expect(field).toHaveValue("");
    expect(engine.cancel).not.toHaveBeenCalled();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeEnabled();

    // The follow-ups show at once, between the open reply's pieces.
    const first = event("user", { text: "make it rhyme" });
    const queued = [
      ...streamed,
      first,
      event("ai_delta", { text: " red" }),
      event("user", { text: "and short" }),
    ];
    rerender(<Conversation engine={{ ...engine, events: queued }} bot={bot} />);
    let items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(4);
    await waitFor(() => {
      expect(items[1]).toHaveTextContent("Roses are red");
    });
    expect(items[2]).toHaveTextContent("make it rhyme");
    expect(items[3]).toHaveTextContent("and short");
    expect(log()).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Replying")).toBeInTheDocument();

    // Stop still ends the open turn, not a follow-up.
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      started.cursor,
    );

    // The turn answering the first follow-up can be stopped on its own.
    const next = event("ai_started", { text: first.cursor.toString() });
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...queued,
            event("ai_cancelled"),
            next,
            event("ai_delta", { text: "Violets" }),
          ],
        }}
        bot={bot}
      />,
    );
    items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(5);
    expect(items[1]).toHaveTextContent("Reply stopped by you");
    // A turn that starts while the chat is open flows in from its first word.
    await waitFor(() => {
      expect(items[4]).toHaveTextContent("Violets");
    });
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    expect(engine.cancel).toHaveBeenLastCalledWith(bot.sessionId, next.cursor);
  });

  it("goes idle when a follow-up's turn never starts after the reply ended", () => {
    // The engine restarted before the queued follow-up's turn: its `user`
    // event stays without an `ai_started`.
    const engine = engineWith({
      events: [
        event("user", { text: "write a poem" }),
        event("ai_started"),
        event("ai_delta", { text: "Roses are" }),
        event("user", { text: "make it rhyme" }),
        event("assistant", { text: "Roses are red" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(within(log()).getByText("make it rhyme")).toBeInTheDocument();
    expect(log()).toHaveAttribute("aria-busy", "false");
    expect(screen.queryByText(/^(?:Replying|Running)$/u)).toBeNull();
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
  });

  it("copies a message as shown, hidden characters spelled out", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={engineWith({
          events: [event("assistant", { text: "hi\u200Bthere\nbye" })],
        })}
        bot={bot}
      />,
    );
    const bubble = within(log()).getByText(/^hi/u);

    await user.click(bubble);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    await user.pointer({ keys: "[MouseRight]", target: bubble });
    await user.click(screen.getByRole("menuitem", { name: "Copy message" }));

    await expect(navigator.clipboard.readText()).resolves.toBe(
      "hiU+200Bthere\nbye",
    );
  });

  it("offers to copy text selected before a right click, not the word the click selects", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("assistant", { text: "first answer" }),
            event("user", { text: "second words" }),
          ],
        })}
        bot={bot}
      />,
    );
    const first = within(log()).getByText("first answer");
    const second = within(log()).getByText("second words");
    const select = (element: HTMLElement) => {
      const range = document.createRange();
      range.selectNodeContents(element);
      document.getSelection()?.removeAllRanges();
      document.getSelection()?.addRange(range);
    };

    // macOS selects the word under a secondary press ahead of contextmenu.
    document.addEventListener(
      "contextmenu",
      () => {
        select(first);
      },
      { capture: true, once: true },
    );
    const items = () =>
      screen.getAllByRole("menuitem").map((item) => item.textContent);
    await user.pointer({ keys: "[MouseRight]", target: first });
    expect(items()[0]).toBe("Copy message");
    await user.keyboard("{Escape}");

    await user.keyboard("{Control>}");
    await user.pointer({ keys: "[MouseLeft>]", target: second });
    select(second);
    fireEvent.contextMenu(second);
    await user.pointer({ keys: "[/MouseLeft]", target: second });
    await user.keyboard("{/Control}");
    expect(items()[0]).toBe("Copy message");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    select(first);
    fireEvent.pointerDown(first, { button: 2 });
    fireEvent.contextMenu(first, { button: 2 });
    // Two copies, so each says of what.
    expect(items().slice(0, 2)).toEqual(["Copy", "Copy message"]);
    await user.click(screen.getByRole("menuitem", { name: "Copy" }));
    await expect(navigator.clipboard.readText()).resolves.toBe("first answer");
  });

  it("shows a chat without its channel messages", () => {
    const channel = [
      event("channel", { text: "discord bad id\nnot parsed" }),
      event("channel", { text: "slack 17.01 in U0PERSON1\nhelp" }),
      event("channel", { text: "slack 17.02 out Night Owl\nOn it." }),
      event("channel", { text: "slack 17.03 failed Night Owl\napproval" }),
    ];
    const leaked =
      /not parsed|help|On it|approval|me too|channel|slack|discord|U0PERSON|17\.0/iu;
    const { rerender } = render(
      <Conversation engine={engineWith({ events: channel })} bot={bot} />,
    );
    expect(log()).toHaveTextContent("No messages yet");
    expect(log()).not.toHaveTextContent(leaked);

    rerender(
      <Conversation
        engine={engineWith({
          events: [
            ...channel,
            event("user", { text: "summarize" }),
            event("ai_started"),
            event("channel", { text: "slack 17.04\nme too" }),
            event("assistant", { text: "Three points." }),
          ],
        })}
        bot={bot}
      />,
    );
    // The chat's own message and its reply still show around them.
    expect(log()).toHaveTextContent("summarize");
    expect(log()).toHaveTextContent("Three points.");
    expect(log()).not.toHaveTextContent(leaked);
  });

  it("asks before a connection write and words its failure without nodes", () => {
    const requested = event("approval_requested", {
      text: "/discord send Team server\nchannel: 1\ntext: ship it",
      approvalId: 9n,
    });
    const engine = engineWith({ events: [requested] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(
      within(log()).getByRole("article", { name: "Approval needed" }),
    ).toHaveTextContent("Send message on Discord");

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            requested,
            event("approval_approved", { approvalId: 9n }),
            event("error", { text: "forbidden", approvalId: 9n }),
          ],
        }}
        bot={bot}
      />,
    );
    const card = within(log()).getByRole("article", { name: "Approved" });
    expect(card).toHaveTextContent("Error · Not allowed.");
    expect(card).not.toHaveTextContent("node");
  });

  it.each([
    ["ok", "Output"],
    ["MCP tool failed", "Error · The MCP tool reported a failure."],
  ])("words an approved MCP call that ended with %j", (text, shown) => {
    const engine = engineWith({
      events: [
        event("approval_requested", {
          text: '/mcp call to an MCP server. Approve only this exact call.\nserver: "Tracker" 4\ntool: "create_issue"',
          approvalId: 9n,
        }),
        event("approval_approved", { approvalId: 9n }),
        event("result", { text, approvalId: 9n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    const card = within(log()).getByRole("article", { name: "Approved" });
    expect(card).toHaveTextContent(shown);
    // What was approved stays in full.
    expect(card).toHaveTextContent('tool: "create_issue"');
    if (text !== "ok") {
      expect(card).not.toHaveTextContent("Output");
    }
  });

  it("treats a device's /say as chat and shows the AI's room-bound approval", () => {
    const typed = event("user", { text: "/say slack ship it" });
    const engine = engineWith({ events: [typed] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    // Plain chat, not a command; it is replying only once its turn starts.
    expect(screen.queryByText(/^(?:Running|Replying)$/u)).toBeNull();
    expect(bubble("/say slack ship it")).not.toHaveClass("font-mono");

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            typed,
            event("ai_started"),
            event("approval_requested", {
              text: "/say slack ship it",
              approvalId: 9n,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    const card = within(log()).getByRole("article", {
      name: "Approval needed",
    });
    expect(screen.getByText("Needs approval")).toBeInTheDocument();
    expect(card).toHaveTextContent("Requested by the bot for you");
    expect(card).toHaveTextContent("Send message to the linked Slack room");
  });

  it("words the AI's channel actions for the room and marks read messages untrusted", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "post it and check replies" }),
        event("ai_started"),
        event("ai_tool", { text: "/say slack ship it" }),
        event("result", { text: "sent" }),
        event("ai_tool", { text: "/react discord 42 👍" }),
        event("error", { text: "unavailable" }),
        event("ai_tool", { text: "/recent slack" }),
        event("result", { text: '"<b>hi</b>"' }),
        event("assistant", { text: "Done" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(runTexts()).toEqual(["3 tool calls"]);
    await openRuns(user);
    expect(shownCalls()).toHaveLength(3);
    const sent = toolCall("Sent to Slack room");
    await user.click(within(sent).getByText("Sent to Slack room"));
    expect(within(sent).getByText("ship it")).toBeVisible();
    expect(sent).not.toHaveTextContent(/\/say|Scout|linked|for you/u);
    const reacted = toolCall("Couldn't react in Discord room");
    await user.click(
      within(reacted).getByText("Couldn't react in Discord room"),
    );
    expect(reacted).toHaveTextContent(
      "Error · Not sent. No linked room could be reached.",
    );
    const read = toolCall("Read Slack room");
    await user.click(within(read).getByText("Read Slack room"));
    expect(within(read).getByText("External, untrusted")).toBeVisible();
    expect(within(read).getByText('"<b>hi</b>"')).toBeVisible();
    expect(log().querySelector("b")).toBeNull();
    expect(log()).not.toHaveTextContent("node");
  });

  it.each([
    ["wide", true],
    ["narrow", false],
  ])("names a titled chat by its title, then its bot (%s)", (_, wide) => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: wide,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const room: ChatRoom = {
      id: 10,
      botId: 1,
      members: [],
      title: "Release notes",
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    };
    const { rerender } = render(
      <Conversation engine={engineWith()} bot={bot} room={room} />,
    );

    const profile = screen.getByRole("button", {
      name: "Release notes Scout Open profile",
    });
    expect(within(profile).getByText("Release notes")).toBeVisible();
    const engine = engineWith({ events: [event("user"), event("ai_started")] });
    rerender(<Conversation engine={engine} bot={bot} room={room} />);
    expect(profile).toHaveAccessibleName(
      "Release notes Scout Replying Open profile",
    );
    const name = "Release notes, Scout";
    expect(screen.getByRole("region", { name })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name })).toBeInTheDocument();
    expect(log()).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Mention a participant" }),
    ).toBeNull();

    // Without a title of its own the bot stands for the chat.
    rerender(
      <Conversation
        engine={engine}
        bot={bot}
        room={{ ...room, title: "General" }}
      />,
    );
    expect(
      screen.getByRole("button", { name: "Open profile for Scout Replying" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Scout" })).toBeInTheDocument();
    expect(screen.queryByText("General")).toBeNull();
  });

  it("dates the first message of each new day and starts a new group there", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "undated", at: 0 }),
        event("user", { text: "evening", at: december(19, 21) }),
        event("user", {
          text: "before midnight",
          at: december(19, 23, 59),
        }),
        event("user", { text: "after midnight", at: december(20, 0, 1) }),
        event("user", { text: "same day", at: december(20, 8) }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    // Above the first dated message and where the day changes, never for 1970.
    expect(dayDates()).toEqual(["2026-12-19", "2026-12-20"]);
    const divider = within(log()).getByText(
      new Intl.DateTimeFormat(undefined, { dateStyle: "full" }).format(
        december(20, 0, 1),
      ),
    );
    const items = within(log()).getAllByRole("listitem");
    const index = items.findIndex((item) => item.contains(divider));
    expect(items[index + 1]).toHaveTextContent("after midnight");
    // The device's run of messages starts over below the date.
    expect(items[index - 1]).toHaveTextContent("before midnight");
    expect(items[index + 1]?.querySelector(".sr-only")).toHaveTextContent(
      "You",
    );
    expect(within(log()).getAllByText("You")).toHaveLength(3);
  });

  it("shows no dates for a log written before events had times", () => {
    const engine = engineWith({
      events: [
        event("user", { text: "old" }),
        event("ai_started"),
        event("assistant", { text: "Older still." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(dayDates()).toEqual([]);
    expect(log()).not.toHaveTextContent("1970");
  });

  it("gives each run of messages the time of its last one, also after a reload", () => {
    vi.useFakeTimers({ now: december(20, 12), toFake: ["Date"] });
    onTestFinished(() => {
      vi.useRealTimers();
    });
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("user", { text: "one", at: december(20, 9, 1) }),
            event("user", { text: "two", at: december(20, 9, 2) }),
            event("ai_started", { at: december(20, 9, 3) }),
            event("ai_delta", { text: "Let me see.", at: december(20, 9, 4) }),
            event("ai_boundary", { text: "11", at: december(20, 9, 5) }),
            ...ran("/schedule now", { at: december(20, 9, 5) }),
            event("assistant", {
              text: "Let me see.All done.",
              at: december(20, 9, 8),
            }),
            event("user", { text: "undated" }),
            event("ai_started", { at: december(20, 9, 9) }),
            event("ai_delta", { text: "Still", at: december(20, 9, 10) }),
          ],
        })}
        bot={bot}
      />,
    );
    const stamps = (text: string) =>
      Array.from(
        bubble(text).closest("li")?.querySelectorAll("time") ?? [],
        (time) => time.getAttribute("datetime"),
      );
    const iso = (minute: number) => new Date(december(20, 9, minute));
    expect(stamps("one")).toEqual([]);
    expect(stamps("two")).toEqual([iso(2).toISOString()]);
    expect(stamps("Let me see.")).toEqual([]);
    expect(stamps("All done.")).toEqual([iso(8).toISOString()]);
    expect(stamps("undated")).toEqual([]);
    // Nothing while it is written.
    expect(stamps("Still")).toEqual([]);
    expect(within(log()).getByText("Today")).toBeVisible();
  });

  it("keeps an unsent draft per chat across switches until it is sent", async () => {
    const user = userEvent.setup();
    const drafts = new Map<bigint, string>();
    const send = vi.fn(() => true);
    const engine = engineWith({ send });
    const other: Bot = { id: 1, name: "Scout", sessionId: 12n };
    const { rerender } = render(
      <Conversation key="10" engine={engine} bot={bot} drafts={drafts} />,
    );
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "half a thought",
    );

    rerender(
      <Conversation key="12" engine={engine} bot={other} drafts={drafts} />,
    );
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue("");

    rerender(
      <Conversation key="10" engine={engine} bot={bot} drafts={drafts} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    expect(field).toHaveValue("half a thought");

    await user.type(field, "{Enter}");
    expect(send).toHaveBeenLastCalledWith(bot.sessionId, "half a thought");
    expect(field).toHaveValue("");
    expect(drafts.has(bot.sessionId)).toBe(false);
  });
});

describe("Conversation with images in several messages", () => {
  it("loads imported captions and image-only messages from their final event cursors", async () => {
    const rpc = vi.spyOn(domainRpc, "invoke").mockResolvedValue({
      status: 200,
      bytes: Uint8Array.from(PNG),
      mime: "image/png",
      raw: "",
      etag: "",
      browser: false,
    });
    onTestFinished(() => {
      rpc.mockRestore();
    });
    const part = event("import_user_part", { text: "Photo " });
    const sent = event("import_user", { text: "caption", imageCount: 1 });
    const answer = event("import_assistant", { imageCount: 1 });
    const engine = engineWith({
      status: "offline",
      key: "ab".repeat(32),
      events: [part, sent, answer],
    });
    render(<Conversation engine={engine} bot={bot} />);
    await waitFor(() => {
      expect(log().querySelectorAll(PICTURE)).toHaveLength(2);
    });
    expect(
      rpc.mock.calls.map(([, method, options]) => [
        method,
        options?.target,
        options?.index,
      ]),
    ).toEqual([
      [RpcMethod.IMAGE_DOWNLOAD, sent.cursor, 0],
      [RpcMethod.IMAGE_DOWNLOAD, answer.cursor, 0],
    ]);
    expect(bubble("Photo caption").closest("li")).toHaveTextContent("You");
    const galleries = within(log()).getAllByRole("group", { name: "1 image" });
    expect(galleries[1]?.closest("li")).toHaveTextContent("Scout");
    expect(log().querySelectorAll('[data-slot="bubble"]')).toHaveLength(1);
  });

  it("keeps the arrow keys to the message whose image is open", async () => {
    // Distinguish the raw replies by cursor and image index, not a URL.
    const rpc = vi
      .spyOn(domainRpc, "invoke")
      .mockImplementation((_key, _method, options) => {
        const label = `${String(options?.target)}/${String(options?.index)}`;
        return Promise.resolve({
          status: 200,
          bytes: Uint8Array.from([
            ...PNG,
            ...Array.from(label, (char) => char.charCodeAt(0)),
          ]),
          mime: "image/png",
          raw: "",
          etag: "",
          browser: false,
        });
      });
    onTestFinished(() => {
      rpc.mockRestore();
    });
    const sent = event("user", { text: "Which one?", imageCount: 2 });
    const received = event("assistant_images", { imageCount: 3 });
    const engine = engineWith({
      // Offline, a chat with a key asks for nothing but its images.
      status: "offline",
      key: "ab".repeat(32),
      events: [sent, received],
    });
    render(<Conversation engine={engine} bot={bot} />);
    const user = userEvent.setup();
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "my draft");

    const tile = ({ imageCount }: ChatEvent, position: number) =>
      within(
        within(log()).getByRole("group", {
          name: `${String(imageCount)} images`,
        }),
      ).getByRole("button", { name: `Open image ${String(position)}` });
    const expectShown = async (message: ChatEvent, position: number) => {
      const name = `Image ${String(position)} of ${String(message.imageCount)}`;
      const label = `${String(message.cursor)}/${String(position - 1)}`;
      expect(
        await within(screen.getByRole("dialog", { name })).findByRole("img", {
          name,
        }),
      ).toHaveAttribute(
        "src",
        `data:image/png;base64,${btoa(String.fromCharCode(...PNG) + label)}`,
      );
    };

    // Past its last image comes its first, not the next message's.
    await user.click(tile(sent, 2));
    await expectShown(sent, 2);
    await user.keyboard("{ArrowRight}");
    await expectShown(sent, 1);
    await user.keyboard("{ArrowLeft}");
    await expectShown(sent, 2);
    await user.keyboard("{ArrowLeft}{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(tile(sent, 1)).toHaveFocus();

    // Before its first image comes its last, not the message above's.
    await user.click(tile(received, 1));
    await expectShown(received, 1);
    await user.keyboard("{ArrowLeft}");
    await expectShown(received, 3);
    await user.keyboard("{Escape}");
    expect(tile(received, 3)).toHaveFocus();

    expect(field).toHaveValue("my draft");
    expect(engine.send).not.toHaveBeenCalled();
  });
});

describe("Conversation message links", () => {
  it.each([
    ["the page itself put it on the pane", "main", true],
    ["the page itself put it on Back", "button", true],
    ["the user is on a control of the pane", "button", false],
  ] as const)("with the focus where %s", (_where, role, moves) => {
    const sent = event("user", { text: "the linked words" });
    render(
      <main tabIndex={-1}>
        <Button>Back</Button>
        <Conversation engine={engineWith({ events: [sent] })} bot={bot} />
      </main>,
    );
    const before =
      role === "main"
        ? screen.getByRole("main")
        : screen.getByRole("button", { name: "Back" });
    if (moves) focusQuietly(before);
    else before.focus();
    window.history.replaceState(
      null,
      "",
      `/chats/10/messages/${String(sent.cursor)}`,
    );
    fireEvent.popState(window);
    expect(bubble("the linked words")).toHaveAttribute("aria-current", "true");
    expect(moves ? bubble("the linked words") : before).toHaveFocus();
  });

  it("copies a clean link to a user message by right click and keyboard", async () => {
    const user = userEvent.setup();
    const sent = event("user", { text: "What time is it?" });
    window.history.replaceState(null, "", "/chats/10?chat=9&from=mail#pair=no");
    render(<Conversation engine={engineWith({ events: [sent] })} bot={bot} />);
    const message = bubble("What time is it?");

    await user.pointer({ keys: "[MouseRight]", target: message });
    await user.click(screen.getByRole("menuitem", { name: "Copy link" }));
    expect(await screen.findByText("Copied.")).toBeInTheDocument();
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, sent.cursor),
    );

    await navigator.clipboard.writeText("");
    message.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    screen.getByRole("menuitem", { name: "Copy link" }).focus();
    await user.keyboard("{Enter}");
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, sent.cursor),
    );
    expect(message).toHaveFocus();
  });

  it("links each message of a reply split by a tool call", async () => {
    const user = userEvent.setup();
    const started = event("ai_started");
    const said = event("ai_delta", { text: "Checking." });
    const split = event("ai_boundary", { text: "9" });
    const events = [
      started,
      said,
      split,
      ...ran("/time"),
      event("assistant", { text: "Checking.It is noon." }),
    ];
    render(<Conversation engine={engineWith({ events })} bot={bot} />);

    await user.pointer({
      keys: "[MouseRight]",
      target: bubble("Checking."),
    });
    await user.click(screen.getByRole("menuitem", { name: "Copy link" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, started.cursor),
    );

    await pickFromKeyboard(user, bubble("It is noon."), "Copy link");
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, split.cursor),
    );
  });

  it("copies on plain HTTP and puts the selection and focus back", async () => {
    const user = userEvent.setup();
    withoutClipboard();
    const selected = withCopyCommand(() => true);
    const first = event("user", { text: "first words" });
    const second = event("assistant", { text: "second words" });
    render(
      <Conversation
        engine={engineWith({ events: [first, second] })}
        bot={bot}
      />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "my draft");
    const message = bubble("second words");
    const other = bubble("first words");

    message.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    screen.getByRole("menuitem", { name: "Copy link" }).focus();
    // Unlike browsers, jsdom drops the selection on every focus change, the
    // last one being the menu's return to the message right before the copy.
    message.addEventListener(
      "focus",
      () => {
        document.getSelection()?.selectAllChildren(other);
      },
      { once: true },
    );
    await user.keyboard("{Enter}");

    expect(await screen.findByText("Copied.")).toBeInTheDocument();
    const link = linkTo(10n, second.cursor);
    expect(selected).toEqual([link]);
    expect(document.getSelection()?.toString()).toBe("first words");
    expect(screen.queryByText(link)).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(message).toHaveFocus();
    expect(field).toHaveValue("my draft");
    document.getSelection()?.removeAllRanges();
  });

  it.each([
    [
      "the browser refuses the clipboard",
      () => {
        vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
          new DOMException("Write permission denied.", "NotAllowedError"),
        );
      },
    ],
    [
      "plain HTTP has no copy command either",
      () => {
        withoutClipboard();
      },
    ],
    [
      "the browser refuses the copy command",
      () => {
        withoutClipboard();
        withCopyCommand(() => false);
      },
    ],
    [
      "the copy command throws",
      () => {
        withoutClipboard();
        withCopyCommand(() => {
          throw new DOMException("Copying is blocked.", "SecurityError");
        });
      },
    ],
  ])("shows the link to copy by hand when %s", async (_why, block) => {
    const user = userEvent.setup();
    block();
    const answer = event("assistant", { text: "It is noon." });
    render(
      <Conversation engine={engineWith({ events: [answer] })} bot={bot} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "my draft");
    const message = bubble("It is noon.");

    await pickFromKeyboard(user, message, "Copy link");

    const dialog = await screen.findByRole("dialog", {
      name: "Copy message link",
    });
    const link = within(dialog).getByRole("textbox", { name: "Message link" });
    const url = linkTo(10n, answer.cursor);
    expect(link).toHaveValue(url);
    expect(link).toHaveAttribute("readonly");
    expect(link).toHaveFocus();
    expect(link).toHaveProperty("selectionStart", 0);
    expect(link).toHaveProperty("selectionEnd", url.length);
    expect(screen.queryByText("Copied.")).not.toBeInTheDocument();
    // Nothing of a refused copy stays on the page.
    expect(screen.queryByText(url)).not.toBeInTheDocument();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(message).toHaveFocus();
    });
    expect(field).toHaveValue("my draft");
  });
});

describe("Stopping a reply with Escape", () => {
  /** Shows a chat with an open reply, to `turn`, below a finished one. */
  function replying(overrides: Partial<Engine> = {}) {
    const started = event("ai_started");
    const engine = engineWith({
      events: [
        event("assistant", { text: "Earlier answer." }),
        event("user", { text: "write a poem" }),
        started,
      ],
      ...overrides,
    });
    const chat = (props: Partial<ComponentProps<typeof Conversation>> = {}) => (
      <Conversation engine={engine} bot={bot} {...props} />
    );
    const { rerender } = render(chat());
    return {
      engine,
      turn: started.cursor,
      field: screen.getByRole("textbox", { name: "Message" }),
      show: (props: Partial<ComponentProps<typeof Conversation>>) => {
        rerender(chat(props));
      },
      user: userEvent.setup(),
    };
  }

  it("asks once while the stop is pending, again after a refusal, and keeps the draft", async () => {
    let answer: (accepted: boolean) => void = () => undefined;
    const cancel = vi.fn(
      () =>
        new Promise<boolean>((resolve) => {
          answer = resolve;
        }),
    );
    const { engine, field, turn, user } = replying({ cancel });

    await user.type(field, "half a thought{Escape}");
    expect(cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, turn);
    await user.keyboard("{Escape}");
    expect(cancel).toHaveBeenCalledOnce();
    expect(field).toHaveValue("half a thought");
    expect(field).toHaveFocus();

    await act(async () => {
      answer(false);
      await Promise.resolve();
    });
    await user.keyboard("{Escape}");
    expect(cancel).toHaveBeenCalledTimes(2);
    expect(cancel).toHaveBeenLastCalledWith(bot.sessionId, turn);
    expect(field).toHaveValue("half a thought");
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("does not ask again for a reply the Stop button is stopping", async () => {
    const { engine, user } = replying();
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
  });

  it.each([
    ["nothing", () => document.body],
    ["the log", () => log()],
    ["a message", () => bubble("Earlier answer.")],
  ])("works with the focus on %s", async (_where, target) => {
    const { engine, turn, user } = replying();
    target().focus();
    expect(target()).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, turn);
  });

  it("leaves Escape to an input method, and ignores a held or modified one", () => {
    const { engine, field, turn } = replying();
    field.focus();
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    fireEvent.keyDown(field, { key: "Escape", isComposing: true });
    fireEvent.keyDown(field, { key: "Escape", keyCode: 229 });
    fireEvent.compositionEnd(field, { data: "안녕" });
    // Chromium on macOS can follow with a normal keydown of the same press.
    fireEvent.keyDown(field, { key: "Escape", keyCode: 27 });
    fireEvent.keyUp(field, { key: "Escape", keyCode: 27 });
    expect(engine.cancel).not.toHaveBeenCalled();
    for (const press of [
      { repeat: true },
      { shiftKey: true },
      { ctrlKey: true },
      { altKey: true },
      { metaKey: true },
    ]) {
      fireEvent.keyDown(field, { key: "Escape", ...press });
    }
    expect(engine.cancel).not.toHaveBeenCalled();
    expect(field).toHaveValue("안녕");

    fireEvent.keyDown(field, { key: "Escape", keyCode: 27 });
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, turn);
  });

  it("closes the formatting tools first", async () => {
    const { engine, field, user } = replying();
    field.focus();
    await user.click(screen.getByRole("button", { name: "Formatting" }));
    expect(
      screen.getByRole("toolbar", { name: "Formatting" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("toolbar", { name: "Formatting" })).toBeNull();
    expect(engine.cancel).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
  });

  it("closes an open menu first", async () => {
    const { engine, user } = replying();
    bubble("Earlier answer.").focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(
      screen.getByRole("menu", { name: "Quick actions" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(engine.cancel).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
  });

  it("closes an open dialog first", async () => {
    const { engine, user } = replying();
    withoutClipboard();
    await pickFromKeyboard(user, bubble("Earlier answer."), "Copy link");
    await screen.findByRole("dialog", { name: "Copy message link" });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(engine.cancel).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(bubble("Earlier answer.")).toHaveFocus();
    });
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
  });

  it.each([
    ["sent", "user"],
    ["received", "assistant_images"],
  ])("closes a %s image open larger first", async (_which, kind) => {
    const { engine, field, user } = replying({
      events: [event(kind, { imageCount: 1 }), event("ai_started")],
    });
    const tile = screen.getByRole("button", { name: "Open image 1" });
    await user.click(tile);
    expect(screen.getByRole("dialog", { name: "Image" })).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(tile).toHaveFocus();
    expect(engine.cancel).not.toHaveBeenCalled();
    // The reply was there to stop all along.
    field.focus();
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
  });

  it("leaves Escape to a field outside the chat", async () => {
    const { engine, user } = replying();
    render(<Input aria-label="Search chats" />);
    await user.type(
      screen.getByRole("textbox", { name: "Search chats" }),
      "poem{Escape}",
    );
    expect(engine.cancel).not.toHaveBeenCalled();
  });

  it("does nothing in a chat out of sight until it shows", async () => {
    const { engine, show, turn, user } = replying();
    show({ visible: false });
    await user.keyboard("{Escape}");
    expect(engine.cancel).not.toHaveBeenCalled();

    show({ visible: true });
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(bot.sessionId, turn);
  });

  it.each<[string, Partial<Engine>]>([
    ["offline", { status: "offline" }],
    ["with no reply open", { events: [] }],
  ])("does nothing %s", async (_when, overrides) => {
    const { engine, field, user } = replying(overrides);
    await user.type(field, "draft{Escape}");
    expect(engine.cancel).not.toHaveBeenCalled();
    expect(field).toHaveValue("draft");
  });
});

describe("Conversation while a reply has nothing to show yet", () => {
  /**
   * Takes the one waiting bubble in the log. The check returned says that it
   * is still the only one, at the end of the log, and that its entry never
   * left the page since the last check, which would restart its animation.
   */
  function watchBubble() {
    const [waiting] = waitingBubbles();
    const entry = waiting?.closest("li");
    const list = log().querySelector("ol");
    if (waiting === undefined || !entry || list === null) {
      throw new Error("the reply does not show that it is under way");
    }
    const observer = new MutationObserver(() => undefined);
    observer.observe(list, { childList: true });
    const kept = () => {
      const shown = waitingBubbles();
      expect(shown).toHaveLength(1);
      expect(shown[0]).toBe(waiting);
      expect(waiting).toBeVisible();
      expect(entries().at(-1)).toBe(entry);
      expect(
        observer
          .takeRecords()
          .flatMap((record) => Array.from(record.removedNodes)),
      ).not.toContain(entry);
    };
    kept();
    return { entry, kept };
  }

  it("keeps one bubble below a reply that starts with many calls, until its words", async () => {
    const show = growing([
      event("user", { text: "Check everything" }),
      event("ai_started"),
    ]);
    const { entry, kept } = watchBubble();
    expect(avatars()).toEqual([null, "Scout"]);

    for (let call = 1; call <= 11; call += 1) {
      show(event("ai_tool", { text: "/shell command" }));
      kept();
      // The avatar stays with the bubble as their run comes in above it.
      expect(avatars()).toEqual([null, null, "Scout"]);
      show(event("result", { text: "Command succeeded" }));
      kept();
    }
    expect(runTexts()).toEqual(["11 tool calls"]);
    expect(runLine().parentElement?.querySelector("ul")).toBeNull();
    // Both name the bot, for assistive technology.
    expect(entries()[1]).toHaveTextContent(/^Scout/u);
    expect(entry).toHaveTextContent(/^Scout · replying$/u);

    // The words flow in, in the bubble's place, below the calls.
    show(event("ai_delta", { text: "All fine." }));
    await waitFor(() => {
      expect(bubble("All fine.").closest("li")).toBe(entry);
    });
    expect(waitingBubbles()).toEqual([]);
    show(event("assistant", { text: "All fine." }));
    expect(waitingBubbles()).toEqual([]);
    expect(avatars()).toEqual([null, null, "Scout"]);
  });

  it.each([
    [
      "more words",
      () => [event("ai_delta", { text: " It is noon." })],
      /It is noon\./u,
    ],
    ["the end", () => [event("assistant", { text: "Checking." })], null],
    ["a stop", () => [event("ai_cancelled")], /Reply stopped by you/u],
    [
      "a failure",
      () => [event("ai_failed", { text: "unavailable" })],
      /Reply failed/u,
    ],
  ])("shows it again after a call, until %s", async (_what, next, said) => {
    const show = growing([
      event("user", { text: "What time is it?" }),
      event("ai_started"),
      event("ai_delta", { text: "Checking." }),
    ]);
    expect(waitingBubbles()).toEqual([]);

    show(
      event("ai_boundary", { text: "9" }),
      event("ai_tool", { text: "/time" }),
    );
    const { kept } = watchBubble();
    expect(bubble("Checking.")).toBeVisible();
    show(event("result", { text: "12:00" }));
    kept();
    show(event("ai_tool", { text: "/schedule list" }));
    kept();
    // The words come before the calls: they alone have the avatar.
    expect(avatars()).toEqual([null, "Scout", null, null]);

    show(...next());
    if (said === null) {
      // Nothing more was said: no empty entry stays below the calls.
      expect(entries()).toHaveLength(3);
    } else {
      expect(entries()).toHaveLength(4);
      // Words flow in; a stop or failure shows at once.
      await waitFor(() => {
        expect(entries().at(-1)).toHaveTextContent(said);
      });
    }
    expect(waitingBubbles()).toEqual([]);
    expect(bubble("Checking.")).toBeVisible();
  });

  it("shows it once, below the call, while words before the call are held back", () => {
    const show = growing([
      event("user", { text: "What time is it?" }),
      event("ai_started"),
    ]);
    const { kept } = watchBubble();
    show(
      event("ai_boundary", { text: "9" }),
      event("ai_tool", { text: "/shell status" }),
    );
    kept();
    expect(entries()).toHaveLength(3);
    expect(avatars()).toEqual([null, null, "Scout"]);

    // The words take their place above the call and open the run.
    show(
      event("ai_delta", { text: "Checking." }),
      event("result", { text: "Command succeeded" }),
    );
    watchBubble();
    expect(entries()).toHaveLength(4);
    expect(entries()[1]).toContainElement(bubble("Checking."));
    fireEvent.click(runLine());
    expect(entries()[2]).toHaveTextContent("Checked Git status");
    expect(within(log()).getByText("Checked Git status")).toBeVisible();
    expect(avatars()).toEqual([null, "Scout", null, null]);
  });

  it("keeps it in place when only blank lines came before a call", () => {
    const show = growing([
      event("user", { text: "What time is it?" }),
      event("ai_started"),
    ]);
    const { kept } = watchBubble();
    show(event("ai_delta", { text: "\n\n" }));
    kept();
    show(
      event("ai_boundary", { text: "2" }),
      event("ai_tool", { text: "/time" }),
    );
    kept();
    // No empty entry leads the run in place of the call.
    expect(entries()).toHaveLength(3);
    expect(avatars()).toEqual([null, null, "Scout"]);
  });

  it("keeps it below an approval while the user decides and the action runs", async () => {
    const show = growing([
      event("user", { text: "Clean up" }),
      event("ai_started"),
    ]);
    const { kept } = watchBubble();
    show(
      event("approval_requested", { text: "/run rm old.log", approvalId: 6n }),
    );
    kept();
    expect(screen.getByText("Needs approval")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();

    show(event("approval_approved", { approvalId: 6n }));
    kept();
    show(event("result", { text: "", approvalId: 6n }));
    kept();
    show(event("assistant", { text: "Cleaned up." }));
    await waitFor(() => {
      expect(bubble("Cleaned up.")).toBeVisible();
    });
    expect(waitingBubbles()).toEqual([]);
  });
});

describe("Conversation with tool calls in a row", () => {
  it("counts them from the first on and lists them only once opened", async () => {
    const user = userEvent.setup();
    const show = growing([
      event("user", { text: "What is planned?" }),
      event("ai_started"),
    ]);
    expect(runTexts()).toEqual([]);

    show(event("ai_tool", { text: "/schedule now" }));
    expect(runTexts()).toEqual(["1 tool call · Running…"]);
    expect(runLine()).toHaveAttribute("title", "1 tool call · Running…");
    expect(runLine()).toBeVisible();
    expect(shownCalls()).toEqual([]);

    show(event("result", { text: "ok" }));
    expect(runTexts()).toEqual(["1 tool call"]);
    expect(runLine()).toHaveAttribute("title", "1 tool call");
    expect(shownCalls()).toEqual([]);

    show(...ran("/schedule list"));
    expect(runTexts()).toEqual(["2 tool calls"]);
    expect(runLine()).toHaveAttribute("title", "2 tool calls");
    expect(shownCalls()).toEqual([]);

    show(event("ai_tool", { text: "/read disk.txt" }));
    expect(runTexts()).toEqual(["3 tool calls · Running…"]);
    expect(shownCalls()).toEqual([]);

    show(
      event("result", { text: "/dev/sda1 50%" }),
      event("assistant", { text: "Nothing today." }),
    );
    expect(runTexts()).toEqual(["3 tool calls"]);
    expect(shownCalls()).toEqual([]);

    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Read file disk.txt",
    ]);
  });

  it("shows steps of one turn running at once, each with its own end", async () => {
    const user = userEvent.setup();
    const build = event("ai_tool", { text: "/shell build" });
    const notes = event("ai_tool", { text: "/read notes.txt" });
    const show = growing([event("ai_started"), build, notes]);
    expect(runTexts()).toEqual(["2 tool calls · 2 running…"]);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Building the project…",
      "Reading file… notes.txt",
    ]);
    // The last one failed, but the line tells of progress until all ended.
    show(event("error", { text: "unavailable", callId: notes.cursor }));
    expect(runTexts()).toEqual(["2 tool calls · Running…"]);
    expect(runLine()).toHaveAttribute("title", "2 tool calls · Running…");
    expect(looksFailed()).toBe(false);
    show(event("result", { text: "Command succeeded", callId: build.cursor }));
    expect(runTexts()).toEqual(["2 tool calls · last one failed"]);
    expect(looksFailed()).toBe(true);
    expect(shownCalls()).toEqual([
      "Built the project",
      "Couldn't read file notes.txt",
    ]);
  });

  it("looks failed only while the last call is one that failed", async () => {
    const user = userEvent.setup();
    const show = growing([
      event("ai_started"),
      event("ai_tool", { text: "/schedule create" }),
      event("error", { text: "limited" }),
    ]);
    expect(runTexts()).toEqual(["1 tool call · failed"]);
    expect(runLine()).toHaveAttribute("title", "1 tool call · failed");
    expect(looksFailed()).toBe(true);

    show(...ran("/schedule list"));
    expect(runTexts()).toEqual(["2 tool calls"]);
    expect(runLine()).toHaveAttribute("title", "2 tool calls");
    expect(looksFailed()).toBe(false);

    show(
      event("ai_tool", { text: "/task list" }),
      event("error", { text: "limited" }),
    );
    const line = "3 tool calls · last one failed";
    expect(runTexts()).toEqual([line]);
    expect(runLine()).toHaveAttribute("title", line);
    expect(looksFailed()).toBe(true);

    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Couldn't create schedule",
      "Listed schedules",
      "Couldn't list tasks",
    ]);
  });

  it("goes by the last call made, not the last one to fail", async () => {
    const user = userEvent.setup();
    const build = event("ai_tool", { text: "/shell build" });
    const notes = event("ai_tool", { text: "/read notes.txt" });
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("ai_started"),
            build,
            notes,
            event("result", { text: "milk", callId: notes.cursor }),
            event("result", { text: "Command failed", callId: build.cursor }),
          ],
        })}
        bot={bot}
      />,
    );
    expect(runTexts()).toEqual(["2 tool calls"]);
    expect(looksFailed()).toBe(false);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Build failed", "Read file notes.txt"]);
  });

  it("does not look failed when stopped after a failure", () => {
    const show = growing([
      event("ai_started"),
      event("ai_tool", { text: "/schedule create" }),
      event("error", { text: "limited" }),
      event("ai_tool", { text: "/task list" }),
    ]);
    show(event("ai_cancelled"));
    expect(runTexts()).toEqual(["2 tool calls · 1 stopped"]);
    expect(looksFailed()).toBe(false);
  });

  it("looks failed after a refused call, but not after a denied approval", () => {
    const show = growing([
      event("ai_started"),
      ...ran("/schedule list"),
      event("approval_requested", { text: "/run sudo ls", approvalId: 5n }),
    ]);
    show(event("approval_denied", { approvalId: 5n }));
    expect(runTexts()).toEqual(["1 tool call"]);
    expect(looksFailed()).toBe(false);

    show(
      event("ai_tool", { text: "/read notes.txt" }),
      event("error", { text: "forbidden" }),
    );
    expect(runTexts()).toEqual(["1 tool call", "1 tool call · failed"]);
  });

  it("goes by the call made last, also after an earlier quiet one fails late", () => {
    const started = event("ai_started");
    const quiet = event("ai_tool", { text: "/room call 2" });
    const last = event("ai_tool", { text: "/schedule now" });
    const show = growing([
      started,
      quiet,
      last,
      event("result", { text: "ok", callId: last.cursor }),
    ]);
    show(event("error", { text: "limited", callId: quiet.cursor }));
    expect(runTexts()).toEqual(["2 tool calls"]);
    expect(looksFailed()).toBe(false);
  });

  it("words the failure anew when the language changes", async () => {
    onTestFinished(() => act(() => setLocale("en")));
    render(
      <Conversation
        engine={engineWith({
          events: [
            event("ai_started"),
            event("ai_tool", { text: "/schedule create" }),
            event("error", { text: "limited" }),
          ],
        })}
        bot={bot}
      />,
    );
    const line = within(log()).getByTitle(/· failed$/u);
    await act(() => setLocale("ko"));
    expect(line).toHaveTextContent(/· 실패$/u);
    expect(line).toHaveAttribute("title", line.textContent);
  });

  it("stays as the user left it, open or closed again, while more arrive", async () => {
    const user = userEvent.setup();
    const show = growing([
      event("user", { text: "What is planned?" }),
      event("ai_started"),
      ...ran("/schedule now"),
    ]);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Checked time"]);

    show(event("ai_tool", { text: "/schedule list" }));
    expect(runTexts()).toEqual(["2 tool calls · Running…"]);
    expect(shownCalls()).toEqual(["Checked time", "Listing schedules…"]);
    show(event("result", { text: "ok" }));
    expect(runTexts()).toEqual(["2 tool calls"]);
    expect(shownCalls()).toEqual(["Checked time", "Listed schedules"]);

    const line = runLine();
    await user.click(line);
    expect(line.parentElement?.querySelector("ul")).toBeNull();
    expect(shownCalls()).toEqual([]);
    show(event("ai_tool", { text: "/task list" }));
    expect(runTexts()).toEqual(["3 tool calls · Running…"]);
    expect(shownCalls()).toEqual([]);
    show(event("result", { text: "ok" }), ...ran("/nodes list"));
    expect(runTexts()).toEqual(["4 tool calls"]);
    expect(shownCalls()).toEqual([]);

    await openRuns(user);
    show(event("assistant", { text: "Nothing today." }));
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed tasks",
      "Listed nodes",
    ]);
  });

  it("keeps an opened call as it is while more calls arrive", async () => {
    const user = userEvent.setup();
    const at = december(22, 9);
    const show = growing([
      event("ai_started", { at }),
      event("ai_tool", { text: "/read notes.txt", at }),
    ]);
    await openRuns(user);
    // There is nothing to open yet that its line does not say.
    expect(shownCalls()).toEqual(["Reading file… notes.txt"]);

    show(event("result", { text: "The latest notes", at: at + 840 }));
    const step = within(log()).getByTitle("Read file notes.txt");
    await user.click(step);
    step.focus();
    expect(within(log()).getByText("took 840 ms")).toBeVisible();
    expect(within(log()).getByText("The latest notes")).toBeVisible();
    show(event("ai_tool", { text: "/schedule list", at: at + 900 }));
    expect(step).toHaveFocus();
    expect(within(log()).getByText("The latest notes")).toBeVisible();
    expect(within(log()).getByText("Listing schedules…")).toBeVisible();

    await user.click(runLine());
    expect(step).not.toBeInTheDocument();
    expect(within(log()).queryByText("The latest notes")).toBeNull();
    await openRuns(user);
    expect(within(log()).queryByText("The latest notes")).toBeNull();
    await user.click(within(log()).getByTitle("Read file notes.txt"));
    expect(within(log()).getByText("The latest notes")).toBeVisible();
  });

  it("opens one run on its own, and a run that comes in later starts closed", async () => {
    const user = userEvent.setup();
    const show = growing([
      event("user", { text: "Check everything" }),
      event("ai_started"),
      ...ran("/schedule now"),
      event("ai_delta", { text: "Halfway." }),
      ...ran("/schedule list"),
    ]);
    expect(runTexts()).toEqual(["1 tool call", "1 tool call"]);
    await openRuns(user, runLines().slice(1));
    expect(shownCalls()).toEqual(["Listed schedules"]);

    show(event("ai_delta", { text: " Nearly." }), ...ran("/task list"));
    expect(runTexts()).toEqual(["1 tool call", "1 tool call", "1 tool call"]);
    expect(shownCalls()).toEqual(["Listed schedules"]);
  });

  it("opens each call on its own inside the run, and closes the run again", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "Check the node" }),
        event("ai_started"),
        event("ai_tool", { text: "/read user.txt" }),
        event("result", { text: "scout-user" }),
        event("ai_tool", { text: "/read uptime.txt" }),
        event("result", { text: "up 3 days" }),
        event("ai_tool", { text: "/read disk.txt" }),
        event("result", { text: "/dev/sda1 50%" }),
        event("assistant", { text: "All fine." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    const calls = [
      "Read file user.txt",
      "Read file uptime.txt",
      "Read file disk.txt",
    ];
    expect(shownCalls()).toEqual([]);
    await openRuns(user);
    expect(shownCalls()).toEqual(calls);
    const chat = within(log());
    const uptime = chat.getByTitle("Read file uptime.txt");
    expect(uptime).toBeVisible();
    expect(chat.queryByText("up 3 days")).toBeNull();

    // The output shows for the opened call alone.
    await user.click(uptime);
    expect(chat.getByText("up 3 days")).toBeVisible();
    expect(chat.queryByText("scout-user")).toBeNull();
    expect(chat.queryByText("/dev/sda1 50%")).toBeNull();

    // Closing it leaves the run open.
    await user.click(uptime);
    expect(chat.queryByText("up 3 days")).toBeNull();
    expect(shownCalls()).toEqual(calls);

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toEqual([]);
    });
    expect(runLine()).toBeVisible();

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toEqual(calls);
    });
  });

  it("names failed looks and pages once opened, and never shows the calls behind them", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "What is on the node?" }),
        event("ai_started"),
        event("ai_tool", { text: '/computer@7 {"type":"screenshot"}' }),
        event("result", { text: "Screen observed" }),
        event("ai_tool", {
          text: '/computer@7 {"type":"get_window_state","pid":4321,"window_id":8765}',
        }),
        event("result", { text: "Screen observation failed" }),
        event("ai_tool", { text: "/browser@7 open" }),
        event("result", { text: "Browser action failed" }),
        event("ai_tool", { text: '/computer@7 {"type":"vault"}' }),
        event("result", { text: "ok" }),
        event("ai_tool", { text: "/read status.txt" }),
        event("result", { text: "Screen observation failed" }),
        event("assistant", { text: "Two of them did not work." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    // The file that only holds such words did not fail to be read.
    expect(runLine()).toHaveTextContent(/^5 tool calls$/u);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Checked the screen",
      "Couldn't check a window",
      "Couldn't open a web page",
      "Used computer",
      "Read file status.txt",
    ]);
    // Only the file has something to open, besides the run itself.
    expect(log().querySelectorAll("details")).toHaveLength(2);
    await user.click(within(log()).getByTitle("Read file status.txt"));
    expect(within(log()).getByText("Screen observation failed")).toBeVisible();
    // Titles and other attributes included.
    expect(log().outerHTML).not.toMatch(
      /\/(?:computer|browser|read)\b|get_window_state|4321|8765|vault|Screen observed|Browser action/u,
    );
  });

  it.each<[string, () => ChatEvent[], string, string]>([
    [
      "still runs",
      () => [],
      "7 tool calls · 1 with unknown outcome · Running…",
      "Running a command…",
    ],
    [
      "was stopped",
      () => [event("ai_cancelled")],
      "7 tool calls · 1 stopped · 1 with unknown outcome",
      "Run a command · stopped",
    ],
    [
      "was cut off by a failure",
      () => [event("ai_failed", { text: "unavailable" })],
      "7 tool calls · reply failed · 1 with unknown outcome",
      "Run a command · reply failed",
    ],
    [
      "has no result",
      () => [event("assistant", { text: "All done." })],
      "7 tool calls · 1 without a result · 1 with unknown outcome",
      "Run a command · no result",
    ],
  ])(
    "hides shell commands and their output, old and new, when the last %s",
    async (_state, ending, line, last) => {
      const user = userEvent.setup();
      render(
        <Conversation
          engine={engineWith({
            events: [
              event("user", { text: "Release it" }),
              event("ai_started"),
              event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
              event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 2]` }),
              event("ai_tool", { text: `/run@2 ${PRIVATE_COMMAND}` }),
              event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
              event("ai_tool", { text: "/shell tests" }),
              event("result", { text: "Command failed" }),
              event("ai_tool", { text: "/shell build" }),
              event("result", { text: "Command succeeded" }),
              event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
              event("result", { text: PRIVATE_OUTPUT }),
              event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
              event("error", { text: PRIVATE_OUTPUT }),
              event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
              ...ending(),
            ],
          })}
          bot={bot}
        />,
      );
      expect(runLine()).toHaveTextContent(line);
      expect(runLine()).toHaveAttribute("title", line);
      expect(shownCalls()).toEqual([]);
      expectNothingPrivate();
      await openRuns(user);
      expect(shownCalls()).toEqual([
        "Command failed",
        "Ran a command",
        "Tests failed",
        "Built the project",
        "Ran a command · outcome unknown",
        "Couldn't run a command",
        last,
      ]);
      expectNothingPrivate();

      // Nor does it show in a call that opens.
      await openSteps(user);
      expectNothingPrivate();
    },
  );

  // Results do not name their call, and any text can look like the status
  // line of a command or lack it: no order or wording tells them apart.
  it.each([
    [
      "command and file, answered in turn, without a status line",
      [`/run ${PRIVATE_COMMAND}`, "/read notes.txt"],
      [PRIVATE_OUTPUT, "milk"],
      ["Ran a command", "Read file notes.txt"],
    ],
    [
      "command and file, the file first and ending like a command",
      [`/run ${PRIVATE_COMMAND}`, "/read notes.txt"],
      ["milk\n[exit status 0]", `${PRIVATE_OUTPUT}\n[exit status 1]`],
      ["Ran a command", "Read file notes.txt"],
    ],
    [
      "file and command, answered in turn",
      ["/read notes.txt", `/run ${PRIVATE_COMMAND}`],
      ["milk", `${PRIVATE_OUTPUT}\n[exit status 1]`],
      ["Read file notes.txt", "Ran a command"],
    ],
    [
      "file and command, the command first and without a status line",
      ["/read notes.txt", `/run ${PRIVATE_COMMAND}`],
      [PRIVATE_OUTPUT, "milk"],
      ["Read file notes.txt", "Ran a command"],
    ],
    [
      "two commands",
      [`/run ${PRIVATE_COMMAND}`, `/run ${PRIVATE_COMMAND}`],
      [
        `${PRIVATE_OUTPUT}\n[exit status 0]`,
        `${PRIVATE_OUTPUT}\n[exit status 1]`,
      ],
      ["Ran a command", "Ran a command"],
    ],
    [
      "two commands in a new log",
      ["/shell tests", "/shell build"],
      ["Command failed", "Command succeeded"],
      ["Ran tests", "Built the project"],
    ],
  ])(
    "tells no result of steps that ran beside a command: %s",
    async (_order, calls, results, lines) => {
      const user = userEvent.setup();
      const engine = engineWith({
        events: [
          event("ai_started"),
          ...calls.map((text) => event("ai_tool", { text })),
          ...results.map((text) => event("result", { text })),
          event("assistant", { text: "All done." }),
        ],
      });
      render(<Conversation engine={engine} bot={bot} />);
      expect(runTexts()).toEqual(["2 tool calls · 2 with unknown outcome"]);
      await openRuns(user);
      expect(shownCalls()).toEqual(
        lines.map((line) => `${line} · outcome unknown`),
      );
      await openSteps(user);
      expect(log()).not.toHaveTextContent(/Output|milk/u);
      expectNothingPrivate();
    },
  );

  it("tells apart what several commands were for, beside an old one", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("ai_started"),
        event("ai_tool", {
          text: '/shell command {"purpose":"Install the web dependencies","programs":["pnpm install"]}',
        }),
        event("result", { text: "Command succeeded" }),
        event("ai_tool", {
          text: '/shell command {"programs":["pnpm install","git commit"],"more":true}',
        }),
        event("result", { text: "Command failed" }),
        event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
        event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
        event("assistant", { text: "All done." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(runTexts()).toEqual(["3 tool calls"]);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Ran a command Install the web dependencies",
      "Command failed pnpm install, git commit, …",
      "Ran a command",
    ]);
    await openSteps(user);
    expectNothingPrivate();
  });

  it("hides a command's output logged after a step that logs none began", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("ai_started"),
        event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
        event("ai_tool", { text: "/doc read" }),
        event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
        event("assistant", { text: "All done." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Ran a command · outcome unknown",
      "Read document",
    ]);
    await openSteps(user);
    expectNothingPrivate();
  });

  it("tells results apart again in the turn after steps that ran at once", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("ai_started"),
        event("ai_tool", { text: "/read notes.txt" }),
        event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
        event("result", { text: "milk" }),
        event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
        event("assistant", { text: "Once more." }),
        event("ai_started"),
        event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
        event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
        event("ai_tool", { text: "/read list.txt" }),
        event("result", { text: "eggs\n[exit status 1]" }),
        event("assistant", { text: "All done." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Read file notes.txt · outcome unknown",
      "Ran a command · outcome unknown",
      "Ran a command",
      "Read file list.txt",
    ]);
    // Text that only looks like a command's stays with its file.
    await openSteps(user);
    expect(within(log()).getByText(/eggs/u)).toHaveTextContent(
      "eggs [exit status 1]",
    );
    expect(document.body.outerHTML).not.toMatch(PRIVATE);
  });

  it("tells results apart again once commands that ran at once all answered", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("ai_started"),
        event("ai_tool", { text: "/shell tests" }),
        event("ai_tool", { text: "/shell build" }),
        event("result", { text: "Command succeeded" }),
        event("result", { text: "Command succeeded" }),
        event("ai_delta", { text: "Next." }),
        event("ai_tool", { text: "/read notes.txt" }),
        event("result", { text: "milk" }),
        event("assistant", { text: "Next." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    await openRuns(user);
    expect(shownCalls().at(-1)).toBe("Read file notes.txt");
    await user.click(within(log()).getByTitle("Read file notes.txt"));
    expect(within(log()).getByText("milk")).toBeVisible();
  });

  it("keeps a command typed or asked for exact beside one the AI ran itself", async () => {
    const user = userEvent.setup();
    const asked = `rm -rf build \\\n  ${"dist/old/".repeat(30)}review-me`;
    const events = [
      event("user", { text: "/run printf typed-me" }),
      event("result", { text: "typed-output\n[exit status 0]" }),
      event("user", { text: "Clean up" }),
      event("ai_started"),
      event("ai_tool", { text: `/run ${PRIVATE_COMMAND}` }),
      event("result", { text: `${PRIVATE_OUTPUT}\n[exit status 0]` }),
      event("approval_requested", { text: `/run ${asked}`, approvalId: 8n }),
    ];
    const engine = engineWith({ events });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    expect(bubble("/run printf typed-me")).toBeVisible();
    expect(within(log()).getByText(/typed-output/u)).toHaveTextContent(
      "typed-output [exit status 0]",
    );
    // The request stands in full beside the closed run.
    expect(shownCalls()).toEqual([]);
    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Run command on any online node");
    expect(card.textContent).toContain(asked);
    expect(within(card).getByText(/review-me/u)).toBeVisible();
    await user.click(within(card).getByRole("button", { name: "Approve" }));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(8n, true);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Ran a command"]);

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...events,
            event("approval_approved", { approvalId: 8n }),
            event("result", {
              text: "approved-output\n[exit status 1]",
              approvalId: 8n,
            }),
          ],
        }}
        bot={bot}
      />,
    );
    const approved = screen.getByRole("article", { name: "Approved" });
    expect(approved.textContent).toContain(asked);
    expect(within(approved).getByText(/approved-output/u)).toHaveTextContent(
      "approved-output [exit status 1]",
    );
    expect(document.body.outerHTML).not.toMatch(PRIVATE);
  });

  it("leaves an earlier failure to the opened list, also while a call runs", async () => {
    const user = userEvent.setup();
    const events = [
      event("user", { text: "Plan my day" }),
      event("ai_started"),
      event("ai_tool", { text: "/schedule create" }),
      event("error", { text: "limited" }),
      ...ran("/schedule list"),
      event("ai_tool", { text: "/task list" }),
    ];
    const engine = engineWith({ events });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(shownCalls()).toEqual([]);
    expect(runLine()).toBeVisible();
    expect(runTexts()).toEqual(["3 tool calls · Running…"]);
    expect(looksFailed()).toBe(false);

    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...events,
            event("result", { text: "ok" }),
            event("assistant", { text: "Planned." }),
          ],
        }}
        bot={bot}
      />,
    );
    expect(shownCalls()).toEqual([]);
    expect(runTexts()).toEqual(["3 tool calls"]);
    expect(looksFailed()).toBe(false);

    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Couldn't create schedule",
      "Listed schedules",
      "Listed tasks",
    ]);
  });

  it("says on the run's line that a call was stopped before its result", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "Plan my day" }),
        event("ai_started"),
        ...ran("/schedule now"),
        ...ran("/schedule list"),
        event("ai_tool", { text: "/task list" }),
        event("ai_cancelled"),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(shownCalls()).toEqual([]);
    expect(runLine()).toHaveTextContent(/3 tool calls/iu);
    expect(runLine()).toHaveTextContent(/stopped/iu);
    expect(runLine()).not.toHaveTextContent(/running|failed/iu);

    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "List tasks · stopped",
    ]);
  });

  it.each([
    [
      "words of the reply",
      "Halfway.",
      () => [event("ai_delta", { text: "Halfway." })],
    ],
    [
      "a message sent meanwhile",
      "And the nodes?",
      () => [event("user", { text: "And the nodes?" })],
    ],
    [
      "an approval",
      "sudo ls",
      () => [
        event("approval_requested", { text: "/run sudo ls", approvalId: 5n }),
        event("approval_approved", { approvalId: 5n }),
        event("result", { text: "", approvalId: 5n }),
      ],
    ],
  ])("never bundles calls across %s", async (_between, shown, between) => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "Check everything" }),
        event("ai_started"),
        ...ran("/schedule now"),
        ...ran("/schedule list"),
        ...between(),
        ...ran("/task list"),
        ...ran("/nodes list"),
        event("assistant", { text: "Halfway. All set." }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(log()).toHaveTextContent(shown);
    expect(runTexts()).toEqual(["2 tool calls", "2 tool calls"]);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed tasks",
      "Listed nodes",
    ]);
  });

  it("starts over below the date of a new day", async () => {
    const user = userEvent.setup();
    const before = { at: december(19, 23, 59) };
    const after = { at: december(20, 0, 1) };
    const engine = engineWith({
      events: [
        event("user", { text: "Check everything", ...before }),
        event("ai_started", before),
        ...ran("/schedule now", before),
        ...ran("/schedule list", before),
        ...ran("/skill list", before),
        ...ran("/task list", after),
        ...ran("/nodes list", after),
        event("assistant", { text: "All set.", ...after }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(dayDates()).toEqual(["2026-12-19", "2026-12-20"]);
    // The calls before midnight and those after it are counted apart.
    expect(runTexts()).toEqual(["3 tool calls", "2 tool calls"]);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed skills",
      "Listed tasks",
      "Listed nodes",
    ]);
    // The bot shows beside its first words, below both runs.
    expect(avatars()).toEqual([null, null, null, null, null, "Scout"]);
  });

  it("lists what each call was about and tells that an MCP tool failed last", async () => {
    const user = userEvent.setup();
    const at = december(22, 9);
    const engine = engineWith({
      events: [
        event("user", { text: "Any new mail?", at }),
        event("ai_started", { at }),
        event("ai_tool", { text: '/memory read {"scope":"user"}', at }),
        event("result", { text: "ok", at: at + 20 }),
        event("ai_tool", {
          text: '/mcp tools {"service":"Gmail","page":1}',
          at: at + 100,
        }),
        event("result", { text: "ok", at: at + 900 }),
        event("ai_tool", {
          text: '/mcp tools {"service":"Gmail","page":2}',
          at: at + 1000,
        }),
        event("result", { text: "ok", at: at + 1700 }),
        event("ai_tool", {
          text: '/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}',
          at: at + 2000,
        }),
        event("result", { text: "MCP tool failed", at: at + 3200 }),
        event("assistant", { text: "I could not read it.", at: at + 4000 }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    expect(runTexts()).toEqual(["4 tool calls · last one failed"]);
    await openRuns(user);
    expect(shownCalls()).toEqual([
      "Read memory Your profile",
      "Listed MCP tools Gmail · page 1",
      "Listed MCP tools Gmail · page 2",
      "MCP tool failed Gmail · GMAIL_FETCH_EMAILS",
    ]);
    await user.click(within(log()).getByText("MCP tool failed"));
    expect(within(log()).getByText("took 1.2 s")).toBeVisible();
    expect(log().outerHTML).not.toMatch(/\/(?:mcp|memory)\b|"scope"/u);
  });

  it("counts and names memory steps like any other, live and replayed", async () => {
    const user = userEvent.setup();
    const steps = [
      event("user", { text: "Remember that I like tea" }),
      event("ai_started"),
      event("ai_tool", { text: "/doc context" }),
      event("ai_tool", { text: "/memory read" }),
      event("ai_tool", { text: "/memory edit" }),
      ...ran("/schedule now"),
      event("assistant", { text: "Noted." }),
    ];
    const show = growing(steps.slice(0, 3));
    expect(runTexts()).toEqual(["1 tool call · Running…"]);
    expect(shownCalls()).toEqual([]);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Recalling memory…"]);

    show(...steps.slice(3, 4));
    expect(runTexts()).toEqual(["2 tool calls · Running…"]);
    expect(shownCalls()).toEqual(["Recalled memory", "Reading memory…"]);

    show(...steps.slice(4, 5));
    expect(runTexts()).toEqual(["3 tool calls · Running…"]);
    expect(shownCalls()).toEqual([
      "Recalled memory",
      "Read memory",
      "Updating memory…",
    ]);

    const settled = () => {
      expect(runTexts()).toEqual(["4 tool calls"]);
      expect(shownCalls()).toEqual([
        "Recalled memory",
        "Read memory",
        "Updated memory",
        "Checked time",
      ]);
      expect(log().outerHTML).not.toMatch(/\/(?:doc|memory)\b/u);
    };
    show(...steps.slice(5));
    settled();

    // The same log opened later, all at once.
    cleanup();
    render(<Conversation engine={engineWith({ events: steps })} bot={bot} />);
    expect(shownCalls()).toEqual([]);
    await openRuns(user);
    settled();
  });
});

describe("Conversation left with its tool calls open", () => {
  /** Changes what the chat on the page is given, without mounting it anew. */
  type Show = (
    change: Partial<ComponentProps<typeof Conversation>> & {
      readonly events?: ChatEvent[];
    },
  ) => void;
  type Move = (show: Show) => void;
  /** Where the user goes from the chat, how they get there, and back. */
  type Way = [where: string, leave: Move, back: Move];

  /** Another chat with the same bot. */
  const other: Bot = { ...bot, sessionId: 12n };

  function openChat(events: ChatEvent[]): Show {
    window.history.replaceState(null, "", "/chats/10");
    const engine = engineWith({ events });
    let props: ComponentProps<typeof Conversation> = {
      engine,
      bot,
      drafts: new Map<bigint, string>(),
    };
    const { rerender } = render(<Conversation {...props} />);
    return ({ events: next, ...change }) => {
      props = {
        ...props,
        ...change,
        ...(next === undefined ? {} : { engine: { ...engine, events: next } }),
      };
      rerender(<Conversation {...props} />);
    };
  }

  /** The browser hides the page, as behind another app or tab, or shows it. */
  function turnPage(state: "hidden" | "visible") {
    vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
    vi.spyOn(document, "hidden", "get").mockReturnValue(state === "hidden");
    fireEvent(document, new Event("visibilitychange"));
  }

  /** Ways that leave the chat mounted, on the same messages. */
  const IN_PLACE: Way[] = [
    [
      "the chat list on a narrow screen",
      (show) => {
        show({ visible: false });
      },
      (show) => {
        show({ visible: true });
      },
    ],
    [
      "the settings",
      () => {
        act(() => {
          navigate("settings", "general");
        });
      },
      () => {
        act(() => {
          navigate("settings", null);
        });
      },
    ],
    [
      "another app or tab",
      () => {
        turnPage("hidden");
      },
      () => {
        turnPage("visible");
      },
    ],
  ];

  it.each<Way>([
    ...IN_PLACE,
    [
      "another chat",
      (show) => {
        show({ bot: other });
      },
      (show) => {
        show({ bot });
      },
    ],
  ])(
    "shows them closed on every return from %s",
    async (_where, leave, back) => {
      const user = userEvent.setup();
      const events = [
        event("user", { text: "Plan my day" }),
        event("ai_started"),
        event("ai_tool", { text: "/schedule create" }),
        event("error", { text: "limited" }),
        ...ran("/schedule list"),
        event("ai_tool", { text: "/task list" }),
      ];
      const show = openChat(events);
      await user.type(
        screen.getByRole("textbox", { name: "Message" }),
        "half a thought",
      );

      // The second time, the run has been closed for the user before.
      for (let visit = 1; visit <= 2; visit += 1) {
        await openRuns(user);
        expect(shownCalls()).toEqual([
          "Couldn't create schedule",
          "Listed schedules",
          "Listing tasks…",
        ]);
        leave(show);
        back(show);
        await waitFor(() => {
          expect(shownCalls()).toEqual([]);
        });
        expect(runTexts()).toEqual(["3 tool calls · Running…"]);
        expect(runLine()).toBeVisible();
        expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
          "half a thought",
        );
      }

      // Nor does what happens meanwhile, or the pointer, open it.
      await openRuns(user);
      leave(show);
      show({
        events: [
          ...events,
          event("result", { text: "ok" }),
          ...ran("/nodes list"),
          event("assistant", { text: "Planned." }),
        ],
      });
      back(show);
      await waitFor(() => {
        expect(shownCalls()).toEqual([]);
      });
      expect(runTexts()).toEqual(["4 tool calls"]);
      await user.hover(runLine());
      expect(shownCalls()).toEqual([]);

      await openRuns(user);
      expect(shownCalls()).toEqual([
        "Couldn't create schedule",
        "Listed schedules",
        "Listed tasks",
        "Listed nodes",
      ]);
    },
  );

  it.each<Way>(IN_PLACE)(
    "leaves the rest of the chat as it was on the return from %s",
    async (_where, leave, back) => {
      const user = userEvent.setup();
      const asked = event("check_back", { text: "Check the build again" });
      const show = openChat([
        asked,
        event("ai_started", { text: String(asked.cursor) }),
        ...ran("/schedule now"),
        event("ai_delta", { text: "One moment." }),
        event("ai_tool", { text: "/read notes.txt" }),
        event("result", { text: "milk" }),
        event("approval_requested", { text: "/run sudo ls", approvalId: 5n }),
      ]);
      await openRuns(user);
      await user.click(within(log()).getByTitle("Read file notes.txt"));
      expect(within(log()).getByText("milk")).toBeVisible();
      await user.click(within(log()).getByText("Reminder"));
      expect(within(log()).getByText("Check the build again")).toBeVisible();
      const message = bubble("One moment.");
      const field = screen.getByRole("textbox", { name: "Message" });

      leave(show);
      back(show);
      // Every run closes, not only the last one.
      expect(runTexts()).toEqual(["1 tool call", "1 tool call"]);
      await waitFor(() => {
        expect(shownCalls()).toEqual([]);
      });
      expect(within(log()).getByText("Check the build again")).toBeVisible();
      expect(bubble("One moment.")).toBe(message);
      expect(screen.getByRole("textbox", { name: "Message" })).toBe(field);
      expect(screen.getByRole("button", { name: "Approve" })).toBeVisible();
      expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();

      // A call opened inside a run closed with it.
      await openRuns(user);
      expect(shownCalls()).toEqual(["Checked time", "Read file notes.txt"]);
      expect(within(log()).queryByText("milk")).toBeNull();
    },
  );

  it("starts closed in every chat, whatever was opened in another", async () => {
    const user = userEvent.setup();
    const there = { sessionId: other.sessionId };
    const show = openChat([
      event("user", { text: "What time is it?" }),
      event("ai_started"),
      ...ran("/schedule now"),
      event("assistant", { text: "Noon." }),
      event("user", { text: "What is planned?", ...there }),
      event("ai_started", there),
      ...ran("/schedule list", there),
      event("assistant", { text: "Nothing.", ...there }),
    ]);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Checked time"]);

    show({ bot: other });
    expect(runTexts()).toEqual(["1 tool call"]);
    expect(shownCalls()).toEqual([]);
    await openRuns(user);
    expect(shownCalls()).toEqual(["Listed schedules"]);

    show({ bot });
    expect(shownCalls()).toEqual([]);
    show({ bot: other });
    expect(shownCalls()).toEqual([]);
  });

  it("stays open while the page only loses focus, scrolls, or is pointed at", async () => {
    const user = userEvent.setup();
    const events = [
      event("user", { text: "What is planned?" }),
      event("ai_started"),
      event("ai_tool", { text: "/schedule list" }),
    ];
    const show = openChat(events);
    await openRuns(user);

    fireEvent.blur(window);
    fireEvent.focus(window);
    fireEvent.scroll(log());
    await user.hover(runLine());
    await user.unhover(runLine());
    expect(shownCalls()).toEqual(["Listing schedules…"]);

    show({ events: [...events, event("result", { text: "ok" })] });
    expect(shownCalls()).toEqual(["Listed schedules"]);
  });
});

describe("Conversation in a group", () => {
  const ada: Bot = { id: 2, name: "Ada", sessionId: 20n };
  const ann: Bot = { id: 3, name: "Ann", sessionId: 30n };
  const annLee: Bot = { id: 4, name: "Ann Lee", sessionId: 40n };
  const room: ChatRoom = {
    id: 50,
    botId: 1,
    members: [2, 1, 3, 4],
    title: "Launch crew",
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
  };
  const lead: Bot = { ...bot, sessionId: 50n };

  function groupEngine(overrides: Partial<Engine> = {}): Engine {
    return engineWith({ bots: [bot, ada, ann, annLee], ...overrides });
  }

  function groupLog() {
    return screen.getByRole("log", { name: "Conversation in Launch crew" });
  }

  it("names the chat, its lead first, and who each message is to and from", () => {
    const engine = groupEngine({
      events: [
        event("user", { text: "status?", sessionId: 50n }),
        event("ai_started", { sessionId: 50n }),
        event("assistant", { text: "All green.", sessionId: 50n }),
        event("user", { text: "@Ada check", sessionId: 50n, botId: 2n }),
        event("ai_started", { sessionId: 50n, botId: 2n }),
        event("ai_delta", { text: "Checking", sessionId: 50n, botId: 2n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(
      screen.getByRole("heading", { name: "Launch crew" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "Launch crew Scout, Ada, Ann, Ann Lee Ada is replying Chat details",
      }),
    ).toBeVisible();

    const items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(4);
    expect(items[0]).toHaveTextContent("YouTo Scoutstatus?");
    expect(items[1]).toHaveTextContent("ScoutAll green.");
    expect(items[2]).toHaveTextContent("YouTo Ada@Ada check");
    expect(items[3]).toHaveTextContent("Ada · replyingChecking");
    // Each speaker's name shows, not only to assistive technology.
    expect(within(groupLog()).getByText("Ada")).not.toHaveClass("sr-only");
  });

  it("opens details from the wide title and returns to the same log and draft", async () => {
    const user = userEvent.setup();
    render(<Conversation engine={groupEngine()} bot={lead} room={room} />);
    const messages = groupLog();
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "@Ada check");
    const trigger = screen.getByRole("button", {
      name: "Launch crew Scout, Ada, Ann, Ann Lee Chat details",
    });
    await user.click(trigger);
    const page = within(screen.getByRole("region", { name: "Chat details" }));
    expect(page.getByText("Launch crew")).toBeVisible();
    expect(page.getByRole("list", { name: "Participants" })).toBeVisible();
    expect(screen.queryByRole("log")).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Message" })).toBeNull();
    await user.click(page.getByRole("button", { name: "Back to chat" }));
    await waitFor(() => {
      expect(trigger).toHaveFocus();
    });
    expect(groupLog()).toBe(messages);
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "@Ada check",
    );
  });

  it("opens the menu of a bot at its name in the header and in the details", async () => {
    const user = userEvent.setup();
    const profiles = {
      active: null,
      online: true,
      show: vi.fn(),
      close: vi.fn(),
    };
    const { rerender } = render(
      <ProfileContext value={profiles}>
        <Conversation engine={groupEngine()} bot={bot} />
      </ProfileContext>,
    );
    screen.getByRole("button", { name: /^Open profile for/u }).focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(
      screen.getAllByRole("menuitem").map(({ textContent }) => textContent),
    ).toEqual(["New chat", "Bot settings"]);
    await user.keyboard("{Escape}");

    rerender(
      <ProfileContext value={profiles}>
        <Conversation
          key="group"
          engine={groupEngine()}
          bot={lead}
          room={room}
        />
      </ProfileContext>,
    );
    await user.click(screen.getByRole("button", { name: /Chat details$/u }));
    const people = screen.getByRole("list", { name: "Participants" });
    await user.pointer({
      keys: "[MouseRight]",
      target: within(people).getByText("Ada"),
    });
    await user.click(screen.getByRole("menuitem", { name: "New chat" }));
    expect(window.location.pathname + window.location.search).toBe(
      "/chats/new?bots=2",
    );
  });

  it("opens the full group on a phone and returns to the header without sending the draft or stopping the reply", async () => {
    vi.stubGlobal("matchMedia", (media: string) => ({
      matches: false,
      media,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    const user = userEvent.setup();
    const title = "Launch plans for the next release and the following quarter";
    const name = "NorthwestOperationsAndForecastingTeam";
    const engine = groupEngine({
      bots: [bot, { ...ada, name }, { ...ann, name }],
      events: [
        event("user", { text: "status?", sessionId: 50n }),
        event("ai_started", { sessionId: 50n }),
      ],
    });
    render(
      <Conversation engine={engine} bot={lead} room={{ ...room, title }} />,
    );
    const chat = within(screen.getByRole("region", { name: title }));
    const field = chat.getByRole("textbox", { name: "Message" });
    await user.type(field, "draft");
    const trigger = chat.getByRole("button", {
      name: `${title} 4 bots Replying Chat details`,
    });
    expect(chat.getByRole("heading", { name: title })).toBeVisible();
    expect(chat.queryByRole("list", { name: "Participants" })).toBeNull();
    await user.click(within(trigger).getByText("4 bots"));
    const page = screen.getByRole("region", { name: "Chat details" });
    expect(
      within(page).getByRole("button", { name: "Back to chat" }),
    ).toHaveFocus();
    expect(within(page).getByText(title)).toBeVisible();
    expect(within(page).getByText("Scout is replying")).toBeVisible();
    const people = within(page).getByRole("list", { name: "Participants" });
    const rows = within(people).getAllByRole("listitem");
    expect(rows.map((row) => row.textContent)).toEqual([
      "Scout Lead",
      `${name} (1)`,
      `${name} (2)`,
      "Unknown bot",
    ]);
    expect(within(page).getByText("Lead")).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(trigger).toHaveFocus();
    });
    expect(field).toHaveValue("draft");
    expect(engine.cancel).not.toHaveBeenCalled();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("marks a leading participant mention in messages and replies only", () => {
    const engine = groupEngine({
      events: [
        event("user", { text: "@Ada check", sessionId: 50n, botId: 2n }),
        event("ai_started", { sessionId: 50n }),
        event("assistant", { text: "@Ann Lee 요즘 어때?", sessionId: 50n }),
        event("user", { text: "mail a@example.com", sessionId: 50n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    const items = within(groupLog()).getAllByRole("listitem");
    expect(
      items.map((item) =>
        Array.from(
          item.querySelectorAll(".mention-highlight"),
          (mark) => mark.textContent,
        ),
      ),
    ).toEqual([["@Ada"], ["@Ann Lee"], []]);
    // The text reads as written around the mark.
    expect(items[0]).toHaveTextContent("YouTo Ada@Ada check");
    expect(items[1]).toHaveTextContent("Scout@Ann Lee 요즘 어때?");
  });

  it("shows a message to several bots, each replying at once, and stops them all", async () => {
    const user = userEvent.setup();
    const ask = event("user", {
      text: "@Ada @Ann check",
      sessionId: 50n,
      botId: 2n,
    });
    const cancel = vi.fn(() => Promise.resolve(true));
    const engine = groupEngine({
      cancel,
      events: [
        ask,
        event("ai_started", {
          text: ask.cursor.toString(),
          sessionId: 50n,
          botId: 2n,
        }),
        event("ai_started", {
          text: ask.cursor.toString(),
          sessionId: 50n,
          botId: 3n,
        }),
        event("ai_delta", { text: "On it", sessionId: 50n, botId: 2n }),
        event("ai_delta", { text: "Looking", sessionId: 50n, botId: 3n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(screen.getByText("Ada and Ann are replying")).toBeInTheDocument();
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("YouTo Ada, Ann@Ada @Ann check");
    expect(
      Array.from(
        items[0]?.querySelectorAll(".mention-highlight") ?? [],
        (mark) => mark.textContent,
      ),
    ).toEqual(["@Ada", "@Ann"]);
    expect(screen.queryByRole("button", { name: "Stop the reply" })).toBeNull();
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop all replies" }),
    );
    expect(cancel).toHaveBeenCalledOnce();
    expect(cancel).toHaveBeenCalledWith(50n, expect.any(BigInt));
  });

  it("closes the suggestions on Escape, then stops every reply on the next", async () => {
    const user = userEvent.setup();
    const engine = groupEngine({
      events: [
        event("user", { text: "@all hi", sessionId: 50n, botId: 1n }),
        event("ai_started", { sessionId: 50n, botId: 2n }),
        event("ai_started", { sessionId: 50n, botId: 3n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@A");
    expect(
      screen.getByRole("listbox", { name: "Participants" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox", { name: "Participants" })).toBeNull();
    expect(engine.cancel).not.toHaveBeenCalled();

    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledExactlyOnceWith(
      50n,
      expect.any(BigInt),
    );
    expect(field).toHaveValue("@A");
  });

  it("names who a mention written as an ID is to, in the log, a copy, and a quote", async () => {
    const user = userEvent.setup();
    const engine = groupEngine({
      events: [
        event("user", {
          text: "@#3 @Ada check **issue #3** for @#3",
          sessionId: 50n,
          botId: 3n,
        }),
        event("user", { text: "@#2 /run ls #2", sessionId: 50n, botId: 2n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    const items = within(groupLog()).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent(
      'YouTo Ann, Ada@"Ann" @Ada check issue #3 for @"Ann"',
    );
    expect(
      Array.from(
        items[0]?.querySelectorAll(".mention-highlight") ?? [],
        (mark) => mark.textContent,
      ),
    ).toEqual(['@"Ann"', "@Ada", '@"Ann"']);
    expect(items[1]).toHaveTextContent("YouTo Ada@Ada /run ls #2");

    const message = within(groupLog())
      .getByText("issue #3")
      .closest<HTMLElement>('[aria-keyshortcuts="Shift+F10"]');
    if (message === null) {
      throw new Error("the text is not in a message bubble");
    }
    const written = '@"Ann" @Ada check **issue #3** for @"Ann"';
    await pickFromKeyboard(user, message, "Copy message");
    await expect(navigator.clipboard.readText()).resolves.toBe(written);
  });

  it("links a member's message in the group's own chat", async () => {
    const user = userEvent.setup();
    const started = event("ai_started", { sessionId: 50n, botId: 2n });
    const engine = groupEngine({
      events: [
        started,
        event("assistant", {
          text: "Checked.",
          sessionId: 50n,
          botId: 2n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    await user.pointer({
      keys: "[MouseRight]",
      target: within(groupLog()).getByText("Checked."),
    });
    await user.click(screen.getByRole("menuitem", { name: "Copy link" }));
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(50n, started.cursor),
    );
  });

  it("tells bots of one name apart and names a removed one without its ID", () => {
    const twin: Bot = { id: 3, name: "Ada", sessionId: 30n };
    const engine = engineWith({
      bots: [bot, ada, twin],
      events: [
        event("user", { text: "@#3 check", sessionId: 50n, botId: 3n }),
        event("ai_started", { sessionId: 50n, botId: 3n }),
        event("assistant", { text: "Fine.", sessionId: 50n, botId: 3n }),
        event("ai_started", { sessionId: 50n, botId: 4n }),
        event("assistant", { text: "Bye.", sessionId: 50n, botId: 4n }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(
      screen.getByText("Scout, Ada (1), Ada (2), Unknown bot"),
    ).toBeVisible();
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("YouTo Ada (2)@Ada (2) check");
    expect(items[1]).toHaveTextContent("Ada (2)Fine.");
    expect(items[2]).toHaveTextContent("Unknown botBye.");
  });

  it("highlights a direct reference without naming a different respondent", () => {
    const engine = engineWith({
      bots: [bot, ada],
      events: [event("user", { text: "@Ada check" })],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(log().querySelector(".mention-highlight")).toHaveTextContent("@Ada");
    expect(log()).not.toHaveTextContent("To Ada");
  });

  it("shows a bot asking another participant and its answer as two speakers", async () => {
    const ask = event("user", {
      text: "Ada는 뭐 하는지 물어봐줘",
      sessionId: 50n,
    });
    const asking = [
      ask,
      event("ai_started", { sessionId: 50n }),
      event("assistant", { text: "@Ada 요즘 뭐 하고 있어?", sessionId: 50n }),
      // The follow-up answers the same message: its start points back to it.
      event("ai_started", {
        text: String(ask.cursor),
        sessionId: 50n,
        botId: 2n,
      }),
      event("ai_delta", { text: "로그를", sessionId: 50n, botId: 2n }),
    ];
    const engine = groupEngine({ events: asking });
    const { rerender } = render(
      <Conversation engine={engine} bot={lead} room={room} />,
    );

    expect(screen.getByText("Ada is replying")).toBeInTheDocument();
    let items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("YouTo ScoutAda는 뭐 하는지 물어봐줘");
    expect(items[1]).toHaveTextContent("Scout@Ada 요즘 뭐 하고 있어?");
    expect(items[2]).toHaveTextContent("Ada · replying로그를");

    // Reconnecting replays the whole log, the answer now finished.
    rerender(
      <Conversation
        engine={{ ...engine, status: "offline" }}
        bot={lead}
        room={room}
      />,
    );
    const replayed = groupEngine({
      events: [
        ...asking,
        event("assistant", {
          text: "로그를 정리하고 있어.",
          sessionId: 50n,
          botId: 2n,
        }),
      ],
    });
    rerender(<Conversation engine={replayed} bot={lead} room={room} />);

    expect(screen.queryByText("Ada is replying")).toBeNull();
    // The rest of the answer flows in after what had streamed.
    await waitFor(() => {
      expect(within(groupLog()).getAllByRole("listitem")[2]).toHaveTextContent(
        "Ada로그를 정리하고 있어.",
      );
    });
    items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[1]).toHaveTextContent("Scout@Ada 요즘 뭐 하고 있어?");
    expect(items[2]).not.toHaveTextContent("Scout");
  });

  it("shows the lead's reply, then that of a bot it called, without the call", () => {
    const ask = event("user", { text: "로그 봐줘", sessionId: 50n });
    const byAda = { sessionId: 50n, botId: 2n };
    const engine = groupEngine({
      events: [
        ask,
        event("ai_started", { sessionId: 50n }),
        ...ran("/room call 2", { sessionId: 50n }),
        event("assistant", { text: "Ada가 잘 알아요.", sessionId: 50n }),
        event("ai_started", { ...byAda, text: ask.cursor.toString() }),
        event("ai_delta", { ...byAda, text: "로그를" }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(screen.getByText("Ada is replying")).toBeInTheDocument();
    expect(runTexts(groupLog())).toEqual([]);
    expect(shownCalls(groupLog())).toEqual([]);
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("YouTo Scout로그 봐줘");
    expect(items[1]).toHaveTextContent("ScoutAda가 잘 알아요.");
    expect(items[2]).toHaveTextContent("Ada · replying로그를");
  });

  it("neither counts nor parts a run at the call of another bot", async () => {
    const user = userEvent.setup();
    const byLead = { sessionId: 50n };
    const engine = groupEngine({
      events: [
        event("user", { text: "로그 봐줘", ...byLead }),
        event("ai_started", byLead),
        ...ran("/schedule now", byLead),
        ...ran("/room call 2", byLead),
        ...ran("/schedule list", byLead),
        event("assistant", { text: "Ada가 잘 알아요.", ...byLead }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(runTexts(groupLog())).toEqual(["2 tool calls Scout"]);
    await openRuns(user, runLines(groupLog()));
    expect(shownCalls(groupLog())).toEqual([
      "Checked time",
      "Listed schedules",
    ]);
  });

  it("never bundles tool calls of different bots", async () => {
    const user = userEvent.setup();
    const byAda = { sessionId: 50n, botId: 2n };
    const byAnn = { sessionId: 50n, botId: 3n };
    const engine = groupEngine({
      events: [
        event("user", { text: "@Ada @Ann check", ...byAda }),
        event("ai_started", byAda),
        event("ai_started", byAnn),
        ...ran("/read ada-1", byAda),
        ...ran("/read ada-2", byAda),
        ...ran("/read ann-1", byAnn),
        ...ran("/read ann-2", byAnn),
        ...ran("/read ada-3", byAda),
        event("assistant", { text: "Ada is done.", ...byAda }),
        event("assistant", { text: "Ann is done.", ...byAnn }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expect(runTexts(groupLog())).toEqual([
      "2 tool calls Ada",
      "2 tool calls Ann",
      "1 tool call Ada",
    ]);
    expect(shownCalls(groupLog())).toEqual([]);
    await openRuns(user, runLines(groupLog()));
    expect(shownCalls(groupLog())).toEqual([
      "Read file ada-1",
      "Read file ada-2",
      "Read file ann-1",
      "Read file ann-2",
      "Read file ada-3",
    ]);
  });

  it("hides shell commands and their output for every member", async () => {
    const user = userEvent.setup();
    const byAda = { sessionId: 50n, botId: 2n };
    const byAnn = { sessionId: 50n, botId: 3n };
    const engine = groupEngine({
      events: [
        event("user", { text: "@Ada @Ann check", ...byAda }),
        event("ai_started", byAda),
        event("ai_started", byAnn),
        event("ai_tool", { text: `/run ${PRIVATE_COMMAND}`, ...byAda }),
        event("ai_tool", { text: `/run@2 ${PRIVATE_COMMAND}`, ...byAnn }),
        event("result", {
          text: `${PRIVATE_OUTPUT}\n[exit status 1]`,
          ...byAda,
        }),
        event("ai_cancelled", byAnn),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    expectNothingPrivate();
    await openRuns(user, runLines(groupLog()));
    expect(shownCalls(groupLog())).toEqual([
      "Command failed",
      "Run a command · stopped",
    ]);
    await openSteps(user, groupLog());
    expectNothingPrivate();
  });

  it("shows who runs calls, and each bot's own reply still to come", async () => {
    const byAda = { sessionId: 50n, botId: 2n };
    const byAnn = { sessionId: 50n, botId: 3n };
    const events = [
      event("user", { text: "@Ada @Ann check", ...byAda }),
      event("ai_started", byAda),
      event("ai_started", byAnn),
      ...ran("/read ada-1", byAda),
      ...ran("/read ada-2", byAda),
      ...ran("/read ada-3", byAda),
      event("ai_tool", { text: "/read ann-1", ...byAnn }),
    ];
    const engine = groupEngine({ events });
    const { rerender } = render(
      <Conversation engine={engine} bot={lead} room={room} />,
    );

    // Each run of calls, however short, names its own bot, whose avatar is
    // beside its reply waiting right below.
    expect(avatars(groupLog())).toEqual([null, null, "Ada", null, "Ann"]);
    const [, adaCalls, adaReply, annCall, annReply] = entries(groupLog());
    expect(adaCalls).toHaveTextContent(/^3 tool calls Ada$/u);
    expect(annCall).toHaveTextContent(/^1 tool call · Running… Ann$/u);
    await openRuns(userEvent.setup(), runLines(groupLog()).slice(1));
    expect(within(groupLog()).getByTitle("Reading file… ann-1")).toBeVisible();
    expect(annCall).toHaveTextContent(/ann-1/u);
    expect(adaReply).toHaveTextContent(/^Ada · replying$/u);
    expect(annReply).toHaveTextContent(/^Ann · replying$/u);
    const [adaWaiting, annWaiting, ...others] = waitingBubbles(groupLog());
    expect(others).toEqual([]);
    expect(adaReply).toContainElement(adaWaiting ?? null);
    expect(annReply).toContainElement(annWaiting ?? null);

    // One bot's words leave the other's bubble alone.
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...events,
            event("ai_delta", { text: "Ada is done.", ...byAda }),
          ],
        }}
        bot={lead}
        room={room}
      />,
    );
    await waitFor(() => {
      expect(adaReply).toHaveTextContent(/^Ada · replyingAda is done\.$/u);
    });
    const left = waitingBubbles(groupLog());
    expect(left).toHaveLength(1);
    expect(left[0]).toBe(annWaiting);
    expect(avatars(groupLog())).toEqual([null, null, "Ada", null, "Ann"]);
  });

  it("names a bot again when its replies run past midnight", () => {
    const engine = groupEngine({
      events: [
        event("user", {
          text: "status?",
          sessionId: 50n,
          at: december(19, 23, 50),
        }),
        event("ai_started", { sessionId: 50n, at: december(19, 23, 50) }),
        event("assistant", {
          text: "All green.",
          sessionId: 50n,
          at: december(19, 23, 59),
        }),
        event("ai_started", { sessionId: 50n, at: december(20, 0, 1) }),
        event("assistant", {
          text: "Still green.",
          sessionId: 50n,
          at: december(20, 0, 2),
        }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    const items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(5);
    expect(items[2]).toHaveTextContent("ScoutAll green.");
    expect(items[3]?.querySelector("time")?.getAttribute("datetime")).toBe(
      "2026-12-20",
    );
    expect(items[4]).toHaveTextContent("ScoutStill green.");
  });

  it("reads a typed command after the mention, with its approval, as in a direct chat", async () => {
    const user = userEvent.setup();
    const engine = groupEngine({
      events: [
        event("user", { text: "/run ls", sessionId: 50n }),
        event("result", { text: "notes.txt", sessionId: 50n }),
        event("user", {
          text: "@Ada /run rm -f build.log",
          sessionId: 50n,
          botId: 2n,
        }),
        event("approval_requested", {
          text: "/run rm -f build.log",
          approvalId: 9n,
          sessionId: 50n,
          botId: 2n,
        }),
        event("user", {
          text: "@Ann /say slack hi",
          sessionId: 50n,
          botId: 3n,
        }),
      ],
    });
    render(<Conversation engine={engine} bot={lead} room={room} />);

    const bubble = (text: string) =>
      within(groupLog())
        .getByText(text)
        .closest('[aria-keyshortcuts="Shift+F10"]');
    expect(bubble("/run ls")).toHaveClass("font-mono");
    expect(bubble("@Ada /run rm -f build.log")).toHaveClass("font-mono");
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items[2]).toHaveTextContent("YouTo Ada@Ada /run rm -f build.log");
    // A channel command is the AI's alone; typed, it is chat.
    expect(items[4]).toHaveTextContent("YouTo Ann@Ann /say slack hi");
    expect(items[4]?.querySelector(".font-mono")).toBeNull();

    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Run command on any online node");
    await user.click(within(card).getByRole("button", { name: "Approve" }));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(9n, true);
  });

  it("mentions a participant from the chooser and holds unknown mentions back quietly", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation engine={groupEngine({ send })} bot={lead} room={room} />,
    );

    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "@Ada ship it");
    await user.click(
      screen.getByRole("button", { name: "Mention a participant" }),
    );
    const menu = screen.getByRole("menu", { name: "Quick actions" });
    expect(
      within(menu)
        .getAllByRole("menuitem")
        .map((item) => item.textContent),
    ).toEqual(["Scout (lead)", "Ada", "Ann", "Ann Lee", "Everyone (@all)"]);
    await user.click(within(menu).getByRole("menuitem", { name: "Ann" }));

    // The mention already there stays. "Ann" alone would turn into
    // "Ann Lee" if the message went on "Lee …".
    expect(field).toHaveValue('@Ada @"Ann" ship it');
    expect(field).toHaveFocus();
    expect(highlighted()).toEqual(["@Ada", '@"Ann"']);
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenLastCalledWith(50n, "@Ada @#3 ship it");

    // A mention of no one is a draft still being written, not an error.
    await user.type(field, "@Nobody hi");
    expect(field).not.toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
    expect(screen.queryByText(/No participant has that name/u)).toBeNull();
    const guidance = "Start with @ and a bot's name, or @all to send.";
    expect(field).toHaveAccessibleDescription(guidance);
    expect(screen.getByText(guidance)).toHaveClass("sr-only");
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledTimes(1);
    expect(field).toHaveValue("@Nobody hi");
  });

  /** The draft's leading mentions, as the field highlights them. */
  function highlighted(): (string | null)[] {
    return Array.from(
      screen
        .getByRole("form", { name: /^Message / })
        .querySelectorAll(".mention-highlight"),
      (mark) => mark.textContent,
    );
  }

  /** The participants suggested for the leading @ being typed, if shown. */
  function suggestions(): HTMLElement | null {
    return screen.queryByRole("listbox", { name: "Participants" });
  }

  /** The suggested options' labels, without their decorative avatars. */
  function options(): (string | null)[] {
    const list = suggestions();
    return list === null
      ? []
      : within(list)
          .getAllByRole("option")
          .map((option) => {
            const label = option.cloneNode(true);
            if (label instanceof Element) {
              for (const hidden of label.querySelectorAll(
                '[aria-hidden="true"]',
              )) {
                hidden.remove();
              }
            }
            return label.textContent;
          });
  }

  it("suggests participants for a leading @ and completes one from the keyboard", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation engine={groupEngine({ send })} bot={lead} room={room} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@");
    expect(options()).toEqual([
      "Scout (lead)",
      "Ada",
      "Ann",
      "Ann Lee",
      "Everyone (@all)",
    ]);
    expect(field).toHaveFocus();
    expect(field).not.toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();

    // Any part of a name, in any case, narrows the list.
    await user.keyboard("aN");
    expect(options()).toEqual(["Ann", "Ann Lee"]);
    const [ann, annLee] = within(
      screen.getByRole("listbox", { name: "Participants" }),
    ).getAllByRole("option");
    expect(ann).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowDown}");
    expect(annLee).toHaveAttribute("aria-selected", "true");
    expect(ann).toHaveAttribute("aria-selected", "false");
    await user.keyboard("{ArrowUp}{ArrowDown}");
    expect(annLee).toHaveAttribute("aria-selected", "true");

    // Enter completes the mention instead of sending.
    await user.keyboard("{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(field).toHaveValue("@Ann Lee ");
    expect(field).toHaveFocus();
    expect(suggestions()).toBeNull();
    expect(highlighted()).toEqual(["@Ann Lee"]);

    await user.keyboard("ship it{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(50n, "@Ann Lee ship it");
  });

  it("completes a suggestion picked with the pointer and keeps focus in the field", async () => {
    const user = userEvent.setup();
    render(<Conversation engine={groupEngine()} bot={lead} room={room} />);
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@ad");
    expect(options()).toEqual(["Ada"]);
    await user.click(screen.getByRole("option", { name: "Ada" }));
    expect(field).toHaveValue("@Ada ");
    expect(field).toHaveFocus();
    expect(suggestions()).toBeNull();
  });

  it("closes suggestions on Escape and says when no participant matches", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation engine={groupEngine({ send })} bot={lead} room={room} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@Sc");
    expect(options()).toEqual(["Scout (lead)"]);
    await user.keyboard("{Escape}");
    expect(suggestions()).toBeNull();
    expect(field).toHaveValue("@Sc");
    expect(field).toHaveFocus();

    await user.keyboard("{Backspace}{Backspace}Zed");
    expect(options()).toEqual([]);
    expect(screen.getByText("No matching participants")).toBeInTheDocument();
    expect(field).not.toHaveAttribute("aria-invalid", "true");
    await user.keyboard("{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(field).toHaveValue("@Zed");

    // Shift+Enter still only adds a line.
    await user.keyboard("{Shift>}{Enter}{/Shift}");
    expect(field).toHaveValue("@Zed\n");
    expect(send).not.toHaveBeenCalled();
  });

  it("completes a mention fixed in place, keeping the rest of the message", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation engine={groupEngine({ send })} bot={lead} room={room} />,
    );
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
      name: "Message",
    });

    await user.type(field, "@Nobody ship it");
    expect(suggestions()).toBeNull();
    // Rewriting the name brings the suggestions back for it alone.
    field.setSelectionRange(1, 7);
    await user.keyboard("Ad");
    expect(field).toHaveValue("@Ad ship it");
    expect(options()).toEqual(["Ada"]);
    await user.keyboard("{Enter}");
    expect(field).toHaveValue("@Ada ship it");
    expect(field.selectionStart).toBe("@Ada ".length);
    expect(suggestions()).toBeNull();
    expect(send).not.toHaveBeenCalled();

    await user.keyboard("{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(50n, "@Ada ship it");
  });

  it("sends a typed mention as written to the participant it names", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation engine={groupEngine({ send })} bot={lead} room={room} />,
    );
    const field = screen.getByRole("textbox", { name: "Message" });

    // A space ends the name: the longest matching one is meant.
    await user.type(field, "@Ann hi");
    expect(suggestions()).toBeNull();
    expect(highlighted()).toEqual(["@Ann"]);
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenLastCalledWith(50n, "@Ann hi");

    await user.type(field, "@Ann Lee hi{Enter}");
    expect(send).toHaveBeenLastCalledWith(50n, "@Ann Lee hi");

    // An @ later in the message, as in an address, mentions no one.
    await user.type(field, "mail a@example.com");
    expect(suggestions()).toBeNull();
    expect(highlighted()).toEqual([]);
    await user.keyboard("{Enter}");
    expect(send).toHaveBeenLastCalledWith(50n, "mail a@example.com");
    expect(send).toHaveBeenCalledTimes(3);
  });

  it("suggests a Korean name and leaves a composing Enter to the input method", () => {
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000);
    try {
      const test: Bot = { id: 5, name: "테스트", sessionId: 60n };
      const send = vi.fn(() => true);
      render(
        <Conversation
          engine={groupEngine({ send, bots: [bot, ada, test] })}
          bot={lead}
          room={{ ...room, members: [1, 2, 5] }}
        />,
      );
      const field = screen.getByRole("textbox", { name: "Message" });
      field.focus();

      // Chrome: the Enter that ends the composition neither picks nor sends.
      fireEvent.compositionStart(field);
      fireEvent.change(field, { target: { value: "@테" } });
      expect(options()).toEqual(["테스트"]);
      expect(
        fireEvent.keyDown(field, { key: "Enter", isComposing: true }),
      ).toBe(true);
      fireEvent.compositionEnd(field);
      fireEvent.keyUp(field, { key: "Enter" });
      expect(field).toHaveValue("@테");

      // Safari: nor does the Enter just after the composition ends.
      fireEvent.compositionStart(field);
      fireEvent.change(field, { target: { value: "@테스" } });
      fireEvent.compositionEnd(field);
      fireEvent.keyDown(field, { key: "Enter" });
      fireEvent.keyUp(field, { key: "Enter" });
      expect(field).toHaveValue("@테스");
      expect(options()).toEqual(["테스트"]);
      expect(send).not.toHaveBeenCalled();

      // The next Enter picks it.
      fireEvent.keyDown(field, { key: "Enter" });
      expect(field).toHaveValue("@테스트 ");
      expect(highlighted()).toEqual(["@테스트"]);
      expect(send).not.toHaveBeenCalled();
    } finally {
      now.mockRestore();
    }
  });

  it("mentions from the keyboard and closes the chooser with Escape", async () => {
    const user = userEvent.setup();
    render(<Conversation engine={groupEngine()} bot={lead} room={room} />);

    const button = screen.getByRole("button", {
      name: "Mention a participant",
    });
    button.focus();
    await user.keyboard("{Enter}");
    const menu = screen.getByRole("menu", { name: "Quick actions" });
    expect(
      within(menu).getByRole("menuitem", { name: "Scout (lead)" }),
    ).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu", { name: "Quick actions" })).toBeNull();
    expect(button).toHaveFocus();

    await user.keyboard("{Enter}{ArrowDown}{ArrowDown}{ArrowDown}{Enter}");
    const field = screen.getByRole("textbox", { name: "Message" });
    expect(field).toHaveValue("@Ann Lee ");
    expect(field).toHaveFocus();
  });
});

describe("Conversation with a guest", () => {
  const ada: Bot = { id: 2, name: "Ada", sessionId: 20n };
  const ann: Bot = { id: 3, name: "Ann", sessionId: 30n };
  const bots = [bot, ada, ann];

  it("names a guest and shows its avatar, and leaves the own bot as it was", () => {
    const engine = engineWith({
      bots,
      events: [
        event("user", { text: "status?" }),
        event("ai_started"),
        event("assistant", { text: "All green." }),
        event("user", { text: "@Ada is it?", botId: 2n }),
        event("ai_started", { botId: 2n }),
        ...ran("/web search", { botId: 2n }),
        event("assistant", { text: "It is.", botId: 2n }),
        event("user", { text: "@#3 @Scout and now?" }),
        event("ai_started"),
        event("ai_started", { botId: 3n }),
        event("assistant", { text: "Same here.", botId: 1n }),
        event("ai_delta", { text: "Checking", botId: 3n }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);

    const items = entries();
    expect(items[0]).toHaveTextContent(/^Youstatus\?$/u);
    expect(items[1]).toHaveTextContent(/^ScoutAll green\.$/u);
    expect(items[2]).toHaveTextContent("YouTo Ada@Ada is it?");
    expect(items[5]).toHaveTextContent("You@Ann @Scout and now?");
    expect(items[6]).toHaveTextContent("ScoutSame here.");
    expect(items[7]).toHaveTextContent("Ann · replyingChecking");
    expect(avatars()).toEqual([
      null,
      "Scout",
      null,
      null,
      "Ada",
      null,
      "Scout",
      "Ann",
    ]);
    // Only a guest's name shows; the header already tells the own bot's.
    for (const own of within(log()).getAllByText("Scout")) {
      expect(own.closest(".sr-only")).not.toBeNull();
    }
    // On its run of calls and over its words.
    expect(within(log()).getAllByText("Ada")).toHaveLength(2);
    for (const guest of within(log()).getAllByText("Ada")) {
      expect(guest.closest(".sr-only")).toBeNull();
    }
    expect(within(log()).getByText("Ann")).not.toHaveClass("sr-only");
    expect(screen.getByText("Ann is replying")).toBeInTheDocument();
  });

  it("tells its header of the guests that answered, and only when one is new", () => {
    const actions = vi.fn((guests: readonly number[]) => (
      <output aria-label="Guests">{guests.join()}</output>
    ));
    let events = [
      event("user", { text: "@Ada hi", botId: 2n }),
      event("ai_started", { botId: 2n }),
    ];
    const engine = engineWith({ bots });
    const chat = () => (
      <Conversation
        engine={{ ...engine, events }}
        bot={bot}
        actions={actions}
      />
    );
    const { rerender } = render(chat());
    const add = (...more: readonly ChatEvent[]) => {
      events = [...events, ...more];
      rerender(chat());
    };
    expect(screen.getByLabelText("Guests")).toHaveTextContent(/^2$/u);
    actions.mockClear();
    add(event("ai_delta", { text: "He", botId: 2n }));
    add(event("assistant", { text: "Hello", botId: 2n }));
    // Asked, but yet to answer; and the chat's own bot is no guest.
    add(event("ai_started"), event("user", { text: "@Ann hi", botId: 3n }));
    expect(actions).not.toHaveBeenCalled();
    add(event("assistant", { text: "Me" }), event("ai_started", { botId: 3n }));
    expect(actions).toHaveBeenCalledExactlyOnceWith([2, 3]);

    // Still known once what it wrote is no longer loaded.
    events = events.slice(-1);
    rerender(chat());
    expect(screen.getByLabelText("Guests")).toHaveTextContent(/^2,3$/u);
  });

  it("opens the browser of a guest that asks for help there", async () => {
    const user = userEvent.setup();
    const actions = vi.fn(() => null);
    const request = {
      request_id: "a".repeat(32),
      session_id: "10",
      bot_id: "2",
      turn: "1",
      expires_at_ms: Date.now() + 60_000,
      prompt: {
        title: "Sign in for me",
        questions: [
          {
            id: "done",
            type: "boolean" as const,
            title: "Signed in?",
            take_control: true,
          },
        ],
      },
    };
    render(
      <Conversation
        engine={engineWith({ bots })}
        bot={bot}
        actions={actions}
        asking={{
          requests: [request],
          submit: vi.fn(),
          reload: vi.fn(),
          missed: new Set(),
          cards: [],
          settled: true,
        }}
      />,
    );
    expect(actions).toHaveBeenLastCalledWith([2]);
    await user.click(screen.getByRole("button", { name: "Open browser" }));
    expect(window.location.pathname).toBe("/chats/10/browser/default/bots/2");
  });

  it("reads an @ as text where the chat's own bot was asked", () => {
    const engine = engineWith({
      bots,
      events: [event("user", { text: "@Ada /run ls" })],
    });
    render(<Conversation engine={engine} bot={bot} />);
    const [message] = entries();
    expect(message).toHaveTextContent(/^You@Ada \/run ls$/u);
    expect(message?.querySelector(".mention-highlight")).toHaveTextContent(
      "@Ada",
    );
    expect(message?.querySelector(".font-mono")).toBeNull();
  });

  it("shows a message on its way to a guest as it will be, and stops its reply", async () => {
    const user = userEvent.setup();
    const cancel = vi.fn(() => Promise.resolve(true));
    const sent: PendingSend = {
      id: 2n ** 62n,
      sessionId: bot.sessionId,
      text: "@Ada look",
      imageCount: 0,
      images: [],
      sentAtMs: december(20, 9),
      state: "sending",
      problem: null,
    };
    const engine = engineWith({ bots, cancel, pending: [sent] });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(entries()[1]).toHaveTextContent("You@Ada look");

    const started = event("ai_started", { botId: 2n });
    rerender(
      <Conversation
        engine={{
          ...engine,
          pending: [],
          events: [event("user", { text: "@Ada look", botId: 2n }), started],
        }}
        bot={bot}
      />,
    );
    expect(entries()[0]).toHaveTextContent("YouTo Ada@Ada look");
    await pressTwice(
      user,
      screen.getByRole("button", { name: "Stop the reply" }),
    );
    expect(cancel).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      started.cursor,
    );
  });
});

describe("Long press on a message", () => {
  const question = event("user", { text: "a question" });
  const answer = event("assistant", {
    text: "an answer with [a link](https://example.com/)",
  });

  beforeEach(() => {
    // Gives jsdom its Clipboard API.
    userEvent.setup();
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.getSelection()?.removeAllRanges();
  });

  const show = () =>
    render(
      <Conversation
        engine={engineWith({
          events: [question, answer],
          quotes: () => Promise.resolve([]),
        })}
        bot={bot}
      />,
    );
  const wait = (ms: number) => {
    act(() => {
      vi.advanceTimersByTime(ms);
    });
  };
  const menu = () => screen.queryByRole("menu", { name: "Quick actions" });

  /**
   * Fires a touch event with `fingers` left on the screen, and returns
   * whether the browser may go on with it, as to a click.
   */
  function touch(
    kind: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
    target: Element,
    ...fingers: readonly (readonly [x: number, y: number])[]
  ): boolean {
    const touched = createEvent[kind](target);
    Object.defineProperty(touched, "touches", {
      value: fingers.map(([clientX, clientY]) => ({ clientX, clientY })),
    });
    return fireEvent(target, touched);
  }

  it.each<[string | RegExp, string]>([
    ["a question", "160px"],
    [/^an answer/u, "100px"],
  ])(
    "opens the actions of %s below it, without a click as it lifts",
    (text, end) => {
      show();
      const target = within(log()).getByText(text);
      const bubble = target.closest<HTMLElement>('[data-slot="bubble"]');
      if (bubble === null) throw new Error("The text has no bubble.");
      vi.spyOn(bubble, "getBoundingClientRect").mockReturnValue(
        new DOMRect(100, 80, 60, 20),
      );

      touch("touchStart", target, [120, 90]);
      wait(399);
      expect(menu()).toBeNull();
      wait(1);
      const opened = menu();
      expect(opened?.style.getPropertyValue("--popup-x")).toBe(end);
      expect(opened?.style.getPropertyValue("--popup-y")).toBe("108px");
      expect(
        screen.getAllByRole("menuitem").map((item) => item.textContent),
      ).toEqual(["Reply", "Copy", "Select text", "Copy link"]);

      // The rest of the touch does nothing more, and the menu stays.
      expect(touch("touchMove", target, [120, 130])).toBe(false);
      expect(touch("touchEnd", target)).toBe(false);
      expect(menu()).toBe(opened);

      // The next tap is the browser's again.
      touch("touchStart", target, [120, 90]);
      expect(touch("touchEnd", target)).toBe(true);
    },
  );

  it.each<[string, (target: HTMLElement) => void]>([
    ["a tap", (target) => touch("touchEnd", target)],
    ["a swipe", (target) => touch("touchMove", target, [120, 99])],
    ["a canceled touch", (target) => touch("touchCancel", target)],
    [
      "a second finger",
      () => touch("touchStart", document.body, [120, 90], [200, 90]),
    ],
    ["scrolling", () => fireEvent.scroll(log())],
  ])("gives way to %s", (_name, interrupt) => {
    show();
    const target = within(log()).getByText("a question");

    touch("touchStart", target, [120, 90]);
    wait(200);
    interrupt(target);
    wait(1000);
    expect(menu()).toBeNull();
    expect(touch("touchEnd", target)).toBe(true);
  });

  it("allows for a finger that trembles", () => {
    show();
    const target = within(log()).getByText("a question");

    touch("touchStart", target, [120, 90]);
    touch("touchMove", target, [123, 94]);
    wait(400);
    expect(menu()).toBeInTheDocument();
  });

  it("offers what a link does before what its message does", () => {
    show();
    const link = within(log()).getByRole("link", { name: "a link" });
    touch("touchStart", link, [120, 90]);
    wait(400);
    expect(
      screen.getAllByRole("menuitem").map((item) => item.textContent),
    ).toEqual([
      "Open link",
      "Copy link address",
      "Reply",
      "Copy message",
      "Select text",
      "Copy message link",
    ]);
    // Lifting the finger does not follow the link.
    expect(touch("touchEnd", link)).toBe(false);
  });

  it("leaves text selected before to the browser", () => {
    show();

    const target = within(log()).getByText("a question");
    document.getSelection()?.selectAllChildren(target);
    touch("touchStart", target, [120, 90]);
    wait(1000);
    expect(fireEvent.contextMenu(target)).toBe(true);
    expect(touch("touchEnd", target)).toBe(true);
    expect(document.getSelection()?.toString()).toBe("a question");
    expect(menu()).toBeNull();
  });

  it("opens one menu where the browser reports the long press as well", () => {
    show();
    const target = within(log()).getByText("a question");

    // Ahead of the page's own count, then after it.
    touch("touchStart", target, [120, 90]);
    wait(300);
    expect(fireEvent.contextMenu(target)).toBe(false);
    const opened = menu();
    expect(opened).toBeInTheDocument();
    wait(1000);
    expect(fireEvent.contextMenu(target)).toBe(false);
    expect(touch("touchEnd", target)).toBe(false);
    expect(menu()).toBe(opened);
  });

  it("drops the selection a browser makes for the same press", () => {
    show();
    const target = within(log()).getByText("a question");

    touch("touchStart", target, [120, 90]);
    wait(400);
    document.getSelection()?.selectAllChildren(target);
    fireEvent(document, new Event("selectionchange"));
    expect(document.getSelection()?.isCollapsed).toBe(true);
    expect(menu()).toBeInTheDocument();
  });

  it("opens nothing once the message or the chat is gone", () => {
    const { rerender, unmount } = show();
    touch("touchStart", within(log()).getByText("a question"), [120, 90]);
    rerender(
      <Conversation engine={engineWith({ events: [answer] })} bot={bot} />,
    );
    expect(within(log()).queryByText("a question")).toBeNull();
    wait(1000);
    expect(menu()).toBeNull();

    touch("touchStart", within(log()).getByText(/^an answer/u), [120, 90]);
    unmount();
    wait(1000);
    expect(menu()).toBeNull();
  });

  it("keeps to its own message and chat while the finger stays down", () => {
    const { unmount } = show();
    const target = within(log()).getByText("a question");
    touch("touchStart", target, [120, 90]);
    wait(400);
    expect(menu()).toBeInTheDocument();
    expect(fireEvent.contextMenu(log())).toBe(true);

    // The chat closes under the finger, which still must not click.
    unmount();
    expect(fireEvent.contextMenu(document.body)).toBe(true);
    expect(touch("touchEnd", target)).toBe(false);
    expect(touch("touchEnd", target)).toBe(true);
  });

  it("selects the text for the browser's own handles and menu", () => {
    show();
    const target = within(log()).getByText("a question");
    screen.getByRole("textbox", { name: "Message" }).focus();

    touch("touchStart", target, [120, 90]);
    wait(400);
    touch("touchEnd", target);
    fireEvent.click(screen.getByRole("menuitem", { name: "Select text" }));
    expect(menu()).toBeNull();
    expect(document.getSelection()?.toString()).toBe("a question");
    expect(bubble("a question")).toHaveFocus();

    // The next long press is the browser's, and the selection stays.
    touch("touchStart", target, [120, 90]);
    wait(1000);
    expect(fireEvent.contextMenu(target)).toBe(true);
    expect(touch("touchEnd", target)).toBe(true);
    expect(menu()).toBeNull();
    expect(document.getSelection()?.toString()).toBe("a question");

    // A right click selects nothing, so it needs no such action.
    document.getSelection()?.removeAllRanges();
    fireEvent.contextMenu(target);
    expect(menu()).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Select text" })).toBeNull();
  });

  it("leaves the focus, and so the keyboard, with the message field", () => {
    show();
    const field = screen.getByRole("textbox", { name: "Message" });
    field.focus();

    touch("touchStart", within(log()).getByText("a question"), [120, 90]);
    wait(400);
    expect(menu()).toBeInTheDocument();
    expect(field).toHaveFocus();
  });

  it("copies a message and its link on plain HTTP", async () => {
    withoutClipboard();
    const selected = withCopyCommand(() => true);
    show();
    const target = within(log()).getByText("a question");

    touch("touchStart", target, [120, 90]);
    wait(400);
    touch("touchEnd", target);
    fireEvent.click(screen.getByRole("menuitem", { name: "Copy" }));
    fireEvent.contextMenu(target);
    fireEvent.click(screen.getByRole("menuitem", { name: "Copy link" }));

    expect(selected).toEqual(["a question", linkTo(10n, question.cursor)]);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.getByText("Copied.")).toBeInTheDocument();
    expect(menu()).toBeNull();
  });
});

describe("Conversation with messages on their way", () => {
  const FIRST = 2n ** 62n;

  function message(id: bigint, fields: Partial<PendingSend> = {}): PendingSend {
    return {
      id: FIRST + id,
      sessionId: bot.sessionId,
      text: "hello",
      images: [],
      imageCount: 0,
      sentAtMs: Date.now(),
      state: "sending",
      problem: null,
      ...fields,
    };
  }

  /** A chat whose engine then changes as `next` says. */
  function chat(overrides: Partial<Engine> = {}) {
    let engine = engineWith({
      events: [event("user", { text: "before", at: Date.now() })],
      retrySend: vi.fn(() => Promise.resolve(true)),
      discardSend: vi.fn(),
      ...overrides,
    });
    let shown = bot;
    const view = () => <Conversation engine={engine} bot={shown} />;
    const { rerender } = render(view());
    return {
      engine,
      next: (patch: Partial<Engine>, to: Bot = shown) => {
        engine = { ...engine, ...patch };
        shown = to;
        rerender(view());
      },
      events: () => engine.events,
    };
  }

  /** The box of the message `text` that moves as it arrives. */
  const moving = (text: string) => bubble(text).parentElement;

  it("shows one at once and goes on with the same bubble once it is confirmed", () => {
    const { next, events } = chat();
    const sent = message(1n);
    next({ pending: [sent] });
    const before = bubble("hello");
    const box = moving("hello");
    expect(box).toHaveClass("motion-safe:animate-send-in");
    expect(entries()).toHaveLength(3);
    const { className } = before;
    const motion = box?.className ?? "";
    document.getSelection()?.selectAllChildren(before);

    const stored = event("user", { text: "hello" });
    next({
      events: [...events(), stored],
      pending: [],
      confirmed: new Map([[String(stored.cursor), String(sent.id)]]),
    });
    expect(bubble("hello")).toBe(before);
    expect(before).toHaveClass(className, { exact: true });
    expect(entries()).toHaveLength(3);
    // An animation starts over only with a new element or class.
    expect(moving("hello")).toBe(box);
    expect(box).toHaveClass(motion, { exact: true });
    expect(document.getSelection()?.toString()).toBe("hello");
  });

  it("looks sent until it takes long, then says so quietly", () => {
    vi.useFakeTimers();
    onTestFinished(() => {
      vi.useRealTimers();
    });
    const { next } = chat();
    next({ pending: [message(1n)] });
    expect(within(log()).getByText("Sending")).toHaveClass("sr-only");
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(within(log()).getByText("Sending")).not.toHaveClass("sr-only");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("offers to send a failed one again, to edit it after all, or to drop it", async () => {
    const user = userEvent.setup();
    const { engine, next } = chat();
    const failed = message(1n, { state: "failed", problem: "It broke." });
    next({ pending: [failed] });
    expect(within(log()).getByRole("alert")).toHaveTextContent(
      "Not sent. It broke.",
    );
    const press = async (name: string) => {
      pointAt("hello");
      await user.click(within(log()).getByRole("button", { name }));
    };
    await press("Send again");
    expect(engine.retrySend).toHaveBeenCalledExactlyOnceWith(failed.id);
    expect(log()).toHaveFocus();
    pointAt("hello");
    await pressTwice(
      user,
      within(log()).getByRole("button", { name: "Discard" }),
    );
    expect(engine.discardSend).toHaveBeenCalledExactlyOnceWith(failed.id);

    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "newer");
    await press("Edit in the message field");
    expect(field).toHaveValue("hello\n\nnewer");
    expect(field).toHaveFocus();
    expect(engine.discardSend).toHaveBeenCalledTimes(2);
    expect(engine.send).not.toHaveBeenCalled();

    next({ status: "offline" });
    expect(
      within(log()).getByRole("button", { name: "Send again" }),
    ).toBeDisabled();
  });

  it("stays with its chat, and does not arrive again on the way back", () => {
    const { next } = chat();
    next({ pending: [message(1n)] });
    next({}, { ...bot, sessionId: 77n });
    expect(within(log()).queryByText("hello")).toBeNull();
    next({}, bot);
    expect(moving("hello")).not.toHaveClass("motion-safe:animate-send-in");
  });

  it("shows its own images and loads none of them once it is confirmed", () => {
    const load = vi.fn(() => new Promise<Response>(() => undefined));
    vi.stubGlobal("fetch", load);
    const url = "data:image/png;base64,YQ==";
    const { next, events } = chat({ key: "ab" });
    const sent = message(1n, {
      text: "",
      images: [{ image: new Blob(["a"]), url }],
      imageCount: 1,
    });
    const picture = () => log().querySelector("img");
    next({ pending: [sent] });
    const shown = picture();
    expect(shown).toHaveAttribute("src", url);
    const stored = event("user", { imageCount: 1 });
    next({
      events: [...events(), stored],
      pending: [],
      confirmed: new Map([[String(stored.cursor), String(sent.id)]]),
    });
    expect(picture()).toBe(shown);
    expect(shown).toHaveAttribute("src", url);
    expect(
      load.mock.calls.filter(([path]: unknown[]) =>
        String(path).startsWith("/api/chat/images"),
      ),
    ).toEqual([]);
  });
});

describe("Answering a message", () => {
  /** A chat whose engine takes answers, and changes as `next` says. */
  function chat(overrides: Partial<Engine> = {}) {
    let engine = engineWith({
      quotes: vi.fn(() => Promise.resolve([])),
      retrySend: vi.fn(() => Promise.resolve(true)),
      discardSend: vi.fn(),
      ...overrides,
    });
    const drafts = new Map<bigint, string>();
    let shown = bot;
    const view = () => (
      <Conversation engine={engine} bot={shown} drafts={drafts} />
    );
    const { rerender } = render(view());
    return {
      engine,
      next: (patch: Partial<Engine>, to: Bot = shown) => {
        engine = { ...engine, ...patch };
        shown = to;
        rerender(view());
      },
    };
  }

  const field = () => screen.getByRole("textbox", { name: "Message" });
  const quoteIn = (element: Element | null | undefined) =>
    element?.querySelector<HTMLElement>('[data-slot="reply-quote"]') ?? null;
  const draftQuote = () => quoteIn(field().closest("form"));

  /** Fires a touch event with one finger there, or none. */
  function touch(
    kind: "touchStart" | "touchMove" | "touchEnd",
    target: Element,
    ...fingers: readonly (readonly [x: number, y: number])[]
  ): boolean {
    const touched = createEvent[kind](target);
    Object.defineProperty(touched, "touches", {
      value: fingers.map(([clientX, clientY]) => ({ clientX, clientY })),
    });
    return fireEvent(target, touched);
  }

  it("sends the message chosen in the bar along, and shows it once it has its event", async () => {
    const user = userEvent.setup();
    const asked = event("user", { text: "Which one?" });
    const started = event("ai_started");
    const answer = event("assistant", { text: "The **blue** one." });
    const { engine, next } = chat({ events: [asked, started, answer] });
    expect(within(log()).queryByRole("button", { name: "Reply" })).toBeNull();
    pointAt("blue");
    await user.click(within(log()).getByRole("button", { name: "Reply" }));
    expect(field()).toHaveFocus();
    expect(draftQuote()).toHaveTextContent("Reply to ScoutThe blue one.");

    await user.keyboard("Why?{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      bot.sessionId,
      "Why?",
      undefined,
      undefined,
      started.cursor,
    );
    expect(draftQuote()).toBeNull();

    const sent = create(EventSchema, {
      ...event("user", { text: "Why?" }),
      replyTo: started.cursor,
    });
    next({ events: [asked, started, answer, sent] });
    const quote = quoteIn(bubble("Why?"));
    expect(quote).toHaveTextContent("ScoutThe blue one.");
    await user.click(quote ?? document.body);
    expect(window.location.pathname).toBe(
      `/chats/10/messages/${String(started.cursor)}`,
    );
  });

  it("keeps what each draft answers, until Escape or its button lets go", async () => {
    const user = userEvent.setup();
    const { engine, next } = chat({ events: [event("user", { text: "hi" })] });
    await pickFromKeyboard(user, bubble("hi"), "Reply");
    expect(draftQuote()).toHaveTextContent("Reply to your messagehi");
    next({}, { ...bot, sessionId: 77n });
    expect(draftQuote()).toBeNull();
    next({}, bot);
    expect(draftQuote()).toHaveTextContent("hi");

    // Escape stops a reply first.
    next({ events: [...engine.events, event("ai_started")] });
    field().focus();
    await user.keyboard("{Escape}");
    expect(engine.cancel).toHaveBeenCalledOnce();
    expect(draftQuote()).not.toBeNull();
    next({ events: engine.events });
    await user.keyboard("{Escape}");
    expect(draftQuote()).toBeNull();

    await pickFromKeyboard(user, bubble("hi"), "Reply");
    await user.click(screen.getByRole("button", { name: "Cancel reply" }));
    expect(draftQuote()).toBeNull();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("gives a message that was not sent back with what it answers", async () => {
    const user = userEvent.setup();
    const first = event("user", { text: "first" });
    chat({
      events: [first],
      pending: [
        {
          id: 2n ** 62n + 1n,
          sessionId: bot.sessionId,
          text: "second",
          images: [],
          imageCount: 0,
          replyTo: first.cursor,
          sentAtMs: Date.now(),
          state: "failed",
          problem: null,
        },
      ],
    });
    expect(quoteIn(bubble("second"))).toHaveTextContent("Youfirst");
    pointAt("second");
    expect(within(log()).queryByRole("button", { name: "Reply" })).toBeNull();
    await user.click(
      within(log()).getByRole("button", { name: "Edit in the message field" }),
    );
    expect(field()).toHaveValue("second");
    expect(draftQuote()).toHaveTextContent("first");
  });

  it("offers nothing to answer with an engine that takes no answers", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={engineWith({ events: [event("user", { text: "hi" })] })}
        bot={bot}
      />,
    );
    await user.hover(bubble("hi"));
    expect(within(log()).getByRole("button", { name: "Copy" })).toBeVisible();
    expect(within(log()).queryByRole("button", { name: "Reply" })).toBeNull();
    bubble("hi").focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(screen.queryByRole("menuitem", { name: "Reply" })).toBeNull();
  });

  it("reads a message that is not loaded once, and tells of a deleted one", async () => {
    const quotes = vi.fn(() =>
      Promise.resolve([
        {
          cursor: 1n,
          role: "assistant" as const,
          botId: 1n,
          text: "Long *ago*",
          imageCount: 0,
          fileCount: 0,
        },
      ]),
    );
    cursor = 10n;
    const answering = (text: string, replyTo: bigint) =>
      create(EventSchema, { ...event("user", { text }), replyTo });
    const events = [
      answering("old", 1n),
      answering("again", 1n),
      answering("lost", 2n),
    ];
    const { next } = chat({ events, quotes });
    expect(quoteIn(bubble("old"))).toHaveTextContent("Loading…");
    await waitFor(() => {
      expect(quoteIn(bubble("old"))).toHaveTextContent("ScoutLong ago");
    });
    expect(quoteIn(bubble("again"))).toHaveTextContent("ScoutLong ago");
    const lost = quoteIn(bubble("lost"));
    expect(lost).toHaveTextContent("Deleted message");
    expect(lost?.tagName).not.toBe("BUTTON");
    next({ events: [...events, event("user", { text: "more" })] });
    expect(quotes).toHaveBeenCalledExactlyOnceWith(bot.sessionId, [1n, 2n]);
  });

  it("asks again for a message it could not read once the engine is back", async () => {
    const quotes = vi.fn(() => Promise.reject(new Error("offline")));
    cursor = 10n;
    const sent = create(EventSchema, {
      ...event("user", { text: "old" }),
      replyTo: 1n,
    });
    const { next } = chat({ events: [sent], quotes });
    await act(() => Promise.resolve());
    next({ events: [sent, event("user", { text: "more" })] });
    expect(quotes).toHaveBeenCalledOnce();
    expect(quoteIn(bubble("old"))).toHaveTextContent("Loading…");
    next({ status: "offline" });
    next({ status: "online" });
    expect(quotes).toHaveBeenCalledTimes(2);
  });

  it("answers a message pulled far enough to the left, and nothing else", () => {
    chat({
      events: [event("assistant", { text: "Look:\n\n```\nwide code\n```" })],
    });
    const words = within(log()).getByText("Look:");
    const pull = (target: Element, ...to: readonly [number, number][]) => {
      touch("touchStart", target, [200, 100]);
      for (const at of to) touch("touchMove", target, at);
      touch("touchEnd", target);
    };
    const row = words.closest("li");

    pull(words, [170, 100]);
    pull(words, [230, 100], [300, 100]);
    pull(words, [190, 130], [100, 130]);
    expect(draftQuote()).toBeNull();
    const code = within(log()).getByText(/wide code/u);
    const box = code.closest("pre") ?? code;
    vi.spyOn(box, "scrollWidth", "get").mockReturnValue(500);
    vi.spyOn(box, "clientWidth", "get").mockReturnValue(200);
    box.setAttribute("style", "overflow-x: auto");
    pull(code, [180, 100], [100, 100]);
    expect(draftQuote()).toBeNull();
    expect(row?.style.transform).toBe("");

    touch("touchStart", words, [200, 100]);
    touch("touchMove", words, [180, 100]);
    touch("touchMove", words, [100, 102]);
    expect(row?.style.transform).toMatch(/^translateX\(-/u);
    expect(touch("touchEnd", words)).toBe(false);
    expect(row?.style.transform).toBe("");
    expect(draftQuote()).toHaveTextContent("Reply to Scout");
    expect(field()).toHaveFocus();
  });
});
