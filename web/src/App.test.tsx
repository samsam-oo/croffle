import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import type { Engine } from "./features/connection";

/** A controllable stand-in for the engine connection; everything rendered is real. */
const fake = vi.hoisted(() => {
  let current: Engine | null = null;
  const listeners = new Set<() => void>();
  return {
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    get: (): Engine => {
      if (current === null) throw new Error("fake engine not set");
      return current;
    },
    set: (engine: Engine) => {
      current = engine;
      listeners.forEach((listener) => {
        listener();
      });
    },
  };
});

vi.mock(import("./features/connection"), async (importOriginal) => {
  // The factory is hoisted above the static imports, so React is loaded here.
  const { useSyncExternalStore } = await import("react");
  return {
    ...(await importOriginal()),
    useEngine: () => useSyncExternalStore(fake.subscribe, fake.get),
  };
});

/** Not a real key; only used to prove the key never reaches the DOM. */
const FAKE_KEY = "fake-device-key-for-tests-only";
const LINK = "https://engine.example.com/#pair=<PAIRING_TOKEN>";

function makeEngine(patch: Partial<Engine> = {}): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 7n,
    key: FAKE_KEY,
    bots: [
      { id: 1, name: "Research", sessionId: 11n },
      { id: 2, name: "Inbox", sessionId: 12n },
    ],
    nodes: [],
    devices: [
      { id: 7, kind: "app", revoked: false },
      { id: 8, kind: "app", revoked: false },
      { id: 9, kind: "node", revoked: true },
    ],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...patch,
  };
}

/** Applies an engine update the way the real hook would: a new snapshot. */
function update(patch: Partial<Engine>) {
  act(() => {
    fake.set({ ...fake.get(), ...patch });
  });
}

function topBarStatus() {
  return screen.queryByRole("status", { name: "Connection" });
}

beforeEach(() => {
  fake.set(makeEngine());
});

afterEach(() => {
  document.documentElement.classList.remove("dark");
});

describe("pairing", () => {
  it("pairs from the field with the trimmed input and clears the field", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired" });
    fake.set(engine);
    render(<App />);

    expect(topBarStatus()).not.toBeInTheDocument();
    const field = screen.getByRole("textbox", {
      name: "Pairing link or token",
    });
    await user.type(field, `  ${LINK}  `);
    await user.click(screen.getByRole("button", { name: "Pair device" }));

    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    expect(field).toHaveValue("");
  });

  it("asks for input instead of pairing with an empty field", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "unpaired" });
    fake.set(engine);
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Pair device" }));

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Paste a pairing link or token first.",
    );
    expect(engine.pair).not.toHaveBeenCalled();
  });

  it("shows pairing progress and the engine's error", () => {
    fake.set(makeEngine({ status: "pairing" }));
    render(<App />);

    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Pairing…" })).toBeDisabled();

    update({
      status: "unpaired",
      error: "This pairing link is invalid or expired.",
    });

    expect(screen.getByRole("alert")).toHaveTextContent(
      "This pairing link is invalid or expired.",
    );
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toHaveAccessibleDescription(/invalid or expired/);
    expect(screen.getByRole("button", { name: "Pair device" })).toBeEnabled();
  });

  it("redeems an opened pairing link once when no key is stored", () => {
    const engine = makeEngine({ status: "connecting" });
    vi.mocked(engine.pair).mockImplementation(() => {
      // Called from an effect that already runs inside act().
      fake.set({ ...fake.get(), status: "pairing" });
    });
    fake.set(engine);
    render(
      <StrictMode>
        <App pairingLink={LINK} />
      </StrictMode>,
    );

    // The stored key may still be loading: nothing happens yet.
    expect(engine.pair).not.toHaveBeenCalled();

    update({ status: "unpaired" });
    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);

    update({ status: "online" });
    expect(engine.pair).toHaveBeenCalledOnce();
    expect(
      screen.queryByRole("region", { name: "Pairing link" }),
    ).not.toBeInTheDocument();
  });

  it("asks before an opened pairing link replaces a stored key", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "connecting" });
    fake.set(engine);
    render(<App pairingLink={LINK} />);

    update({ status: "online" });
    const offer = screen.getByRole("region", { name: "Pairing link" });
    expect(offer).toHaveTextContent("already paired");
    expect(engine.pair).not.toHaveBeenCalled();

    await user.click(within(offer).getByRole("button", { name: "Pair again" }));

    expect(engine.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    expect(offer).not.toBeInTheDocument();
  });

  it("ignores an opened pairing link when the user declines", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ status: "offline" });
    fake.set(engine);
    render(<App pairingLink={LINK} />);

    await user.click(screen.getByRole("button", { name: "Ignore" }));

    expect(
      screen.queryByRole("region", { name: "Pairing link" }),
    ).not.toBeInTheDocument();
    update({ status: "online" });
    expect(engine.pair).not.toHaveBeenCalled();
  });
});

describe("connection state", () => {
  it("keeps the workspace while offline and tells it apart from unpaired", () => {
    fake.set(
      makeEngine({
        status: "offline",
        error: "Cannot reach the engine. Retrying…",
      }),
    );
    render(<App />);

    expect(topBarStatus()).toHaveTextContent(/^Offline$/);
    expect(
      screen.getByText("Cannot reach the engine. Retrying…"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("navigation", { name: "Bots" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("textbox", { name: "Pairing link or token" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New bot" })).toBeDisabled();

    update({ status: "online", error: null });
    expect(topBarStatus()).toHaveTextContent(/^Online$/);
    expect(screen.getByRole("button", { name: "New bot" })).toBeEnabled();

    update({ status: "unpaired", error: "This device was revoked." });
    expect(topBarStatus()).not.toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "This device was revoked.",
    );
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();
  });

  it("reports engine errors while online", () => {
    fake.set(makeEngine({ error: "The engine refused the request." }));
    render(<App />);

    expect(screen.getByRole("alert")).toHaveTextContent(
      "The engine refused the request.",
    );
  });

  it("never renders the device key", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Devices" }));

    expect(screen.getByRole("dialog", { name: "Devices" })).toBeVisible();
    expect(document.body.innerHTML).not.toContain(FAKE_KEY);
  });
});

describe("roster", () => {
  it("selects the first bot and switches the conversation", async () => {
    const user = userEvent.setup();
    render(<App />);
    const roster = screen.getByRole("navigation", { name: "Bots" });

    expect(
      within(roster).getByRole("button", { name: "Research" }),
    ).toHaveAttribute("aria-current", "true");
    expect(screen.getByRole("textbox", { name: "Message" })).toBeEnabled();

    await user.click(within(roster).getByRole("button", { name: "Inbox" }));

    expect(
      screen.getByRole("log", { name: "Conversation with Inbox" }),
    ).toBeInTheDocument();
    expect(
      within(roster).getByRole("button", { name: "Inbox" }),
    ).toHaveAttribute("aria-current", "true");
    expect(
      within(roster).getByRole("button", { name: "Research" }),
    ).not.toHaveAttribute("aria-current");
  });

  it("creates a bot through the engine without adding it locally", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    const roster = screen.getByRole("navigation", { name: "Bots" });

    await user.click(within(roster).getByRole("button", { name: "New bot" }));
    const dialog = screen.getByRole("dialog", { name: "New bot" });
    const field = within(dialog).getByRole("textbox", { name: "Bot name" });
    expect(field).toHaveFocus();

    await user.click(
      within(dialog).getByRole("button", { name: "Create bot" }),
    );
    expect(field).toHaveAccessibleDescription("Enter a name.");
    await user.type(field, "x".repeat(65));
    await user.keyboard("{Enter}");
    expect(field).toHaveAccessibleDescription("Use at most 64 characters.");
    expect(engine.createBot).not.toHaveBeenCalled();

    await user.clear(field);
    await user.type(field, "  Scout  {Enter}");

    expect(engine.createBot).toHaveBeenCalledExactlyOnceWith("Scout");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(within(roster).getAllByRole("button")).toHaveLength(3);

    update({
      bots: [...engine.bots, { id: 3, name: "Scout", sessionId: 13n }],
    });
    expect(
      within(roster).getByRole("button", { name: "Scout" }),
    ).toBeInTheDocument();
  });

  it("offers a first bot when the engine has none", async () => {
    const user = userEvent.setup();
    const engine = makeEngine({ bots: [] });
    fake.set(engine);
    render(<App />);

    expect(
      screen.getByRole("heading", { name: "No bots yet" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Create a bot" }));
    await user.type(
      screen.getByRole("textbox", { name: "Bot name" }),
      "Helper{Enter}",
    );

    expect(engine.createBot).toHaveBeenCalledExactlyOnceWith("Helper");
  });
});

describe("devices", () => {
  it("revokes a device only after confirmation", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Devices" }));
    const list = screen.getByRole("list", { name: "Paired devices" });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("App 7This device");
    expect(items[2]).toHaveTextContent("Node 9Revoked");
    expect(
      within(list).queryByRole("button", { name: "Revoke device 9" }),
    ).not.toBeInTheDocument();

    await user.click(
      within(list).getByRole("button", { name: "Revoke device 8" }),
    );
    let confirm = screen.getByRole("dialog", { name: "Revoke device 8?" });
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    expect(confirm).not.toBeInTheDocument();
    expect(engine.revoke).not.toHaveBeenCalled();

    await user.click(
      within(list).getByRole("button", { name: "Revoke device 8" }),
    );
    confirm = screen.getByRole("dialog", { name: "Revoke device 8?" });
    await user.click(within(confirm).getByRole("button", { name: "Revoke" }));

    expect(engine.revoke).toHaveBeenCalledExactlyOnceWith(8);
    expect(screen.getByRole("dialog", { name: "Devices" })).toBeVisible();
    expect(
      within(list).getByRole("button", { name: "Revoke device 8" }),
    ).toBeInTheDocument();
  });

  it("warns when revoking this device", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "Devices" }));
    await user.click(screen.getByRole("button", { name: "Revoke device 7" }));

    expect(
      screen.getByRole("dialog", { name: "Revoke device 7?" }),
    ).toHaveAccessibleDescription(/the device you are using/);
  });

  it("disconnects this browser only after confirmation", async () => {
    const user = userEvent.setup();
    const engine = makeEngine();
    fake.set(engine);
    render(<App />);
    const trigger = screen.getByRole("button", { name: "Disconnect" });

    await user.click(trigger);
    await user.keyboard("{Escape}");
    expect(trigger).toHaveFocus();
    expect(engine.disconnect).not.toHaveBeenCalled();

    await user.click(trigger);
    await user.click(
      within(
        screen.getByRole("dialog", { name: "Disconnect this browser?" }),
      ).getByRole("button", { name: "Disconnect" }),
    );
    expect(engine.disconnect).toHaveBeenCalledOnce();

    update({ status: "unpaired" });
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeInTheDocument();
  });
});

describe("theme and help", () => {
  it("starts light and toggles to dark and back to light", async () => {
    const user = userEvent.setup();
    render(<App />);
    const root = document.documentElement;

    expect(root).not.toHaveClass("dark");
    await user.click(
      screen.getByRole("button", { name: "Switch to dark theme" }),
    );
    expect(root).toHaveClass("dark");

    await user.click(
      screen.getByRole("button", { name: "Switch to light theme" }),
    );
    expect(root).not.toHaveClass("dark");
  });

  it("opens and closes help with the keyboard, also before pairing", async () => {
    const user = userEvent.setup();
    fake.set(makeEngine({ status: "unpaired" }));
    render(<App />);
    const trigger = screen.getByRole("button", { name: "Help" });

    trigger.focus();
    await user.keyboard("{Enter}");

    const dialog = screen.getByRole("dialog", { name: "Help" });
    expect(dialog).toHaveTextContent("/run <command>");
    expect(dialog.contains(document.activeElement)).toBe(true);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });
});
