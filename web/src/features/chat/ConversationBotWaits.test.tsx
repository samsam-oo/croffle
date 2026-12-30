import { create } from "@bufbuild/protobuf";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { setLocale } from "../../i18n";
import type { Bot, ChatEvent, Engine } from "../connection";
import type { BotWait } from "./botWaits";
import { Conversation } from "./Conversation";
import type { MessageText } from "./MessageText";
import * as chatHistory from "./useChatHistory";

let waits: readonly BotWait[] = [];
const rendered = new Set<string>();

vi.mock(import("./useBotWaits"), () => ({ useBotWaits: () => waits }));
vi.mock(import("./MessageText"), async (original) => {
  const { MessageText: Text } = await original();
  return {
    MessageText: (props: ComponentProps<typeof MessageText>) => {
      rendered.add(props.text);
      return <Text {...props} />;
    },
  };
});

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
let cursor = 0n;

function event(kind: string, text = "", botId = 1n): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    text,
    botId,
    actorId: 3n,
    sessionId: bot.sessionId,
  });
}

function wait(source: ChatEvent, change: Partial<BotWait> = {}): BotWait {
  return {
    handoff_id: 1,
    job_id: 21,
    source_bot_id: 1,
    target_bot_id: 2,
    target_session_id: 11,
    source_turn: Number(source.cursor),
    created_at_ms: 1,
    source_bot_name: "Scout",
    target_bot_name: "Mint",
    target_session_title: null,
    target_hidden: true,
    source_rewound: false,
    report_turn: null,
    ended_at_ms: null,
    state: "waiting",
    phase: "running",
    handoff_state: "open",
    reply_truncated: false,
    ...change,
  };
}

function engineWith(events: readonly ChatEvent[]): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Scout" });
}

function waitingLines() {
  return log().querySelectorAll<HTMLElement>('[data-slot="bot-waiting"]');
}

/** A reply split around a tool, as both the live log and history store it. */
function segmented() {
  const source = event("ai_started");
  const events = [
    source,
    event("ai_delta", "Before. "),
    event("ai_boundary", "8"),
    event("ai_tool", "/time"),
    event("result", "12:00"),
    event("ai_delta", "Asked Mint."),
    event("assistant", "Before. Asked Mint."),
  ];
  return { source, events };
}

beforeEach(() => {
  waits = [];
  cursor = 0n;
  rendered.clear();
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: media.includes("reduced-motion"),
    media,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
});

afterEach(async () => {
  vi.restoreAllMocks();
  await act(() => setLocale("en"));
});

describe("bot work below the turn that asked", () => {
  it("groups targets into one quiet line below the last segment, not matching words", () => {
    const question = event(
      "user",
      "Mint and Berry are names, not turn anchors.",
    );
    const { source, events } = segmented();
    waits = [
      wait(source),
      wait(source, { job_id: 22, target_bot_id: 3, target_bot_name: "Berry" }),
      wait(source, {
        job_id: 23,
        target_bot_id: 4,
        target_bot_name: "Gone",
        handoff_state: "cancelled",
      }),
      wait(source, {
        job_id: 24,
        target_bot_id: 5,
        target_bot_name: "Rewound",
        source_rewound: true,
      }),
    ];
    render(
      <Conversation engine={engineWith([question, ...events])} bot={bot} />,
    );
    const row = within(log()).getByText("Asked Mint.").closest("li");
    expect(waitingLines()).toHaveLength(1);
    expect(waitingLines()[0]).toHaveTextContent(
      "Waiting for Mint and Berry to reply",
    );
    expect(row).toContainElement(waitingLines()[0] ?? null);
    expect(
      within(log()).getByText("Before.").closest("li"),
    ).not.toContainElement(waitingLines()[0] ?? null);
    expect(log()).not.toHaveTextContent("Gone");
    expect(log()).not.toHaveTextContent("Rewound");
  });

  it.each(["done", "failed", "cancelled"] as const)(
    "removes the line when waiting becomes %s, keeping the message",
    (state) => {
      const { source, events } = segmented();
      waits = [wait(source)];
      const engine = engineWith(events);
      const { rerender } = render(<Conversation engine={engine} bot={bot} />);
      expect(waitingLines()).toHaveLength(1);
      waits = [wait(source, { state, phase: state })];
      rerender(<Conversation engine={{ ...engine }} bot={bot} />);
      expect(waitingLines()).toHaveLength(0);
      expect(within(log()).getByText("Asked Mint.")).toBeInTheDocument();
    },
  );

  it.each([
    [false, false],
    [true, false],
    [false, true],
    [true, true],
  ])(
    "shows wordless turns only as status (tools: %s, completed: %s)",
    (tools, completed) => {
      const source = event("ai_started");
      const events = [source];
      if (tools)
        events.push(event("ai_tool", "/time"), event("result", "12:00"));
      if (completed) events.push(event("assistant"));
      const next = event("user", "Continue after the delegation.");
      waits = [wait(source)];
      render(<Conversation engine={engineWith([...events, next])} bot={bot} />);
      const line = waitingLines()[0];
      expect(line).toHaveTextContent("Waiting for Mint to reply");
      expect(log().querySelector('[data-slot="reply-waiting"]')).toBeNull();
      expect(line?.closest("li")?.querySelector("button")).toBeNull();
      expect(
        (line?.compareDocumentPosition(
          within(log()).getByText("Continue after the delegation."),
        ) ?? 0) & Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
    },
  );

  it("keeps concurrent bots' statuses with their own source turns", () => {
    const scout = event("ai_started");
    const guest = event("ai_started", "", 4n);
    const events = [
      scout,
      guest,
      event("ai_delta", "Scout asked for layout help."),
      event("ai_delta", "Guest asked for copy help.", 4n),
      event("assistant", "Scout asked for layout help."),
      event("assistant", "Guest asked for copy help.", 4n),
    ];
    waits = [
      wait(scout),
      wait(guest, {
        job_id: 22,
        source_bot_id: 4,
        target_bot_id: 3,
        target_bot_name: "Berry",
      }),
    ];
    render(<Conversation engine={engineWith(events)} bot={bot} />);
    const scoutRow = within(log())
      .getByText("Scout asked for layout help.")
      .closest("li");
    const guestRow = within(log())
      .getByText("Guest asked for copy help.")
      .closest("li");
    expect(waitingLines()).toHaveLength(2);
    expect(scoutRow).toHaveTextContent("Waiting for Mint to reply");
    expect(scoutRow).not.toHaveTextContent("Waiting for Berry");
    expect(guestRow).toHaveTextContent("Waiting for Berry to reply");
    expect(guestRow).not.toHaveTextContent("Waiting for Mint");
  });

  it("does not redraw old message text for a snapshot change or unrelated event", () => {
    const first = segmented();
    const second = segmented();
    waits = [wait(first.source)];
    const engine = engineWith([...first.events, ...second.events]);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    rendered.clear();
    waits = [wait(first.source, { target_bot_name: "Berry" })];
    rerender(<Conversation engine={{ ...engine }} bot={bot} />);
    // Only the row whose note changed may redraw its words.
    expect([...rendered]).toEqual(["Asked Mint."]);
    rendered.clear();
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...engine.events,
            { ...event("user", "Elsewhere"), sessionId: 99n },
          ],
        }}
        bot={bot}
      />,
    );
    expect([...rendered]).toEqual([]);

    const current = {
      ...engine,
      events: [
        ...engine.events,
        event("ai_started"),
        event("ai_delta", "A fresh"),
      ],
    };
    rerender(<Conversation engine={current} bot={bot} />);
    rendered.clear();
    rerender(
      <Conversation
        engine={{
          ...current,
          events: [...current.events, event("ai_delta", " reply.")],
        }}
        bot={bot}
      />,
    );
    expect([...rendered]).toEqual(["A fresh reply."]);
  });
});

describe("full replies below the reporting turn", () => {
  it("offers each truncated job once under the last report segment and only reads on open", async () => {
    const user = userEvent.setup();
    const source = segmented();
    const report = segmented();
    waits = [
      wait(source.source, {
        state: "done",
        phase: "done",
        handoff_state: "done",
        report_turn: Number(report.source.cursor),
        reply_truncated: true,
      }),
      wait(source.source, {
        job_id: 22,
        target_bot_id: 3,
        target_bot_name: "Berry",
        state: "done",
        phase: "done",
        handoff_state: "done",
        report_turn: Number(report.source.cursor),
        reply_truncated: true,
      }),
      wait(source.source, {
        job_id: 23,
        target_bot_name: "Short",
        state: "done",
        phase: "done",
        report_turn: Number(report.source.cursor),
      }),
    ];
    const engine = engineWith([...source.events, ...report.events]);
    engine.botReply = vi.fn<NonNullable<Engine["botReply"]>>(
      (_session, jobId, offset) =>
        Promise.resolve({
          job_id: jobId,
          target_bot_id: 2,
          target_bot_name: "Mint",
          text: "The complete original reply.",
          offset,
          next: null,
        }),
    );
    render(<Conversation engine={engine} bot={bot} />);
    const actions = log().querySelectorAll<HTMLButtonElement>(
      '[data-slot="bot-reply-action"]',
    );
    expect(actions).toHaveLength(2);
    const messages = within(log()).getAllByText("Asked Mint.");
    expect(
      messages[0]
        ?.closest("li")
        ?.querySelector('[data-slot="bot-reply-action"]'),
    ).toBeNull();
    expect(messages[1]?.closest("li")).toContainElement(actions[0] ?? null);
    expect(actions[0]).toHaveTextContent("Mint");
    expect(actions[1]).toHaveTextContent("Berry");
    expect(waitingLines()).toHaveLength(0);
    expect(engine.botReply).not.toHaveBeenCalled();
    const action = actions[0];
    if (action === undefined) throw new Error("Missing full-reply action");
    await user.click(action);
    expect(
      await screen.findByText("The complete original reply."),
    ).toBeInTheDocument();
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("anchors snapshots in loaded history, without displaying newer report actions", () => {
    const old = segmented();
    const newer = segmented();
    waits = [
      wait(old.source),
      wait(old.source, {
        job_id: 22,
        state: "done",
        phase: "done",
        report_turn: Number(newer.source.cursor),
        reply_truncated: true,
      }),
    ];
    vi.spyOn(chatHistory, "useChatHistory").mockReturnValue({
      events: old.events,
      older: false,
      olderCursor: old.events[0]?.cursor ?? null,
      newer: true,
      full: false,
      loading: null,
      failed: null,
      loadOlder: vi.fn(),
      loadNewer: vi.fn(),
      jumpToLatest: vi.fn(),
      revision: 0n,
    });
    render(<Conversation engine={engineWith(newer.events)} bot={bot} />);
    expect(waitingLines()).toHaveLength(1);
    expect(log().querySelector('[data-slot="bot-reply-action"]')).toBeNull();
  });

  it("offers a completed original even when the report turn had no words", () => {
    const source = event("ai_started");
    const ended = event("assistant");
    const report = event("ai_started");
    const events = [source, ended, report, event("assistant")];
    waits = [
      wait(source, {
        state: "done",
        phase: "done",
        report_turn: Number(report.cursor),
        reply_truncated: true,
      }),
    ];
    render(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(
      log().querySelectorAll('[data-slot="bot-reply-action"]'),
    ).toHaveLength(1);
    expect(log().querySelector('[data-slot="reply-waiting"]')).toBeNull();
    const status = log().querySelector('[data-slot="bot-wait-status"]');
    expect(status).toHaveTextContent("Mint");
    expect(status?.querySelector("time")).toBeNull();
    expect(status?.querySelector('[aria-haspopup="menu"]')).toBeNull();
  });
});

describe("applied compaction", () => {
  it("adds one localized separator with its explanation and preserves older messages", async () => {
    const older = event("user", "The earlier conversation stays readable.");
    const engine = engineWith([older]);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(log().querySelector('[data-slot="context-compacted"]')).toBeNull();
    rerender(
      <Conversation
        engine={{
          ...engine,
          events: [
            ...engine.events,
            event("context_compacted"),
            event("user", "The next question."),
          ],
        }}
        bot={bot}
      />,
    );
    const marker = within(log()).getByRole("separator", {
      name: "Context compacted. Chat history is unchanged.",
    });
    expect(marker).toHaveTextContent("Context compacted");
    expect(marker).toHaveAttribute(
      "title",
      "The context for the next reply was shortened. Your chat history is unchanged.",
    );
    expect(
      log().querySelectorAll('[data-slot="context-compacted"]'),
    ).toHaveLength(1);
    expect(
      within(log()).getByText("The earlier conversation stays readable."),
    ).toBeInTheDocument();
    expect(within(log()).getByText("The next question.")).toBeInTheDocument();
    await act(() => setLocale("ko"));
    expect(marker).toHaveTextContent("맥락을 압축했어요");
    expect(marker).toHaveAttribute(
      "title",
      "다음 답장에 쓰는 맥락을 압축했어요. 대화 기록은 그대로예요.",
    );
  });
});
