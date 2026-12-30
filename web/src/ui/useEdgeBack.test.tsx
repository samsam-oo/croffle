import { createEvent, fireEvent, render, screen } from "@testing-library/react";
import { useRef, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useEdgeBack } from "./useEdgeBack";

type Point = readonly [x: number, y: number];

const WIDTH = 400;

/** What stands in for one Web Animation; jsdom has none. */
class Motion {
  onfinish: (() => void) | null = null;
  oncancel: (() => void) | null = null;
  canceled = false;
  readonly from: string;
  readonly to: string;
  readonly span: number;
  readonly easing: string;

  constructor(from: string, to: string, span: number, easing: string) {
    this.from = from;
    this.to = to;
    this.span = span;
    this.easing = easing;
  }

  /** Velocity in px/ms at the beginning of the slide. */
  get releaseSpeed() {
    const [, x, y] = /^cubic-bezier\(([^,]+),([^,]+)/.exec(this.easing) ?? [];
    const px = (value: string) =>
      parseFloat(value.slice(value.indexOf("(") + 1));
    return (
      ((px(this.to) - px(this.from)) / this.span) * (Number(y) / Number(x))
    );
  }

  cancel() {
    this.canceled = true;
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
    const from = Array.isArray(path) ? path[0] : undefined;
    const to = Array.isArray(path) ? path.at(-1) : undefined;
    if (
      typeof from !== "string" ||
      typeof to !== "string" ||
      typeof options !== "object" ||
      typeof options.duration !== "number"
    ) {
      throw new Error("not a move of the surface");
    }
    const motion = new Motion(
      from,
      to,
      options.duration,
      options.easing ?? "linear",
    );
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
  init: TouchEventInit = {},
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
  detail = false,
  children,
}: {
  readonly enabled?: boolean;
  readonly onBack: () => void;
  readonly detail?: boolean;
  readonly children?: ReactNode;
}) {
  const home = useRef<HTMLElement>(null);
  const active = useRef<HTMLElement>(null);
  const surface = detail ? active : home;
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

function expectResting(surface: HTMLElement) {
  expect(surface).not.toHaveAttribute("data-edge-back");
  expect(surface.style.transform).toBe("");
  expect(surface.style.transitionProperty).toBe("");
}

/** Expects that a touch left the page alone. */
function expectUntouched(onBack: () => void, surface: HTMLElement) {
  expect(motions).toHaveLength(0);
  expectResting(surface);
  expect(onBack).not.toHaveBeenCalled();
}

/** Expects that the surface slides home and stays. */
function expectReturn(onBack: () => void, surface: HTMLElement) {
  expect(motions.at(-1)?.to).toBe("translate3d(0px, 0px, 0px)");
  land();
  expect(onBack).not.toHaveBeenCalled();
  expectResting(surface);
  expect(motions.every(({ canceled }) => canceled)).toBe(true);
}

describe("useEdgeBack", () => {
  it("tracks each move immediately, then slides off once before going back", () => {
    const { onBack, surface, text } = show();
    touch("touchStart", text, [[5, 300]], 0);
    expect(touch("touchMove", text, [[75, 304]], 8)).toBe(false);
    expect(surface).toHaveAttribute("data-edge-back", "");
    expect(surface.style.transitionProperty).toBe("none");
    expect(surface.style.transform).toBe("translate3d(60px, 0px, 0px)");
    expect(touch("touchMove", text, [[115, 304]], 12)).toBe(false);
    expect(surface.style.transform).toBe("translate3d(100px, 0px, 0px)");
    touch("touchMove", text, [[315, 304]], 200);
    expect(surface.style.transform).toBe("translate3d(300px, 0px, 0px)");
    expect(motions).toHaveLength(0);

    touch("touchEnd", text, [], 400);
    expect(motions).toHaveLength(1);
    expect(motions[0]?.from).toBe("translate3d(300px, 0px, 0px)");
    expect(motions[0]?.to).toBe("translate3d(400px, 0px, 0px)");
    expect(motions.at(-1)?.releaseSpeed).toBe(0);
    expect(onBack).not.toHaveBeenCalled();
    onBack.mockImplementation(() => {
      // Held off the screen until the page behind it shows.
      expect(motions.at(-1)?.canceled).toBe(false);
      expect(surface).toHaveAttribute("data-edge-back");
    });
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expectResting(surface);
    expect(motions[0]?.canceled).toBe(true);
  });

  it("continues a flick from the last point reported on lift", () => {
    const { text, onBack } = show();
    touch("touchStart", text, [[5, 300]], 0);
    touch("touchMove", text, [[85, 300]], 80);
    touch("touchMove", text, [[105, 300]], 100);
    touch("touchEnd", text, [], 120, {
      changedTouches: [{ clientX: 125 } as Touch],
    });
    const slide = motions.at(-1);
    expect(slide?.from).toBe("translate3d(110px, 0px, 0px)");
    expect(slide?.releaseSpeed).toBeCloseTo(1, 1);
    land();
    expect(onBack).toHaveBeenCalledOnce();
  });

  it("picks up an arriving pane without counting its entrance toward a back swipe", () => {
    const { text, surface, onBack } = show();
    const finish = vi.fn();
    Object.defineProperty(surface, "getAnimations", {
      value: () => [{ animationName: "pane-in", finish }],
    });
    const bounds = vi
      .spyOn(surface, "getBoundingClientRect")
      .mockReturnValue(new DOMRect(12, 0, WIDTH, 800));
    const at = drag(text, [
      [5, 300],
      [40, 300],
      [210, 300],
    ]);
    expect(bounds).toHaveBeenCalledOnce();
    expect(finish).toHaveBeenCalledOnce();
    expect(surface.style.transform).toBe("translate3d(207px, 0px, 0px)");
    touch("touchEnd", text, [], at);
    expect(motions.at(-1)?.from).toBe("translate3d(207px, 0px, 0px)");
    expectReturn(onBack, surface);
  });

  it.each([1, 4])(
    "claims the exposed edge at x=%i on the way in, before any drag",
    (x) => {
      const onBack = vi.fn();
      const { container } = render(<Page onBack={onBack} />);
      const surface = screen.getByRole("main");
      const finish = vi.fn();
      Object.defineProperty(surface, "getAnimations", {
        value: () => [{ animationName: "pane-in", finish }],
      });
      // The pane can catch up to the point hit on its host by the time
      // touchstart runs. The first move still uses its current position.
      vi.spyOn(surface, "getBoundingClientRect")
        .mockReturnValueOnce(new DOMRect(x === 1 ? 16 : 3, 0, WIDTH, 800))
        .mockReturnValue(new DOMRect(2, 0, WIDTH, 800));
      touch("touchStart", container, [[x, 300]], 0);
      expect(touch("touchMove", container, [[x + 58, 300]], 24)).toBe(false);
      expect(finish).toHaveBeenCalledOnce();
      expect(surface.style.transform).toBe("translate3d(50px, 0px, 0px)");
      touch("touchEnd", container, [], 36);
      land();
      expect(onBack).toHaveBeenCalledOnce();
      expectResting(surface);
    },
  );

  it("catches a returning pane from the exposed edge without hiding the page behind it", () => {
    const onBack = vi.fn();
    const { container } = render(<div data-testid="slot" />);
    const slot = screen.getByTestId("slot");
    slot.style.display = "contents";
    render(<Page onBack={onBack} />, { container: slot });
    const surface = screen.getByRole("main");
    swipe(surface, [
      [5, 300],
      [150, 300],
    ]);
    const returning = motions[0];
    const bounds = vi.spyOn(surface, "getBoundingClientRect");
    bounds.mockReturnValueOnce(new DOMRect(90, 0, WIDTH, 800));
    touch("touchStart", container, [[5, 300]], 220);
    expect(returning?.canceled).toBe(false);
    bounds.mockReturnValue(new DOMRect(55, 0, WIDTH, 800));
    touch("touchMove", container, [[60, 300]], 240);
    expect(returning?.canceled).toBe(true);
    expect(surface.style.transform).toBe("translate3d(100px, 0px, 0px)");
    touch("touchMove", container, [[255, 300]], 300);
    touch("touchEnd", container, [], 400);
    returning?.onfinish?.();
    returning?.oncancel?.();
    expect(surface).toHaveAttribute("data-edge-back");
    expect(motions).toHaveLength(2);
    expect(motions[1]?.from).toBe("translate3d(295px, 0px, 0px)");
    expect(motions[1]?.canceled).toBe(false);
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expectResting(surface);
  });

  it("does not start a second swipe over a pane already leaving", () => {
    const { text, surface, onBack } = show();
    swipe(text, ACROSS);
    swipe(text, ACROSS);
    expect(motions).toHaveLength(1);
    land();
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expectResting(surface);
  });

  it("takes a reversal at lift back home from the final finger position", () => {
    const { text, surface, onBack } = show();
    touch("touchStart", text, [[5, 300]], 0);
    touch("touchMove", text, [[285, 300]], 200);
    touch("touchEnd", text, [], 220, {
      changedTouches: [{ clientX: 245 } as Touch],
    });
    expect(motions.at(-1)?.from).toBe("translate3d(230px, 0px, 0px)");
    expect(motions.at(-1)?.releaseSpeed).toBeLessThan(-1);
    expectReturn(onBack, surface);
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
    expect(motions.at(-1)?.releaseSpeed).toBeCloseTo(0);
    expectReturn(onBack, surface);
  });

  it.each(["cancel", "blur", "unmount"])(
    "drops the revealed pane on %s",
    (how) => {
      const { onBack, text, surface, unmount } = show();
      const at = drag(text, ACROSS);
      expect(surface).toHaveAttribute("data-edge-back");
      if (how === "cancel") {
        touch("touchCancel", text, [], at);
        expect(surface).toHaveAttribute("data-edge-back");
        land();
      } else if (how === "blur") {
        fireEvent(window, new Event("blur"));
      } else unmount();
      expectResting(surface);
      touch("touchEnd", text, [], at);
      land();
      expect(onBack).not.toHaveBeenCalled();
    },
  );

  it("returns when the system takes the touch", () => {
    const { onBack, surface, text } = show();
    const at = drag(text, ACROSS);
    touch("touchCancel", text, [], at, {
      changedTouches: [{ clientX: 300 } as Touch],
    });
    expect(motions.at(-1)?.from).toBe("translate3d(285px, 0px, 0px)");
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

  it("leaves both axes of a scrollable table to the browser", () => {
    const { onBack, surface } = show(
      <div
        ref={(element) => {
          if (element !== null) {
            element.style.overflowX = "auto";
            element.style.overflowY = "auto";
          }
        }}
      >
        <table>
          <tbody>
            <tr>
              <td>table cell</td>
            </tr>
          </tbody>
        </table>
      </div>,
    );
    const cell = screen.getByText("table cell");
    const viewport = cell.closest("table")?.parentElement;
    if (viewport === null || viewport === undefined) {
      throw new Error("the table has no viewport");
    }
    vi.spyOn(viewport, "scrollWidth", "get").mockReturnValue(900);
    vi.spyOn(viewport, "clientWidth", "get").mockReturnValue(390);
    vi.spyOn(viewport, "scrollHeight", "get").mockReturnValue(1200);
    vi.spyOn(viewport, "clientHeight", "get").mockReturnValue(300);
    viewport.scrollLeft = 120;
    viewport.scrollTop = 200;

    for (const path of [
      ACROSS,
      [
        [5, 300],
        [8, 240],
        [10, 160],
      ],
    ] as const) {
      touch("touchStart", cell, [[5, 300]], 0);
      for (const point of path.slice(1)) {
        expect(touch("touchMove", cell, [point], 100)).toBe(true);
      }
      touch("touchEnd", cell, [], 300);
    }
    expectUntouched(onBack, surface);
    expect(viewport.scrollLeft).toBe(120);
    expect(viewport.scrollTop).toBe(200);
  });

  it("leaves a finger alone while text is selected", () => {
    const { onBack, surface, text } = show();
    document.getSelection()?.selectAllChildren(text);
    swipe(text, ACROSS);
    expectUntouched(onBack, surface);
  });

  it("keeps the keyboard still during the slide and blurs before going back", () => {
    const { text, onBack } = show(
      <textarea
        className="
          min-h-8
          pointer-coarse:min-h-11
        "
      />,
    );
    const field = screen.getByRole("textbox");
    field.focus();
    onBack.mockImplementation(() => {
      expect(field).not.toHaveFocus();
    });
    swipe(text, ACROSS);
    expect(field).toHaveFocus();
    land();
    expect(onBack).toHaveBeenCalledOnce();
  });

  it("does not go back again when committing the field navigates", () => {
    const { text, onBack, surface } = show();
    text.tabIndex = 0;
    text.focus();
    text.addEventListener("blur", () => {
      window.history.pushState(null, "", "/chats/2");
    });
    swipe(text, ACROSS);
    land();
    expect(window.location.pathname).toBe("/chats/2");
    expect(onBack).not.toHaveBeenCalled();
    expect(surface).not.toHaveAttribute("data-edge-back");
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
    expectResting(surface);
    expect(onBack).not.toHaveBeenCalled();
  });

  it("resets a reused pane before a new route can be moved by the old slide", () => {
    const onBack = vi.fn();
    const view = render(<Page onBack={onBack} />);
    const surface = screen.getByRole("main");
    swipe(surface, ACROSS);
    const first = motions[0];
    window.history.pushState(null, "", "/chats/2");
    view.rerender(<Page onBack={onBack} />);
    expectResting(surface);
    expect(first?.canceled).toBe(true);

    window.history.pushState(null, "", "/");
    view.rerender(<Page onBack={onBack} />);
    drag(surface, ACROSS);
    first?.onfinish?.();
    first?.oncancel?.();
    expect(surface.style.transform).toBe("translate3d(265px, 0px, 0px)");
    expect(onBack).not.toHaveBeenCalled();
    touch("touchEnd", surface, [], 300);
    land();
    expect(onBack).toHaveBeenCalledOnce();
    expectResting(surface);
  });

  it("drops a detail's pending Back when its list takes over the same pane and URL", () => {
    const detailBack = vi.fn();
    const listBack = vi.fn();
    const view = render(<Page onBack={detailBack} detail />);
    const surface = screen.getByRole("main");
    swipe(surface, ACROSS);
    view.rerender(<Page onBack={listBack} />);
    land();
    expectResting(surface);
    expect(detailBack).not.toHaveBeenCalled();
    expect(listBack).not.toHaveBeenCalled();
    swipe(surface, ACROSS);
    land();
    expect(listBack).toHaveBeenCalledOnce();
  });

  it("restores the original styles if the browser cancels the slide", () => {
    const { text, surface, onBack } = show();
    surface.style.transform = "translateX(0px)";
    surface.style.transitionProperty = "opacity";
    swipe(text, ACROSS);
    motions[0]?.oncancel?.();
    land();
    expect(surface.style.transform).toBe("translateX(0px)");
    expect(surface.style.transitionProperty).toBe("opacity");
    expect(surface).not.toHaveAttribute("data-edge-back");
    expect(onBack).not.toHaveBeenCalled();
  });

  it.each(["disabled", "unmounted"] as const)(
    "puts the surface back when %s on the way, and does not go back",
    (how) => {
      const { onBack, surface, text, disable, unmount } = show();
      const at = drag(text, ACROSS);
      if (how === "disabled") disable();
      else unmount();
      expectResting(surface);
      touch("touchEnd", text, [], at);
      land();
      expect(motions).toHaveLength(0);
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

  it("tracks the finger but never slides when motion is reduced", () => {
    reduced = true;
    const { onBack, surface, text } = show();
    drag(text, ACROSS);
    expect(surface.style.transform).toBe("translate3d(265px, 0px, 0px)");
    touch("touchCancel", text, [], 300);
    expectResting(surface);
    expect(onBack).not.toHaveBeenCalled();
    onBack.mockImplementation(() => {
      expect(surface.style.transform).toBe("translate3d(400px, 0px, 0px)");
    });
    swipe(text, ACROSS);
    expect(onBack).toHaveBeenCalledOnce();
    expect(motions).toHaveLength(0);
    expectResting(surface);
  });

  it("does nothing outside the iOS app", () => {
    document.documentElement.removeAttribute("data-croffle-ios");
    const { onBack, surface, text } = show();
    swipe(text, ACROSS);
    expectUntouched(onBack, surface);
  });
});
