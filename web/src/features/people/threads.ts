import { useState, useSyncExternalStore } from "react";

import { displayLabels } from "../labels";
import { oneLine } from "../roster/summary";
import { searchKey } from "../roster/TreeDialogModel";
import { handle } from "./address";
import { roomBotLabel, roomParticipants } from "./roomMentions";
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
  bots?: readonly string[];
  directOwner?: string | undefined;
  summary: string;
  search: string;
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
  const peer = local.local && peers.length === 1 ? peers[0] : undefined;
  const names = others.map((member) => memberLabel(member, room.members));
  const bots = roomParticipants(room.members).map(({ label }) => label);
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
    bots,
    summary:
      room.status === "closed"
        ? `Closed · ${preview}`
        : local.local
          ? preview
          : `Invite room · ${preview}`,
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

/** Timelines are append-only. Like bot chats, count from this page's first
 * snapshot, and clear only when the chat is actually in view. */
export function useThreads(
  people: People | null,
  contacts: Contact[] | null,
  selected: string | null,
): SharedThread[] {
  const visible = useSyncExternalStore(subscribe, () => !document.hidden);
  const reading = visible ? selected : null;
  const [last, setLast] = useState({
    people: null as People | null,
    contacts,
    reading,
    counts: new Map<string, number>(),
    threads: NONE,
  });
  if (people === null) return NONE;
  if (
    people === last.people &&
    contacts === last.contacts &&
    reading === last.reading
  )
    return last.threads;

  const counts = new Map<string, number>();
  const pending = new Set(people.pending.map(({ room }) => room));
  const friends = new Map(contacts?.map((contact) => [contact.id, contact]));
  const repeated = repeatedNames(contacts ?? []);
  const threads: SharedThread[] = [];
  for (const local of people.rooms) {
    if (isDirectReview(local)) continue;
    const { id, messages } = local.room;
    const before =
      last.people === null || reading === id
        ? messages.length
        : (last.counts.get(id) ??
          // A first delivery can contain both history and new posts.
          local.room.members.find((member) => member.id === local.me)
            ?.joined_after ??
          0);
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
      pending: pending.has(id),
      unread,
    });
  }
  const labels = displayLabels(threads, ({ title }) => title);
  for (const entry of threads)
    entry.title = labels.get(entry.id) ?? entry.title;
  setLast({ people, contacts, reading, counts, threads });
  return threads;
}
