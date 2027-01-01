import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { trackPaneSize } from "./paneSize";

let resized: () => void = () => undefined;
const disconnect = vi.fn();
const pane = document.createElement("section");
let stop: (() => void) | undefined;

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(changed: () => void) {
        resized = changed;
      }
      observe = vi.fn();
      disconnect = disconnect;
    },
  );
  document.documentElement.style.fontSize = "16px";
});

afterEach(() => {
  stop?.();
  document.documentElement.style.fontSize = "";
  delete pane.dataset["paneRoom"];
});

function size(width: number, height: number) {
  Object.defineProperties(pane, {
    clientWidth: { configurable: true, value: width },
    clientHeight: { configurable: true, value: height },
  });
}

it("names the little room of a pane, before it first shows and after", () => {
  size(390, 461);
  stop = trackPaneSize(pane);
  expect(pane).toHaveAttribute("data-pane-room", "");

  size(390, 415);
  resized();
  expect(pane).toHaveAttribute("data-pane-room", "short");

  // Over the keyboard of a phone on its side.
  size(844, 200);
  resized();
  expect(pane).toHaveAttribute(
    "data-pane-room",
    "flat row short cramped shallow",
  );
});

it("counts in the text size and keeps its answer while hidden", () => {
  size(390, 700);
  document.documentElement.style.fontSize = "32px";
  stop = trackPaneSize(pane);
  expect(pane).toHaveAttribute("data-pane-room", "short tight");

  size(0, 0);
  resized();
  expect(pane).toHaveAttribute("data-pane-room", "short tight");
});

it("leaves room for everything where sizes are not observed", () => {
  vi.stubGlobal("ResizeObserver", undefined);
  size(390, 200);
  expect(trackPaneSize(pane)).toBeUndefined();
  expect(pane).not.toHaveAttribute("data-pane-room");
});
