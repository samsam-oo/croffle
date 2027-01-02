import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { BotPictures } from "../bots/BotPictures";
import { searchRecipients } from "../chat/recipientSearch";
import { friendRecipients } from "../chat/recipients";
import type { Engine } from "../connection";
import { AccountForm } from "./AccountForms";
import { accountLink } from "../../test/links";
import { accounts, contacts, load, roster } from "./api";
import { ExpandPicker } from "./ExpandPicker";
import { PeoplePane, PrivateRequests, usePeople } from "./People";
import type { Contact, Local, PeopleApi, User } from "./types";

const me: User = {
  id: "a".repeat(32),
  username: "mina",
  name: "Mina",
  role: "member",
  status: "",
  avatar: "",
  suspended: false,
};
const friend: Contact = {
  id: "b".repeat(32),
  username: "river@chat.example.com",
  name: "River",
  status: "",
  avatar: "",
  relation: "friend",
  bots: [{ id: 1, name: "Scout" }],
  sharing: [],
};
const link = `https://chat.example.com/chats/people#friend=${friend.username}`;

const bot = { id: 1, name: "Echo", sessionId: 1n };

function Friends({ chat = false }: { readonly chat?: boolean }) {
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 1n,
    key: "fake-device-key",
    bots: [],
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
  const people = usePeople(engine, chat ? "1" : "people", null, true);
  return chat ? (
    <section aria-label="Bot chat">
      <PrivateRequests people={people} bot={bot} />
    </section>
  ) : (
    <PeoplePane engine={engine} people={people} navigation={null} />
  );
}

function openFriends({
  hash = "",
  enabled = true,
  directory = [],
  token,
}: {
  hash?: string;
  enabled?: boolean;
  directory?: Contact[];
  token?: string;
} = {}) {
  const user = userEvent.setup();
  const writes: unknown[] = [];
  vi.stubGlobal("fetch", (path: string, init: RequestInit) => {
    if (typeof init.body === "string") {
      const action: unknown = JSON.parse(init.body);
      writes.push([path, action]);
      return Promise.resolve(
        Response.json(
          path === "/api/accounts" ? { token, link: accountLink() } : {},
        ),
      );
    }
    switch (path) {
      case "/api/accounts":
        return Promise.resolve(
          Response.json({ me, members: [], can_invite: false }),
        );
      case "/api/people":
        return Promise.resolve(
          Response.json({ profile: me, rooms: [], pending: [] }),
        );
      case "/api/social":
        return Promise.resolve(Response.json({ contacts: directory }));
      case "/api/federation":
        return Promise.resolve(
          Response.json({
            enabled,
            domain: "api.example.com",
            blocked: [],
            allowed: [],
          }),
        );
      default:
        return Promise.reject(new Error("Unexpected request"));
    }
  });
  window.history.replaceState(null, "", `/chats/people${hash}`);
  const { rerender } = render(<Friends />);
  const openBotChat = () => {
    rerender(<Friends chat />);
  };
  return { user, writes, openBotChat };
}

describe("Friend addresses", () => {
  it("opens a friend link on the paired app without sending until confirmed", async () => {
    const { user, writes } = openFriends({ hash: new URL(link).hash });
    expect(
      await screen.findByRole("textbox", { name: "Username" }),
    ).toHaveValue(friend.username);
    expect(window.location.hash).toBe("");
    expect(writes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Send request" }));
    expect(writes).toEqual([
      ["/api/social", { op: "request", username: friend.username }],
    ]);
    expect(
      await screen.findByText(`Request queued for ${friend.username}`),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Add friend" })).toBeVisible();
    expect(screen.queryByRole("button", { name: /Sent requests/u })).toBeNull();
  });

  it("rejects confusing domains, pairing links and mismatched links without truncating a valid paste", async () => {
    const { user, writes } = openFriends();
    await user.click(await screen.findByRole("button", { name: "Add friend" }));
    const field = screen.getByRole("textbox", { name: "Username" });
    const send = screen.getByRole("button", { name: "Send request" });
    for (const value of [
      `@${friend.username}`,
      "river@https://chat.example.com",
      "river@chat.example.com/path",
      "river@127.0.0.1",
      "river@chat.example.com:8443",
      "river@chat.local",
      "river@bad..example.com",
      "https://chat.example.com/#pair=<PAIRING_TOKEN>",
      link.replace("https://chat.", "https://other."),
    ]) {
      fireEvent.change(field, { target: { value } });
      expect(send).toBeDisabled();
    }
    fireEvent.change(field, { target: { value: link } });
    expect(field).toHaveValue(friend.username);
    expect(send).toBeEnabled();
    expect(writes).toEqual([]);
    fireEvent.change(field, {
      target: { value: "  River@CHAT.example.com  " },
    });
    await user.click(send);
    expect(writes).toEqual([
      ["/api/social", { op: "request", username: friend.username }],
    ]);
  });

  it("shares the saved address from a separate QR dialog without leaking edits or pairing links", async () => {
    const { user, writes } = openFriends();
    expect(await screen.findByText("mina@api.example.com")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Edit profile" }));
    await user.type(screen.getByRole("textbox", { name: "Username" }), "_new");
    expect(screen.queryByRole("img", { name: /Friend link/u })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Back to Friends" }));
    const trigger = screen.getByRole("button", { name: "My QR code" });
    await user.click(trigger);
    const panel = within(screen.getByRole("dialog", { name: "My QR code" }));
    expect(panel.getByText("Mina")).toBeVisible();
    expect(panel.getByText("mina@api.example.com")).toBeVisible();
    expect(panel.getByRole("img")).toHaveAccessibleName(
      "Friend link for mina@api.example.com",
    );
    await user.click(panel.getByRole("button", { name: "Copy address" }));
    expect(await navigator.clipboard.readText()).toBe("mina@api.example.com");
    await user.click(panel.getByRole("button", { name: "Copy friend link" }));
    expect(await navigator.clipboard.readText()).toBe(
      "https://api.example.com/chats/people#friend=mina@api.example.com",
    );
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
      new Error("refused"),
    );
    await user.click(panel.getByRole("button", { name: "Copy address" }));
    expect(await panel.findByRole("textbox")).toHaveValue(
      "mina@api.example.com",
    );
    expect(screen.getByRole("alert")).toHaveTextContent(/copy failed/iu);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(writes).toEqual([]);
  });

  it("keeps local handles and does not advertise an inactive server", async () => {
    const { user } = openFriends({ enabled: false });
    const edit = await screen.findByRole("button", { name: "Edit profile" });
    expect(edit).toHaveTextContent("@mina");
    expect(screen.queryByRole("button", { name: "My QR code" })).toBeNull();
    await user.click(edit);
    expect(screen.getByRole("textbox", { name: "Username" })).toHaveValue(
      "mina",
    );
    expect(
      screen.queryByRole("button", { name: "Copy friend link" }),
    ).toBeNull();
  });

  it("offers no room of invitation codes and dismisses the dialog without sending", async () => {
    const { user, writes } = openFriends();
    const add = await screen.findByRole("button", { name: "Add friend" });
    await user.click(add);
    const dialog = within(screen.getByRole("dialog", { name: "Add friend" }));
    expect(screen.queryByRole("button", { name: /room/iu })).toBeNull();
    await user.type(dialog.getByRole("textbox", { name: "Username" }), "river");
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Discard" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(writes).toEqual([]);
    await user.click(add);
    expect(screen.getByRole("textbox", { name: "Username" })).toHaveValue("");
  });

  it("identifies a remote request and accepts by its pinned ID", async () => {
    const { user, writes } = openFriends({
      directory: [{ ...friend, relation: "incoming", bots: [] }],
    });
    const request = await screen.findByRole("group", {
      name: `Request from ${friend.username}`,
    });
    const row = screen.getByRole("button", { name: /^River/u });
    expect(within(row).getByText(friend.username)).toBeVisible();
    await user.click(within(request).getByRole("button", { name: "Accept" }));
    expect(writes).toEqual([
      ["/api/social", { op: "accept", user: friend.id }],
    ]);
  });

  it("adds nothing to a bot’s own chat for a friend who shares bots both ways", async () => {
    const { openBotChat } = openFriends({
      directory: [{ ...friend, sharing: [{ bot_id: bot.id }] }],
    });
    await screen.findByRole("button", { name: /^River/u });
    openBotChat();
    const chat = screen.getByRole("region", { name: "Bot chat" });
    expect(within(chat).queryByRole("button")).toBeNull();
    expect(chat).toHaveTextContent(/^$/u);
  });

  it("answers a request from the menu of its row", async () => {
    const { user, writes } = openFriends({
      directory: [{ ...friend, relation: "incoming", bots: [] }],
    });
    await user.pointer({
      keys: "[MouseRight]",
      target: await screen.findByRole("button", { name: /^River/u }),
    });
    await user.click(screen.getByRole("menuitem", { name: "Decline" }));
    expect(writes).toEqual([
      ["/api/social", { op: "reject", user: friend.id }],
    ]);
  });

  it("asks before the menu of a friend removes them", async () => {
    const { user, writes } = openFriends({ directory: [friend] });
    const row = await screen.findByRole("button", { name: /^River/u });
    const remove = async () => {
      row.focus();
      await user.keyboard("{Shift>}{F10}{/Shift}");
      await user.click(screen.getByRole("menuitem", { name: "Remove friend" }));
    };
    await remove();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(writes).toEqual([]);
    expect(row).toHaveFocus();

    await remove();
    await user.click(screen.getByRole("button", { name: "Remove friend" }));
    expect(writes).toEqual([
      ["/api/social", { op: "remove", user: friend.id }],
    ]);
  });

  it("matches a remote shared bot by its exact owner, not a local namesake", () => {
    const local = { ...friend, username: "river", id: "c".repeat(32) };
    const all = friendRecipients([local, friend]);
    const search = (query: string) =>
      searchRecipients(query, all, [], new Map());
    expect(
      search(friend.username).people.map(({ friend }) => friend.id),
    ).toEqual([friend.id]);
    expect(
      search(`${friend.username} Scout`).received.map(
        ({ friend }) => friend.id,
      ),
    ).toEqual([friend.id]);
    expect(
      search("@river Scout").received.map(({ friend }) => friend.id),
    ).toEqual([local.id]);
  });
});

describe("Pair another device", () => {
  const token = "ab".repeat(32);
  const code = { name: "Device pairing QR code" };

  it("shows a private QR and copyable link for this engine, then clears both on Done", async () => {
    const { user, writes } = openFriends({ token });
    await user.click(
      await screen.findByRole("button", { name: "Edit profile" }),
    );
    expect(screen.queryByRole("img", code)).toBeNull();
    const opener = screen.getByRole("button", { name: "Pair another device" });
    await user.click(opener);
    expect(writes).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Create link" }));

    const qr = await screen.findByRole("img", code);
    expect(qr).toBeVisible();
    expect(qr.getAttribute("src")).toMatch(/^data:image\/svg\+xml,/u);
    const field = screen.getByRole("textbox", { name: "Pairing link" });
    const url = `${window.location.origin}/#pair=${token}`;
    expect(field).toHaveValue(url);
    expect(field).toHaveAttribute("readonly");
    await user.click(screen.getByRole("button", { name: "Copy link" }));
    expect(await navigator.clipboard.readText()).toBe(url);
    expect(window.location.href).not.toContain(token);
    expect(
      JSON.stringify([window.history.state, localStorage, sessionStorage]),
    ).not.toContain(token);
    expect(writes).toEqual([
      ["/api/accounts", { op: "pair", expiry: "5m", reusable: false }],
    ]);

    await user.click(screen.getByRole("button", { name: "Done" }));
    expect(qr).not.toBeInTheDocument();
    expect(field).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });

  it("removes the QR and manual link together after five minutes", async () => {
    const { user } = openFriends({ token, enabled: false });
    await user.click(
      await screen.findByRole("button", { name: "Edit profile" }),
    );
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await act(async () => {
        fireEvent.click(
          screen.getByRole("button", { name: "Pair another device" }),
        );
        await vi.advanceTimersByTimeAsync(0);
      });
      await act(async () => {
        fireEvent.click(screen.getByRole("button", { name: "Create link" }));
        await vi.advanceTimersByTimeAsync(0);
      });
      await act(() => vi.advanceTimersByTimeAsync(5 * 60_000 - 1));
      expect(screen.getByRole("img", code)).toBeVisible();
      await act(() => vi.advanceTimersByTimeAsync(1));
      expect(screen.getByText("Link expired.")).toBeVisible();
      expect(screen.queryByRole("img", code)).toBeNull();
      expect(
        screen.queryByRole("textbox", { name: "Pairing link" }),
      ).toBeNull();
      expect(screen.queryByRole("button", { name: "Copy link" })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("does not display a malformed pairing credential", async () => {
    const { user } = openFriends({ token: `${token}&other=1` });
    await user.click(
      await screen.findByRole("button", { name: "Edit profile" }),
    );
    await user.click(
      screen.getByRole("button", { name: "Pair another device" }),
    );
    await user.click(screen.getByRole("button", { name: "Create link" }));
    expect(await screen.findByRole("alert")).toBeVisible();
    expect(screen.queryByRole("img", code)).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Pairing link" })).toBeNull();
  });
});

describe("Friends snapshots", () => {
  function directory(): PeopleApi {
    return {
      accounts: { me, members: [], can_invite: false },
      contacts: [friend],
      busy: false,
      account: vi.fn().mockResolvedValue({}),
      roster: vi.fn(),
      social: vi.fn(),
    };
  }

  it("updates an untouched photo without losing a status draft or overwriting an explicit removal", async () => {
    const user = userEvent.setup();
    const api = directory();
    const form = (avatar: string) => (
      <AccountForm
        api={{ ...api, accounts: { ...api.accounts, me: { ...me, avatar } } }}
        domain={null}
        onPair={vi.fn()}
        done={vi.fn()}
      />
    );
    const { rerender } = render(form(""));
    const status = screen.getByRole("textbox", { name: "Status" });
    await user.type(status, "Busy");
    const photo = "data:image/png;base64,AQID";
    rerender(form(photo));
    expect(screen.getByAltText("")).toHaveAttribute("src", photo);
    expect(status).toHaveValue("Busy");
    await user.click(screen.getByRole("button", { name: "Save profile" }));
    expect(api.account).toHaveBeenCalledWith(
      expect.objectContaining({ status: "Busy", avatar: photo }),
    );

    await user.click(screen.getByRole("button", { name: "Remove photo" }));
    rerender(form("data:image/png;base64,BAUG"));
    expect(screen.queryByAltText("")).toBeNull();
    expect(
      screen.getByRole("button", { name: "Reload profile" }),
    ).toBeEnabled();
  });

  it("keeps an expansion selection while updating a contact photo and never uses my photo for their matching bot ID", async () => {
    const user = userEvent.setup();
    const api = directory();
    const [scout] = friend.bots;
    if (!scout) throw new Error("Missing shared bot");
    const shared = [scout, { ...scout, id: 2, name: "Owl" }];
    const bots = [{ id: scout.id, name: scout.name, sessionId: 1n }];
    const local: Local = {
      local: true,
      me: me.id,
      revision: 0,
      bot_id: null,
      room: {
        id: "d".repeat(32),
        host: me.id,
        status: "active",
        direct: true,
        title: "",
        members: [
          { id: me.id, name: me.name, bot: null, allow_bots: false },
          { id: friend.id, name: friend.name, bot: "Owl", allow_bots: false },
        ],
        messages: [],
      },
    };
    api.roster = vi.fn().mockResolvedValue([
      { user: me.id, bot_ids: [] },
      { user: friend.id, bot_ids: [2] },
    ]);
    vi.stubGlobal("fetch", () =>
      Promise.resolve(Response.json({ photo: "/9j/AAAA", look: "" })),
    );
    const picker = (avatar: string) => (
      <BotPictures
        engine={{ key: "device", status: "online", events: [], bots }}
      >
        <ExpandPicker
          local={local}
          bots={bots}
          api={{
            ...api,
            contacts: [{ ...friend, avatar, bots: shared }],
          }}
          blocked={false}
          onExpanded={vi.fn()}
        />
      </BotPictures>
    );
    const { rerender } = render(picker(""));
    await user.click(
      screen.getByRole("button", { name: "Add people or bots" }),
    );
    const owner = await screen.findByRole("checkbox", { name: /River ·/u });
    await user.click(owner);
    const mine = screen.getByRole("checkbox", { name: "Scout · You" });
    expect(await within(mine).findByAltText("")).toHaveAttribute(
      "src",
      "data:image/jpeg;base64,/9j/AAAA",
    );
    const theirs = screen.getByRole("checkbox", {
      name: `Scout · ${friend.username}`,
    });
    expect(within(theirs).getByAltText("")).toHaveAttribute(
      "src",
      expect.stringMatching(/^data:image\/svg/u),
    );
    const avatar = "data:image/png;base64,AQID";
    rerender(picker(avatar));
    expect(within(owner).getByAltText("")).toHaveAttribute("src", avatar);
    expect(owner).toBeChecked();
    rerender(picker(""));
    expect(within(owner).queryByAltText("")).toBeNull();
    expect(owner).toBeChecked();

    // It cannot be closed until the engine answers.
    api.social = vi.fn().mockReturnValue(new Promise(() => undefined));
    rerender(picker(""));
    await user.click(screen.getByRole("button", { name: "Start new chat" }));
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("dialog", { name: "Add people or bots" }),
    ).toHaveAttribute("aria-busy", "true");
  });

  it("admits remote contacts beyond the local member count but never as a login identity", async () => {
    const directory = Array.from({ length: 16 }, (_, index) => ({
      ...friend,
      id: index.toString(16).padStart(32, "0"),
      username: `river${String(index)}@chat.example.com`,
    }));
    vi.stubGlobal("fetch", () =>
      Promise.resolve(
        Response.json({
          contacts: directory,
          me: { ...me, username: friend.username },
          members: [],
          can_invite: false,
        }),
      ),
    );
    expect((await contacts("device", null))?.data.at(-1)?.username).toBe(
      "river15@chat.example.com",
    );
    await expect(accounts("device", null)).rejects.toThrow("invalid");
  });

  it("takes the times and quotes of a room’s posts, and none from an older engine", async () => {
    const [first, second] = ["1", "2"].map((digit) => digit.repeat(32));
    const chat = (beside: object) => ({
      ...beside,
      local: true,
      me: me.id,
      revision: 0,
      bot_id: null,
      room: {
        id: "e".repeat(32),
        host: me.id,
        status: "active",
        title: "Weekend",
        members: [me, friend].map(({ id, name }) => ({
          id,
          name,
          bot: null,
          allow_bots: false,
        })),
        messages: [first, second].map((id) => ({
          id,
          author: me.id,
          via_bot: false,
          kind: "message",
          text: "Hi",
          target: null,
          reply_to: null,
        })),
      },
    });
    const read = async (beside: object) => {
      vi.stubGlobal("fetch", () =>
        Promise.resolve(
          Response.json({ profile: me, rooms: [chat(beside)], pending: [] }),
        ),
      );
      return (await load("device", null))?.data.rooms[0];
    };
    const now = Date.now();
    expect(
      await read({
        sent_at: [0, now],
        quotes: { [second ?? ""]: first },
        replies: true,
      }),
    ).toMatchObject({
      sent_at: [0, now],
      quotes: new Map([[second, first]]),
      replies: true,
    });
    expect((await read({}))?.replies).toBeUndefined();
    // A time too few would date the wrong posts.
    await expect(read({ sent_at: [now] })).rejects.toThrow("invalid");
  });

  it("retains a long timeline and excludes a person who left before the first post from expansion", async () => {
    const departed = "d".repeat(32);
    const member = { bot: null, allow_bots: false };
    const chat: Local = {
      local: true,
      me: me.id,
      revision: 0,
      bot_id: null,
      room: {
        id: "e".repeat(32),
        host: me.id,
        status: "active",
        title: "Weekend",
        members: [
          { ...member, id: me.id, name: me.name },
          { ...member, id: friend.id, name: friend.name },
          { ...member, id: departed, name: "Sky", left_after: 0 },
        ],
        messages: Array.from({ length: 257 }, (_, index) => ({
          id: index.toString(16).padStart(32, "0"),
          author: me.id,
          via_bot: false,
          kind: "message",
          text: `Post ${String(index + 1)}`,
          target: null,
          reply_to: null,
        })),
      },
    };
    const seats = [
      { user: me.id, bot_ids: [] },
      { user: friend.id, bot_ids: [] },
    ];
    vi.stubGlobal("fetch", (path: string) =>
      Promise.resolve(
        Response.json(
          path === "/api/social"
            ? { members: seats }
            : { profile: me, rooms: [chat], pending: [] },
        ),
      ),
    );
    const result = (await load("device", null))?.data.rooms[0];
    if (!result) throw new Error("Missing chat");
    expect(result.room.messages.at(-1)?.text).toBe("Post 257");
    expect(result.room.members.at(-1)?.left_after).toBe(0);
    expect(await roster("device", result)).toEqual(seats);
    const back = {
      ...member,
      id: departed,
      name: "Sky",
      joined_after: 3,
      earlier: [
        {
          joined_after: 0,
          left_after: 2,
          bots: [{ id: 7, name: "Scout", allow_bots: false }],
        },
      ],
    };
    chat.room.members[2] = back;
    expect(
      (await load("device", null))?.data.rooms[0]?.room.members[2],
    ).toEqual(back);
    // They cannot come back before they left.
    chat.room.members[2] = { ...back, joined_after: 1 };
    await expect(load("device", null)).rejects.toThrow("invalid");
    chat.local = false;
    chat.room.members.pop();
    await expect(load("device", null)).rejects.toThrow("invalid");
  });
});
