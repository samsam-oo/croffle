import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { setImmediate } from "node:timers/promises";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

import page from "../index.html?raw";
import type { Preferences } from "./preferences";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

const DEFAULTS: Preferences = { theme: "system", compact: null, roster: null };
const CHOSEN: Preferences = { theme: "dark", compact: false, roster: 320 };

const html = document.documentElement;
const invoked = vi.mocked(invoke);

/** The bot list's default width of 17.5rem, and that a step of 1rem wider. */
const DEFAULT_WIDTH = 280;
const WIDER = 296;

/** What the app holds, also while no page is open; null for nothing. */
let kept: unknown;

function preferencesIn(args: unknown): unknown {
  if (typeof args === "object" && args !== null && "preferences" in args) {
    return args.preferences;
  }
  throw new Error("missing preferences");
}

/** The app's commands; no other one is expected. */
function answer(command: string, args: unknown): Promise<unknown> {
  switch (command) {
    case "load_preferences":
      return Promise.resolve(
        kept === null
          ? { ...DEFAULTS, saved: false }
          : { ...(kept as Preferences), saved: true },
      );
    case "save_preferences":
      kept = preferencesIn(args);
      return Promise.resolve(null);
    default:
      return Promise.reject(new Error(`unexpected command ${command}`));
  }
}

/** Everything the page asked the app to save, in order. */
function saves(): unknown[] {
  return invoked.mock.calls
    .filter(([command]) => command === "save_preferences")
    .map(([, args]) => preferencesIn(args));
}

/** Lets the page work through every answer it has. */
async function settle() {
  await act(async () => {
    await setImmediate();
  });
}

/** Run the entry module anew after each reset, with this page's storage. */
async function boot() {
  await import("./boot");
  await vi.dynamicImportSettled();
}

/** Loads the page with the three real choices in place of the whole app. */
async function openPage() {
  vi.resetModules();
  vi.doMock("./App", async () => {
    // Load the controls with this boot's modules, not a previous page's store.
    const { useTheme } = await import("./features/theme/useTheme");
    const { AppearancePage } =
      await import("./features/settings/AppearancePage");
    const { useCompactChats } =
      await import("./features/roster/useCompactChats");
    const { PaneColumns } = await import("./features/shell/PaneColumns");
    function Choices({ pairingLink }: { readonly pairingLink: string | null }) {
      const { theme, choice, chooseTheme } = useTheme();
      const { compact, setCompact } = useCompactChats();
      return (
        <PaneColumns wide rosterId="roster">
          <p>{pairingLink}</p>
          <AppearancePage theme={choice} onChooseTheme={chooseTheme} />
          <div
            id="roster"
            role="switch"
            aria-label="Dark"
            aria-checked={theme === "dark"}
            onClick={() => {
              chooseTheme(theme === "dark" ? "light" : "dark");
            }}
          />
          <div
            role="switch"
            aria-label="Compact"
            aria-checked={compact}
            onClick={() => {
              setCompact(!compact);
            }}
          />
        </PaneColumns>
      );
    }
    return { default: Choices };
  });
  html.classList.remove("dark");
  const root = document.createElement("div");
  root.id = "root";
  document.body.replaceChildren(root);
  await act(async () => {
    await boot();
    await setImmediate();
  });
}

/** Opens the app again: its private webview starts without any storage. */
async function restart() {
  localStorage.clear();
  await openPage();
}

function toggle(name: "Dark" | "Compact") {
  fireEvent.click(screen.getByRole("switch", { name }));
}

function divider() {
  return screen.getByRole("separator", { name: "Resize bot list" });
}

function expectShown({ theme, compact, roster }: Preferences) {
  expect(html.classList.contains("dark")).toBe(theme === "dark");
  const checked = (name: string) =>
    screen.getByRole("switch", { name }).getAttribute("aria-checked");
  expect(checked("Dark")).toBe(String(theme === "dark"));
  expect(checked("Compact")).toBe(String(compact ?? false));
  expect(divider()).toHaveAttribute(
    "aria-valuenow",
    String(roster ?? DEFAULT_WIDTH),
  );
}

beforeEach(() => {
  kept = null;
  invoked.mockReset().mockImplementation(answer);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
  vi.stubGlobal("ResizeObserver", undefined);
  html.style.fontSize = "16px";
  html.dataset["crofflePreferences"] = "true";
  html.dataset["croffleSystemTheme"] = "true";

  // Unlike a real reload, resetting modules leaves the old window in place.
  const listeners = vi.spyOn(window, "addEventListener");
  return () => {
    for (const [type, listener, options] of listeners.mock.calls) {
      if (["error", "pagehide", "visibilitychange"].includes(type)) {
        window.removeEventListener(type, listener, options);
      }
    }
  };
});

afterEach(() => {
  vi.useRealTimers();
  vi.doUnmock("./App");
  html.removeAttribute("data-croffle-preferences");
  html.removeAttribute("data-croffle-system-theme");
  html.removeAttribute("data-croffle-language");
  html.removeAttribute("data-croffle-shortcuts");
  html.removeAttribute("data-croffle-windows");
  html.removeAttribute("data-croffle-theme");
  html.removeAttribute("data-croffle-quick-window");
  html.removeAttribute("style");
  html.classList.remove("dark");
  document.body.replaceChildren();
  localStorage.clear();
});

/** Marks the page as in a browser, or in an app from before it kept these. */
function withoutApp() {
  html.removeAttribute("data-croffle-preferences");
  html.removeAttribute("data-croffle-system-theme");
}

/** Marks the page as in the Windows app from before the others had System. */
function inWindows() {
  html.removeAttribute("data-croffle-system-theme");
  html.dataset["croffleWindows"] = "true";
}

/** Sets the system's colors, and changes them while the page stays open. */
function systemColors(dark: boolean) {
  const scheme = Object.assign(new EventTarget(), { matches: dark });
  vi.stubGlobal("matchMedia", (media: string) =>
    media === "(prefers-color-scheme: dark)"
      ? scheme
      : Object.assign(new EventTarget(), { matches: false }),
  );
  return (matches: boolean) => {
    act(() => {
      scheme.matches = matches;
      scheme.dispatchEvent(new Event("change"));
    });
  };
}

it("reads quick-window preferences without migrating or saving webview choices", async () => {
  vi.resetModules();
  html.dataset["croffleQuickWindow"] = "true";
  localStorage.setItem("croffle.theme", "dark");
  localStorage.setItem("croffle.language", "ko");
  // Resetting the module simulates a new native window with no in-memory
  // choices; a static import would reuse a previous test's preference store.
  const { loadPreferences, changePreferences, saveLanguage, saveShortcuts } =
    await import("./preferences");
  await loadPreferences();
  changePreferences({ theme: "light" });
  saveLanguage("en");
  saveShortcuts({ quickChat: [] });
  fireEvent(window, new Event("pagehide"));
  expect(invoked.mock.calls.map(([command]) => command)).toEqual([
    "load_preferences",
  ]);
  expect(localStorage.getItem("croffle.theme")).toBe("dark");
  expect(localStorage.getItem("croffle.language")).toBe("ko");
  expect(localStorage.getItem("croffle.shortcuts")).toBeNull();
});

describe("when the app script fails before the first render", () => {
  beforeAll(() => {
    // Vitest stubs CSS imports; the stylesheet decides which screen is visible.
    const style = document.createElement("style");
    style.textContent = readFileSync(`${import.meta.dirname}/boot.css`, "utf8");
    document.head.append(style);
    return () => {
      style.remove();
    };
  });

  beforeEach(() => {
    const { body } = new DOMParser().parseFromString(page, "text/html");
    document.body.replaceChildren(...body.children);
    expect(screen.getByRole("progressbar")).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();

    vi.resetModules();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    vi.doMock("./main", () => {
      throw new Error("App script unavailable");
    });
  });

  afterEach(() => {
    vi.doUnmock("./main");
  });

  async function failToOpen() {
    await boot();
    expect(screen.getByRole("alert")).toBeVisible();
    expect(screen.queryByRole("progressbar")).toBeNull();
  }

  it.each(["dark", "light", null])(
    "shows the problem in the browser's theme (saved: %s)",
    async (saved) => {
      withoutApp();
      if (saved !== null) localStorage.setItem("croffle.theme", saved);
      await failToOpen();
      expect(html.classList.contains("dark")).toBe(saved === "dark");
      expect(invoked).not.toHaveBeenCalled();
    },
  );

  it.each([
    [null, "ko-KR", "ko"],
    [null, "en-US", "en"],
    [null, "kok", "en"],
    ["system", "ko", "ko"],
    ["en", "ko-KR", "en"],
    ["ko", "en-US", "ko"],
  ])(
    "shows both screens in the saved language %s of a browser in %s",
    async (saved, browser, shown) => {
      withoutApp();
      if (saved !== null) localStorage.setItem("croffle.language", saved);
      vi.spyOn(navigator, "language", "get").mockReturnValue(browser);
      const progress = screen.getByRole("progressbar");
      html.lang = "en";
      await failToOpen();
      const korean = shown === "ko";
      expect(html.lang).toBe(shown);
      expect(progress).toHaveAttribute(
        "aria-label",
        korean ? "불러오는 중" : "Loading",
      );
      const [english, translated] = [
        [
          screen.getByText("Couldn’t load Croffle"),
          screen.getByText("Try again"),
        ],
        [
          screen.getByText("Croffle을 불러오지 못했어요"),
          screen.getByText("다시 시도"),
        ],
      ];
      for (const text of korean ? translated : english) {
        expect(text).toBeVisible();
      }
      for (const text of korean ? english : translated) {
        expect(text).not.toBeVisible();
      }
      html.lang = "en";
    },
  );

  it("uses the app's dark theme even without a window hint", async () => {
    kept = CHOSEN;
    const read = vi.spyOn(Storage.prototype, "getItem");
    await failToOpen();
    expect(html).toHaveClass("dark");
    expect(read).not.toHaveBeenCalledWith("croffle.theme");
  });

  it("keeps the window dark until the app reports a saved light theme", async () => {
    html.classList.add("dark");
    let answer: (value: unknown) => void = () => undefined;
    invoked.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    await failToOpen();
    expect(html).toHaveClass("dark");

    answer({ ...DEFAULTS, theme: "light" });
    await settle();
    expect(html).not.toHaveClass("dark");
  });

  it("keeps the window dark if an older Mac app cannot answer", async () => {
    html.removeAttribute("data-croffle-system-theme");
    html.classList.add("dark");
    invoked.mockRejectedValue("unavailable");
    await failToOpen();
    expect(html).toHaveClass("dark");
  });

  it("uses the system's colors if the app cannot answer", async () => {
    systemColors(true);
    invoked.mockRejectedValue("unavailable");
    await failToOpen();
    expect(html).toHaveClass("dark");
  });

  it("keeps an explicit Windows Light hint even when the system is dark", async () => {
    inWindows();
    systemColors(true);
    html.dataset["croffleTheme"] = "light";
    invoked.mockRejectedValue("unavailable");
    await failToOpen();
    expect(html).not.toHaveClass("dark");
  });
});

describe("System", () => {
  it.each([
    ["a browser", withoutApp],
    ["the Windows app", inWindows],
    ["an app that keeps it", () => undefined],
  ])("is where %s starts, and follows changes", async (_, mark) => {
    mark();
    if (html.dataset["croffleWindows"] === "true") kept = DEFAULTS;
    const change = systemColors(true);
    await openPage();
    expectShown({ ...DEFAULTS, theme: "dark" });
    const system = screen.getByRole("button", { name: "System" });
    expect(system).toHaveAttribute("aria-pressed", "true");
    change(false);
    expect(html).not.toHaveClass("dark");
    change(true);
    expect(html).toHaveClass("dark");

    fireEvent.click(screen.getByRole("button", { name: "Light" }));
    expect(html).not.toHaveClass("dark");
    change(false);
    change(true);
    expect(html).not.toHaveClass("dark");
    await settle();

    await openPage();
    expect(html).not.toHaveClass("dark");
    fireEvent.click(screen.getByRole("button", { name: "System" }));
    expect(html).toHaveClass("dark");
    await settle();
    await openPage();
    expect(screen.getByRole("button", { name: "System" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("catches up when the page is shown again", async () => {
    withoutApp();
    const scheme = Object.assign(new EventTarget(), { matches: false });
    vi.stubGlobal("matchMedia", () => scheme);
    await openPage();
    // Changed while suspended, without an event.
    scheme.matches = true;
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    expect(html).toHaveClass("dark");
  });

  it("follows live changes without saving their colors over System", async () => {
    inWindows();
    const change = systemColors(true);
    kept = { ...CHOSEN, theme: "system" };
    await openPage();
    expectShown(CHOSEN);
    const system = screen.getByRole("button", { name: "System" });
    expect(system).toHaveAttribute("aria-pressed", "true");
    change(false);
    expectShown({ ...CHOSEN, theme: "light" });
    expect(system).toHaveAttribute("aria-pressed", "true");
    expect(saves()).toEqual([]);
    toggle("Compact");
    await settle();
    expect(kept).toEqual({ ...CHOSEN, theme: "system", compact: true });

    // Pin the color that is already visible, then resume following Windows.
    fireEvent.click(screen.getByRole("button", { name: "Light" }));
    await settle();
    change(true);
    expect(html).not.toHaveClass("dark");
    expect(system).toHaveAttribute("aria-pressed", "false");
    expect(kept).toEqual({ ...CHOSEN, theme: "light", compact: true });
    fireEvent.click(system);
    await settle();
    expect(html).toHaveClass("dark");
    expect(kept).toEqual({ ...CHOSEN, theme: "system", compact: true });
    expect(localStorage).toHaveLength(0);
  });

  it("toggles opposite the current system colors and keeps that choice after restart", async () => {
    systemColors(true);
    await openPage();
    toggle("Dark");
    await settle();
    const light = { ...DEFAULTS, theme: "light" } as const;
    expect(kept).toEqual(light);
    await restart();
    expectShown(light);
    expect(screen.getByRole("button", { name: "Light" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });

  it("keeps a saved Dark rather than following a light system", async () => {
    systemColors(false);
    kept = CHOSEN;
    await openPage();
    expectShown(CHOSEN);
    expect(screen.getByRole("button", { name: "Dark" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
  });
});

describe("an app that keeps the preferences", () => {
  it("brings back every choice, and the defaults, after a restart", async () => {
    await openPage();
    expectShown(DEFAULTS);
    toggle("Dark");
    toggle("Compact");
    fireEvent.keyDown(divider(), { key: "ArrowRight" });
    const changed = { theme: "dark", compact: true, roster: WIDER } as const;
    await waitFor(() => {
      expect(kept).toEqual(changed);
    });
    expect(localStorage).toHaveLength(0);

    await restart();
    expectShown(changed);
    toggle("Dark");
    toggle("Compact");
    fireEvent.doubleClick(divider());
    const back = { theme: "light", compact: false, roster: null } as const;
    await waitFor(() => {
      expect(kept).toEqual(back);
    });

    await restart();
    expectShown(back);
  });

  it("takes over what an earlier app left in web storage, once", async () => {
    localStorage.setItem("croffle.theme", "dark");
    localStorage.setItem("croffle.pane-widths", '{"roster":320}');
    await openPage();
    const moved = { theme: "dark", compact: null, roster: 320 } as const;
    expectShown(moved);
    await settle();
    expect(kept).toEqual({ ...DEFAULTS, ...moved });

    // What the app has kept since comes before it.
    toggle("Dark");
    await settle();
    await openPage();
    expectShown({ ...moved, theme: "light" });
  });

  it("follows the system when the app holds an unknown theme", async () => {
    kept = { ...CHOSEN, theme: "blue" };
    systemColors(true);
    await openPage();
    expectShown({ ...DEFAULTS, theme: "dark" });
    expect(saves()).toEqual([]);
  });

  it("saves a theme for System that an older Mac app accepts", async () => {
    html.removeAttribute("data-croffle-system-theme");
    kept = { theme: "light", compact: true, roster: null };
    systemColors(true);
    await openPage();
    expect(html).not.toHaveClass("dark");
    fireEvent.click(screen.getByRole("button", { name: "System" }));
    expect(html).toHaveClass("dark");
    await settle();
    expect(kept).toEqual({ theme: "dark", compact: true, roster: null });
  });

  it("shows nothing before the saved choices are known", async () => {
    let tell: (answer: unknown) => void = () => undefined;
    invoked.mockImplementation(
      () =>
        new Promise((resolve) => {
          tell = resolve;
        }),
    );
    await openPage();
    expect(document.getElementById("root")).toBeEmptyDOMElement();
    expect(invoked.mock.calls).toEqual([["load_preferences", { format: 2 }]]);

    tell(CHOSEN);
    await settle();
    expectShown(CHOSEN);
    expect(saves()).toEqual([]);
  });

  it("takes a pairing link out of the address before it waits for them", async () => {
    let tell: (answer: unknown) => void = () => undefined;
    invoked.mockImplementation(
      () =>
        new Promise((resolve) => {
          tell = resolve;
        }),
    );
    // Not a real token.
    const token = "ab".repeat(32);
    window.history.replaceState(null, "", `/#pair=${token}`);
    await openPage();
    expect(document.getElementById("root")).toBeEmptyDOMElement();
    expect(window.location.href).toBe(`${window.location.origin}/`);

    tell(DEFAULTS);
    await settle();
    expect(screen.getByText(token)).toBeInTheDocument();
  });

  it("starts without an answer, whose late values stay saved", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    let tell: (answer: unknown) => void = () => undefined;
    invoked.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          tell = resolve;
        }),
    );
    kept = { ...CHOSEN, theme: "light" };
    await openPage();
    await act(() => vi.advanceTimersByTimeAsync(2000));
    vi.useRealTimers();
    await settle();
    expectShown(DEFAULTS);

    tell(kept);
    await settle();
    expectShown(DEFAULTS);
    toggle("Dark");
    await waitFor(() => {
      expect(kept).toEqual(CHOSEN);
    });
  });

  it("resets nothing while what the app holds cannot be read", async () => {
    invoked.mockRejectedValue("unavailable");
    kept = { ...CHOSEN, theme: "light" };
    await openPage();
    expectShown(DEFAULTS);
    toggle("Dark");
    expect(html).toHaveClass("dark");
    await settle();
    expect(saves()).toEqual([]);

    // Readable again: the next choice brings the earlier one along.
    invoked.mockImplementation(answer);
    fireEvent.keyDown(divider(), { key: "ArrowRight" });
    await waitFor(() => {
      expect(kept).toEqual({ theme: "dark", compact: false, roster: WIDER });
    });
  });

  it("saves one at a time, with the last choice also after a failure", async () => {
    await openPage();
    let fail: (reason: unknown) => void = () => undefined;
    invoked.mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          fail = reject;
        }),
    );
    toggle("Dark");
    toggle("Compact");
    toggle("Dark");
    expect(saves()).toEqual([{ ...DEFAULTS, theme: "dark" }]);

    fail("unavailable");
    await waitFor(() => {
      expect(kept).toEqual({ theme: "light", compact: true, roster: null });
    });
    expect(saves()).toHaveLength(2);
  });

  // A phone only hides the page before it ends the app.
  it.each(["pagehide", "visibilitychange"])(
    "hands over a waiting choice at %s",
    async (type) => {
      await openPage();
      invoked.mockImplementationOnce(() => new Promise(() => undefined));
      toggle("Dark");
      toggle("Compact");
      vi.spyOn(document, "hidden", "get").mockReturnValue(true);
      fireEvent(window, new Event(type));
      expect(kept).toEqual({ ...DEFAULTS, theme: "dark", compact: true });
    },
  );
});

describe("the language", () => {
  async function chooseKorean() {
    fireEvent.click(screen.getByRole("combobox", { name: "Language" }));
    fireEvent.click(screen.getByRole("option", { name: "한국어" }));
    await screen.findByRole("combobox", { name: "언어" });
    await settle();
  }

  it("comes back in an app that keeps it, before anything shows", async () => {
    html.dataset["croffleLanguage"] = "true";
    kept = CHOSEN;
    await openPage();
    await chooseKorean();
    expect(kept).toEqual({ ...CHOSEN, language: "ko" });

    await restart();
    await screen.findByRole("combobox", { name: "언어" });
    expect(html.lang).toBe("ko");
    toggle("Compact");
    await settle();
    expect(kept).toEqual({ ...CHOSEN, compact: true, language: "ko" });
  });

  it("is never sent to an app that would refuse it", async () => {
    kept = CHOSEN;
    await openPage();
    await chooseKorean();
    toggle("Compact");
    await settle();
    expect(kept).toEqual({ ...CHOSEN, compact: true });

    // As on Android, whose webview keeps its storage.
    await openPage();
    await screen.findByRole("combobox", { name: "언어" });
  });
});

describe("the keyboard shortcuts", () => {
  /** Those of the page that is open: each one loads its modules anew. */
  function onPage() {
    return import("./ui");
  }

  async function inboxLabel() {
    return (await onPage()).shortcutLabel("inbox");
  }

  async function changeInbox() {
    const { changeShortcuts } = await onPage();
    changeShortcuts({ inbox: [{ key: "J", code: "KeyJ", mod: true }] });
    await settle();
  }

  const CHANGED = { inbox: ["Mod+KeyJ"] };

  it("come back in an app that keeps them", async () => {
    html.dataset["croffleShortcuts"] = "true";
    kept = CHOSEN;
    await openPage();
    expect(await inboxLabel()).toBe("Ctrl+Shift+A");
    await changeInbox();
    expect(kept).toEqual({ ...CHOSEN, shortcuts: CHANGED });

    await restart();
    expect(await inboxLabel()).toBe("Ctrl+J");
    toggle("Compact");
    await settle();
    expect(kept).toEqual({ ...CHOSEN, compact: true, shortcuts: CHANGED });

    (await onPage()).resetShortcuts();
    await settle();
    await restart();
    expect(await inboxLabel()).toBe("Ctrl+Shift+A");
  });

  it("are never sent to an app that would refuse them", async () => {
    kept = CHOSEN;
    await openPage();
    await changeInbox();
    toggle("Compact");
    await settle();
    expect(saves()).toEqual([{ ...CHOSEN, compact: true }]);

    // As on Android, whose webview keeps its storage.
    await openPage();
    expect(await inboxLabel()).toBe("Ctrl+J");
  });

  it("stay in a browser's own storage", async () => {
    withoutApp();
    await openPage();
    await changeInbox();
    await openPage();
    expect(await inboxLabel()).toBe("Ctrl+J");
    expect(invoked).not.toHaveBeenCalled();
  });

  it.each(["{", "null", '["Mod+KeyJ"]', '{"inbox":"Mod+KeyJ"}'])(
    "are the usual ones if storage has %s",
    async (damaged) => {
      withoutApp();
      localStorage.setItem("croffle.shortcuts", damaged);
      await openPage();
      expect(await inboxLabel()).toBe("Ctrl+Shift+A");
    },
  );
});

it("leaves browsers and older apps with their own storage", async () => {
  withoutApp();
  await openPage();
  toggle("Dark");
  toggle("Compact");
  fireEvent.keyDown(divider(), { key: "ArrowRight" });
  expect(Object.fromEntries(Object.entries(localStorage))).toEqual({
    "croffle.theme": "dark",
    "croffle.compact-chats": "true",
    "croffle.pane-widths": `{"roster":${String(WIDER)}}`,
  });

  await openPage();
  expectShown({ theme: "dark", compact: true, roster: WIDER });
  expect(invoked).not.toHaveBeenCalled();
});
