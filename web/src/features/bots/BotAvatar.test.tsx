import { act, render } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { BotAvatar } from "./BotAvatar";
import { botFigure, figureParts } from "./botFigure";

const PHOTO = "/9j/AAAA";

/** What a browser has and jsdom does not. `see` says whether it is in view. */
function stubBrowser(reduced: boolean) {
  const observing = new Set<object>();
  const listening = new Set<unknown>();
  const running = new Set<object>();
  type Report = (changes: { isIntersecting: boolean }[]) => void;
  const views = new Map<object, Report>();
  class Sizes {
    observe() {
      observing.add(this);
    }
    disconnect() {
      observing.delete(this);
      views.delete(this);
    }
  }
  class Views extends Sizes {
    constructor(report: Report) {
      super();
      views.set(this, report);
    }
  }
  vi.stubGlobal("IntersectionObserver", Views);
  vi.stubGlobal("ResizeObserver", Sizes);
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
        for (const report of views.values()) report([{ isIntersecting }]);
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
