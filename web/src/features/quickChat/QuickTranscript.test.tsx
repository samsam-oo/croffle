import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { clockTime } from "../chat/messageTime";
import { NEW_SESSION } from "../chat/useNewChat";
import type { Bot, ChatEvent, Engine, PendingSend } from "../connection";
import { QuickTranscript } from "./QuickTranscript";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const to = [1];
const at = new Date(2026, 11, 20, 14, 3).getTime();

function event(
  cursor: number,
  kind: string,
  text = "",
  fields: Partial<Pick<ChatEvent, "botId" | "sessionId" | "createdAtMs">> = {},
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: 1n,
    sessionId: 10n,
    actorId: 3n,
    ...fields,
  });
}

function engineWith(
  events: readonly ChatEvent[],
  fields: Partial<Engine> = {},
): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots: [bot, { id: 2, name: "Moss", sessionId: 20n }],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(() => Promise.resolve(true)),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...fields,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("QuickTranscript", () => {
  it("reads the live store, keeps follow-ups in order, and hides other sessions and internal activity", () => {
    let events = [
      event(1, "user", "First question", { createdAtMs: BigInt(at) }),
      event(2, "ai_started"),
      event(3, "ai_delta", "**First answer**"),
      event(4, "user", "Private elsewhere", { sessionId: 20n }),
      event(5, "channel_message", "Channel traffic"),
      event(6, "model_selected", "Internal note"),
    ];
    const listeners = new Set<() => void>();
    const engine = engineWith([], {
      live: {
        events: () => events,
        subscribe: (listener) => {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
      },
    });
    render(<QuickTranscript engine={engine} bot={bot} to={to} first={null} />);
    const log = screen.getByRole("log", { name: "Conversation with Scout" });
    expect(within(log).getByText("First answer").tagName).toBe("STRONG");
    expect(within(log).getByText(clockTime(at))).toHaveAttribute(
      "datetime",
      new Date(at).toISOString(),
    );
    expect(
      within(log).queryByText("Private elsewhere"),
    ).not.toBeInTheDocument();
    expect(within(log).queryByText("Channel traffic")).not.toBeInTheDocument();
    expect(within(log).queryByText("Internal note")).not.toBeInTheDocument();
    act(() => {
      events = [
        ...events,
        event(7, "ai_boundary", "16"),
        event(8, "ai_tool", "/time"),
        event(9, "result", "Private tool output"),
        event(10, "assistant", "**First answer** and more", {
          createdAtMs: BigInt(at + 1000),
        }),
        event(11, "user", "Follow-up question"),
        event(12, "ai_started", "", { botId: 2n }),
        event(13, "ai_delta", "Second answer", { botId: 2n }),
      ];
      listeners.forEach((listener) => {
        listener();
      });
    });
    expect(within(log).getByText("Follow-up question")).toBeInTheDocument();
    expect(within(log).getByText("Second answer")).toBeInTheDocument();
    expect(within(log).getByText("Moss")).toBeInTheDocument();
    expect(
      within(log).queryByText("Private tool output"),
    ).not.toBeInTheDocument();
    expect(within(log).queryByText("/time")).not.toBeInTheDocument();
    const content = log.textContent;
    expect(content.indexOf("First question")).toBeLessThan(
      content.indexOf("First answer"),
    );
    expect(content.indexOf("First answer")).toBeLessThan(
      content.indexOf("Follow-up question"),
    );
    expect(content.indexOf("Follow-up question")).toBeLessThan(
      content.indexOf("Second answer"),
    );
  });

  it("shows the real first send without requesting history for the draft session", () => {
    const history = vi.fn(() => Promise.resolve({ events: [], more: false }));
    const engine = engineWith([], { history });
    render(
      <QuickTranscript
        engine={engine}
        bot={{ ...bot, sessionId: NEW_SESSION }}
        to={to}
        first={{
          text: "Creating this chat",
          sentAtMs: Date.now() - 2000,
          images: [],
          files: [],
        }}
      />,
    );
    expect(screen.getByText("Creating this chat")).toBeInTheDocument();
    expect(screen.getByText("Sending")).toBeInTheDocument();
    expect(history).not.toHaveBeenCalled();
  });

  it("shows a failed pending send once, retries only on request, and replaces it with its confirmation", () => {
    const pending: PendingSend = {
      id: 2n ** 62n,
      sessionId: 10n,
      text: "Keep my question",
      images: [],
      imageCount: 0,
      sentAtMs: at,
      state: "failed",
      problem: "Not connected",
    };
    const retrySend = vi.fn(() => Promise.resolve(true));
    const engine = engineWith([], { pending: [pending], retrySend });
    const view = render(
      <QuickTranscript engine={engine} bot={bot} to={to} first={null} />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Not sent");
    expect(retrySend).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Send again" }));
    expect(retrySend).toHaveBeenCalledWith(pending.id);
    view.rerender(
      <QuickTranscript
        engine={{
          ...engine,
          pending: [],
          events: [event(1, "user", pending.text, { createdAtMs: BigInt(at) })],
          confirmed: new Map([["1", pending.id.toString()]]),
        }}
        bot={bot}
        to={to}
        first={null}
      />,
    );
    expect(screen.getAllByText("Keep my question")).toHaveLength(1);
    expect(
      screen.queryByRole("button", { name: "Send again" }),
    ).not.toBeInTheDocument();
  });

  it("keeps partial failed answers and explains the failure without inventing message times", () => {
    const engine = engineWith([
      event(1, "user", "Question"),
      event(2, "ai_started"),
      event(3, "ai_delta", "A partial answer"),
      event(4, "ai_failed", "interrupted"),
    ]);
    const { container } = render(
      <QuickTranscript engine={engine} bot={bot} to={to} first={null} />,
    );
    expect(screen.getByText("A partial answer")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Reply failed");
    expect(container.querySelector("time")).toBeNull();
  });

  it("omits commands and empty completed replies but retains waiting and failed replies", () => {
    const events = [
      event(1, "user", "/run pwd"),
      event(2, "ai_started"),
      event(3, "assistant"),
    ];
    const engine = engineWith(events);
    const view = render(
      <QuickTranscript engine={engine} bot={bot} to={to} first={null} />,
    );
    expect(screen.queryByText("/run pwd")).not.toBeInTheDocument();
    expect(screen.queryByText("Scout")).not.toBeInTheDocument();
    view.rerender(
      <QuickTranscript
        engine={{ ...engine, events: [...events, event(4, "ai_started")] }}
        bot={bot}
        to={to}
        first={null}
      />,
    );
    expect(screen.getByRole("status")).toHaveTextContent("Replying");
    view.rerender(
      <QuickTranscript
        engine={{
          ...engine,
          events: [...events, event(4, "ai_started"), event(5, "ai_failed")],
        }}
        bot={bot}
        to={to}
        first={null}
      />,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("Reply failed");
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("follows a growing answer only while the reader stays at the bottom", () => {
    let height = 1000;
    let onResize: ResizeObserverCallback | undefined;
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(callback: ResizeObserverCallback) {
          onResize = callback;
        }
        observe() {
          /* Layout is explicitly advanced below. */
        }
        unobserve() {
          /* No observed element is removed during this case. */
        }
        disconnect() {
          onResize = undefined;
        }
      },
    );
    vi.stubGlobal("requestAnimationFrame", (callback: FrameRequestCallback) => {
      frames.push(callback);
      return frames.length;
    });
    vi.stubGlobal("cancelAnimationFrame", vi.fn());
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
      function (this: HTMLElement) {
        return this.getAttribute("role") === "log" ? 300 : 0;
      },
    );
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
      function (this: HTMLElement) {
        return this.getAttribute("role") === "log" ? height : 0;
      },
    );
    const engine = engineWith([
      event(1, "user", "Question"),
      event(2, "ai_started"),
      event(3, "ai_delta", "Growing answer"),
    ]);
    render(<QuickTranscript engine={engine} bot={bot} to={to} first={null} />);
    const log = screen.getByRole("log");
    expect(log.scrollTop).toBe(700);
    act(() => {
      height = 1100;
      onResize?.([], {} as ResizeObserver);
      frames.splice(0).forEach((frame) => {
        frame(16);
      });
    });
    expect(log.scrollTop).toBe(800);
    log.scrollTop = 200;
    fireEvent.scroll(log);
    act(() => {
      height = 1200;
      onResize?.([], {} as ResizeObserver);
      frames.splice(0).forEach((frame) => {
        frame(32);
      });
    });
    expect(log.scrollTop).toBe(200);
    log.scrollTop = 900;
    fireEvent.scroll(log);
    act(() => {
      height = 1300;
      onResize?.([], {} as ResizeObserver);
      frames.splice(0).forEach((frame) => {
        frame(48);
      });
    });
    expect(log.scrollTop).toBe(1000);
  });
});
