import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  changeShortcuts,
  defaultBindings,
  matchesShortcut,
  resetShortcuts,
  shortcutBindings,
  shortcutLabel,
  type Shortcut,
} from "../../ui";
import type { NodesEngine } from "./nodeEntries";
import { SettingsDialog } from "./SettingsDialog";
import { useNotifications } from "./useNotifications";
import { useTelemetry } from "./useTelemetry";

/** Not a real key. */
const KEY = "fake-device-key-for-tests-only";

const NODES: NodesEngine = {
  status: "online",
  error: null,
  key: KEY,
  nodes: [],
  devices: [],
  grant: vi.fn(),
  revoke: vi.fn(),
};

function Harness() {
  return (
    <SettingsDialog
      telemetry={useTelemetry(KEY, true, 0n)}
      notifications={useNotifications(KEY, true)}
      engineKey={KEY}
      bots={[]}
      aiRevision={0n}
      approvalsRevision={0n}
      askingRevision={0n}
      learningRevision={0n}
      imagesRevision={0n}
      permissionsRevision={0n}
      mcpRevision={0n}
      integrationsRevision={0n}
      channelsRevision={0n}
      theme="light"
      onChooseTheme={vi.fn()}
      nodesEngine={NODES}
      deviceProps={{
        devices: [],
        currentId: 1,
        onRevoke: vi.fn(),
        disabled: false,
      }}
      tree={undefined}
      changeTree={undefined}
      online
    />
  );
}

function showPage() {
  window.history.replaceState(null, "", "/settings/shortcuts");
  render(<Harness />);
  expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
  return screen.findByRole("region", { name: "Keyboard shortcuts" });
}

function change(command: string) {
  return screen.getByRole("button", { name: `Change keys for ${command}` });
}

function press(code: string, key: string, init: KeyboardEventInit = {}) {
  // `false` when it was kept from the browser.
  return fireEvent.keyDown(document.activeElement ?? document.body, {
    code,
    key,
    ...init,
  });
}

function matches(name: Shortcut, init: KeyboardEventInit) {
  return matchesShortcut(new KeyboardEvent("keydown", init), name);
}

afterEach(() => {
  delete document.documentElement.dataset["croffleQuickChat"];
  delete document.documentElement.dataset["croffleQuickWindow"];
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

beforeEach(() => {
  resetShortcuts();
  localStorage.clear();
  vi.stubGlobal(
    "fetch",
    vi.fn(() => Promise.resolve(new Response("{}", { status: 404 }))),
  );
});

// First: a key pressed in another test counts as a keyboard from then on.
it("is there on a phone only once a keyboard was used", async () => {
  vi.stubGlobal(
    "matchMedia",
    vi.fn((query: string) => ({
      matches: false,
      media: query,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  );
  try {
    window.history.replaceState(null, "", "/settings/shortcuts");
    render(<Harness />);
    expect(window.location.pathname).toBe("/");
    // An on-screen keyboard names no place.
    press("", "k", { ctrlKey: true });
    press("Slash", "/", { ctrlKey: true });
    press("Slash", "/", { ctrlKey: true });
    expect(
      await screen.findByRole("region", { name: "Keyboard shortcuts" }),
    ).toBeVisible();
  } finally {
    vi.unstubAllGlobals();
  }
});

describe("recording", () => {
  it("takes the key by its place in Hangul input, for every layout", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Stop the reply"));
    expect(screen.getByText("Press the new keys…")).toBeVisible();

    press("ControlLeft", "Control", { ctrlKey: true });
    expect(press("KeyK", "ㅏ", { ctrlKey: true, altKey: true })).toBe(false);

    expect(screen.queryByText("Press the new keys…")).toBeNull();
    expect(change("Stop the reply")).toHaveFocus();
    expect(screen.getByText("Ctrl + Alt + K")).toBeVisible();
    const held = { ctrlKey: true, altKey: true };
    expect(matches("stop", { code: "KeyK", key: "ㅏ", ...held })).toBe(true);
    expect(matches("stop", { code: "KeyK", key: "k", ...held })).toBe(true);
    expect(matches("stop", { code: "Period", key: ".", ctrlKey: true })).toBe(
      false,
    );
  });

  it("is ended by Escape, which leaves Settings open", async () => {
    const user = userEvent.setup();
    const page = await showPage();
    await user.click(change("Stop the reply"));
    await user.keyboard("{Escape}");

    expect(page).toBeVisible();
    expect(window.location.pathname).toBe("/settings/shortcuts");
    expect(change("Stop the reply")).toHaveFocus();
    expect(shortcutLabel("stop")).toBe("Ctrl+.");

    await user.keyboard("{Escape}");
    expect(window.location.pathname).toBe("/");
  });

  it("is ended by a second press and by leaving the button", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Stop the reply"));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Press the new keys…")).toBeNull();

    await user.click(change("Stop the reply"));
    fireEvent.blur(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Press the new keys…")).toBeNull();
    // Not recording: the key goes where it would.
    expect(press("KeyE", "e", { ctrlKey: true })).toBe(true);
    expect(shortcutLabel("stop")).toBe("Ctrl+.");
  });

  it("says why keys are refused and waits for others", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("First to ninth chat"));
    press("KeyK", "k", { ctrlKey: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Use a digit from 1 to 9.",
    );
    press("Digit3", "3");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Hold Ctrl or Alt with it.",
    );
    press("Digit3", "3", { ctrlKey: true });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(shortcutLabel("numberedChat")).toBe("Ctrl+1–9");
    expect(
      screen.getByText(/^Your browser also uses this\./u),
    ).toBeInTheDocument();
  });

  it("has no note on the browser's keys in an app", async () => {
    vi.stubGlobal("isTauri", true);
    try {
      const user = userEvent.setup();
      await showPage();
      await user.click(change("Stop the reply"));
      press("KeyR", "r", { ctrlKey: true });
      expect(shortcutLabel("stop")).toBe("Ctrl+R");
      expect(screen.queryByText(/^Your browser/u)).toBeNull();
    } finally {
      vi.stubGlobal("isTauri", false);
    }
  });
});

describe("keys of another command", () => {
  it("move only after Replace", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Stop the reply"));
    press("KeyO", "O", { ctrlKey: true, shiftKey: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Already used by New chat.",
    );
    expect(shortcutLabel("stop")).toBe("Ctrl+.");

    // Escape leaves the question, not Settings.
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(window.location.pathname).toBe("/settings/shortcuts");

    await user.click(change("Stop the reply"));
    press("KeyO", "O", { ctrlKey: true, shiftKey: true });
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(shortcutLabel("stop")).toBe("Ctrl+Shift+O");
    expect(shortcutLabel("newChat")).toBe("Ctrl+N");
    expect(change("Stop the reply")).toHaveFocus();
  });

  it("are asked about when the usual ones return", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Stop the reply"));
    press("KeyK", "k", { ctrlKey: true });
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(shortcutBindings("searchChats")).toEqual([]);

    await user.click(
      screen.getByRole("button", {
        name: "Reset keys for Search chats and messages",
      }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Already used by Stop the reply.",
    );
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(shortcutLabel("searchChats")).toBe("Ctrl+K");
    expect(shortcutBindings("stop")).toEqual([]);
  });
});

it("clears one, resets one, and resets all after a question", async () => {
  const user = userEvent.setup();
  await showPage();
  const resetAll = screen.getByRole("button", { name: "Reset all" });
  expect(resetAll).toBeDisabled();

  await user.click(
    screen.getByRole("button", { name: "Clear keys for Open Inbox" }),
  );
  expect(shortcutLabel("inbox")).toBeUndefined();
  expect(screen.getByText("Not set")).toBeVisible();
  expect(change("Open Inbox")).toHaveFocus();
  await user.click(
    screen.getByRole("button", { name: "Reset keys for Open Inbox" }),
  );
  expect(shortcutLabel("inbox")).toBe("Ctrl+Shift+A");
  expect(resetAll).toBeDisabled();

  await user.click(
    screen.getByRole("button", { name: "Clear keys for Open Inbox" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Clear keys for New chat" }),
  );
  await user.click(resetAll);
  const question = screen.getByRole("dialog", { name: "Reset all shortcuts?" });
  expect(shortcutLabel("inbox")).toBeUndefined();
  await user.click(within(question).getByRole("button", { name: "Reset all" }));
  expect(shortcutLabel("inbox")).toBe("Ctrl+Shift+A");
  expect(shortcutLabel("newChat")).toBe("Ctrl+N / Ctrl+Shift+O");
});

describe("the keys of a message field", () => {
  const rows = async () => {
    const [first] = within(await showPage()).getAllByRole("region");
    if (first === undefined) throw new Error("The page lists no keys.");
    return within(first);
  };

  it("come first, and cannot be changed", async () => {
    const keys = await rows();
    expect(keys.getByRole("heading")).toHaveTextContent("Message field");
    expect(keys.getByText("Shift + Enter")).toBeVisible();
    expect(keys.queryByRole("button")).toBeNull();
  });

  it("are the other way round on an iPad, where Enter adds a line", async () => {
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)",
    );
    Object.defineProperty(navigator, "maxTouchPoints", {
      configurable: true,
      value: 5,
    });
    try {
      const keys = await rows();
      expect(keys.getByText("⌘Enter")).toBeVisible();
      expect(
        keys.getByText("Enter", { selector: "[aria-hidden]" }),
      ).toBeVisible();
    } finally {
      Reflect.deleteProperty(navigator, "maxTouchPoints");
    }
  });

  it("are found by a search", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.type(
      screen.getByRole("searchbox", { name: "Search shortcuts" }),
      "new line",
    );
    expect(screen.getByText("Shift + Enter")).toBeVisible();
    expect(screen.queryByText("Send")).toBeNull();
    expect(screen.queryByText("No matching shortcuts")).toBeNull();
  });
});

describe("search and changed shortcuts", () => {
  it("searches command names and current keys, ignoring case and key spacing", async () => {
    const user = userEvent.setup();
    await showPage();
    const search = screen.getByRole("searchbox", { name: "Search shortcuts" });

    await user.type(search, "INBOX");
    expect(change("Open Inbox")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Change keys for New chat" }),
    ).toBeNull();

    await user.clear(search);
    await user.type(search, "ctrl + shift + a");
    expect(change("Open Inbox")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Change keys for New chat" }),
    ).toBeNull();

    await user.clear(search);
    await user.type(search, "not a command");
    expect(screen.getByText("No matching shortcuts")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Clear search and filter" }),
    );
    expect(search).toHaveValue("");
    expect(search).toHaveFocus();
    expect(change("New chat")).toBeVisible();
  });

  it("counts effective differences, including a removed alternate default", async () => {
    changeShortcuts({
      stop: defaultBindings("stop"),
      newChat: defaultBindings("newChat").slice(0, 1),
    });
    const user = userEvent.setup();
    await showPage();
    const filter = screen.getByRole("button", { name: "Changed 1" });
    await user.click(filter);
    expect(filter).toHaveAttribute("aria-pressed", "true");
    expect(change("New chat")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Change keys for Stop the reply" }),
    ).toBeNull();

    await user.click(
      screen.getByRole("button", { name: "Reset keys for New chat" }),
    );
    expect(screen.getByRole("button", { name: "Changed 0" })).toBeVisible();
    expect(screen.getByText("No matching shortcuts")).toBeVisible();
    expect(
      screen.getByRole("searchbox", { name: "Search shortcuts" }),
    ).toHaveFocus();

    // A legacy explicit default still remains reachable through Reset all.
    const reset = screen.getByRole("button", { name: "Reset all" });
    expect(reset).toBeEnabled();
    await user.click(reset);
    const question = screen.getByRole("dialog", {
      name: "Reset all shortcuts?",
    });
    await user.click(
      within(question).getByRole("button", { name: "Reset all" }),
    );
    expect(reset).toBeDisabled();
  });

  it("distinguishes combinations that look alike but accept different modifiers", async () => {
    changeShortcuts({
      searchSettings: defaultBindings("searchSettings").map((binding) => ({
        ...binding,
        either: false,
        mod: true,
      })),
    });
    const user = userEvent.setup();
    await showPage();
    await user.click(screen.getByRole("button", { name: "Changed 1" }));
    expect(change("Search Settings")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Reset keys for Search Settings" }),
    ).toHaveTextContent("Reset");
  });

  it("removes the override when recording the complete default again", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Stop the reply"));
    press("KeyJ", "j", { ctrlKey: true, altKey: true });
    expect(screen.getByRole("button", { name: "Changed 1" })).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Reset keys for Stop the reply" }),
    ).toHaveTextContent("Reset");

    await user.click(change("Stop the reply"));
    press("Period", ".", { ctrlKey: true });
    expect(screen.getByRole("button", { name: "Changed 0" })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Reset keys for Stop the reply" }),
    ).toBeNull();
    expect(screen.getByRole("button", { name: "Reset all" })).toBeDisabled();
    expect(shortcutLabel("stop")).toBe("Ctrl+.");
  });

  it("keeps cleared shortcuts in the changed-only list until reset is confirmed", async () => {
    const user = userEvent.setup();
    await showPage();
    await user.click(
      screen.getByRole("button", { name: "Clear keys for Open Inbox" }),
    );
    await user.click(screen.getByRole("button", { name: "Changed 1" }));
    expect(change("Open Inbox")).toBeVisible();
    expect(screen.getByText("Not set")).toBeVisible();

    const reset = screen.getByRole("button", { name: "Reset all" });
    await user.click(reset);
    const question = screen.getByRole("dialog", {
      name: "Reset all shortcuts?",
    });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    expect(shortcutBindings("inbox")).toEqual([]);
    expect(change("Open Inbox")).toBeVisible();

    await user.click(reset);
    await user.click(
      within(
        screen.getByRole("dialog", { name: "Reset all shortcuts?" }),
      ).getByRole("button", { name: "Reset all" }),
    );
    expect(shortcutLabel("inbox")).toBe("Ctrl+Shift+A");
    expect(screen.getByRole("button", { name: "Changed 0" })).toBeVisible();
    expect(screen.getByText("No matching shortcuts")).toBeVisible();
  });
});

describe("Quick chat", () => {
  it.each([
    ["macos", "Windows NT 10.0", "⌥⇧Space"],
    ["windows", "Macintosh", "Ctrl+Alt+Space"],
  ] as const)("has its usual keys on %s", async (platform, agent, label) => {
    vi.stubGlobal("isTauri", true);
    vi.spyOn(navigator, "userAgent", "get").mockReturnValue(agent);
    document.documentElement.dataset["croffleQuickChat"] = platform;
    await showPage();
    expect(change("Quick chat")).toBeVisible();
    expect(screen.getAllByText(label)[0]).toBeVisible();
  });

  it.each([
    [undefined, true, false],
    ["macos", false, false],
    ["linux", true, false],
    ["windows", true, true],
  ] as const)(
    "is absent without a capable main window (%s, %s, %s)",
    async (platform, native, secondary) => {
      vi.stubGlobal("isTauri", native);
      if (platform !== undefined) {
        document.documentElement.dataset["croffleQuickChat"] = platform;
      }
      if (secondary) {
        document.documentElement.dataset["croffleQuickWindow"] = "true";
      }
      changeShortcuts({ quickChat: [] });
      await showPage();
      expect(
        screen.queryByRole("button", { name: "Change keys for Quick chat" }),
      ).toBeNull();
      expect(screen.getByRole("button", { name: "Changed 0" })).toBeVisible();
    },
  );

  it("moves Space only after Replace, and clears and resets Quick chat", async () => {
    vi.stubGlobal("isTauri", true);
    document.documentElement.dataset["croffleQuickChat"] = "windows";
    const user = userEvent.setup();
    await showPage();

    await user.click(change("Stop the reply"));
    press("Space", " ", { ctrlKey: true, altKey: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Already used by Quick chat.",
    );
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Alt+Space");
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(shortcutBindings("quickChat")).toEqual([]);
    expect(shortcutLabel("stop")).toBe("Ctrl+Alt+Space");

    await user.click(
      screen.getByRole("button", { name: "Reset keys for Quick chat" }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Already used by Stop the reply.",
    );
    await user.click(screen.getByRole("button", { name: "Replace" }));
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Alt+Space");
    expect(shortcutBindings("stop")).toEqual([]);

    await user.click(change("Quick chat"));
    press("Space", " ", { ctrlKey: true, shiftKey: true });
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Shift+Space");
    expect(
      JSON.parse(localStorage.getItem("croffle.shortcuts") ?? "{}"),
    ).toMatchObject({
      quickChat: ["Mod+Shift+Space"],
    });
    await user.click(
      screen.getByRole("button", { name: "Clear keys for Quick chat" }),
    );
    expect(shortcutBindings("quickChat")).toEqual([]);

    await user.click(screen.getByRole("button", { name: "Reset all" }));
    const question = screen.getByRole("dialog", {
      name: "Reset all shortcuts?",
    });
    await user.click(
      within(question).getByRole("button", { name: "Reset all" }),
    );
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Alt+Space");
  });

  it("explains that Quick chat needs a modifier even for function keys", async () => {
    vi.stubGlobal("isTauri", true);
    document.documentElement.dataset["croffleQuickChat"] = "windows";
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Quick chat"));

    press("F4", "F4");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Hold Ctrl or Alt with it.",
    );
    press("F4", "F4", { shiftKey: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Hold Ctrl or Alt with it.",
    );
    expect(screen.getByText("Press the new keys…")).toBeVisible();
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Alt+Space");

    press("F4", "F4", { ctrlKey: true });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(shortcutLabel("quickChat")).toBe("Ctrl+F4");
  });

  it("does not let the global shortcut take Settings search silently", async () => {
    vi.stubGlobal("isTauri", true);
    document.documentElement.dataset["croffleQuickChat"] = "windows";
    const user = userEvent.setup();
    await showPage();
    await user.click(change("Quick chat"));
    press("KeyF", "f", { ctrlKey: true });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Already used by Search Settings.",
    );
    expect(shortcutLabel("quickChat")).toBe("Ctrl+Alt+Space");
  });
});

it("shows a changed key on the Settings button at once", async () => {
  const user = userEvent.setup();
  await showPage();
  await user.click(change("Open Settings"));
  press("KeyJ", "j", { ctrlKey: true, altKey: true });
  await user.keyboard("{Escape}");

  const button = screen.getByRole("button", { name: "Settings" });
  expect(button).toHaveAttribute("aria-keyshortcuts", "Control+Alt+J");
  expect(button).toHaveAccessibleDescription("Ctrl+Alt+J");
});

it("opens with its own shortcut", async () => {
  render(<Harness />);
  press("Slash", "/", { ctrlKey: true });
  expect(
    await screen.findByRole("region", { name: "Keyboard shortcuts" }),
  ).toBeVisible();
  expect(window.location.pathname).toBe("/settings/shortcuts");
});
