import { invoke } from "@tauri-apps/api/core";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { setImmediate } from "node:timers/promises";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Preferences } from "./preferences";

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

const DEFAULTS: Preferences = { theme: "light", compact: true, roster: null };
const CHOSEN: Preferences = { theme: "dark", compact: false, roster: 320 };

const html = document.documentElement;
const invoked = vi.mocked(invoke);

/** What the app holds, also while no page is open. */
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
      return Promise.resolve(kept);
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

/**
 * Loads the page anew from main.tsx, with the real code of the three choices
 * in place of the whole app. Imported dynamically, since only modules that
 * are evaluated again start like a new page.
 */
async function openPage() {
  vi.resetModules();
  vi.doMock("./App", async () => {
    const { useTheme } = await import("./features/theme/useTheme");
    const { useCompactChats } =
      await import("./features/roster/useCompactChats");
    const { PaneColumns } = await import("./features/shell/PaneColumns");
    function Choices({ pairingLink }: { readonly pairingLink: string | null }) {
      const { theme, toggleTheme } = useTheme();
      const { compact, setCompact } = useCompactChats();
      return (
        <PaneColumns wide rosterId="roster">
          <p>{pairingLink}</p>
          <div
            id="roster"
            role="switch"
            aria-label="Dark"
            aria-checked={theme === "dark"}
            onClick={toggleTheme}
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
    await import("./main");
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
  expect(checked("Compact")).toBe(String(compact));
  // Without a chosen width, the default in this window: 16rem.
  expect(divider()).toHaveAttribute("aria-valuenow", String(roster ?? 256));
}

beforeEach(() => {
  kept = DEFAULTS;
  invoked.mockReset().mockImplementation(answer);
  vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockReturnValue(1200);
  vi.stubGlobal("ResizeObserver", undefined);
  html.style.fontSize = "16px";
  html.dataset["crofflePreferences"] = "true";
});

afterEach(() => {
  vi.useRealTimers();
  vi.doUnmock("./App");
  html.removeAttribute("data-croffle-preferences");
  html.removeAttribute("style");
  html.classList.remove("dark");
  document.body.replaceChildren();
  localStorage.clear();
});

describe("an app that keeps the preferences", () => {
  it("brings back every choice, and the defaults, after a restart", async () => {
    await openPage();
    expectShown(DEFAULTS);
    toggle("Dark");
    toggle("Compact");
    fireEvent.keyDown(divider(), { key: "ArrowRight" });
    const changed = { theme: "dark", compact: false, roster: 272 } as const;
    await waitFor(() => {
      expect(kept).toEqual(changed);
    });
    expect(localStorage).toHaveLength(0);

    await restart();
    expectShown(changed);
    toggle("Dark");
    toggle("Compact");
    fireEvent.doubleClick(divider());
    await waitFor(() => {
      expect(kept).toEqual(DEFAULTS);
    });

    await restart();
    expectShown(DEFAULTS);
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
      expect(kept).toEqual({ theme: "dark", compact: false, roster: 272 });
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
      expect(kept).toEqual({ ...DEFAULTS, compact: false });
    });
    expect(saves()).toHaveLength(2);
  });

  it("hands over a waiting choice when the page goes away", async () => {
    await openPage();
    invoked.mockImplementationOnce(() => new Promise(() => undefined));
    toggle("Dark");
    toggle("Compact");
    fireEvent(window, new Event("pagehide"));
    expect(kept).toEqual({ ...DEFAULTS, theme: "dark", compact: false });
  });
});

it("leaves browsers and older apps with their own storage", async () => {
  html.removeAttribute("data-croffle-preferences");
  await openPage();
  toggle("Dark");
  toggle("Compact");
  fireEvent.keyDown(divider(), { key: "ArrowRight" });
  expect(Object.fromEntries(Object.entries(localStorage))).toEqual({
    "croffle.theme": "dark",
    "croffle.compact-chats": "false",
    "croffle.pane-widths": '{"roster":272}',
  });

  await openPage();
  expectShown({ theme: "dark", compact: false, roster: 272 });
  expect(invoked).not.toHaveBeenCalled();
});
