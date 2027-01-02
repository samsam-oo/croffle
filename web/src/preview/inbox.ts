import type { Answers, AskRequest } from "../features/chat/asking/types";
import type { Bot, ChatEvent, ChatRoom } from "../features/connection";
import type { Item, Sender } from "../features/inbox/api";
import { askedPrompt, askSummary, photoIds } from "./asks";
import { accountLinks } from "./links";
import { keep } from "./media";
import { answerFriendCard, changeRoom, friendCards, roomHeads } from "./rooms";

/**
 * Design preview only: what the Inbox lists, the question that waits in it,
 * and the people it names, answered from memory as the engine would. Chat
 * items point at events of the fixture log.
 */

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const LOADED = Date.now();

/** The open question of the chat "Rewrite the onboarding email". */
export const ASK = "3f9d2b7c5e1a48069cb4d7e2f0a61835";
const ASK_CHAT = 11;

const ME = "0c5e8b17d2f94a6e9b30f1a7c8d24e65";
const NOOR = "5b2f0d9e41c7483fa6e1d08c93b7f214";
const THEO = "92d7f3a05e8c4b61a0f4c7e2183b5d96";
const ROOM = "7ad04c1e96b24f5f8e3c0b9d5a71f268";
const MENTION = "a0c4e81b7d2f4936b5e8d1f07c3a9624";

/** The preview's state, as far as the Inbox needs it. */
export interface InboxDemo {
  readonly bots: () => readonly Bot[];
  readonly chats: () => readonly ChatRoom[];
  readonly events: () => readonly ChatEvent[];
  readonly add: (
    drafts: readonly {
      readonly kind: string;
      readonly sessionId: bigint;
      readonly text: string;
    }[],
  ) => void;
}

let demo: InboxDemo | null = null;

/** Answers for `shown` until the returned function is called. */
export function connectInbox(shown: InboxDemo): () => void {
  demo = shown;
  return () => {
    if (demo === shown) demo = null;
  };
}

const read = new Set<string>();
const resolved = new Set<string>();
let asking = true;
let theo: "incoming" | "friend" | null = "incoming";

function question(): AskRequest {
  return {
    request_id: ASK,
    session_id: String(ASK_CHAT),
    bot_id: "2",
    turn: "1",
    expires_at_ms: LOADED + DAY,
    prompt: askedPrompt() ?? {
      title: "When should the new email go out?",
      questions: [
        {
          id: "when",
          type: "single_select",
          title: "When should the new email go out?",
          options: [
            { id: "tonight", label: "Tonight" },
            { id: "tomorrow", label: "Tomorrow morning" },
            { id: "hold", label: "Not yet" },
          ],
        },
      ],
    },
  };
}

type Fields = Partial<Item> & Pick<Item, "body">;

/** An item of the chat `id` about its last event of the kind `event`. */
function chatItem(
  kind: Item["kind"],
  id: number,
  event: string,
  ago: number,
  { count = 1, read: seen = false, ...fields }: Fields,
): Item[] {
  const found = demo
    ?.events()
    .findLast(
      (entry) => entry.kind === event && entry.sessionId === BigInt(id),
    );
  const chat = demo?.chats().find((entry) => entry.id === id);
  if (found === undefined || chat === undefined) return [];
  const name =
    demo?.bots().find((entry) => BigInt(entry.id) === found.botId)?.name ?? "";
  return [
    {
      id: `${kind}:${String(found.cursor)}`,
      kind,
      title: `${chat.title} · ${name}`,
      at: LOADED - ago,
      count,
      read: seen,
      pending: false,
      session: String(id),
      cursor: String(found.cursor),
      room: null,
      target: null,
      sender: { kind: "bot", id: String(found.botId), name },
      chat: chat.title,
      unread: seen ? 0 : count,
      action: null,
      ...fields,
    },
  ];
}

/** An approval of the log, pending until it is decided there. */
function approval(id: number, target: string, ago: number): Item[] {
  const about = demo
    ?.events()
    .filter(({ approvalId }) => String(approvalId) === target);
  const pending =
    about?.some(({ kind }) => /^approval_(?:approved|denied)$/u.test(kind)) ===
    false;
  return chatItem("approval", id, "approval_requested", ago, {
    body: pending ? "Review the approval request." : "Request decided.",
    pending,
    target,
    action: pending ? (about[0]?.text ?? null) : null,
  });
}

/** An item that is about no chat with a bot. */
function other(
  item: Omit<
    Item,
    "count" | "unread" | "session" | "cursor" | "action" | "room" | "chat"
  > &
    Partial<Item>,
): Item {
  return {
    count: 1,
    unread: item.read ? 0 : 1,
    session: null,
    cursor: null,
    action: null,
    room: null,
    chat: null,
    ...item,
  };
}

const person = (id: string, name: string): Sender => ({
  kind: "person",
  id,
  name,
});

function items(): readonly Item[] {
  return [
    ...chatItem("question", ASK_CHAT, "ask_requested", 4 * MINUTE, {
      body: "When should the new email go out?",
      pending: asking,
      target: ASK,
    }),
    ...approval(1, "1", 9 * MINUTE),
    ...approval(7, "2", 12 * MINUTE),
    ...approval(20, "20", 25 * MINUTE),
    ...chatItem("failure", 17, "ai_failed", 48 * MINUTE, {
      body: "The bot reached a limit. Try again later or shorten the request.",
      pending: true,
    }),
    ...(theo === "incoming"
      ? [
          other({
            id: "friend:c1f60b7a3e2d4985bc07d4e9f1a82536",
            kind: "friend",
            title: "Theo",
            body: "@theo sent you a friend request.",
            at: LOADED - 70 * MINUTE,
            read: true,
            pending: true,
            target: THEO,
            sender: person(THEO, "Theo"),
          }),
        ]
      : []),
    ...chatItem("reply", 22, "assistant", 6 * MINUTE, {
      body: "The release build is blocked: it needs 12 GB on studio-mac and only 9 GB are free. Clearing the two old snapshots",
      count: 3,
    }),
    other({
      id: `room:${ROOM}:${MENTION}`,
      kind: "mention",
      title: "Weekend trip · Noor",
      body: "@alex is the hotel by the station fine? Free cancellation ends tonight, so tell me before dinner!",
      at: LOADED - 31 * MINUTE,
      read: false,
      pending: false,
      room: ROOM,
      target: MENTION,
      sender: person(NOOR, "Noor"),
      chat: "Weekend trip",
    }),
    ...chatItem("reply", 4, "assistant", 55 * MINUTE, {
      body: "All 48 pass. Ready to publish.",
      read: true,
    }),
    other({
      id: "vault:41",
      kind: "vault",
      title: "A bot used a secure form automatically",
      body: "Sent to the browser. Review Vault activity for details.",
      at: LOADED - 95 * MINUTE,
      read: true,
      pending: false,
      target: null,
      sender: null,
    }),
    ...chatItem("scheduled", 9, "assistant", 130 * MINUTE, {
      body: "Two need a reply: the design review in Work and the dinner invitation in Personal. Nothing in Newsletters needs a reply.",
      count: 4,
      unread: 1,
    }),
    ...chatItem("reply", 13, "assistant", DAY, {
      body: "Yes, a full backup runs Wednesday at 23:00.",
      count: 2,
      read: true,
    }),
    ...chatItem("reply", 6, "assistant", DAY + 90 * MINUTE, {
      body: "Fourteen nightly and four weekly snapshots.",
      read: true,
    }),
    ...chatItem("reply", 12, "assistant", 3 * DAY, {
      body: "It loads in 1.2 seconds and nothing overflows.",
      read: true,
    }),
  ]
    .map((item) => ({
      ...item,
      ...(read.has(item.id) ? { read: true, unread: 0 } : {}),
      pending: item.pending && !resolved.has(item.id),
    }))
    .sort((a, b) => b.at - a.at);
}

const seat = (id: string, name: string) => ({
  id,
  name,
  bot: null,
  allow_bots: false,
});

const posts = [
  [NOOR, "The train on Saturday leaves at 9:10. I booked four seats."],
  [ME, "Great. I only care about the museum on Sunday."],
  [
    NOOR,
    "@alex is the hotel by the station fine? Free cancellation ends tonight, so tell me before dinner!",
  ],
].map(([author, text], index, { length }) => ({
  id:
    index === length - 1 ? MENTION : `${"b1".repeat(15)}${String(index + 10)}`,
  author,
  kind: "message",
  target: null,
  reply_to: null,
  text,
  via_bot: false,
}));
/** The mention came as the Inbox has it, the others the day before. */
const SENT_AT = [DAY + 9 * MINUTE, DAY, 31 * MINUTE].map((ago) => LOADED - ago);

const user = (id: string, name: string, username: string) => ({
  id,
  name,
  username,
  avatar: "",
  status: "",
});

const takesPhotos = () =>
  question().prompt.questions.some(({ type }) => type === "photo");

function answer(body: string): Response {
  const { request_id: id, answers } = JSON.parse(body) as {
    request_id: string;
    answers?: Answers;
  };
  if (id !== ASK || !asking) {
    return Response.json({ error: "conflict" }, { status: 409 });
  }
  asking = false;
  const { prompt } = question();
  const when = answers?.["when"];
  const picked =
    when?.state === "answered" && "option" in when ? when.option : undefined;
  const photos = photoIds(answers);
  const sessionId = BigInt(ASK_CHAT);
  demo?.add([
    {
      kind: "ask_resolved",
      sessionId,
      text: JSON.stringify({
        request_id: ASK,
        status: answers === undefined ? "cancelled" : "answered",
        title: prompt.title,
        ...(photos.length === 0 ? {} : { image_count: photos.length }),
        summary:
          askSummary(prompt, answers) ??
          prompt.questions[0]?.options?.find((option) => option.id === picked)
            ?.label ??
          "",
      }),
    },
    { kind: "assistant", sessionId, text: "Thanks, noted." },
  ]);
  const closed = demo?.events().findLast(({ kind }) => kind === "ask_resolved");
  if (closed !== undefined && photos.length > 0) {
    keep(closed.cursor, {
      imageIds: photos,
      images: [],
      fileIds: [],
      files: [],
    });
  }
  return Response.json({ ok: true });
}

/** Answers the routes of the Inbox and its people; undefined for others. */
export function inbox(
  method: string,
  path: string,
  init: RequestInit | undefined,
): unknown {
  const sent = typeof init?.body === "string" ? init.body : "{}";
  switch (`${method} ${path}`) {
    case "GET /api/inbox":
      return { items: items() };
    case "POST /api/inbox": {
      const change = JSON.parse(sent) as { read?: string[]; resolve?: string };
      for (const id of change.read ?? []) read.add(id);
      if (change.resolve !== undefined) {
        read.add(change.resolve);
        resolved.add(change.resolve);
      }
      return { ok: true };
    }
    case "GET /api/asking":
      // A card with a photo question comes apart, as from the engine.
      return {
        requests: asking && !takesPhotos() ? [question()] : [],
        photo_requests: asking && takesPhotos() ? [question()] : [],
        cards: friendCards(),
      };
    case "POST /api/asking":
      return answerFriendCard(sent)
        ? Response.json({ ok: true })
        : answer(sent);
    case "GET /api/people":
      return {
        profile: { id: ME, name: "Alex" },
        rooms: [
          {
            local: true,
            me: ME,
            bot_id: null,
            revision: 3,
            room: {
              id: ROOM,
              title: "Weekend trip",
              host: ME,
              status: "active",
              members: [seat(ME, "Alex"), seat(NOOR, "Noor")],
              messages: posts,
            },
            sent_at: SENT_AT,
            quotes: { [posts[1]?.id ?? ""]: posts[0]?.id },
            replies: true,
          },
          ...roomHeads(),
        ],
        pending: [],
      };
    case "POST /api/people":
      return changeRoom(JSON.parse(sent) as Parameters<typeof changeRoom>[0]);
    case "GET /api/accounts":
      return {
        me: { ...user(ME, "Alex", "alex"), role: "owner", suspended: false },
        members: [
          { ...user(NOOR, "Noor", "noor"), role: "admin", suspended: false },
        ],
        can_invite: true,
      };
    case "GET /api/links":
      return accountLinks("list", ME, NOOR, sent);
    case "POST /api/accounts":
      return accountLinks("change", ME, NOOR, sent);
    case "GET /api/social":
      return {
        contacts: [
          { ...user(NOOR, "Noor", "noor"), relation: "friend" },
          ...(theo === null
            ? []
            : [{ ...user(THEO, "Theo", "theo"), relation: theo }]),
        ].map((contact) => ({ ...contact, bots: [], sharing: [] })),
      };
    case "POST /api/social": {
      const { op, user: id } = JSON.parse(sent) as {
        op: string;
        user?: string;
      };
      if (id === THEO) theo = op === "accept" ? "friend" : null;
      return {};
    }
    case "GET /api/federation":
      return { enabled: false, domain: "", allowed: [], blocked: [] };
    default:
      return undefined;
  }
}
