import { act, fireEvent, render } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { BotAvatar } from "./BotAvatar";
import { botFigure, figureParts } from "./botFigure";

const PHOTO = "/9j/AAAA";

/** What a browser has and jsdom does not. `see` says whether it is in view. */
function stubBrowser(reduced: boolean) {
  const observing = new Map<object, Set<Element>>();
  const listening = new Set<unknown>();
  const running = new Set<object>();
  type Report = (
    changes: { target: Element; isIntersecting: boolean }[],
  ) => void;
  const views = new Map<object, Report>();
  class Views {
    constructor(report: Report) {
      views.set(this, report);
    }
    observe(target: Element) {
      observing.set(this, (observing.get(this) ?? new Set()).add(target));
    }
    unobserve(target: Element) {
      observing.get(this)?.delete(target);
    }
    disconnect() {
      observing.delete(this);
      views.delete(this);
    }
  }
  vi.stubGlobal("IntersectionObserver", Views);
  vi.stubGlobal("matchMedia", (media: string) => ({
    matches: reduced && media.includes("reduced-motion"),
    addEventListener: (_: string, listener: unknown) => {
      listening.add(listener);
    },
    removeEventListener: (_: string, listener: unknown) => {
      listening.delete(listener);
    },
  }));
  Element.prototype.animate = () => {
    const animation = {
      playState: "running",
      pause() {
        this.playState = "paused";
        running.delete(this);
      },
      play() {
        this.playState = "running";
        running.add(this);
      },
      cancel() {
        this.playState = "idle";
        running.delete(this);
      },
    };
    running.add(animation);
    return animation as unknown as Animation;
  };
  return {
    observing,
    listening,
    running,
    see(isIntersecting: boolean) {
      act(() => {
        for (const [view, report] of views) {
          const targets = [...(observing.get(view) ?? [])];
          report(targets.map((target) => ({ target, isIntersecting })));
        }
      });
    },
  };
}

function hide(hidden: boolean) {
  vi.spyOn(document, "hidden", "get").mockReturnValue(hidden);
  document.dispatchEvent(new Event("visibilitychange"));
}

const mouth = (container: HTMLElement) =>
  container.querySelector('[data-part="lips"]')?.getAttribute("d");

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  Reflect.deleteProperty(Element.prototype, "animate");
});

it("shows a still picture of the mood, and a photo without one", () => {
  const { container, rerender } = render(
    <BotAvatar name="Scout" look="heart" mood="blocked" />,
  );
  const shown = () => container.querySelector("img")?.getAttribute("src");
  expect(shown()).toBe(botFigure("Scout", "medium", "heart", "blocked"));
  rerender(<BotAvatar name="Scout" photo={PHOTO} mood="blocked" alive />);
  expect(shown()).toBe(`data:image/jpeg;base64,${PHOTO}`);
  expect(container.querySelector("[data-figure]")).toBeNull();
});

it("lives as elements that say what they show, each with ids of its own", () => {
  const { container } = render(
    <>
      <BotAvatar name="Scout" look="scarf heart jetpack" mood="done" alive />
      <BotAvatar name="Scout" look="scarf heart jetpack" mood="done" alive />
    </>,
  );
  expect(container.querySelector("img")).toBeNull();
  const { glaze, temper } = figureParts("Scout");
  const figure = container.querySelector("[data-figure]");
  expect(figure).toHaveAttribute(
    "data-figure",
    `heart ${glaze} scarf ${temper}`,
  );
  expect(figure).toHaveAttribute("data-mood", "done");
  expect(figure?.closest("[aria-hidden=true]")).not.toBeNull();
  const ids = Array.from(container.querySelectorAll("[id]"), ({ id }) => id);
  expect(ids.length).toBeGreaterThan(0);
  expect(new Set(ids).size).toBe(ids.length);
  // The engine's policy blocks styles in markup.
  expect(container.querySelector("svg [style], svg style")).toBeNull();
});

it("moves only while it can be seen, and leaves nothing behind", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  const listen = vi.spyOn(document, "addEventListener");
  const unlisten = vi.spyOn(document, "removeEventListener");
  const { container, unmount } = render(
    <StrictMode>
      <BotAvatar name="Scout" mood="idle" alive />
    </StrictMode>,
  );
  expect(browser.running.size).toBe(0);
  browser.see(true);
  expect(browser.running.size).toBeGreaterThan(0);
  // One figure, although it was mounted twice.
  expect(container.querySelectorAll('[data-part="lips"]')).toHaveLength(1);
  browser.see(false);
  expect(browser.running.size).toBe(0);
  browser.see(true);
  expect(browser.running.size).toBeGreaterThan(0);
  hide(true);
  expect(browser.running.size).toBe(0);
  hide(false);
  expect(browser.running.size).toBeGreaterThan(0);
  unmount();
  expect(browser.running.size).toBe(0);
  expect(browser.observing.size).toBe(0);
  expect(browser.listening.size).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
  const count = (spy: typeof listen | typeof unlisten) =>
    spy.mock.calls.filter(([type]) => type === "visibilitychange").length;
  expect(count(unlisten)).toBe(count(listen));
});

it("blends its face into another mood and ends as that mood's own", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  const avatar = (mood: "idle" | "done") => (
    <BotAvatar name="Scout" look="lively" mood={mood} alive />
  );
  const { container, rerender } = render(avatar("idle"));
  const idle = mouth(container);
  const part = container.querySelector('[data-part="lips"]');
  browser.see(true);
  rerender(avatar("done"));
  expect(mouth(container)).toBe(idle);
  vi.advanceTimersByTime(150);
  const between = mouth(container);
  vi.advanceTimersByTime(850);
  const done = mouth(container);
  expect(new Set([idle, between, done]).size).toBe(3);
  expect(container.querySelector('[data-part="lips"]')).toBe(part);
  const fresh = render(avatar("done"));
  expect(mouth(fresh.container)).toBe(done);
});

it("changes its face at once and stays still under reduced motion", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(true);
  const { container, rerender } = render(
    <BotAvatar name="Scout" mood="idle" alive />,
  );
  browser.see(true);
  const idle = mouth(container);
  rerender(<BotAvatar name="Scout" mood="done" alive />);
  expect(mouth(container)).not.toBe(idle);
  expect(browser.running.size).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
});

function pass(ms: number) {
  act(() => {
    vi.advanceTimersByTime(ms);
  });
}

const still = (container: HTMLElement) =>
  container.querySelector("img:not(.invisible)")?.getAttribute("src");

it("comes to rest as the still picture before that takes its place", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  const { container, rerender } = render(
    <BotAvatar name="Scout" look="lively" mood="working" alive />,
  );
  browser.see(true);
  const working = mouth(container);
  rerender(<BotAvatar name="Scout" look="lively" mood="done" />);
  // Still itself, and on its way.
  expect(mouth(container)).toBe(working);
  expect(still(container)).toBeUndefined();
  pass(200);
  expect(mouth(container)).not.toBe(working);
  expect(still(container)).toBeUndefined();
  pass(1500);
  expect(still(container)).toBe(botFigure("Scout", "medium", "lively", "done"));
  expect(container.querySelector("[data-figure]")).toBeNull();
  expect(browser.running.size).toBe(0);
  expect(browser.observing.size).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
});

it("comes alive from what its still picture shows", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  const { container, rerender } = render(
    <BotAvatar name="Scout" look="lively" mood="blocked" />,
  );
  const blocked = mouth(
    render(<BotAvatar name="Scout" look="lively" mood="blocked" alive />)
      .container,
  );
  rerender(<BotAvatar name="Scout" look="lively" mood="working" alive />);
  expect(mouth(container)).toBe(blocked);
  browser.see(true);
  expect(mouth(container)).toBe(blocked);
  pass(1500);
  expect(mouth(container)).not.toBe(blocked);
});

it("moves to another mood while it holds still, if anyone can see it", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(10, 10, 32, 32),
  );
  const { container, rerender } = render(
    <BotAvatar name="Scout" mood="idle" />,
  );
  const change = (mood: "blocked" | "idle") => {
    rerender(<BotAvatar name="Scout" mood={mood} />);
    return container.querySelector("[data-figure]");
  };
  expect(change("blocked")).not.toBeNull();
  browser.see(true);
  pass(1500);
  expect(still(container)).toBe(
    botFigure("Scout", "medium", undefined, "blocked"),
  );
  expect(container.querySelector("[data-figure]")).toBeNull();
  // Under another pane.
  document.body.dataset["parked"] = "";
  expect(change("idle")).toBeNull();
  delete document.body.dataset["parked"];
  expect(still(container)).toBe(
    botFigure("Scout", "medium", undefined, "idle"),
  );
});

it("only swaps its picture beside a message, whose mood it follows", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(
    new DOMRect(10, 10, 32, 32),
  );
  const { container, rerender } = render(
    <BotAvatar name="Scout" size="thread" mood="thinking" />,
  );
  rerender(<BotAvatar name="Scout" size="thread" mood="done" />);
  expect(still(container)).toBe(
    botFigure("Scout", "medium", undefined, "done"),
  );
  expect(container.querySelector("[data-figure]")).toBeNull();
  expect(browser.running.size).toBe(0);
});

it("smiles for a moment when it is pressed, unless nothing may move", () => {
  vi.useFakeTimers();
  for (const reduced of [false, true]) {
    const browser = stubBrowser(reduced);
    const { container, unmount } = render(
      <BotAvatar name="Scout" mood="blocked" alive />,
    );
    browser.see(true);
    const own = mouth(container);
    const avatar = container.querySelector("[data-figure]")?.parentElement;
    if (!avatar) throw new Error("no avatar");
    const press = () => {
      fireEvent.pointerDown(avatar, { button: 0 });
      fireEvent.pointerUp(avatar);
    };
    press();
    if (reduced) {
      expect(mouth(container)).toBe(own);
      expect(browser.running.size).toBe(0);
    } else {
      expect(mouth(container)).not.toBe(own);
      pass(2000);
      expect(mouth(container)).toBe(own);
      // A press that turns into a scroll is none.
      fireEvent.pointerDown(avatar, { button: 0 });
      fireEvent.pointerCancel(avatar);
      fireEvent.pointerUp(avatar);
      expect(mouth(container)).toBe(own);
    }
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  }
});

it("holds still under another pane, and goes on when that has gone", async () => {
  const browser = stubBrowser(false);
  render(<BotAvatar name="Scout" mood="working" alive />);
  browser.see(true);
  expect(browser.running.size).toBeGreaterThan(0);
  document.body.dataset["parked"] = "";
  await Promise.resolve();
  expect(browser.running.size).toBe(0);
  delete document.body.dataset["parked"];
  await Promise.resolve();
  expect(browser.running.size).toBeGreaterThan(0);
});

it("stands still in a crowded list while that scrolls, but not in a chat that follows a reply", () => {
  vi.useFakeTimers();
  const browser = stubBrowser(false);
  const pane = (label: string, names: readonly string[]) => (
    <div aria-label={label}>
      {names.map((name) => (
        <BotAvatar key={name} name={name} mood="working" alive />
      ))}
    </div>
  );
  const { getByLabelText } = render(
    <>
      {pane("list", ["Ada", "Bo", "Cy", "Di", "Ed", "Flo", "Gus", "Hal"])}
      {pane("chat", ["Scout"])}
    </>,
  );
  browser.see(true);
  pass(1500);
  const all = browser.running.size;
  const [list, chat] = [getByLabelText("list"), getByLabelText("chat")];
  list.dispatchEvent(new Event("scroll"));
  const others = browser.running.size;
  expect(others).toBeGreaterThan(0);
  expect(others).toBeLessThan(all / 4);
  chat.dispatchEvent(new Event("scroll"));
  expect(browser.running.size).toBe(others);
  // For as long as it goes on.
  pass(100);
  list.dispatchEvent(new Event("scroll"));
  pass(100);
  expect(browser.running.size).toBe(others);
  pass(100);
  expect(browser.running.size).toBe(all);
});
