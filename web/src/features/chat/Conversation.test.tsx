import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { Conversation } from "./Conversation";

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
    actorId: fields.actorId ?? SELF,
    createdAtMs: BigInt(fields.at ?? 0),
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
  const found = within(log()).getByText(label).closest("details");
  if (found === null) {
    throw new Error("the label is not on a tool call that opens");
  }
  return found;
}

/** The lines that stand for a whole run of tool calls, open or not. */
function runLines(view: HTMLElement = log()): HTMLElement[] {
  return Array.from(view.querySelectorAll<HTMLElement>("summary")).filter(
    (line) => /tool calls/iu.test(line.textContent),
  );
}

/** The line of the one run of tool calls in the log. */
function runLine(): HTMLElement {
  const [line, ...others] = runLines();
  if (line === undefined || others.length > 0) {
    throw new Error("the log does not hold exactly one run of tool calls");
  }
  return line;
}

/**
 * What the line of each single tool call in reach reads, in order. A call in
 * a closed run is left out, whether it is hidden there or not rendered.
 */
function shownCalls(view: HTMLElement = log()): string[] {
  const runs = runLines(view);
  return Array.from(
    view.querySelectorAll<HTMLElement>('summary, [data-slot="tool-status"]'),
  )
    .filter(
      (line) =>
        !runs.includes(line) &&
        !line.matches(
          'details:not([open]) details > summary, details:not([open]) [data-slot="tool-status"]',
        ),
    )
    .map((line) => line.textContent);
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

/** Whose avatar each entry of the log shows, of the bots `names`; null for none. */
function avatars(
  names: readonly string[],
  view: HTMLElement = log(),
): (string | null)[] {
  const drawn = names.map((name) => {
    const { container, unmount } = render(<BotAvatar name={name} />);
    const picture = container.innerHTML;
    unmount();
    return { name, picture };
  });
  return entries(view).map(
    (entry) =>
      drawn.find(({ picture }) => entry.innerHTML.includes(picture))?.name ??
      null,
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
    // Raw HTML is shown, never made into elements, and nothing loads.
    expect(message).toHaveTextContent(
      "<b>raw</b> <img src=x onerror=alert(1)>",
    );
    expect(log().querySelector("b, i, img, script")).toBeNull();
    // An ordinary line break stays a break, not a space.
    expect(message.textContent).toContain("line one\nline two");
    expect(message).not.toHaveTextContent(
      /\*\*bold|\*italic|~~|`code`|> quoted|## |```/u,
    );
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

  it("links only absolute http(s) addresses and never loads images", () => {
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
    expect(within(log()).getAllByRole("link")).toHaveLength(1);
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
    expect(log().querySelector("img")).toBeNull();
  });

  it("keeps commands, actions, and outputs literal", () => {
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
    expect(log()).toHaveTextContent("# Title **bold**");
    expect(log()).toHaveTextContent("**out** [l](https://example.com)");
    expect(
      screen.getByRole("article", { name: "Approval needed" }),
    ).toHaveTextContent("echo *y* [l](https://example.com)");
    expect(log().querySelector("strong, em, a, b, blockquote")).toBeNull();
  });

  it("spells out hidden characters in Markdown, and copies and quotes its source", async () => {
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

    await user.pointer({
      keys: "[MouseRight]",
      target: within(message).getByText(/^bold/u),
    });
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      `> ${spelled}\n\n`,
    );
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
    // Send stays beside Stop; only the empty draft keeps it disabled.
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();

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
    expect(within(log()).getByText("Running a command…")).toBeInTheDocument();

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

    await user.click(screen.getByRole("button", { name: "Stop the reply" }));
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

    // Each action is one closed line; opening it shows its file and outcome.
    const read = toolCall("Read file");
    expect(read).not.toHaveAttribute("open");
    expect(within(read).getByText("/dev/sda1 50%")).not.toBeVisible();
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
    expect(card).toHaveTextContent(
      "Expired because the reply that asked for it ended",
    );
    expect(within(card).queryByRole("button")).toBeNull();
    // An action still waiting for its outcome keeps the session running.
    const reading = toolCall("Reading file…");
    expect(reading).toHaveTextContent("Reading file… /etc/hostname");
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
    expect(running).toHaveTextContent(
      "Approved by another device · running on a node",
    );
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
    expect(done).not.toHaveTextContent("running on a node");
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
      "Error · Unavailable. No reply came back, or no online node has the needed scope.",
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
      "Error · Not sent. No room is linked for this platform, or it could not be reached.",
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
    const send = screen.getByRole("button", { name: "Send message" });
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
    await user.click(send);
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
    await user.click(screen.getByRole("button", { name: "Stop the reply" }));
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
    await user.click(screen.getByRole("button", { name: "Stop the reply" }));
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

  it("quotes the chosen message ahead of the draft, without sending or making a command", async () => {
    const user = userEvent.setup();
    const engine = engineWith({
      events: [
        event("user", { text: "/run make\ntest" }),
        event("assistant", { text: "first answer" }),
        event("user", { text: "thanks" }),
        event("assistant", { text: "second\nanswer" }),
      ],
    });
    render(<Conversation engine={engine} bot={bot} />);
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "/read notes.txt");

    await pickFromKeyboard(user, bubble("second answer"), "Quote reply");

    // A blank line ends the quote, so the reply never continues it.
    const quote = "> second\n> answer\n\n";
    expect(field).toHaveValue(`${quote}/read notes.txt`);
    expect(field).toHaveFocus();
    expect(field).toHaveProperty("selectionStart", quote.length);
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    await user.pointer({
      keys: "[MouseRight]",
      target: within(log()).getByText("/run make test"),
    });
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));

    expect(field).toHaveValue(`> /run make\n> test\n\n${quote}/read notes.txt`);
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveAccessibleDescription(
      "Enter to send, Shift+Enter for a new line.",
    );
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

  it("opens on a press that selects a word, but leaves text selected before to the browser", async () => {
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
    await user.pointer({ keys: "[MouseRight]", target: first });
    expect(
      screen.getByRole("menu", { name: "Quick actions" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");

    await user.keyboard("{Control>}");
    await user.pointer({ keys: "[MouseLeft>]", target: second });
    select(second);
    fireEvent.contextMenu(second);
    await user.pointer({ keys: "[/MouseLeft]", target: second });
    await user.keyboard("{/Control}");
    expect(
      screen.getByRole("menu", { name: "Quick actions" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    select(first);
    await user.pointer({ keys: "[MouseRight]", target: first });
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  });

  it("quotes a long message in full and leaves it to the size limit", async () => {
    const user = userEvent.setup();
    const text = "é".repeat(8192);
    render(
      <Conversation
        engine={engineWith({ events: [event("user", { text })] })}
        bot={bot}
      />,
    );

    await user.pointer({
      keys: "[MouseRight]",
      target: within(log()).getByText(text),
    });
    await user.click(screen.getByRole("menuitem", { name: "Quote reply" }));

    const field = screen.getByRole("textbox", { name: "Message" });
    expect(field).toHaveValue(`> ${text}\n\n`);
    expect(field).toHaveAccessibleDescription(
      "Too long: 16388 of 16384 bytes.",
    );
    expect(screen.getByRole("button", { name: "Send message" })).toBeDisabled();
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
    expect(card).toHaveTextContent(
      "Send message to the Slack room linked when this was requested",
    );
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

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toHaveLength(3);
    });
    const sent = toolCall("Sent to Slack room");
    expect(sent).toHaveTextContent("ship it");
    expect(sent).not.toHaveTextContent(/\/say|Scout|linked|for you/u);
    const reacted = toolCall("Couldn't react in Discord room");
    expect(reacted).toHaveTextContent(
      "Error · Not sent. No room is linked for this platform, or it could not be reached.",
    );
    const read = toolCall("Read Slack room");
    await user.click(within(read).getByText("Read Slack room"));
    expect(within(read).getByText("External, untrusted")).toBeVisible();
    expect(within(read).getByText('"<b>hi</b>"')).toBeVisible();
    expect(log().querySelector("b")).toBeNull();
    expect(log()).not.toHaveTextContent("node");
  });

  it("shows a direct chat's title under its bot", () => {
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
    render(<Conversation engine={engineWith()} bot={bot} room={room} />);

    expect(screen.getByRole("heading", { name: "Scout" })).toBeInTheDocument();
    expect(screen.getByText("Release notes")).toBeInTheDocument();
    expect(log()).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Mention a participant" }),
    ).toBeNull();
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

    // Only where the day changes: never above the first message or for 1970.
    expect(dayDates()).toEqual(["2026-12-20"]);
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
    expect(within(log()).getAllByText("You")).toHaveLength(2);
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

  it("dates a live message that starts a new day, keeping its receipt time", () => {
    const events = [event("user", { text: "late", at: december(19, 23, 59) })];
    const { rerender } = render(
      <Conversation engine={engineWith({ events })} bot={bot} />,
    );
    expect(dayDates()).toEqual([]);

    const next = [
      ...events,
      event("user", { text: "early", at: december(20, 0, 1) }),
    ];
    rerender(<Conversation engine={engineWith({ events: next })} bot={bot} />);

    expect(dayDates()).toEqual(["2026-12-20"]);
    const items = within(log()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[2]).toHaveTextContent(/early.*Received/);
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

describe("Conversation message links", () => {
  it("copies a clean link to a user message by right click and keyboard", async () => {
    const user = userEvent.setup();
    const sent = event("user", { text: "What time is it?" });
    window.history.replaceState(null, "", "/chats/10?chat=9&from=mail#pair=no");
    render(<Conversation engine={engineWith({ events: [sent] })} bot={bot} />);
    const message = bubble("What time is it?");

    await user.pointer({ keys: "[MouseRight]", target: message });
    await user.click(
      screen.getByRole("menuitem", { name: "Copy message link" }),
    );
    expect(await screen.findByText("Copied.")).toBeInTheDocument();
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, sent.cursor),
    );

    await navigator.clipboard.writeText("");
    message.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    screen.getByRole("menuitem", { name: "Copy message link" }).focus();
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
    await user.click(
      screen.getByRole("menuitem", { name: "Copy message link" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(
      linkTo(10n, started.cursor),
    );

    await pickFromKeyboard(user, bubble("It is noon."), "Copy message link");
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
    screen.getByRole("menuitem", { name: "Copy message link" }).focus();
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

    await pickFromKeyboard(user, message, "Copy message link");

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

describe("Conversation while a reply has nothing to show yet", () => {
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
    expect(avatars(["Scout"])).toEqual([null, "Scout"]);

    for (let call = 1; call <= 11; call += 1) {
      show(event("ai_tool", { text: "/shell command" }));
      kept();
      // The run's first entry, a call and later their group, has the avatar.
      expect(avatars(["Scout"]).slice(0, 2)).toEqual([null, "Scout"]);
      expect(avatars(["Scout"]).slice(2)).not.toContain("Scout");
      show(event("result", { text: "Command succeeded" }));
      kept();
    }
    expect(runLine()).toHaveTextContent(/11 tool calls/iu);
    expect(avatars(["Scout"])).toEqual([null, "Scout", null]);
    // So does the bot's name, for assistive technology.
    expect(entries()[1]).toHaveTextContent(/^Scout/u);
    expect(entry.textContent).toBe("");

    // The words flow in, in the bubble's place, below the calls.
    show(event("ai_delta", { text: "All fine." }));
    await waitFor(() => {
      expect(bubble("All fine.").closest("li")).toBe(entry);
    });
    expect(waitingBubbles()).toEqual([]);
    show(event("assistant", { text: "All fine." }));
    expect(waitingBubbles()).toEqual([]);
    expect(avatars(["Scout"])).toEqual([null, "Scout", null]);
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
    // The words lead the run: they alone have the avatar.
    expect(avatars(["Scout"])).toEqual([null, "Scout", null, null, null]);

    show(...next());
    if (said === null) {
      // Nothing more was said: no empty entry stays below the calls.
      expect(entries()).toHaveLength(4);
    } else {
      expect(entries()).toHaveLength(5);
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
    expect(avatars(["Scout"])).toEqual([null, "Scout", null]);

    // The words take their place above the call and open the run.
    show(
      event("ai_delta", { text: "Checking." }),
      event("result", { text: "Command succeeded" }),
    );
    watchBubble();
    expect(entries()).toHaveLength(4);
    expect(entries()[1]).toContainElement(bubble("Checking."));
    expect(entries()[2]).toHaveTextContent("Checked Git status");
    expect(avatars(["Scout"])).toEqual([null, "Scout", null, null]);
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
    expect(avatars(["Scout"])).toEqual([null, "Scout", null]);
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
  it("bundles them from the third on and stays open while more arrive", async () => {
    const user = userEvent.setup();
    const two = [
      event("user", { text: "What is planned?" }),
      event("ai_started"),
      ...ran("/schedule now"),
      ...ran("/schedule list"),
    ];
    const engine = engineWith({ events: two });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    const show = (events: ChatEvent[]) => {
      rerender(<Conversation engine={{ ...engine, events }} bot={bot} />);
    };
    expect(runLines()).toHaveLength(0);
    expect(shownCalls()).toEqual(["Checked time", "Listed schedules"]);

    const three = [...two, event("ai_tool", { text: "/task list" })];
    show(three);
    expect(runLine()).toHaveTextContent(/3 tool calls/iu);
    expect(shownCalls()).toEqual([]);

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toEqual([
        "Checked time",
        "Listed schedules",
        "Listing tasks…",
      ]);
    });

    const four = [
      ...three,
      event("result", { text: "ok" }),
      event("ai_tool", { text: "/read disk.txt" }),
    ];
    show(four);
    expect(runLine()).toHaveTextContent(/4 tool calls/iu);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed tasks",
      "Reading file… disk.txt",
    ]);

    show([
      ...four,
      event("result", { text: "/dev/sda1 50%" }),
      event("assistant", { text: "Nothing today." }),
    ]);
    expect(runLine()).toHaveTextContent(/4 tool calls/iu);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed tasks",
      "Read file disk.txt",
    ]);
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

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toEqual(calls);
    });
    const chat = within(log());
    const uptime = chat.getByTitle("Read file uptime.txt");
    expect(uptime).toBeVisible();
    expect(chat.getByText("up 3 days")).not.toBeVisible();

    // The output shows for the opened call alone.
    await user.click(uptime);
    expect(chat.getByText("up 3 days")).toBeVisible();
    expect(chat.getByText("scout-user")).not.toBeVisible();
    expect(chat.getByText("/dev/sda1 50%")).not.toBeVisible();

    // Closing it leaves the run open.
    await user.click(uptime);
    expect(chat.getByText("up 3 days")).not.toBeVisible();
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

  it("counts failed looks and pages, and never shows the calls behind them", async () => {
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
    expect(runLine()).toHaveTextContent(/^5 tool calls · 2 failed$/u);

    await user.click(runLine());
    await waitFor(() => {
      expect(shownCalls()).toEqual([
        "Checked the screen",
        "Couldn't check a window",
        "Couldn't open a web page",
        "Used computer",
        "Read file status.txt",
      ]);
    });
    // Only the file has something to open, besides the run itself.
    expect(log().querySelectorAll("details")).toHaveLength(2);
    expect(toolCall("Read file")).toHaveTextContent(
      "Screen observation failed",
    );
    // Titles and other attributes included.
    expect(log().outerHTML).not.toMatch(
      /\/(?:computer|browser|read)\b|get_window_state|4321|8765|vault|Screen observed|Browser action/u,
    );
  });

  it.each<[string, () => ChatEvent[], string, string]>([
    [
      "still runs",
      () => [],
      "7 tool calls · 3 failed · 1 with unknown outcome · Running…",
      "Running a command…",
    ],
    [
      "was stopped",
      () => [event("ai_cancelled")],
      "7 tool calls · 3 failed · 1 stopped · 1 with unknown outcome",
      "Run a command · stopped",
    ],
    [
      "was cut off by a failure",
      () => [event("ai_failed", { text: "unavailable" })],
      "7 tool calls · 3 failed · reply failed · 1 with unknown outcome",
      "Run a command · reply failed",
    ],
    [
      "has no result",
      () => [event("assistant", { text: "All done." })],
      "7 tool calls · 3 failed · 1 without a result · 1 with unknown outcome",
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
      expectNothingPrivate();

      await user.click(runLine());
      await waitFor(() => {
        expect(shownCalls()).toEqual([
          "Command failed",
          "Ran a command",
          "Tests failed",
          "Built the project",
          "Ran a command · outcome unknown",
          "Couldn't run a command",
          last,
        ]);
      });
      expectNothingPrivate();

      // Nor does it show in a call that opens.
      await user.click(within(log()).getByText("· outcome unknown"));
      expect(
        within(log()).getByText(/whether it succeeded was not recorded/u),
      ).toBeVisible();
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
    (_order, calls, results, lines) => {
      const engine = engineWith({
        events: [
          event("ai_started"),
          ...calls.map((text) => event("ai_tool", { text })),
          ...results.map((text) => event("result", { text })),
          event("assistant", { text: "All done." }),
        ],
      });
      render(<Conversation engine={engine} bot={bot} />);
      expect(shownCalls()).toEqual(
        lines.map((line) => `${line} · outcome unknown`),
      );
      expect(
        within(log()).getAllByText(/its result cannot be told apart/u),
      ).toHaveLength(2);
      expect(log()).not.toHaveTextContent(/Output|milk/u);
      expectNothingPrivate();
    },
  );

  it("hides a command's output logged after a step that logs none began", () => {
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
    expect(shownCalls()).toEqual([
      "Ran a command · outcome unknown",
      "Read document",
    ]);
    expectNothingPrivate();
  });

  it("tells results apart again in the turn after steps that ran at once", () => {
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
    expect(shownCalls()).toEqual([
      "Read file notes.txt · outcome unknown",
      "Ran a command · outcome unknown",
      "Ran a command",
      "Read file list.txt",
    ]);
    // Text that only looks like a command's stays with its file.
    expect(within(log()).getByText(/eggs/u)).toHaveTextContent(
      "eggs [exit status 1]",
    );
    expect(document.body.outerHTML).not.toMatch(PRIVATE);
  });

  it("tells results apart again once commands that ran at once all answered", () => {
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
    expect(shownCalls().at(-1)).toBe("Read file notes.txt");
    expect(toolCall("Read file")).toHaveTextContent("milk");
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
    expect(shownCalls()).toEqual(["Ran a command"]);
    const card = screen.getByRole("article", { name: "Approval needed" });
    expect(card).toHaveTextContent("Run command on any online node");
    expect(card.textContent).toContain(asked);
    expect(within(card).getByText(/review-me/u)).toBeVisible();
    await user.click(within(card).getByRole("button", { name: "Approve" }));
    expect(engine.decide).toHaveBeenCalledExactlyOnceWith(8n, true);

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

  it("says on the closed line that a call failed or still runs", () => {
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
    expect(runLine()).toHaveTextContent(/3 tool calls/iu);
    expect(runLine()).toHaveTextContent(/1 failed/iu);
    expect(runLine()).toHaveTextContent(/running/iu);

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
    expect(runLine()).toHaveTextContent(/1 failed/iu);
    expect(runLine()).not.toHaveTextContent(/running/iu);
  });

  it("says on the closed line that a call was stopped before its result", () => {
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
  ])("never bundles calls across %s", (_between, shown, between) => {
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
    expect(runLines()).toHaveLength(0);
    expect(shownCalls()).toEqual([
      "Checked time",
      "Listed schedules",
      "Listed tasks",
      "Listed nodes",
    ]);
  });

  it("starts over below the date of a new day", () => {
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
    expect(dayDates()).toEqual(["2026-12-20"]);
    // Three calls before midnight are bundled; the two after it are not.
    expect(runLine()).toHaveTextContent(/3 tool calls/iu);
    expect(shownCalls()).toEqual(["Listed tasks", "Listed nodes"]);
    // The bot shows again below the date, on the first of them alone.
    expect(avatars(["Scout"])).toEqual([
      null,
      "Scout",
      null,
      "Scout",
      null,
      null,
    ]);
  });

  it("counts no memory step that stays out of the chat", () => {
    const events = [
      event("user", { text: "What is planned?" }),
      event("ai_started"),
      ...ran("/schedule now"),
      ...ran("/memory read"),
      ...ran("/schedule list"),
    ];
    const engine = engineWith({ events });
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(runLines()).toHaveLength(0);
    expect(shownCalls()).toEqual(["Checked time", "Listed schedules"]);

    rerender(
      <Conversation
        engine={{ ...engine, events: [...events, ...ran("/task list")] }}
        bot={bot}
      />,
    );
    expect(runLine()).toHaveTextContent(/3 tool calls/iu);
    expect(shownCalls()).toEqual([]);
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
    const people = within(
      screen.getByRole("list", { name: "Participants" }),
    ).getAllByRole("listitem");
    expect(people.map((person) => person.textContent)).toEqual([
      "Scout (lead)",
      "Ada",
      "Ann",
      "Ann Lee",
    ]);
    expect(screen.getByText("Ada is replying")).toBeInTheDocument();

    const items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(4);
    expect(items[0]).toHaveTextContent("YouTo Scoutstatus?");
    expect(items[1]).toHaveTextContent("ScoutAll green.");
    expect(items[2]).toHaveTextContent("YouTo Ada@Ada check");
    expect(items[3]).toHaveTextContent("Ada · replyingChecking");
    // Each speaker's name shows, not only to assistive technology.
    expect(within(groupLog()).getByText("Ada")).not.toHaveClass("sr-only");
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
    await user.click(screen.getByRole("button", { name: "Stop all replies" }));
    expect(cancel).toHaveBeenCalledOnce();
    expect(cancel).toHaveBeenCalledWith(50n, expect.any(BigInt));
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
    // Only the leading mentions are croffle's; the rest is the user's text.
    expect(items[0]).toHaveTextContent(
      'YouTo Ann, Ada@"Ann" @Ada check issue #3 for @#3',
    );
    expect(
      Array.from(
        items[0]?.querySelectorAll(".mention-highlight") ?? [],
        (mark) => mark.textContent,
      ),
    ).toEqual(['@"Ann"', "@Ada"]);
    expect(items[1]).toHaveTextContent("YouTo Ada@Ada /run ls #2");

    const message = within(groupLog())
      .getByText("issue #3")
      .closest<HTMLElement>('[aria-keyshortcuts="Shift+F10"]');
    if (message === null) {
      throw new Error("the text is not in a message bubble");
    }
    const written = '@"Ann" @Ada check **issue #3** for @#3';
    await pickFromKeyboard(user, message, "Copy message");
    await expect(navigator.clipboard.readText()).resolves.toBe(written);
    await pickFromKeyboard(user, message, "Quote reply");
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      `> ${written}\n\n`,
    );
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
    await user.click(
      screen.getByRole("menuitem", { name: "Copy message link" }),
    );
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

    const people = within(
      screen.getByRole("list", { name: "Participants" }),
    ).getAllByRole("listitem");
    expect(people.map((person) => person.textContent)).toEqual([
      "Scout (lead)",
      "Ada (1)",
      "Ada (2)",
      "Unknown bot",
    ]);
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items[0]).toHaveTextContent("YouTo Ada (2)@Ada (2) check");
    expect(items[1]).toHaveTextContent("Ada (2)Fine.");
    expect(items[2]).toHaveTextContent("Unknown botBye.");
  });

  it("marks no mention in a direct chat", () => {
    const engine = engineWith({
      bots: [bot, ada],
      events: [event("user", { text: "@Ada check" })],
    });
    render(<Conversation engine={engine} bot={bot} />);

    expect(log().querySelector(".mention-highlight")).toBeNull();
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
    expect(shownCalls(groupLog())).toEqual([]);
    const items = within(groupLog()).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("YouTo Scout로그 봐줘");
    expect(items[1]).toHaveTextContent("ScoutAda가 잘 알아요.");
    expect(items[2]).toHaveTextContent("Ada · replying로그를");
  });

  it("never bundles tool calls of different bots", () => {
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

    expect(runLines(groupLog())).toHaveLength(0);
    expect(shownCalls(groupLog())).toEqual([
      "Read file ada-1",
      "Read file ada-2",
      "Read file ann-1",
      "Read file ann-2",
      "Read file ada-3",
    ]);
  });

  it("hides shell commands and their output for every member", () => {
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

    expect(shownCalls(groupLog())).toEqual([
      "Command failed",
      "Run a command · stopped",
    ]);
    expectNothingPrivate();
  });

  it("shows who runs calls, and each bot's own reply still to come", async () => {
    const byAda = { sessionId: 50n, botId: 2n };
    const byAnn = { sessionId: 50n, botId: 3n };
    const names = ["Scout", "Ada", "Ann"];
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

    // A group of calls and a single one each open their own bot's messages,
    // named once, with that bot's reply waiting right below.
    expect(avatars(names, groupLog())).toEqual([
      null,
      "Ada",
      null,
      "Ann",
      null,
    ]);
    const [, adaCalls, adaReply, annCall, annReply] = entries(groupLog());
    expect(adaCalls).toHaveTextContent(/^Ada.*3 tool calls/u);
    expect(annCall).toHaveTextContent(/^Ann.*ann-1/u);
    expect(adaReply?.textContent).toBe("");
    expect(annReply?.textContent).toBe("");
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
      expect(adaReply).toHaveTextContent(/^Ada is done\.$/u);
    });
    const left = waitingBubbles(groupLog());
    expect(left).toHaveLength(1);
    expect(left[0]).toBe(annWaiting);
    expect(avatars(names, groupLog())).toEqual([
      null,
      "Ada",
      null,
      "Ann",
      null,
    ]);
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
    expect(items).toHaveLength(4);
    expect(items[1]).toHaveTextContent("ScoutAll green.");
    expect(items[2]?.querySelector("time")?.getAttribute("datetime")).toBe(
      "2026-12-20",
    );
    expect(items[3]).toHaveTextContent("ScoutStill green.");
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
    const guidance = "Start with @ and a participant's name, or @all to send.";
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

  it("suggests nothing in a direct chat", async () => {
    const user = userEvent.setup();
    const send = vi.fn(() => true);
    render(
      <Conversation
        engine={engineWith({ send, bots: [bot, ada] })}
        bot={bot}
      />,
    );

    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "@Ad{Enter}",
    );
    expect(suggestions()).toBeNull();
    expect(send).toHaveBeenCalledExactlyOnceWith(bot.sessionId, "@Ad");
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
