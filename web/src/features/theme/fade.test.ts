import { readFileSync } from "node:fs";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const html = document.documentElement;

/** The view transitions the page started, each until the test ends it. */
let started: { finish: () => Promise<void> }[] = [];

/** A browser with view transitions; the page changes when asked to. */
function withViewTransitions() {
  const start = vi.fn((change: () => void) => {
    change();
    let end: () => void = () => undefined;
    const finished = new Promise<void>((resolve) => {
      end = resolve;
    });
    started.push({
      finish: async () => {
        end();
        await finished;
        await Promise.resolve();
      },
    });
    // As when the browser skips the fade.
    return { ready: Promise.reject(new Error("skipped")), finished };
  });
  Object.defineProperty(document, "startViewTransition", {
    configurable: true,
    value: start,
  });
  return start;
}

/** What the system prefers: `reduce` for less motion. */
function system(prefers: { dark?: boolean; reduce?: boolean }) {
  vi.stubGlobal("matchMedia", (media: string) =>
    Object.assign(new EventTarget(), {
      matches: media.includes("reduce")
        ? prefers.reduce === true
        : prefers.dark === true,
    }),
  );
}

async function load() {
  vi.resetModules();
  return import("./theme");
}

const dark = () => html.classList.contains("dark");

beforeEach(() => {
  started = [];
  Object.defineProperty(document, "getAnimations", {
    configurable: true,
    value: () => [],
  });
});

afterEach(() => {
  vi.useRealTimers();
  Reflect.deleteProperty(document, "startViewTransition");
  Reflect.deleteProperty(document, "getAnimations");
  html.classList.remove("dark");
  html.removeAttribute("data-theme-fade");
  document.head.replaceChildren();
  localStorage.clear();
});

describe("a change of the theme", () => {
  it("fades, but not at the start or without a change", async () => {
    const start = withViewTransitions();
    const { restoreTheme, showTheme } = await load();
    localStorage.setItem("croffle.theme", "dark");
    restoreTheme();
    showTheme("dark");
    expect(dark()).toBe(true);
    expect(start).not.toHaveBeenCalled();
    showTheme("light");
    expect(dark()).toBe(false);
    expect(start).toHaveBeenCalledOnce();
  });

  it("ends on the last of several quick ones, one fade at a time", async () => {
    const start = withViewTransitions();
    const { showTheme } = await load();
    showTheme("dark");
    showTheme("light");
    showTheme("dark");
    showTheme("light");
    expect(dark()).toBe(true);
    expect(start).toHaveBeenCalledOnce();
    await started[0]?.finish();
    expect(dark()).toBe(false);
    expect(start).toHaveBeenCalledTimes(2);

    // Back to where the running fade leads: nothing is left to do.
    showTheme("dark");
    showTheme("light");
    await started[1]?.finish();
    expect(dark()).toBe(false);
    expect(start).toHaveBeenCalledTimes(2);
  });

  it("is instant with reduced motion and on a hidden page", async () => {
    const start = withViewTransitions();
    system({ reduce: true });
    const { showTheme } = await load();
    showTheme("dark");
    expect(dark()).toBe(true);
    system({});
    vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    showTheme("light");
    expect(dark()).toBe(false);
    expect(start).not.toHaveBeenCalled();
    expect(html).not.toHaveAttribute("data-theme-fade");
  });

  it("transitions every element only meanwhile without view transitions", async () => {
    vi.useFakeTimers();
    const { showTheme } = await load();
    showTheme("dark");
    expect(html).toHaveAttribute("data-theme-fade");
    vi.advanceTimersByTime(400);
    showTheme("light");
    expect(dark()).toBe(false);
    vi.advanceTimersByTime(400);
    expect(html).toHaveAttribute("data-theme-fade");
    vi.advanceTimersByTime(100);
    expect(html).not.toHaveAttribute("data-theme-fade");
  });

  it("takes the browser's own surfaces along", async () => {
    const page = readFileSync(
      `${import.meta.dirname}/../../../index.html`,
      "utf8",
    );
    const { head } = new DOMParser().parseFromString(page, "text/html");
    document.head.append(...head.querySelectorAll("meta"));
    const content = (name: string) =>
      document.querySelector(`meta[name="${name}"]`)?.getAttribute("content");
    const { showTheme } = await load();
    showTheme("dark");
    expect(content("color-scheme")).toBe("dark");
    const bar = content("theme-color");
    showTheme("light");
    expect(content("color-scheme")).toBe("light");
    expect(content("theme-color")).not.toBe(bar);
  });
});

describe("the first paint", () => {
  afterEach(() => {
    for (const name of Object.keys(html.dataset)) {
      Reflect.deleteProperty(html.dataset, name);
    }
  });

  async function first() {
    vi.resetModules();
    await import("./first");
    return dark();
  }

  it.each([
    { saved: "dark", prefers: false, shown: true },
    { saved: "light", prefers: true, shown: false },
    { saved: "system", prefers: true, shown: true },
    { saved: null, prefers: true, shown: true },
    { saved: null, prefers: false, shown: false },
    { saved: "Dark", prefers: false, shown: false },
  ])(
    "shows $saved, with a dark system $prefers",
    async ({ saved, prefers, shown }) => {
      system({ dark: prefers });
      if (saved !== null) localStorage.setItem("croffle.theme", saved);
      await expect(first()).resolves.toBe(shown);
    },
  );

  it("follows the system where web storage is denied", async () => {
    system({ dark: true });
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new DOMException("denied", "SecurityError");
    });
    await expect(first()).resolves.toBe(true);
  });

  it("goes by the window of an app that keeps the choice", async () => {
    system({ dark: true });
    localStorage.setItem("croffle.theme", "light");
    html.dataset["crofflePreferences"] = "true";
    // An older Mac app says nothing for Light.
    await expect(first()).resolves.toBe(false);
    html.dataset["croffleSystemTheme"] = "true";
    await expect(first()).resolves.toBe(true);
  });
});
