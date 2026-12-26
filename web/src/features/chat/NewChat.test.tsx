import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import type { Contact, PeopleApi } from "../people/types";
import { NewChat } from "./NewChat";
import { NEW_SESSION } from "./useNewChat";

const mine: Bot = { id: 1, name: "Scout", sessionId: 11n };
const kai: Contact = {
  id: "k",
  name: "Kai",
  username: "kai",
  avatar: "",
  status: "",
  relation: "friend",
  bots: [
    { id: 1, name: "Scout", allow_bots: true },
    { id: 2, name: "Owl", allow_bots: false },
  ],
  sharing: [{ bot_id: 1, allow_bots: false, rules: "Only answer about work" }],
};
const lea: Contact = {
  ...kai,
  id: "l",
  name: "Lea",
  username: "lea",
  sharing: [],
};

function setup(bots: Bot[] = [mine], wide = true) {
  const user = userEvent.setup();
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "",
    bots,
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(),
    decide: vi.fn(),
    cancel: vi.fn(),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
  const people: PeopleApi = {
    accounts: {
      me: {
        id: "me",
        name: "Sam",
        username: "sam",
        avatar: "",
        status: "",
        role: "member",
        suspended: false,
      },
      members: [],
      can_invite: false,
    },
    contacts: [
      kai,
      lea,
      { ...lea, id: "b", username: "blocked", relation: "blocked" },
    ],
    busy: false,
    account: vi.fn(),
    social: vi.fn().mockResolvedValue(undefined),
  };
  const drafts = new Map<bigint, string>();
  const send = vi.fn();
  const to = bots.map(({ id }) => id);
  const page = (contacts: Contact[]) => (
    <NewChat
      engine={engine}
      draft={{ to, sending: false, problem: null, send, choose: vi.fn() }}
      to={to}
      lead={bots[0]}
      drafts={drafts}
      ai={{ state: null, reload: vi.fn(), applyBot: vi.fn() }}
      models={{ get: vi.fn(), set: vi.fn() }}
      people={{ ...people, contacts }}
      navigation={null}
      autoFocus={false}
      wide={wide}
      onChoose={vi.fn()}
    />
  );
  const { rerender } = render(page(people.contacts));
  return {
    user,
    drafts,
    send,
    social: people.social,
    refresh: (contacts: Contact[]) => {
      rerender(page(contacts));
    },
    click: (name: string | RegExp) =>
      user.click(screen.getByRole("button", { name })),
  };
}

function instructions() {
  return screen.getByRole("textbox", { name: "Private instructions" });
}

describe("New chat with friends", () => {
  it("keeps the local draft private and asks as a bot only by explicit choice", async () => {
    const { user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Private planning notes");
    await click(/^To Scout/);
    expect(screen.queryByText(/@blocked/)).not.toBeInTheDocument();
    await click("Add Scout (bot of @kai)");
    expect(
      screen.getByText(/You and @kai can see every message/),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await click("Bring Scout to chat");
    expect(screen.getByText(/private brief/)).toBeVisible();
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "k", bot_id: 1 }],
      bot_id: 1,
      title: "",
    });
    expect(send).not.toHaveBeenCalled();
    expect(drafts.get(NEW_SESSION)).toBe("Private planning notes");
  });

  it("shares the suggested bot only on confirmation and never sends the private draft", async () => {
    const { user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Only for Scout");
    await click("To Scout");
    await click("Add Lea (@lea)");
    expect(screen.getByRole("button", { name: "Message" })).toBeEnabled();
    expect(screen.queryByRole("textbox")).toBeNull();
    await click("Bring Scout to chat");
    expect(screen.queryByRole("button", { name: "Message" })).toBeNull();
    expect(instructions()).toHaveValue("");
    const limit = "봄".repeat(1365) + "a"; // 4,096 UTF-8 bytes
    fireEvent.change(instructions(), { target: { value: limit + "b" } });
    const share = screen.getByRole("button", { name: "Share and start chat" });
    expect(share).toBeDisabled();
    fireEvent.change(instructions(), { target: { value: limit } });
    expect(share).toBeEnabled();
    await user.clear(instructions());
    await user.type(instructions(), "Answer about work");
    expect(social).not.toHaveBeenCalled();
    await user.click(share);
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: 1,
      title: "",
      share: { users: ["l"], rules: "Answer about work" },
    });
    expect(send).not.toHaveBeenCalled();
    expect(drafts.get(NEW_SESSION)).toBe("Only for Scout");
  });

  it("keeps friends when picking my bot and asks only for the grants still missing", async () => {
    const { user, click, refresh, social } = setup();
    refresh([kai, lea, { ...lea, id: "m", username: "mina", name: "Mina" }]);
    await click("Remove Scout from recipients");
    await click("Add Kai (@kai)");
    await user.click(
      within(screen.getByRole("list", { name: "My bots" })).getByRole(
        "button",
        { name: "Bring Scout" },
      ),
    );
    expect(screen.getByRole("button", { name: "Message" })).toBeEnabled();
    await click("Add Lea (@lea)");
    await user.type(instructions(), "For Lea only");
    await click("Add Mina (@mina)");
    expect(instructions()).toHaveValue("");
    const disclosure = screen.getByText(/Friends/, { selector: "p" });
    expect(disclosure).toHaveTextContent("@lea");
    expect(disclosure).toHaveTextContent("@mina");
    expect(disclosure).not.toHaveTextContent("@kai");
    expect(disclosure).toHaveTextContent(/memory/i);
    expect(
      screen.queryByRole("button", { name: "Start group chat" }),
    ).toBeNull();
    expect(social).not.toHaveBeenCalled();
    await click("Share and start chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "k", bot_id: null },
        { user: "l", bot_id: null },
        { user: "m", bot_id: null },
      ],
      bot_id: 1,
      title: "",
      share: { users: ["l", "m"], rules: "" },
    });
  });

  it("discards private instructions when switching or removing my bot and still lets me message just the person", async () => {
    const { click, user, social } = setup([
      mine,
      { id: 2, name: "Atlas", sessionId: 12n },
    ]);
    await click(/^To /);
    await click("Add Lea (@lea)");
    expect(
      screen.queryByRole("button", { name: /Bring .* to chat/ }),
    ).toBeNull();
    await click("Bring Scout");
    await user.type(instructions(), "For Scout only");
    await click("Bring Atlas");
    expect(instructions()).toHaveValue("");
    expect(
      screen.queryByRole("button", { name: "Remove Scout from recipients" }),
    ).toBeNull();
    await user.type(instructions(), "For Atlas only");
    await click("Remove Atlas from recipients");
    await click("Bring Atlas");
    expect(instructions()).toHaveValue("");
    await click("Remove Atlas");
    expect(screen.queryByRole("textbox")).toBeNull();
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: null,
      title: "",
    });
  });

  it("waits for composition to finish and picks the person over matching private and shared bots", async () => {
    const { user, click, refresh, social, send } = setup([
      { ...mine, name: "봄" },
    ]);
    refresh([
      { ...kai, bots: [{ id: 1, name: "봄", allow_bots: true }] },
      { ...lea, name: "봄" },
    ]);
    const search = screen.getByRole("searchbox");
    await user.click(search);
    fireEvent.compositionStart(search);
    fireEvent.change(search, { target: { value: "봄" } });
    fireEvent.keyDown(search, { key: "Enter", isComposing: true });
    fireEvent.compositionEnd(search);
    expect(search).toHaveValue("봄");
    expect(screen.getByRole("button", { name: "Add 봄 (@lea)" })).toBeVisible();
    await user.keyboard("{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: null,
      title: "",
    });
  });

  it("filters by handle prefix and prefers an exact friend even when I have no bots", async () => {
    const { user, click, refresh, social } = setup([]);
    refresh([
      { ...kai, username: "leandro" },
      { ...lea, id: "c", username: "cleo" },
      lea,
    ]);
    await click(/^To /);
    const search = screen.getByRole("searchbox");
    await user.type(search, "@le");
    expect(
      screen.getByRole("button", { name: "Add Kai (@leandro)" }),
    ).toBeVisible();
    expect(screen.queryByText(/@cleo/)).not.toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Shared bots" })).toBeNull();
    await user.keyboard("a{Enter}");
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: null,
      title: "",
    });
  });

  it("scopes identical bot IDs by account and requires sharing with the whole group", async () => {
    const { click, user, social } = setup();
    await click(/^To /);
    await click("Add Owl (bot of @kai)");
    await click("Add Scout (bot of @lea)");
    await click("Switch to Scout (bot of @kai)");
    await click("Chat options");
    await user.type(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
      "Weekend",
    );
    await click("Start group chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "k", bot_id: 1 },
        { user: "l", bot_id: 1 },
      ],
      bot_id: null,
      title: "Weekend",
    });
  });

  it("does not silently redirect a revoked selection to the human or another bot", async () => {
    const { click, refresh, social } = setup();
    await click(/^To /);
    await click("Add Scout (bot of @kai)");
    await click("Bring Scout to chat");
    expect(screen.getByRole("button", { name: "Message" })).toBeEnabled();
    refresh([{ ...kai, sharing: [] }]);
    expect(screen.queryByRole("button", { name: "Message" })).toBeNull();
    expect(
      screen.getByRole("button", { name: "Share and start chat" }),
    ).toBeVisible();
    expect(instructions()).toHaveValue("");
    expect(social).not.toHaveBeenCalled();
    refresh([{ ...kai, bots: [] }, lea]);
    expect(screen.queryByRole("button", { name: "Message" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("no longer available");
    await click("Add Lea (@lea)");
    expect(
      screen.queryByRole("button", { name: "Start group chat" }),
    ).toBeNull();
    await click("Remove Unavailable from recipients");
    await click("Remove Scout from recipients");
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: null,
      title: "",
    });
  });

  it("rechecks the audience when grants change while private instructions are being written", async () => {
    const { click, refresh, social, user } = setup();
    await click("To Scout");
    await click("Add Kai (@kai)");
    await click("Add Lea (@lea)");
    await click("Bring Scout");
    await user.type(instructions(), "For Lea only");
    refresh([
      { ...kai, sharing: [] },
      { ...lea, sharing: kai.sharing },
    ]);
    expect(instructions()).toHaveValue("");
    const disclosure = screen.getByText(/Friends/, { selector: "p" });
    expect(disclosure).toHaveTextContent("@kai");
    expect(disclosure).not.toHaveTextContent("@lea");
    expect(social).not.toHaveBeenCalled();
    await click("Share and start chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "k", bot_id: null },
        { user: "l", bot_id: null },
      ],
      bot_id: 1,
      title: "",
      share: { users: ["k"], rules: "" },
    });
  });

  it("keeps my explicitly chosen bot when adding another friend with access on the phone", async () => {
    const { click, user, social, refresh } = setup([mine], false);
    refresh([kai, { ...lea, name: "리아", sharing: kai.sharing }]);
    await click("To Scout");
    const picker = within(screen.getByRole("dialog", { name: "Recipients" }));
    await click("Add Kai (@kai)");
    await click("Bring Scout");
    const search = picker.getByRole("searchbox");
    await user.type(search, "리아");
    expect(
      picker.getByRole("button", { name: "Add 리아 (@lea)" }),
    ).toBeVisible();
    expect(picker.queryByRole("list", { name: "Shared bots" })).toBeNull();
    await user.clear(search);
    await user.type(search, "@lea owl");
    expect(picker.queryByRole("button", { name: /Owl .*@kai/ })).toBeNull();
    await user.keyboard("{Enter}");
    expect(picker.queryByRole("textbox")).not.toBeInTheDocument();
    expect(picker.getByText(/You and @kai, @lea/)).toBeVisible();
    await user.click(picker.getByRole("button", { name: "Start group chat" }));
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "k", bot_id: null },
        { user: "l", bot_id: 2 },
      ],
      bot_id: 1,
      title: "",
    });
  });

  it("removes chips by keyboard without falling back to the private draft", async () => {
    const { user, click, send, social } = setup();
    await user.type(screen.getByRole("textbox"), "Only for my bot");
    const search = screen.getByRole("searchbox", {
      name: "Search friends and bots",
    });
    await user.type(search, "@kai{Enter}@lea{Enter}");
    expect(
      screen.getByRole("button", { name: "Start group chat" }),
    ).toBeEnabled();
    await user.keyboard("{Backspace}");
    expect(screen.getByRole("button", { name: "Message" })).toBeEnabled();
    await click("Bring Scout");
    await click("Remove Kai (@kai) from recipients");
    expect(search).toHaveFocus();
    expect(
      screen.queryByRole("button", { name: "Remove Scout from recipients" }),
    ).toBeNull();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Message" }),
    ).not.toBeInTheDocument();
    await user.click(
      within(screen.getByRole("list", { name: "My bots" })).getByRole(
        "button",
        { name: "Scout" },
      ),
    );
    expect(screen.getByRole("textbox")).toHaveValue("Only for my bot");
    expect(send).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("caps a group at eight people but still allows changing one member's bot", async () => {
    const { user, click, refresh, social } = setup([]);
    const contacts = Array.from({ length: 8 }, (_, index) => {
      const id = `member${String(index)}`;
      return { ...kai, id, username: index === 7 ? "member" : id };
    });
    refresh(contacts);
    await click(/^To /);
    const search = screen.getByRole("searchbox");
    for (let i = 0; i < 7; i++) {
      await user.type(search, `@member${String(i)}{Enter}`);
    }
    expect(
      screen.getByRole("button", { name: "Add Kai (@member)" }),
    ).toBeDisabled();
    await user.type(search, "@member{Enter}");
    await user.clear(search);
    await click("Switch to Owl (bot of @member0)");
    await click("Start group chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: contacts
        .slice(0, 7)
        .map(({ id }, i) => ({ user: id, bot_id: i === 0 ? 2 : null })),
      bot_id: null,
      title: "",
    });
  });
});
