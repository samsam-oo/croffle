import { render } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LiveSearchInput } from "./ui";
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
  const { style } = document.body;
  return {
    height: style.getPropertyValue("--viewport-height"),
    top: style.getPropertyValue("--viewport-top"),
  };
}

let stop: (() => void) | null = null;

afterEach(() => {
  stop?.();
  stop = null;
});

describe("visible viewport lengths", () => {
  beforeEach(() => {
    vi.stubGlobal("innerHeight", 800);
  });

  it("follows the keyboard and Safari's pan, and its closing", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    stop = showVisibleArea();
    expect(declared()).toEqual({ height: "", top: "" });

    viewport.move({ height: 420.333333 });
    viewport.move({ offsetTop: 180.5 });
    expect(declared()).toEqual({ height: "420.33px", top: "180.5px" });

    viewport.move({ height: 799.6, offsetTop: 0 });
    expect(declared()).toEqual({ height: "", top: "" });
  });

  it("declares nothing while the page itself resizes", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    const write = vi.spyOn(document.body.style, "setProperty");
    stop = showVisibleArea();
    for (const height of [680, 480, 800]) {
      vi.stubGlobal("innerHeight", height);
      viewport.move({ height });
    }
    expect(write).not.toHaveBeenCalled();
  });

  it("keeps the last unzoomed lengths while pinch-zoomed", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    stop = showVisibleArea();

    viewport.move({ height: 500 });
    viewport.move({ scale: 2, height: 400, offsetTop: 300 });
    expect(declared()).toEqual({ height: "500px", top: "0px" });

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
    expect(write).not.toHaveBeenCalled();

    viewport.move({ height: 500 });
    viewport.move({ height: 500 });
    expect(write).toHaveBeenCalledExactlyOnceWith({ height: 500, top: 0 });

    viewport.move({ height: 800 });
    expect(write).toHaveBeenLastCalledWith(null);
  });

  it("stops following and drops its lengths when stopped", () => {
    const viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    const end = showVisibleArea();
    viewport.move({ height: 500 });
    end?.();
    expect(declared()).toEqual({ height: "", top: "" });

    viewport.move({ height: 460 });
    expect(declared()).toEqual({ height: "", top: "" });
  });

  it("leaves the dynamic viewport in place without the API", () => {
    vi.stubGlobal("visualViewport", undefined);
    expect(showVisibleArea()).toBeNull();
    expect(declared()).toEqual({ height: "", top: "" });
  });
});

describe("software keyboard", () => {
  let viewport: FakeViewport;
  let search: HTMLElement;
  const root = document.documentElement;

  beforeEach(() => {
    viewport = new FakeViewport();
    vi.stubGlobal("visualViewport", viewport);
    vi.stubGlobal("innerWidth", 390);
    vi.stubGlobal("innerHeight", viewport.height);
    search = render(createElement(LiveSearchInput)).getByRole("searchbox");
  });

  afterEach(() => {
    root.removeAttribute("data-croffle-ios");
  });

  function resizeLayout(height: number) {
    vi.stubGlobal("innerHeight", height);
    viewport.move({ height });
  }

  it("hides the iOS app tabs from the first keyboard frame through the last", () => {
    root.dataset["croffleIos"] = "true";
    stop = showVisibleArea();
    search.focus();
    expect(root).not.toHaveAttribute("data-keyboard-open");
    viewport.move({ height: 798 });
    expect(root).not.toHaveAttribute("data-keyboard-open");

    for (const loss of [20, 58, 116, 240, 116, 58, 20]) {
      viewport.move({ height: 800 - loss, offsetTop: loss });
      expect(root).toHaveAttribute("data-keyboard-open");
    }

    viewport.move({ height: 799.5, offsetTop: 0 });
    expect(root).not.toHaveAttribute("data-keyboard-open");
    expect(search).toHaveFocus();
  });

  it("stays open through a full Safari pan and blur until the viewport returns", () => {
    stop = showVisibleArea();
    search.focus();
    expect(root).not.toHaveAttribute("data-keyboard-open");
    viewport.move({ height: 460, offsetTop: 340 });
    expect(root).toHaveAttribute("data-keyboard-open");
    expect(declared()).toEqual({ height: "460px", top: "340px" });

    search.blur();
    viewport.move({ height: 550, offsetTop: 120 });
    expect(root).toHaveAttribute("data-keyboard-open");
    viewport.move({ height: 800, offsetTop: 0 });
    expect(root).not.toHaveAttribute("data-keyboard-open");
  });

  it("follows Android's resizing layout and dismissal without blur", () => {
    stop = showVisibleArea();
    search.focus();
    resizeLayout(740);
    resizeLayout(680);
    expect(root).toHaveAttribute("data-keyboard-open");
    resizeLayout(480);
    resizeLayout(800);
    expect(search).toHaveFocus();
    expect(root).not.toHaveAttribute("data-keyboard-open");

    resizeLayout(480);
    expect(root).toHaveAttribute("data-keyboard-open");
    stop?.();
    expect(root).not.toHaveAttribute("data-keyboard-open");
    resizeLayout(800);
    resizeLayout(480);
    expect(root).not.toHaveAttribute("data-keyboard-open");
  });

  it("ignores ordinary resizing, browser bars, pinch zoom and rotation", () => {
    stop = showVisibleArea();
    resizeLayout(600);
    expect(root).not.toHaveAttribute("data-keyboard-open");
    search.focus();
    viewport.move({ height: 540 });
    expect(root).not.toHaveAttribute("data-keyboard-open");
    viewport.move({ height: 270, scale: 2 });
    expect(root).not.toHaveAttribute("data-keyboard-open");
    viewport.move({ height: 600, scale: 1 });

    vi.stubGlobal("innerWidth", 800);
    resizeLayout(390);
    expect(root).not.toHaveAttribute("data-keyboard-open");
    resizeLayout(180);
    expect(root).toHaveAttribute("data-keyboard-open");
    vi.stubGlobal("innerWidth", 390);
    resizeLayout(800);
    expect(root).not.toHaveAttribute("data-keyboard-open");
  });
});
