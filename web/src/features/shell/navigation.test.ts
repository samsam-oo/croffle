import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Item } from "../inbox/api";
import {
  currentRoute,
  navigate,
  newChatPage,
  useChatDetailsHistory,
  useCleanAddress,
  useInboxNavigation,
  useMessageCursor,
  useNewChatRecipients,
  useProfileNavigation,
  useRouteParam,
  useViewerRoute,
  useWorkspaceHistory,
  viewerPage,
} from "./navigation";

/** Everything the address names about the chat pages, for the chat 21. */
function openAt(path: string) {
  window.history.replaceState(null, "", path);
  return renderHook(() => ({
    chat: useRouteParam("chat"),
    cursor: useMessageCursor(21n),
    viewer: useViewerRoute(21n),
    otherViewer: useViewerRoute(2n),
    recipients: useNewChatRecipients(),
  })).result;
}

/** The address after the origin. */
function address() {
  const { pathname, search, hash } = window.location;
  return pathname + search + hash;
}

/** The IDs 1 to `count`, as a new chat's address lists them. */
function idsTo(count: number): number[] {
  return Array.from({ length: count }, (_, index) => index + 1);
}

describe("the recipients of a new chat", () => {
  it.each([[[7]], [[9, 7, 8]], [idsTo(64)], [[Number.MAX_SAFE_INTEGER]]])(
    "are read as they were named: %j",
    (to) => {
      const open = openAt(`/chats/${newChatPage(to)}`);
      expect(open.current.chat).toBe("new");
      expect(open.current.recipients).toEqual(to);
    },
  );

  it("are listed after literal commas, the lead first", () => {
    expect(newChatPage([7, 3])).toBe("new?bots=7,3");
    openAt("/chats/21");
    act(() => {
      navigate("chat", newChatPage([7, 3]));
    });
    expect(address()).toBe("/chats/new?bots=7,3");
    expect(currentRoute().chat).toBe("new?bots=7,3");
  });

  it.each([
    "bots=7,3",
    "bots=7%2C3",
    "bots=7%2c3",
    "foo=x&bots=7,3&bar=y",
    "bots&bots=7,3",
    "Bots=9&%62ots=9&bots=7%2C3&",
  ])("are all that stays of ?%s", (query) => {
    const open = openAt(`/chats/new?${query}#kept`);
    const { recipients } = open.current;
    const entries = window.history.length;
    expect(recipients).toEqual([7, 3]);
    expect(currentRoute().chat).toBe("new?bots=7,3");

    renderHook(() => {
      useCleanAddress();
    });
    act(() => {
      navigate("chat", "new?bots=7,3");
    });
    expect(address()).toBe("/chats/new?bots=7,3#kept");
    expect(window.history.length).toBe(entries);
    expect(open.current.recipients).toBe(recipients);
  });

  it("may be left out", () => {
    expect(newChatPage([])).toBe("new");
    const open = openAt("/chats/new");
    expect(open.current.chat).toBe("new");
    expect(open.current.recipients).toBeNull();
  });

  it.each([
    "bots",
    "bots=",
    "bots=0",
    "bots=07",
    "bots=-7",
    "bots=+7",
    "bots=7.0",
    "bots=%37",
    "bots=,7",
    "bots=7,",
    "bots=7%2C",
    "bots=7,,9",
    "bots=7,%209",
    "bots=7%252C9",
    "bots=7;9",
    "bots=7,9,7",
    "bots=7?from=mail",
    "bots=9007199254740992",
    `bots=${idsTo(65).join(",")}`,
    "bots=7&bots=9",
    "bots=7&bots=7",
    "bots=7&bots=",
    "Bots=7",
    "%62ots=7",
    "to=7",
  ])("are not named by ?%s, which opens a new chat without", (query) => {
    const open = openAt(`/chats/new?${query}`);
    expect(open.current.chat).toBe("new");
    expect(open.current.recipients).toBeNull();
    expect(currentRoute().chat).toBe("new");

    renderHook(() => {
      useCleanAddress();
    });
    expect(address()).toBe("/chats/new");
  });

  it.each([
    "new/",
    "new/bots/7",
    "new/bots/7,9",
    "new%3Fbots=7",
    "new/screen/3",
    "21/bots/7",
  ])("are not named by %s, which opens no new chat", (page) => {
    const open = openAt(`/chats/${page}`);
    expect(open.current.chat).toBe(page);
    expect(open.current.recipients).toBeNull();
  });
});

describe("the screen open in a chat", () => {
  /** The bot that leads the chat 21. */
  const LEAD = 1;

  it.each([
    ["21/screen/3", { nodeId: 3, botId: null }, "computer", null],
    ["21/browser/3", { nodeId: 3, botId: LEAD }, "browser", null],
    ["21/browser/default", { nodeId: null, botId: LEAD }, "browser", null],
    ["21/browser/3/bots/7", { nodeId: 3, botId: 7 }, "browser", 7],
    ["21/browser/default/bots/7", { nodeId: null, botId: 7 }, "browser", 7],
  ] as const)("is linked as %s", (page, target, source, botId) => {
    expect(viewerPage(21n, target, LEAD)).toBe(page);
    const open = openAt(`/chats/${page}`);
    expect(open.current.chat).toBe("21");
    expect(open.current.viewer).toEqual({
      nodeId: target.nodeId,
      botId,
      source,
    });
    expect(open.current.otherViewer).toBeNull();
    expect(open.current.cursor).toBeNull();
  });

  it.each([
    "21/screen",
    "21/screen/",
    "21/screen/0",
    "21/screen/03",
    "21/screen/default",
    "21/screen/3/",
    "21/screen/3/bots/7",
    "21/screen/9007199254740992",
    "21/browser",
    "21/browser/Default",
    "21/browser/3/",
    "21/browser/3/7",
    "21/browser/3/bots",
    "21/browser/3/bots/",
    "21/browser/3/bots/07",
    "21/browser/3/bots/7/8",
    "21/browser/3/bots/7,8",
    "021/screen/3",
    "new/browser/default",
  ])("is not named by %s, which opens no chat", (page) => {
    const open = openAt(`/chats/${page}`);
    expect(open.current.chat).toBe(page);
    expect(open.current.viewer).toBeNull();
  });
});

describe("a chat page behind Settings", () => {
  it.each([
    "inbox",
    "new",
    "new?bots=9,7",
    "21/browser/3/bots/7",
    "21/messages/5",
  ])("stays %s, with the same objects", (page) => {
    const open = openAt(`/chats/${page}`);
    const before = open.current;

    act(() => {
      navigate("settings", "appearance");
    });
    expect(address()).toBe("/settings/appearance");
    expect(currentRoute()).toEqual({ chat: page, settings: "appearance" });
    expect(open.current.chat).toBe(before.chat);
    expect(open.current.cursor).toBe(before.cursor);
    expect(open.current.viewer).toBe(before.viewer);
    expect(open.current.recipients).toBe(before.recipients);

    act(() => {
      navigate("settings", null);
    });
    expect(address()).toBe(`/chats/${page}`);
  });

  it("may change to a new chat, which the settings then close to", () => {
    const open = openAt("/settings/appearance");
    act(() => {
      navigate("chat", newChatPage([7, 3]));
    });
    expect(address()).toBe("/settings/appearance");
    expect(open.current.recipients).toEqual([7, 3]);

    act(() => {
      navigate("settings", null, "replace");
    });
    expect(address()).toBe("/chats/new?bots=7,3");
  });

  it.each([
    ["new?foo=x&bots=7%2C3&bar=y", "new?bots=7,3"],
    ["new?bots=7&bots=3", "new"],
    ["new?from=mail", "new"],
    ["21/messages/5?bots=7", "21/messages/5"],
  ])("is remembered without any other query: %s", (remembered, page) => {
    const entry = { other: 1, backgroundChat: remembered };
    const clean = { other: 1, backgroundChat: page };
    window.history.replaceState(entry, "", "/settings/devices");
    renderHook(() => {
      useCleanAddress();
    });
    expect(window.history.state).toEqual(clean);

    // As Back and Forward reach an older entry.
    window.history.replaceState(entry, "", "/settings/devices?from=mail");
    expect(currentRoute().chat).toBe(page);
    window.dispatchEvent(new PopStateEvent("popstate"));
    expect(window.history.state).toEqual(clean);
    expect(address()).toBe("/settings/devices");
  });
});

/** Wait for the browser, not just the request to move. */
async function travel(go: (() => void) | null | undefined) {
  if (!go) throw new Error("History action unavailable");
  await act(async () => {
    const arrived = new Promise((resolve) => {
      window.addEventListener("popstate", resolve, { once: true });
    });
    go();
    await arrived;
  });
}

describe("workspace history", () => {
  it("stops at the first workspace entry even with earlier browser history and repeated presses", async () => {
    window.history.replaceState(null, "", "/authorize");
    window.history.pushState({ other: 1 }, "", "/chats/21/messages/5");
    const { result } = renderHook(useWorkspaceHistory);
    expect(result.current.back).toBeNull();
    expect(result.current.forward).toBeNull();
    expect(window.history.state).toMatchObject({ other: 1 });
    act(() => {
      navigate("chat", "21/messages/5");
      navigate("chat", "inbox");
      navigate("chat", "inbox");
    });
    const { back, recent } = result.current;
    await travel(() => {
      back?.();
      back?.();
      recent[0]?.go();
    });
    expect(address()).toBe("/chats/21/messages/5");
    expect(result.current.back).toBeNull();
    expect(result.current.recent.map((page) => page.chat)).toEqual(["inbox"]);
    await travel(() => {
      back?.();
      result.current.forward?.();
    });
    expect(address()).toBe("/chats/inbox");
    expect(result.current.forward).toBeNull();
  });

  it("jumps to an existing visit, keeps Forward on replace and drops it on a new branch", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    window.history.replaceState(null, "", "/chats/21");
    const { result } = renderHook(useWorkspaceHistory);
    act(() => {
      navigate("chat", "inbox");
      navigate("chat", "new?bots=7,3");
      navigate("settings", "general");
      navigate("chat", "21/messages/5");
    });
    await travel(result.current.recent[2]?.go);
    expect(address()).toBe("/chats/21");
    expect(result.current.back).toBeNull();
    expect(result.current.recent).toMatchObject([
      { chat: "21/messages/5", settings: "general" },
      { chat: "new?bots=7,3", settings: null },
      { chat: "inbox", settings: null },
    ]);
    await travel(result.current.recent[0]?.go);
    expect(currentRoute()).toEqual({
      chat: "21/messages/5",
      settings: "general",
    });
    await travel(() => {
      window.history.go(-2);
    });
    act(() => {
      navigate("chat", "people", "replace");
    });
    expect(result.current.forward).not.toBeNull();
    await travel(result.current.forward);
    expect(address()).toBe("/chats/new?bots=7,3");
    await travel(result.current.back);
    expect(address()).toBe("/chats/people");
    act(() => {
      navigate("chat", "42");
    });
    expect(result.current.forward).toBeNull();
    expect(result.current.recent.map((page) => page.chat)).toEqual([
      "people",
      "21",
    ]);
  });

  it("lists the newest ten distinct other pages, keeping the latest visit", async () => {
    window.history.replaceState(null, "", "/chats/1");
    const { result } = renderHook(useWorkspaceHistory);
    act(() => {
      for (const id of idsTo(12)) navigate("chat", String(id));
      navigate("chat", "3");
      navigate("chat", "7");
    });
    expect(result.current.recent.map((page) => page.chat)).toEqual([
      "3",
      "12",
      "11",
      "10",
      "9",
      "8",
      "6",
      "5",
      "4",
      "2",
    ]);
    await travel(result.current.recent[0]?.go);
    await travel(result.current.back);
    expect(address()).toBe("/chats/12");
  });

  it("does not inherit a previous mount's visits or profile, even on native Back", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    window.history.replaceState(null, "", "/chats/21");
    const bot = { id: 7, name: "Scout", sessionId: 21n };
    function usePages() {
      return {
        history: useWorkspaceHistory(),
        profile: useProfileNavigation([bot], true),
      };
    }
    const first = renderHook(usePages);
    act(() => {
      first.result.current.profile.show(7);
      first.result.current.profile.show(7);
      navigate("chat", "inbox");
    });
    expect(first.result.current.history.recent).toMatchObject([
      { chat: "21", profileId: 7 },
      { chat: "21", profileId: null },
    ]);
    await travel(first.result.current.history.back);
    expect(first.result.current.profile.active).toBe(bot);
    first.unmount();
    const { result } = renderHook(usePages);
    expect(result.current.profile.active).toBeNull();
    expect(result.current.history.back).toBeNull();
    expect(result.current.history.forward).toBeNull();
    act(() => {
      navigate("chat", "42");
    });
    expect(result.current.history.recent).toMatchObject([
      { chat: "21", profileId: null },
    ]);
    await travel(() => {
      window.history.go(-2);
    });
    expect(result.current.history.back).toBeNull();
    expect(result.current.history.forward).toBeNull();
    expect(result.current.history.recent).toEqual([]);
  });

  it("does not turn a foreign address or an unknown state into a way out", () => {
    window.history.replaceState({ other: 1 }, "", "/authorize?code=2");
    const { result } = renderHook(useWorkspaceHistory);
    expect(window.history.state).toEqual({ other: 1 });
    act(() => {
      navigate("chat", "21");
    });
    expect(result.current.back).toBeNull();
    act(() => {
      navigate("chat", "inbox");
    });
    act(() => {
      window.history.replaceState({ other: 2 }, "", "/chats/42");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(result.current.back).toBeNull();
    expect(result.current.forward).toBeNull();
    expect(result.current.recent).toEqual([]);
    act(() => {
      navigate("chat", "21");
      navigate("chat", "42");
    });
    expect(result.current.back).not.toBeNull();
    act(() => {
      window.history.replaceState(window.history.state, "", "/authorize");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(result.current.back).toBeNull();
    expect(result.current.recent).toEqual([]);
  });
});

describe("temporary desktop pages", () => {
  it.each(["buttons", "browser"] as const)(
    "keeps Forward through nested Settings and closing, using %s",
    async (how) => {
      window.history.replaceState({ other: 1 }, "", "/chats/21/messages/5");
      const { result } = renderHook(useWorkspaceHistory);
      act(() => {
        navigate("chat", "42");
      });
      await travel(result.current.back);
      const entries = window.history.length;
      const recent = result.current.recent;
      act(() => {
        navigate("settings", "general");
        navigate("settings", "nodes/3/scopes");
        navigate("settings", "bot-settings/7/approvals");
      });
      expect(address()).toBe("/settings/bot-settings/7/approvals");
      expect(result.current.recent).toBe(recent);
      expect(result.current.back).toBeNull();
      expect(result.current.forward).not.toBeNull();
      act(() => {
        navigate("settings", null);
      });
      expect(address()).toBe("/chats/21/messages/5");
      expect(window.history.state).toMatchObject({ other: 1 });
      expect(window.history.length).toBe(entries);
      await travel(
        how === "buttons"
          ? result.current.forward
          : () => {
              window.history.forward();
            },
      );
      expect(address()).toBe("/chats/42");
      await travel(result.current.back);
      expect(address()).toBe("/chats/21/messages/5");
    },
  );

  it.each([-1, 1] as const)(
    "dismisses Settings on browser traversal %s and never reopens it on return",
    async (direction) => {
      window.history.replaceState(null, "", "/chats/21");
      const { result } = renderHook(useWorkspaceHistory);
      act(() => {
        navigate("chat", "42");
      });
      if (direction === 1) await travel(result.current.back);
      const underlying = address();
      act(() => {
        navigate("settings", "general");
        navigate("settings", "nodes/3/scopes");
      });
      await travel(() => {
        window.history.go(direction);
      });
      expect(currentRoute().settings).toBeNull();
      await travel(() => {
        window.history.go(-direction);
      });
      expect(address()).toBe(underlying);
      expect(currentRoute().settings).toBeNull();
      expect(
        result.current.recent.every((page) => page.settings === null),
      ).toBe(true);
    },
  );

  it.each([-1, 1] as const)(
    "does not replay a desktop bot profile after browser traversal %s",
    async (direction) => {
      const bot = { id: 7, name: "Scout", sessionId: 21n };
      window.history.replaceState(null, "", "/chats/21/messages/5");
      const { result } = renderHook(() => ({
        workspace: useWorkspaceHistory(),
        profile: useProfileNavigation([bot], true),
      }));
      act(() => {
        navigate("chat", "42");
      });
      if (direction === 1) await travel(result.current.workspace.back);
      const underlying = address();
      act(() => {
        result.current.profile.show(7);
      });
      await travel(() => {
        window.history.go(direction);
      });
      expect(result.current.profile.active).toBeNull();
      await travel(() => {
        window.history.go(-direction);
      });
      expect(address()).toBe(underlying);
      expect(result.current.profile.active).toBeNull();
      expect(
        result.current.workspace.recent.every(
          (page) => page.profileId === null,
        ),
      ).toBe(true);
    },
  );

  it("does not revive an abandoned dialog after its workspace was torn down", async () => {
    window.history.replaceState(null, "", "/chats/21");
    const first = renderHook(useWorkspaceHistory);
    act(() => {
      navigate("chat", "42/messages/5");
      navigate("settings", "nodes/3/scopes");
    });
    await travel(() => {
      window.history.back();
    });
    first.unmount();
    const second = renderHook(useWorkspaceHistory);
    await travel(() => {
      window.history.forward();
    });
    expect(address()).toBe("/chats/42/messages/5");
    expect(currentRoute().settings).toBeNull();
    expect(second.result.current.back).toBeNull();
    expect(second.result.current.recent).toEqual([]);
  });

  it("keeps linked Settings and its background through Strict Mode remounts", async () => {
    window.history.replaceState(
      { backgroundChat: "new?bots=7,3" },
      "",
      "/settings/nodes/3",
    );
    const { result } = renderHook(useWorkspaceHistory, {
      reactStrictMode: true,
    });
    expect(currentRoute()).toEqual({
      chat: "new?bots=7,3",
      settings: "nodes/3",
    });
    act(() => {
      navigate("settings", null);
      navigate("chat", "42");
    });
    await travel(result.current.back);
    expect(address()).toBe("/chats/new?bots=7,3");
    expect(currentRoute().settings).toBeNull();
  });

  it("uses the same durable destinations for in-app traversal while Settings is open", async () => {
    window.history.replaceState(null, "", "/chats/21");
    const { result } = renderHook(useWorkspaceHistory);
    act(() => {
      navigate("chat", "42");
    });
    act(() => {
      navigate("settings", "general");
    });
    await travel(result.current.back);
    expect(address()).toBe("/chats/21");
    act(() => {
      navigate("settings", "nodes");
    });
    await travel(result.current.forward);
    expect(address()).toBe("/chats/42");
    await travel(result.current.back);
    expect(address()).toBe("/chats/21");
  });

  it("restores each caller when a profile covers Settings or chat details", async () => {
    const bot = { id: 7, name: "Scout", sessionId: 21n };
    window.history.replaceState(null, "", "/chats/21/messages/5");
    const { result } = renderHook(() => ({
      workspace: useWorkspaceHistory(),
      details: useChatDetailsHistory(),
      profile: useProfileNavigation([bot], true),
    }));
    act(result.current.details.history.show);
    const entries = window.history.length;
    act(() => {
      navigate("settings", "bot-settings/7");
      result.current.profile.show(7);
    });
    expect(result.current.profile.active).toBe(bot);
    act(result.current.profile.close);
    expect(result.current.profile.active).toBeNull();
    expect(currentRoute().settings).toBe("bot-settings/7");
    act(() => {
      navigate("settings", null);
    });
    expect(result.current.details.open).toBe(true);
    act(() => {
      result.current.profile.show(7);
    });
    act(result.current.profile.close);
    expect(result.current.details.open).toBe(true);
    expect(window.history.length).toBe(entries);
    await travel(result.current.workspace.back);
    expect(result.current.details.open).toBe(false);
    await travel(result.current.workspace.forward);
    expect(result.current.details.open).toBe(true);
    expect(result.current.profile.active).toBeNull();
  });

  it("closes direct settings links without inventing a previous workspace visit", () => {
    window.history.replaceState(
      { backgroundChat: "21/messages/5" },
      "",
      "/settings/nodes/3/scopes",
    );
    const { result } = renderHook(useWorkspaceHistory);
    const entries = window.history.length;
    expect(currentRoute().settings).toBe("nodes/3/scopes");
    expect(result.current.back).toBeNull();
    act(() => {
      navigate("settings", "general");
      navigate("settings", null);
    });
    expect(address()).toBe("/chats/21/messages/5");
    expect(result.current.back).toBeNull();
    expect(result.current.recent).toEqual([]);
    expect(window.history.length).toBe(entries);
    act(() => {
      navigate("chat", "42");
    });
    expect(result.current.recent).toMatchObject([
      { chat: "21/messages/5", settings: null },
    ]);
  });

  it("keeps hidden-channel request dialogs out of history at every width", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    window.history.replaceState(null, "", "/chats/inbox");
    const { result } = renderHook(() => ({
      workspace: useWorkspaceHistory(),
      inbox: useInboxNavigation(),
    }));
    act(() => {
      navigate("chat", "21");
    });
    await travel(result.current.workspace.back);
    const entries = window.history.length;
    const item: Item = {
      id: "question:5",
      kind: "question",
      title: "A question",
      body: "",
      at: 123,
      count: 1,
      read: false,
      pending: true,
      session: "0",
      cursor: null,
      room: null,
      target: "5",
      sender: { kind: "bot", id: "1", name: "Scout" },
      chat: null,
      unread: 0,
      action: null,
    };
    act(() => {
      result.current.inbox.open(item, "inbox");
    });
    expect(result.current.inbox.destination?.target).toBe("5");
    expect(result.current.workspace.forward).not.toBeNull();
    expect(window.history.length).toBe(entries);
    act(() => {
      navigate("workspace", "inbox", "replace");
    });
    expect(result.current.inbox.destination).toBeNull();
    await travel(result.current.workspace.forward);
    expect(address()).toBe("/chats/21");
    await travel(result.current.workspace.back);
    expect(result.current.inbox.destination).toBeNull();
  });

  it("keeps phone Settings as a navigable tab with its own detail pages", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
    window.history.replaceState(null, "", "/chats/inbox");
    const { result } = renderHook(useWorkspaceHistory);
    act(() => {
      navigate("settings", "list");
      navigate("settings", "nodes/3");
    });
    await travel(result.current.back);
    expect(address()).toBe("/settings");
    await travel(result.current.back);
    expect(address()).toBe("/chats/inbox");
    await travel(result.current.forward);
    expect(address()).toBe("/settings");
    await travel(result.current.forward);
    expect(address()).toBe("/settings/nodes/3");
  });
});

describe("an item opened from Inbox", () => {
  it("opens Vault activity without putting an occurrence ID in the address or history", () => {
    const page = openAt("/chats/inbox");
    const { result } = renderHook(useInboxNavigation);
    act(() => {
      result.current.open(
        {
          id: "vault:42",
          kind: "vault",
          title: "A bot used a secure form",
          body: "Sent to the browser.",
          at: 123,
          count: 1,
          read: false,
          pending: false,
          session: null,
          cursor: null,
          room: null,
          target: null,
          sender: null,
          chat: null,
          unread: 1,
          action: null,
        },
        "inbox",
      );
    });
    expect(address()).toBe("/settings/vault/items/vault-activity");
    expect(page.current.chat).toBe("inbox");
    expect(JSON.stringify(window.history.state)).not.toContain("vault:42");
  });

  it("keeps the particular private request only for this pairing and out of links", async () => {
    const room = "a".repeat(32);
    const target = "b".repeat(32);
    const page = openAt("/chats/inbox");
    const { result } = renderHook(useWorkspaceHistory);
    const first = renderHook(useInboxNavigation);
    act(() => {
      first.result.current.open(
        {
          id: `request:${room}:${target}`,
          kind: "request",
          title: "A private question",
          body: "Review this request",
          at: 123,
          count: 1,
          read: false,
          pending: true,
          session: null,
          cursor: null,
          room,
          target,
          sender: { kind: "person", id: null, name: "Ada" },
          chat: "Ada and Scout",
          unread: 1,
          action: null,
        },
        "inbox",
      );
    });
    expect(page.current.chat).toBe(`shared/${room}`);
    expect(address()).toBe(`/chats/shared/${room}`);
    expect(first.result.current.destination?.target).toBe(target);
    expect(JSON.stringify(window.history.state)).not.toContain(
      "private question",
    );
    const details = renderHook(useChatDetailsHistory);
    act(details.result.current.history.show);
    expect(first.result.current.destination).toMatchObject({ target });
    expect(first.result.current.fromInbox).toBe(true);
    act(() => {
      navigate("chat", "21");
    });
    expect(details.result.current.open).toBe(false);
    expect(first.result.current.fromInbox).toBe(false);
    await travel(result.current.recent[0]?.go);
    expect(details.result.current.open).toBe(false);
    expect(first.result.current.destination).toMatchObject({ target });
    act(() => {
      window.history.replaceState(window.history.state, "", "/chats/21");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(first.result.current.destination).toBeNull();
    expect(first.result.current.fromInbox).toBe(false);
    act(() => {
      window.history.replaceState(
        window.history.state,
        "",
        `/chats/shared/${room}`,
      );
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(first.result.current.destination?.target).toBe(target);
    first.unmount();
    // Where it came from names no request, so a reload keeps that.
    const again = renderHook(useInboxNavigation).result.current;
    expect(again.destination).toBeNull();
    expect(again.fromInbox).toBe(true);
  });

  it("stays with Inbox through steps in its chat, until another chat or leaving it", async () => {
    const page = openAt("/chats/inbox");
    const { result } = renderHook(useInboxNavigation);
    const from = () => result.current.fromInbox;
    const item: Item = {
      id: "reply:5",
      kind: "reply",
      title: "Plans · Scout",
      body: "Done.",
      at: 123,
      count: 1,
      read: true,
      pending: false,
      session: "21",
      cursor: "5",
      room: null,
      target: null,
      sender: { kind: "bot", id: "1", name: "Scout" },
      chat: "Plans",
      unread: 0,
      action: null,
    };
    act(() => {
      result.current.open(item, "inbox");
    });
    expect(address()).toBe("/chats/21/messages/5");
    expect(from()).toBe(true);
    act(() => {
      navigate("chat", "21/screen/3");
      navigate("settings", "general");
    });
    expect(from()).toBe(true);
    act(() => {
      navigate("settings", null);
      navigate("chat", "21");
    });
    expect(from()).toBe(true);

    // The same page beside the chat list is a step of its own.
    const { length } = window.history;
    act(() => {
      result.current.leave();
    });
    expect(address()).toBe("/chats/21");
    expect(from()).toBe(false);
    expect(window.history.length).toBe(length + 1);
    await travel(() => {
      window.history.back();
    });
    expect(from()).toBe(true);
    act(() => {
      navigate("chat", "22");
    });
    expect(from()).toBe(false);

    // The chat list's preview opens the same item without Inbox.
    act(() => {
      result.current.open(item, "chats");
    });
    expect(page.current.chat).toBe("21");
    expect(from()).toBe(false);
  });
});

describe("chat details", () => {
  it("keeps the exact message through one step of workspace and browser history", async () => {
    const page = openAt("/chats/21/messages/5");
    const { result } = renderHook(() => ({
      workspace: useWorkspaceHistory(),
      details: useChatDetailsHistory(),
    }));
    act(() => {
      result.current.details.history.show();
      result.current.details.history.show();
    });
    expect(result.current.details.open).toBe(true);
    expect(address()).toBe("/chats/21/messages/5");
    expect(page.current.cursor).toBe(5n);
    await travel(result.current.workspace.back);
    expect(result.current.details.open).toBe(false);
    expect(result.current.workspace.back).toBeNull();
    await travel(() => {
      window.history.forward();
    });
    expect(result.current.details.open).toBe(true);
    await travel(() => {
      result.current.details.history.close();
      result.current.details.history.close();
    });
    expect(address()).toBe("/chats/21/messages/5");
    expect(result.current.details.open).toBe(false);
    expect(result.current.workspace.forward).not.toBeNull();
  });

  it("does not carry a room's details into another address or pairing", () => {
    const room = "a".repeat(32);
    window.history.replaceState(null, "", `/chats/shared/${room}`);
    const first = renderHook(useChatDetailsHistory);
    act(first.result.current.history.show);
    expect(first.result.current.open).toBe(true);
    const entry: unknown = window.history.state;
    expect(JSON.stringify(entry)).not.toContain(room);
    act(() => {
      window.history.replaceState(entry, "", "/chats/21");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });
    expect(first.result.current.open).toBe(false);
    first.unmount();
    window.history.replaceState(entry, "", `/chats/shared/${room}`);
    expect(renderHook(useChatDetailsHistory).result.current.open).toBe(false);
  });
});

describe("an open bot profile", () => {
  it("keeps the caller's message behind settings without reopening on a new pairing", () => {
    const bot = { id: 7, name: "Scout", sessionId: 21n };
    const page = openAt("/chats/21/messages/5");
    act(() => {
      navigate("settings", "bot-settings/7");
    });
    const first = renderHook(() => useProfileNavigation([bot], true));
    act(() => {
      first.result.current.show(7);
    });
    expect(first.result.current.active).toBe(bot);
    expect(address()).toBe("/settings/bot-settings/7");
    expect(page.current.cursor).toBe(5n);

    first.unmount();
    const next = renderHook(() =>
      useProfileNavigation([{ ...bot, name: "Maple" }], true),
    );
    expect(next.result.current.active).toBeNull();
  });
});

describe("the query of the address", () => {
  it.each([
    ["the page already open", "21"],
    ["another page", "21/screen/3"],
  ])("goes with opening %s", (_what, page) => {
    openAt("/chats/21?from=mail&chat=9#kept");
    act(() => {
      navigate("chat", page, "replace");
    });
    expect(window.location.href).toBe(
      `${window.location.origin}/chats/${page}#kept`,
    );
  });

  it("goes with leaving a new chat", () => {
    openAt("/chats/new?bots=7,3");
    act(() => {
      navigate("chat", "list");
    });
    expect(address()).toBe("/chats");
  });

  it.each([
    "/",
    "/chats",
    "/chats/inbox",
    "/chats/new-bot",
    "/chats/21/screen/3",
    "/settings/devices",
  ])("goes from %s as the app opens there", (path) => {
    window.history.replaceState(null, "", `${path}?from=mail&bots=7#kept`);
    renderHook(() => {
      useCleanAddress();
    });
    expect(window.location.href).toBe(`${window.location.origin}${path}#kept`);
  });

  it.each(["/authorize", "/oauth/callback", "/chatsworth"])(
    "stays at %s, which is no page of the app",
    (path) => {
      const link = `${window.location.origin}${path}?state=1&code=2`;
      window.history.replaceState(null, "", link);
      renderHook(() => {
        useCleanAddress();
      });
      navigate("chat", null, "replace");
      expect(window.location.href).toBe(link);
    },
  );

  it("leaves the entry and what others keep in it", () => {
    window.history.replaceState({ other: 1 }, "", "/chats/21?");
    const entries = window.history.length;
    navigate("chat", "21");
    expect(window.location.href).toBe(`${window.location.origin}/chats/21`);
    expect(window.history.state).toEqual({ other: 1 });
    expect(window.history.length).toBe(entries);
  });
});
