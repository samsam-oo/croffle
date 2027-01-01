import { describe, expect, it, vi } from "vitest";

import { place, type Anchor, type Placement } from "./place";

/** A popup measuring 200×150 px. */
function popup() {
  const element = document.createElement("div");
  Object.defineProperty(element, "offsetWidth", { value: 200 });
  Object.defineProperty(element, "offsetHeight", { value: 150 });
  return element;
}

/** Where `place` puts a fresh popup, as numbers. */
function placed(anchor: Anchor, placement?: Placement) {
  const element = popup();
  place(element, anchor, placement);
  return {
    x: parseFloat(element.style.getPropertyValue("--popup-x")),
    y: parseFloat(element.style.getPropertyValue("--popup-y")),
  };
}

/** An iPhone with the keyboard up: 390×400 visible, panned 300 px down. */
function keyboard() {
  vi.stubGlobal("visualViewport", {
    offsetLeft: 0,
    offsetTop: 300,
    width: 390,
    height: 400,
  });
}

describe("place", () => {
  it("flips over an anchor whose popup would run under the keyboard", () => {
    keyboard();
    expect(placed({ left: 20, top: 530, right: 60, bottom: 560 })).toEqual({
      x: 20,
      y: 380,
    });
  });

  it("drops below an anchor near the top of the panned visible area", () => {
    keyboard();
    expect(
      placed(
        { left: 300, top: 320, right: 340, bottom: 340 },
        { side: "above", gap: 8 },
      ),
    ).toEqual({ x: 140, y: 348 });
  });

  it("keeps a popup within a pinch-zoomed visible area", () => {
    vi.stubGlobal("visualViewport", {
      offsetLeft: 100,
      offsetTop: 50,
      width: 260,
      height: 300,
    });
    expect(placed({ left: 40, top: 20, right: 40, bottom: 20 })).toEqual({
      x: 108,
      y: 58,
    });
  });

  it("uses the window without the Visual Viewport API", () => {
    vi.stubGlobal("visualViewport", undefined);
    vi.stubGlobal("innerWidth", 1000);
    vi.stubGlobal("innerHeight", 700);
    expect(placed({ left: 900, top: 600, right: 900, bottom: 600 })).toEqual({
      x: 700,
      y: 450,
    });
  });
});
