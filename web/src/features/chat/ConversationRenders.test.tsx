import { create } from "@bufbuild/protobuf";
import { render, screen, within } from "@testing-library/react";
import { fromMarkdown } from "mdast-util-from-markdown";
import type { ComponentProps } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { Conversation } from "./Conversation";
import type { MessageText } from "./MessageText";
import type { ToolCallGroup } from "./ToolCall";
import * as chatHistory from "./useChatHistory";

/** What rendered since last cleared: each message's text, each group's size. */
const rendered = new Set<string>();

vi.mock(import("mdast-util-from-markdown"), { spy: true });

vi.mock(import("./MessageText"), async (importOriginal) => {
  const { MessageText: Text } = await importOriginal();
  return {
    MessageText: (props: ComponentProps<typeof MessageText>) => {
      rendered.add(props.text);
      return <Text {...props} />;
    },
  };
});

vi.mock(import("./ToolCall"), async (importOriginal) => {
  const { ToolCallGroup: Group, ...rest } = await importOriginal();
  return {
    ...rest,
    ToolCallGroup: (props: ComponentProps<typeof ToolCallGroup>) => {
      rendered.add(`calls: ${props.tools.length.toString()}`);
      return <Group {...props} />;
    },
  };
});

const SESSION = 50n;
const lead: Bot = { id: 1, name: "Scout", sessionId: SESSION };
const bots: readonly Bot[] = [
  { ...lead, sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 11n },
];
const crew: ChatRoom = {
  id: 50,
  botId: 1,
  members: [1, 2],
  title: "Launch crew",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
};

let cursor = 0n;

function event(kind: string, text = "", approvalId = 0n): ChatEvent {
  cursor += 1n;
  return create(EventSchema, {
    cursor,
    kind,
    text,
    approvalId,
    botId: 1n,
    sessionId: SESSION,
    actorId: 3n,
  });
}

/** Whole turns, each a question, a tool call, and an answer. */
function turns(count: number): readonly ChatEvent[] {
  return Array.from({ length: count }, (_, index) => {
    const turn = index.toString();
    return [
      event("user", index === 0 ? "@Ada question 0" : `Question ${turn}`),
      event("ai_started"),
      event("ai_tool", "/nodes list"),
      event("result", "ok"),
      event("assistant", `**Answer** ${turn}`),
    ];
  }).flat();
}

/** The page as the client publishes it: another engine and room each time. */
function open(log: readonly ChatEvent[]) {
  const actions = {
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
  const view = (events: readonly ChatEvent[], known: readonly Bot[]) => {
    const engine: Engine = {
      status: "online",
      error: null,
      deviceId: 3n,
      key: "",
      bots: known,
      nodes: [],
      defaultBrowser: false,
      devices: [],
      events,
      ...actions,
    };
    const room = { ...crew, activity: Number(events.at(-1)?.cursor ?? 0n) };
    return <Conversation engine={engine} bot={lead} room={room} />;
  };
  let events = log;
  let known = bots;
  const { rerender } = render(view(events, known));
  const show = () => {
    rendered.clear();
    vi.mocked(fromMarkdown).mockClear();
    rerender(view(events, known));
    return {
      rendered: [...rendered],
      parses: vi.mocked(fromMarkdown).mock.calls.length,
    };
  };
  return {
    /** Logs an event and returns what the page did for it. */
    log: (kind: string, text?: string, approvalId?: bigint) => {
      events = [...events, event(kind, text, approvalId)];
      return show();
    },
    /** An older page joins above the messages already being read. */
    prepend: (older: readonly ChatEvent[]) => {
      events = [...older, ...events];
      return show();
    },
    /** Reads the bots again, as other objects, `ada` the second's name. */
    rename: (ada: string) => {
      known = known.map((bot) => ({
        ...bot,
        name: bot.id === 2 ? ada : bot.name,
      }));
      return show();
    },
  };
}

beforeEach(() => {
  cursor = 0n;
  rendered.clear();
  // Words show as they come, not paced over frames.
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: media.includes("reduced-motion"),
    media,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
});

describe("what one event of a group chat renders", () => {
  it("parses only the older messages of a prepend and keeps the rows being read", () => {
    const earlier = [
      event("user", "An earlier question"),
      event("ai_started"),
      event("assistant", "An earlier answer"),
    ];
    const current = turns(20);
    let held: chatHistory.ChatHistoryWindow = {
      events: current,
      older: true,
      olderCursor: current[0]?.cursor ?? null,
      newer: false,
      full: true,
      loading: null,
      failed: null,
      revision: 0n,
      loadOlder: vi.fn(),
      loadNewer: vi.fn(),
      jumpToLatest: vi.fn(),
    };
    vi.spyOn(chatHistory, "useChatHistory").mockImplementation(() => held);
    const page = open(current);
    const retained = screen.getByText("Question 19");
    held = {
      ...held,
      events: [...earlier, ...current],
      olderCursor: earlier[0]?.cursor ?? null,
      newer: true,
    };
    expect(page.prepend(earlier)).toEqual({
      rendered: ["An earlier question", "An earlier answer"],
      parses: 2,
    });
    expect(screen.getByText("Question 19")).toBe(retained);
  });

  it("is only the reply it goes on with, never the messages before", () => {
    const page = open(turns(20));
    // Each question and answer; their calls are all the same to look at.
    expect(rendered.size).toBe(41);
    expect(page.log("user", "And now?")).toEqual({
      rendered: ["And now?"],
      parses: 1,
    });
    expect(page.log("ai_started").parses).toBe(0);
    expect(page.log("ai_delta", "Let me ")).toEqual({
      rendered: ["Let me "],
      parses: 1,
    });
    expect(page.log("ai_delta", "look.")).toEqual({
      rendered: ["Let me look."],
      parses: 1,
    });

    // The words close above the step that follows them.
    expect(page.log("ai_tool", "/shell status")).toEqual({
      rendered: ["Let me look.", "calls: 1"],
      parses: 0,
    });
    expect(page.log("result", "Command succeeded")).toEqual({
      rendered: ["calls: 1"],
      parses: 0,
    });
    expect(page.log("ai_delta", "All ")).toEqual({
      rendered: ["All "],
      parses: 1,
    });
    expect(page.log("assistant", "Let me look.All done.")).toEqual({
      rendered: ["All done."],
      parses: 1,
    });
    expect(
      within(screen.getByRole("log")).getByText("All done."),
    ).toBeInTheDocument();
  });

  it("takes a renamed member in everywhere, and parses only its mentions", () => {
    const page = open(turns(20));
    const log = within(screen.getByRole("log"));
    expect(log.getByText("To Ada")).toBeInTheDocument();
    expect(log.getByText("@Ada")).toHaveClass("mention-highlight");

    // The same names read again are nothing new.
    expect(page.rename("Ada")).toEqual({ rendered: [], parses: 0 });

    // The old name in the text names nobody now, so it is no mention.
    expect(page.rename("Bea").parses).toBe(1);
    expect(log.queryByText("To Ada")).toBeNull();
    expect(log.queryByText("@Ada")).toBeNull();
    expect(log.getByText("@Ada question 0")).toBeInTheDocument();
  });

  it("shows an approval, its decision, and the end of its turn at once", () => {
    const page = open(turns(3));
    const log = within(screen.getByRole("log"));
    page.log("user", "Ship it");
    page.log("ai_started");
    page.log("approval_requested", "/run make deploy", 7n);
    expect(log.getByRole("button", { name: "Approve" })).toBeEnabled();

    expect(page.log("approval_approved", "", 7n)).toEqual({
      rendered: [],
      parses: 0,
    });
    expect(log.queryByRole("button", { name: "Approve" })).toBeNull();
    expect(log.getByText(/^Approved by you/u)).toBeInTheDocument();

    page.log("ai_cancelled");
    expect(log.getByText("Reply stopped by you")).toBeInTheDocument();
  });
});

describe("what the account's bots render of a one-to-one chat", () => {
  it("is nothing while they read the same, and no message again for a new one", () => {
    const own: Bot = { id: 1, name: "Scout", sessionId: SESSION };
    const events = turns(5);
    const engine = (known: readonly Bot[]): Engine => ({
      status: "online",
      error: null,
      deviceId: 3n,
      key: "",
      bots: known,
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
    });
    const { rerender } = render(
      <Conversation engine={engine(bots)} bot={own} />,
    );
    rendered.clear();
    vi.mocked(fromMarkdown).mockClear();
    rerender(
      <Conversation
        engine={engine(bots.map((bot) => ({ ...bot })))}
        bot={own}
      />,
    );
    expect(rendered.size).toBe(0);
    rerender(
      <Conversation
        engine={engine([...bots, { id: 3, name: "Bea", sessionId: 12n }])}
        bot={own}
      />,
    );
    expect(fromMarkdown).not.toHaveBeenCalled();
  });
});
