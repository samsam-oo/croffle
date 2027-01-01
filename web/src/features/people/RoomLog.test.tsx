import { create, type MessageInitShape } from "@bufbuild/protobuf";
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

import {
  EventSchema,
  PostSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { AskingContext } from "../chat/asking/cards";
import type { FriendAsk } from "../chat/asking/types";
import type { AskingView } from "../chat/asking/useAsking";
import { ChatHistories } from "../chat/histories";
import type { ChatEvent, Engine, RoomSignal } from "../connection";
import { WithChatLinks } from "../../test/chatLinks";
import { engineWith } from "../../test/engine";
import { Conversation } from "./Conversation";
import { RoomDrafts } from "./drafts";
import { LiveRooms } from "./live";
import type { Local, Member, RoomHead, RoomProps } from "./types";
import type { RoomStream } from "./useRoomLog";

const SESSION = 40;
const WITHHELD = "[withheld: credential-shaped text]";

const person = (
  id: string,
  name: string,
  more: Partial<Member> = {},
): Member => ({ id, name, bot: null, allow_bots: false, ...more });

const LEA = person("lea", "Lea", {
  bots: [
    { id: 1, name: "Echo", allow_bots: false },
    { id: 2, name: "Note", allow_bots: false },
  ],
});
const KAI = person("kai", "Kai", { bot: "Scout" });
const BEN = person("ben", "Ben");

interface PostFields {
  readonly id?: string;
  readonly author?: string;
  readonly authorBot?: number;
  readonly step?: string;
  readonly to?: string;
  readonly toBot?: number;
  readonly answers?: string;
  readonly quote?: string;
  readonly batch?: string;
  readonly files?: NonNullable<MessageInitShape<typeof PostSchema>["files"]>;
  readonly deleted?: boolean;
  readonly edited?: boolean;
  readonly reactions?: { emoji: string; by: string[] }[];
}

/** The entry numbered `seq` of the room, an hour before noon by default. */
function entry(
  seq: number,
  text: string,
  { id = `p${String(seq)}`, author = "kai", ...fields }: PostFields = {},
): ChatEvent {
  const { authorBot = 0, toBot = 0, step = "message", ...post } = fields;
  const images = post.files?.filter(({ image }) => image).length ?? 0;
  return create(EventSchema, {
    imageCount: images,
    fileCount: (post.files?.length ?? 0) - images,
    cursor: BigInt(100 + seq),
    kind: step === "note" ? "post_note" : "post",
    sessionId: BigInt(SESSION),
    text,
    createdAtMs: BigInt(Date.UTC(2026, 4, 4, 11, seq)),
    post: create(PostSchema, {
      id,
      author,
      roomSeq: BigInt(seq),
      authorBot: BigInt(authorBot),
      toBot: BigInt(toBot),
      step,
      ...post,
    }),
  });
}

const NO_ASKS: AskingView = {
  requests: [],
  cards: [],
  settled: true,
  missed: new Set(),
  reload: () => Promise.resolve(),
  submit: () => Promise.resolve(),
};

interface Options {
  readonly asking?: AskingView;
  readonly members?: readonly Member[];
  readonly log?: Partial<RoomHead>;
  readonly direct?: boolean;
  readonly posts?: Engine["posts"];
  readonly also?: Partial<Engine>;
}

/** The chat of Lea with Kai and Ben, whose posts are in the log. */
function open(
  first: readonly ChatEvent[],
  {
    members = [LEA, KAI, BEN],
    log = {},
    direct = false,
    posts,
    also = {},
    asking = NO_ASKS,
  }: Options = {},
) {
  let events = first;
  let head = log;
  const run = vi.fn<RoomProps["run"]>().mockResolvedValue();
  const onTyping = vi.fn();
  const onReact = vi.fn<RoomStream["onReact"]>().mockResolvedValue();
  const live = new LiveRooms();
  const drafts = new RoomDrafts();
  const histories = new ChatHistories();
  const view = () => {
    const local: Local = {
      local: true,
      me: "lea",
      bot_id: null,
      revision: 1,
      room: {
        id: "room",
        title: "Weekend",
        host: "kai",
        status: "active",
        members: [...members],
        messages: [],
        ...(direct ? { direct: true } : {}),
      },
      replies: true,
      log: {
        session: SESSION,
        last: Number(events.at(-1)?.post?.roomSeq ?? 0n),
        reads: new Map(),
        can: new Set(["room_log", "live"]),
        behind: [],
        pending: [],
        ...head,
      },
    };
    const engine = {
      ...engineWith(events),
      uploadImage: () => Promise.resolve("1".repeat(32)),
      uploadFile: () => Promise.resolve("2".repeat(32)),
      ...also,
    };
    const stream: RoomStream = {
      engine: posts === undefined ? engine : { ...engine, posts },
      histories,
      live,
      cursor: null,
      visits: 0,
      onTyping,
      onFetch: vi.fn(),
      onReact,
      onLatest: vi.fn(),
    };
    return (
      <WithChatLinks>
        <AskingContext value={asking}>
          <Conversation
            local={local}
            run={run}
            busy={false}
            pending={[]}
            drafts={drafts}
            stream={stream}
          />
        </AskingContext>
      </WithChatLinks>
    );
  };
  const { rerender, unmount } = render(view());
  return {
    unmount,
    user: userEvent.setup(),
    run,
    onTyping,
    onReact,
    field: () => screen.getByRole<HTMLTextAreaElement>("textbox"),
    log: () => within(screen.getByRole("log")),
    show: (next: readonly ChatEvent[], change: Partial<RoomHead> = head) => {
      events = next;
      head = change;
      rerender(view());
    },
    hear: (signal: RoomSignal) => {
      act(() => {
        live.hear(signal);
      });
    },
  };
}

const rows = () =>
  within(screen.getByRole("log"))
    .getAllByRole("listitem")
    .map((row) => row.textContent);

describe("the posts of a chat with friends in the log", () => {
  it("asks about an offer right below it where the question was asked", () => {
    const ask: FriendAsk = {
      request_id: "a".repeat(32),
      session_id: String(SESSION),
      room: "room",
      offer: "p2",
      name: "Kai",
      bot: "Scout",
      shared: true,
      question: "Is Kai home?",
      state: "open",
    };
    const { log } = open(
      [
        entry(1, ask.question, { author: "lea", to: "kai", toBot: 9 }),
        entry(2, "Shall I ask?", {
          authorBot: 9,
          step: "offer",
          answers: "p1",
        }),
      ],
      { asking: { ...NO_ASKS, cards: [ask] } },
    );
    const card = log().getByRole("article", { name: "Ask Kai?" });
    expect(within(card).getByRole("button", { name: "Yes" })).toBeVisible();
    expect(log().queryByRole("button", { name: "Open chat" })).toBeNull();
  });

  it("names the others beside their posts and never the user", () => {
    const { log } = open([
      entry(1, "Hello"),
      entry(2, "Hi there", { author: "lea" }),
      entry(3, "All fine", {
        author: "kai",
        authorBot: 9,
        step: "reply",
        answers: "p1",
      }),
    ]);
    expect(log().getByRole("article", { name: "Kai" })).toHaveTextContent(
      "Hello",
    );
    expect(log().getByRole("article", { name: "You" })).toHaveTextContent(
      "Hi there",
    );
    // The number is its owner's business: Kai has one bot here.
    expect(
      log().getByRole("article", { name: /Scout.*Kai/u }),
    ).toHaveTextContent("All fine");
  });

  it("shows a question to several bots once, with an answer from each", () => {
    const batch = { author: "lea", to: "lea", batch: "both" };
    const { log } = open([
      entry(1, "Ready?", { ...batch, id: "a", toBot: 1 }),
      entry(2, "Ready?", { ...batch, id: "b", toBot: 2 }),
      entry(3, "Echo is", {
        author: "lea",
        authorBot: 1,
        step: "reply",
        answers: "a",
      }),
    ]);
    expect(log().getAllByRole("article", { name: "You" })).toHaveLength(1);
    expect(log().getByText("Echo is")).toBeVisible();
    expect(log().getAllByText(/Waiting for/u)).toHaveLength(1);
    expect(log().getByText(/Waiting for/u)).toHaveTextContent("Note");
  });

  it("tells between the posts who came, who left and the new name", () => {
    open(
      [
        entry(1, "One"),
        entry(2, '{"title":true,"from":"Kai","to":"Trip"}', { step: "note" }),
        entry(3, "Two"),
        entry(4, "Three"),
      ],
      {
        members: [
          LEA,
          KAI,
          { ...BEN, joined_after: 3 },
          person("ida", "Ida", { left_after: 1 }),
        ],
      },
    );
    const said = rows();
    const at = (text: string) => said.findIndex((row) => row.includes(text));
    const order = [
      "One",
      "Ida left",
      "Kai named the chat Trip",
      "Two",
      "Ben joined",
      "Three",
    ].map(at);
    expect(order).not.toContain(-1);
    expect(order).toEqual(order.toSorted((a, b) => a - b));
  });

  it("keeps who said what when somebody comes back with another bot", () => {
    const { log } = open(
      [
        entry(1, "Scout, lunch?", { author: "lea", to: "kai", toBot: 9 }),
        entry(2, "At noon", { authorBot: 9, step: "reply", answers: "p1" }),
        entry(3, "Never answered", { author: "lea", to: "kai", toBot: 9 }),
        entry(4, "Kai is gone", { author: "ben" }),
        entry(5, "Back with another", { authorBot: 12 }),
        entry(6, "Atlas, dinner?", { author: "lea", to: "kai", toBot: 12 }),
      ],
      {
        members: [
          LEA,
          BEN,
          person("kai", "Kai", {
            bot: "Atlas",
            joined_after: 4,
            earlier: [
              {
                joined_after: 0,
                left_after: 3,
                bots: [{ id: 9, name: "Scout", allow_bots: false }],
              },
            ],
          }),
        ],
      },
    );
    const said = rows();
    const at = (text: string) => said.findIndex((row) => row.includes(text));
    const order = [
      "At noon",
      "Kai left",
      "Kai is gone",
      "Kai joined",
      "Back with another",
    ].map(at);
    expect(order).not.toContain(-1);
    expect(order).toEqual(order.toSorted((a, b) => a - b));
    expect(said[at("At noon")]).toContain("Scout");
    expect(said[at("Back with another")]).toContain("Atlas");
    // What was open when Kai left has ended, and only the new question waits.
    expect(log().getAllByText(/Waiting for/u)).toHaveLength(1);
    expect(log().getByText(/Waiting for/u)).toHaveTextContent("Atlas");
  });

  it("leaves out what only the servers need, and says what was withheld", () => {
    const { log } = open([
      entry(1, "Lunch?", { author: "lea", to: "kai" }),
      entry(2, "Shall I ask?", { authorBot: 9, step: "offer", answers: "p1" }),
      entry(3, "yes, please go on", {
        author: "lea",
        step: "confirm",
        answers: "p2",
      }),
      entry(4, WITHHELD),
    ]);
    expect(log().queryByText("yes, please go on")).not.toBeInTheDocument();
    expect(log().queryByText(WITHHELD)).not.toBeInTheDocument();
    expect(log().getByText(/Hidden, because/u)).toBeVisible();
  });

  it("loads what was there before the user came, which the live log leaves out", async () => {
    const history = vi.fn<NonNullable<Engine["history"]>>().mockResolvedValue({
      events: [entry(1, "The first plan"), entry(2, "The second")],
      more: false,
    });
    const { log } = open([], {
      members: [{ ...LEA, joined_after: 2 }, KAI, BEN],
      log: { last: 2 },
      also: {
        history,
        // The log was followed from before that was copied for them.
        tail: 50n,
        tree: {
          chats: [
            {
              id: SESSION,
              room: "room",
              botId: 0,
              members: [],
              title: "Weekend",
              folderId: null,
              pinned: false,
              archived: false,
              activity: 102,
              history: 102n,
            },
          ],
          folders: [],
        },
      },
    });
    expect(await log().findByText("The first plan")).toBeVisible();
    expect(log().getByText("You joined")).toBeVisible();
    expect(history).toHaveBeenCalledWith(BigInt(SESSION), { before: 103n });
  });

  it("reads the post an answer quotes when it is not loaded", async () => {
    const posts = vi
      .fn<NonNullable<Engine["posts"]>>()
      .mockResolvedValue([entry(1, "The old plan", { id: "old" })]);
    const { log } = open([entry(90, "I agree", { quote: "old" })], { posts });
    expect(await log().findByText("The old plan")).toBeVisible();
    expect(posts).toHaveBeenCalledExactlyOnceWith(BigInt(SESSION), ["old"]);
  });

  it("never offers to take back or fork a post", async () => {
    const { user, log } = open([entry(1, "Mine", { author: "lea" })]);
    await user.pointer({
      keys: "[MouseRight]",
      target: log().getByText("Mine"),
    });
    const names = (await screen.findAllByRole("menuitem")).map(
      (item) => item.textContent,
    );
    expect(names.join()).toMatch(/Read by/u);
    expect(names.join()).not.toMatch(/take back|fork|rewind/iu);
  });
});

describe("changing a post", () => {
  const EDITS = { can: new Set(["room_log", "live", "edits"] as const) };
  const mine = entry(1, "Mine", { author: "lea" });

  const choose = async (
    { user, log }: ReturnType<typeof open>,
    text: string,
    name: string,
  ) => {
    await user.pointer({ keys: "[MouseRight]", target: log().getByText(text) });
    const menu = await screen.findByRole("menu");
    await user.click(
      within(menu).queryByRole("menuitemcheckbox", { name }) ??
        within(menu).getByRole("menuitem", { name }),
    );
  };

  it("edits in the message field, whose draft waits meanwhile", async () => {
    const room = open([mine], { log: EDITS });
    const { user, field, run } = room;
    await user.type(field(), "A draft");
    await choose(room, "Mine", "Edit");
    const editor = screen.getByRole("form", { name: "Editing message" });
    expect(within(editor).getByRole("textbox")).toHaveFocus();
    await user.type(within(editor).getByRole("textbox"), "!{Enter}");
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "edit",
      room: "room",
      post: "p1",
      text: "Mine!",
    });
    await waitFor(() => {
      expect(editor).not.toBeInTheDocument();
    });
    expect(field()).toHaveValue("A draft");
  });

  it("keeps what was typed when it could not be saved", async () => {
    const room = open([mine], { log: EDITS });
    room.run.mockRejectedValueOnce(new Error("refused"));
    await choose(room, "Mine", "Edit");
    const editor = screen.getByRole("form", { name: "Editing message" });
    const field = within(editor).getByRole("textbox");
    await room.user.type(field, "!{Enter}");
    await waitFor(() => {
      expect(editor).toHaveAttribute("aria-busy", "false");
    });
    expect(field).toHaveValue("Mine!");
    // Escape leaves the post as it was.
    await room.user.type(field, "{Escape}");
    expect(editor).not.toBeInTheDocument();
    expect(room.run).toHaveBeenCalledOnce();
  });

  it("deletes only after saying what that does", async () => {
    const room = open([mine], { log: EDITS });
    await choose(room, "Mine", "Delete");
    const dialog = within(screen.getByRole("dialog"));
    expect(
      dialog.getByText(
        "Deleted for everyone in this chat. Copies on other servers and in backups may remain.",
      ),
    ).toBeVisible();
    expect(room.run).not.toHaveBeenCalled();
    await room.user.click(dialog.getByRole("button", { name: "Delete" }));
    expect(room.run).toHaveBeenCalledExactlyOnceWith({
      op: "delete",
      room: "room",
      post: "p1",
    });
  });

  it("offers only what the user may do", async () => {
    const { user, log } = open(
      [
        entry(1, "Kai's"),
        entry(2, "My bot's", {
          author: "lea",
          authorBot: 1,
          step: "reply",
          answers: "p1",
        }),
      ],
      { log: EDITS },
    );
    const names = async (text: string) => {
      await user.pointer({
        keys: "[MouseRight]",
        target: log().getByText(text),
      });
      const items = await screen.findAllByRole("menuitem");
      const quick = screen.getAllByRole("menuitemcheckbox");
      await user.keyboard("{Escape}");
      return [...quick, ...items].map(
        (item) => item.getAttribute("aria-label") ?? item.textContent,
      );
    };
    const theirs = await names("Kai's");
    expect(theirs).toEqual(expect.arrayContaining(["Heart", "More emoji"]));
    expect(theirs).not.toContain("Edit");
    expect(theirs).not.toContain("Delete");
    const bots = await names("My bot's");
    expect(bots).toContain("Delete");
    expect(bots).not.toContain("Edit");
  });

  it("says whose server is too old instead of doing it", async () => {
    const room = open([mine], { log: { behind: ["kai"] } });
    await choose(room, "Mine", "Edit");
    expect(
      await screen.findByText(/The Croffle server of Kai needs an update/u),
    ).toBeVisible();
    expect(
      screen.queryByRole("form", { name: "Editing message" }),
    ).not.toBeInTheDocument();
  });

  it("shows a deleted post as one that nothing can be done with", async () => {
    const { user, log } = open(
      [
        entry(1, "", { deleted: true }),
        entry(2, "I agree", { author: "lea", quote: "p1" }),
      ],
      { log: EDITS },
    );
    const post = within(log().getByRole("article", { name: "Kai" }));
    expect(post.queryByRole("button")).not.toBeInTheDocument();
    await user.pointer({
      keys: "[MouseRight]",
      target: post.getByText("Deleted message"),
    });
    expect(screen.queryByRole("menuitem")).not.toBeInTheDocument();
    expect(log().getByRole("article", { name: "You" })).toHaveTextContent(
      "Deleted message",
    );
  });

  it("adds and takes back reactions, and tells whose they are", async () => {
    const room = open(
      [
        entry(1, "Party?", {
          edited: true,
          reactions: [
            { emoji: "👍", by: ["lea", "ben"] },
            { emoji: "🎉", by: ["kai"] },
          ],
        }),
      ],
      { log: EDITS },
    );
    const { user, log, run, onReact, show } = room;
    expect(log().getByText("edited")).toBeVisible();
    await user.click(
      log().getByRole("button", { name: "Thumbs up, 2 people: You and Ben" }),
    );
    expect(onReact).toHaveBeenLastCalledWith("p1", "👍", false);
    // From the press on, and only that one: nothing else waits for it.
    expect(
      log().getByRole("button", { name: "Thumbs up, 1 person: Ben" }),
    ).toHaveAttribute("aria-pressed", "false");
    expect(run).not.toHaveBeenCalled();
    await choose(room, "Party?", "Heart");
    expect(onReact).toHaveBeenLastCalledWith("p1", "❤️", true);
    // The log has them, with one of a bot.
    show([
      entry(1, "Party?", {
        reactions: [
          { emoji: "👍", by: ["ben"] },
          { emoji: "🎉", by: ["kai"] },
          { emoji: "❤️", by: ["lea"] },
          { emoji: "🫡", by: [`${KAI.id}:2`] },
        ],
      }),
    ]);
    expect(
      log().getByRole("button", { name: "Heart, 1 person: You" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      log().getByRole("button", { name: /^🫡, 1 person: Scout/u }),
    ).toBeVisible();
    await choose(room, "Party?", "Who reacted");
    expect(screen.getByRole("dialog")).toHaveTextContent("Kai");
  });

  it("keeps to the emoji that an older server here knows, and says so", async () => {
    const room = open([entry(1, "Party?")], { log: EDITS });
    await choose(room, "Party?", "More emoji");
    const dialog = screen.getByRole("dialog", { name: "Choose an emoji" });
    expect(
      await within(dialog).findByText(/^Other emoji work once/u, undefined, {
        timeout: 20_000,
      }),
    ).toBeVisible();
    const offered = within(dialog).getAllByRole("button");
    expect(offered).toHaveLength(8);
    await room.user.click(
      within(dialog).getByRole("button", { name: "folded hands" }),
    );
    expect(room.onReact).toHaveBeenCalledExactlyOnceWith("p1", "🙏", true);
  }, 30_000);

  it("offers to send again an edit that another server did not take", async () => {
    const { user, run } = open([mine], {
      log: {
        ...EDITS,
        pending: [
          {
            id: "change",
            kind: "edit",
            of: "p1",
            text: "Mine!",
            state: "not_sent",
          },
        ],
      },
    });
    await user.click(screen.getByRole("button", { name: /send again/iu }));
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "resend",
      room: "room",
      id: "change",
    });
  });
});

describe("a post on its way", () => {
  const pending = (state: "sending" | "not_sent") => ({
    pending: [{ id: "new", kind: "message" as const, text: "See you", state }],
  });

  it("stays the same element until the room has it", async () => {
    const { user, field, log, show } = open([entry(1, "Hello")]);
    await user.type(field(), "See you{Enter}");
    const row = log().getByText("See you").closest("li");
    show([entry(1, "Hello")], pending("sending"));
    show(
      [entry(1, "Hello"), entry(2, "See you", { id: "new", author: "lea" })],
      { pending: [] },
    );
    expect(log().getAllByText("See you")).toHaveLength(1);
    expect(log().getByText("See you").closest("li")).toBe(row);
  });

  it("says that it was not sent, and sends it again", async () => {
    const { user, log, run } = open([entry(1, "Hello")], {
      log: pending("not_sent"),
    });
    expect(log().getByText("See you")).toBeVisible();
    await user.click(screen.getByRole("button", { name: /send again/iu }));
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "resend",
      room: "room",
      id: "new",
    });
  });

  it("goes back to the field, or away, on request", async () => {
    const { user, log, run, field, show } = open([entry(1, "Hello")], {
      log: pending("not_sent"),
    });
    await user.pointer({
      keys: "[MouseRight]",
      target: log().getByText("See you"),
    });
    await user.click(await screen.findByRole("menuitem", { name: /edit/iu }));
    expect(field()).toHaveValue("See you");
    await waitFor(() => {
      expect(run).toHaveBeenCalledExactlyOnceWith({
        op: "discard",
        room: "room",
        id: "new",
      });
    });
    show([entry(1, "Hello")], { pending: [] });
    expect(log().queryByText("See you")).not.toBeInTheDocument();
  });
});

describe("who has read a post", () => {
  const waiting = () =>
    within(screen.getByRole("article", { name: "You" })).queryByRole("button", {
      name: /n’t read this/u,
    });

  it("counts those it was there for, as they read it", () => {
    const { hear } = open(
      [entry(1, "One"), entry(2, "Two", { author: "lea" })],
      {
        members: [
          LEA,
          KAI,
          BEN,
          person("ida", "Ida", { joined_after: 2 }),
          person("sam", "Sam", { left_after: 2 }),
        ],
        log: { reads: new Map([["kai", 1]]) },
      },
    );
    expect(waiting()).toHaveTextContent("2");
    hear({ kind: "read", room: "room", author: "kai", seq: 2 });
    expect(waiting()).toHaveTextContent("1");
    hear({ kind: "read", room: "room", author: "ben", seq: 2 });
    expect(waiting()).not.toBeInTheDocument();
  });

  it("tells who did, who did not, and whose server does not say", async () => {
    const { user } = open([entry(1, "One", { author: "lea" })], {
      // Another Kai, whose server is older: only the ID tells them apart.
      members: [LEA, KAI, BEN, person("ida", "Kai")],
      log: { reads: new Map([["kai", 1]]), behind: ["ida"] },
    });
    const button = waiting();
    if (button === null) throw new Error("No count");
    await user.click(button);
    const dialog = within(screen.getByRole("dialog"));
    const list = (name: string) =>
      dialog.getByRole("list", { name }).textContent;
    expect(list("Read")).toContain("Kai");
    expect(list("Not read yet")).toContain("Ben");
    expect(dialog.getByText(/Not known for Kai \(2\)/u)).toBeVisible();
  });
});

describe("typing", () => {
  it("shows whoever types until their post is there", () => {
    const { hear, show } = open([entry(1, "Hello")]);
    hear({ kind: "typing", room: "room", author: "kai" });
    expect(screen.getByText("Kai is typing…")).toBeVisible();
    show([entry(1, "Hello"), entry(2, "Here")]);
    expect(screen.queryByText("Kai is typing…")).not.toBeInTheDocument();
  });

  it("is told to the others only where every server passes it on", async () => {
    const first = open([entry(1, "Hello")]);
    await first.user.type(first.field(), "a");
    expect(first.onTyping).toHaveBeenCalled();
  });

  it("is not told to older servers", async () => {
    const { user, field, onTyping } = open([entry(1, "Hello")], {
      log: { can: new Set(["room_log"]) },
    });
    await user.type(field(), "a");
    expect(onTyping).not.toHaveBeenCalled();
  });

  it("is not told in a private chat with a friend's bot, which says what the friend learns", async () => {
    const { user, field, onTyping } = open([], {
      members: [person("lea", "Lea"), KAI],
      direct: true,
    });
    expect(
      screen.getByText(/^Your friend may learn what this is about/u),
    ).toBeVisible();
    await user.type(field(), "a");
    expect(onTyping).not.toHaveBeenCalled();
  });
});

describe("images and files", () => {
  const FILES = { can: new Set(["room_log", "live", "files"] as const) };
  const notes = { name: "notes.txt", type: "text", size: 5 };
  const chosen = {
    dataTransfer: {
      files: [new File(["hello"], "notes.txt")],
      types: ["Files"],
      dropEffect: "none",
    },
  };

  it("go with a message, also alone, and stay one post once it is there", async () => {
    const { user, run, log, show } = open([entry(1, "Hello")], { log: FILES });
    fireEvent.drop(screen.getByRole("log"), chosen);
    expect(
      await screen.findByRole("button", { name: "Remove notes.txt" }),
    ).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Send message" }));
    await waitFor(() => {
      expect(run).toHaveBeenCalledWith(
        expect.objectContaining({
          op: "send",
          text: "",
          image_ids: [],
          file_ids: ["2".repeat(32)],
        }),
      );
    });
    expect(screen.queryByRole("button", { name: /^Remove/u })).toBeNull();
    expect(log().getByText("notes.txt")).toBeVisible();
    show(
      [
        entry(1, "Hello"),
        entry(2, "", {
          author: "lea",
          files: [{ id: "f".repeat(32), ...notes }],
        }),
      ],
      FILES,
    );
    expect(log().getAllByText("notes.txt")).toHaveLength(1);
  });

  it("come back to the field when the message is refused", async () => {
    const { user, run } = open([entry(1, "Hello")], { log: FILES });
    run.mockRejectedValue(new Error("refused"));
    fireEvent.drop(screen.getByRole("log"), chosen);
    await screen.findByRole("button", { name: "Remove notes.txt" });
    await user.click(screen.getByRole("button", { name: "Send message" }));
    expect(
      await screen.findByRole("button", { name: "Remove notes.txt" }),
    ).toBeVisible();
  });

  it("are not taken while someone's server is older, and it says whose", () => {
    open([entry(1, "Hello")], {
      log: { can: new Set(["room_log"]), behind: ["ben"] },
    });
    fireEvent.drop(screen.getByRole("log"), chosen);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Images and files can’t be sent here yet. The Croffle server of Ben needs an update first.",
    );
    expect(screen.queryByText("notes.txt")).toBeNull();
  });

  it("have a name before they are there, and quote as what they are", () => {
    const { log } = open([
      entry(1, "", {
        id: "sent",
        files: [
          { id: "1".repeat(32), type: "image/png", size: 9, image: true },
          { id: "2".repeat(32), ...notes },
        ],
      }),
      entry(2, "Nice", { author: "ben", quote: "sent" }),
    ]);
    expect(log().getByRole("group", { name: "1 image" })).toBeVisible();
    expect(log().getByText("notes.txt")).toBeVisible();
    expect(log().getByText("1 image, 1 file")).toBeVisible();
  });
});

describe("the answer of the user's own bot while it is written", () => {
  const asked = entry(1, "Lunch?", {
    id: "asked",
    author: "kai",
    to: "lea",
    toBot: 1,
  });
  const signal = { room: "room", question: "asked", author: "lea", bot: 1 };
  const posted = (seq: number, text: string) =>
    entry(seq, text, {
      author: "lea",
      authorBot: 1,
      step: "reply",
      answers: "asked",
    });
  const dots = () => document.querySelector('[data-slot="reply-waiting"]');

  it("shows the dots of every chat, grows, and becomes its post", async () => {
    const { hear, log, show } = open([asked]);
    expect(log().getByText(/Waiting for/u)).toBeVisible();
    hear({ kind: "part", ...signal, at: 0, text: "" });
    expect(dots()).toBeVisible();
    expect(
      log()
        .getByText(/replying/u)
        .closest("article"),
    ).toHaveAccessibleName(/Echo/u);
    expect(log().queryByText(/Waiting for/u)).not.toBeInTheDocument();
    hear({ kind: "part", ...signal, at: 0, text: "At noon" });
    const row = (await log().findByText("At noon")).closest("li");
    expect(dots()).toBeNull();
    show([asked, posted(2, "At noon, by the river")]);
    const whole = await log().findByText("At noon, by the river");
    expect(whole.closest("li")).toBe(row);
    expect(log().queryByText("At noon")).not.toBeInTheDocument();
    expect(log().queryByText(/replying/u)).not.toBeInTheDocument();
  });

  it("goes when nothing comes of it", () => {
    const { hear, log } = open([asked]);
    hear({ kind: "part", ...signal, at: 0, text: "At noon" });
    hear({ kind: "gone", ...signal });
    expect(log().queryByText("At noon")).not.toBeInTheDocument();
    expect(log().getByText(/Waiting for/u)).toBeVisible();
  });

  it("lists what the bot did for it, until there is a post of it", async () => {
    const { user, hear, log, show } = open([asked]);
    const work = (
      call: number,
      tool: string,
      status: "running" | "ok" | "error",
    ) => {
      hear({ kind: "work", ...signal, call, tool, status });
    };
    work(1, "/doc", "running");
    expect(dots()).toBeVisible();
    await user.click(log().getByTitle(/^1 tool call/u));
    expect(log().getByText("Using documents…")).toBeVisible();
    work(1, "/doc", "ok");
    work(2, "/run", "error");
    work(3, "/newer", "running");
    expect(log().getByText("Used documents")).toBeVisible();
    expect(log().getByText("Couldn't run a command")).toBeVisible();
    expect(log().getByText("Running action…")).toBeVisible();
    hear({ kind: "part", ...signal, at: 0, text: "At noon" });
    expect(log().getByText("Used documents")).toBeVisible();
    show([asked, posted(2, "At noon")]);
    expect(await log().findByText("At noon")).toBeVisible();
    expect(log().queryByTitle(/tool call/u)).not.toBeInTheDocument();
  });

  it("is never shown of a friend's bot, whose answer comes as a whole", () => {
    const question = entry(1, "Lunch?", {
      id: "asked",
      author: "lea",
      to: "kai",
    });
    const theirs = { ...signal, author: "kai", bot: 9 };
    const { hear, log, show } = open([question]);
    hear({ kind: "part", ...theirs, at: 0, text: "" });
    hear({ kind: "work", ...theirs, call: 1, tool: "/web", status: "ok" });
    hear({ kind: "part", ...theirs, at: 0, text: "At no" });
    expect(dots()).toBeNull();
    expect(log().queryByText("At no")).not.toBeInTheDocument();
    expect(log().queryByTitle(/tool call/u)).not.toBeInTheDocument();
    expect(log().getByText(/Waiting for/u)).toHaveTextContent("Scout");
    show([
      question,
      entry(2, "At noon", { authorBot: 9, step: "reply", answers: "asked" }),
    ]);
    expect(log().getByText("At noon")).toBeVisible();
  });
});

describe("the question over the answer of a bot", () => {
  const long = "Where do we meet, and when is the best time for all?";
  const ask = (seq: number, id: string, toBot: number, batch = "") =>
    entry(seq, `**${long}**\n\nPlease`, {
      id,
      author: "kai",
      to: "lea",
      toBot,
      batch,
    });
  const reply = (seq: number, answers: string, authorBot = 1) =>
    entry(seq, `Answer ${String(seq)}`, {
      author: "lea",
      authorBot,
      step: "reply",
      answers,
    });
  const quotes = () => screen.queryAllByRole("button", { name: /asked:/u });

  it("is left out right below it, and else is one line that leads to it", async () => {
    const { user } = open([
      ask(1, "q", 1),
      reply(2, "q"),
      ask(3, "later", 1),
      entry(4, "I can drive", { author: "ben" }),
      reply(5, "later"),
    ]);
    const [quote, ...others] = quotes();
    expect(others).toHaveLength(0);
    expect(quote).toHaveTextContent(`Kai asked: ${long} Please`);
    expect(quote?.closest("article")).toHaveTextContent("Answer 5");
    if (quote !== undefined) await user.click(quote);
    expect(document.querySelector("[aria-current]")).toHaveTextContent(
      "Where do we meet",
    );
  });

  it("counts a question to several bots as one message", () => {
    open([
      ask(1, "a", 1, "a"),
      ask(2, "b", 2, "a"),
      reply(3, "a"),
      reply(4, "b", 2),
    ]);
    expect(quotes()).toHaveLength(1);
    expect(quotes()[0]?.closest("article")).toHaveTextContent("Answer 4");
  });

  it("is asked of the engine where what is above is not loaded", async () => {
    const posts = vi.fn(() => Promise.resolve([ask(1, "q", 1)]));
    const answer = reply(60, "q");
    // The live log begins with the answer, and nothing else can be read.
    const more = {
      tail: 150n,
      history: () => Promise.reject(new Error("offline")),
    };
    for (const below of [true, false]) {
      const adjacent = vi.fn(() =>
        Promise.resolve(new Set(below ? ["p60"] : [])),
      );
      const { unmount } = open([answer, entry(61, "Thanks")], {
        posts,
        also: { ...more, adjacent },
      });
      await waitFor(() => {
        expect(adjacent).toHaveBeenCalledWith(BigInt(SESSION), ["p60"]);
      });
      await waitFor(() => {
        expect(quotes()).toHaveLength(below ? 0 : 1);
      });
      unmount();
    }
  });

  it("is left out once it is deleted", () => {
    open([
      entry(1, "", { id: "q", author: "kai", to: "lea", deleted: true }),
      entry(2, "Hi", { author: "ben" }),
      reply(3, "q"),
    ]);
    expect(quotes()).toHaveLength(0);
  });
});

describe("naming one of the user's chats to friends", () => {
  it("sends the title chosen with its ID, and nothing else of it", async () => {
    const { user, field, run, log } = open([entry(1, "Hello")]);
    await user.type(field(), "As in #launch");
    expect(screen.getByRole("listbox", { name: "Chats" })).toHaveTextContent(
      "Launch plan",
    );
    await user.keyboard("{Enter}");
    expect(field()).toHaveValue("As in #Launch plan ");
    expect(run).not.toHaveBeenCalled();
    await user.keyboard("{Enter}");
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "send",
      room: "room",
      target: null,
      text: "As in #[43:Launch plan] ",
      via_bot: false,
    });
    expect(log().getByRole("link", { name: "#Launch plan" })).toBeVisible();
  });

  it("asks a bot only where one is named, whatever a title holds", async () => {
    const { user, field, run } = open([entry(1, "Hello")]);
    await user.type(field(), "#food{Enter}{Enter}");
    expect(run).toHaveBeenLastCalledWith(
      expect.objectContaining({
        target: null,
        text: "#[45:Food %40Ada %5B50%25%5D %231] ",
      }),
    );
  });

  it("highlights nobody where no bot is, and a press on a chat asks none", async () => {
    const alone = open([entry(1, "Hello")], {
      members: [BEN, person("lea", "Lea")],
    });
    await alone.user.type(alone.field(), "@all see #launch{Enter}");
    expect(
      [...document.querySelectorAll(".mention-highlight")].map(
        (mark) => mark.textContent,
      ),
    ).toEqual(["#Launch plan"]);
    alone.unmount();

    const { user, field } = open([entry(1, "Hello")]);
    await user.type(field(), "@Scout see #launch{Enter}");
    const marks = [...document.querySelectorAll(".mention-highlight")];
    const at = (name: string) => {
      for (const mark of marks) {
        const rect =
          mark.textContent === name
            ? [{ left: 0, right: 9, top: 0, bottom: 9 }]
            : [];
        vi.spyOn(mark, "getClientRects").mockReturnValue(
          rect as unknown as DOMRectList,
        );
      }
      fireEvent.click(field(), { clientX: 5, clientY: 5 });
    };
    at("#Launch plan");
    expect(screen.queryByRole("group", { name: /^Ask @/u })).toBeNull();
    at("@Scout");
    expect(screen.getByRole("group", { name: /^Ask @/u })).toBeVisible();
  });

  it("opens only chats that the user named, not by an ID of someone else", () => {
    const text = "See #[43:Launch plan]";
    const { log } = open([
      entry(1, text),
      entry(2, text, { author: "lea", authorBot: 1 }),
      entry(3, text, { author: "lea" }),
    ]);
    expect(log().getAllByText("#Launch plan")).toHaveLength(3);
    expect(log().getByRole("link").closest("article")).toHaveAccessibleName(
      "You",
    );
  });

  it("goes on with them as a post is edited", async () => {
    const { user, run, log } = open(
      [entry(1, "See #[43:Launch plan]", { author: "lea" })],
      { log: { can: new Set(["room_log", "live", "edits"]) } },
    );
    await user.pointer({
      keys: "[MouseRight]",
      target: log().getByText(/^See/u),
    });
    await user.click(await screen.findByRole("menuitem", { name: "Edit" }));
    const editor = screen.getByRole("textbox");
    expect(editor).toHaveValue("See #Launch plan");
    await user.type(editor, " and #주말{Enter}{Enter}");
    expect(run).toHaveBeenCalledExactlyOnceWith({
      op: "edit",
      room: "room",
      post: "p1",
      text: "See #[43:Launch plan] and #[42:주말 여행] ",
    });
  });
});
