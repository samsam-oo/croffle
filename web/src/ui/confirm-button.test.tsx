import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { setLocale } from "../i18n";
import { ConfirmButton } from "./index";

const stop = vi.fn();

function Harness({ job = 1 }: { readonly job?: number }) {
  return (
    <>
      <ConfirmButton subject={job} aria-label="Stop: Build" onConfirm={stop}>
        Stop
      </ConfirmButton>
      <p>Elsewhere</p>
    </>
  );
}

const button = () => screen.getByRole("button");

function press(detail = 1) {
  fireEvent.pointerDown(button());
  fireEvent.click(button(), { detail });
}

function wait(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  stop.mockClear();
});

afterEach(async () => {
  vi.useRealTimers();
  await setLocale("en");
});

it("asks on the first press and acts on the second, once", () => {
  render(<Harness />);
  press();
  expect(stop).not.toHaveBeenCalled();
  expect(button()).toHaveAccessibleName("Confirm: Stop: Build");
  wait(1000);
  press();
  expect(stop).toHaveBeenCalledOnce();
  expect(button()).toHaveAccessibleName("Stop: Build");
  wait(1000);
  press();
  expect(stop).toHaveBeenCalledOnce();
});

it("does not take a double click for two presses", () => {
  render(<Harness />);
  press();
  wait(100);
  press(2);
  expect(stop).not.toHaveBeenCalled();
  // It still asks.
  wait(300);
  press(3);
  expect(stop).toHaveBeenCalledOnce();
});

it.each([
  [
    "after a few seconds",
    () => {
      wait(4000);
    },
  ],
  [
    "as the focus leaves",
    () => {
      fireEvent.blur(button());
    },
  ],
  [
    "on a press elsewhere",
    () => {
      fireEvent.pointerDown(screen.getByText("Elsewhere"));
    },
  ],
])("stops asking %s", (_, leave) => {
  render(<Harness />);
  press();
  leave();
  expect(button()).toHaveAccessibleName("Stop: Build");
  wait(1000);
  press();
  expect(stop).not.toHaveBeenCalled();
});

it("never confirms for another thing than the one it asked about", () => {
  const { rerender } = render(<Harness />);
  press();
  rerender(<Harness job={2} />);
  expect(button()).toHaveAccessibleName("Stop: Build");
  wait(1000);
  press();
  expect(stop).not.toHaveBeenCalled();
});

it("keeps both labels in place, so the button keeps its width", async () => {
  await setLocale("ko");
  render(<Harness />);
  const shown = () =>
    Array.from(button().querySelectorAll("span > span"), (label) => [
      label.textContent,
      label.getAttribute("aria-hidden"),
    ]);
  expect(shown()).toEqual([
    ["Stop", null],
    ["확인", "true"],
  ]);
  press();
  expect(shown()).toEqual([
    ["Stop", "true"],
    ["확인", null],
  ]);
});
