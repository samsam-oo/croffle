import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { trackTouchFocus } from "../touchFocus";
import { Button, focusQuietly, highlightOnce } from "./index";

beforeEach(trackTouchFocus);

afterEach(() => {
  vi.useRealTimers();
});

function Card() {
  return (
    <>
      <article tabIndex={-1}>Question</article>
      <Button>Next</Button>
    </>
  );
}

it("focuses without a ring until a key is pressed or the focus leaves", async () => {
  const user = userEvent.setup();
  render(<Card />);
  const card = screen.getByRole("article");
  focusQuietly(card);
  expect(card).toHaveFocus();
  expect(card).toHaveAttribute("data-quiet-focus");
  // A tap beside it leaves the focus where it is on a phone.
  fireEvent.pointerDown(document.body, { pointerType: "touch" });
  expect(card).toHaveAttribute("data-quiet-focus");

  fireEvent.keyDown(card, { key: "Shift" });
  expect(card).not.toHaveAttribute("data-quiet-focus");

  focusQuietly(card);
  await user.tab();
  expect(screen.getByRole("button")).toHaveFocus();
  expect(card).not.toHaveAttribute("data-quiet-focus");
});

it("keeps the ring while the keyboard is in use, and not after the app was left", async () => {
  const user = userEvent.setup();
  render(<Card />);
  const card = screen.getByRole("article");
  await user.tab();
  focusQuietly(card);
  expect(card).toHaveFocus();
  expect(card).not.toHaveAttribute("data-quiet-focus");

  // As when a notification of the system brings the app back.
  fireEvent.blur(window);
  focusQuietly(card);
  expect(card).toHaveAttribute("data-quiet-focus");
});

it("highlights once from when the page is in sight, then lets it fade", () => {
  vi.useFakeTimers();
  const visibility = vi
    .spyOn(document, "visibilityState", "get")
    .mockReturnValue("hidden");
  render(<Card />);
  const card = screen.getByRole("article");
  highlightOnce(card);
  act(() => {
    vi.advanceTimersByTime(10_000);
  });
  expect(card).toHaveAttribute("data-highlight", "on");

  visibility.mockReturnValue("visible");
  fireEvent(document, new Event("visibilitychange"));
  act(() => {
    vi.advanceTimersByTime(3999);
  });
  expect(card).toHaveAttribute("data-highlight", "on");
  act(() => {
    vi.advanceTimersByTime(1);
  });
  expect(card).toHaveAttribute("data-highlight", "off");
  visibility.mockRestore();
});
