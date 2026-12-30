import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Button } from "../../ui";
import { useLatestRows } from "./useLatestRows";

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

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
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
});
