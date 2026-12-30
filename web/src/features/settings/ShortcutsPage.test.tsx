import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  matchesShortcut,
  resetShortcuts,
  shortcutBindings,
  shortcutLabel,
  type Shortcut,
} from "../../ui";
import type { NodesEngine } from "./NodesPage";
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
    expect(screen.getAllByText("Ctrl+Alt+K")[0]).toBeVisible();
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
