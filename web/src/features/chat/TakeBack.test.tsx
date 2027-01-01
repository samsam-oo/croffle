import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { useSyncExternalStore } from "react";
import { afterEach, describe, expect, it, onTestFinished, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, Branches, ChatEvent, ChatRoom, Engine } from "../connection";
import { PNG } from "../../test/socket";
import * as domainRpc from "../connection/domainRpc";
import { RequestError } from "../connection/http";
import { PRIMARY_TITLE } from "../connection/tree";
import { navigate } from "../shell/navigation";
import { Conversation } from "./Conversation";

const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
const SELF = 3n;

const room = (id: number, change: Partial<ChatRoom> = {}): ChatRoom => ({
  id,
  botId: 1,
  members: [],
  title: PRIMARY_TITLE,
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
  ...change,
});

const event = (
  cursor: number,
  kind: string,
  text = "",
  change: { replyTo?: bigint; imageCount?: number } = {},
): ChatEvent =>
  create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: 1n,
    sessionId: 10n,
    actorId: SELF,
    ...change,
  });

const LOG = [
  event(1, "user", "Check the page."),
  event(2, "ai_started"),
  event(3, "assistant", "Two things to fix."),
  event(4, "user", "Fix the image.", { replyTo: 3n }),
  event(5, "ai_started"),
  event(6, "ai_boundary", "9"),
  event(7, "ai_tool", "/time"),
  event(8, "result", "12:00"),
  event(9, "assistant", "Working. It is done."),
  event(10, "user", "Thanks."),
  event(11, "ai_started"),
  event(12, "assistant", "Any time."),
];

const conflict = () => new RequestError(409, "conflict");

/** A chat whose engine takes messages back as the real one does. */
function setup({
  events = LOG,
  chat = room(10),
  chats = [chat],
  ...overrides
}: Partial<Engine> & {
  readonly chat?: ChatRoom;
  readonly chats?: readonly ChatRoom[];
} = {}) {
  let shown = events;
  let hidden: readonly ChatEvent[] = [];
  const listeners = new Set<() => void>();
  const show = (next: readonly ChatEvent[]) => {
    shown = next;
    for (const listener of listeners) listener();
  };
  const add = (kind: string, text: string) => {
    const last = Number(shown.at(-1)?.cursor ?? 0n);
    return event(Math.max(last, 100) + 1, kind, text);
  };
  const branches = {
    fork: vi.fn<Branches["fork"]>(() => Promise.resolve(11n)),
    rewind: vi.fn<Branches["rewind"]>((_, cursor) => {
      hidden = shown.filter((entry) => entry.cursor >= cursor);
      const rewound = add("chat_rewound", `${String(cursor)}:4`);
      show([...shown.filter((entry) => entry.cursor < cursor), rewound]);
      return Promise.resolve({ id: rewound.cursor, images: [], files: [] });
    }),
    restore: vi.fn<Branches["restore"]>((_, id) => {
      const kept = shown.filter(({ cursor }) => cursor < id);
      show([...kept, ...hidden, add("chat_restored", String(id))]);
      return Promise.resolve();
    }),
  };
  const send = vi.fn<Engine["send"]>(() => true);
  const holdSend = vi.fn<Engine["send"]>();
  const drafts = new Map<bigint, string>();
  function Chat() {
    const now = useSyncExternalStore(
      (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
      () => shown,
    );
    const engine: Engine = {
      status: "online",
      error: null,
      deviceId: SELF,
      key: "",
      bots: [bot],
      nodes: [],
      defaultBrowser: false,
      devices: [],
      tree: { chats, folders: [] },
      pair: vi.fn(),
      disconnect: vi.fn(),
      decide: vi.fn(),
      cancel: vi.fn(() => Promise.resolve(true)),
      grant: vi.fn(),
      revoke: vi.fn(),
      createBot: vi.fn(),
      refresh: vi.fn(),
      send,
      holdSend: (...message) => {
        holdSend(...message);
      },
      quotes: () => Promise.resolve([]),
      branches,
      ...overrides,
      events: now,
    };
    return (
      <Conversation engine={engine} bot={bot} room={chat} drafts={drafts} />
    );
  }
  const user = userEvent.setup();
  render(<Chat />);
  return {
    user,
    branches,
    send,
    holdSend,
    show: (next: readonly ChatEvent[]) => {
      act(() => {
        show(next);
      });
    },
  };
}

const log = () => screen.getByRole("log");
const field = () => screen.getByRole("textbox", { name: "Message" });
const editor = () => screen.getByRole("textbox", { name: "Edited message" });

/** Writes `text` where the caret of the field `at` is, its end. */
async function write(user: UserEvent, at: HTMLElement, text: string) {
  act(() => {
    at.focus();
  });
  await user.paste(text);
}

/** Edits the message `text` from the bar below it. */
async function pickEdit(user: UserEvent, text: string) {
  await user.hover(within(log()).getByText(text));
  // Nothing is laid out here, so the way to the bar would leave the message.
  fireEvent.click(within(log()).getByRole("button", { name: "Edit" }));
}

/** The entry of the message `text`, not of one that quotes it. */
function entryOf(text: string): HTMLElement {
  const entry = within(log()).getAllByText(text)[0]?.closest("li");
  if (entry === null || entry === undefined) throw new Error("no entry");
  return entry;
}

/** Picks what can be done with the message `text` from its menu. */
async function pick(user: UserEvent, text: string, name: string) {
  const bubble = within(log())
    .getByText(text)
    .closest<HTMLElement>('[data-slot="bubble"]');
  bubble?.focus();
  await user.keyboard("{Shift>}{F10}{/Shift}");
  await user.click(screen.getByRole("menuitem", { name }));
}

afterEach(() => {
  vi.unstubAllGlobals();
  navigate("chat", null, "replace");
});

describe("editing a message", () => {
  it("takes it back, then sends the new text once as the same answer, and keeps the draft", async () => {
    const { user, branches, send } = setup();
    await write(user, field(), "My draft");
    await pickEdit(user, "Fix the image.");

    expect(editor()).toHaveValue("Fix the image.");
    expect(editor()).toHaveFocus();
    // A reply that a step parts is one message.
    expect(
      screen.getByText("Removed from here on · 3 messages"),
    ).toBeInTheDocument();
    expect(entryOf("It is done.")).toHaveAttribute("data-dim", "gone");
    expect(entryOf("Two things to fix.")).not.toHaveAttribute("data-dim");
    expect(field()).toHaveValue("");
    expect(field()).toHaveAttribute("readonly");

    let done: (() => void) | undefined;
    const { rewind } = branches;
    const real = rewind.getMockImplementation();
    rewind.mockImplementation(async (...asked) => {
      await new Promise<void>((resolve) => {
        done = resolve;
      });
      if (real === undefined) throw conflict();
      return real(...asked);
    });
    await write(user, editor(), " Quickly.");
    await user.keyboard("{Enter}{Enter}");
    expect(send).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Send again" })).toBeDisabled();
    await act(async () => {
      done?.();
      await Promise.resolve();
    });

    await vi.waitFor(() => {
      expect(send).toHaveBeenCalledTimes(1);
    });
    expect(rewind).toHaveBeenCalledExactlyOnceWith(10n, 4n);
    expect(send).toHaveBeenCalledWith(
      10n,
      "Fix the image. Quickly.",
      undefined,
      { imageIds: [], images: [], fileIds: [], files: [] },
      3n,
    );
    expect(screen.queryByText("It is done.")).not.toBeInTheDocument();
    expect(field()).toHaveValue("My draft");
  });

  it("edits an inline direct reference at the caret without losing text or changing the chat", async () => {
    const { user, send } = setup({
      bots: [bot, { id: 2, name: "Scout", sessionId: 20n }],
      events: [event(1, "user", "Original.")],
    });
    await pickEdit(user, "Original.");
    const input = editor() as HTMLTextAreaElement;
    fireEvent.change(input, { target: { value: "앞@뒤" } });
    input.setSelectionRange(2, 2);
    fireEvent.select(input);
    await user.click(screen.getByRole("option", { name: "Scout (2)" }));
    expect(input).toHaveValue('앞@"Scout (2)" 뒤');
    expect(input.selectionStart).toBe('앞@"Scout (2)" '.length);
    expect(send).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Send again" }));
    await vi.waitFor(() => {
      expect(send).toHaveBeenCalledOnce();
    });
    expect(send).toHaveBeenCalledWith(
      10n,
      "앞@#2 뒤",
      undefined,
      { imageIds: [], images: [], fileIds: [], files: [] },
      0n,
    );
  });

  it("stays open with its text when the engine refuses", async () => {
    const { user, branches, send } = setup();
    branches.rewind.mockRejectedValue(conflict());
    await pickEdit(user, "Fix the image.");
    await write(user, editor(), " Quickly.");
    await user.keyboard("{Enter}");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The chat has changed meanwhile.",
    );
    expect(editor()).toHaveValue("Fix the image. Quickly.");
    expect(send).not.toHaveBeenCalled();

    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("textbox", { name: "Edited message" }),
    ).toBeNull();
    expect(within(log()).getByText("Fix the image.")).toBeInTheDocument();
  });

  it("keeps the new text as a message not sent when only the sending fails", async () => {
    const { user, send, holdSend } = setup();
    send.mockReturnValue(false);
    await pickEdit(user, "Fix the image.");
    await write(user, editor(), " Quickly.");
    await user.keyboard("{Enter}");

    await vi.waitFor(() => {
      expect(holdSend).toHaveBeenCalledTimes(1);
    });
    expect(holdSend.mock.calls[0]?.slice(0, 2)).toEqual([
      10n,
      "Fix the image. Quickly.",
    ]);
  });

  it("closes when another device takes the message back, and keeps what was written", async () => {
    const { user, show } = setup();
    await pickEdit(user, "Thanks.");
    await write(user, editor(), " A lot.");
    show([...LOG.slice(0, 3), event(101, "chat_rewound", "4:4")]);

    await vi.waitFor(() => {
      expect(field()).toHaveValue("Thanks. A lot.");
    });
    expect(
      screen.queryByRole("textbox", { name: "Edited message" }),
    ).toBeNull();
  });
});

describe("going back to before a message", () => {
  it("puts its text before the draft, and undoing it takes only that away", async () => {
    const { user, branches } = setup();
    await write(user, field(), "My draft");
    await pick(user, "Fix the image.", "Go back to here");
    expect(
      screen.getByRole("group", { name: "Remove 4 messages from this one on" }),
    ).toHaveTextContent("Files that Scout changed");
    expect(entryOf("Fix the image.")).toHaveAttribute("data-dim", "gone");
    await user.click(screen.getByRole("button", { name: "Go back" }));

    expect(await screen.findByText(/4 messages removed/u)).toBeInTheDocument();
    expect(field()).toHaveValue("Fix the image.\n\nMy draft");
    expect(field()).toHaveFocus();
    expect(within(log()).queryByText("Thanks.")).toBeNull();

    await user.click(screen.getByRole("button", { name: "Undo" }));
    expect(branches.restore).toHaveBeenCalledExactlyOnceWith(10n, 101n);
    expect(await within(log()).findByText("Thanks.")).toBeInTheDocument();
    expect(field()).toHaveValue("My draft");
    expect(screen.queryByText(/messages removed/u)).toBeNull();
  });

  it("dims the row of a picture that goes, not of one before", async () => {
    const { user } = setup({
      events: [
        event(1, "user", "Draw a cat."),
        event(2, "ai_started"),
        event(3, "ai_tool", "/images generate"),
        event(4, "user", "And a dog."),
        event(5, "assistant", "I could not."),
        event(6, "ai_started", "4"),
        event(7, "ai_tool", "/images generate"),
        event(8, "ai_cancelled"),
      ],
    });
    await pick(user, "And a dog.", "Go back to here");
    expect(entryOf("Picture not finished")).not.toHaveAttribute("data-dim");
    expect(entryOf("Picture stopped")).toHaveAttribute("data-dim", "gone");
  });

  it("has its images back too, which go without another upload", async () => {
    const rpc = vi.spyOn(domainRpc, "invoke").mockResolvedValue({
      status: 200,
      bytes: Uint8Array.from(PNG),
      mime: "image/png",
      raw: "",
      etag: "",
      browser: false,
    });
    onTestFinished(() => {
      rpc.mockRestore();
    });
    const uploadImage = vi.fn(() => Promise.resolve("b".repeat(32)));
    const { user, branches, send } = setup({
      key: "key",
      uploadImage,
      events: [event(1, "user", "Look.", { imageCount: 1 })],
    });
    const { rewind } = branches;
    const real = rewind.getMockImplementation();
    rewind.mockImplementation(async (...asked) => {
      if (real === undefined) throw conflict();
      return { ...(await real(...asked)), images: [{ id: "a".repeat(32) }] };
    });
    await pick(user, "Look.", "Go back to here");
    await user.click(screen.getByRole("button", { name: "Go back" }));

    expect(
      within(
        await screen.findByRole("list", { name: "Attachments to send" }),
      ).getByRole("button", { name: "Preview image 1" }),
    ).toBeInTheDocument();
    expect(field()).toHaveValue("Look.");
    await user.keyboard("{Enter}");
    await vi.waitFor(() => {
      expect(send).toHaveBeenCalledTimes(1);
    });
    expect(send.mock.calls[0]?.[3]?.imageIds).toEqual(["a".repeat(32)]);
    expect(uploadImage).not.toHaveBeenCalled();
  });

  it("leaves the text in the field when it was changed before undoing", async () => {
    const { user } = setup();
    await pick(user, "Thanks.", "Go back to here");
    await user.click(screen.getByRole("button", { name: "Go back" }));
    await screen.findByRole("button", { name: "Undo" });
    await write(user, field(), " Really.");
    await user.click(screen.getByRole("button", { name: "Undo" }));

    expect(await within(log()).findByText("Thanks.")).toBeInTheDocument();
    expect(field()).toHaveValue("Thanks. Really.");
  });

  it("says when it can no longer be undone, and offers it only until something is said", async () => {
    const taken = [...LOG.slice(0, 3), event(101, "chat_rewound", "4:4")];
    const { user, branches, show } = setup({ events: taken });
    branches.restore.mockImplementation(() => {
      show([...taken, event(102, "user", "And now?")]);
      return Promise.reject(conflict());
    });
    await user.click(screen.getByRole("button", { name: "Undo" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "the chat went on",
    );
    expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  });
});

it("sends an answer to a message taken back meanwhile as a message of its own", async () => {
  const { user, send, show } = setup();
  await pick(user, "Any time.", "Reply");
  await write(user, field(), "Good to know.");
  show([...LOG.slice(0, 9), event(101, "chat_rewound", "10:2")]);
  expect(await screen.findByText("Deleted message")).toBeInTheDocument();
  await user.click(field());
  await user.keyboard("{Enter}");
  expect(send).toHaveBeenCalledExactlyOnceWith(10n, "Good to know.");
});

describe("forks", () => {
  it("dims what a fork has from its source, with the way there below it", async () => {
    const chat = room(10, {
      title: "Other wording",
      fork: { chatId: 20, cursor: 7n, end: 3n },
    });
    const { user } = setup({ chat, chats: [chat, room(20)] });

    expect(entryOf("Two things to fix.")).toHaveAttribute("data-dim", "copied");
    expect(entryOf("Fix the image.")).not.toHaveAttribute("data-dim");
    const source = screen.getByRole("button", { name: "Forked from “Scout”" });
    expect(source.closest("li")?.nextElementSibling).toBe(
      entryOf("Fix the image."),
    );
    await user.click(source);
    expect(window.location.pathname).toBe("/chats/20/messages/7");
  });

  it("ends a fork nothing was said in with that line, without a link to a chat that is gone", () => {
    const chat = room(10, { fork: { chatId: 20, cursor: 7n, end: 12n } });
    setup({ chat });

    const line = screen.getByText("Forked from another chat").closest("li");
    expect(line).toBe(log().querySelector("ol")?.lastElementChild);
    expect(screen.queryByRole("button", { name: /Forked from/u })).toBeNull();
  });

  it("counts the open forks below the end of the reply they were made from", async () => {
    const fork = (id: number, title: string, archived = false) =>
      room(id, {
        title,
        archived,
        fork: { chatId: 10, cursor: 5n, end: 90n },
      });
    const { user } = setup({
      chats: [
        room(10),
        fork(21, "One way"),
        fork(22, "Another way"),
        fork(23, "Put away", true),
      ],
    });

    await user.click(
      within(entryOf("It is done.")).getByRole("button", { name: "2 forks" }),
    );
    expect(
      screen.getAllByRole("menuitem").map((entry) => entry.textContent),
    ).toEqual(["One way", "Another way"]);
    await user.click(screen.getByRole("menuitem", { name: "Another way" }));
    expect(window.location.pathname).toBe("/chats/22");
  });

  it("forks from a message into a chat it opens, but not from a reply still written", async () => {
    const { user, branches } = setup({
      events: [
        ...LOG,
        event(13, "user", "More?"),
        event(14, "ai_started"),
        event(15, "ai_delta", "Let me see"),
      ],
    });
    await pick(user, "It is done.", "Fork from here");
    expect(branches.fork).toHaveBeenCalledExactlyOnceWith(10n, 6n);
    await vi.waitFor(() => {
      expect(window.location.pathname).toBe("/chats/11");
    });

    const open = within(log())
      .getByText("Let me see")
      .closest<HTMLElement>('[data-slot="bubble"]');
    open?.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(
      screen.queryByRole("menuitem", { name: "Fork from here" }),
    ).toBeNull();
  });

  it("offers none of it in the chat of a connected app", async () => {
    const { user } = setup({ chat: room(10, { connected: true }) });
    within(log())
      .getByText("Fix the image.")
      .closest<HTMLElement>('[data-slot="bubble"]')
      ?.focus();
    await user.keyboard("{Shift>}{F10}{/Shift}");
    expect(
      screen.getAllByRole("menuitem").map((entry) => entry.textContent),
    ).toEqual(["Reply", "Copy message", "Copy link"]);
  });
});
