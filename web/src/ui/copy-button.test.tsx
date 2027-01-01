import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { CopyButton } from "./index";

const write = vi.fn<(text: string) => Promise<void>>();
const onRefused = vi.fn();

const button = () => screen.getByRole("button", { name: "Copy link" });
/** The two labels, which lie over each other: the button's, and "Copied". */
const faces = () => Array.from(button().firstElementChild?.children ?? []);

async function press() {
  fireEvent.click(button());
  await act(() => vi.advanceTimersByTimeAsync(0));
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("navigator", { clipboard: { writeText: write } });
  write.mockReset().mockResolvedValue(undefined);
  render(
    <CopyButton text="the link" failed="Copy it by hand" onRefused={onRefused}>
      Copy link
    </CopyButton>,
  );
});

afterEach(() => {
  vi.useRealTimers();
  onRefused.mockClear();
});

it("says itself that it copied, keeping its name and both labels' room", async () => {
  const before = faces();
  expect(before[1]).toHaveClass("invisible");
  await press();
  expect(write).toHaveBeenCalledExactlyOnceWith("the link");
  expect(faces()).toEqual(before);
  expect(before[0]).toHaveClass("opacity-0");
  expect(before[1]).not.toHaveClass("invisible");
  expect(before[1]).toHaveTextContent("Copied");
  expect(screen.getByRole("status")).toHaveTextContent("Copied.");
  await act(() => vi.advanceTimersByTimeAsync(2000));
  expect(before[0]).not.toHaveClass("opacity-0");
  expect(before[1]).toHaveClass("invisible");
  expect(screen.getByRole("status")).toBeEmptyDOMElement();
});

it("says what to do instead over the page, not beside the button", async () => {
  write.mockRejectedValueOnce(new Error("refused"));
  await press();
  expect(onRefused).toHaveBeenCalledOnce();
  expect(faces()[1]).toHaveClass("invisible");
  const alert = screen.getByRole("alert");
  expect(alert).toHaveTextContent("Copy it by hand");
  expect(alert.parentElement).toBe(document.body);
  await act(() => vi.advanceTimersByTimeAsync(4000));
  expect(screen.queryByRole("alert")).toBeNull();
});
