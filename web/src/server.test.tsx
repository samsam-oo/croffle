import { invoke } from "@tauri-apps/api/core";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { StrictMode, type ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import App from "./App";
import type { Engine } from "./features/connection";
import { stubScreenshots } from "./test/socket";

const fake = vi.hoisted(() => ({ engine: null as Engine | null }));

vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke: vi.fn(),
}));

vi.mock(import("./features/connection"), async (importOriginal) => ({
  ...(await importOriginal()),
  useEngine: () => {
    if (fake.engine === null) throw new Error("fake engine not set");
    return fake.engine;
  },
}));

const BASE: Engine = {
  status: "offline",
  error: null,
  deviceId: 7n,
  // Not a real key.
  key: "fake-device-key-for-tests-only",
  bots: [],
  nodes: [],
  defaultBrowser: false,
  devices: [],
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
  tree: { folders: [], chats: [] },
  changeTree: vi.fn(() => Promise.resolve(1)),
};
const UNPAIRED = { status: "unpaired", key: "" } as const;

/** Shows the app with the engine at `patch`; `show` updates the same app. */
function open(patch: Partial<Engine>, props: ComponentProps<typeof App> = {}) {
  const app = () => (
    <StrictMode>
      <App {...props} />
    </StrictMode>
  );
  fake.engine = { ...BASE, ...patch };
  const view = render(app());
  return {
    show: (next: Partial<Engine>) => {
      fake.engine = { ...BASE, ...next };
      view.rerender(app());
    },
  };
}

function stubPhone() {
  vi.stubGlobal("matchMedia", (media: string) => ({
    media,
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
}

function changeServer() {
  return screen.queryByRole("button", { name: "Change server…" });
}

/** Every command the app was asked for, with all that was passed to it. */
function commands() {
  return vi.mocked(invoke).mock.calls;
}

beforeEach(() => {
  stubScreenshots();
  vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
  document.documentElement.dataset["croffleServer"] = "true";
});

afterEach(() => {
  vi.useRealTimers();
  document.documentElement.removeAttribute("data-croffle-server");
  document.documentElement.removeAttribute("data-croffle-pairing-address");
  document.documentElement.removeAttribute("data-croffle-ios");
  document.documentElement.removeAttribute("data-croffle-android");
  localStorage.clear();
});

it("shows Android pairing and disconnect for a fixed engine", async () => {
  document.documentElement.removeAttribute("data-croffle-server");
  document.documentElement.dataset["croffleAndroid"] = "true";
  const user = userEvent.setup();
  const { show } = open(UNPAIRED);
  const page = screen.getByRole("main");
  expect(page).toHaveTextContent(
    `croffle-engine pair device ${location.origin}`,
  );
  expect(page).toHaveTextContent("paste the printed link above");
  expect(
    screen.getByRole("textbox", { name: "Pairing link or token" }),
  ).toBeVisible();
  expect(page).toHaveTextContent("encrypted on this device");
  expect(page).not.toHaveTextContent(/browser/iu);
  expect(changeServer()).not.toBeInTheDocument();
  expect(commands()).toEqual([]);

  show({ status: "offline" });
  await user.click(screen.getByRole("button", { name: "Disconnect" }));
  const dialog = screen.getByRole("dialog", { name: "Disconnect this app?" });
  expect(dialog).toHaveTextContent("from this Android device");
  expect(dialog).not.toHaveTextContent(/browser/iu);
});

describe("an app that can change its server", () => {
  it("hears once that the page came up, before any pairing", () => {
    const { show } = open(UNPAIRED);
    expect(commands()).toEqual([["server_ready"]]);

    show({ ...UNPAIRED, status: "pairing" });
    show({ status: "offline" });
    show(UNPAIRED);
    expect(commands()).toEqual([["server_ready"]]);
  });

  it("opens its setup from the pairing page, again after a failure", async () => {
    const user = userEvent.setup();
    open(UNPAIRED);
    const server = screen.getByRole("group", { name: "Server" });
    expect(within(server).getByText(window.location.origin)).toBeVisible();

    vi.mocked(invoke).mockRejectedValueOnce("unavailable");
    await user.click(
      within(server).getByRole("button", { name: "Change server…" }),
    );
    expect(await within(server).findByRole("alert")).toHaveTextContent(
      "Could not open the server setup. Try again.",
    );

    await user.click(
      within(server).getByRole("button", { name: "Change server…" }),
    );
    await waitFor(() => {
      expect(within(server).queryByRole("alert")).not.toBeInTheDocument();
    });
    expect(commands()).toEqual([
      ["server_ready"],
      ["show_server_setup"],
      ["show_server_setup"],
    ]);
  });

  it.each([
    ["macOS", "on this computer"],
    ["iOS", "in Keychain"],
  ])("tells where the %s app keeps its key when pairing", (system, place) => {
    if (system === "iOS") {
      document.documentElement.dataset["croffleIos"] = "true";
    }
    open(UNPAIRED);
    const page = screen.getByRole("main");
    expect(page).toHaveTextContent("sign in to this app");
    expect(page).toHaveTextContent(
      `This app keeps its device key ${place} until you disconnect or revoke it.`,
    );
    // A link opened on the device would pair its web browser instead.
    expect(page).toHaveTextContent("Then paste the printed link above.");
    expect(page).not.toHaveTextContent(/browser/iu);
  });

  it.each([
    ["macOS", "this computer"],
    ["iOS", "Keychain"],
  ])(
    "tells where the %s app's key was on Disconnect",
    async (system, place) => {
      if (system === "iOS") {
        document.documentElement.dataset["croffleIos"] = "true";
      }
      const user = userEvent.setup();
      open({ status: "offline" });
      await user.click(screen.getByRole("button", { name: "Disconnect" }));
      const dialog = screen.getByRole("dialog", {
        name: "Disconnect this app?",
      });
      expect(dialog).toHaveTextContent(
        `This app removes its device key for this server from ${place} and needs a new pairing link to reconnect.`,
      );
      expect(dialog).not.toHaveTextContent(/browser/iu);
    },
  );

  it("tells what disconnecting does to the node on this computer", async () => {
    const user = userEvent.setup();
    const entry = { paired_at: 0, last_ip: null, last_connected_at: null };
    open({
      status: "offline",
      devices: [
        { ...entry, id: 7, kind: "device", client: "Safari on macOS" },
        {
          ...entry,
          id: 8,
          kind: "node",
          client: null,
          name: "MacBook",
          linked_device_id: 7,
        },
      ],
    });
    await user.click(screen.getByRole("button", { name: "Disconnect" }));
    const dialog = screen.getByRole("dialog", { name: "Disconnect this app?" });
    expect(dialog).toHaveAccessibleDescription(
      /MacBook, stops .*stay listed on the engine until the device is revoked/u,
    );
  });

  it("stays on the page while a pairing link is redeemed", () => {
    open({ ...UNPAIRED, status: "pairing" });
    expect(changeServer()).toBeDisabled();
  });

  it.each(["desktop", "phone"])(
    "opens its setup from Settings offline on %s, passing nothing",
    async (layout) => {
      if (layout === "phone") stubPhone();
      const user = userEvent.setup();
      open({ status: "offline" });
      await user.click(screen.getByRole("button", { name: "Settings" }));
      const role = layout === "phone" ? "region" : "dialog";
      const settings = within(
        await screen.findByRole(role, { name: "Settings" }),
      );
      await user.click(settings.getByRole("button", { name: "Server" }));
      const page = settings.getByRole("region", { name: "Server" });
      expect(within(page).getByText(window.location.origin)).toBeVisible();

      await user.click(
        within(page).getByRole("button", { name: "Change server…" }),
      );
      expect(commands()).toEqual([["server_ready"], ["show_server_setup"]]);
    },
  );

  it("shows the setting that a search or a link names", async () => {
    window.history.replaceState(null, "", "/settings/server/items/server");
    open({ status: "offline" });
    await waitFor(() => {
      expect(changeServer()).toHaveFocus();
    });
    expect(window.location.pathname).toBe("/settings/server/items/server");
  });

  it("offers another server only after a lasting loss of the connection", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const pass = (ms: number) => {
      act(() => {
        vi.advanceTimersByTime(ms);
      });
    };
    const { show } = open({ status: "offline" });
    pass(9_000);
    expect(changeServer()).not.toBeInTheDocument();

    // Back for a moment: the wait starts over.
    show({ status: "connecting" });
    show({ status: "offline" });
    pass(9_000);
    expect(changeServer()).not.toBeInTheDocument();
    pass(1_000);
    const notice = screen.getByRole("group", { name: "Server connection" });
    const chats = screen.getByRole("navigation", { name: "Chats" });
    expect(chats).not.toContainElement(notice);
    expect(notice).toContainElement(changeServer());

    show({ status: "connecting" });
    expect(changeServer()).not.toBeInTheDocument();
  });

  it("can retry server setup without leaving an open chat on a phone", async () => {
    stubPhone();
    window.history.replaceState(null, "", "/chats/11");
    const chat = {
      bots: [{ id: 1, name: "Research", sessionId: 11n }],
      tree: {
        folders: [],
        chats: [
          {
            id: 11,
            botId: 1,
            members: [],
            title: "General",
            folderId: null,
            pinned: false,
            archived: false,
            activity: 0,
          },
        ],
      },
    };
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { show } = open({ ...chat, status: "offline" });
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    vi.useRealTimers();

    const user = userEvent.setup();
    const notice = screen.getByRole("group", { name: "Server connection" });
    expect(notice).toHaveTextContent(location.origin);
    expect(screen.getByRole("main")).not.toContainElement(notice);
    expect(screen.getByRole("button", { name: "Back to chats" })).toBeVisible();
    const change = within(notice).getByRole("button", {
      name: "Change server…",
    });
    vi.mocked(invoke).mockRejectedValueOnce("unavailable");
    await user.click(change);
    expect(await within(notice).findByRole("alert")).toBeVisible();
    await user.click(change);
    expect(within(notice).queryByRole("alert")).not.toBeInTheDocument();
    expect(commands()).toEqual([
      ["server_ready"],
      ["show_server_setup"],
      ["show_server_setup"],
    ]);

    show({ ...chat, status: "online" });
    expect(notice).not.toBeInTheDocument();
    expect(changeServer()).not.toBeInTheDocument();
  });
});

describe("an app whose server setup takes the pairing link", () => {
  const LINK = "<PAIRING_TOKEN>";
  const READY = ["server_ready"];
  const REQUIRED = ["show_server_setup", { pairing: "required" }];
  const FAILED = ["show_server_setup", { pairing: "failed" }];
  const NEEDS_LINK = { ...UNPAIRED, linkNeed: "required" } as const;

  /** Lets the page handle the app's answers. */
  async function settle() {
    await act(async () => {
      await Promise.resolve();
    });
  }

  function expectNoForm() {
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  }

  beforeEach(() => {
    vi.mocked(BASE.pair).mockClear();
    document.documentElement.dataset["crofflePairingAddress"] = "true";
  });

  it("goes back to it once for a link", async () => {
    const { show } = open({ ...UNPAIRED, status: "connecting" });
    expect(commands()).toEqual([READY]);
    show(NEEDS_LINK);
    expectNoForm();
    show(NEEDS_LINK);
    await settle();
    expect(commands()).toEqual([READY, REQUIRED]);
  });

  it("stays while the key of a disconnected device is removed, but not forever", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { show } = open({ status: "online" });
    show({ ...UNPAIRED, linkNeed: null });
    act(() => {
      vi.advanceTimersByTime(9_000);
    });
    expect(commands()).toEqual([READY]);
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(commands()).toEqual([READY, REQUIRED]);
  });

  it("redeems its link once, without a form, and then stays", () => {
    const { show } = open(
      { ...UNPAIRED, status: "connecting" },
      { pairingLink: LINK },
    );
    show(NEEDS_LINK);
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    expectNoForm();
    show({ ...UNPAIRED, status: "pairing" });
    expect(screen.getByRole("status")).toHaveTextContent("Opening link…");
    expectNoForm();
    show({ status: "online" });
    expect(screen.getByRole("navigation", { name: "Chats" })).toBeVisible();
    expect(BASE.pair).toHaveBeenCalledOnce();
    expect(commands()).toEqual([READY]);
  });

  it.each([
    ["after trying it", true],
    ["at once", false],
  ])("goes back once when the link is refused %s", async (_, tried) => {
    const { show } = open(NEEDS_LINK, { pairingLink: LINK });
    if (tried) show({ ...UNPAIRED, status: "pairing" });
    const refused = {
      ...UNPAIRED,
      linkNeed: "refused",
      error: "Refused.",
    } as const;
    show(refused);
    show(refused);
    await settle();
    expect(BASE.pair).toHaveBeenCalledOnce();
    expect(commands()).toEqual([READY, FAILED]);
  });

  it("retries a link in place and returns to setup only on cancellation", async () => {
    const user = userEvent.setup();
    const { show } = open(NEEDS_LINK, { pairingLink: LINK });
    const linkRetry = {
      busy: false,
      message: "Check your connection.",
      retry: vi.fn(),
      cancel: vi.fn(),
    };
    const retrying = { ...UNPAIRED, status: "pairing", linkRetry } as const;
    show(retrying);
    expectNoForm();
    expect(screen.getByRole("alert")).toHaveTextContent(linkRetry.message);
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(linkRetry.retry).toHaveBeenCalledOnce();
    show({ ...retrying, linkRetry: { ...linkRetry, busy: true } });
    expectNoForm();
    show(retrying);
    await settle();
    expect(commands()).toEqual([READY]);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(linkRetry.cancel).toHaveBeenCalledOnce();
    show(NEEDS_LINK);
    await settle();
    expect(commands()).toEqual([READY, REQUIRED]);
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(LINK);
  });

  it("collects a member profile without sending it or the link back to server setup", async () => {
    const user = userEvent.setup();
    const { show } = open(NEEDS_LINK, { pairingLink: LINK });
    const invitation = {
      submit: vi.fn(),
      cancel: vi.fn(),
      busy: false,
      problem: null,
    };
    const pairing = { ...UNPAIRED, status: "pairing" } as const;
    show({ ...pairing, invitation });
    const name = screen.getByRole("textbox", { name: "Display name" });
    const username = screen.getByRole("textbox", { name: "Username" });
    const create = screen.getByRole("button", { name: "Create account" });
    await user.type(name, "강".repeat(27));
    await user.type(username, "@River");
    expect(create).toBeDisabled();
    await user.clear(name);
    await user.type(name, " River ");
    await user.click(create);
    expect(invitation.submit).toHaveBeenCalledExactlyOnceWith({
      name: "River",
      username: "river",
    });
    show({ ...pairing, invitation: { ...invitation, problem: "username" } });
    expect(screen.getByRole("alert")).toHaveTextContent("username is taken");
    expect(username).toHaveAttribute("aria-invalid", "true");
    expect(create).toBeDisabled();
    await user.type(username, "_2");
    expect(name).toHaveValue(" River ");
    expect(create).toBeEnabled();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(commands()).toEqual([READY]);

    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(invitation.cancel).toHaveBeenCalledOnce();
    show(NEEDS_LINK);
    await settle();
    expect(commands()).toEqual([READY, REQUIRED]);
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(LINK);
  });

  it("asks before replacing a suspended account, without opening its workspace", async () => {
    const user = userEvent.setup();
    open({ status: "suspended", key: "" }, { pairingLink: LINK });
    expect(
      screen.getByRole("heading", { name: "Account suspended" }),
    ).toBeVisible();
    expect(screen.queryByRole("navigation", { name: "Chats" })).toBeNull();
    expect(BASE.pair).not.toHaveBeenCalled();
    expect(commands()).toEqual([READY]);
    await user.click(screen.getByRole("button", { name: "Pair again" }));
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(LINK);
  });

  it("drops the chat search on a new key even when the device ID is reused", async () => {
    const user = userEvent.setup();
    const { show } = open({ status: "online" });
    const search = () =>
      screen.getByRole("searchbox", { name: "Search chats" });
    await user.type(search(), "private query");
    expect(search()).toHaveValue("private query");
    show({ status: "online", key: "another-fake-pairing" });
    expect(search()).toHaveValue("");
    show({ status: "replaced", key: "" });
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Reload" })).toBeVisible();
    expect(commands()).toEqual([READY]);
  });

  it("strips an invitation opened in the same page and waits for consent", async () => {
    const user = userEvent.setup();
    open({ status: "online" });
    const token = "ab".repeat(32);
    act(() => {
      window.history.replaceState(null, "", `/#pair=${token}`);
      window.dispatchEvent(new HashChangeEvent("hashchange"));
    });
    expect(location.hash).toBe("");
    expect(BASE.pair).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Pair again" }));
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(token);
  });

  it("asks before its link replaces a key, and never leaves meanwhile", () => {
    const { show } = open({ status: "online" }, { pairingLink: LINK });
    expect(screen.getByRole("region", { name: "Pairing link" })).toBeVisible();
    expect(BASE.pair).not.toHaveBeenCalled();

    // The engine refuses the stored key: nothing is left to replace.
    show({ ...UNPAIRED, linkNeed: null, error: "Revoked." });
    expect(BASE.pair).toHaveBeenCalledExactlyOnceWith(LINK);
    show({ ...NEEDS_LINK, error: "Revoked." });
    expect(commands()).toEqual([READY]);
  });

  it("does not pair again with an unanswered link after Disconnect", () => {
    const { show } = open({ status: "online" }, { pairingLink: LINK });
    show(NEEDS_LINK);
    expect(BASE.pair).not.toHaveBeenCalled();
    expect(commands()).toEqual([READY, REQUIRED]);
  });

  it("stays with an error that a new link does not solve", async () => {
    const user = userEvent.setup();
    open({ ...UNPAIRED, linkNeed: "held", error: "Unlock Keychain." });
    expect(screen.getByRole("alert")).toHaveTextContent("Unlock Keychain.");
    expectNoForm();
    expect(commands()).toEqual([READY]);

    await user.click(
      screen.getByRole("button", { name: "Enter pairing link" }),
    );
    expect(commands()).toEqual([READY, REQUIRED]);
  });

  it("offers another try when the setup does not open", async () => {
    const user = userEvent.setup();
    vi.mocked(invoke).mockImplementation((command) =>
      command === "show_server_setup"
        ? Promise.reject(new Error("unavailable"))
        : Promise.resolve(undefined),
    );
    open({ ...UNPAIRED, linkNeed: "refused", error: "Refused." });
    expect(await screen.findByText("Refused.")).toBeVisible();
    expect(
      screen.getByText("Could not open the server setup. Try again."),
    ).toBeVisible();
    expect(commands()).toEqual([READY, FAILED]);

    await user.click(
      screen.getByRole("button", { name: "Enter pairing link" }),
    );
    expect(commands()).toEqual([READY, FAILED, FAILED]);
  });

  it("offers another try when the app agrees but the page stays", () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    open(NEEDS_LINK);
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(
      screen.getByRole("button", { name: "Enter pairing link" }),
    ).toBeVisible();
  });

  it("keeps the form while an app's request waits for the pairing", () => {
    open(NEEDS_LINK, { connectRequest: "fake-request" });
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeVisible();
    expect(commands()).toEqual([READY]);
  });
});

describe("the node on this computer", () => {
  const root = document.documentElement;
  const studio = { id: 8, name: "Studio", scopes: 7, online: false };

  /** What the app does for the node's entry in the menu of its icon. */
  function showFromMenu() {
    act(() => {
      window.dispatchEvent(new Event("croffle-show-node"));
    });
  }

  async function openSettings(user: UserEvent) {
    await user.click(screen.getByRole("button", { name: "Settings" }));
    return within(await screen.findByRole("dialog", { name: "Settings" }));
  }

  /** What the app does when the node changes its state. */
  function report(state: string) {
    act(() => {
      root.dataset["croffleNode"] = state;
      window.dispatchEvent(new Event("croffle-node"));
    });
  }

  beforeEach(() => {
    root.removeAttribute("data-croffle-server");
    root.dataset["croffleDesktop"] = "true";
  });

  afterEach(() => {
    root.removeAttribute("data-croffle-desktop");
    root.removeAttribute("data-croffle-node");
  });

  it("shows live local status in Settings, not in the chat controls", async () => {
    const user = userEvent.setup();
    root.dataset["croffleNode"] = "stopped";
    open({ status: "offline", nodes: [studio] });
    expect(
      screen.queryByRole("button", { name: /^Node/u }),
    ).not.toBeInTheDocument();

    const settings = await openSettings(user);
    const nodes = settings.getByRole("button", { name: "Nodes" });
    expect(nodes).toHaveAccessibleDescription(/This computer: Stopped/u);
    for (const [state, name] of [
      ["connecting", /This computer: Connecting…/u],
      ["error", /This computer: Needs attention/u],
      ["ready", /This computer: Running/u],
    ] as const) {
      report(state);
      expect(nodes).toHaveAccessibleDescription(name);
    }
    expect(commands()).toEqual([]);

    vi.mocked(invoke).mockRejectedValue("unavailable");
    await user.click(nodes);
    const local = settings.getByRole("region", { name: "This computer" });
    expect(
      within(local).getByRole("button", { name: "Stop node" }),
    ).toBeEnabled();
    expect(settings.getByRole("group", { name: "Studio" })).toBeVisible();
    expect(window.location.pathname).toBe("/settings/nodes");
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("does not expose an unknown local state in Settings", async () => {
    const user = userEvent.setup();
    open({ status: "offline" });
    const settings = await openSettings(user);
    const nodes = settings.getByRole("button", { name: "Nodes" });
    report("ready");
    expect(nodes).toHaveAccessibleDescription(/This computer: Running/u);
    report("/Users/example/private");
    expect(nodes).not.toHaveAccessibleDescription(/Running/u);
    expect(document.body.innerHTML).not.toContain("/Users/example");
  });

  it("opens Nodes from the desktop menu offline, even over node details", async () => {
    const user = userEvent.setup();
    root.dataset["croffleNode"] = "unsupported";
    open({ status: "offline", nodes: [studio] });
    showFromMenu();
    const settings = within(
      await screen.findByRole("dialog", { name: "Settings" }),
    );
    expect(window.location.pathname).toBe("/settings/nodes");
    expect(
      settings.getByRole("region", { name: "This computer" }),
    ).toHaveTextContent("Needs macOS 14 or later");
    expect(commands()).toEqual([]);

    const remote = settings.getByRole("group", { name: "Studio" });
    await user.click(within(remote).getByRole("button", { name: "Details" }));
    const details = await screen.findByRole("dialog", {
      name: "Details · Studio",
    });
    expect(window.location.pathname).toBe("/settings/nodes/8");
    showFromMenu();
    await waitFor(() => {
      expect(details).not.toBeInTheDocument();
    });
    expect(window.location.pathname).toBe("/settings/nodes");
    expect(
      settings.getByRole("region", { name: "This computer" }),
    ).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("keeps pairing in view when the desktop menu is used before pairing", () => {
    open(UNPAIRED);
    const hint = "Pair this app with your server first.";
    expect(screen.queryByText(hint)).not.toBeInTheDocument();
    showFromMenu();
    expect(screen.getByText(hint)).toBeVisible();
    expect(
      screen.getByRole("textbox", { name: "Pairing link or token" }),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(commands()).toEqual([]);
  });

  it.each(["browser", "iOS", "Android"])(
    "shows only server-managed nodes on %s",
    async (platform) => {
      root.removeAttribute("data-croffle-desktop");
      if (platform === "iOS") root.dataset["croffleIos"] = "true";
      if (platform === "Android") root.dataset["croffleAndroid"] = "true";
      root.dataset["croffleNode"] = "ready";
      const user = userEvent.setup();
      open({ status: "offline", nodes: [studio] });
      showFromMenu();
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

      const settings = await openSettings(user);
      const nodes = settings.getByRole("button", { name: "Nodes" });
      expect(nodes).not.toHaveAccessibleDescription(/This computer/u);
      await user.click(nodes);
      expect(settings.getByRole("group", { name: "Studio" })).toBeVisible();
      expect(
        settings.queryByRole("region", { name: "This computer" }),
      ).not.toBeInTheDocument();
      expect(commands().some(([command]) => command === "computer_info")).toBe(
        false,
      );
    },
  );
});

it("never opens native setup from a browser", async () => {
  document.documentElement.removeAttribute("data-croffle-server");
  const user = userEvent.setup();
  const { show } = open(UNPAIRED);
  expect(changeServer()).not.toBeInTheDocument();
  const page = screen.getByRole("main");
  expect(page).toHaveTextContent("Open your sign-up link in this browser");
  expect(screen.queryByRole("textbox")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Paste a link" }));
  expect(page).toHaveTextContent(
    "This browser keeps its device key until you disconnect or revoke it.",
  );

  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  show({ status: "offline" });
  act(() => {
    vi.advanceTimersByTime(60_000);
  });
  expect(changeServer()).not.toBeInTheDocument();
  expect(commands()).toEqual([]);
});
