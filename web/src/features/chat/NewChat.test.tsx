import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import { suggestChat } from "../people/api";
import type { Contact, PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { NewChat } from "./NewChat";
import { NEW_SESSION, type NewChatDraft } from "./useNewChat";

vi.mock(import("../people/api"), async (importOriginal) => ({
  ...(await importOriginal()),
  suggestChat: vi.fn(),
}));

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
    { id: 1, name: "Scout" },
    { id: 2, name: "Owl" },
  ],
  sharing: [{ bot_id: 1 }],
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
  const suggest = vi.mocked(suggestChat).mockReset().mockResolvedValue(null);
  const engine: Engine = {
    status: "online",
    error: null,
    deviceId: 3n,
    key: "fake-device-key",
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
  let draft: NewChatDraft = {
    to,
    sending: false,
    message: null,
    problem: null,
    send,
    choose: vi.fn(),
  };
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
        draft={draft}
        to={to}
        lead={bots.find(({ id }) => id === to[0])}
        drafts={drafts}
        ai={{ state: null, reload: vi.fn(), applyBot: vi.fn() }}
        models={{ get: vi.fn(), set: vi.fn() }}
        visible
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
    suggest,
    social: people.social,
    refresh: (contacts: Contact[]) => {
      rerender(page(contacts));
    },
    updateDraft: (update: Partial<NewChatDraft>) => {
      draft = { ...draft, ...update };
      rerender(page(people.contacts));
    },
    toggle: (name: string, checked = false) =>
      user.click(screen.getByRole("checkbox", { name, checked })),
    click: (name: string | RegExp) =>
      user.click(screen.getByRole("button", { name })),
  };
}

describe("Writing the first message", () => {
  it.each([true, false])(
    "keeps line breaks through a send and its pending thread on wide=%s",
    async (wide) => {
      const { user, send, updateDraft } = setup([mine], wide);
      const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
        name: "Message",
      });
      await user.type(field, "**First line**{Shift>}{Enter}{/Shift}Last line");
      expect(field).toHaveValue("**First line**\nLast line");
      expect(send).not.toHaveBeenCalled();

      await user.click(screen.getByRole("button", { name: "Send message" }));
      expect(send).toHaveBeenCalledExactlyOnceWith(
        [mine.id],
        "**First line**\nLast line",
        undefined,
      );
      updateDraft({
        sending: true,
        message: {
          text: "**First line**\nLast line",
          images: [],
          files: [],
          sentAtMs: Date.now(),
        },
      });
      const pending = screen.getByRole("log", { name: "New conversation" });
      expect(within(pending).getByText("First line")).toBeVisible();
      expect(within(pending).getByText(/Last line/u)).toBeVisible();
      expect(field).toHaveValue("");
      expect(field).toHaveAttribute("readonly");
      expect(
        screen.getByRole("button", { name: "Send message" }),
      ).toBeDisabled();
      await user.type(field, "not another message");
      expect(send).toHaveBeenCalledOnce();
      expect(field).toHaveValue("");
    },
  );

  it("keeps an unsuccessful first draft editable, with its line breaks and caret", async () => {
    const { user, send, updateDraft } = setup([mine]);
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
      name: "Message",
    });
    await user.type(field, "First{Shift>}{Enter}{/Shift}Last{Enter}");
    updateDraft({ problem: "The chat could not be created." });
    expect(screen.getByRole("alert")).toHaveTextContent(
      "The chat could not be created.",
    );
    expect(field).toHaveValue("First\nLast");
    expect(field).not.toHaveAttribute("readonly");
    field.setSelectionRange(6, 6);
    await user.keyboard("New ");
    expect(field).toHaveValue("First\nNew Last");
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(send).toHaveBeenLastCalledWith(
      [mine.id],
      "First\nNew Last",
      undefined,
    );
  });
});

describe("New chat with friends", () => {
  it("suggests an exact room even when my bot isn't shared in Friends and ignores late matches", async () => {
    const { toggle, click, refresh, suggest, social } = setup();
    refresh([{ ...kai, sharing: [] }]);
    let finish!: (room: { id: string; title: string }) => void;
    suggest
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve;
          }),
      )
      .mockResolvedValue({ id: "b".repeat(32), title: "Both Scouts" });
    await click("Add people");
    await toggle("Scout (bot of @kai)");
    expect(suggest).toHaveBeenCalledOnce();
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    await toggle("Scout");
    expect(suggest).toHaveBeenLastCalledWith(
      "fake-device-key",
      [
        { user: "me", bot_ids: [1] },
        { user: "k", bot_ids: [1] },
      ],
      expect.any(AbortSignal),
    );
    const open = { name: /Open existing chat/ };
    expect(await screen.findByRole("button", open)).toHaveAccessibleName(
      /Both Scouts/,
    );
    await click("Selected");
    await act(async () => {
      finish({ id: "a".repeat(32), title: "Only Kai’s Scout" });
      await Promise.resolve();
    });
    expect(screen.getByRole("button", open)).toHaveAccessibleName(
      /Both Scouts/,
    );
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    expect(social).not.toHaveBeenCalled();
  });

  it("clears the match when the audience changes and still starts a group if lookup fails", async () => {
    const { toggle, click, suggest, social } = setup([]);
    suggest
      .mockResolvedValueOnce({ id: "c".repeat(32), title: "Weekend" })
      .mockRejectedValueOnce(new Error("offline"));
    await toggle("Kai (@kai)");
    const open = { name: /Open existing chat/ };
    expect(await screen.findByRole("button", open)).toBeVisible();
    await toggle("Lea (@lea)");
    expect(screen.queryByRole("button", open)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "k", bot_id: null },
          { user: "l", bot_id: null },
        ],
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
  });

  it.each([true, false])(
    "browses friends and shared bots together without trapping a botless account on wide=%s",
    async (wide) => {
      const { toggle, click, user, social } = setup([], wide);
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
      expect(screen.queryByRole("textbox")).toBeNull();
      expect(screen.getByRole("list", { name: "Friends" })).toBeVisible();
      expect(screen.getByRole("list", { name: "Shared bots" })).toBeVisible();
      const search = screen.getByRole("searchbox");
      await user.type(search, "owl");
      expect(screen.queryByRole("list", { name: "Friends" })).toBeNull();
      await user.keyboard("{Enter}");
      expect(search).toHaveValue("");
      expect(
        screen.getByRole("checkbox", {
          name: "Owl (bot of @kai)",
          checked: true,
        }),
      ).toBeVisible();
      await toggle("Lea (@lea)");
      await click("Start new chat");
      expect(social).toHaveBeenCalledExactlyOnceWith(
        {
          op: "chat",
          fresh: true,
          members: [
            { user: "k", bot_id: 2 },
            { user: "l", bot_id: null },
          ],
          bot_id: null,
          title: "",
        },
        expect.any(Function),
      );
    },
  );

  it("cancels a group without changing the private draft or retaining checked recipients", async () => {
    const { toggle, click, user, choose, social } = setup();
    const composer = screen.getByRole("textbox");
    await user.type(composer, "Private notes");
    const opener = screen.getByRole("button", { name: "Add people" });
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(
      screen.getByRole("button", { name: "Open profile for Scout" }),
    ).toBeVisible();
    await user.click(opener);
    const dialog = screen.getByRole("dialog", { name: "New chat" });
    expect(within(dialog).getByRole("searchbox")).toHaveFocus();
    expect(within(dialog).queryByDisplayValue("Private notes")).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Open profile for Scout" }),
    ).toBeNull();
    expect(composer).toBeInTheDocument();
    expect(composer).toHaveValue("Private notes");
    await toggle("Lea (@lea)");
    await toggle("Scout");
    expect(within(dialog).queryByDisplayValue("Private notes")).toBeNull();
    await click("Cancel");
    await waitFor(() => {
      expect(opener).toHaveFocus();
    });
    expect(screen.getByRole("textbox")).toBe(composer);
    expect(composer).toHaveValue("Private notes");
    await user.click(opener);
    expect(screen.queryByRole("checkbox", { checked: true })).toBeNull();
    expect(choose).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("clears search before Escape dismisses the dialog and restores the To button", async () => {
    const { user, choose } = setup([mine, atlas], true, [1]);
    const opener = screen.getByRole("button", { name: "To Scout" });
    await user.click(opener);
    const search = screen.getByRole("searchbox");
    await user.type(search, "atlas{ArrowDown}{Enter}");
    expect(
      screen.getByRole("checkbox", { name: "Atlas", checked: true }),
    ).toBeVisible();
    await user.type(search, "@lea{Escape}");
    expect(search).toHaveValue("");
    expect(search).toHaveFocus();
    expect(
      screen.getByRole("checkbox", { name: "Atlas", checked: true }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(opener).toHaveFocus();
    });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(choose).not.toHaveBeenCalled();
  });

  it("gives one pulse per touch even when a check changes the owner and their bots together", async () => {
    const { click, toggle, user } = setup([mine], false);
    const vibrate = vi.fn();
    vi.stubGlobal("navigator", { maxTouchPoints: 1, vibrate });
    await click("To Scout");
    await click("Selected");
    await click("Cancel");
    await click("To Scout");
    expect(vibrate).not.toHaveBeenCalled();
    await toggle("Owl (bot of @kai)");
    expect(vibrate).toHaveBeenCalledOnce();
    await click("Selected");
    await user.type(screen.getByRole("searchbox"), "@lea");
    expect(
      screen.getByRole("checkbox", { name: "Lea (@lea)" }),
    ).not.toBeChecked();
    await click("Selected");
    expect(vibrate).toHaveBeenCalledOnce();
    await toggle("Kai (@kai)", true);
    expect(vibrate).toHaveBeenCalledTimes(2);
  });

  it("reviews just the picks on a phone and returns to everyone after the last removal", async () => {
    const { click, toggle, user, choose, social } = setup(
      [mine, atlas],
      false,
      [1],
    );
    await click("Add people");
    const picker = within(screen.getByRole("dialog"));
    const selected = picker.getByRole("button", { name: "Selected" });
    const search = picker.getByRole("searchbox");
    expect(selected).toBeDisabled();
    await toggle("Owl (bot of @kai)");
    await toggle("Atlas");
    await user.type(search, "@lea");
    await user.click(selected);
    expect(search).toHaveValue("");
    expect(selected).toHaveAttribute("aria-pressed", "true");
    expect(picker.getByRole("status")).toHaveTextContent(
      "2/8 people · 2/8 bots",
    );
    expect(picker.queryByRole("checkbox", { checked: false })).toBeNull();
    expect(
      picker.getByRole("checkbox", { name: "Owl (bot of @kai)" }),
    ).toBeChecked();
    expect(
      picker.getByRole("checkbox", { name: "Kai (@kai)" }),
    ).toHaveAccessibleDescription("Removes their bots too");
    await toggle("Kai (@kai)", true);
    expect(picker.getAllByRole("checkbox")).toHaveLength(1);
    await toggle("Atlas", true);
    expect(selected).toHaveAttribute("aria-pressed", "false");
    expect(selected).toBeDisabled();
    expect(
      picker.getByRole("checkbox", { name: "Lea (@lea)" }),
    ).not.toBeChecked();
    expect(
      picker.getByRole("button", { name: "Write message" }),
    ).toBeDisabled();
    expect(choose).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("starts Add people empty and commits only explicit private picks on Write message", async () => {
    const { toggle, click, choose, user, send } = setup(
      [mine, atlas],
      true,
      [1],
    );
    const opener = screen.getByRole("button", { name: "Add people" });
    await user.click(opener);
    expect(
      screen.getByRole("button", { name: "Write message" }),
    ).toBeDisabled();
    await toggle("Atlas");
    await click("Cancel");
    await waitFor(() => {
      expect(opener).toHaveFocus();
    });
    expect(choose).not.toHaveBeenCalled();
    await user.click(opener);
    await toggle("Scout");
    await toggle("Atlas");
    expect(choose).not.toHaveBeenCalled();
    await click("Write message");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(choose).toHaveBeenCalledExactlyOnceWith([1, 2]);
    expect(send).not.toHaveBeenCalled();
  });

  it.each([
    { opener: "Add people", wide: true },
    { opener: "To croffle, 테스트", wide: false },
  ])(
    "keeps croffle when unchecking 테스트 from $opener",
    async ({ opener, wide }) => {
      const { toggle, click, choose } = setup(
        [
          { ...mine, name: "croffle" },
          { ...atlas, name: "테스트" },
        ],
        wide,
      );
      await click(opener);
      if (opener === "Add people") {
        await toggle("croffle");
        await toggle("테스트");
      }
      expect(
        screen.getByRole("checkbox", { name: "croffle", checked: true }),
      ).toHaveAccessibleDescription("Lead");
      await toggle("테스트", true);
      expect(screen.getByRole("checkbox", { name: "croffle" })).toBeChecked();
      await toggle("테스트");
      await click("Selected");
      await toggle("테스트", true);
      expect(screen.getByRole("checkbox")).toHaveAccessibleName("croffle");
      await click("Write message");
      expect(choose).toHaveBeenCalledExactlyOnceWith([1]);
    },
  );

  it("prechecks the single To recipient and applies a switch only on Write message", async () => {
    const { toggle, click, choose, social } = setup([mine, atlas], true, [1]);
    await click("To Scout");
    expect(screen.getByRole("checkbox", { name: "Scout" })).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Lea (@lea)" }),
    ).not.toBeChecked();
    expect(
      screen.queryByRole("button", { name: "Select multiple" }),
    ).toBeNull();
    await toggle("Atlas");
    expect(screen.getByRole("checkbox", { name: "Atlas" })).toBeChecked();
    await toggle("Scout", true);
    expect(screen.getByRole("checkbox", { name: "Scout" })).not.toBeChecked();
    await click("Cancel");
    expect(choose).not.toHaveBeenCalled();
    await click("To Scout");
    await toggle("Scout", true);
    expect(
      screen.getByRole("button", { name: "Write message" }),
    ).toBeDisabled();
    await toggle("Atlas");
    expect(choose).not.toHaveBeenCalled();
    await click("Write message");
    expect(choose).toHaveBeenCalledExactlyOnceWith([2]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(social).not.toHaveBeenCalled();
  });

  it("keeps the local draft private and asks as a bot only by explicit choice", async () => {
    const { toggle, user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Private planning notes");
    await click(/^To Scout/);
    expect(screen.queryByText(/@blocked/)).not.toBeInTheDocument();
    await toggle("Scout (bot of @kai)");
    expect(
      screen.getByRole("checkbox", {
        name: "Scout (bot of @kai)",
        checked: true,
      }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await toggle("Scout");
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "k", bot_id: 1 }],
        bot_id: 1,
        title: "",
      },
      expect.any(Function),
    );
    expect(send).not.toHaveBeenCalled();
    expect(drafts.get(NEW_SESSION)).toBe("Private planning notes");
  });

  it("starts once with an explicitly selected unshared bot and never sends the private draft", async () => {
    const { toggle, user, drafts, send, social, click } = setup();
    await user.type(screen.getByRole("textbox"), "Only for Scout");
    await click("To Scout");
    expect(screen.getByRole("checkbox", { name: "Scout" })).toBeChecked();
    await toggle("Lea (@lea)");
    expect(screen.getByRole("checkbox", { name: "Scout" })).not.toBeChecked();
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    expect(screen.queryByRole("textbox")).toBeNull();
    await toggle("Scout");
    expect(social).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Review sharing" })).toBeNull();
    expect(screen.queryByText(/Private instructions/i)).toBeNull();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "l", bot_id: null }],
        bot_id: 1,
        title: "",
      },
      expect.any(Function),
    );
    expect(send).not.toHaveBeenCalled();
    expect(drafts.get(NEW_SESSION)).toBe("Only for Scout");
  });

  it("keeps friends and the group name as I change the audience for my bot", async () => {
    const { toggle, user, click, refresh, social } = setup();
    refresh([kai, lea, { ...lea, id: "m", username: "mina", name: "Mina" }]);
    await click("Add people");
    await toggle("Kai (@kai)");
    await user.click(
      within(screen.getByRole("list", { name: "My bots" })).getByRole(
        "checkbox",
        { name: "Scout", checked: false },
      ),
    );
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    await toggle("Lea (@lea)");
    await user.type(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
      "Plans",
    );
    await click("Selected");
    for (const name of ["Kai (@kai)", "Lea (@lea)", "Scout"]) {
      expect(
        screen.getByRole("checkbox", { name, checked: true }),
      ).toBeVisible();
    }
    await click("Selected");
    await toggle("Mina (@mina)");
    expect(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
    ).toHaveValue("Plans");
    expect(social).not.toHaveBeenCalled();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "k", bot_id: null },
          { user: "l", bot_id: null },
          { user: "m", bot_id: null },
        ],
        bot_id: 1,
        title: "Plans",
      },
      expect.any(Function),
    );
  });

  it("starts with just the person after removing my explicitly selected bots", async () => {
    const { toggle, click, social } = setup([mine, atlas]);
    await click(/^To /);
    expect(
      screen.getByRole("checkbox", { name: "Scout", checked: true }),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", { name: "Atlas", checked: true }),
    ).toBeVisible();
    await toggle("Lea (@lea)");
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    expect(
      screen.getByRole("checkbox", { name: "Atlas", checked: false }),
    ).toBeVisible();
    await toggle("Scout");
    await toggle("Atlas");
    await toggle("Atlas", true);
    await toggle("Scout", true);
    expect(screen.queryByRole("textbox")).toBeNull();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "l", bot_id: null }],
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("starts with all explicit bots on a phone regardless of existing Friends access", async () => {
    const { toggle, click, user, refresh, social, drafts, send } = setup(
      [mine, atlas, { id: 3, name: "Home", sessionId: 13n }],
      false,
      [3],
    );
    const contacts = [
      kai,
      {
        ...lea,
        sharing: [{ bot_id: 2 }],
      },
    ];
    refresh(contacts);
    await user.type(screen.getByRole("textbox"), "Private plans for Home");
    await click("Add people");
    await toggle("Scout");
    await toggle("Atlas");
    await toggle("Owl (bot of @kai)");
    await toggle("Lea (@lea)");
    await toggle("Scout (bot of @kai)");
    await toggle("Scout (bot of @lea)");
    await toggle("Owl (bot of @lea)");
    expect(screen.getByRole("status")).toHaveTextContent(
      "3/8 people · 6/8 bots",
    );
    expect(
      screen.getByRole("checkbox", { name: "Home", checked: false }),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", { name: "Kai (@kai)", checked: true }),
    ).toBeVisible();
    refresh(contacts.map((contact) => ({ ...contact })));
    expect(social).not.toHaveBeenCalled();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "k", bot_id: null, bot_ids: [2, 1] },
          { user: "l", bot_id: null, bot_ids: [1, 2] },
        ],
        bot_id: null,
        bot_ids: [1, 2],
        title: "",
      },
      expect.any(Function),
    );
    expect(drafts.get(NEW_SESSION)).toBe("Private plans for Home");
    expect(send).not.toHaveBeenCalled();
  });

  it("keeps selection order when a friend's bot list is reordered", async () => {
    const { toggle, click, social, refresh } = setup([mine, atlas]);
    await click("Add people");
    await toggle("Scout (bot of @kai)");
    await toggle("Owl (bot of @kai)");
    await toggle("Atlas");
    await toggle("Scout");
    refresh([{ ...kai, bots: [...kai.bots].reverse() }]);
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "k", bot_id: null, bot_ids: [1, 2] }],
        bot_id: null,
        bot_ids: [2, 1],
        title: "",
      },
      expect.any(Function),
    );
  });

  it("waits for composition to finish and picks the person over matching private and shared bots", async () => {
    const { user, click, refresh, social, send } = setup([
      { ...mine, name: "봄" },
    ]);
    refresh([
      { ...kai, bots: [{ id: 1, name: "봄" }] },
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
    expect(screen.getByRole("checkbox", { name: "봄 (@lea)" })).toBeVisible();
    await user.keyboard("{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "l", bot_id: null }],
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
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
      screen.getByRole("checkbox", { name: "Kai (@leandro)" }),
    ).toBeVisible();
    expect(screen.queryByText(/@cleo/)).not.toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Shared bots" })).toBeNull();
    await user.keyboard("a{Enter}");
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "l", bot_id: null }],
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("removes one bot without its person, or a person with all their bots, scoped by account", async () => {
    const { toggle, click, user, social } = setup();
    await click(/^To /);
    await toggle("Owl (bot of @kai)");
    await toggle("Scout (bot of @lea)");
    await toggle("Scout (bot of @kai)");
    await toggle("Owl (bot of @kai)", true);
    expect(
      screen.getByRole("checkbox", { name: "Kai (@kai)", checked: true }),
    ).toBeVisible();
    await toggle("Owl (bot of @kai)");
    await toggle("Kai (@kai)", true);
    expect(screen.getByRole("status")).toHaveTextContent(
      "2/8 people · 1/8 bot",
    );
    expect(
      screen.queryByRole("textbox", { name: "Group name (optional)" }),
    ).toBeNull();
    await toggle("Kai (@kai)");
    await user.type(
      screen.getByRole("textbox", { name: "Group name (optional)" }),
      "Weekend",
    );
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "l", bot_id: 1 },
          { user: "k", bot_id: null },
        ],
        bot_id: null,
        title: "Weekend",
      },
      expect.any(Function),
    );
  });

  it("does not silently redirect a revoked selection to the human or another bot", async () => {
    const { toggle, click, refresh, social } = setup();
    await click(/^To /);
    await toggle("Scout (bot of @kai)");
    await toggle("Scout");
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    refresh([{ ...kai, bots: [] }, lea]);
    expect(screen.queryByRole("button", { name: "Start new chat" })).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("no longer available");
    await click("Selected");
    expect(
      screen.getByRole("button", {
        name: "Remove Unavailable from recipients",
      }),
    ).toBeEnabled();
    await click("Selected");
    await toggle("Lea (@lea)");
    expect(screen.queryByRole("button", { name: "Start new chat" })).toBeNull();
    await click("Remove Unavailable from recipients");
    await toggle("Kai (@kai)", true);
    await toggle("Scout", true);
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "l", bot_id: null }],
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("reports a refused chat inside the dialog without losing the selection or sending the draft", async () => {
    const { toggle, click, user, social, send } = setup();
    vi.mocked(social).mockImplementationOnce((_, reportError) => {
      reportError?.("Access changed");
      return Promise.resolve();
    });
    await user.type(screen.getByRole("textbox"), "Private notes");
    await click("Add people");
    await toggle("Lea (@lea)");
    await click("Start new chat");
    const picker = within(screen.getByRole("dialog", { name: "New chat" }));
    expect(picker.getByRole("alert")).toHaveTextContent("Access changed");
    expect(
      picker.getByRole("checkbox", { name: "Lea (@lea)", checked: true }),
    ).toBeVisible();
    expect(social).toHaveBeenCalledTimes(1);
    await click("Cancel");
    expect(screen.getByRole("textbox")).toHaveValue("Private notes");
    expect(send).not.toHaveBeenCalled();
  });

  it("clears the failed audience's error and retries only the new selection", async () => {
    const { toggle, click, refresh, social } = setup();
    vi.mocked(social).mockImplementationOnce((_, reportError) => {
      reportError?.("Access changed");
      return Promise.resolve();
    });
    await click("Add people");
    await toggle("Kai (@kai)");
    await toggle("Scout");
    await click("Start new chat");
    expect(screen.getByRole("alert")).toHaveTextContent("Access changed");
    await toggle("Lea (@lea)");
    expect(screen.queryByRole("alert")).toBeNull();
    refresh([
      { ...kai, sharing: [] },
      { ...lea, sharing: kai.sharing },
    ]);
    expect(social).toHaveBeenCalledOnce();
    await click("Start new chat");
    expect(social).toHaveBeenLastCalledWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "k", bot_id: null },
          { user: "l", bot_id: null },
        ],
        bot_id: 1,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("keeps my explicitly chosen bot when adding another friend with access on the phone", async () => {
    const { toggle, click, user, social, refresh } = setup([mine], false);
    refresh([kai, { ...lea, name: "리아", sharing: kai.sharing }]);
    await click("To Scout");
    const picker = within(screen.getByRole("dialog", { name: "New chat" }));
    await toggle("Kai (@kai)");
    await toggle("Scout");
    const search = picker.getByRole("searchbox");
    await user.type(search, "리아");
    expect(picker.getByRole("checkbox", { name: "리아 (@lea)" })).toBeVisible();
    expect(picker.queryByRole("list", { name: "Shared bots" })).toBeNull();
    await click("Clear search");
    expect(search).toHaveValue("");
    expect(search).toHaveFocus();
    await user.keyboard("@lea owl");
    expect(picker.queryByRole("checkbox", { name: /Owl .*@kai/ })).toBeNull();
    await user.keyboard("{Enter}");
    expect(
      picker.queryByRole("textbox", { name: "Message" }),
    ).not.toBeInTheDocument();
    expect(
      picker.getByRole("checkbox", { name: "Kai (@kai)", checked: true }),
    ).toBeVisible();
    expect(
      picker.getByRole("checkbox", {
        name: "Owl (bot of @lea)",
        checked: true,
      }),
    ).toBeVisible();
    await user.click(picker.getByRole("button", { name: "Start new chat" }));
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "k", bot_id: null },
          { user: "l", bot_id: 2 },
        ],
        bot_id: 1,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("backspaces mixed picks in reverse order and keeps the owner of a removed bot", async () => {
    const { user, click, social } = setup([mine, atlas], true, [1]);
    await click("To Scout");
    const search = screen.getByRole("searchbox");
    await user.type(search, "atlas{Enter}@kai scout{Enter}");
    expect(screen.getByRole("checkbox", { name: "Scout" })).not.toBeChecked();
    await user.keyboard("scout{Enter}@lea{Enter}");

    await user.keyboard("{Backspace}");
    expect(
      screen.getByRole("checkbox", { name: "Lea (@lea)" }),
    ).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Scout" })).toBeChecked();
    await user.keyboard("{Backspace}");
    expect(screen.getByRole("checkbox", { name: "Scout" })).not.toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Scout (bot of @kai)" }),
    ).toBeChecked();
    await user.keyboard("{Backspace}");
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [{ user: "k", bot_id: null }],
        bot_id: 2,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("removes the last selection by keyboard without falling back to the private draft", async () => {
    const { toggle, user, click, send, social } = setup();
    await user.type(screen.getByRole("textbox"), "Only for my bot");
    await click("To Scout");
    const search = screen.getByRole("searchbox", {
      name: "Search friends and bots",
    });
    await user.type(search, "@kai{Enter}@lea{Enter}");
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    await user.keyboard("{Backspace}");
    expect(
      screen.getByRole("checkbox", { name: "Lea (@lea)", checked: false }),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Start new chat" }),
    ).toBeEnabled();
    await toggle("Scout");
    await toggle("Kai (@kai)", true);
    expect(search).toHaveFocus();
    expect(
      screen.getByRole("checkbox", { name: "Scout", checked: true }),
    ).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Start new chat" }),
    ).not.toBeInTheDocument();
    await click("Write message");
    expect(screen.getByRole("textbox")).toHaveValue("Only for my bot");
    expect(send).not.toHaveBeenCalled();
    expect(social).not.toHaveBeenCalled();
  });

  it("caps a group at eight people but still allows adding bots from a selected person", async () => {
    const { toggle, user, click, refresh, social } = setup([]);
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
      screen.getByRole("checkbox", { name: "Kai (@member)" }),
    ).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("8/8 people");
    await user.type(search, "@member{Enter}");
    await user.clear(search);
    await toggle("Owl (bot of @member0)");
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: contacts
          .slice(0, 7)
          .map(({ id }, i) => ({ user: id, bot_id: i === 0 ? 2 : null })),
        bot_id: null,
        title: "",
      },
      expect.any(Function),
    );
  });

  it("counts eight bots across owners independently of people and frees a slot when a bot leaves", async () => {
    const { toggle, click, refresh, social } = setup([mine]);
    refresh(
      Array.from({ length: 5 }, (_, index) => {
        const id = `member${String(index)}`;
        return { ...kai, id, username: id };
      }),
    );
    await click("Add people");
    for (let i = 0; i < 4; i++) {
      await toggle(`Scout (bot of @member${String(i)})`);
      await toggle(`Owl (bot of @member${String(i)})`);
    }
    expect(screen.getByRole("checkbox", { name: "Scout" })).toBeDisabled();
    expect(
      screen.getByRole("checkbox", { name: "Scout (bot of @member4)" }),
    ).toBeDisabled();
    await toggle("Kai (@member4)");
    expect(screen.getByRole("status")).toHaveTextContent(
      "6/8 people · 8/8 bots",
    );
    await toggle("Owl (bot of @member0)", true);
    await toggle("Scout");
    await click("Start new chat");
    expect(social).toHaveBeenCalledExactlyOnceWith(
      {
        op: "chat",
        fresh: true,
        members: [
          { user: "member0", bot_id: 1 },
          { user: "member1", bot_id: null, bot_ids: [1, 2] },
          { user: "member2", bot_id: null, bot_ids: [1, 2] },
          { user: "member3", bot_id: null, bot_ids: [1, 2] },
          { user: "member4", bot_id: null },
        ],
        bot_id: 1,
        title: "",
      },
      expect.any(Function),
    );
  });
});

describe("Tab in the message of a new chat", () => {
  const owl: Bot = { id: 3, name: "Owl", sessionId: 13n };
  const trio = [mine, atlas, owl];

  function writing(...args: Parameters<typeof setup>) {
    const page = setup(...args);
    const field = screen.getByRole<HTMLTextAreaElement>("textbox", {
      name: "Message",
    });
    field.focus();
    return { ...page, field };
  }

  it.each([
    { from: 1, keys: "{Tab}", to: 2 },
    { from: 3, keys: "{Tab}", to: 1 },
    { from: 2, keys: "{Shift>}{Tab}{/Shift}", to: 1 },
    { from: 1, keys: "{Shift>}{Tab}{/Shift}", to: 3 },
  ])("goes from bot $from to bot $to on $keys", async ({ from, keys, to }) => {
    const { user, field, choose } = writing(trio, true, [from]);
    await user.keyboard(keys);
    expect(choose).toHaveBeenCalledExactlyOnceWith([to], "replace");
    expect(field).toHaveFocus();
  });

  it.each([
    { what: "the only bot", bots: [mine], to: [1] },
    { what: "several recipients", bots: trio, to: [1, 2] },
  ])("moves focus with $what", async ({ bots, to }) => {
    const { user, field, choose } = writing(bots, true, to);
    await user.keyboard("hi{Tab}");
    expect(field).not.toHaveFocus();
    expect(choose).not.toHaveBeenCalled();
  });

  it("fills in the suggested command first", async () => {
    const { user, field, choose } = writing(trio, true, [1]);
    await user.keyboard("/w{Tab}");
    expect(field).toHaveValue("/write ");
    expect(choose).not.toHaveBeenCalled();
  });

  it("moves focus as before while the bots to mention are listed", async () => {
    const { user, field, choose } = writing(trio, true, [1]);
    await user.keyboard("@at");
    expect(screen.getByRole("listbox", { name: "Bots" })).toBeVisible();
    await user.keyboard("{Tab}");
    expect(field).not.toHaveFocus();
    expect(choose).not.toHaveBeenCalled();
  });

  it.each([
    { what: "only its release follows", again: false },
    { what: "a plain Tab follows", again: true },
  ])("steps once after Tab finished a syllable, when $what", ({ again }) => {
    const { field, choose } = writing(trio, true, [1]);
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "안녕" } });
    // Not prevented, it would move focus to Send.
    expect(
      fireEvent.keyDown(field, {
        key: "Process",
        code: "Tab",
        keyCode: 229,
        isComposing: true,
      }),
    ).toBe(false);
    expect(choose).not.toHaveBeenCalled();
    fireEvent.compositionEnd(field, { data: "녕" });
    if (again) {
      fireEvent.keyDown(field, { key: "Tab" });
    }
    fireEvent.keyUp(field, { key: "Tab" });
    expect(choose).toHaveBeenCalledOnce();
    expect(field).toHaveValue("안녕");
  });

  it("leaves Tab to an input method that goes on composing, and with another modifier to the browser", () => {
    const { field, choose } = writing(trio, true, [1]);
    fireEvent.compositionStart(field);
    fireEvent.change(field, { target: { value: "かな" } });
    fireEvent.keyDown(field, { key: "Tab", isComposing: true });
    fireEvent.keyUp(field, { key: "Tab", isComposing: true });
    fireEvent.compositionEnd(field, { data: "かな" });
    fireEvent.keyUp(field, { key: "Enter" });
    expect(choose).not.toHaveBeenCalled();
    for (const press of [
      { ctrlKey: true },
      { altKey: true },
      { metaKey: true },
    ]) {
      expect(fireEvent.keyDown(field, { key: "Tab", ...press })).toBe(true);
    }
    expect(choose).not.toHaveBeenCalled();
    fireEvent.keyDown(field, { key: "Tab" });
    expect(choose).toHaveBeenCalledOnce();
  });

  it.each([false, true])(
    "moves focus after Escape, backwards: %s, until the field is focused again",
    async (shift) => {
      const { user, field, choose } = writing(trio, true, [1]);
      await user.keyboard("{Escape}");
      await user.tab({ shift });
      expect(field).not.toHaveFocus();
      expect(choose).not.toHaveBeenCalled();
      await user.click(field);
      await user.keyboard("{Tab}");
      expect(choose).toHaveBeenCalledOnce();
      expect(field).toHaveFocus();
    },
  );

  it("changes the bot again once something is typed after Escape", async () => {
    const { user, field, choose } = writing(trio, true, [1]);
    await user.keyboard("{Escape}a{Tab}");
    expect(choose).toHaveBeenCalledOnce();
    expect(field).toHaveFocus();
  });

  it("needs a second Escape where the first closes the suggestions", async () => {
    const { user, field, choose } = writing(trio, true, [1]);
    await user.keyboard("/w{Escape}{Tab}");
    expect(choose).toHaveBeenCalledOnce();
    expect(field).toHaveFocus();
    await user.keyboard("{Escape}{Tab}");
    expect(choose).toHaveBeenCalledOnce();
    expect(field).not.toHaveFocus();
  });
});

describe("New chat with a guest in its first message", () => {
  it("starts the chat with its own bot and the mention, without a model", async () => {
    const { user, send } = setup([mine, atlas], true, [mine.id]);
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "@at{Enter}hello{Enter}");
    expect(send).toHaveBeenCalledExactlyOnceWith(
      [mine.id],
      "@Atlas hello",
      undefined,
    );
  });
});
