import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import { t, useLocale } from "../../i18n";
import { startWithChatTitles } from "../chat/chatReferences";
import { attachmentsLabel } from "../chat/text";
import type { Engine, LastMessage } from "../connection";
import { Kept } from "../chat/kept";
import { directLabel, displayLabels, type ChatLabel } from "../labels";
import { oneLine } from "../roster/summary";
import { searchKey } from "../roster/TreeDialogModel";
import { handle } from "./address";
import { rosterBot, shownText } from "./roomLog";
import { chatParticipants, roomBotLabel } from "./roomMentions";
import { isSilent } from "./roomRows";
import {
  isDirectReview,
  memberLabel,
  repeatedNames,
  type Contact,
  type Local,
  type Message,
  type People,
  type Timeline,
} from "./types";

export interface SharedThread {
  id: string;
  title: string;
  /** Whom it is with, where a one-to-one chat goes by a title of its own. */
  aside?: string | undefined;
  /** With one other person, or with the bots of one friend. */
  oneToOne?: boolean;
  avatar: string;
  peers?: readonly (Pick<Contact, "id" | "name" | "avatar"> & {
    username?: string | undefined;
  })[];
  /** Include former participants when attributing history, never in the title. */
  authors?: readonly Pick<Contact, "id" | "avatar">[];
  bots?: readonly string[];
  botIds?: readonly (number | undefined)[];
  directOwner?: string | undefined;
  summary: string;
  search: string;
  closed?: boolean;
  /** Closed-room history only; kept by reference for explicit archive search. */
  readonly history?: Pick<Local, "room" | "sent_at"> | undefined;
  /** The room, where its posts are in the log. */
  readonly log?: Local | undefined;
  pending: boolean;
  unread: number;
}

/**
 * The title someone gave a room. The engine titles any other by its members,
 * "Jo, Kai", and leaves that as it was when they are renamed or leave. So a
 * title that lists the name of anyone who is or was in it isn't one.
 */
function givenTitle(
  { title, members }: Timeline,
  friends: ReadonlyMap<string, Contact> | undefined,
): string | null {
  const list = `, ${title}, `;
  const listed = (name: string | undefined) =>
    name !== undefined && list.includes(`, ${name}, `);
  return members.some(
    ({ id, name }) => listed(name) || listed(friends?.get(id)?.name),
  )
    ? null
    : oneLine(title);
}

/** Who wrote a post, as the chat list says it. */
function speakerOf(
  { me, room: { members } }: Pick<Local, "me" | "room">,
  {
    author,
    author_bot: bot,
    via_bot: viaBot,
  }: Pick<Message, "author" | "author_bot" | "via_bot">,
  say = t,
): string {
  if (viaBot)
    return say("people.chat.previewBot", {
      name: roomBotLabel(members, author, bot, say),
    });
  if (author === me) return say("people.you");
  const member = members.find(({ id }) => id === author);
  return member === undefined ? "" : memberLabel(member, members);
}

/** Who wrote a post of the log; empty while the room is not known. */
export function postSpeaker(
  local: Local | undefined,
  { author = "", authorBot = 0 }: Pick<LastMessage, "author" | "authorBot">,
  say = t,
): string {
  if (local === undefined) return "";
  const bot =
    authorBot === 0
      ? undefined
      : rosterBot(local.room.members, author, authorBot, null);
  return speakerOf(
    local,
    {
      author,
      via_bot: authorBot !== 0,
      ...(bot === undefined ? {} : { author_bot: bot }),
    },
    say,
  );
}

/**
 * The latest post of a chat on one line, led by who wrote it, but for the
 * other person where there is nobody else.
 */
export function postPreview(
  thread: SharedThread | undefined,
  post: LastMessage,
  say = t,
): string {
  const local = thread?.log;
  const text =
    startWithChatTitles(shownText(post.text, say)) ||
    attachmentsLabel(post.imageCount ?? 0, post.fileCount ?? 0, say);
  const alone =
    thread?.oneToOne === true &&
    thread.bots?.length === 0 &&
    post.author !== local?.me;
  const speaker = alone ? "" : postSpeaker(local, post, say);
  return oneLine(speaker === "" ? text : `${speaker}: ${text}`);
}

/** A legacy invitation host can name any ID. Only Friends chats claim contacts. */
function thread(
  local: Local,
  friends: Map<string, Contact>,
  repeated: ReadonlySet<string>,
  /** What the chat tree calls it. */
  asked: string | undefined,
) {
  const { room, me } = local;
  const others = room.members.filter(
    (member) => member.id !== me && member.left_after === undefined,
  );
  const handles: string[] = [];
  const peers = others.map(({ id, name }) => {
    const friend = local.local ? friends.get(id) : undefined;
    if (friend) handles.push(handle(friend.username));
    return {
      id,
      name: friend?.name ?? name,
      username: friend?.username.includes("@") ? friend.username : undefined,
      avatar: friend?.avatar ?? "",
    };
  });
  let authors: Pick<Contact, "id" | "avatar">[] | undefined;
  if (local.local) {
    for (const { id, left_after } of room.members) {
      if (left_after === undefined || id === me) continue;
      const friend = friends.get(id);
      if (!friend) continue;
      authors ??= [...peers];
      authors.push({ id, avatar: friend.avatar });
    }
  }
  const peer = local.local && peers.length === 1 ? peers[0] : undefined;
  const names = others.map((member) => memberLabel(member, room.members));
  const participants = chatParticipants(local);
  const bots = participants.map(({ label }) => label);
  const group = others.length > 1 || bots.length > 1;
  const peerLabel =
    peer?.username && repeated.has(peer.name)
      ? `${oneLine(peer.name)} · ${peer.username}`
      : peer && oneLine(peer.name);
  const botNames = oneLine(bots.join(", "));
  const direct = room.direct === true;
  const oneToOne = direct || (others.length === 1 && !group);
  let label: ChatLabel;
  if (direct) {
    // The engine names one by its first question, once there is one.
    const own = oneLine(asked ?? "");
    label = directLabel(botNames, own === room.title ? null : own || null);
  } else if (oneToOne) {
    const name = peerLabel ?? oneLine(names.join(", "));
    label = directLabel(
      bots.length === 0 ? name : `${name} · ${botNames}`,
      givenTitle(room, local.local ? friends : undefined),
    );
  } else {
    const title = oneLine(room.title || names.join(", "));
    label = {
      heading:
        !local.local || bots.length === 0 || group
          ? title
          : `${title} · ${botNames}`,
    };
  }
  const directOwner = direct ? (peerLabel ?? names[0]) : undefined;
  const message = room.messages.findLast(
    (post) =>
      post.kind !== "change" &&
      post.kind !== "note" &&
      post.deleted !== true &&
      !isSilent(post),
  );
  const speaker =
    message === undefined ||
    // The other person, where there is nobody else.
    (!message.via_bot &&
      message.author !== me &&
      peer !== undefined &&
      bots.length === 0)
      ? ""
      : speakerOf(local, message);
  const preview =
    message === undefined
      ? room.status === "open"
        ? t("people.chat.inviting")
        : t("people.chat.empty")
      : oneLine(speaker === "" ? message.text : `${speaker}: ${message.text}`);
  return {
    id: room.id,
    title: label.heading,
    aside: label.aside,
    oneToOne,
    directOwner,
    avatar: direct ? "" : (peer?.avatar ?? ""),
    peers: direct ? [] : peers,
    ...(authors && { authors }),
    bots,
    botIds: participants.map(({ botId }) => botId),
    summary: preview,
    search: searchKey(
      [
        label.heading,
        label.aside,
        directOwner,
        ...names,
        ...handles,
        ...bots,
        preview,
      ].join("\n"),
    ),
  };
}

function subscribe(onChange: () => void) {
  document.addEventListener("visibilitychange", onChange);
  return () => {
    document.removeEventListener("visibilitychange", onChange);
  };
}

const NONE: SharedThread[] = [];
const NO_READS: NonNullable<Engine["roomReads"]> = new Map();

/** Timelines are append-only. Like bot chats, count from this page's first
 * snapshot, and clear only when the chat is actually in view, here or on
 * another device, whose marks `roomReads` holds. */
export function useThreads(
  people: People | null,
  contacts: Contact[] | null,
  selected: string | null,
  {
    roomReads: reads = NO_READS,
    markRead,
    tree,
  }: Pick<Engine, "roomReads" | "markRead" | "tree"> = {},
): SharedThread[] {
  // The summaries have texts of the app in them.
  const locale = useLocale();
  const visible = useSyncExternalStore(subscribe, () => !document.hidden);
  const reading = visible ? selected : null;
  const shown =
    reading === null
      ? undefined
      : people?.rooms.find(({ room }) => room.id === reading);
  // The others count no messages, so there is nothing to clear elsewhere.
  const seen =
    shown === undefined ||
    shown.room.status === "closed" ||
    isDirectReview(shown)
      ? 0
      : shown.room.messages.length;
  useEffect(() => {
    if (reading !== null && seen > 0)
      markRead?.({ room: reading, count: seen });
  }, [markRead, reading, seen]);
  const [kept] = useState(() => new Kept<ReadonlyMap<string, string>>());
  const titles = useMemo(
    () =>
      kept.of(
        new Map(
          tree?.chats.flatMap(({ room, title }) =>
            room === undefined ? [] : [[room, title]],
          ),
        ),
      ),
    [kept, tree?.chats],
  );
  const [last, setLast] = useState({
    people: null as People | null,
    titles,
    contacts,
    reading,
    reads,
    locale,
    counts: new Map<string, number>(),
    threads: NONE,
  });
  if (people === null) return NONE;
  if (
    people === last.people &&
    titles === last.titles &&
    contacts === last.contacts &&
    reading === last.reading &&
    reads === last.reads &&
    locale === last.locale
  )
    return last.threads;

  const counts = new Map<string, number>();
  const pending = new Set(people.pending.map(({ room }) => room));
  const friends = new Map<string, Contact>();
  for (const contact of contacts ?? [])
    if (contact.relation === "friend") friends.set(contact.id, contact);
  const repeated = repeatedNames(contacts ?? []);
  const threads: SharedThread[] = [];
  for (const local of people.rooms) {
    if (isDirectReview(local)) continue;
    const { id, messages, status } = local.room;
    const closed = status === "closed";
    // A mark can be ahead of the messages polled here so far. What came before
    // I did, also when I came back, is history.
    const before = Math.max(
      reads.get(id) ?? 0,
      local.room.members.find((member) => member.id === local.me)
        ?.joined_after ?? 0,
      closed || last.people === null || reading === id
        ? messages.length
        : (last.counts.get(id) ?? 0),
    );
    counts.set(id, before);
    // A poll can include a post I sent before leaving the chat. As in the
    // conversation, my bot's posts are distinct from my own.
    let unread = 0;
    for (let index = before; index < messages.length; index += 1) {
      const message = messages[index];
      if (
        !message ||
        message.kind === "change" ||
        message.kind === "note" ||
        message.deleted === true ||
        (message.author === local.me && !message.via_bot) ||
        isSilent(message)
      )
        continue;
      // A multi-address question is appended atomically in adjacent rows.
      if (
        message.batch === undefined ||
        message.batch !== messages[index - 1]?.batch
      )
        unread++;
    }
    threads.push({
      ...thread(local, friends, repeated, titles.get(id)),
      closed,
      history: closed && local.log === undefined ? local : undefined,
      log: local.log === undefined ? undefined : local,
      pending: !closed && pending.has(id),
      unread,
    });
  }
  const labels = displayLabels(threads, ({ title }) => title);
  for (const entry of threads)
    entry.title = labels.get(entry.id) ?? entry.title;
  setLast({
    people,
    titles,
    contacts,
    reading,
    reads,
    locale,
    counts,
    threads,
  });
  return threads;
}
