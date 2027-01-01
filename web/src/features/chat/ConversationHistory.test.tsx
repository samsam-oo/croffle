import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, Engine } from "../connection";
import type { AskRequest } from "./asking/types";
import type { AskingView } from "./asking/useAsking";
import { Conversation } from "./Conversation";
import * as chatHistory from "./useChatHistory";

const fake: {
  current: chatHistory.ChatHistoryWindow | null;
  /** The message the history was last asked for. */
  target: bigint | null | undefined;
} = { current: null, target: null };

const SELF = 3n;
const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
/** Every entry of the simulated layout is this tall, in pixels. */
const ROW = 100;
/** The simulated log shows this many pixels. */
const VIEW = 300;

function event(
  cursor: bigint,
  kind: string,
  fields: { text?: string; approvalId?: bigint } = {},
): ChatEvent {
  return create(EventSchema, {
    cursor,
    kind,
    botId: 1n,
    sessionId: bot.sessionId,
    text: fields.text ?? "",
    approvalId: fields.approvalId ?? 0n,
    actorId: SELF,
  });
}

/** User messages with cursors `from` through `to`. */
function messages(from: number, to: number): ChatEvent[] {
  const events: ChatEvent[] = [];
  for (let cursor = from; cursor <= to; cursor += 1) {
    events.push(
      event(BigInt(cursor), "user", { text: `message ${String(cursor)}` }),
    );
  }
  return events;
}

/** `events` logged on December `day` of 2026, local time, a minute apart. */
function on(day: number, events: ChatEvent[]): ChatEvent[] {
  for (const [index, event] of events.entries()) {
    event.createdAtMs = BigInt(new Date(2026, 11, day, 12, index).getTime());
  }
  return events;
}

function engineWith(events: readonly ChatEvent[] = []): Engine {
  return {
    status: "online",
    error: null,
    deviceId: SELF,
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

/** A fresh socket replay and the session pages on either side of a cursor. */
function replay(events: ChatEvent[]) {
  const { PAGE } = chatHistory;
  const tail = events.slice(-100);
  let requests = 0;
  const engine: Engine = {
    ...engineWith(tail),
    tail: tail[0]?.cursor ?? 0n,
    history: (_session, page) => {
      requests += 1;
      if (requests > Math.ceil(events.length / PAGE) + 2) {
        throw new Error("History kept paging without a reader");
      }
      // Cursors start at one and all belong to this session.
      const end =
        "before" in page ? Number(page.before) - 1 : Number(page.after) + PAGE;
      return Promise.resolve({
        events: events.slice(Math.max(0, end - PAGE), end),
        more: "before" in page ? end > PAGE : end < events.length,
      });
    },
  };
  return { engine, requests: () => requests };
}

function appendCalls(events: ChatEvent[], count: number) {
  for (let call = 0; call < count; call += 1) {
    const cursor = BigInt(events.length + 1);
    events.push(
      event(cursor, "ai_tool", { text: "/time" }),
      event(cursor + 1n, "result", { text: "12:00" }),
    );
  }
}

/** Only tests that supply a window replace the real history hook. */
function history(change: Partial<chatHistory.ChatHistoryWindow>) {
  const loaded: chatHistory.ChatHistoryWindow = {
    events: [],
    older: false,
    newer: false,
    full: false,
    loading: null,
    failed: null,
    loadOlder: vi.fn(),
    loadNewer: vi.fn(),
    jumpToLatest: vi.fn(),
    revision: 0n,
    ...fake.current,
    olderCursor:
      change.events === undefined
        ? (fake.current?.olderCursor ?? null)
        : (change.events[0]?.cursor ?? null),
    ...change,
  };
  fake.current = loaded;
  vi.spyOn(chatHistory, "useChatHistory").mockImplementation((...args) => {
    fake.target = args[3];
    return loaded;
  });
  return loaded;
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Scout" });
}

function rows(): number {
  return log().querySelector("ol")?.children.length ?? 0;
}

/** The dates the log shows between days, as `YYYY-MM-DD`. */
function dayDates(): (string | null)[] {
  return Array.from(log().querySelectorAll("ol > li > time"), (time) =>
    time.getAttribute("datetime"),
  );
}

const RUNWAY = '[data-slot="history-runway"]';

function runwayHeight(scroller: Element) {
  return scroller.querySelector(RUNWAY)?.getBoundingClientRect().height ?? 0;
}

/** Distance into the loaded messages; negative above the first one. */
function readingTop() {
  const scroller = log();
  return scroller.scrollTop - runwayHeight(scroller);
}

/** Scrolls relative to the first loaded entry, firing the scroll event. */
function scrollTo(top: number) {
  const scroller = log();
  scroller.scrollTop = runwayHeight(scroller) + top;
  fireEvent.scroll(scroller);
}

/** The first entry at least partly in view. */
function firstShown(): HTMLElement | null {
  const index = Math.max(0, Math.floor(readingTop() / ROW));
  return log().querySelector<HTMLElement>(
    `ol > li:nth-child(${String(index + 1)})`,
  );
}

/** Lets the earlier rows of a long chat join its latest; needs fake timers. */
function joinRows() {
  const list = log().querySelector("ol");
  let before: number | undefined;
  do {
    before = list?.children.length;
    act(() => {
      vi.advanceTimersByTime(300);
    });
  } while (list?.children.length !== before);
}

/** How much the last entry is taller than ROW, as when a reply wraps. */
let grown = 0;
/** How far below their places a glide draws the rows in view. */
let drawn = 0;
let resized: (() => void)[] = [];

/** Says that a watched element has another size. */
function resizeSeen() {
  act(() => {
    for (const notify of resized) {
      notify();
    }
  });
}

function watchSizes() {
  resized = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      readonly #notify: () => void;
      constructor(notify: () => void) {
        this.#notify = notify;
      }
      observe() {
        if (!resized.includes(this.#notify)) {
          resized.push(this.#notify);
        }
      }
      disconnect() {
        resized = resized.filter((notify) => notify !== this.#notify);
      }
    },
  );
}

/**
 * Lays the log out as a stack of ROW-high entries in a VIEW-high scroller
 * that clamps its scroll position, as a browser would.
 */
beforeEach(() => {
  fake.current = null;
  grown = 0;
  drawn = 0;
  const tops = new WeakMap<Element, number>();
  const isLog = (element: Element) => element.getAttribute("role") === "log";
  const height = (element: Element) =>
    isLog(element)
      ? Math.max(
          VIEW,
          runwayHeight(element) +
            (element.querySelector("ol")?.children.length ?? 0) * ROW +
            grown,
        )
      : 0;
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(
    function (this: Element) {
      return height(this);
    },
  );
  vi.spyOn(Element.prototype, "clientHeight", "get").mockImplementation(
    function (this: Element) {
      return isLog(this) ? VIEW : 0;
    },
  );
  vi.spyOn(Element.prototype, "scrollTop", "get").mockImplementation(function (
    this: Element,
  ) {
    return tops.get(this) ?? 0;
  });
  vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(function (
    this: Element,
    value: number,
  ) {
    const range = height(this) - this.clientHeight;
    tops.set(this, Math.max(0, Math.min(value, range)));
  });
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      const scroller = this.closest('[role="log"]');
      const index =
        this.tagName === "LI" && this.parentElement?.tagName === "OL"
          ? Array.prototype.indexOf.call(this.parentElement.children, this)
          : -1;
      let top = 0;
      let size = 0;
      if (scroller !== null && this.matches(RUNWAY)) {
        top = -scroller.scrollTop;
        size = scroller.clientHeight * 0.75;
      } else if (scroller !== null && index !== -1) {
        // A thread shorter than the view stands at its bottom.
        const count = this.parentElement?.children.length ?? 0;
        top =
          runwayHeight(scroller) +
          Math.max(0, VIEW - count * ROW - grown) +
          index * ROW -
          scroller.scrollTop +
          drawn;
        size = index === count - 1 ? ROW + grown : ROW;
      }
      return {
        x: 0,
        y: top,
        top,
        bottom: top + size,
        left: 0,
        right: 0,
        width: 0,
        height: size,
        toJSON: () => ({}),
      };
    },
  );
});

afterEach(() => {
  vi.useRealTimers();
});

describe("Conversation history", () => {
  it("prefetches a screen ahead and keeps paging on an uninterrupted upward scroll", () => {
    const loaded = history({ events: messages(101, 110), older: true });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    // Neither opening the chat nor its own initial scroll requests a page.
    expect(readingTop()).toBe(10 * ROW - VIEW);
    fireEvent.scroll(log());
    expect(loaded.loadOlder).not.toHaveBeenCalled();

    scrollTo(2 * VIEW);
    expect(loaded.loadOlder).not.toHaveBeenCalled();
    scrollTo(VIEW);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    scrollTo(20);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    expect(firstShown()).toHaveTextContent("message 101");

    history({ loading: "older" });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(screen.getByText("Loading earlier messages")).toBeInTheDocument();

    // The page comes in above: the message read stays where it was.
    history({ events: messages(96, 110), loading: null });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(rows()).toBe(15);
    expect(readingTop()).toBe(5 * ROW + 20);
    expect(firstShown()).toHaveTextContent("message 101");
    expect(screen.queryByText("Loading earlier messages")).toBeNull();

    // The browser reports the correction, then momentum carries us right
    // back to the top, without an intervening scroll away from it.
    fireEvent.scroll(log());
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    scrollTo(10);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(2);

    // A page that adds very little must not start a loop on its own.
    history({ events: messages(95, 110) });
    rerender(<Conversation engine={engine} bot={bot} />);
    fireEvent.scroll(log());
    expect(readingTop()).toBe(ROW + 10);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(2);
  });

  it("reveals an expensive older page without restarting entrance or moving the message being read", () => {
    vi.useFakeTimers();
    const current = messages(101, 110);
    const loaded = history({ events: current, older: true });
    const engine = engineWith(current);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    scrollTo(20);
    const retained = firstShown();
    expect(retained).toHaveTextContent("message 101");
    const before = retained?.getBoundingClientRect().top;

    const earlier = messages(61, 100);
    for (const event of earlier) {
      event.text = event.text.padEnd(4000, ".");
    }
    const oldest = "message 61".padEnd(4000, ".");
    history({ events: [...earlier, ...current], newer: true });
    rerender(<Conversation engine={engine} bot={bot} />);
    // Paging away from the live tail must not bypass the render budget.
    expect(screen.queryByText(oldest)).toBeNull();
    expect(firstShown()).toBe(retained);
    expect(retained?.getBoundingClientRect().top).toBe(before);
    for (let frame = 0; frame < 20; frame += 1) {
      fireEvent.wheel(log());
      void act(() => vi.advanceTimersByTime(16));
      expect(firstShown()).toBe(retained);
      expect(retained?.getBoundingClientRect().top).toBe(before);
    }
    expect(screen.getByText(oldest)).toBeInTheDocument();
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
  });

  it("scrolls past the first message while waiting and fills that space at the latest reading position", async () => {
    vi.useFakeTimers();
    const { engine, requests } = replay(messages(1, 145));
    render(<Conversation engine={engine} bot={bot} />);
    joinRows();
    expect(requests()).toBe(0);
    scrollTo(VIEW);
    expect(requests()).toBe(1);

    // Move into the space above message 46 before the promise settles.
    scrollTo(0);
    const first = firstShown();
    expect(first).toHaveTextContent("message 46");
    expect(first).toBeVisible();
    expect(log()).not.toHaveAttribute("aria-busy", "true");
    expect(screen.queryByText("Loading messages")).toBeNull();
    expect(first?.getBoundingClientRect().top).toBe(0);
    const scroller = log();
    scroller.scrollTop -= 60;
    fireEvent.scroll(scroller);
    expect(first?.getBoundingClientRect().top).toBe(60);
    expect(requests()).toBe(1);

    // The response beats the next scroll event, not the movement itself.
    scroller.scrollTop -= 65;
    expect(first?.getBoundingClientRect().top).toBe(125);
    await act(() => Promise.resolve());
    expect(firstShown()).toHaveTextContent("message 44");
    expect(readingTop()).toBe(chatHistory.PAGE * ROW - 125);
    expect(requests()).toBe(1);

    // The final page also removes the extra space, without moving message 6.
    scrollTo(-75);
    expect(requests()).toBe(2);
    await act(() => Promise.resolve());
    expect(scroller.scrollTop).toBe(5 * ROW - 75);
    expect(firstShown()).toHaveTextContent("message 5");
    scrollTo(-VIEW);
    expect(scroller.scrollTop).toBe(0);
    expect(firstShown()).toHaveTextContent("message 1");
    expect(requests()).toBe(2);
  });

  it("opens a long chat with its latest messages, and the earlier ones join without moving the view", () => {
    vi.useFakeTimers();
    const { engine, requests } = replay(messages(1, 145));
    render(<Conversation engine={engine} bot={bot} />);
    expect(rows()).toBeLessThan(40);
    expect(log().scrollTop).toBe(log().scrollHeight - VIEW);
    expect(screen.getByText("message 145")).toBeInTheDocument();

    scrollTo(550);
    const read = firstShown();
    const text = read?.textContent;
    expect(read?.getBoundingClientRect().top).toBe(-50);
    joinRows();
    expect(rows()).toBe(100);
    expect(firstShown()).toBe(read);
    expect(read).toHaveTextContent(text ?? "");
    expect(read?.getBoundingClientRect().top).toBe(-50);
    // Rows that were loaded all along take no page.
    expect(requests()).toBe(0);
  });

  it("lets no earlier message join while the page is in use", () => {
    vi.useFakeTimers();
    const { engine } = replay(messages(1, 145));
    render(<Conversation engine={engine} bot={bot} />);
    const opened = rows();
    for (let press = 0; press < 5; press += 1) {
      fireEvent.pointerDown(log());
      act(() => {
        vi.advanceTimersByTime(300);
      });
    }
    expect(rows()).toBe(opened);
    act(() => {
      vi.advanceTimersByTime(300);
    });
    joinRows();
    expect(rows()).toBe(100);
  });

  it("has the earlier messages of a long chat for a reader who scrolls up at once", () => {
    vi.useFakeTimers();
    const { engine, requests } = replay(messages(1, 145));
    render(<Conversation engine={engine} bot={bot} />);
    for (const cursor of [136, 116, 96]) {
      // No first message ends the way up while there are more.
      expect(log().querySelector(RUNWAY)).not.toBeNull();
      scrollTo(0);
      const read = screen.getByText(`message ${String(cursor)}`);
      expect(firstShown()).toContainElement(read);
      expect(readingTop()).toBe(20 * ROW);
    }
    expect(requests()).toBe(0);
  });

  it("never pulls back a reader still scrolling when a page is asked for or a message comes in below", () => {
    const loaded = history({ events: messages(101, 110), older: true });
    const { rerender } = render(
      <Conversation engine={engineWith(loaded.events)} bot={bot} />,
    );
    scrollTo(150);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);

    // The scroll goes on before its next event; asking renders the same
    // messages anew.
    log().scrollTop -= 70;
    history({ events: messages(101, 110), loading: "older" });
    rerender(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
    expect(readingTop()).toBe(80);

    log().scrollTop -= 60;
    const events = messages(101, 111);
    history({ events });
    rerender(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(readingTop()).toBe(20);
    fireEvent.scroll(log());

    // The page itself still keeps the message read in place.
    history({ events: messages(96, 111), loading: null });
    rerender(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(readingTop()).toBe(5 * ROW + 20);
    expect(firstShown()).toHaveTextContent("message 101");
  });

  it("keeps the reading place while live messages trim the oldest", () => {
    const loaded = history({ events: messages(101, 110), older: true });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    scrollTo(450);
    expect(firstShown()).toHaveTextContent("message 105");

    // A live message comes in; the window drops its two oldest.
    const events = messages(103, 111);
    history({ events });
    rerender(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(firstShown()).toHaveTextContent("message 105");
    expect(readingTop()).toBe(250);
  });

  it("dates an older page of the day before and keeps the reading place", () => {
    const loaded = history({ events: on(20, messages(101, 110)), older: true });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(dayDates()).toEqual([]);

    scrollTo(20);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    expect(firstShown()).toHaveTextContent("message 101");

    // The page and the date above the first message of the next day both
    // come in above: the message read stays where it was.
    history({
      events: [...on(19, messages(96, 100)), ...on(20, messages(101, 110))],
    });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(dayDates()).toEqual(["2026-12-20"]);
    expect(rows()).toBe(16);
    expect(readingTop()).toBe(6 * ROW + 20);
    expect(firstShown()).toHaveTextContent("message 101");
  });

  it("drops a date once trimming leaves its day first, keeping the reading place", () => {
    const loaded = history({
      events: [...on(19, messages(96, 100)), ...on(20, messages(101, 110))],
      older: true,
    });
    const { rerender } = render(
      <Conversation engine={engineWith(loaded.events)} bot={bot} />,
    );
    expect(rows()).toBe(16);
    scrollTo(1050);
    expect(firstShown()).toHaveTextContent("message 105");

    // Live messages trim the oldest, the whole day before among them.
    const events = on(20, messages(103, 111));
    history({ events });
    rerender(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(dayDates()).toEqual([]);
    expect(firstShown()).toHaveTextContent("message 105");
    expect(readingTop()).toBe(250);
  });

  it("fills a short log from above, one page at a time, and stops at the start", () => {
    const loaded = history({ events: messages(101, 102), older: true });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);

    // Nothing changed yet: the same view does not ask again.
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);

    history({ events: messages(98, 102), older: false });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    expect(rows()).toBe(5);
  });

  it("recovers the question and split reply across folded pages without losing the latest turn", async () => {
    const events: ChatEvent[] = [];
    const append = (kind: string, text = "") => {
      events.push(event(BigInt(events.length + 1), kind, { text }));
    };
    for (let turn = 0; turn < 40; turn += 1) {
      append("user", `Question ${String(turn)}`);
      append("ai_started");
      append("assistant", `Answer ${String(turn)}`);
    }

    const intro = "Checking 𝑡 now.";
    const outro = "The checks are complete.";
    append("user", "Can you compare the clocks?");
    append("ai_started");
    appendCalls(events, 7);
    append("ai_delta", intro);
    append("ai_boundary", String(intro.length));
    appendCalls(events, 146);
    append("assistant", intro + outro);
    append("user", "Do they agree?");
    append("ai_started");
    append("ai_delta", "Yes.");
    append("assistant", "Yes.");

    const { engine, requests } = replay(events);
    render(<Conversation engine={engine} bot={bot} />);
    await act(() => Promise.resolve());

    const chat = within(log());
    const tail = [
      chat.getByText("Can you compare the clocks?"),
      chat.getByTitle("7 tool calls"),
      chat.getByText(intro),
      chat.getByTitle("146 tool calls"),
      chat.getByText(outro),
      chat.getByText("Do they agree?"),
      chat.getByText("Yes."),
    ];
    const entries = Array.from(log().querySelectorAll("ol > li")).slice(-7);
    for (const [index, item] of tail.entries()) {
      expect(entries[index]).toContainElement(item);
      expect(item).toBeVisible();
    }
    expect(log().scrollTop).toBe(log().scrollHeight - VIEW);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
    // The many unrelated older turns need not load to finish this reply.
    expect(chat.queryByText("Question 0")).toBeNull();
    const filled = requests();
    fireEvent.scroll(log());
    await act(() => Promise.resolve());
    expect(requests()).toBe(filled);
  });

  it("keeps the last reply below a folded run that takes more than a window, until the reader pages away", async () => {
    const events = [
      event(1n, "user", { text: "Check the time" }),
      event(2n, "ai_started"),
    ];
    appendCalls(events, 600);
    events.push(
      event(BigInt(events.length + 1), "assistant", { text: "Noon." }),
    );

    const { engine, requests } = replay(events);
    const jump = () => screen.queryByRole("button", { name: "Jump to latest" });
    render(<Conversation engine={engine} bot={bot} />);
    await act(() => Promise.resolve());

    const fills = requests();
    expect(log().scrollHeight).toBe(log().clientHeight);
    const calls = within(log()).getByTitle(/^\d+ tool calls\b/u);
    expect(calls.parentElement).not.toHaveAttribute("open");
    expect(within(log()).getByText("Noon.")).toBeVisible();
    expect(jump()).toBeNull();

    // No scrolling is possible. A deliberate move into the past leaves
    // newer messages unloaded even at the physical bottom of the log.
    fireEvent.click(
      screen.getByRole("button", { name: "Load earlier messages" }),
    );
    await act(() => Promise.resolve());
    expect(requests()).toBe(fills + 1);
    expect(log().scrollHeight).toBe(log().clientHeight);
    expect(within(log()).queryByText("Noon.")).toBeNull();
    expect(jump()).toBeVisible();

    // Paging back, without Jump or a scroll event, reaches the actual end.
    fireEvent.click(
      screen.getByRole("button", { name: "Load newer messages" }),
    );
    await act(() => Promise.resolve());
    expect(requests()).toBe(fills + 2);
    expect(within(log()).getByText("Noon.")).toBeVisible();
    expect(jump()).toBeNull();
  });

  it("offers a retry after a page fails, without asking again on its own", () => {
    const loaded = history({
      events: messages(101, 110),
      older: true,
      failed: "older",
    });
    render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not load earlier messages",
    );
    scrollTo(400);
    scrollTo(0);
    scrollTo(-VIEW);
    expect(firstShown()).toHaveTextContent("message 101");
    expect(firstShown()?.getBoundingClientRect().top).toBeLessThan(VIEW);
    expect(loaded.loadOlder).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "Retry loading earlier messages" }),
    );
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
  });

  it("pages toward the latest messages near the bottom and jumps back to them", () => {
    const loaded = history({ events: messages(101, 110), newer: true });
    render(<Conversation engine={engineWith(messages(301, 302))} bot={bot} />);

    scrollTo(300);
    expect(loaded.loadNewer).not.toHaveBeenCalled();
    scrollTo(650);
    expect(loaded.loadNewer).toHaveBeenCalledTimes(1);
    scrollTo(700);
    expect(loaded.loadNewer).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(loaded.jumpToLatest).toHaveBeenCalledTimes(1);
    expect(log()).toHaveFocus();
  });

  it("goes back to the latest messages without closing the keyboard", async () => {
    const loaded = history({ events: messages(101, 110), newer: true });
    render(<Conversation engine={engineWith(messages(301, 302))} bot={bot} />);
    scrollTo(300);
    const field = screen.getByRole("textbox", { name: "Message" });
    field.focus();
    const lost = vi.fn();
    field.addEventListener("blur", lost);
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(loaded.jumpToLatest).toHaveBeenCalledTimes(1);
    expect(field).toHaveFocus();
    expect(lost).not.toHaveBeenCalled();
  });

  it("steps once per edge in a full short log, even when another page leaves both ends in reach", () => {
    const loaded = history({
      events: messages(101, 104),
      full: true,
      older: true,
    });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    scrollTo(0);
    history({ events: messages(97, 100), newer: true });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    expect(loaded.loadNewer).not.toHaveBeenCalled();

    scrollTo(ROW);
    history({ events: messages(99, 102) });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadNewer).toHaveBeenCalledTimes(1);
    fireEvent.click(
      screen.getByRole("button", { name: "Load newer messages" }),
    );
    expect(loaded.loadNewer).toHaveBeenCalledTimes(2);
  });

  it("does not pull the reader back down when the whole scroll range is within follow slack", () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(
      4 * ROW - 30,
    );
    const loaded = history({
      events: messages(101, 104),
      full: true,
      older: true,
    });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(log().scrollTop).toBe(30);
    scrollTo(0);
    history({ events: messages(101, 104), loading: "older" });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(log().scrollTop).toBe(0);
    expect(firstShown()).toHaveTextContent("message 101");
  });

  it("follows a scroll back down while the earlier page loads, even within reach of both ends", () => {
    const loaded = history({
      events: messages(101, 104),
      full: true,
      older: true,
    });
    const engine = engineWith(loaded.events);
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(log().scrollTop).toBe(ROW);
    expect(loaded.loadOlder).not.toHaveBeenCalled();

    scrollTo(0);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
    history({ loading: "older" });
    rerender(<Conversation engine={engine} bot={bot} />);
    scrollTo(ROW);

    // The earlier page displaces the latest reply after the last scroll.
    history({ events: messages(97, 100), loading: null, newer: true });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(loaded.loadNewer).toHaveBeenCalledTimes(1);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);

    history({ events: loaded.events, newer: false });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(log().scrollTop).toBe(ROW);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
  });

  it("says at the log's edge that a message was not sent while it is out of view", () => {
    history({ events: messages(101, 110), newer: true });
    const failed = {
      id: 2n ** 62n,
      sessionId: bot.sessionId,
      text: "lunch?",
      images: [],
      imageCount: 0,
      sentAtMs: 0,
      state: "failed",
      problem: null,
    } as const;
    const view = (sessionId: bigint) => (
      <Conversation
        engine={{ ...engineWith(), pending: [{ ...failed, sessionId }] }}
        bot={bot}
      />
    );
    const { rerender } = render(view(77n));
    const notice = () => screen.queryByText("A message was not sent");
    expect(notice()).toBeNull();
    rerender(view(bot.sessionId));
    expect(notice()).toBeVisible();

    // Back at the latest messages, the message says so itself.
    history({ newer: false });
    rerender(view(bot.sessionId));
    scrollTo(10 * ROW);
    expect(notice()).toBeNull();
    expect(within(log()).getByRole("alert")).toHaveTextContent("Not sent");
    scrollTo(0);
    expect(notice()).toBeVisible();
  });

  it("opens the latest messages at their end once a jump has loaded them", () => {
    history({ events: messages(101, 110), newer: true });
    const engine = engineWith(messages(301, 302));
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));

    // The older messages stay meanwhile, also for a reader who scrolls.
    history({ loading: "newer" });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(rows()).toBe(10);
    scrollTo(300);

    history({ events: messages(293, 302), newer: false, loading: null });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(log().scrollTop).toBe(10 * ROW - VIEW);
    // The browser reports the move to the end.
    fireEvent.scroll(log());
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
  });

  it("goes on following a log that grew before the event of its own scrolling", () => {
    const loaded = history({ events: messages(101, 110) });
    const { rerender } = render(
      <Conversation engine={engineWith(loaded.events)} bot={bot} />,
    );
    expect(log().scrollTop).toBe(10 * ROW - VIEW);

    // The last entry grew by more than the view; the reader moved nothing.
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(
      10 * ROW + 2 * VIEW,
    );
    fireEvent.scroll(log());
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();

    const events = messages(101, 111);
    history({ events });
    rerender(<Conversation engine={engineWith(events)} bot={bot} />);
    expect(log().scrollTop).toBe(11 * ROW - VIEW);
  });

  it.each([
    ["just above the end", 20, 0],
    ["just back at the end", 0, 400],
  ])(
    "follows messages that come in before the event of a scroll to %s",
    (_where, above, before) => {
      const loaded = history({ events: messages(101, 110) });
      const { rerender } = render(
        <Conversation engine={engineWith(loaded.events)} bot={bot} />,
      );
      const end = 10 * ROW - VIEW;
      if (before > 0) scrollTo(end - before);
      log().scrollTop = end - above;
      const events = messages(101, 113);
      history({ events });
      rerender(<Conversation engine={engineWith(events)} bot={bot} />);
      expect(log().scrollTop).toBe(13 * ROW - VIEW);
    },
  );

  it("stops announcing a blank log as busy on failure and shows the first page after retry", async () => {
    const engine: Engine = {
      ...engineWith([{ ...event(2n, "user"), sessionId: 11n }]),
      tail: 2n,
      history: vi
        .fn()
        .mockRejectedValueOnce(new Error("Offline"))
        .mockResolvedValue({ events: messages(1, 1), more: false }),
    };
    render(<Conversation engine={engine} bot={bot} />);
    expect(log()).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Loading earlier messages")).toHaveRole("status");
    expect(screen.queryByText("No messages yet")).toBeNull();

    await act(() => Promise.resolve());
    expect(log()).not.toHaveAttribute("aria-busy", "true");
    expect(screen.queryByText("Loading earlier messages")).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not load earlier messages",
    );

    fireEvent.click(
      screen.getByRole("button", { name: "Retry loading earlier messages" }),
    );
    expect(log()).toHaveAttribute("aria-busy", "true");
    await act(() => Promise.resolve());
    expect(within(log()).getByText("message 1")).toBeVisible();
    expect(log()).not.toHaveAttribute("aria-busy", "true");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("calls a chat empty only once the log's replay is known", () => {
    const { engine } = replay([]);
    const { rerender } = render(
      <Conversation engine={{ ...engine, tail: null }} bot={bot} />,
    );
    expect(screen.queryByText("No messages yet")).toBeNull();
    expect(log()).toHaveAttribute("aria-busy", "true");
    expect(screen.getByText("Loading messages")).toHaveRole("status");

    rerender(<Conversation engine={engine} bot={bot} />);
    expect(log()).not.toHaveAttribute("aria-busy", "true");
    expect(screen.queryByText("Loading messages")).toBeNull();
    expect(screen.getByText("No messages yet")).toBeInTheDocument();
  });

  it("waits for a new chat's first message instead of calling it empty, until it may be lost", () => {
    history({});
    const engine = engineWith();
    const { rerender } = render(
      <Conversation engine={engine} bot={bot} compose />,
    );
    expect(screen.queryByText("No messages yet")).toBeNull();

    rerender(
      <Conversation
        engine={{ ...engine, error: "Too many requests." }}
        bot={bot}
        compose
      />,
    );
    expect(screen.getByText("No messages yet")).toBeInTheDocument();
    // Once said, it stays.
    rerender(<Conversation engine={engine} bot={bot} compose />);
    expect(screen.getByText("No messages yet")).toBeInTheDocument();
  });

  it("follows a reply waiting below its calls, unless the reader scrolled away", () => {
    const started = [...messages(101, 110), event(111n, "ai_started")];
    const show = (events: ChatEvent[]) => {
      history({ events });
      return <Conversation engine={engineWith(events)} bot={bot} />;
    };
    const { rerender } = render(show(started));
    expect(log().scrollTop).toBe(rows() * ROW - VIEW);

    // Each call comes in above the bubble, which stays in view at the end.
    const called = [...started, event(112n, "ai_tool", { text: "/time" })];
    rerender(show(called));
    expect(rows()).toBe(12);
    expect(log().scrollTop).toBe(12 * ROW - VIEW);
    expect(log().querySelector("ol")?.lastElementChild).toContainElement(
      log().querySelector<HTMLElement>('[data-slot="reply-waiting"]'),
    );

    // Read further up, more words and calls move nothing.
    scrollTo(450);
    expect(firstShown()).toHaveTextContent("message 105");
    rerender(
      show([
        ...called,
        event(113n, "result", { text: "12:00" }),
        event(114n, "ai_delta", { text: "It is noon." }),
        event(115n, "ai_tool", { text: "/schedule list" }),
      ]),
    );
    expect(rows()).toBe(14);
    expect(log().scrollTop).toBe(450);
    expect(firstShown()).toHaveTextContent("message 105");
  });

  it("shows a run of calls closed, and keeps it as the reader left it when older ones join it", () => {
    const later = [
      event(110n, "ai_tool", { text: "/schedule list" }),
      event(111n, "result", { text: "ok" }),
      event(112n, "assistant", { text: "Nothing today." }),
    ];
    const earlier = [
      event(108n, "ai_tool", { text: "/schedule now" }),
      event(109n, "result", { text: "ok" }),
      ...later,
    ];
    const earliest = [
      event(106n, "ai_tool", { text: "/nodes list" }),
      event(107n, "result", { text: "ok" }),
      ...earlier,
    ];
    const engine = engineWith(later);
    const show = (events: ChatEvent[], older: boolean) => {
      history({ events, older });
      return <Conversation engine={engine} bot={bot} />;
    };
    const line = (title: string) => within(log()).getByTitle(title);
    const { rerender } = render(show(later, true));
    expect(line("1 tool call").parentElement).not.toHaveAttribute("open");

    // Left alone it stays closed, only its count grows.
    rerender(show(earlier, true));
    expect(line("2 tool calls")).toHaveTextContent("2 tool calls");
    expect(line("2 tool calls").parentElement).not.toHaveAttribute("open");

    fireEvent.click(line("2 tool calls"));
    expect(line("2 tool calls").parentElement).toHaveAttribute("open");
    const schedules = within(log()).getByText("Listed schedules");
    expect(schedules).toBeVisible();
    rerender(show(earliest, true));
    expect(line("3 tool calls").parentElement).toHaveAttribute("open");
    expect(within(log()).getByText("Listed nodes")).toBeVisible();
    expect(schedules).toBeVisible();

    fireEvent.click(line("3 tool calls"));
    expect(schedules).not.toBeInTheDocument();
    rerender(
      show(
        [
          event(102n, "user", { text: "What is planned?" }),
          event(103n, "ai_started"),
          event(104n, "ai_tool", { text: "/time" }),
          event(105n, "result", { text: "12:00" }),
          ...earliest,
        ],
        false,
      ),
    );
    expect(line("4 tool calls").parentElement).not.toHaveAttribute("open");
    expect(within(log()).queryByText("Listed nodes")).toBeNull();
  });

  it("shows no reply waiting where an older page ends at a call", () => {
    history({
      events: [
        event(101n, "user", { text: "what time is it?" }),
        event(102n, "ai_started"),
        event(103n, "ai_delta", { text: "Checking." }),
        event(104n, "ai_boundary", { text: "9" }),
        event(105n, "ai_tool", { text: "/time" }),
      ],
      newer: true,
    });
    render(<Conversation engine={engineWith(messages(300, 301))} bot={bot} />);

    expect(screen.getByText("Checking.")).toBeInTheDocument();
    expect(within(log()).getByTitle(/^1 tool call\b/u)).toBeInTheDocument();
    expect(log().querySelector('[data-slot="reply-waiting"]')).toBeNull();
    // The reply went on past the page: no empty entry stands for it.
    expect(rows()).toBe(3);
  });

  it("shows older turns as they were while Stop follows the live reply", () => {
    history({
      events: [
        event(101n, "user", { text: "check the disk" }),
        event(102n, "ai_started"),
        event(103n, "approval_requested", {
          text: "fs.read /etc/hosts",
          approvalId: 7n,
        }),
        event(104n, "ai_delta", { text: "Reading" }),
      ],
      newer: true,
    });
    const live = [
      event(300n, "user", { text: "and now?" }),
      event(301n, "ai_started"),
      event(302n, "ai_delta", { text: "Working" }),
    ];
    render(<Conversation engine={engineWith(live)} bot={bot} />);

    // The approval was decided past what is loaded: it takes no decision.
    expect(screen.getByText("Approval requested")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    expect(
      screen.getByText("See newer messages for its decision"),
    ).toBeInTheDocument();
    // The old reply does not stream; the live one keeps its Stop.
    expect(log()).not.toHaveTextContent("replying");
    expect(screen.getByText("Replying")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Stop the reply" }),
    ).toBeEnabled();
  });

  it("keeps an older approval actionable while the live events still wait on it", () => {
    const requested = event(103n, "approval_requested", {
      text: "fs.read /etc/hosts",
      approvalId: 7n,
    });
    history({
      events: [event(101n, "user", { text: "check" }), requested],
      newer: true,
    });
    render(
      <Conversation
        engine={engineWith([requested, ...messages(200, 201)])}
        bot={bot}
      />,
    );

    expect(screen.getByText("Approval needed")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();
    expect(screen.getByText("Needs approval")).toBeInTheDocument();
  });
});

describe("Following a reply being written", () => {
  const LINE = 21;
  let reduced = false;
  /** The glide on its way, the same for each row it moves. */
  let glide: {
    readonly ys: readonly number[];
    readonly duration: number;
    readonly rows: {
      startTime: number | null;
      onfinish: (() => void) | null;
    }[];
  } | null = null;

  /** Shows a frame, the first of a glide without motion yet. */
  function frame() {
    for (const row of glide?.rows ?? []) row.startTime ??= performance.now();
    act(() => {
      vi.advanceTimersByTime(16);
    });
    if (glide !== null) {
      const { ys, duration, rows: moving } = glide;
      const began = moving[0]?.startTime ?? performance.now();
      const at = ((performance.now() - began) / duration) * (ys.length - 1);
      const from = ys[Math.floor(at)] ?? 0;
      drawn = from + ((ys[Math.ceil(at)] ?? 0) - from) * (at % 1);
      if (at >= ys.length - 1) {
        drawn = 0;
        glide = null;
        for (const { onfinish } of moving) onfinish?.();
      }
    }
    fireEvent.scroll(log());
  }

  function wrap() {
    grown += LINE;
    resizeSeen();
  }

  const end = () => log().scrollHeight - VIEW;
  const jump = () => screen.queryByRole("button", { name: "Jump to latest" });
  /** How far up what shows has moved in the view. */
  const seen = () => log().scrollTop - drawn;

  /** Opens a chat whose reply is on its way, at its end. */
  function open() {
    const { events } = history({
      events: [
        ...messages(101, 110),
        event(111n, "ai_started"),
        event(112n, "ai_delta", { text: "It is" }),
      ],
    });
    const view = render(<Conversation engine={engineWith(events)} bot={bot} />);
    resizeSeen();
    expect(log().scrollTop).toBe(end());
    expect(drawn).toBe(0);
    return view;
  }

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["performance"] });
    vi.advanceTimersByTime(1000);
    watchSizes();
    reduced = false;
    glide = null;
    vi.stubGlobal("matchMedia", (media: string) => ({
      media,
      matches: media.includes("prefers-reduced-motion: reduce") && reduced,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    Object.defineProperty(document, "timeline", {
      configurable: true,
      value: {
        get currentTime() {
          return performance.now();
        },
      },
    });
    Object.defineProperty(Element.prototype, "animate", {
      configurable: true,
      value: (
        { transform }: { transform: string[] },
        { duration }: { duration: number },
      ) => {
        const row = {
          startTime: null,
          onfinish: null,
          cancel: () => {
            if (glide?.rows.includes(row) === true) {
              glide = null;
              drawn = 0;
            }
          },
        };
        glide ??= {
          ys: transform.map((value) => Number.parseFloat(value.slice(11))),
          duration,
          rows: [],
        };
        glide.rows.push(row);
        drawn = glide.ys[0] ?? 0;
        return row;
      },
    });
    const style = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element) =>
      element.parentElement?.tagName === "OL" && drawn !== 0
        ? ({
            transform: `matrix(1, 0, 0, 1, 0, ${String(drawn)})`,
          } as CSSStyleDeclaration)
        : style(element),
    );
    vi.stubGlobal(
      "DOMMatrixReadOnly",
      class {
        readonly m42: number;
        constructor(text: string) {
          this.m42 = Number(/([-\d.e]+)\)$/u.exec(text)?.[1]);
        }
      },
    );
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    Reflect.deleteProperty(Element.prototype, "animate");
    Reflect.deleteProperty(document, "timeline");
  });

  it("moves to a new line over several frames, and stays with the next", () => {
    open();
    const tops = [seen()];
    wrap();
    // The view is there; what shows is still drawn where it was.
    expect(log().scrollTop).toBe(end());
    expect(seen()).toBeCloseTo(tops[0] ?? 0, 5);
    for (let count = 0; count < 45; count += 1) {
      if (count === 2) wrap();
      frame();
      tops.push(seen());
      expect(jump()).toBeNull();
    }
    expect(seen()).toBe(end());
    const steps = tops.slice(1).map((top, index) => top - (tops[index] ?? 0));
    expect(Math.max(...steps)).toBeLessThan(LINE / 2);
    expect(Math.min(...steps)).toBeGreaterThanOrEqual(-0.05);
  });

  it("moves only the rows that show on the way", () => {
    open();
    wrap();
    const shown = VIEW / ROW;
    expect(glide?.rows.length).toBeGreaterThanOrEqual(shown);
    expect(glide?.rows.length).toBeLessThan(rows());
  });

  it("leaves the view to a reader who scrolls up on the way, however little", () => {
    open();
    wrap();
    frame();
    log().scrollTop -= 10;
    fireEvent.scroll(log());
    const left = log().scrollTop;
    for (let count = 0; count < 4; count += 1) {
      wrap();
      frame();
    }
    expect(log().scrollTop).toBe(left);

    // Back at the end, the reply is followed again.
    log().scrollTop = end();
    fireEvent.scroll(log());
    wrap();
    expect(log().scrollTop).toBe(end());
  });

  it.each([
    ["the layout", null, true],
    ["a wheel", new WheelEvent("wheel", { deltaY: -60 }), false],
    ["a finger", new Event("touchmove"), false],
  ])(
    "knows what took the log up while it changed its size: %s",
    (_what, input, follows) => {
      open();
      // Shorter for a moment, it takes its position back with it.
      if (input !== null) log().dispatchEvent(input);
      log().scrollTop -= 60;
      const left = log().scrollTop;
      grown += 5 * LINE;
      fireEvent.scroll(log());
      resizeSeen();
      expect(log().scrollTop).toBe(follows ? end() : left);
    },
  );

  it("takes no fraction of a pixel at the end for a reader who scrolls up", () => {
    open();
    log().scrollTop = end() - 0.4;
    fireEvent.scroll(log());
    wrap();
    expect(log().scrollTop).toBe(end());
  });

  it("follows what comes after a reply for a reader who only nudged the log", () => {
    const { rerender } = open();
    log().scrollTop -= 10;
    fireEvent.scroll(log());
    const left = log().scrollTop;
    const events = [
      ...(fake.current?.events ?? []),
      event(113n, "assistant", { text: "It is noon." }),
    ];
    const show = () => {
      history({ events: [...events] });
      rerender(<Conversation engine={engineWith([...events])} bot={bot} />);
    };
    show();
    expect(log().scrollTop).toBe(left);

    act(() => {
      vi.advanceTimersByTime(2000);
    });
    events.push(event(114n, "user", { text: "Thanks" }));
    show();
    expect(log().scrollTop).toBe(end());
  });

  it("opens another chat at its end at once, on the way in this one", () => {
    const { rerender } = open();
    wrap();
    frame();
    expect(drawn).toBeGreaterThan(0);

    grown = 0;
    const events = messages(201, 220).map((message) => ({
      ...message,
      sessionId: 11n,
    }));
    history({ events });
    rerender(
      <Conversation
        engine={engineWith(events)}
        bot={{ ...bot, sessionId: 11n }}
      />,
    );
    expect(log().scrollTop).toBe(end());
    expect(drawn).toBe(0);
  });

  it("moves for a message sent as for what follows it, in one motion", () => {
    const { events } = history({ events: messages(101, 110), older: true });
    const engine = engineWith(events);
    const view = (change: Partial<Engine>) => (
      <Conversation engine={{ ...engine, ...change }} bot={bot} />
    );
    const { rerender } = render(view({}));
    resizeSeen();
    const start = seen();
    const pending = [
      {
        id: 2n ** 62n + 1n,
        sessionId: bot.sessionId,
        text: "hello",
        images: [],
        imageCount: 0,
        sentAtMs: 1,
        state: "sending" as const,
        problem: null,
      },
    ];
    rerender(view({ pending }));
    expect(seen()).toBeCloseTo(start, 5);
    const steps: number[] = [];
    let last = start;
    for (let count = 0; count < 50; count += 1) {
      // The message field shrinks to a line, and the reply begins.
      if (count === 3) resizeSeen();
      if (count === 6) {
        const next = [...events, event(111n, "ai_started")];
        history({ events: next });
        rerender(view({ pending, events: next }));
      }
      frame();
      steps.push(seen() - last);
      last = seen();
    }
    expect(last).toBe(start + 2 * ROW);
    expect(Math.min(...steps)).toBeGreaterThanOrEqual(-0.05);
    // Nowhere near the jump of a whole row.
    expect(Math.max(...steps)).toBeLessThan(ROW / 4);
  });

  describe("in a thread shorter than the view", () => {
    /** Where the user's message shows, which each new line pushes up. */
    const place = () =>
      screen.getByText("hello").closest("li")?.getBoundingClientRect().top ?? 0;

    /** Opens a new chat of two entries, 100 pixels short of the view. */
    function begin() {
      const { events } = history({
        events: [
          event(101n, "user", { text: "hello" }),
          event(102n, "ai_started"),
          event(103n, "ai_delta", { text: "It is" }),
        ],
      });
      render(<Conversation engine={engineWith(events)} bot={bot} />);
      resizeSeen();
      expect(place()).toBe(VIEW - 2 * ROW);
    }

    it("goes on without a jump as it outgrows the view", () => {
      begin();
      const places = [place()];
      wrap();
      // Laid out a line up, still drawn where it was.
      expect(place()).toBeCloseTo(100, 5);
      for (let count = 0; count < 70; count += 1) {
        // The fifth line is the first with less than itself left above.
        if (count > 0 && count < 18 && count % 3 === 0) wrap();
        frame();
        places.push(place());
        expect(jump()).toBeNull();
      }
      const steps = places.slice(1).map((y, at) => (places[at] ?? 0) - y);
      expect(Math.max(...steps)).toBeLessThan(LINE);
      expect(Math.min(...steps)).toBeGreaterThanOrEqual(-0.05);
      expect(place()).toBe(100 - 6 * LINE);
      expect(log().scrollTop).toBe(6 * LINE - 100);
      expect(drawn).toBe(0);
    });

    it("is there at once with reduced motion", () => {
      reduced = true;
      begin();
      wrap();
      expect(place()).toBe(100 - LINE);
      expect(drawn).toBe(0);
    });
  });

  it("is there at once with reduced motion", () => {
    reduced = true;
    open();
    wrap();
    expect(log().scrollTop).toBe(end());
    expect(drawn).toBe(0);
  });
});

describe("An open question below what the bot said before it", () => {
  const question: AskRequest = {
    request_id: "0a".repeat(16),
    session_id: bot.sessionId.toString(),
    bot_id: String(bot.id),
    turn: "10",
    expires_at_ms: null,
    prompt: {
      title: "Which plan?",
      questions: [{ id: "plan", type: "text", title: "Which plan?" }],
    },
  };
  const asking = (requests: readonly AskRequest[]): AskingView => ({
    requests,
    cards: [],
    settled: true,
    missed: new Set(),
    submit: vi.fn(() => Promise.resolve()),
    reload: vi.fn(() => Promise.resolve()),
  });
  const said = [
    ...messages(1, 9),
    event(10n, "ai_started"),
    event(11n, "assistant", { text: "The plans, compared." }),
    event(12n, "ask_requested", { text: question.request_id }),
  ];
  /** Where in the log the bot's message starts. */
  const before = 9 * ROW;

  beforeEach(() => {
    // jsdom scrolls nothing by itself.
    Element.prototype.scrollTo = function (this: Element, to?: unknown) {
      this.scrollTop = (to as ScrollToOptions).top ?? 0;
      fireEvent.scroll(this);
    };
  });

  it("leaves that in view, with a way to the answer and back", async () => {
    const user = userEvent.setup();
    const { events } = history({ events: said });
    const engine = engineWith(events);
    const { rerender } = render(
      <Conversation engine={engine} bot={bot} asking={asking([])} />,
    );
    expect(readingTop()).toBe(before + ROW - VIEW);

    // The card alone is taller than the view.
    grown = 2 * VIEW;
    rerender(
      <Conversation engine={engine} bot={bot} asking={asking([question])} />,
    );
    expect(readingTop()).toBe(before);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Answer" }));
    const card = screen.getByRole("article", { name: "Which plan?" });
    expect(card).toHaveFocus();
    expect(readingTop()).toBeGreaterThan(before);
    expect(readingTop()).toBeLessThanOrEqual(before + ROW);
    expect(screen.queryByRole("button", { name: "Answer" })).toBeNull();

    await user.click(
      screen.getByRole("button", { name: "Back to the message" }),
    );
    expect(readingTop()).toBe(before);
    expect(screen.getByRole("button", { name: "Answer" })).toBeVisible();
  });

  it("offers neither way while both are in view", () => {
    const { events } = history({ events: said });
    render(
      <Conversation
        engine={engineWith(events)}
        bot={bot}
        asking={asking([question])}
      />,
    );
    expect(readingTop()).toBe(before + 2 * ROW - VIEW);
    expect(screen.queryByRole("button", { name: "Answer" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Back to the message" }),
    ).toBeNull();
  });

  it("does not move a reader who is elsewhere", () => {
    const { events } = history({ events: said });
    const engine = engineWith(events);
    const { rerender } = render(
      <Conversation engine={engine} bot={bot} asking={asking([])} />,
    );
    scrollTo(ROW);
    grown = 2 * VIEW;
    rerender(
      <Conversation engine={engine} bot={bot} asking={asking([question])} />,
    );
    expect(readingTop()).toBe(ROW);
  });

  it("is only to be read in an archived chat, like its messages", async () => {
    const user = userEvent.setup();
    const { events } = history({ events: said });
    const waiting = asking([question]);
    grown = 2 * VIEW;
    const chat = (archived: boolean) => (
      <Conversation
        engine={{ ...engineWith(events), quotes: () => Promise.resolve([]) }}
        bot={bot}
        asking={waiting}
        archived={archived ? <p>Restore it first</p> : undefined}
      />
    );
    const { rerender } = render(chat(true));
    const card = screen.getByRole("article", { name: "Which plan?" });
    for (const control of within(card).getAllByRole("button")) {
      expect(control).toBeDisabled();
    }
    expect(within(card).getByRole("textbox")).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Answer" })).toBeNull();
    expect(screen.getByText("Restore it first")).toBeVisible();
    expect(screen.getAllByRole("textbox")).toHaveLength(1);
    await user.hover(screen.getByText("The plans, compared."));
    expect(screen.getAllByRole("button", { name: /^Copy/u })).not.toHaveLength(
      0,
    );
    expect(screen.queryByRole("button", { name: "Reply" })).toBeNull();

    // Back in the list, all of it is there again, in the same place.
    const at = readingTop();
    rerender(chat(false));
    expect(readingTop()).toBe(at);
    expect(within(card).getByRole("textbox")).toBeEnabled();
    expect(screen.getByRole("textbox", { name: "Message" })).toBeVisible();
    expect(screen.getAllByRole("button", { name: "Reply" })).not.toHaveLength(
      0,
    );
    expect(waiting.submit).not.toHaveBeenCalled();
  });
});

describe("Conversation opened by a link to a message", () => {
  const CHAT = "/chats/10";
  const linkTo = (cursor: number) => `${CHAT}/messages/${String(cursor)}`;

  /** Opens `path` as a link, or Back and Forward, would. */
  function visit(path: string, state: unknown = null) {
    act(() => {
      window.history.pushState(state, "", path);
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
  }

  /** The bubbles marked as the message the link opened. */
  function marked(): (string | null)[] {
    return Array.from(
      log().querySelectorAll('[aria-current="true"]'),
      (bubble) => bubble.textContent,
    );
  }

  afterEach(() => {
    vi.useRealTimers();
  });

  it("goes to the message once it has loaded, marks it once, and leaves the scrolling to the reader", () => {
    vi.useFakeTimers();
    visit(linkTo(105));
    const loaded = history({
      events: messages(301, 310),
      older: true,
      seeking: "loading",
    });
    const engine = engineWith(messages(301, 310));
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);

    // On the way it neither shows the latest messages nor pages toward it.
    expect(fake.target).toBe(105n);
    expect(screen.getByText("Opening the linked message")).toBeInTheDocument();
    expect(log().querySelector("ol")).toHaveClass("invisible");
    expect(log().scrollTop).toBe(0);
    scrollTo(100);
    scrollTo(0);
    expect(loaded.loadOlder).not.toHaveBeenCalled();

    history({ events: messages(96, 115), newer: true, seeking: null });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(log().querySelector("ol")).not.toHaveClass("invisible");
    expect(screen.queryByText("Opening the linked message")).toBeNull();
    // The tenth entry, in the middle of the view.
    expect(readingTop()).toBe(9 * ROW - (VIEW - ROW) / 2);
    expect(marked()).toEqual(["message 105"]);
    expect(document.activeElement).toHaveTextContent("message 105");
    expect(loaded.loadOlder).not.toHaveBeenCalled();
    expect(loaded.loadNewer).not.toHaveBeenCalled();

    // Neither later events nor the end of the mark pull the reader back.
    scrollTo(500);
    history({ events: messages(96, 116) });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(readingTop()).toBe(500);
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(marked()).toEqual([]);
    history({ events: messages(96, 117) });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(marked()).toEqual([]);
    expect(readingTop()).toBe(500);

    scrollTo(50);
    expect(loaded.loadOlder).toHaveBeenCalledTimes(1);
  });

  it("goes to a message a long chat would not open with", () => {
    vi.useFakeTimers();
    const { engine, requests } = replay(messages(1, 145));
    visit(linkTo(60));
    render(<Conversation engine={engine} bot={bot} />);
    expect(marked()).toEqual(["message 60"]);
    const shown = () =>
      screen.getByText("message 60").closest("li")?.getBoundingClientRect().top;
    expect(shown()).toBe((VIEW - ROW) / 2);
    joinRows();
    expect(shown()).toBe((VIEW - ROW) / 2);
    expect(requests()).toBe(0);
  });

  it("shows a message taller than the view from its start", () => {
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(60);
    visit(linkTo(105));
    const loaded = history({ events: messages(96, 115), newer: true });
    render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
    expect(log().scrollTop).toBe(9 * ROW);
  });

  describe("while the layout around it settles", () => {
    /** Leaves the log `height` pixels, as when a card opens above it. */
    function resize(height: number) {
      vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(
        height,
      );
      resizeSeen();
    }

    beforeEach(watchSizes);

    afterEach(() => {
      vi.unstubAllGlobals();
    });

    it("keeps the message in the middle until the reader scrolls", () => {
      visit(linkTo(105));
      const loaded = history({ events: messages(96, 115), newer: true });
      render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
      expect(log().scrollTop).toBe(800);

      resize(100);
      expect(log().scrollTop).toBe(900);
      resize(200);
      expect(log().scrollTop).toBe(850);

      scrollTo(500);
      resize(100);
      expect(log().scrollTop).toBe(500);
    });

    it("stops keeping it there once its mark is gone", () => {
      vi.useFakeTimers();
      visit(linkTo(105));
      const loaded = history({ events: messages(96, 115), newer: true });
      render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
      act(() => {
        vi.advanceTimersByTime(10_000);
      });
      expect(marked()).toEqual([]);
      resize(100);
      expect(log().scrollTop).toBe(800);
    });

    it("follows the latest message past tool calls, but not as the reader opens or closes them", () => {
      vi.useFakeTimers();
      const { events } = history({
        events: [
          ...messages(101, 110),
          event(111n, "ai_started"),
          event(112n, "ai_tool", { text: "/time" }),
        ],
      });
      render(<Conversation engine={engineWith(events)} bot={bot} />);
      const end = 12 * ROW - VIEW;
      const line = within(log()).getByTitle(/^1 tool call\b/u);

      // Browsers also say so of a run that no reader opened or closed.
      fireEvent(line.parentElement ?? line, new Event("toggle"));
      // Back near enough to the end to follow it.
      scrollTo(end - 100);
      scrollTo(end - 30);
      resize(VIEW);
      expect(log().scrollTop).toBe(end);

      for (const open of [true, false]) {
        scrollTo(end - 100);
        scrollTo(end - 30);
        fireEvent.click(line);
        expect(line.parentElement?.hasAttribute("open")).toBe(open);
        resize(VIEW);
        expect(log().scrollTop).toBe(end - 30);

        // Whatever changes size later is followed again.
        act(() => {
          vi.advanceTimersByTime(100);
        });
        resize(VIEW);
        act(() => {
          vi.advanceTimersByTime(300);
        });
        expect(log().scrollTop).toBe(end);
      }
    });

    it("offers the latest messages once they no longer fit", () => {
      visit(linkTo(101));
      const loaded = history({ events: messages(101, 104) });
      render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
      const jump = () =>
        screen.queryByRole("button", { name: "Jump to latest" });
      expect(jump()).toBeNull();

      resize(200);
      expect(log().scrollTop).toBe(0);
      expect(jump()).toBeInTheDocument();
    });
  });

  it("follows the address to another message, back, and to the latest ones", () => {
    visit(linkTo(105));
    const loaded = history({
      events: messages(101, 120),
      older: true,
      newer: true,
    });
    const engine = engineWith(messages(301, 310));
    const { rerender } = render(<Conversation engine={engine} bot={bot} />);
    expect(readingTop()).toBe(300);

    visit(linkTo(115));
    expect(readingTop()).toBe(1300);
    expect(marked()).toEqual(["message 115"]);
    visit(linkTo(105));
    expect(readingTop()).toBe(300);
    expect(marked()).toEqual(["message 105"]);

    // Settings opening over the chat and closing again move nothing.
    scrollTo(600);
    visit("/settings/devices", { backgroundChat: "10/messages/105" });
    visit(linkTo(105));
    expect(readingTop()).toBe(600);
    expect(loaded.jumpToLatest).not.toHaveBeenCalled();

    // The chat itself, as when picked in the list.
    visit(CHAT);
    expect(marked()).toEqual([]);
    expect(loaded.jumpToLatest).toHaveBeenCalledTimes(1);
    history({ events: messages(301, 310), newer: false });
    rerender(<Conversation engine={engine} bot={bot} />);
    expect(readingTop()).toBe(10 * ROW - VIEW);
  });

  it("lets go of the message on a jump to the latest ones still to load", () => {
    visit(linkTo(105));
    const loaded = history({ events: messages(101, 120), newer: true });
    render(<Conversation engine={engineWith(messages(301, 310))} bot={bot} />);

    fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(window.location.pathname).toBe(CHAT);
    expect(loaded.jumpToLatest).toHaveBeenCalledTimes(1);
    expect(marked()).toEqual([]);
    expect(log()).toHaveFocus();
  });

  it("jumps to the latest messages from one among them", () => {
    visit(linkTo(101));
    const loaded = history({ events: messages(101, 120) });
    render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);
    // The first message: nothing scrolled, so no scroll event comes.
    expect(log().scrollTop).toBe(0);
    expect(marked()).toEqual(["message 101"]);

    fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(window.location.pathname).toBe(CHAT);
    expect(log().scrollTop).toBe(20 * ROW - VIEW);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
  });

  it("offers a retry when the message did not load, over the latest ones", () => {
    visit(linkTo(105));
    const loaded = history({
      events: messages(301, 310),
      seeking: "failed",
      retryTarget: vi.fn(),
    });
    render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not load the linked message",
    );
    expect(log().scrollTop).toBe(10 * ROW - VIEW);
    expect(marked()).toEqual([]);
    fireEvent.click(
      screen.getByRole("button", { name: "Retry loading the linked message" }),
    );
    expect(loaded.retryTarget).toHaveBeenCalledTimes(1);
  });

  it("says when the chat has no such message, until dismissed", () => {
    visit(linkTo(105));
    const loaded = history({
      events: messages(301, 310),
      seeking: "missing",
    });
    render(<Conversation engine={engineWith(loaded.events)} bot={bot} />);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not find the linked message",
    );
    expect(screen.queryByRole("button", { name: /^Retry/ })).toBeNull();
    expect(marked()).toEqual([]);
    scrollTo(300);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(log().scrollTop).toBe(300);
  });

  const split = [
    event(101n, "user", { text: "what time is it?" }),
    event(102n, "ai_started"),
    event(103n, "ai_boundary", { text: "9" }),
    event(104n, "ai_tool", { text: "/time" }),
    event(105n, "assistant", { text: "Checking.It is noon." }),
  ];

  it.each([
    ["the message sent", 101, "what time is it?"],
    ["the words before a call", 102, "Checking."],
    ["the words after it", 103, "It is noon."],
    ["the end of the reply", 105, "It is noon."],
  ])("marks only %s", (_what, cursor, text) => {
    visit(linkTo(cursor));
    history({ events: split });
    render(<Conversation engine={engineWith(split)} bot={bot} />);
    expect(marked()).toEqual([text]);
  });

  it("focuses an older reminder and the exact pending approval, never deciding it", () => {
    const events = [
      event(101n, "reminder", { text: "Pack the tickets" }),
      event(102n, "approval_requested", { text: "/run date", approvalId: 8n }),
      event(103n, "approval_requested", { text: "/run pwd", approvalId: 9n }),
      ...messages(104, 118),
    ];
    visit(linkTo(101));
    history({ events });
    const engine = engineWith(events);
    render(<Conversation engine={engine} bot={bot} />);
    expect(document.activeElement).toHaveTextContent("Pack the tickets");
    expect(readingTop()).toBe(0);
    visit(linkTo(103));
    expect(document.activeElement).toHaveTextContent("pwd");
    expect(document.activeElement).not.toHaveTextContent("date");
    expect(engine.decide).not.toHaveBeenCalled();
  });

  it("keeps a pending approval before the live window actionable when opened", () => {
    visit(linkTo(50));
    const engine = {
      ...engineWith([
        event(50n, "approval_requested", { text: "/run date", approvalId: 7n }),
        ...messages(101, 200),
      ]),
      tail: 101n,
      history: vi.fn().mockResolvedValue({ events: [], more: false }),
    };
    render(<Conversation engine={engine} bot={bot} />);
    expect(
      screen.getByRole("article", { name: "Approval needed" }),
    ).toHaveFocus();
    expect(screen.getByRole("button", { name: "Approve" })).toBeEnabled();
    expect(engine.decide).not.toHaveBeenCalled();
  });

  it("lands on the requested question when several arrive after opening the chat", () => {
    const engine = engineWith(messages(1, 12));
    const target = "a".repeat(32);
    const destination = { kind: "question" as const, target };
    const { rerender } = render(
      <Conversation engine={engine} bot={bot} destination={destination} />,
    );
    const submit = vi.fn();
    const requests = [target, "b".repeat(32)].map((request_id) => ({
      request_id,
      session_id: "10",
      bot_id: "1",
      turn: "1",
      expires_at_ms: Date.now() + 60_000,
      prompt: {
        title: request_id === target ? "Plan a trip" : "Another question",
        questions: [{ id: "where", type: "text" as const, title: "Where?" }],
      },
    }));
    rerender(
      <Conversation
        engine={engine}
        bot={bot}
        destination={destination}
        asking={{
          requests,
          submit,
          reload: vi.fn(),
          missed: new Set(),
          cards: [],
          settled: true,
        }}
      />,
    );
    expect(screen.getByRole("article", { name: "Plan a trip" })).toHaveFocus();
    expect(submit).not.toHaveBeenCalled();
  });

  it("marks nothing for a link to a tool call", () => {
    visit(linkTo(104));
    history({ events: split });
    render(<Conversation engine={engineWith(split)} bot={bot} />);
    expect(marked()).toEqual([]);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not find the linked message",
    );
  });

  it("links the later of two parts of a cut reply that share a cursor", () => {
    // The stopped turn's start is not loaded: its first piece also marks
    // where the words after the call begin.
    const cut = [
      event(104n, "ai_delta", { text: "Checking." }),
      event(105n, "ai_tool", { text: "/time" }),
      event(106n, "ai_delta", { text: "It is noon." }),
      event(107n, "ai_cancelled"),
    ];
    visit(linkTo(104));
    history({ events: cut });
    const quotes = () => Promise.resolve([]);
    render(<Conversation engine={{ ...engineWith(cut), quotes }} bot={bot} />);
    expect(marked()).toEqual(["It is noon."]);

    const menuOf = (text: string) => {
      const bubble = screen.getByText(text).closest("[aria-keyshortcuts]");
      if (bubble === null) {
        throw new Error(`No bubble shows ${text}`);
      }
      fireEvent.contextMenu(bubble);
      const items = screen
        .getAllByRole("menuitem")
        .map((item) => item.textContent);
      fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
      return items;
    };
    expect(menuOf("It is noon.")).toEqual([
      "Reply",
      "Copy message",
      "Copy link",
    ]);
    expect(menuOf("Checking.")).toEqual(["Copy message"]);
  });
});
