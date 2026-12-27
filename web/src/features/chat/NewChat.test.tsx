import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import type { Contact, PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { NewChat } from "./NewChat";
import { NEW_SESSION } from "./useNewChat";

const mine: Bot = { id: 1, name: "Scout", sessionId: 11n };
const atlas: Bot = { id: 2, name: "Atlas", sessionId: 12n };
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

function setup(
  bots: Bot[] = [mine],
  wide = true,
  to = bots.map(({ id }) => id),
) {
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
    roster: vi.fn(),
    social: vi.fn().mockResolvedValue(undefined),
  };
  const drafts = new Map<bigint, string>();
  const send = vi.fn();
  const choose = vi.fn();
  const profiles = {
    active: null,
    online: true,
    show: vi.fn(),
    close: vi.fn(),
  };
  const page = (contacts: Contact[]) => (
    <ProfileContext value={profiles}>
      <NewChat
        engine={engine}
        draft={{ to, sending: false, problem: null, send, choose: vi.fn() }}
        to={to}
        lead={bots.find(({ id }) => id === to[0])}
        drafts={drafts}
        ai={{ state: null, reload: vi.fn(), applyBot: vi.fn() }}
        models={{ get: vi.fn(), set: vi.fn() }}
        people={{ ...people, contacts }}
        navigation={null}
        autoFocus={false}
        wide={wide}
        onChoose={choose}
      />
    </ProfileContext>
  );
  const { rerender } = render(page(people.contacts));
  return {
    user,
    drafts,
    send,
    choose,
    social: people.social,
    refresh: (contacts: Contact[]) => {
      rerender(page(contacts));
    },
    click: (name: string | RegExp) =>
      user.click(screen.getByRole("button", { name })),
  };
}

function instructions(bot?: string) {
  return screen.getByRole("textbox", {
    name:
      bot === undefined
        ? "Private instructions"
        : `Private instructions for ${bot}`,
  });
}

describe("New chat with friends", () => {
  it.each([true, false])(
    "starts with a browsable audience and keeps filters scoped on wide=%s",
    async (wide) => {
      const { click, user, social } = setup([], wide);
      expect(screen.getByRole("searchbox")).toBeVisible();
      expect(
        screen.getByRole("button", { name: "Add Lea (@lea)" }),
      ).toBeVisible();
      expect(screen.queryByRole("textbox")).toBeNull();
      expect(
        screen.queryByRole("button", { name: "Back to draft" }),
      ).toBeNull();
      await click("Shared bots");
      expect(screen.queryByRole("list", { name: "Friends" })).toBeNull();
      await user.type(screen.getByRole("searchbox"), "owl{Enter}");
      expect(
        screen.getByRole("button", {
          name: "Remove Owl (bot of @kai) from recipients",
        }),
      ).toBeVisible();
      await click("Friends");
      expect(screen.queryByRole("list", { name: "Shared bots" })).toBeNull();
      await click("Add Lea (@lea)");
      await click("Start group chat");
      expect(social).toHaveBeenCalledExactlyOnceWith({
        op: "chat",
        members: [
          { user: "k", bot_id: 2 },
          { user: "l", bot_id: null },
        ],
        bot_id: null,
        title: "",
      });
    },
  );

  it("returns from sharing to the private draft without retaining consent or changing recipients", async () => {
    const { click, user, choose, social } = setup();
    await user.type(screen.getByRole("textbox"), "Private notes");
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(
      screen.getByRole("button", { name: "Open profile for Scout" }),
    ).toBeVisible();
    await click("Add people");
    expect(
      screen.queryByRole("button", { name: "Open profile for Scout" }),
    ).toBeNull();
    expect(screen.queryByDisplayValue("Private notes")).toBeNull();
    await click("Add Lea (@lea)");
    await click("Bring Scout to chat");
    await click("Continue");
    await click("Private instructions");
    await user.type(instructions(), "Do not mention plans");
    await click("Back to draft");
    expect(screen.getByRole("button", { name: "To Scout" })).toHaveFocus();
    expect(screen.getByRole("textbox")).toHaveValue("Private notes");
    await click("Add people");
    await click("Add Lea (@lea)");
    expect(screen.getByRole("button", { name: "Message" })).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    expect(choose).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("keeps private group edits local until Write message, including filtered keyboard choices", async () => {
    const { click, choose, user, send } = setup(
      [mine, { id: 2, name: "Atlas", sessionId: 12n }],
      true,
      [1],
    );
    await click("Add people");
    await click("My bots");
    const search = screen.getByRole("searchbox");
    await user.type(search, "atlas{ArrowDown}{Enter}");
    expect(
      screen.getByRole("button", { name: "Remove Atlas", pressed: true }),
    ).toBeVisible();
    expect(choose).not.toHaveBeenCalled();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "To Scout" })).toHaveFocus();
    await click("Add people");
    await click("Add Atlas");
    await click("Write message");
    expect(choose).toHaveBeenCalledExactlyOnceWith([1, 2]);
    expect(send).not.toHaveBeenCalled();
  });

  it("keeps the local draft private and asks as a bot only by explicit choice", async () => {
    const { user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Private planning notes");
    await click(/^To Scout/);
    expect(screen.queryByText(/@blocked/)).not.toBeInTheDocument();
    await click("Add Scout (bot of @kai)");
    expect(
      screen.getByRole("button", {
        name: "Remove Scout (bot of @kai) from recipients",
      }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await click("Bring Scout to chat");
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
    await click("Continue");
    expect(social).not.toHaveBeenCalled();
    await click("Private instructions");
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
    await click("Add people");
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
    await user.type(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
      "Plans",
    );
    await click("Continue");
    await click("Private instructions");
    await user.type(instructions(), "For Lea only");
    await click("Add Mina (@mina)");
    expect(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
    ).toHaveValue("Plans");
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    await click("Continue");
    await click("Private instructions");
    expect(instructions()).toHaveValue("");
    expect(
      screen.getByRole("group", { name: "Share Scout with @lea, @mina" }),
    ).toBeVisible();
    const review = screen.getByText(/private memory/);
    expect(review).toBeVisible();
    expect(review).toHaveTextContent(/not their bots/);
    expect(review).toHaveTextContent(/until you stop sharing in Friends/);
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
      title: "Plans",
      share: { users: ["l", "m"], rules: "" },
    });
  });

  it("discards private instructions when adding or removing my bots and still lets me message just the person", async () => {
    const { click, user, social } = setup([mine, atlas]);
    await click(/^To /);
    await click("Add Lea (@lea)");
    expect(
      screen.queryByRole("button", { name: /Bring .* to chat/ }),
    ).toBeNull();
    await click("Bring Scout");
    await click("Continue");
    await click("Private instructions");
    await user.type(instructions(), "For Scout only");
    await click("Bring Atlas");
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    await click("Continue");
    await click("Private instructions for Scout");
    expect(instructions("Scout")).toHaveValue("");
    await click("Private instructions for Atlas");
    expect(instructions("Atlas")).toHaveValue("");
    await user.type(instructions("Atlas"), "For Atlas only");
    await click("Remove Atlas from recipients");
    await click("Bring Atlas");
    await click("Continue");
    await click("Private instructions for Atlas");
    expect(instructions("Atlas")).toHaveValue("");
    await click("Remove Atlas");
    await click("Remove Scout");
    expect(screen.queryByRole("textbox")).toBeNull();
    await click("Message");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "l", bot_id: null }],
      bot_id: null,
      title: "",
    });
  });

  it("keeps explicit bots before and after adding friends and reviews missing access separately on a phone", async () => {
    const { click, user, refresh, social, drafts, send } = setup(
      [mine, atlas, { id: 3, name: "Home", sessionId: 13n }],
      false,
      [3],
    );
    const contacts = [
      kai,
      {
        ...lea,
        sharing: [{ bot_id: 2, allow_bots: true, rules: "Existing access" }],
      },
    ];
    refresh(contacts);
    await user.type(screen.getByRole("textbox"), "Private plans for Home");
    await click("Add people");
    await click("Add Scout");
    await click("Add Atlas");
    await click("Add Owl (bot of @kai)");
    await click("Add Lea (@lea)");
    await click("Add Scout (bot of @kai)");
    await click("Add Scout (bot of @lea)");
    await click("Add Owl (bot of @lea)");
    expect(screen.getByRole("status")).toHaveTextContent("3 people · 6 bots");
    expect(
      screen.queryByRole("button", { name: "Remove Home from recipients" }),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "Remove Kai (@kai) from recipients" }),
    ).toBeVisible();
    await click("Continue");
    expect(
      screen.getByRole("group", { name: "Share Scout with @lea" }),
    ).toBeVisible();
    expect(
      screen.getByRole("group", { name: "Share Atlas with @kai" }),
    ).toBeVisible();
    await click("Private instructions for Scout");
    await user.type(instructions("Scout"), "Work only");
    await click("Private instructions for Atlas");
    fireEvent.change(instructions("Atlas"), {
      target: { value: "봄".repeat(1366) },
    });
    expect(
      screen.getByRole("button", { name: "Share and start chat" }),
    ).toBeDisabled();
    await user.clear(instructions("Atlas"));
    await user.type(instructions("Atlas"), "No schedules");
    refresh(contacts.map((contact) => ({ ...contact })));
    expect(instructions("Scout")).toHaveValue("Work only");
    expect(social).not.toHaveBeenCalled();
    await click("Share and start chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "k", bot_id: null, bot_ids: [2, 1] },
        { user: "l", bot_id: null, bot_ids: [1, 2] },
      ],
      bot_id: null,
      bot_ids: [1, 2],
      title: "",
      shares: [
        { bot_id: 1, users: ["l"], rules: "Work only" },
        { bot_id: 2, users: ["k"], rules: "No schedules" },
      ],
    });
    expect(drafts.get(NEW_SESSION)).toBe("Private plans for Home");
    expect(send).not.toHaveBeenCalled();
  });

  it("rechecks bot permissions during review and sends no grant for a fully shared bot", async () => {
    const { click, user, social, refresh } = setup([mine, atlas]);
    await click("Add people");
    await click("Add Scout (bot of @kai)");
    await click("Add Owl (bot of @kai)");
    await click("Bring Atlas");
    await click("Bring Scout");
    await click("Continue");
    await click("Private instructions");
    await user.type(instructions(), "Only for Atlas");
    refresh([
      { ...kai, bots: kai.bots.map((bot) => ({ ...bot, allow_bots: true })) },
    ]);
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    await click("Continue");
    expect(
      screen.queryByRole("group", { name: /Share Scout with/ }),
    ).toBeNull();
    await click("Private instructions");
    expect(instructions()).toHaveValue("");
    await click("Share and start chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "k", bot_id: null, bot_ids: [1, 2] }],
      bot_id: null,
      bot_ids: [2, 1],
      title: "",
      shares: [{ bot_id: 2, users: ["k"], rules: "" }],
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
    await click("Add people");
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

  it("removes one bot without its person, or a person with all their bots, scoped by account", async () => {
    const { click, user, social } = setup();
    await click(/^To /);
    await click("Add Owl (bot of @kai)");
    await click("Add Scout (bot of @lea)");
    await click("Add Scout (bot of @kai)");
    await click("Remove Owl (bot of @kai)");
    expect(
      screen.getByRole("button", { name: "Remove Kai (@kai)", pressed: true }),
    ).toBeVisible();
    await click("Add Owl (bot of @kai)");
    await click("Remove Kai (@kai) from recipients");
    expect(screen.getByRole("status")).toHaveTextContent("2 people · 1 bot");
    expect(
      screen.queryByRole("textbox", { name: "Group name (optional)" }),
    ).toBeNull();
    await click("Add Kai (@kai)");
    await user.type(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
      "Weekend",
    );
    await click("Start group chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "l", bot_id: 1 },
        { user: "k", bot_id: null },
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
    await click("Continue");
    await click("Private instructions");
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
    await click("Remove Kai (@kai) from recipients");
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
    await click("Continue");
    await click("Private instructions");
    await user.type(instructions(), "For Lea only");
    refresh([
      { ...kai, sharing: [] },
      { ...lea, sharing: kai.sharing },
    ]);
    expect(
      screen.queryByRole("button", { name: "Share and start chat" }),
    ).toBeNull();
    await click("Continue");
    await click("Private instructions");
    expect(instructions()).toHaveValue("");
    expect(
      screen.getByRole("group", { name: "Share Scout with @kai" }),
    ).toBeVisible();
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
    const picker = within(screen.getByRole("group", { name: "Recipients" }));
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
    expect(
      picker.queryByRole("textbox", { name: "Message" }),
    ).not.toBeInTheDocument();
    expect(
      picker.getByRole("button", { name: "Remove Kai (@kai) from recipients" }),
    ).toBeVisible();
    expect(
      picker.getByRole("button", {
        name: "Remove Owl (bot of @lea) from recipients",
      }),
    ).toBeVisible();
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
    await click("To Scout");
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
      screen.getByRole("button", { name: "Remove Scout from recipients" }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Message" }),
    ).not.toBeInTheDocument();
    await click("Write message");
    expect(screen.getByRole("textbox")).toHaveValue("Only for my bot");
    expect(send).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("caps a group at eight people but still allows adding bots from a selected person", async () => {
    const { user, click, refresh, social } = setup([]);
    const contacts = Array.from({ length: 8 }, (_, index) => {
      const id = `member${String(index)}`;
      return { ...kai, id, username: index === 7 ? "member" : id };
    });
    refresh(contacts);
    const search = screen.getByRole("searchbox");
    for (let i = 0; i < 7; i++) {
      await user.type(search, `@member${String(i)}{Enter}`);
    }
    expect(
      screen.getByRole("button", { name: "Add Kai (@member)" }),
    ).toBeDisabled();
    await user.type(search, "@member{Enter}");
    await user.clear(search);
    await click("Add Owl (bot of @member0)");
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

  it("counts eight bots across owners independently of people and frees a slot when a bot leaves", async () => {
    const { click, refresh, social } = setup([mine]);
    refresh(
      Array.from({ length: 5 }, (_, index) => {
        const id = `member${String(index)}`;
        return { ...kai, id, username: id };
      }),
    );
    await click("Add people");
    for (let i = 0; i < 4; i++) {
      await click(`Add Scout (bot of @member${String(i)})`);
      await click(`Add Owl (bot of @member${String(i)})`);
    }
    expect(screen.getByRole("button", { name: "Bring Scout" })).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Add Scout (bot of @member4)" }),
    ).toBeDisabled();
    await click("Add Kai (@member4)");
    expect(screen.getByRole("status")).toHaveTextContent(
      "6 people · 8 bots (max)",
    );
    await click("Remove Owl (bot of @member0)");
    await click("Bring Scout");
    await click("Start group chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [
        { user: "member0", bot_id: 1 },
        { user: "member1", bot_id: null, bot_ids: [1, 2] },
        { user: "member2", bot_id: null, bot_ids: [1, 2] },
        { user: "member3", bot_id: null, bot_ids: [1, 2] },
        { user: "member4", bot_id: null },
      ],
      bot_id: 1,
      title: "",
    });
  });
});
