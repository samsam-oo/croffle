import { useState, useSyncExternalStore } from "react";

import { displayLabels } from "../labels";
import { oneLine } from "../roster/summary";
import { searchKey } from "../roster/TreeDialogModel";
import { memberLabel, type Contact, type Local, type People } from "./types";

export interface SharedThread {
  id: string;
  title: string;
  avatar: string;
  summary: string;
  search: string;
  pending: boolean;
  unread: number;
}

/** A remote host can name any ID. Only a local chat can claim a contact. */
function thread(local: Local, friends: Map<string, Contact>) {
  const { room, me } = local;
  const others = room.members.filter((member) => member.id !== me);
  const peer = local.local && others.length === 1 ? others[0] : undefined;
  const friend = peer === undefined ? undefined : friends.get(peer.id);
  const names = others.map((member) => memberLabel(member, room.members));
  const bots = room.members.flatMap(({ bot }) => (bot === null ? [] : [bot]));
  const who = peer === undefined ? room.title : (friend?.name ?? peer.name);
  const title = oneLine(who || names.join(", "));
  const message = room.messages.at(-1);
  const author = room.members.find(({ id }) => id === message?.author);
  const speaker = message?.via_bot
    ? author?.bot
    : author?.id === me
      ? "You"
      : author?.name;
  const preview =
    message === undefined
      ? room.status === "open"
        ? "Inviting"
        : "No messages yet"
      : oneLine(speaker ? `${speaker}: ${message.text}` : message.text);
  const handles = local.local
    ? others.map(({ id }) => {
        const contact = friends.get(id);
        return contact === undefined ? "" : `@${contact.username}`;
      })
    : [];
  return {
    id: room.id,
    title:
      peer === undefined || bots.length === 0
        ? title
        : `${title} · ${oneLine(bots.join(", "))}`,
    avatar: friend?.avatar ?? "",
    summary:
      room.status === "closed"
        ? `Closed · ${preview}`
        : local.local
          ? preview
          : `Other engines · ${preview}`,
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
  const threads = people.rooms.map((local) => {
    const { id, messages } = local.room;
    const before =
      last.people === null || reading === id
        ? messages.length
        : (last.counts.get(id) ?? 0);
    counts.set(id, before);
    // A poll can include a post I sent before leaving the chat. As in the
    // conversation, my bot's posts are distinct from my own.
    let unread = 0;
    for (let index = before; index < messages.length; index += 1) {
      const message = messages[index];
      if (message && (message.author !== local.me || message.via_bot)) {
        unread++;
      }
    }
    return {
      ...thread(local, friends),
      pending: pending.has(id),
      unread,
    };
  });
  const labels = displayLabels(threads, ({ title }) => title);
  for (const entry of threads)
    entry.title = labels.get(entry.id) ?? entry.title;
  setLast({ people, contacts, reading, counts, threads });
  return threads;
}
