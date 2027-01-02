import { create } from "@bufbuild/protobuf";
import {
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import { EventSchema } from "../generated/croffle/v1/envelope_pb";
import { participantsOf, recipientsOf } from "../features/chat/mention";
import {
  NEW_CHAT_TITLE,
  PRIMARY_TITLE,
  type Bot,
  type ChatEvent,
  type ChatFolder,
  type ChatRoom,
  type ChatRoot,
  type ChatTree,
  type Engine,
  type PendingSend,
  type TreeChange,
} from "../features/connection";
import { RequestError } from "../features/connection/http";
import { isPostChange } from "../features/connection/postChanges";
import {
  MAX_TITLE_CHARS,
  checkChange,
  place,
  validFolderMoves,
} from "../features/connection/tree";
import { addBotAi } from "./ai";
import { connectArchived } from "./archived";
import { branchesOf, fork, type BranchLog } from "./branches";
import { ASK, connectInbox, type InboxDemo } from "./inbox";
import {
  GROUP_LOG,
  JOBS_BOT,
  JOBS_CHAT,
  JOBS_LOG,
  JOBS_TITLE,
  SNAPSHOT_LOG,
  connectJobs,
  type JobsDemo,
} from "./jobs";
import { MANAGED, MANAGER, connectManaged, type ManagedChats } from "./manage";
import {
  ROOM_CHATS,
  ROOM_POSTS,
  connectRooms,
  roomSignals,
  type RoomsDemo,
} from "./rooms";
import { keep, uploads } from "./media";
import { PENDING_NODE, START } from "./nodes";

/**
 * Design preview only: static, made-up bots, nodes, devices, chat tree, and
 * conversations. Nothing here talks to an engine; actions only change this
 * memory.
 */

/** Obvious placeholder so key-gated UI renders enabled; never a real key. */
const PREVIEW_KEY = "design-preview-key-not-a-secret";
/** This browser's device ID; its events read as "you". */
const SELF = 1n;
/** Another paired device that typed a node command. */
const TEAMMATE = 3n;

/** Device times count back from when the preview loaded. */
const LOADED = Date.now();
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** A chat of the fixture tree; activity comes from its events. */
function room(
  id: number,
  botId: number,
  title: string,
  fields: Partial<
    Pick<ChatRoom, "members" | "folderId" | "pinned" | "archived" | "hidden">
  > = {},
): ChatRoom {
  return {
    id,
    botId,
    members: [],
    title,
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
    ...fields,
  };
}

export const BOTS: readonly Bot[] = [
  { id: 1, name: "Juniper", sessionId: 1n },
  { id: 2, name: "Maple", sessionId: 2n },
  { id: 3, name: "Atlas", sessionId: 3n },
  { id: 4, name: "Wren", sessionId: 4n },
  { id: 5, name: "Quill", sessionId: 5n },
  { id: 6, name: "Sage", sessionId: 16n },
];

/** Maple leads the launch chats with Juniper and Wren. */
const LAUNCH_BOTS = [2, 1, 4] as const;

/**
 * Folders hold chats with any bots: Launch has one with several, and the
 * archived one hides its chat.
 */
const FOLDERS: readonly ChatFolder[] = [
  { id: 1, title: "Operations", archived: false },
  { id: 2, title: "Launch", archived: false },
  { id: 3, title: "2025 cleanup", archived: true },
  { id: 4, title: "Monitoring", parentId: 1, archived: false },
  { id: 5, title: "여행 계획", archived: false },
  { id: 6, title: "카페 준비", archived: false },
  { id: 7, title: "회고", archived: false },
  { id: 8, title: "여름 여행", archived: true },
];
/** Korean sample conversations for the confirmed archive design, DEV only. */
const ARCHIVE_SAMPLES = [
  {
    id: 100,
    bot: 2,
    title: "교토 3박 4일 동선",
    folder: 5,
    days: 2,
    prompt: "교토 여행 동선을 정리해 줘.",
    reply: "첫날은 숙소 근처를 걷고, 둘째 날은 동쪽 사찰을 둘러보세요.",
  },
  {
    id: 101,
    bot: 4,
    title: "겨울 메뉴 아이디어",
    folder: 6,
    days: 3,
    prompt: "추운 날에 어울리는 새 메뉴를 추천해 줘.",
    reply: "여행 중 맛본 흑임자 라테를 겨울 메뉴로 준비해 보면 어때요?",
  },
  {
    id: 102,
    bot: 3,
    title: "주간 회고 · 12월 3주",
    folder: 7,
    days: 8,
    prompt: "이번 주에 잘한 일과 다음 주에 바꿀 일을 정리하자.",
    reply:
      "회의 시간을 줄였고, 다음 주에는 문서 검토 시간을 먼저 잡기로 했어요.",
  },
  {
    id: 103,
    bot: 4,
    title: "디자인 피드백",
    folder: 2,
    days: 9,
    prompt: "새 화면의 안내 문구와 여백을 검토해 줘.",
    reply:
      "핵심 동작을 먼저 보여 주고 보조 안내는 아래로 옮기면 더 읽기 쉬워요.",
  },
  {
    id: 104,
    bot: 4,
    title: "브랜드 소개 문구 다듬기",
    folder: 6,
    days: 33,
    prompt: "가게 소개를 짧고 따뜻한 말로 다듬어 줘.",
    reply: "‘잠깐 쉬어 가는 여행 같은 한 잔’이라는 소개를 제안해요.",
  },
  {
    id: 105,
    bot: 2,
    title: "제주 숙소 비교",
    folder: 8,
    days: 65,
    prompt: "여름 여행에 묵을 숙소 두 곳을 비교해 줘.",
    reply: "바닷가 숙소는 전망이 좋고, 시내 숙소는 대중교통을 이용하기 편해요.",
  },
  {
    id: 106,
    bot: 3,
    title: "지난 프로젝트 정리",
    folder: 8,
    days: 95,
    prompt: "완료한 프로젝트에서 다시 참고할 내용을 남겨 줘.",
    reply:
      "일정, 결정한 이유, 다음에 개선할 점을 문서 세 개로 나눠 정리했어요.",
  },
] as const;

/**
 * Every bot's primary chat, Sage's still unused, then the rest: two pinned
 * ones, an archived one, a hidden one, one titled by its first message, those
 * with several bots, loose ones for Organize to file, and one per change of `MANAGED`.
 */
const CHATS: readonly ChatRoom[] = [
  ...[1, 2, 3, 4, 5].map((id) => room(id, id, PRIMARY_TITLE)),
  room(6, 1, "Snapshot retention", { folderId: 1 }),
  room(7, 1, "Disk usage alerts", { folderId: 1 }),
  room(8, 1, "Old log rotation", { folderId: 3 }),
  room(9, 1, "Weekly report", { pinned: true }),
  room(10, 2, "Changelog wording", { archived: true }),
  room(11, 2, NEW_CHAT_TITLE),
  room(12, 4, "Launch page checks"),
  room(13, 2, "Launch plan", { members: LAUNCH_BOTS, pinned: true }),
  room(14, 1, "Ops standup", { members: [1, 3] }),
  room(15, 2, "Beta feedback", { members: LAUNCH_BOTS, folderId: 2 }),
  room(16, 6, PRIMARY_TITLE),
  room(17, 5, "Newsletter outline"),
  ...MANAGED.map(({ id, title }) => room(id, MANAGER, title)),
  room(22, 1, "Release week", { folderId: 2 }),
  room(JOBS_CHAT, JOBS_BOT, JOBS_TITLE, { folderId: 2 }),
  room(24, 4, "Nightly link check", { folderId: 1, hidden: true }),
  ...ARCHIVE_SAMPLES.map(({ id, bot, title, folder }) =>
    room(id, bot, title, { folderId: folder, archived: folder !== 8 }),
  ),
];

/** Every chat and folder as last arranged. */
const ORDER: readonly ChatRoot[] = [
  ...MANAGED.map(({ id }) => ({ kind: "chat" as const, id })),
  { kind: "chat", id: 13 },
  { kind: "chat", id: 9 },
  { kind: "folder", id: 1 },
  { kind: "folder", id: 2 },
  { kind: "folder", id: 3 },
  ...[1, 2, 11, 14, 12, 3, 17, 4, 5, 15, 6, 7, 8, 10, 16].map((id) => ({
    kind: "chat" as const,
    id,
  })),
  { kind: "folder", id: 4 },
  { kind: "chat", id: 22 },
  { kind: "chat", id: JOBS_CHAT },
  { kind: "chat", id: 24 },
  ...[5, 6, 7, 8].map((id) => ({ kind: "folder" as const, id })),
  ...ARCHIVE_SAMPLES.map(({ id }) => ({ kind: "chat" as const, id })),
];

/** Where Organize files each chat that is still loose, by folder title. */
const FILING: readonly (readonly [title: string, chats: readonly number[]])[] =
  [
    ["Writing", [11, 17]],
    ["Launch", [12]],
  ];

type Draft = Pick<ChatEvent, "kind" | "sessionId"> &
  Partial<
    Pick<
      ChatEvent,
      | "text"
      | "actorId"
      | "approvalId"
      | "callId"
      | "botId"
      | "createdAtMs"
      | "replyTo"
      | "post"
      | "imageCount"
      | "fileCount"
    >
  >;

/** Appends events; each answers as its chat's owner or lead unless it names its bot. */
function append(
  events: readonly ChatEvent[],
  drafts: readonly Draft[],
  chats: readonly ChatRoom[],
): readonly ChatEvent[] {
  let cursor = events.at(-1)?.cursor ?? 0n;
  return [
    ...events,
    ...drafts.map(({ sessionId, ...fields }) => {
      cursor += 1n;
      const lead = chats.find((chat) => chat.id === Number(sessionId));
      return create(EventSchema, {
        actorId: SELF,
        botId: BigInt(lead?.botId ?? 0),
        createdAtMs: BigInt(Date.now()),
        ...fields,
        cursor,
        sessionId,
      });
    }),
  ];
}

/**
 * The bots that answer a message in `chat`: those its leading mentions name,
 * else the direct chat's own bot or the lead. Null where a leading mention in
 * a group names no single bot, which the engine refuses.
 */
function addressees(
  chat: ChatRoom,
  bots: readonly Bot[],
  text: string,
): readonly bigint[] | null {
  const participants = participantsOf(chat.botId, chat.members, bots);
  return recipientsOf(text, participants)?.map(({ id }) => BigInt(id)) ?? null;
}

/**
 * The turns that answer the message at `cursor`, one per bot of `to`, all
 * started at once, as the engine does, then each bot's reply.
 */
function answers(
  sessionId: bigint,
  cursor: bigint,
  to: readonly bigint[],
): readonly Draft[] {
  return [
    ...to.map((botId) => ({
      kind: "ai_started",
      sessionId,
      text: cursor.toString(),
      botId,
    })),
    ...to.map((botId) => ({
      kind: "assistant",
      sessionId,
      text: "Noted.",
      botId,
    })),
  ];
}

/**
 * The tree as the engine reads it: activity from each chat's newest event,
 * a chat still titled as new named by its first message, whitespace
 * collapsed and cut to the longest title, and everything as last arranged.
 */
function readTree(demo: Demo): ChatTree {
  const latest = new Map<number, number>();
  const posts = new Map<number, ChatEvent>();
  const firsts = new Map<number, string>();
  for (const event of demo.events) {
    const id = Number(event.sessionId);
    if (
      event.kind === "chat_rewound" ||
      event.kind === "chat_restored" ||
      event.kind === "chat_react"
    ) {
      continue;
    }
    latest.set(id, Number(event.cursor));
    if (event.kind === "post") posts.set(id, event);
    if (event.kind === "user" && !firsts.has(id)) {
      const words = event.text.replace(/\s+/gu, " ").trim();
      firsts.set(id, Array.from(words).slice(0, MAX_TITLE_CHARS).join(""));
    }
  }
  return {
    chats: demo.chats.map((chat) => {
      const first = firsts.get(chat.id);
      const last = posts.get(chat.id);
      return {
        ...chat,
        ...(last?.post === undefined
          ? {}
          : {
              lastMessage: {
                cursor: last.cursor,
                kind: "post" as const,
                botId: 0n,
                actorId: 0n,
                text: last.text,
                createdAtMs: last.createdAtMs,
                author: last.post.author,
                authorBot: Number(last.post.authorBot),
                imageCount: last.imageCount,
                fileCount: last.fileCount,
              },
            }),
        title:
          chat.title === NEW_CHAT_TITLE && first !== undefined && first !== ""
            ? first
            : chat.title,
        activity: latest.get(chat.id) ?? 0,
      };
    }),
    folders: demo.folders,
    ...(demo.rooms === undefined ? {} : { rooms: demo.rooms }),
    order: demo.order,
  };
}

function sameRoot(a: ChatRoot, b: ChatRoot): boolean {
  return a.kind === b.kind && a.id === b.id;
}

/** The state after a change, and the ID the change answers. */
interface Applied {
  readonly demo: Demo;
  readonly id: number;
}

function visible(
  byId: ReadonlyMap<number, ChatFolder>,
  parent: number | null,
): boolean {
  while (parent !== null) {
    const folder = byId.get(parent);
    if (!folder || folder.archived) return false;
    parent = folder.parentId ?? null;
  }
  return true;
}

/** Only exchange visible siblings' slots in the shared manual order. */
function foldersFirst(
  order: readonly ChatRoot[],
  byId: ReadonlyMap<number, ChatFolder>,
  chats: readonly ChatRoom[],
  rooms: ChatTree["rooms"],
): readonly ChatRoot[] {
  const byChat = new Map(chats.map((chat) => [chat.id, chat]));
  const byRoom = rooms && new Map(rooms.map((room) => [room.id, room]));
  const slots = new Map<number | null, number[]>();
  for (const [at, item] of order.entries()) {
    let parent: number | null;
    if (item.kind === "folder") {
      const folder = byId.get(item.id);
      if (!folder || folder.archived) continue;
      parent = folder.parentId ?? null;
    } else if (item.kind === "room") {
      const room = byRoom?.get(item.id);
      if (!room) continue;
      parent = room.folderId ?? null;
    } else {
      const chat = byChat.get(item.id);
      if (!chat || chat.archived || chat.hidden || chat.pinned) continue;
      parent = chat.folderId;
    }
    if (!visible(byId, parent)) continue;
    const siblings = slots.get(parent);
    if (siblings) siblings.push(at);
    else slots.set(parent, [at]);
  }
  let arranged: ChatRoot[] | undefined;
  for (const siblings of slots.values()) {
    const sorted = siblings
      .map((at) => order[at])
      .sort(
        (a, b) => Number(b?.kind === "folder") - Number(a?.kind === "folder"),
      );
    for (const [index, at] of siblings.entries()) {
      const item = sorted[index];
      if (item && order[at] !== item) {
        arranged ??= order.slice();
        arranged[at] = item;
      }
    }
  }
  return arranged ?? order;
}

/**
 * Files the loose chats of `FILING`, into a folder it creates where none
 * has the title. Pinned chats and those a person placed stay where they are;
 * `undo` remembers the rest.
 */
function organize(demo: Demo): Applied {
  let { chats, folders, order } = demo;
  const moved = new Map<number, number>();
  const created: number[] = [];
  const byId = new Map(folders.map((folder) => [folder.id, folder]));
  for (const [title, filed] of FILING) {
    const loose = chats.filter(
      (chat) =>
        filed.includes(chat.id) &&
        chat.folderId === null &&
        !chat.pinned &&
        !chat.archived &&
        !chat.hidden &&
        !demo.placed.includes(chat.id),
    );
    if (loose.length === 0) continue;
    let folderId: number | undefined;
    let ambiguous = false;
    for (const folder of folders) {
      if (folder.title !== title || !visible(byId, folder.id)) continue;
      if (folder.parentId === undefined) {
        folderId = folder.id;
        ambiguous = false;
        break;
      }
      ambiguous = folderId !== undefined;
      folderId = folder.id;
    }
    if (ambiguous) continue;
    if (folderId === undefined) {
      if (loose.length < 2) continue;
      folderId = nextId(folders);
      created.push(folderId);
      const folder = { id: folderId, title, archived: false };
      byId.set(folderId, folder);
      folders = [...folders, folder];
      order = [{ kind: "folder", id: folderId }, ...order];
    }
    const target = folderId;
    for (const chat of loose) moved.set(chat.id, target);
    chats = chats.map((chat) =>
      loose.includes(chat) ? { ...chat, folderId: target } : chat,
    );
  }
  order = foldersFirst(order, byId, chats, demo.rooms);
  if (moved.size === 0 && order === demo.order) return { demo, id: 0 };
  const id = demo.organized + 1;
  return {
    demo: {
      ...demo,
      chats,
      folders,
      order,
      organized: id,
      undo: { id, moved, created, before: demo.order, order, folders },
    },
    id,
  };
}

/** The ID after the newest of `items`. */
function nextId(items: readonly { readonly id: number }[]): number {
  return Math.max(0, ...items.map((item) => item.id)) + 1;
}

/**
 * Applies one checked change as the engine would, or answers its error
 * code: `invalid` for unknown IDs, `conflict` for an outdated undo. New
 * chats and folders come first.
 */
function applyChange(
  demo: Demo,
  change: TreeChange,
): Applied | "invalid" | "conflict" {
  const { chats, folders, order } = demo;
  const isBot = (id: number) => demo.bots.some((bot) => bot.id === id);
  const isFolder = (id: number | null) =>
    id === null || folders.some((folder) => folder.id === id);
  const add = (chat: ChatRoom) => ({
    demo: {
      ...demo,
      chats: [...chats, chat],
      order: [{ kind: "chat" as const, id: chat.id }, ...order],
    },
    id: chat.id,
  });
  /** Changes chat `id`; refused when there is none. */
  const edit = (id: number, fields: Partial<ChatRoom>): Applied | "invalid" =>
    chats.some((chat) => chat.id === id)
      ? {
          demo: {
            ...demo,
            chats: chats.map((chat) =>
              chat.id === id ? { ...chat, ...fields } : chat,
            ),
          },
          id,
        }
      : "invalid";
  switch (change.op) {
    case "chat": {
      if (
        !isBot(change.bot_id) ||
        !change.members.every(isBot) ||
        !isFolder(change.folder_id)
      ) {
        return "invalid";
      }
      return add(
        room(nextId(chats), change.bot_id, change.title, {
          members: change.members,
          folderId: change.folder_id,
        }),
      );
    }
    case "folder": {
      const id = nextId(folders);
      return {
        demo: {
          ...demo,
          folders: [...folders, { id, title: change.title, archived: false }],
          order: [{ kind: "folder", id }, ...order],
        },
        id,
      };
    }
    case "reorder": {
      const rest = order.filter((item) => !sameRoot(item, change));
      const at = rest.findIndex((item) =>
        sameRoot(item, { kind: change.target_kind, id: change.target_id }),
      );
      if (rest.length === order.length || at === -1) return "invalid";
      const item = { kind: change.kind, id: change.id };
      return {
        demo: {
          ...demo,
          order: rest.toSpliced(at + (change.after ? 1 : 0), 0, item),
        },
        id: change.id,
      };
    }
    case "rename":
    case "archive": {
      const { id } = change;
      const fields =
        change.op === "rename"
          ? { title: change.title }
          : { archived: change.archived };
      if (change.kind === "chat") {
        return edit(id, {
          ...fields,
          ...(change.op === "archive" && change.archived
            ? { hidden: false }
            : {}),
        });
      }
      return isFolder(id)
        ? {
            demo: {
              ...demo,
              folders: folders.map((folder) =>
                folder.id === id ? { ...folder, ...fields } : folder,
              ),
            },
            id,
          }
        : "invalid";
    }
    case "fold":
      return isFolder(change.id)
        ? {
            demo: { ...demo, folders: place(demo, change).folders },
            id: change.id,
          }
        : "invalid";
    case "pin":
      return edit(change.id, { pinned: change.pinned });
    case "hide":
      return edit(change.id, {
        hidden: change.hidden,
        ...(change.hidden ? { archived: false } : {}),
      });
    case "move": {
      if (change.kind === "folder") {
        if (!validFolderMoves(folders, [change])) return "invalid";
        return {
          demo: { ...demo, folders: place(demo, change).folders },
          id: change.id,
        };
      }
      if (!isFolder(change.folder_id)) return "invalid";
      if (change.kind === "room") {
        if (!demo.rooms?.some((room) => room.id === change.id))
          return "invalid";
        const { rooms } = place(demo, change);
        return {
          demo: rooms && rooms !== demo.rooms ? { ...demo, rooms } : demo,
          id: change.id,
        };
      }
      const moved = edit(change.id, { folderId: change.folder_id });
      return moved === "invalid"
        ? moved
        : {
            ...moved,
            demo: { ...moved.demo, placed: [...demo.placed, change.id] },
          };
    }
    case "organize":
      return organize(demo);
    case "undo_organize": {
      const { undo } = demo;
      if (
        undo?.id !== change.id ||
        undo.order !== order ||
        undo.folders !== folders ||
        chats.some(
          (chat) =>
            (undo.moved.get(chat.id) ?? chat.folderId) !== chat.folderId,
        )
      ) {
        return "conflict";
      }
      const restored = chats.map((chat) =>
        undo.moved.has(chat.id) ? { ...chat, folderId: null } : chat,
      );
      if (
        restored.some(
          (chat) =>
            chat.folderId !== null && undo.created.includes(chat.folderId),
        ) ||
        demo.rooms?.some(
          (room) =>
            room.folderId !== undefined && undo.created.includes(room.folderId),
        )
      ) {
        return "conflict";
      }
      return {
        demo: {
          ...demo,
          chats: restored,
          folders: folders.filter(
            (folder) => !undo.created.includes(folder.id),
          ),
          order: undo.before,
          undo: null,
        },
        id: change.id,
      };
    }
  }
}

/** Index of the session's open turn's `ai_started`, or -1 when none is open. */
function openTurn(events: readonly ChatEvent[], sessionId: bigint): number {
  const index = events.findLastIndex(
    (event) =>
      event.sessionId === sessionId &&
      ["ai_started", "assistant", "ai_cancelled", "ai_failed"].includes(
        event.kind,
      ),
  );
  return events[index]?.kind === "ai_started" ? index : -1;
}

/** Whether `id` is an approval of `MANAGED`, and so also its chat. */
function isManaged(id: bigint): boolean {
  return MANAGED.some((managed) => managed.id === Number(id));
}

/** Whether approval `id` of `MANAGED` still waits, its turn open. */
function isWaiting(events: readonly ChatEvent[], id: bigint): boolean {
  return (
    isManaged(id) &&
    openTurn(events, id) !== -1 &&
    events.findLast((event) => event.approvalId === id)?.kind ===
      "approval_requested"
  );
}

type Line = readonly [
  kind: string,
  text?: string,
  actorId?: bigint,
  botId?: bigint | undefined,
  /** Milliseconds after the line before; a second when left out. */
  after?: number,
  /** How many lines up the step is that this outcome names. */
  up?: number | undefined,
  /** How many lines up the message is that this one answers, or its cursor. */
  answered?: number | bigint,
];

/** A tool call the engine logged, and its result `ms` later. */
function step(action: string, ms: number, result = "ok"): readonly Line[] {
  return [
    ["ai_tool", action],
    ["result", result, SELF, undefined, ms],
  ];
}

/**
 * What the engine logs of a notice from or to the chat `id`; in a group, `by`
 * is the member that sent it.
 */
function notice(
  way: "from" | "to",
  id: number,
  text: string,
  by?: bigint,
): Line {
  const chat = CHATS.find((known) => known.id === id);
  const bot = BOTS.find((known) => known.id === chat?.botId);
  return [
    way === "from" ? "notice" : "notice_sent",
    `Notice ${way} bot ${bot?.name ?? ""} (#${String(bot?.id)}), chat ${JSON.stringify(chat?.title)} (#${String(id)}):\n\n${text}`,
    SELF,
    by,
  ];
}

/** When the first line of every scripted chat was logged. */
const SCRIPTED = LOADED - 10 * MINUTE;

/** What a chat with background commands logged (see jobs.ts). */
function timed(log: typeof JOBS_LOG): readonly Line[] {
  let time = SCRIPTED;
  return log.map(({ kind, text = "", ago, bot }) => {
    const after = LOADED - ago - time;
    time += after;
    const by = bot === undefined ? undefined : BigInt(bot);
    return [kind, text, SELF, by, after];
  });
}

/**
 * What the launch page chat answers besides its own messages: events of other
 * chats, standing for a message of its own too old to be loaded and for a
 * deleted one.
 */
const OLD = 1n;
const DELETED = 2n;

const SCRIPT: readonly (readonly [bigint, readonly Line[]])[] = [
  ...ARCHIVE_SAMPLES.map(
    ({ id, prompt, reply, days }): readonly [bigint, readonly Line[]] => [
      BigInt(id),
      [
        ["user", prompt, SELF, undefined, 10 * MINUTE - (days + 14) * DAY],
        ["ai_started"],
        ["assistant", reply, SELF, undefined, 14 * DAY],
      ],
    ],
  ),
  ...MANAGED.map(({ id, ask, request }): readonly [bigint, readonly Line[]] => [
    BigInt(id),
    [
      ["user", ask],
      ["ai_started"],
      ["approval_requested", `/manage ${request.op}`],
    ],
  ]),
  [
    8n,
    [
      ["user", "Rotate the old app logs."],
      ["ai_started"],
      ["assistant", "Rotated and compressed 12 log files."],
    ],
  ],
  [
    23n,
    [
      ["user", "Check every link of the site and list the broken ones."],
      ["ai_started"],
      ["assistant", "All 212 links work."],
    ],
  ],
  [
    10n,
    [
      ["user", "Is “Fixed” or “Fixes” better in the changelog?"],
      ["ai_started"],
      ["assistant", "“Fixed” reads more naturally in past-tense notes."],
    ],
  ],
  [
    6n,
    [
      ["user", "How many nightly snapshots do we keep?"],
      ["ai_started"],
      ["assistant", "Fourteen nightly and four weekly snapshots."],
      ...timed(SNAPSHOT_LOG),
    ],
  ],
  [
    7n,
    [
      ["user", "Warn me when the root disk passes 85%."],
      ["ai_started"],
      ["assistant", "Done: I'll post here when / crosses 85%."],
      ["user", "Clean up old builds whenever it does."],
      ["ai_started"],
      [
        "approval_requested",
        '/run@2 find "$HOME/builds" -maxdepth 2 -name "release-*" -mtime +30 -print0 | while IFS= read -r -d "" build; do du -sh "$build"; mv "$build" "$HOME/.trash/"; done && find "$HOME/builds" -maxdepth 2 -name "*.log" -mtime +7 -delete && find "$HOME/Library/Caches/builds" -type d -empty -delete && find "$HOME/Library/Logs/builds" -type f -size +50M -mtime +14 -exec gzip {} + && df -h / | tail -1 >> "$HOME/logs/disk.txt" && tail -5 "$HOME/logs/disk.txt" && find "$HOME/.trash" -maxdepth 1 -mtime +60 -print | sort > "$HOME/logs/old-trash.txt"',
      ],
    ],
  ],
  [
    9n,
    [
      ["user", "Summarize this week's backups."],
      ["ai_started"],
      [
        "assistant",
        "Seven runs, all complete; the largest was 4.4 GB on Tuesday.",
      ],
      ["user", "Which emails from this week still need a reply?"],
      ["ai_started"],
      [
        "assistant",
        "Two need a reply: the design review in Work and the dinner invitation in Personal. Nothing in Newsletters needs a reply.",
      ],
    ],
  ],
  [
    11n,
    [
      ["user", "Rewrite the onboarding email so it sounds friendlier"],
      ["ai_started"],
      [
        "assistant",
        "Here's a warmer opening: “Welcome aboard! We're glad you're here.”",
      ],
      ["user", "I like it. Send it to everyone who joined this week."],
      ["ai_started"],
      ["ask_requested", ASK],
    ],
  ],
  [
    12n,
    [
      ["user", "Check the launch page on a phone.", SELF, undefined, -DAY],
      ["ai_started"],
      ...step("/browser open", 1920, "Browser action done"),
      ...step("/browser screenshot", 640, "Browser action done"),
      [
        "assistant",
        "I checked it on a phone. Two things to fix:\n\n1. The first image is 1.8 MB, so it shows late.\n2. The “Start now” button sits below the first screen.",
      ],
      [
        "user",
        "Make the image smaller and move the button up.",
        SELF,
        undefined,
        DAY,
      ],
      ["user", "Leave the font size as it is."],
      ["ai_started"],
      ...step("/shell command", 3200, "Command succeeded"),
      ...step("/browser open", 1710, "Browser action done"),
      [
        "assistant",
        "Both are done. The image is 240 KB now, and the button shows without scrolling.",
      ],
      [
        "user",
        "Keep the original for number 1 as well.",
        SELF,
        undefined,
        40_000,
        undefined,
        9,
      ],
      ["ai_started"],
      ["assistant", "It is in the “Image originals” folder."],
      [
        "user",
        "Is this still the plan?",
        SELF,
        undefined,
        50_000,
        undefined,
        OLD,
      ],
      [
        "user",
        "And forget about this.",
        SELF,
        undefined,
        1000,
        undefined,
        DELETED,
      ],
      ["ai_started"],
      ["assistant", "Yes, Thursday at 10:00. I left the other one out."],
    ],
  ],
  [BigInt(JOBS_CHAT), timed(JOBS_LOG)],
  [
    17n,
    [
      ["user", "Outline the December newsletter."],
      ["ai_started"],
      ["assistant", "Three parts: what's new, a customer story, and dates."],
      notice("from", 12, "The customer story is now on the launch page."),
      ["ai_started"],
      ["ai_failed", "limited"],
    ],
  ],
  [
    14n,
    [
      ["user", "Anything to flag for today?"],
      ["ai_started"],
      ["assistant", "Backups are green. Atlas is still watching disk space."],
      ["user", "@Atlas how much is left?", SELF, 3n],
      ["ai_started", "", SELF, 3n],
      ["assistant", "38 GB free on /, about 22%.", SELF, 3n],
      ["user", "@Juniper @Atlas tell your other chats about it.", SELF, 1n],
      ["ai_started", "", SELF, 1n],
      ["ai_started", "", SELF, 3n],
      notice("to", 7, "38 GB are free on /, about 22%.", 1n),
      notice("to", 3, "38 GB are free on /, about 22%.", 3n),
      notice("to", 12, "The disk has room for the launch assets.", 3n),
      ["assistant", "Told the disk alerts chat.", SELF, 1n],
      ["assistant", "Told both of mine.", SELF, 3n],
      ...timed(GROUP_LOG),
    ],
  ],
  [
    13n,
    [
      ["user", "When does the beta go out?"],
      ["ai_started"],
      ["assistant", "Thursday at 10:00, once Wren's site checks pass."],
      ["user", "@Wren are the site checks green?", SELF, 4n],
      ["ai_started", "", SELF, 4n],
      ["assistant", "Yes, all 48 passed this morning.", SELF, 4n],
      ["user", "@Juniper is a backup scheduled before the release?", SELF, 1n],
      ["ai_started", "", SELF, 1n],
      ["assistant", "Yes, a full backup runs Wednesday at 23:00.", SELF, 1n],
    ],
  ],
  [
    1n,
    [
      ["user", "Did last night's backup finish?"],
      ["ai_started"],
      ["ai_tool", "/run@2 tail -1 backup.log"],
      ["result", "02:31 backup complete (4.2 GB)"],
      ["assistant", "Yes, it finished at 02:31 with no errors."],
      ["ai_started"],
      ["assistant", "Two older snapshots are still on disk."],
      ["ai_started"],
      ["assistant", "Want me to clear them?"],
      ["user", "/run@2 trash old-snapshots", TEAMMATE],
      ["approval_requested", "/run@2 trash old-snapshots", TEAMMATE],
    ],
  ],
  [
    2n,
    [
      ["user", "Draft a short release note."],
      ["ai_started"],
      ["ai_delta", "This update brings a calmer workspace: "],
      ["ai_delta", "chats read like a messenger and "],
    ],
  ],
  [
    3n,
    [
      ["user", "Remember to give me disk sizes in GB."],
      ["ai_started"],
      ...step('/doc context {"scope":"context"}', 38),
      ...step('/memory read {"scope":"soul"}', 17),
      ...step('/memory read {"scope":"user"}', 24),
      ...step('/memory edit {"scope":"user"}', 61),
      ...step('/memory read {"scope":"memory"}', 19),
      ...step('/memory edit {"scope":"thread"}', 45),
      ["assistant", "Got it, I'll give you disk sizes in GB."],
      ["user", "Any mail about the disk upgrade?"],
      ["ai_started"],
      ...step("/mcp list", 142),
      ...step('/mcp tools {"service":"Gmail","page":1}', 820),
      ...step('/mcp tools {"service":"Gmail","page":2}', 640),
      ...step(
        '/mcp call {"service":"Gmail","tool":"GMAIL_FETCH_EMAILS"}',
        2340,
      ),
      ...step(
        '/mcp call {"service":"Gmail","tool":"GMAIL_GET_ATTACHMENT"}',
        1180,
        "MCP tool failed",
      ),
      ...step(
        '/browser open {"host":"example.com"}',
        1920,
        "Browser action done",
      ),
      ...step("/shell status", 95, "Command succeeded"),
      ...step(
        '/shell command {"purpose":"Check how full the main disk is","programs":["df"]}',
        120,
        "Command succeeded",
      ),
      ...step(
        '/shell command {"programs":["pnpm install","git commit"],"more":true}',
        8400,
        "Command failed",
      ),
      [
        "assistant",
        "Yes, the new disk arrives Friday. I couldn't open the attached invoice.",
      ],
      ["user", "How do I recycle the old disk?"],
      ["ai_started"],
      ...step(
        '/web search {"query":"hard drive recycling and secure disposal","sources":["example.com","example.org"]}',
        0,
      ),
      ...step('/web read {"sources":["example.com"]}', 0),
      ["ai_tool", '/web read {"sources":["example.org"]}'],
      ["error", "unavailable", SELF, undefined, 0],
      [
        "assistant",
        "Erase it first, then take it to an electronics recycler. See the [disposal guide](https://example.com/guide).",
      ],
      ["user", "Check the whole disk for errors, but don't wait for it."],
      ["ai_started"],
      ...step("/job start", 84),
      ["assistant", "It's running. I'll tell you once it's done."],
      ["job_done", "Background command 7 succeeded"],
      ["ai_started"],
      ...step("/job read", 46),
      ["assistant", "The disk check is done and found no errors."],
      ["user", "How much disk is left?"],
      ["ai_started"],
      ...step("/nodes list", 31),
      ["ai_tool", "/nodes capabilities"],
      ["ai_tool", "/shell search"],
      ["ai_tool", "/read@2 reports/disk.txt"],
      ["error", "unavailable", SELF, undefined, 40, 1],
      ["result", "ok", SELF, undefined, 172, 4],
      ["ai_tool", "/shell command"],
    ],
  ],
  [
    22n,
    [
      ["user", "Is everything ready for Thursday's release?"],
      ["ai_started"],
      [
        "assistant",
        "Almost: the backup is scheduled and the build is green. The changelog is still open.",
      ],
      notice("from", 6, "The nightly snapshot now runs at 01:00, not 02:30."),
      ["user", "Move the release to 11:00, please."],
      ["ai_started"],
      ["ai_boundary", "51"],
      notice(
        "to",
        12,
        "The release moved from 10:00 to 11:00 on Thursday. The countdown on the launch page and the scheduled announcement still say 10:00, so both need the new time before Wednesday evening.",
      ),
      [
        "assistant",
        "Moved to 11:00. I'll let the launch page chat know. Nothing else depends on the old time.",
      ],
      notice("from", 12, "The countdown now says 11:00."),
      notice(
        "from",
        4,
        "All 48 site checks pass on the release branch.\n\nTwo warnings remain:\n- the press kit link redirects twice\n- the hero image is 1.8 MB on phones\n- two images on the press page have no alt text\n\nNone of them blocks the release.",
      ),
      notice(
        "from",
        9,
        "This week's backup report is done: seven runs, no gaps.",
      ),
      ["user", "Good. Tell me if anything blocks it."],
      ["ai_started"],
      ["assistant", "Will do."],
      notice(
        "from",
        7,
        "The root disk on studio-mac passed 85%. The release build needs about 12 GB there and only 9 GB are free.",
      ),
      ["ai_started"],
      [
        "assistant",
        "The release build is blocked: it needs 12 GB on studio-mac and only 9 GB are free. Clearing the two old snapshots would free 8 GB. Should I?",
      ],
    ],
  ],
  [
    4n,
    [
      ["user", "Does the site still build?"],
      ["ai_started"],
      ["ai_tool", "/read@2 site/config.json"],
      ["result", '{ "output": "dist" }'],
      ["ai_tool", "/run@2 make build"],
      ["result", "Built 36 pages"],
      ["ai_tool", "/run@2 make links"],
      ["result", "No broken links"],
      ["assistant", "Yes, all 36 pages build and every link works."],
      ["user", "Do the site checks pass?"],
      ["ai_started"],
      ["ai_tool", "/run@2 make check"],
      ["result", "48 checks passed"],
      ["assistant", "All 48 pass. Ready to publish."],
    ],
  ],
  [
    5n,
    [
      ["user", "How long is the guide?"],
      ["ai_started"],
      ["ai_tool", "/read@2 docs/guide.md"],
      ["result", "# Guide\nStart here."],
      ["ai_tool", "/read@2 docs/glossary.md"],
      ["error", "unavailable"],
      ["ai_tool", "/run@2 wc -w docs/guide.md"],
      ["result", "1840 docs/guide.md"],
      ["assistant", "About 1,840 words. I couldn't read the glossary."],
      ["user", "Translate the guide into Spanish."],
      ["ai_started"],
      ["ai_fallback", "claude:2"],
      ["ai_failed", "limited"],
    ],
  ],
];

/** The preview's whole state. */
interface Demo
  extends
    Pick<Engine, "bots" | "nodes" | "devices">,
    Omit<ChatTree, keyof BranchLog>,
    BranchLog {
  /** Messages that were not sent. */
  readonly pending: readonly PendingSend[];
  /** Chats a person moved, which Organize leaves alone. */
  readonly placed: readonly number[];
  /** Undo ID of the last Organize that changed something, 0 before any. */
  readonly organized: number;
  /**
   * What the last Organize changed, until undone: the folder each chat went
   * to, the folders it created and the order before and after sorting.
   */
  readonly undo: {
    readonly id: number;
    readonly moved: ReadonlyMap<number, number>;
    readonly created: readonly number[];
    readonly before: readonly ChatRoot[];
    readonly order: readonly ChatRoot[];
    readonly folders: readonly ChatFolder[];
  } | null;
}

/**
 * Juniper waits on approval 1, "Disk usage alerts" on approval 2, and the
 * onboarding email on an answer (see inbox.ts); Maple replies; Atlas runs a
 * tool; Wren is done; Quill failed; Sage has no message yet. Every run of
 * tool calls shows under its count: five show in Atlas, two of them still
 * running side by side and one that failed meanwhile, three done in Wren, and
 * three with a failure in Quill; a single call shows in Juniper and Wren.
 * Atlas also has a command that ran in the background and the note of its end,
 * a run that reads and updates each kind of memory, and one that pages
 * through Gmail's tools, calls two, and opens a site, then a web search
 * with one successful and one failed page read. "Release week" has notices
 * from and to other chats, "Newsletter outline" one whose reply failed, and
 * "Ops standup" some that two members sent.
 * Each chat of `MANAGED` waits for its change to be approved. "Launch page
 * checks" goes back to yesterday, answers a message there, one too old to be
 * loaded and a deleted one, and holds one that was not sent. It was also
 * forked halfway (`withFork`). In chat `JOBS_CHAT` commands run in the
 * background, one in "Snapshot retention", and some of both bots in "Ops
 * standup".
 */
const UNFORKED: Demo = {
  bots: BOTS,
  chats: CHATS,
  folders: FOLDERS,
  order: ORDER,
  placed: [],
  organized: 0,
  undo: null,
  taken: new Map(),
  pending: [
    {
      id: 2n ** 62n + 1n,
      sessionId: 12n,
      text: "Change the button to “Start for free”.",
      images: [],
      imageCount: 0,
      sentAtMs: LOADED - MINUTE,
      state: "failed",
      problem: null,
    },
  ],
  nodes: [
    {
      id: 2,
      scopes: 23,
      effective: 23,
      supported: 31,
      bot_ids: null,
      online: true,
      hostname: "studio-mac.local",
    },
    // Allowed MCP, for two bots, but switched off.
    {
      id: 7,
      scopes: 17,
      effective: 0,
      supported: 31,
      bot_ids: [1, 3],
      online: false,
      name: "Build box",
      hostname: "build-box.local",
    },
    ...(START === "pending" ? [PENDING_NODE] : []),
  ],
  // Addresses are documentation ranges only (RFC 5737, RFC 3849).
  devices: [
    // This browser.
    {
      id: 1,
      kind: "device",
      paired_at: LOADED - 41 * DAY,
      last_ip: "203.0.113.24",
      client: "Chrome on macOS",
      last_connected_at: LOADED - 2 * MINUTE,
    },
    // The node, behind a long IPv6 address.
    {
      id: 2,
      kind: "node",
      paired_at: LOADED - 30 * DAY,
      last_ip: "2001:db8:85a3:4c1e:9f2b:7a10:3e44:c0de",
      client: null,
      last_connected_at: LOADED - 6 * MINUTE,
      hostname: "studio-mac.local",
    },
    // The teammate's phone.
    {
      id: 3,
      kind: "device",
      paired_at: LOADED - 19 * DAY,
      last_ip: "198.51.100.73",
      client: "Safari on iPhone",
      last_connected_at: LOADED - 26 * HOUR,
    },
    // Paired before the engine recorded addresses, quiet since.
    {
      id: 5,
      kind: "device",
      paired_at: LOADED - 120 * DAY,
      last_ip: null,
      client: null,
      last_connected_at: null,
    },
    // Paired, but its socket never connected: only the pairing address.
    {
      id: 6,
      kind: "device",
      paired_at: LOADED - 3 * HOUR,
      last_ip: "192.0.2.15",
      client: "Firefox on Linux",
      last_connected_at: null,
    },
    // The node that is switched off.
    {
      id: 7,
      kind: "node",
      paired_at: LOADED - 12 * DAY,
      last_ip: "198.51.100.41",
      client: null,
      last_connected_at: LOADED - 2 * DAY,
      name: "Build box",
      hostname: "build-box.local",
      linked_device_id: 10,
    },
    // The Mac app that set that node up on its computer.
    {
      id: 10,
      kind: "device",
      paired_at: LOADED - 13 * DAY,
      last_ip: "198.51.100.41",
      client: "Safari on macOS",
      last_connected_at: LOADED - 2 * DAY,
    },
    ...(START === "pending"
      ? [
          {
            id: PENDING_NODE.id,
            kind: "node",
            paired_at: LOADED - 2 * MINUTE,
            last_ip: "198.51.100.90",
            client: null,
            last_connected_at: LOADED - MINUTE,
            hostname: "office-linux",
          },
        ]
      : []),
    // A phone last seen a few days ago.
    {
      id: 9,
      kind: "device",
      paired_at: LOADED - 8 * DAY,
      last_ip: "198.51.100.7",
      client: "Chrome on Android",
      last_connected_at: LOADED - 3 * DAY,
    },
  ],
  events: SCRIPT.reduce<readonly ChatEvent[]>((events, [sessionId, lines]) => {
    let time = SCRIPTED;
    const last = events.at(-1)?.cursor ?? 0n;
    const first = (events.at(-1)?.cursor ?? 0n) + 1n;
    return append(
      events,
      lines.map((line, index) => {
        const [
          kind,
          text = "",
          actorId = SELF,
          botId,
          after = 1000,
          up,
          answered = 0n,
        ] = line;
        time += after;
        return {
          kind,
          sessionId,
          // What is right before a turn and started it is named by the turn.
          text:
            kind === "ai_started" &&
            /^(?:notice|job_done)$/u.test(lines[index - 1]?.[0] ?? "")
              ? String(last + BigInt(index))
              : text,
          actorId,
          approvalId:
            kind !== "approval_requested"
              ? 0n
              : isManaged(sessionId)
                ? sessionId
                : sessionId === 7n
                  ? 2n
                  : 1n,
          callId: up === undefined ? 0n : first + BigInt(index - up),
          replyTo:
            typeof answered === "bigint"
              ? answered
              : first + BigInt(index - answered),
          createdAtMs: BigInt(time),
          ...(botId === undefined ? {} : { botId }),
        };
      }),
      CHATS,
    );
  }, []),
};

/** Forks "Launch page checks" after its fixes, and goes on there. */
function withFork(demo: Demo): Demo {
  const fixed = demo.events.find(
    ({ sessionId, text }) =>
      sessionId === 12n && text.startsWith("Both are done."),
  );
  const { log, id } = fork(demo, 12n, fixed?.cursor ?? 0n);
  const sessionId = BigInt(id);
  const said = (kind: string, text: string, ago: number): Draft => ({
    kind,
    sessionId,
    text,
    createdAtMs: BigInt(LOADED - ago),
  });
  const chats = log.chats.map((chat) =>
    chat.id === id ? { ...chat, title: "Launch page, other wording" } : chat,
  );
  return {
    ...demo,
    ...log,
    chats,
    events: append(
      log.events,
      [
        said("user", "What if the button said “Try 14 days free”?", 200_000),
        said("ai_started", "", 199_000),
        said(
          "assistant",
          "I tried it. It is a little longer, but still fits on one line on a phone.",
          190_000,
        ),
        said("user", "Compare it with “Start now”.", 130_000),
        said("ai_started", "", 129_000),
        said(
          "assistant",
          "I put both side by side. The one that names the days is clearer.",
          120_000,
        ),
      ],
      chats,
    ),
  };
}

/** Adds the chats with friends (see rooms.ts) at the end of the list. */
function withRooms(demo: Demo): Demo {
  const chats = [...demo.chats, ...ROOM_CHATS];
  return {
    ...demo,
    chats,
    order: [
      ...ROOM_CHATS.map(({ id }) => ({ kind: "chat" as const, id })),
      ...demo.order,
    ],
    events: append(demo.events, ROOM_POSTS, chats),
  };
}

/** A reaction to the event at `of`, as the engine logs one. */
function reaction(
  sessionId: bigint,
  of: bigint,
  by: "user" | "bot",
  emoji: string,
  on = true,
): Draft {
  return {
    kind: "chat_react",
    sessionId,
    text: `{"of":${String(of)},"emoji":${JSON.stringify(emoji)},"on":${String(on)},"by":"${by}"}`,
  };
}

/** The chat whose last question the bot liked, and its answer the user. */
const REACTED = 9n;

function withReactions(demo: Demo): Demo {
  const last = (kind: string) =>
    demo.events.findLast(
      (event) => event.sessionId === REACTED && event.kind === kind,
    )?.cursor ?? 0n;
  return {
    ...demo,
    events: append(
      demo.events,
      [
        reaction(REACTED, last("user"), "bot", "🫡"),
        reaction(REACTED, last("ai_started"), "user", "🎉"),
      ],
      demo.chats,
    ),
  };
}

const DEMO = withReactions(withRooms(withFork(UNFORKED)));

/** The newest event of a chat as the preview starts, for links to it. */
export function lastCursor(chat: number): number {
  const last = DEMO.events.findLast(
    ({ sessionId }) => sessionId === BigInt(chat),
  );
  return Number(last?.cursor ?? 1n);
}

/**
 * One preview's state and its memory-only actions. As with the real engine's
 * client, the actions never change and always act on the newest state, so a
 * chat just created takes a message at once.
 */
function createDemo() {
  let state = DEMO;
  const listeners = new Set<() => void>();
  const update = (next: Demo) => {
    state = next;
    for (const listener of listeners) listener();
  };
  const add = (drafts: readonly Draft[]) => {
    update({ ...state, events: append(state.events, drafts, state.chats) });
  };
  const reset = () => {
    update(DEMO);
  };
  /**
   * The answers to follow-ups sent during the open turn, for when it ends:
   * in order, each turn naming the message it answers.
   */
  const queued = (sessionId: bigint): readonly Draft[] => {
    const chat = state.chats.find((known) => known.id === Number(sessionId));
    const open = openTurn(state.events, sessionId);
    if (open === -1) return [];
    return state.events
      .slice(open + 1)
      .filter((event) => event.sessionId === sessionId && event.kind === "user")
      .flatMap((event) =>
        answers(
          sessionId,
          event.cursor,
          (chat === undefined
            ? null
            : addressees(chat, state.bots, event.text)) ?? [event.botId],
        ),
      );
  };
  const send: Engine["send"] = (
    sessionId,
    text,
    _override,
    attached,
    replyTo = 0n,
  ) => {
    const chat = state.chats.find((known) => known.id === Number(sessionId));
    const to = chat === undefined ? null : addressees(chat, state.bots, text);
    const botId = to?.[0];
    if (to === null || botId === undefined) {
      return false;
    }
    // Like the engine, a message brings a hidden chat back.
    if (chat?.hidden === true) {
      const shown = { ...chat, hidden: false };
      update({
        ...state,
        chats: state.chats.map((each) => (each === chat ? shown : each)),
      });
    }
    // Like the engine, a follow-up to an open turn waits for it to end.
    const cursor = (state.events.at(-1)?.cursor ?? 0n) + 1n;
    if (attached !== undefined) keep(cursor, attached);
    add([
      {
        kind: "user",
        sessionId,
        text,
        botId,
        replyTo,
        imageCount: attached?.images.length ?? 0,
        fileCount: attached?.files.length ?? 0,
      },
      ...(openTurn(state.events, sessionId) === -1
        ? answers(sessionId, cursor, to)
        : []),
    ]);
    return true;
  };
  const discardSend = (id: bigint) => {
    update({
      ...state,
      pending: state.pending.filter((message) => message.id !== id),
    });
  };
  const managed: ManagedChats = {
    waiting: (id) => isWaiting(state.events, BigInt(id)),
    settle: (id, error) => {
      const sessionId = BigInt(id);
      const change = MANAGED.find((known) => known.id === id);
      if (change === undefined || !isWaiting(state.events, sessionId)) return;
      add([
        { kind: "approval_approved", sessionId, approvalId: sessionId },
        {
          kind: error === null ? "result" : "error",
          sessionId,
          approvalId: sessionId,
          text: error ?? "ok",
        },
        {
          kind: "assistant",
          sessionId,
          text:
            error === null
              ? change.done
              : "That didn't work, so nothing was changed.",
        },
        ...queued(sessionId),
      ]);
    },
  };
  const jobs: JobsDemo = {
    cursor: () => state.events.at(-1)?.cursor ?? 0n,
    add: (chat, bot, kind, text) => {
      add([{ kind, text, sessionId: BigInt(chat), botId: BigInt(bot) }]);
    },
  };
  const inbox: InboxDemo = {
    bots: () => state.bots,
    chats: () => readTree(state).chats,
    events: () => state.events,
    add,
  };
  const rooms: RoomsDemo = {
    chats: () => state.chats,
    events: () => state.events,
    add,
    rename: (chat, title) => {
      update({
        ...state,
        chats: state.chats.map((each) =>
          each.id === chat ? { ...each, title } : each,
        ),
      });
    },
  };
  return {
    managed,
    inbox,
    jobs,
    rooms,
    get: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    actions: {
      chatRooms: true,
      roomSignals,
      pair: reset,
      disconnect: reset,
      refresh: () => {
        // Fixture data has nothing newer to load.
      },
      send,
      ...uploads,
      branches: branchesOf(
        () => state,
        (log) => {
          update({ ...state, ...log });
        },
      ),
      react: (sessionId, cursor, emoji, on) => {
        add([reaction(sessionId, cursor, "user", emoji, on)]);
        return Promise.resolve();
      },
      retrySend: (id) => {
        const message = state.pending.find((known) => known.id === id);
        if (message === undefined) return Promise.resolve(false);
        discardSend(id);
        const { sessionId, text, replyTo } = message;
        return Promise.resolve(
          send(sessionId, text, undefined, undefined, replyTo),
        );
      },
      discardSend,
      quotes: (_sessionId, cursors) =>
        Promise.resolve(
          cursors.includes(OLD)
            ? [
                {
                  cursor: OLD,
                  role: "assistant",
                  botId: 4n,
                  text: "The launch page goes live **Thursday at 10:00**.",
                  imageCount: 0,
                  fileCount: 0,
                },
              ]
            : [],
        ),
      decide: (approvalId, approve) => {
        if (isManaged(approvalId)) {
          // As in the engine, only `/api/manage` approves one of these.
          if (approve || !isWaiting(state.events, approvalId)) return;
          const sessionId = approvalId;
          add([
            { kind: "approval_denied", sessionId, approvalId },
            {
              kind: "assistant",
              sessionId,
              text: "Okay, I left everything as it was.",
            },
            ...queued(sessionId),
          ]);
          return;
        }
        const sessionId = state.events.find(
          (event) => event.approvalId === approvalId,
        )?.sessionId;
        if (sessionId === undefined) return;
        add([
          {
            kind: approve ? "approval_approved" : "approval_denied",
            sessionId,
            approvalId,
          },
          ...(approve
            ? [
                {
                  kind: "result",
                  sessionId,
                  approvalId,
                  text: approvalId === 1n ? "Moved 2 to Trash" : "Done",
                },
              ]
            : []),
        ]);
      },
      cancel: (sessionId) => {
        // A tool call cut off by the stop ends without output.
        const last = state.events.findLast(
          (event) => event.sessionId === sessionId,
        );
        add([
          ...(last?.kind === "ai_tool"
            ? [
                {
                  kind: "error",
                  sessionId,
                  text: "unavailable",
                  callId: last.cursor,
                },
              ]
            : []),
          { kind: "ai_cancelled", sessionId },
          ...(isWaiting(state.events, sessionId)
            ? [
                {
                  kind: "approval_denied",
                  sessionId,
                  approvalId: sessionId,
                  text: "expired",
                },
              ]
            : []),
          ...queued(sessionId),
        ]);
        return Promise.resolve(true);
      },
      grant: (nodeId, scopes, botIds) => {
        update({
          ...state,
          nodes: state.nodes.map((node) =>
            // An online one offers everything but a browser.
            node.id === nodeId
              ? {
                  ...node,
                  scopes,
                  effective: node.online ? scopes & 23 : 0,
                  ...(botIds === undefined ? {} : { bot_ids: botIds }),
                }
              : node,
          ),
        });
        return Promise.resolve(true);
      },
      renameNode: (nodeId, name) => {
        const renamed = <T extends { id: number; name?: string }>(entry: T) => {
          if (entry.id !== nodeId) return entry;
          const next = { ...entry };
          const named: { name?: string } = next;
          if (name === null) delete named.name;
          else named.name = name;
          return next;
        };
        update({
          ...state,
          nodes: state.nodes.map(renamed),
          devices: state.devices.map(renamed),
        });
        return Promise.resolve(true);
      },
      revoke: (id) => {
        if (BigInt(id) === SELF) {
          reset();
          return;
        }
        const linked = state.devices.find(
          (device) => device.linked_device_id === id,
        );
        const left = (entry: { readonly id: number }) =>
          entry.id !== id && entry.id !== linked?.id;
        update({
          ...state,
          nodes: state.nodes.filter(left),
          devices: state.devices.filter(left),
        });
      },
      createBot: (name, onCreated, ai, imported) => {
        if (imported !== undefined) {
          return Promise.resolve("Connect to an engine to import a bot.");
        }
        const id = nextId(state.bots);
        const session = nextId(state.chats);
        addBotAi(id, ai);
        update({
          ...state,
          bots: [...state.bots, { id, name, sessionId: BigInt(session) }],
          chats: [...state.chats, room(session, id, PRIMARY_TITLE)],
          order: [{ kind: "chat", id: session }, ...state.order],
        });
        onCreated(BigInt(session));
        return undefined;
      },
      changeTree: (...changes) => {
        let id = 0;
        for (const change of changes) {
          const checked = checkChange(change);
          const applied =
            checked === null ? "invalid" : applyChange(state, checked);
          if (typeof applied === "string") {
            return Promise.reject(
              new RequestError(applied === "conflict" ? 409 : 400, applied),
            );
          }
          if (applied.demo !== state) update(applied.demo);
          id = applied.id;
        }
        return Promise.resolve(id);
      },
    } satisfies Partial<Engine>,
  };
}

/** What was done to posts of friend and group chats, by post. */
function changesOf(events: readonly ChatEvent[]) {
  const changes = new Map<string, ChatEvent[]>();
  for (const event of events.filter(isPostChange)) {
    const { of = "" } = event.post ?? {};
    changes.set(of, [...(changes.get(of) ?? []), event]);
  }
  return changes;
}

/** The preview's engine: fixture data plus memory-only actions. */
export function useFixtureEngine(): Engine {
  const [demo] = useState(createDemo);
  const state = useSyncExternalStore(demo.subscribe, demo.get);
  // Before any effect of the chat shown, which reads its approval's request
  // at once and takes a refusal for its end.
  useLayoutEffect(() => connectManaged(demo.managed), [demo]);
  useLayoutEffect(() => connectInbox(demo.inbox), [demo]);
  useLayoutEffect(() => connectJobs(demo.jobs), [demo]);
  useLayoutEffect(() => connectRooms(demo.rooms), [demo]);
  useLayoutEffect(
    () =>
      connectArchived(
        () => readTree(demo.get()),
        () => demo.get().events,
        BOTS,
      ),
    [demo],
  );

  return useMemo(
    () => ({
      ...demo.actions,
      bots: state.bots,
      nodes: state.nodes,
      // Its live view would open a real socket; the preview has no sample.
      defaultBrowser: false,
      devices: state.devices,
      events: state.events,
      postChanges: changesOf(state.events),
      pending: state.pending,
      tree: readTree(state),
      status: "online",
      error: null,
      deviceId: SELF,
      key: PREVIEW_KEY,
    }),
    [state, demo],
  );
}
