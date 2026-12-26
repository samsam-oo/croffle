import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { haptic } from "../../ios";
import { ChatListOptions } from "./ChatListOptions";

vi.mock(import("../../ios"), async (importOriginal) => ({
  ...(await importOriginal()),
  haptic: vi.fn(),
}));

const onCompactChange = vi.fn();
const button = () => screen.getByRole("button", { name: "Chat list options" });
const compact = () => screen.getByRole("switch", { name: "Compact Mode" });

/** Rests a finger on the button this long; false if its click is prevented. */
function press(ms: number): boolean {
  const start = createEvent.touchStart(button());
  Object.defineProperty(start, "touches", {
    value: [{ clientX: 5, clientY: 5 }],
  });
  fireEvent(button(), start);
  act(() => {
    vi.advanceTimersByTime(ms);
  });
  return fireEvent.touchEnd(button());
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(haptic).mockClear();
  onCompactChange.mockClear();
  render(<ChatListOptions compact={false} onCompactChange={onCompactChange} />);
});

afterEach(() => {
  vi.useRealTimers();
});

it("ticks as a tap opens the panel, not for a choice in it or as it closes", () => {
  expect(press(100)).toBe(true);
  expect(haptic).not.toHaveBeenCalled();
  fireEvent.click(button());
  expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");
  fireEvent.click(compact());
  expect(onCompactChange).toHaveBeenCalledOnce();
  fireEvent.click(button());
  expect(button()).toHaveAttribute("aria-expanded", "false");
  expect(haptic).toHaveBeenCalledOnce();
});

/** Opens the panel, then presses the button as WebKit does: focus goes nowhere. */
function pressWhileOpen() {
  fireEvent.click(button());
  compact().focus();
  fireEvent.pointerDown(button());
  act(() => {
    compact().blur();
  });
  expect(button()).toHaveAttribute("aria-expanded", "false");
  expect(haptic).toHaveBeenCalledOnce();
}

it("stays closed on the click of a press whose blur closed it", () => {
  pressWhileOpen();
  fireEvent.click(button(), { detail: 1 });
  expect(button()).toHaveAttribute("aria-expanded", "false");
  expect(button()).toHaveFocus();
  expect(haptic).toHaveBeenCalledOnce();

  // The next tap opens it again.
  fireEvent.pointerDown(button());
  fireEvent.click(button(), { detail: 1 });
  expect(button()).toHaveAttribute("aria-expanded", "true");
  expect(haptic).toHaveBeenCalledTimes(2);
});

it("opens from a key after a press that ended without a click", () => {
  pressWhileOpen();
  fireEvent.pointerCancel(button());
  fireEvent.click(button(), { detail: 0 });
  expect(button()).toHaveAttribute("aria-expanded", "true");
});

it("opens on a tap after a press outside closed it", () => {
  fireEvent.click(button());
  fireEvent.pointerDown(document.body);
  expect(button()).toHaveAttribute("aria-expanded", "false");
  fireEvent.pointerDown(button());
  fireEvent.click(button(), { detail: 1 });
  expect(button()).toHaveAttribute("aria-expanded", "true");
});

it("stays open after the long press that opened it, and closes on the next", () => {
  expect(press(400)).toBe(false);
  expect(compact()).toBeInTheDocument();
  expect(onCompactChange).not.toHaveBeenCalled();
  expect(haptic).toHaveBeenCalledExactlyOnceWith("selection");

  // Open, a long press is a slow tap: its release clicks, and so closes it.
  expect(press(1000)).toBe(true);
  fireEvent.click(button());
  expect(button()).toHaveAttribute("aria-expanded", "false");
  expect(haptic).toHaveBeenCalledOnce();
});
