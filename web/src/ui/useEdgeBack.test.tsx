import { createEvent, fireEvent, render, screen } from "@testing-library/react";
import { useRef, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useEdgeBack } from "./useEdgeBack";

type Point = readonly [x: number, y: number];

const WIDTH = 400;

/** What stands in for one Web Animation; jsdom has none. */
class Motion {
  currentTime = 0;
  onfinish: (() => void) | null = null;
  playing = true;
  canceled = false;
  readonly to: string;
  readonly span: number;

  constructor(to: string, span: number) {
    this.to = to;
    this.span = span;
  }

  pause() {
    this.playing = false;
  }

  cancel() {
    this.canceled = true;
  }

  /** How far along it is, 0 to 1. */
  get progress() {
    return this.currentTime / this.span;
  }
}

let motions: Motion[] = [];
let reduced = false;

beforeEach(() => {
  document.documentElement.dataset["croffleIos"] = "true";
  motions = [];
  reduced = false;
  vi.stubGlobal("matchMedia", () => ({ matches: reduced }));
  vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(WIDTH);
  HTMLElement.prototype.animate = (keyframes, options) => {
    const path =
      keyframes === null || Array.isArray(keyframes)
        ? undefined
        : keyframes["transform"];
    const to = Array.isArray(path) ? path.at(-1) : undefined;
    const duration = typeof options === "object" ? options.duration : undefined;
    if (typeof to !== "string" || typeof duration !== "number") {
      throw new Error("not a move of the surface");
    }
    const motion = new Motion(to, duration);
    motions.push(motion);
    return motion as unknown as Animation;
  };
});

afterEach(() => {
  Reflect.deleteProperty(HTMLElement.prototype, "animate");
  document.documentElement.removeAttribute("data-croffle-ios");
  document.getSelection()?.removeAllRanges();
});

/** Fires a touch event at `at` ms with the fingers left on the screen. */
function touch(
  kind: "touchStart" | "touchMove" | "touchEnd" | "touchCancel",
  target: Element,
  fingers: readonly Point[],
  at: number,
  init: EventInit = {},
) {
  const event = createEvent[kind](target, init);
  Object.defineProperty(event, "touches", {
    value: fingers.map(([clientX, clientY]) => ({ clientX, clientY })),
  });
  Object.defineProperty(event, "timeStamp", { value: at });
  return fireEvent(target, event);
}

/** Moves one finger along `path`, a point every `step` ms, still down. */
function drag(target: Element, path: readonly Point[], step = 100) {
  path.forEach((point, index) => {
    touch(
      index === 0 ? "touchStart" : "touchMove",
      target,
      [point],
      index * step,
    );
  });
  return path.length * step;
}

function swipe(target: Element, path: readonly Point[], step = 100) {
  touch("touchEnd", target, [], drag(target, path, step));
}

/** From the edge to past the middle, too slow for a flick at the end. */
const ACROSS: readonly Point[] = [
  [5, 300],
  [130, 305],
  [280, 310],
];

function Page({
  enabled = true,
  onBack,
  children,
}: {
  readonly enabled?: boolean;
  readonly onBack: () => void;
  readonly children?: ReactNode;
}) {
  const surface = useRef<HTMLElement>(null);
  useEdgeBack(surface, enabled, onBack);
  return (
    <main ref={surface}>
      <p>Hello</p>
      {children}
    </main>
  );
}

function show(children?: ReactNode) {
  const onBack = vi.fn();
  const view = render(<Page onBack={onBack}>{children}</Page>);
  return {
    onBack,
    surface: screen.getByRole("main"),
    text: screen.getByText("Hello"),
    disable: () => {
      view.rerender(
        <Page onBack={onBack} enabled={false}>
          {children}
        </Page>,
      );
    },
    unmount: view.unmount,
  };
}

/** Ends the slide under way, as the browser does. */
function land() {
  motions.at(-1)?.onfinish?.();
}

/** Expects that a touch left the page alone. */
function expectUntouched(onBack: () => void, surface: Element) {
  expect(motions).toHaveLength(0);
  expect(surface).not.toHaveAttribute("data-edge-back");
  expect(onBack).not.toHaveBeenCalled();
}

/** Expects that the surface slides home and stays. */
function expectReturn(onBack: () => void, surface: Element) {
  expect(motions.at(-1)?.to).toBe("translateX(0px)");
  land();
  expect(onBack).not.toHaveBeenCalled();
  expect(surface).not.toHaveAttribute("data-edge-back");
  expect(motions.every(({ canceled }) => canceled)).toBe(true);
}

describe("useEdgeBack", () => {
  it("moves the surface with the finger, and goes back once it is off", () => {
    const { onBack, surface, text } = show();
    touch("touchStart", text, [[5, 300]], 0);
    expect(touch("touchMove", text, [[115, 304]], 100)).toBe(false);
    expect(surface).toHaveAttribute("data-edge-back", "");
    expect(motions[0]?.playing).toBe(false);
    expect(motions[0]?.progress).toBeCloseTo(100 / WIDTH);
    touch("touchMove", text, [[315, 304]], 200);
    expect(motions[0]?.progress).toBeCloseTo(300 / WIDTH);

    touch("touchEnd", text, [], 400);
    expect(motions.at(-1)?.to).toBe("translateX(400px)");
    expect(onBack).not.toHaveBeenCalled();
    onBack.mockImplementation(() => {
      // Held off the screen until the page behind it shows.
      expect(motions.at(-1)?.canceled).toBe(false);
      expect(surface).toHaveAttribute("data-edge-back");
    });
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expect(surface).not.toHaveAttribute("data-edge-back");
    expect(motions.every(({ canceled }) => canceled)).toBe(true);
  });

  it("goes back once when the change ends the swipes in the middle of it", () => {
    const { onBack, surface, text, disable } = show();
    onBack.mockImplementation(disable);
    swipe(text, ACROSS);
    land();
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expect(surface).not.toHaveAttribute("data-edge-back");
  });

  it("takes a short flick", () => {
    const { onBack, text } = show();
    swipe(
      text,
      [
        [5, 300],
        [30, 300],
        [60, 300],
      ],
      16,
    );
    land();
    expect(onBack).toHaveBeenCalledOnce();
  });

  it.each<[string, readonly Point[], number]>([
    [
      "short of the middle",
      [
        [5, 300],
        [100, 300],
        [120, 300],
      ],
      100,
    ],
    [
      "flicked back",
      [
        [5, 300],
        [100, 300],
        [200, 300],
        [300, 300],
        [270, 300],
        [240, 300],
      ],
      16,
    ],
    [
      "barely moved, however fast",
      [
        [5, 300],
        [25, 300],
      ],
      16,
    ],
  ])("returns when %s", (_, path, step) => {
    const { onBack, surface, text } = show();
    swipe(text, path, step);
    expectReturn(onBack, surface);
  });

  it("takes no flick from a finger that came to rest", () => {
    const { onBack, surface, text } = show();
    const path: readonly Point[] = [
      [5, 300],
      [100, 300],
      [150, 300],
    ];
    drag(text, path, 16);
    touch("touchEnd", text, [], 500);
    expectReturn(onBack, surface);
  });

  it("returns when the system takes the touch", () => {
    const { onBack, surface, text } = show();
    const at = drag(text, ACROSS);
    touch("touchCancel", text, [], at);
    expectReturn(onBack, surface);
  });

  it("returns when a second finger joins", () => {
    const { onBack, surface, text } = show();
    const at = drag(text, ACROSS);
    touch(
      "touchMove",
      text,
      [
        [300, 310],
        [200, 500],
      ],
      at,
    );
    touch("touchEnd", text, [], at + 100);
    expectReturn(onBack, surface);
  });

  it("follows a finger whose element a render took away", () => {
    const { onBack, text } = show();
    touch("touchStart", text, [[5, 300]], 0);
    text.remove();
    touch("touchMove", text, [[280, 300]], 100);
    touch("touchEnd", text, [], 300);
    land();
    expect(onBack).toHaveBeenCalledOnce();
  });

  it.each<[string, readonly Point[]]>([
    [
      "from further in",
      [
        [40, 300],
        [300, 300],
      ],
    ],
    [
      "that scrolls",
      [
        [5, 300],
        [15, 340],
        [300, 340],
      ],
    ],
    [
      "that goes left",
      [
        [25, 300],
        [5, 300],
        [300, 300],
      ],
    ],
    [
      "that is a tap",
      [
        [5, 300],
        [13, 303],
      ],
    ],
  ])("leaves a touch alone %s", (_, path) => {
    const { onBack, surface, text } = show();
    touch("touchStart", text, [path[0] ?? [0, 0]], 0);
    for (const point of path.slice(1)) {
      expect(touch("touchMove", text, [point], 100)).toBe(true);
    }
    touch("touchEnd", text, [], 200);
    expectUntouched(onBack, surface);
  });

  it("leaves two fingers, a long press and a scroll under way alone", () => {
    const { onBack, surface, text } = show();
    touch(
      "touchStart",
      text,
      [
        [5, 300],
        [20, 400],
      ],
      0,
    );
    touch("touchMove", text, [[300, 300]], 100);
    touch("touchEnd", text, [], 200);

    touch("touchStart", text, [[5, 300]], 1000);
    touch("touchMove", text, [[300, 300]], 1400);
    touch("touchEnd", text, [], 1500);

    touch("touchStart", text, [[5, 300]], 2000);
    touch("touchMove", text, [[300, 300]], 2100, { cancelable: false });
    touch("touchEnd", text, [], 2200);
    expectUntouched(onBack, surface);
  });

  it.each<[string, ReactNode]>([
    [
      "a field",
      <textarea
        key="field"
        data-testid="own"
        className="
          min-h-8
          pointer-coarse:min-h-11
        "
      />,
    ],
    [
      "a slider",
      <input
        key="slider"
        type="range"
        data-testid="own"
        className="
          min-h-8
          pointer-coarse:min-h-11
        "
      />,
    ],
    ["a screen", <canvas key="screen" data-testid="own" />],
    [
      "a drag handle",
      <span
        key="handle"
        ref={(element) => {
          if (element !== null) element.style.touchAction = "none";
        }}
        data-testid="own"
      />,
    ],
    [
      "an open menu",
      <div key="menu" role="menu">
        <span data-testid="own" />
      </div>,
    ],
  ])("leaves a finger on %s alone", (_, child) => {
    const { onBack, surface } = show(child);
    swipe(screen.getByTestId("own"), ACROSS);
    expectUntouched(onBack, surface);
  });

  it("leaves code that scrolls sideways alone, but not code that fits", () => {
    const { onBack, surface } = show(
      <pre
        ref={(element) => {
          if (element !== null) element.style.overflowX = "auto";
        }}
      >
        <code>code</code>
      </pre>,
    );
    const code = screen.getByText("code");
    const wide = vi
      .spyOn(Element.prototype, "scrollWidth", "get")
      .mockImplementation(function (this: Element) {
        return this.tagName === "PRE" ? 900 : 0;
      });
    swipe(code, ACROSS);
    expectUntouched(onBack, surface);

    wide.mockReturnValue(0);
    swipe(code, ACROSS);
    land();
    expect(onBack).toHaveBeenCalledOnce();
  });

  it("leaves a finger alone while text is selected", () => {
    const { onBack, surface, text } = show();
    document.getSelection()?.selectAllChildren(text);
    swipe(text, ACROSS);
    expectUntouched(onBack, surface);
  });

  it("takes the focus from a field once it leaves, not before", () => {
    const { text } = show(
      <textarea
        className="
          min-h-8
          pointer-coarse:min-h-11
        "
      />,
    );
    const field = screen.getByRole("textbox");
    field.focus();
    const at = drag(text, ACROSS);
    expect(field).toHaveFocus();
    touch("touchEnd", text, [], at);
    expect(field).not.toHaveFocus();
  });

  it("does not go back from a page opened meanwhile", () => {
    const { onBack, surface, text } = show();
    swipe(text, ACROSS);
    window.history.pushState(null, "", "/chats/2");
    land();
    expect(onBack).not.toHaveBeenCalled();
    expect(surface).not.toHaveAttribute("data-edge-back");

    const at = drag(text, ACROSS);
    window.history.pushState(null, "", "/chats/3");
    touch("touchEnd", text, [], at);
    expectReturn(onBack, surface);
  });

  it.each(["disabled", "unmounted"] as const)(
    "puts the surface back when %s on the way, and does not go back",
    (how) => {
      const { onBack, surface, text, disable, unmount } = show();
      const at = drag(text, ACROSS);
      if (how === "disabled") disable();
      else unmount();
      expect(surface).not.toHaveAttribute("data-edge-back");
      touch("touchEnd", text, [], at);
      land();
      expect(motions).toHaveLength(1);
      expect(motions[0]?.canceled).toBe(true);
      expect(onBack).not.toHaveBeenCalled();
    },
  );

  it("does not go back when disabled during the slide", () => {
    const { onBack, surface, text, disable } = show();
    swipe(text, ACROSS);
    disable();
    land();
    expect(onBack).not.toHaveBeenCalled();
    expect(surface).not.toHaveAttribute("data-edge-back");
  });

  it("goes back without a slide when motion is reduced", () => {
    reduced = true;
    const { onBack, surface, text } = show();
    swipe(text, ACROSS);
    expect(onBack).toHaveBeenCalledOnce();
    expect(motions).toHaveLength(1);
    expect(motions[0]?.canceled).toBe(true);
    expect(surface).not.toHaveAttribute("data-edge-back");
  });

  it("does nothing outside the iOS app", () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const { onBack, surface, text } = show();
    swipe(text, ACROSS);
    expectUntouched(onBack, surface);
  });
});
