import { act, fireEvent, render, screen } from "@testing-library/react";
import { flushSync } from "react-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Button } from "../../ui";
import { MessageLog } from "./MessageLog";
import type { ChatHistoryWindow } from "./useChatHistory";
import { useLatestRows } from "./useLatestRows";
import { useLogPages } from "./useLogPages";
import { useMessageLog } from "./useMessageLog";

interface Message {
  readonly id: string;
  readonly text: string;
}

function message(id: number, size = 4000): Message {
  return { id: String(id), text: String(id).padEnd(size, ".") };
}

function messages(from: number, through: number, size = 4000): Message[] {
  return Array.from({ length: through - from + 1 }, (_, index) =>
    message(from + index, size),
  );
}

function Log({
  rows,
  linked = false,
}: {
  readonly rows: readonly Message[];
  readonly linked?: boolean;
}) {
  const { shown, earlier, showEarlier } = useLatestRows(
    rows,
    "chat",
    linked,
    (row) => row.text.length,
  );
  return (
    <>
      <ol>
        {shown.map((row) => (
          <li key={row.id}>{row.text}</li>
        ))}
      </ol>
      {earlier ? <Button onClick={showEarlier}>Earlier</Button> : null}
    </>
  );
}

const nothing = () => undefined;

/** The history of a chat with nothing more to load: another one each time. */
function wholeHistory(): ChatHistoryWindow {
  return {
    events: [],
    older: false,
    olderCursor: null,
    newer: false,
    full: false,
    loading: null,
    failed: null,
    loadOlder: nothing,
    loadNewer: nothing,
    jumpToLatest: nothing,
    seeking: null,
    target: null,
    revision: 0n,
    retryTarget: nothing,
    seekAgain: nothing,
  };
}

/** The rows in the log of a chat, which measures itself after each commit. */
function Chat({ rows }: { readonly rows: readonly Message[] }) {
  const {
    shown,
    earlier: joining,
    showEarlier,
  } = useLatestRows(rows, "chat", false);
  const { pages } = useLogPages({
    history: wholeHistory(),
    joining,
    waiting: false,
  });
  const log = useMessageLog({
    chat: "chat",
    keys: shown.map(({ id }) => id),
    blank: false,
    pin: true,
    goal: null,
    linkedKey: null,
    joining,
    showEarlier,
    pages,
  });
  return (
    <MessageLog log={log} label="Chat" blank={false}>
      {shown.map((row) => (
        <li key={row.id}>{row.text}</li>
      ))}
    </MessageLog>
  );
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("revealing older loaded messages", () => {
  it("mounts costly prepends in bounded chunks without waiting for the entrance or reader to stop", () => {
    const original = messages(21, 30);
    const { rerender } = render(<Log rows={original} />);
    const retained = screen.getByText(message(21).text);
    fireEvent.wheel(window);
    rerender(<Log rows={[...messages(1, 20), ...original]} />);

    // The near end of the page appears first; the expensive older end must
    // not monopolize that commit. No entrance/quiet timer may hold it back.
    expect(screen.getByText(message(20).text)).toBeVisible();
    expect(retained).toBe(screen.getByText(message(21).text));
    expect(screen.queryByText(message(1).text)).toBeNull();
    for (let frame = 0; frame < 10; frame += 1) {
      fireEvent.wheel(window);
      void act(() => vi.advanceTimersByTime(16));
    }
    expect(screen.getByText(message(1).text)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Earlier" })).toBeNull();
  });

  it("shows a linked message immediately, including during a staged prepend", () => {
    const original = messages(21, 30);
    const all = [...messages(1, 20), ...original];
    const { rerender } = render(<Log rows={original} />);
    rerender(<Log rows={all} />);
    expect(screen.queryByText(message(1).text)).toBeNull();
    rerender(<Log rows={all} linked />);
    expect(screen.getByText(message(1).text)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Earlier" })).toBeNull();
  });

  it("never hides a live message or resurrects rows dropped during a reveal", () => {
    const original = messages(21, 30);
    const { rerender } = render(<Log rows={original} />);
    rerender(<Log rows={[...messages(1, 20), ...original]} />);
    const live = message(31);
    const remaining = [...messages(10, 20), ...original, live];
    rerender(<Log rows={remaining} />);
    expect(screen.getByText(live.text)).toBeVisible();
    for (let frame = 0; frame < 10; frame += 1) {
      void act(() => vi.advanceTimersByTime(16));
    }
    expect(screen.getByText(message(10).text)).toBeVisible();
    expect(screen.queryByText(message(1).text)).toBeNull();
    expect(screen.getByText(live.text)).toBeVisible();
  });

  it("does not delay inexpensive pages or treat a trimmed head as a prepend", () => {
    const original = messages(21, 30, 20);
    const { rerender } = render(<Log rows={original} />);
    const all = [...messages(1, 20, 20), ...original];
    rerender(<Log rows={all} />);
    expect(screen.getByText(message(1, 20).text)).toBeVisible();
    const remaining = messages(24, 31, 20);
    rerender(<Log rows={remaining} />);
    expect(screen.getByText(message(24, 20).text)).toBeVisible();
    expect(screen.getByText(message(31, 20).text)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Earlier" })).toBeNull();
  });

  it("survives a page that comes in while earlier rows are about to join", () => {
    // More than the view has room for, so no row joins to fill it.
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(5000);
    const first = () => screen.getAllByRole("listitem")[0];
    const original = messages(21, 80, 10);
    const { rerender } = render(<Chat rows={original} />);
    expect(first()).toHaveTextContent("71");
    act(() => {
      // The timer only announces the rows; the page comes before they render.
      vi.advanceTimersByTime(300);
      flushSync(() => {
        rerender(<Chat rows={[...messages(1, 20, 10), ...original]} />);
      });
    });
    expect(first()).toHaveTextContent("51");
    for (let frame = 0; frame < 10; frame += 1) {
      act(() => {
        vi.advanceTimersByTime(16);
      });
    }
    expect(screen.getAllByRole("listitem")).toHaveLength(80);
  });
});
