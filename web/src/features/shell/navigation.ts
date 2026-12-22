/**
 * Which page is open, kept in the path of the address bar so that a copied
 * link or a new window opens the same one: `/chats` (the list), `/chats/new`,
 * `/chats/<chat ID>`, a message of it as
 * `/chats/<chat ID>/messages/<event cursor>`, `/settings` (the list), and
 * `/settings/<section>`, also with a bot's page as
 * `/settings/bot-settings/<bot ID>`. `/` leaves the choice to the app.
 * Settings open over a chat, which their address does not name: the history
 * entry remembers it with its message, and without that the app picks one.
 * Never put titles, message text, or anything secret here.
 */
import { useSyncExternalStore } from "react";

type RouteParam = "chat" | "settings";

/**
 * The pages open, each as its value or null; see `navigate`. A chat opened at
 * a message is its path below `/chats`; see `messagePage`.
 */
type Route = Readonly<Record<RouteParam, string | null>>;

/** The value of a list, whose address is the bare `/chats` or `/settings`. */
const LIST = "list";
const CHATS_PATH = "/chats";
const SETTINGS_PATH = "/settings";
/** The engine numbers its events with signed 64-bit integers. */
const MAX_CURSOR = 2n ** 63n - 1n;
/** The address of the design preview, which exists in development only. */
const PREVIEW_HASH = "#design-preview-app";

/** What a history entry holds here, beside anything others keep in it. */
interface EntryState {
  /** The chat page under the settings; null where the path names it. */
  readonly backgroundChat?: unknown;
}

/**
 * The value `path` names below `root`, or null outside of it. It may name no
 * page, such as "" for `/chats/`; the views replace those.
 */
function valueAt(path: string, root: string): string | null {
  if (path === root) {
    return LIST;
  }
  if (!path.startsWith(`${root}/`)) {
    return null;
  }
  const value = path.slice(root.length + 1);
  // The list has one address only.
  return value === LIST ? "" : value;
}

function currentRoute(): Route {
  const { pathname } = window.location;
  const settings = valueAt(pathname, SETTINGS_PATH);
  if (settings === null) {
    return { chat: valueAt(pathname, CHATS_PATH), settings };
  }
  const state = window.history.state as EntryState | null;
  const chat = state?.backgroundChat;
  return { chat: typeof chat === "string" ? chat : null, settings };
}

/** The chat and the message `page` names, or null when it names no message. */
function messagePage(
  page: string | null,
): { readonly chat: string; readonly cursor: bigint } | null {
  const [, chat, digits] =
    /^(\d+)\/messages\/([1-9]\d{0,18})$/.exec(page ?? "") ?? [];
  if (
    chat === undefined ||
    digits === undefined ||
    parseRouteId(chat) === null
  ) {
    return null;
  }
  const cursor = BigInt(digits);
  return cursor <= MAX_CURSOR ? { chat, cursor } : null;
}

/** `pushState` and `replaceState` fire no event, so `navigate` calls these. */
const listeners = new Set<() => void>();

function subscribe(onChange: () => void): () => void {
  listeners.add(onChange);
  window.addEventListener("popstate", onChange);
  return () => {
    listeners.delete(onChange);
    window.removeEventListener("popstate", onChange);
  };
}

/**
 * The value of the chat or settings page open, `list` for its list, or null
 * for none, also after Back and Forward. A chat opened at a message is that
 * chat; see `useMessageCursor`.
 */
export function useRouteParam(name: RouteParam): string | null {
  return useSyncExternalStore(subscribe, () => {
    const page = currentRoute()[name];
    return name === "chat" ? (messagePage(page)?.chat ?? page) : page;
  });
}

/**
 * The cursor of the message the open page names in the chat `sessionId`, also
 * behind the settings; null when it names none or another chat's.
 */
export function useMessageCursor(sessionId: bigint): bigint | null {
  return useSyncExternalStore(subscribe, () => {
    const message = messagePage(currentRoute().chat);
    return message?.chat === String(sessionId) ? message.cursor : null;
  });
}

/**
 * The link to the message at `cursor` in the chat `sessionId`. It takes only
 * the origin of the open address, whose query and fragment may hold anything.
 */
export function messageUrl(sessionId: bigint, cursor: bigint): string {
  const url = new URL(
    `${CHATS_PATH}/${String(sessionId)}/messages/${String(cursor)}`,
    window.location.origin,
  );
  if (import.meta.env.DEV && window.location.hash === PREVIEW_HASH) {
    url.hash = PREVIEW_HASH;
  }
  return url.href;
}

/**
 * Opens the page `value` names, or closes it with null; closing the settings
 * returns to the chat under them. A page the user opens is pushed; one the
 * app falls back to replaces the current entry, as does any chat under open
 * settings, whose address stays the same. Without a change it does nothing,
 * so no entry repeats the one before it. A chat opened at a message is
 * another page than the chat itself, which thus lets go of the message.
 */
export function navigate(
  name: RouteParam,
  value: string | null,
  mode: "push" | "replace" = "push",
): void {
  const before = currentRoute();
  if (before[name] === value) {
    return;
  }
  const chat = name === "chat" ? value : before.chat;
  const settings = name === "settings" ? value : before.settings;
  const [root, page] =
    settings === null ? [CHATS_PATH, chat] : [SETTINGS_PATH, settings];
  const url = new URL(window.location.href);
  url.pathname = page === null ? "/" : page === LIST ? root : `${root}/${page}`;
  // Older links named the pages in the query. The rest of it stays as it is.
  for (const key of ["chat", "settings"]) {
    if (url.searchParams.has(key)) {
      url.searchParams.delete(key);
    }
  }
  const state: EntryState = {
    ...(window.history.state as EntryState | null),
    backgroundChat: settings === null ? null : chat,
  };
  if (mode === "push" && (name === "settings" || settings === null)) {
    window.history.pushState(state, "", url);
  } else {
    window.history.replaceState(state, "", url);
  }
  for (const notify of listeners) {
    notify();
  }
}

/** The ID `value` stands for: a positive decimal without leading zeros. */
export function parseRouteId(value: string | null): number | null {
  if (value === null || !/^[1-9]\d*$/.test(value)) {
    return null;
  }
  const id = Number(value);
  return Number.isSafeInteger(id) ? id : null;
}
