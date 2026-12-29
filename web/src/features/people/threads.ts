import { useEffect, useState, useSyncExternalStore } from "react";

import type { Engine } from "../connection";
import { displayLabels } from "../labels";
import { oneLine } from "../roster/summary";
import { searchKey } from "../roster/TreeDialogModel";
import { handle } from "./address";
import { chatParticipants, roomBotLabel } from "./roomMentions";
import {
  isDirectReview,
  memberLabel,
  repeatedNames,
  type Contact,
  type Local,
  type People,
} from "./types";

export interface SharedThread {
  id: string;
  title: string;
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
  pending: boolean;
  unread: number;
}

/** A legacy invitation host can name any ID. Only Friends chats claim contacts. */
function thread(
  local: Local,
  friends: Map<string, Contact>,
  repeated: ReadonlySet<string>,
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
  const title =
    !group && peerLabel ? peerLabel : oneLine(room.title || names.join(", "));
  const directOwner = room.direct ? (peerLabel ?? names[0]) : undefined;
  const message = room.messages.at(-1);
  const author = room.members.find(({ id }) => id === message?.author);
  const speaker = message?.via_bot
    ? `${roomBotLabel(room.members, message.author, message.author_bot)} (bot)`
    : author?.id === me
      ? "You"
      : author && (peer === undefined || bots.length > 0)
        ? memberLabel(author, room.members)
        : undefined;
  const preview =
    message === undefined
      ? room.status === "open"
        ? "Inviting"
        : "No messages yet"
      : oneLine(speaker ? `${speaker}: ${message.text}` : message.text);
  return {
    id: room.id,
    title: room.direct
      ? oneLine(bots.join(", "))
      : !local.local || bots.length === 0 || group
        ? title
        : `${title} · ${oneLine(bots.join(", "))}`,
    directOwner,
    avatar: room.direct ? "" : (peer?.avatar ?? ""),
    peers: room.direct ? [] : peers,
    ...(authors && { authors }),
    bots,
    botIds: participants.map(({ botId }) => botId),
    summary: preview,
    search: searchKey(
      [title, ...names, ...handles, ...bots, preview].join("\n"),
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
  }: Pick<Engine, "roomReads" | "markRead"> = {},
): SharedThread[] {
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
  const [last, setLast] = useState({
    people: null as People | null,
    contacts,
    reading,
    reads,
    counts: new Map<string, number>(),
    threads: NONE,
  });
  if (people === null) return NONE;
  if (
    people === last.people &&
    contacts === last.contacts &&
    reading === last.reading &&
    reads === last.reads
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
    // A mark can be ahead of the messages polled here so far.
    const before = Math.max(
      reads.get(id) ?? 0,
      closed || last.people === null || reading === id
        ? messages.length
        : (last.counts.get(id) ??
            // A first delivery can contain both history and new posts.
            local.room.members.find((member) => member.id === local.me)
              ?.joined_after ??
            0),
    );
    counts.set(id, before);
    // A poll can include a post I sent before leaving the chat. As in the
    // conversation, my bot's posts are distinct from my own.
    let unread = 0;
    for (let index = before; index < messages.length; index += 1) {
      const message = messages[index];
      if (!message || (message.author === local.me && !message.via_bot))
        continue;
      // A multi-address question is appended atomically in adjacent rows.
      if (
        message.batch === undefined ||
        message.batch !== messages[index - 1]?.batch
      )
        unread++;
    }
    threads.push({
      ...thread(local, friends, repeated),
      closed,
      pending: !closed && pending.has(id),
      unread,
    });
  }
  const labels = displayLabels(threads, ({ title }) => title);
  for (const entry of threads)
    entry.title = labels.get(entry.id) ?? entry.title;
  setLast({ people, contacts, reading, reads, counts, threads });
  return threads;
}
