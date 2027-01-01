import { create, type MessageInitShape } from "@bufbuild/protobuf";

import type { ChatEvent, ChatRoom, RoomSignal } from "../features/connection";
import { PostSchema } from "../generated/croffle/v1/envelope_pb";
import { LAKE, named, PLAN } from "./media";
import {
  ASKING_CHAT,
  FAR_OFFER,
  NEAR_OFFER,
  answerFriendAsk,
  askingLog,
  friendAsks,
  words,
} from "./friendAsks";

/**
 * Design preview only: friend and group chats whose posts are in the fixture
 * log, answered from memory as the engine would. In "Launch day" Rowan's bot
 * answers a question while the preview is open; posts sent there are read by
 * the others, and questions to bots answered. "Reading club" waits for an
 * older server, and "Fern" is a private chat with a friend's bot.
 */

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const LOADED = Date.now();

/** The account of the user here, as in inbox.ts. */
const ME = "0c5e8b17d2f94a6e9b30f1a7c8d24e65";
const NOOR = "5b2f0d9e41c7483fa6e1d08c93b7f214";
const ROWAN = "e1b7a4c05d3f4826b9c2f07d6a8e1354";
const IVY = "3c9d1e6fb8024a57a0f3d5c7e2b94681";
const SAM = "b84f2a7ec1d94306852b0e9f7c3da615";

const LAUNCH = "4e7b19c2d5a84f03b6c1e8f20d9a7c35";
const CLUB = "8d3f60a1c7e24b95a2f4d8b1c06e9375";
const PRIVATE = "f5a2c8e714b94d60937bd1e6a08c42f9";

/** The bots of the user there are Juniper and Maple of the fixtures. */
const JUNIPER = 1;
const MAPLE = 2;
/** Rowan has one bot, whose number nobody else sees. */
const FERN = 7;

const LAUNCH_CHAT = 200;
const CLUB_CHAT = 201;
const PRIVATE_CHAT = 202;

const ROOM_IDS: ReadonlyMap<string, number> = new Map([
  [LAUNCH, LAUNCH_CHAT],
  [CLUB, CLUB_CHAT],
  [PRIVATE, PRIVATE_CHAT],
]);

const chat = (id: number, title: string): ChatRoom => ({
  id,
  title,
  botId: 0,
  members: [],
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
});

export const ROOM_CHATS: readonly ChatRoom[] = [
  { ...chat(LAUNCH_CHAT, "Launch day"), room: LAUNCH },
  { ...chat(CLUB_CHAT, "Reading club"), room: CLUB },
  { ...chat(PRIVATE_CHAT, "Fern"), room: PRIVATE },
  { ...chat(ASKING_CHAT, words.title), botId: JUNIPER },
];

/** An entry of a room in the fixture log. */
export type RoomDraft = Pick<
  ChatEvent,
  "kind" | "sessionId" | "text" | "createdAtMs" | "post"
> &
  Partial<Pick<ChatEvent, "botId" | "imageCount" | "fileCount">>;

type Fields = Omit<MessageInitShape<typeof PostSchema>, "$typeName" | "id"> & {
  readonly id?: string;
};

let made = 0;
function newId(): string {
  made += 1;
  return made.toString(16).padStart(32, "a0");
}

const KINDS: Readonly<Record<string, string>> = {
  note: "post_note",
  edit: "post_edit",
  delete: "post_delete",
  react: "post_react",
};

function draft(
  sessionId: number,
  text: string,
  at: number,
  { id = newId(), step = "message", ...fields }: Fields,
): RoomDraft {
  const { files = [] } = fields;
  const images = files.filter(({ image }) => image).length;
  return {
    kind: KINDS[step] ?? "post",
    sessionId: BigInt(sessionId),
    text,
    createdAtMs: BigInt(at),
    imageCount: images,
    fileCount: files.length - images,
    post: create(PostSchema, { id, step, ...fields }),
  };
}

type Line = readonly [ago: number, text: string, fields: Fields];

const HOTFIX = "91c4e0b7a25d4f38860fd3b1c7e9a542";
const SHARED = "27d8f1a3c60b4e95b7a2e4d09c5f8136";
const OFFER = "c50e7b92d1f84a63a9e6b0d83f17c24e";
const CONFIRM = "6fb3d20c98e7415ab1d5c7f4093ae862";
const CHECK = "d2a96e41f7b34c08915ec0b38d7fa426";

const LINES: ReadonlyMap<number, readonly Line[]> = new Map<
  number,
  readonly Line[]
>([
  [
    LAUNCH_CHAT,
    [
      [DAY + 50 * MINUTE, "Tomorrow at 10 we go live.", { author: NOOR }],
      [
        DAY + 49 * MINUTE,
        "Is everyone around in the morning?",
        { author: NOOR },
      ],
      [DAY + 40 * MINUTE, "I'm there from 9.", { author: ME }],
      [
        DAY + 35 * MINUTE,
        '{"title":true,"from":"Noor, Rowan, Sam","to":"Launch day"}',
        { author: NOOR, step: "note" },
      ],
      [DAY + 30 * MINUTE, "I'll sit this one out, good luck!", { author: SAM }],
      [
        58 * MINUTE,
        "Is everything ready on your side?",
        { id: HOTFIX, author: ME, to: ME, toBot: 1n, batch: SHARED },
      ],
      [
        58 * MINUTE,
        "Is everything ready on your side?",
        { id: SHARED, author: ME, to: ME, toBot: 2n, batch: SHARED },
      ],
      [
        57 * MINUTE,
        "Yes. The backup ran at 23:00, and all 48 site checks pass.",
        { author: ME, authorBot: 1n, step: "reply", answers: HOTFIX },
      ],
      [
        56 * MINUTE,
        "The release note is ready. I kept it to three sentences:\n\n1. What is new\n2. Whom it helps\n3. Where to start",
        { author: ME, authorBot: 2n, step: "reply", answers: SHARED },
      ],
      [
        40 * MINUTE,
        "Then let's keep the time.",
        { author: ROWAN, quote: HOTFIX },
      ],
      [
        38 * MINUTE,
        "Who can look after support in the first hour?",
        { id: OFFER, author: NOOR },
      ],
      [
        30 * MINUTE,
        "I can, until noon.",
        {
          author: IVY,
          quote: OFFER,
          edited: true,
          reactions: [
            { emoji: "👍", by: [ME, NOOR, `${ROWAN}:${String(FERN)}`] },
            { emoji: "🙏", by: [ROWAN] },
          ],
        },
      ],
      [20 * MINUTE, "", { author: ROWAN, deleted: true }],
      [
        12 * MINUTE,
        "[withheld: credential-shaped text]",
        { id: CONFIRM, author: ROWAN },
      ],
      [
        9 * MINUTE,
        "Perfect. I'll send the invitation at 9:55.",
        {
          author: ME,
          edited: true,
          reactions: [{ emoji: "🎉", by: [IVY] }],
        },
      ],
      [
        9 * MINUTE,
        "This is the picture for the invitation, and the plan.",
        { author: IVY, files: named([LAKE], [PLAN]) },
      ],
      [8 * MINUTE, "", { author: NOOR, files: named(["5d".repeat(16)], []) }],
      [
        8 * MINUTE,
        words.near,
        { id: "ad".repeat(16), author: ME, to: ROWAN, toBot: BigInt(FERN) },
      ],
      [
        7 * MINUTE,
        words.offer,
        {
          id: NEAR_OFFER,
          author: ROWAN,
          authorBot: BigInt(FERN),
          step: "offer",
          answers: "ad".repeat(16),
        },
      ],
      [
        MINUTE,
        "Which pages are the slowest right now?",
        { id: CHECK, author: NOOR, to: ROWAN, toBot: BigInt(FERN) },
      ],
    ],
  ],
  [
    CLUB_CHAT,
    [
      [2 * DAY, "Next up: the lighthouse book.", { author: IVY }],
      [2 * DAY - 5 * MINUTE, "I started it on the train!", { author: ME }],
    ],
  ],
  [
    PRIVATE_CHAT,
    [
      [
        3 * 60 * MINUTE,
        "Can you suggest a name for a small bakery?",
        { id: "ab".repeat(16), author: ME, to: ROWAN, toBot: BigInt(FERN) },
      ],
      [
        3 * 60 * MINUTE - 20_000,
        "How about “First Batch”? It says fresh and early.",
        {
          author: ROWAN,
          authorBot: BigInt(FERN),
          step: "reply",
          answers: "ab".repeat(16),
        },
      ],
      [
        6 * MINUTE,
        words.question,
        { id: "ac".repeat(16), author: ME, to: ROWAN, toBot: BigInt(FERN) },
      ],
      [
        5 * MINUTE,
        words.offer,
        {
          id: FAR_OFFER,
          author: ROWAN,
          authorBot: BigInt(FERN),
          step: "offer",
          answers: "ac".repeat(16),
        },
      ],
    ],
  ],
]);

/** Every post the rooms begin with, each numbered in its room. */
export const ROOM_POSTS: readonly RoomDraft[] = [
  ...[...LINES].flatMap(([session, lines]) =>
    lines.map(([ago, text, fields], index) =>
      draft(session, text, LOADED - ago, {
        ...fields,
        roomSeq: BigInt(index + 1),
      }),
    ),
  ),
  ...askingLog(PRIVATE),
];

/** What the engine asks about offers of a friend's bot. */
export const friendCards = () =>
  friendAsks(PRIVATE, LAUNCH_CHAT).map((card) =>
    card.offer === NEAR_OFFER ? { ...card, room: LAUNCH } : card,
  );

export const answerFriendCard = (body: string) =>
  demo !== null && answerFriendAsk(demo, LAUNCH_CHAT, body);

/** The preview's state, as far as its rooms need it. */
export interface RoomsDemo {
  readonly chats: () => readonly ChatRoom[];
  readonly events: () => readonly ChatEvent[];
  readonly add: (drafts: readonly RoomDraft[]) => void;
  readonly rename: (chat: number, title: string) => void;
}

let demo: RoomsDemo | null = null;
const listeners = new Set<(signal: RoomSignal | null) => void>();
const timers = new Set<number>();
let started = false;

function later(ms: number, done: () => void) {
  const timer = window.setTimeout(() => {
    timers.delete(timer);
    done();
  }, ms);
  timers.add(timer);
}

/** Answers for `shown` until the returned function is called. */
export function connectRooms(shown: RoomsDemo): () => void {
  demo = shown;
  return () => {
    if (demo !== shown) return;
    demo = null;
    started = false;
    for (const timer of timers) window.clearTimeout(timer);
    timers.clear();
  };
}

const tell = (signal: RoomSignal) => {
  for (const listener of listeners) listener(signal);
};

/** What the engine tells of the rooms while the preview is open. */
export const roomSignals = {
  subscribe: (listener: (signal: RoomSignal | null) => void) => {
    listeners.add(listener);
    if (!started) {
      started = true;
      later(1500, () => {
        write(LAUNCH, CHECK, ROWAN, FERN, SLOW_PAGES);
        for (let at = 0; at < 24_000; at += 3000)
          later(at, () => {
            tell({ kind: "typing", room: LAUNCH, author: NOOR });
          });
      });
    }
    return () => {
      listeners.delete(listener);
    };
  },
};

const SLOW_PAGES =
  "Two pages stand out. The gallery takes 2.4 seconds, mostly for its first image, and the price list 1.9 seconds because it loads every currency at once. Everything else is there in under a second.";

const session = (room: string) => ROOM_IDS.get(room) ?? 0;

const last = (room: string): number =>
  Number(
    demo
      ?.events()
      .findLast(({ sessionId }) => sessionId === BigInt(session(room)))?.post
      ?.roomSeq ?? 0n,
  );

function post(room: string, text: string, fields: Fields) {
  demo?.add([
    draft(session(room), text, Date.now(), {
      ...fields,
      roomSeq: BigInt(last(room) + 1),
    }),
  ]);
}

/** A bot of `author` writes `text` to `question` word by word, then posts it. */
function write(
  room: string,
  question: string,
  author: string,
  bot: number,
  text: string,
) {
  const words = text.split(/(?<= )/u);
  let at = 0;
  words.forEach((word, index) => {
    later(2000 + index * 500, () => {
      tell({ kind: "part", room, question, author, bot, at, text: word });
      at += new TextEncoder().encode(word).length;
    });
  });
  tell({ kind: "part", room, question, author, bot, at: 0, text: "" });
  later(2500 + words.length * 500, () => {
    post(room, text, {
      author,
      authorBot: BigInt(bot),
      step: "reply",
      answers: question,
    });
  });
}

const person = (id: string, name: string, bot: string | null = null) => ({
  id,
  name,
  bot,
  allow_bots: false,
});

/** The rooms as the engine lists them beside their posts in the log. */
export function roomHeads(): readonly unknown[] {
  const head = (
    id: string,
    host: string,
    members: readonly unknown[],
    fields: object = {},
  ) => {
    const entry = demo?.chats().find(({ room }) => room === id);
    if (entry === undefined) return [];
    return [
      {
        local: true,
        me: ME,
        bot_id: null,
        revision: 1,
        room: { id, title: entry.title, host, status: "active", members },
        session: entry.id,
        last_seq: last(id),
        reads: {},
        named: true,
        can: ["room_log", "live", "files", "edits", "reactions"],
        behind: [],
        pending: [],
        ...fields,
      },
    ];
  };
  const seq = last(LAUNCH);
  return [
    ...head(
      LAUNCH,
      NOOR,
      [
        {
          ...person(ME, "Alex"),
          bots: [
            { id: JUNIPER, name: "Juniper", allow_bots: false },
            { id: MAPLE, name: "Maple", allow_bots: false },
          ],
        },
        person(NOOR, "Noor"),
        person(ROWAN, "Rowan", "Fern"),
        { ...person(IVY, "Ivy"), joined_after: 9 },
        { ...person(SAM, "Sam"), left_after: 5 },
      ],
      { reads: { [NOOR]: seq, [ROWAN]: Math.min(seq, 15), [IVY]: 12 } },
    ),
    ...head(CLUB, IVY, [person(ME, "Alex"), person(IVY, "Ivy")], {
      can: [],
      behind: [IVY],
      pending: [
        {
          id: "cd".repeat(16),
          text: "Shall we meet on Sunday?",
          state: "not_sent",
        },
      ],
    }),
    ...head(
      PRIVATE,
      ROWAN,
      [person(ME, "Alex"), person(ROWAN, "Rowan", "Fern")],
      { room: roomOf(PRIVATE, "Fern") },
    ),
  ];
}

/** The private chat has its own rules, by which the page knows it. */
function roomOf(id: string, title: string) {
  return {
    id,
    title,
    host: ROWAN,
    status: "active",
    direct: true,
    members: [person(ME, "Alex"), person(ROWAN, "Rowan", "Fern")],
  };
}

interface Change {
  readonly op: string;
  readonly room: string;
  readonly text?: string;
  readonly title?: string;
  readonly target?: string | null;
  readonly target_bot?: number;
  readonly targets?: readonly {
    readonly user: string;
    readonly bot_id?: number;
  }[];
  readonly quote?: string;
  readonly image_ids?: readonly string[];
  readonly file_ids?: readonly string[];
  readonly post?: string;
  readonly emoji?: string;
  readonly on?: boolean;
}

/** The message at `cursor` of the preview. */
export const messageAt = (cursor: bigint) =>
  demo?.events().find((event) => event.cursor === cursor);

/** Applies a change to one of these rooms; undefined for any other. */
export function changeRoom(change: Change): unknown {
  const { op, room, text = "", title = "", quote = "" } = change;
  if (!ROOM_IDS.has(room)) return undefined;
  switch (op) {
    case "typing":
    case "fetch":
      return { ok: true };
    case "rename": {
      const from = demo?.chats().find((entry) => entry.room === room)?.title;
      demo?.rename(session(room), title);
      post(room, JSON.stringify({ title: true, from, to: title }), {
        author: ME,
        step: "note",
      });
      return { ok: true };
    }
    case "edit":
    case "delete":
    case "react": {
      const { post: of = "", emoji = "", on = false } = change;
      post(room, text, { author: ME, step: op, of, emoji, on });
      return { ok: true };
    }
    case "send":
      break;
    default:
      return Response.json({ error: "unavailable" }, { status: 503 });
  }
  const to =
    change.targets ??
    (typeof change.target === "string"
      ? [{ user: change.target, bot_id: change.target_bot }]
      : []);
  const batch = to.length > 1 ? newId() : "";
  const files = named(change.image_ids ?? [], change.file_ids ?? []);
  if (to.length === 0) post(room, text, { author: ME, quote, files });
  for (const [index, { user, bot_id: known }] of to.entries()) {
    const id = index === 0 && batch !== "" ? batch : newId();
    const bot = known ?? FERN;
    post(room, text, {
      id,
      author: ME,
      quote,
      batch,
      files: index === 0 ? files : [],
      to: user,
      toBot: BigInt(bot),
    });
    later(500, () => {
      write(room, id, user, bot, "Noted, I'll take care of it.");
    });
  }
  const seq = last(room);
  if (room === LAUNCH)
    later(1500, () => {
      tell({ kind: "read", room, author: ROWAN, seq });
    });
  return { ok: true };
}
