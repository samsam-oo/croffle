import { afterEach, describe, expect, it, vi } from "vitest";

import { showVisibleArea, trackVisibleArea } from "./viewport";

/** A visual viewport whose readings the test moves, as a browser would. */
class FakeViewport extends EventTarget {
  height = 800;
  offsetTop = 0;
  scale = 1;

  move(
    readings: Partial<Pick<FakeViewport, "height" | "offsetTop" | "scale">>,
  ) {
    Object.assign(this, readings);
    this.dispatchEvent(new Event("resize"));
    this.dispatchEvent(new Event("scroll"));
  }
}

/** The lengths the document declares now, "" where unset. */
function declared() {
  const style = getComputedStyle(document.documentElement);
  return {
    height: style.getPropertyValue("--visual-viewport-height"),
    top: style.getPropertyValue("--visual-viewport-top"),
  };
}

let stop: (() => void) | null = null;

afterEach(() => {
  stop?.();
  stop = null;
});

describe("visible viewport lengths", () => {
  it("follows the keyboard and Safari's pan, and its closing", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    stop = showVisibleArea();
    expect(declared()).toEqual({ height: "800px", top: "0px" });

    viewport.move({ height: 420.333333 });
    viewport.move({ offsetTop: 180.5 });
    expect(declared()).toEqual({ height: "420.33px", top: "180.5px" });

    viewport.move({ height: 800, offsetTop: 0 });
    expect(declared()).toEqual({ height: "800px", top: "0px" });
  });

  it("keeps the last unzoomed lengths while pinch-zoomed", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    stop = showVisibleArea();

    viewport.move({ scale: 2, height: 400, offsetTop: 300 });
    expect(declared()).toEqual({ height: "800px", top: "0px" });

    viewport.move({ scale: 1.004, height: 640, offsetTop: 12 });
    expect(declared()).toEqual({ height: "640px", top: "12px" });
  });

  it("declares nothing before a first unzoomed reading with a height", () => {
    const viewport = new FakeViewport();
    viewport.scale = 3;
    vi.stubGlobal("visualViewport", viewport);
    stop = showVisibleArea();
    expect(declared()).toEqual({ height: "", top: "" });

    viewport.move({ scale: 1, height: 0 });
    expect(declared()).toEqual({ height: "", top: "" });

    // An overscroll bounce reports a negative offset.
    viewport.move({ height: 700, offsetTop: -24 });
    expect(declared()).toEqual({ height: "700px", top: "0px" });
  });

  it("writes only when the visible area changes", () => {
    const viewport = new FakeViewport();
    const write = vi.fn();
    stop = trackVisibleArea(viewport, write);

    viewport.move({});
    viewport.move({ offsetTop: 0.001 });
    viewport.move({ scale: 2, height: 400 });
    viewport.move({ scale: 1, height: 800 });
    expect(write).toHaveBeenCalledTimes(1);

    viewport.move({ height: 500 });
    expect(write).toHaveBeenCalledTimes(2);
  });

  it("stops following and drops its lengths when stopped", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    const sheets = document.adoptedStyleSheets.length;
    showVisibleArea()?.();
    expect(document.adoptedStyleSheets).toHaveLength(sheets);

    viewport.move({ height: 500 });
    expect(declared()).toEqual({ height: "", top: "" });
  });

  it("leaves the dynamic viewport in place without the API", () => {
    vi.stubGlobal("visualViewport", undefined);
    expect(showVisibleArea()).toBeNull();
    expect(declared()).toEqual({ height: "", top: "" });
  });
});
