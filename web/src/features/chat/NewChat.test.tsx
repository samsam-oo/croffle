import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { pickOption } from "../../test/select";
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

function setup(bots: Bot[] = [mine]) {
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
      wide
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

describe("New chat with friends", () => {
  it("keeps the local draft private and asks as a bot only by explicit choice", async () => {
    const { user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Private planning notes");
    await click(/^To Scout/);
    expect(screen.queryByText(/@blocked/)).not.toBeInTheDocument();
    await click(/^Scout Bot · @kai/);
    expect(screen.getByRole("list")).toHaveTextContent("@kai — bot Scout");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await pickOption(user, screen.getByRole("combobox"), "Scout");
    expect(screen.getByText(/private brief/)).toBeVisible();
    await click("Start chat");
    expect(social).toHaveBeenCalledExactlyOnceWith({
      op: "chat",
      members: [{ user: "k", bot_id: 1 }],
      bot_id: 1,
      title: "",
    });
    expect(send).not.toHaveBeenCalled();
    expect(drafts.get(NEW_SESSION)).toBe("Private planning notes");
  });

  it("starts a human chat by handle even when I have no bots", async () => {
    const { user, click, social } = setup([]);
    await click(/^To /);
    await user.type(screen.getByRole("searchbox"), "@lea{Enter}");
    await click("Start chat");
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
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    await user.type(screen.getByRole("textbox"), "Weekend");
    await click("Start chat");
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
    const { user, click, refresh } = setup();
    await click(/^To /);
    await click(/^Scout Bot · @kai/);
    await pickOption(user, screen.getByRole("combobox"), "Scout");
    refresh([{ ...kai, sharing: [] }]);
    expect(screen.getByRole("button", { name: "Start chat" })).toBeDisabled();
    refresh([{ ...kai, bots: [] }, lea]);
    expect(screen.queryByRole("button", { name: "Start chat" })).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("no longer available");
  });
});
