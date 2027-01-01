/**
 * Which page is open, kept in the path of the address bar so that a copied
 * link or a new window opens the same one: `/chats` (the list), `/chats/new`,
 * `/chats/new-bot`, `/chats/inbox`, `/chats/<chat ID>`, a message of it as
 * `/chats/<chat ID>/messages/<event cursor>`, `/settings` (the list), and
 * `/settings/<section>`, also with a bot's page as
 * `/settings/bot-settings/<bot ID>` or with what a page has open below it
 * (see `detailRoute.ts`). `/` leaves the choice to the app.
 * A new chat may name who it is to, its lead first, as
 * `/chats/new?bots=<bot ID>,<bot ID>`, and a chat the screen open in it, as
 * `/chats/<chat ID>/screen/<node ID>` or
 * `/chats/<chat ID>/browser/<node ID or default>`, with `/bots/<bot ID>`
 * after a browser that is not the lead's.
 * No other query names anything, and none stays in the address.
 * Settings open over a chat, which their address does not name: the history
 * entry remembers it with its message, and without that the app picks one.
 * Never put titles, message text, or anything secret here.
 */
import {
  createContext,
  useContext,
  useLayoutEffect,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import {
  browserMoved,
  focusQuietly,
  highlightOnce,
  insteadOfBack,
  leaveThen,
  wouldLose,
} from "../../ui";
import { MAX_MEMBERS } from "../connection/tree";
import type { Bot } from "../connection/types";
import type { Item } from "../inbox/api";

type RouteParam = "chat" | "settings";

/**
 * The pages open, each as its value or null; see `navigate`. A chat page is
 * its whole path below `/chats`, a new chat's with the bots it is to, as
 * `new?bots=7,3`; see `parseChatPage`.
 */
type Route = Readonly<Record<RouteParam, string | null>>;

/** The value of a list, whose address is the bare `/chats` or `/settings`. */
const LIST = "list";
const CHATS_PATH = "/chats";
const SETTINGS_PATH = "/settings";
/** The new chat, in the place of a chat's ID. */
const NEW = "new";
/** Names the bots of a page: the query field of a new chat, else a step. */
const BOTS = "bots";
/** The engine's default browser, in the place of a node's ID. */
const DEFAULT_BROWSER = "default";
/** The engine numbers its events with signed 64-bit integers. */
const MAX_CURSOR = 2n ** 63n - 1n;
/** The address of the design preview, which exists in development only. */
const PREVIEW_HASH = "#design-preview-app";

/** What a history entry holds here, beside anything others keep in it. */
interface EntryState {
  /** Only the mounted workspace knows this entry's neighbors. */
  workspaceEntry?: string;
  /** A temporary URL layer; its caller is kept in memory, never in the link. */
  temporaryPage?: string;
  /** The chat page under the settings; null where the path names it. */
  readonly backgroundChat?: unknown;
  /** An overlay for this workspace mount only, never part of a copied link. */
  botProfile?: { readonly mount: string; readonly id: number };
  /** Opaque: only this workspace knows which chat the details belong to. */
  chatDetails?: string;
  /** Only opaque IDs. A decision's text never belongs in browser history. */
  inbox?: InboxDestination;
  /**
   * The chat (`ChatPage.parent`) that the Inbox opened and still stands
   * beside or behind. It names no item, so unlike `inbox` it outlasts a
   * reload. Never part of a copied link, which opens beside the chat list.
   */
  fromInbox?: string;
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

/** The path and the query of `page`, the latter empty when it has none. */
function splitPage(page: string): readonly [path: string, query: string] {
  const at = page.indexOf("?");
  return at === -1 ? [page, ""] : [page.slice(0, at), page.slice(at + 1)];
}

/**
 * The chat page at `path` with all that `query` may name there: the bots of
 * a new chat, always spelled the same.
 */
function chatPageAt(path: string | null, query: string): string | null {
  return path === NEW ? newChatPage(parseRecipients(query) ?? []) : path;
}

/** The pages open now; a component follows them with `useRouteParam`. */
export function currentRoute(): Route {
  const { pathname, search } = window.location;
  const settings = valueAt(pathname, SETTINGS_PATH);
  if (settings === null) {
    const path = valueAt(pathname, CHATS_PATH);
    return { chat: chatPageAt(path, search.slice(1)), settings };
  }
  const state = window.history.state as EntryState | null;
  const chat = state?.backgroundChat;
  return {
    chat: typeof chat === "string" ? chatPageAt(...splitPage(chat)) : null,
    settings,
  };
}

/** A screen open in a chat, for its user to watch. */
export interface ViewerRoute {
  /** The node it is on; null for the engine's default browser. */
  readonly nodeId: number | null;
  /** Whose browser it is; null for the lead's, and for a computer. */
  readonly botId: number | null;
  readonly source: "computer" | "browser";
}

/** What a chat page names. */
interface ChatPage {
  /** The page itself, below `/chats`. */
  readonly page: string | null;
  /** The chat or new chat it opens; the page itself when it names no more. */
  readonly parent: string | null;
  /** The message the chat opens at. */
  readonly cursor: bigint | null;
  /** The screen open in the chat. */
  readonly viewer: ViewerRoute | null;
  /** The bots a new chat is to, its lead first. */
  readonly recipients: readonly number[] | null;
}

function parseCursor(digits: string): bigint | null {
  if (!/^[1-9]\d{0,18}$/.test(digits)) {
    return null;
  }
  const cursor = BigInt(digits);
  return cursor <= MAX_CURSOR ? cursor : null;
}

/**
 * The bots `query` names in its only `bots` field, such as `bots=7,3`: as
 * many as a chat takes, each once; null otherwise.
 */
function parseRecipients(query: string): readonly number[] | null {
  const name = `${BOTS}=`;
  const [field, repeated] = query
    .split("&")
    .filter((part) => part.startsWith(name));
  if (field === undefined || repeated !== undefined) {
    return null;
  }
  const ids = new Set<number>();
  // `URLSearchParams` encodes the commas. One more than fits is enough to
  // refuse a longer list.
  const parts = field.slice(name.length).split(/,|%2c/i, MAX_MEMBERS + 1);
  for (const part of parts) {
    const id = parseRouteId(part);
    if (id === null) {
      return null;
    }
    ids.add(id);
  }
  return ids.size === parts.length && ids.size <= MAX_MEMBERS ? [...ids] : null;
}

/** The screen that `kind`, `node`, and `rest` name below a chat, or null. */
function parseViewer(
  kind: string,
  node: string,
  rest: readonly string[],
): ViewerRoute | null {
  const nodeId = parseRouteId(node);
  if (kind === "screen") {
    return nodeId === null || rest.length > 0
      ? null
      : { nodeId, botId: null, source: "computer" };
  }
  if (kind !== "browser" || (nodeId === null && node !== DEFAULT_BROWSER)) {
    return null;
  }
  if (rest.length === 0) {
    return { nodeId, botId: null, source: "browser" };
  }
  const [bots, bot = null] = rest;
  const botId = parseRouteId(bot);
  return bots !== BOTS || botId === null || rest.length > 2
    ? null
    : { nodeId, botId, source: "browser" };
}

/**
 * What `page`, as `currentRoute` gives it, names. A page that is malformed
 * below its chat names no chat either, so the views replace it like any
 * other they cannot show.
 */
function parseChatPage(page: string | null): ChatPage {
  const whole: ChatPage = {
    page,
    parent: page,
    cursor: null,
    viewer: null,
    recipients: null,
  };
  if (page === null) {
    return whole;
  }
  const [path, query] = splitPage(page);
  if (path === NEW) {
    return { ...whole, parent: NEW, recipients: parseRecipients(query) };
  }
  const [parent = "", kind, target, ...rest] = path.split("/");
  if (
    kind === undefined ||
    target === undefined ||
    parseRouteId(parent) === null
  ) {
    return whole;
  }
  if (kind === "messages") {
    const cursor = rest.length === 0 ? parseCursor(target) : null;
    return cursor === null ? whole : { ...whole, parent, cursor };
  }
  const viewer = parseViewer(kind, target, rest);
  return viewer === null ? whole : { ...whole, parent, viewer };
}

let lastChatPage = parseChatPage(null);

/**
 * What the chat page open names, also behind the settings. Parsed once per
 * page, so that what it holds stays the same object while that is open.
 */
function currentChatPage(): ChatPage {
  const { chat } = currentRoute();
  if (lastChatPage.page !== chat) {
    lastChatPage = parseChatPage(chat);
  }
  return lastChatPage;
}

/**
 * Notify the whole route store in one browser callback. Between separate
 * popstate listeners React can commit the new route with the previous chat
 * still selected, making the workspace replace the page we just reached.
 */
type RouteListener = (travel: boolean) => void;
const listeners = new Set<RouteListener>();

/** Browser history and uncovering the page under Settings need no entrance. */
let revealed = false;

/** The page is already where it belongs: a gesture of the browser or a finger
 * moved it there, or it lay under Settings. */
let shown = false;

/** A second Back press before popstate must not skip the underlying chat. */
let moving = false;

interface TemporaryPage {
  readonly state: EntryState | null;
  readonly url: string;
  readonly route: Route;
}

const temporaryPages = new Map<string, TemporaryPage>();

function wideNavigation(): boolean {
  return (
    !("matchMedia" in window) || window.matchMedia("(min-width: 64rem)").matches
  );
}

function temporaryPage(): TemporaryPage | undefined {
  if (!isAppPage(currentRoute())) return undefined;
  const marker = (window.history.state as EntryState | null)?.temporaryPage;
  return marker === undefined ? undefined : temporaryPages.get(marker);
}

/** Whether the current entry has a temporary layer, also after a layout change. */
export function isTemporaryPage(): boolean {
  return temporaryPage() !== undefined;
}

/**
 * Restore an abandoned entry before publishing history traversal. After a
 * reload or workspace teardown the caller is no longer in memory; a Settings
 * entry still names its safe background, while same-address dialogs only
 * need their transient selection removed. Initial Settings links are not
 * uncovered on mount.
 */
function uncoverTemporary(all = true): boolean {
  let state = window.history.state as EntryState | null;
  if (state?.temporaryPage === undefined || !isAppPage(currentRoute())) {
    return false;
  }
  do {
    const marker = state.temporaryPage;
    const page = temporaryPages.get(marker);
    if (page !== undefined) {
      window.history.replaceState(page.state, "", page.url);
      temporaryPages.delete(marker);
    } else {
      const caller = temporaryCaller(currentRoute().settings !== null);
      const background = { ...caller.state };
      delete background.temporaryPage;
      delete background.botProfile;
      delete background.inbox;
      window.history.replaceState(background, "", caller.url);
    }
    state = window.history.state as EntryState | null;
  } while (all && state?.temporaryPage !== undefined);
  return true;
}

/** Settings opened by a link still close to their background, not out of the app. */
function temporaryCaller(settings = false): TemporaryPage {
  const route = currentRoute();
  const state = window.history.state as EntryState | null;
  const url = new URL(window.location.href);
  if (settings && route.settings !== null) {
    let caller = temporaryPage();
    if (caller !== undefined) {
      let parent = caller.state?.temporaryPage;
      while (parent !== undefined) {
        const next = temporaryPages.get(parent);
        if (next === undefined) break;
        caller = next;
        parent = caller.state?.temporaryPage;
      }
      return caller;
    }
    const [path, query] = splitPage(route.chat ?? "");
    url.pathname =
      route.chat === null
        ? "/"
        : route.chat === LIST
          ? CHATS_PATH
          : `${CHATS_PATH}/${path}`;
    url.search = query;
    const background = { ...state, backgroundChat: null };
    delete background.temporaryPage;
    delete background.botProfile;
    return {
      state: background,
      url: url.href,
      route: { chat: route.chat, settings: null },
    };
  }
  return { state, url: url.href, route };
}

/** A modal changes its copyable URL without adding or discarding browser entries. */
function writeTemporary(
  state: EntryState,
  url?: URL,
  nested = false,
  settings = false,
): void {
  if (temporaryPage() === undefined || nested) {
    const marker = historyMarker();
    temporaryPages.set(marker, temporaryCaller(settings));
    state.temporaryPage = marker;
  }
  window.history.replaceState(state, "", url);
  changed();
}

function travel(distance: number): void {
  if (moving) return;
  leaveThen(() => {
    uncoverTemporary();
    moving = true;
    window.history.go(distance);
  });
}

/** Takes back the entry of what closes by itself, which nothing holds up. */
export function stepBack(): void {
  moving = true;
  window.history.back();
}

/** The entry open, to return to after the browser has already left it. */
let here: { readonly state: unknown; readonly url: string } | null = null;

/** Called whenever the entry open was written or another one was opened. */
export function rememberEntry(): void {
  here = { state: window.history.state, url: window.location.href };
}

/** Starts over where the entries around the one open are no longer known. */
let forgetPages: ((landed: string | undefined) => void) | null = null;

/**
 * Keeps a step that the browser has just taken from leaving something open
 * that closes first, or that has unsaved changes. The browser cannot be held
 * back, so the entry it left is opened anew before anything renders, and what
 * lay ahead of it is gone.
 */
function holdTravel(event: PopStateEvent): boolean {
  const instead = moving || here === null ? null : insteadOfBack(event);
  if (instead === null || here === null) return false;
  const landed = (window.history.state as EntryState | null)?.workspaceEntry;
  window.history.pushState(here.state, "", here.url);
  forgetPages?.(landed);
  instead(() => {
    window.history.back();
  });
  return true;
}

/**
 * Whether the page `event` leads to has already moved into place. Our own
 * buttons go back through `travel`, which moves nothing by itself.
 */
export function travelShown(event: PopStateEvent): boolean {
  return !moving && browserMoved(event);
}

function subscribe(onChange: RouteListener): () => void {
  if (listeners.size === 0) {
    rememberEntry();
    window.addEventListener("popstate", changed);
  }
  listeners.add(onChange);
  return () => {
    listeners.delete(onChange);
    if (listeners.size === 0) window.removeEventListener("popstate", changed);
  };
}

/** `pushState` and `replaceState` fire no event, so `writePage` calls this. */
function changed(event?: PopStateEvent, uncover = false): void {
  if (event !== undefined) {
    if (holdTravel(event)) return;
    uncoverTemporary();
  }
  rememberEntry();
  shown = event === undefined ? uncover : travelShown(event);
  moving = false;
  revealed = event !== undefined || uncover;
  for (const notify of listeners) {
    notify(event !== undefined);
  }
}

interface Visit extends Route {
  readonly key: string;
  readonly profileId: number | null;
  readonly details: boolean;
}

interface WorkspaceHistory {
  readonly back: (() => void) | null;
  readonly forward: (() => void) | null;
  readonly recent: readonly (Visit & { readonly go: () => void })[];
}

const NO_HISTORY: WorkspaceHistory = { back: null, forward: null, recent: [] };

/** An opaque marker, also available on an HTTP origin on the local network. */
function historyMarker(): string {
  return crypto.getRandomValues(new Uint32Array(4)).join("-");
}

/** The page on top, regardless of which chat or settings it covers. */
function destination({ chat, settings, profileId }: Visit): string {
  if (profileId !== null) return `profile:${String(profileId)}`;
  return settings === null ? `chat:${chat ?? ""}` : `settings:${settings}`;
}

function isAppPage({ chat, settings }: Route): boolean {
  return chat !== null || settings !== null || window.location.pathname === "/";
}

/** An unrelated address does not belong to us even if it copied the state. */
function atVisit(page: Visit): boolean {
  let route = currentRoute();
  const appPage = isAppPage(route);
  let caller = temporaryPage();
  while (caller !== undefined) {
    route = caller.route;
    const marker = caller.state?.temporaryPage;
    caller = marker === undefined ? undefined : temporaryPages.get(marker);
  }
  return (
    appPage && route.chat === page.chat && route.settings === page.settings
  );
}

type RecordVisit = (
  from: string | undefined,
  visit: Visit,
  push: boolean,
) => void;

let recordVisit: RecordVisit | null = null;

/** Only this workspace can safely go back to the page that opened New bot. */
let botCaller: { chat: string | null; go: () => void } | null = null;

/**
 * Follow only contiguous entries written here. A fresh mount starts at the
 * current app page, never at an earlier pairing or a page before a reload.
 * Keep the pages in memory, not in history.state or browser storage.
 */
function trackWorkspace(update: (history: WorkspaceHistory) => void) {
  const pages: Visit[] = [];
  let route = currentRoute();
  if (route.settings === null && uncoverTemporary()) route = currentRoute();
  if (isAppPage(route)) {
    const key = historyMarker();
    const state = window.history.state as EntryState | null;
    window.history.replaceState({ ...state, workspaceEntry: key }, "");
    if (route.settings !== null && wideNavigation()) {
      // The initial link is visible, but it is not a workspace destination.
      const background = temporaryCaller(true);
      const caller = {
        ...background,
        state: { ...background.state, workspaceEntry: key },
      };
      const marker = historyMarker();
      temporaryPages.set(marker, caller);
      window.history.replaceState(
        { ...state, workspaceEntry: key, temporaryPage: marker },
        "",
      );
      route = caller.route;
    }
    pages.push({ ...route, key, profileId: null, details: false });
  }

  let index = pages.length - 1;

  function publish() {
    botCaller = null;
    const here = pages[index];
    if (here === undefined) {
      update(NO_HISTORY);
      return;
    }
    const go = (to: number, page: Visit) => () => {
      // A stale menu item must not travel on a new branch or after unmount.
      const state = window.history.state as EntryState | null;
      if (
        pages[index] !== here ||
        pages[to] !== page ||
        state?.workspaceEntry !== here.key ||
        !atVisit(here)
      ) {
        return;
      }
      travel(to - index);
    };
    if (here.chat === "new-bot") {
      // Settings may have opened and closed over the same setup form.
      let from = index - 1;
      while (pages[from]?.chat === here.chat) from--;
      const page = pages[from];
      if (page !== undefined)
        botCaller = { chat: page.chat, go: go(from, page) };
    }
    const seen = new Set([destination(here)]);
    const recent = [];
    for (let i = pages.length - 1; i >= 0 && recent.length < 10; i--) {
      const page = pages[i];
      // Recent chats should open the conversation, not its same-address details.
      if (page === undefined || page.details) continue;
      const name = destination(page);
      if (seen.has(name)) continue;
      seen.add(name);
      recent.push({ ...page, go: go(i, page) });
    }
    const previous = pages[index - 1];
    const next = pages[index + 1];
    update({
      back: previous === undefined ? null : go(index - 1, previous),
      forward: next === undefined ? null : go(index + 1, next),
      recent,
    });
  }

  recordVisit = (from, visit, push) => {
    if (pages[index]?.key !== from || index < 0) {
      pages.length = 0;
      index = 0;
    } else if (push) {
      index++;
      pages.length = index;
    }
    pages[index] = visit;
    // Browsers can discard the oldest entries as new ones are added.
    const expired = pages.length - window.history.length;
    if (expired > 0) {
      pages.splice(0, expired);
      index -= expired;
    }
    if (temporaryPages.size !== 0) {
      const keys = new Set(pages.map((page) => page.key));
      for (const [marker, caller] of temporaryPages) {
        if (
          caller.state?.workspaceEntry === undefined ||
          !keys.has(caller.state.workspaceEntry)
        ) {
          temporaryPages.delete(marker);
        }
      }
    }
    publish();
  };

  rememberEntry();
  forgetPages = (landed) => {
    // After a step forward the next one is not where it was.
    if (pages.findIndex((page) => page.key === landed) <= index) return;
    pages.length = 0;
    index = -1;
    publish();
  };
  const unsubscribe = subscribe((traveled) => {
    if (!traveled) return;
    const state = window.history.state as EntryState | null;
    index = pages.findIndex(
      (page) => page.key === state?.workspaceEntry && atVisit(page),
    );
    if (index < 0) {
      pages.length = 0;
      temporaryPages.clear();
    }
    publish();
  });
  return () => {
    unsubscribe();
    recordVisit = null;
    forgetPages = null;
    botCaller = null;
    pages.length = 0;
    temporaryPages.clear();
  };
}

/** Mounted once with the workspace, including while its controls are hidden. */
export function useWorkspaceHistory(): WorkspaceHistory {
  const [history, update] = useState(NO_HISTORY);
  useLayoutEffect(() => trackWorkspace(update), []);
  return history;
}

/**
 * Cancel goes back to the exact entry unless setup opened from a link.
 * A swipe needs a synchronous exit, as does submission: the draft will take
 * this entry once the engine lists the new bot. Keep any open Settings.
 */
export function leaveNewBot(mode: "back" | "replace"): void {
  if (currentRoute().chat !== "new-bot") return;
  if (mode === "back" && botCaller !== null) botCaller.go();
  else navigate("chat", botCaller === null ? LIST : botCaller.chat, "replace");
}

/** Records durable address changes and genuine same-address detail pages. */
function writePage(
  state: EntryState,
  push: boolean,
  url?: URL,
  uncover = false,
): void {
  delete state.temporaryPage;
  const from = state.workspaceEntry;
  const key = recordVisit === null ? null : historyMarker();
  if (key !== null) state.workspaceEntry = key;
  if (push) window.history.pushState(state, "", url);
  else window.history.replaceState(state, "", url);
  if (key !== null) {
    recordVisit?.(
      from,
      {
        ...currentRoute(),
        key,
        profileId: state.botProfile?.id ?? null,
        details:
          state.chatDetails !== undefined && state.botProfile === undefined,
      },
      push,
    );
  }
  changed(undefined, uncover);
}

interface DetailsHistory {
  readonly current: () => boolean;
  readonly show: () => void;
  readonly close: () => void;
}

/**
 * One marker per caller, held across chat switches but not a reload or
 * pairing change. Neither the URL nor the Inbox target changes on this step.
 */
function detailsHistory(): DetailsHistory {
  const markers = new Map<string | null, string>();
  const current = () => {
    const marker = (window.history.state as EntryState | null)?.chatDetails;
    if (marker === undefined) return false;
    const { chat, settings } = currentRoute();
    return settings === null && markers.get(chat) === marker;
  };
  return {
    current,
    show() {
      if (current()) return;
      const { chat } = currentRoute();
      const marker = markers.get(chat) ?? historyMarker();
      markers.set(chat, marker);
      const state = window.history.state as EntryState | null;
      writePage({ ...state, chatDetails: marker }, true);
    },
    close() {
      if (current()) travel(-1);
    },
  };
}

export const ChatDetailsContext = createContext<DetailsHistory | null>(null);

/** A standalone conversation owns its own history for its lifetime. */
export function useChatDetailsHistory() {
  const workspace = useContext(ChatDetailsContext);
  const history = useMemo(() => workspace ?? detailsHistory(), [workspace]);
  const open = useSyncExternalStore(subscribe, history.current);
  return { history, open };
}

interface ProfileNavigation {
  readonly active: Bot | null;
  readonly online: boolean;
  readonly show: (id: number) => void;
  readonly close: () => void;
}

export const ProfileContext = createContext<ProfileNavigation | null>(null);

/**
 * A profile takes Settings' place or opens over the conversation. Keep the
 * address (including any message or draft). On desktop it is temporary;
 * on phones Back has one step to the caller. An old history entry must
 * never open another pairing's profile.
 */
export function useProfileNavigation(
  bots: readonly Bot[],
  online: boolean,
): ProfileNavigation {
  const [mount] = useState(historyMarker);
  const selected = useSyncExternalStore(subscribe, () => {
    const profile = (window.history.state as EntryState | null)?.botProfile;
    return profile?.mount === mount ? profile.id : null;
  });
  const active =
    selected === null
      ? null
      : (bots.find((bot) => bot.id === selected) ?? null);
  return useMemo<ProfileNavigation>(
    () => ({
      active,
      online,
      show(id) {
        const state = window.history.state as EntryState | null;
        const profile = state?.botProfile;
        if (profile?.mount === mount && profile.id === id) return;
        const next = { ...state, botProfile: { mount, id } };
        if (wideNavigation() || isTemporaryPage()) {
          writeTemporary(next, undefined, profile === undefined);
        } else {
          writePage(next, true);
        }
      },
      close() {
        const profile = (window.history.state as EntryState | null)?.botProfile;
        if (profile?.mount === mount && profile.id === active?.id) {
          if (temporaryPage() !== undefined) {
            uncoverTemporary(false);
            changed(undefined, true);
          } else {
            travel(-1);
          }
        }
      },
    }),
    [active, mount, online],
  );
}

/** Don't replay a pane entrance on history travel or a swipe out of Settings. */
export function usePageRevealed(): boolean {
  return useSyncExternalStore(subscribe, () => revealed);
}

/** Whether a narrow screen shows the page at once instead of sliding to it. */
export function usePageShown(): boolean {
  return useSyncExternalStore(subscribe, () => shown);
}

/**
 * The value of the chat or settings page open, `list` for its list, or null
 * for none, also after Back and Forward. A chat is its ID and a new chat
 * `new`, whatever else their page names; see `useMessageCursor`,
 * `useViewerRoute`, and `useNewChatRecipients`.
 */
export function useRouteParam(name: RouteParam): string | null {
  return useSyncExternalStore(subscribe, () =>
    name === "chat" ? currentChatPage().parent : currentRoute().settings,
  );
}

/**
 * The cursor of the message the open page names in the chat `sessionId`, also
 * behind the settings; null when it names none or another chat's.
 */
export function useMessageCursor(sessionId: bigint): bigint | null {
  return useSyncExternalStore(subscribe, () => {
    const { parent, cursor } = currentChatPage();
    return cursor !== null && parent === String(sessionId) ? cursor : null;
  });
}

/**
 * The screen the open page names in the chat `sessionId`, also behind the
 * settings; null when it names none or another chat's. The same object while
 * that page is open.
 */
export function useViewerRoute(sessionId: bigint): ViewerRoute | null {
  return useSyncExternalStore(subscribe, () => {
    const { parent, viewer } = currentChatPage();
    return viewer !== null && parent === String(sessionId) ? viewer : null;
  });
}

/**
 * Whether the open page leads to something in the chat `sessionId`: a message
 * it names, or what an item of the Inbox is about.
 */
export function useChatDestination(sessionId: bigint): boolean {
  return useSyncExternalStore(subscribe, () => {
    const { page, parent, cursor } = currentChatPage();
    const inbox = (window.history.state as EntryState | null)?.inbox;
    return (
      parent === String(sessionId) && (cursor !== null || inbox?.page === page)
    );
  });
}

/**
 * The bots the open page starts a new chat with, its lead first, also behind
 * the settings; null when it names none. The same array while that page is
 * open.
 */
export function useNewChatRecipients(): readonly number[] | null {
  return useSyncExternalStore(subscribe, () => currentChatPage().recipients);
}

/**
 * The page an item of the Inbox opens, or null for the vault's, which are in
 * Settings. An approval or question of a hidden channel chat opens over the
 * Inbox.
 */
export function itemPage({
  kind,
  room,
  session,
  cursor,
}: Pick<Item, "kind" | "room" | "session" | "cursor">): string | null {
  if (kind === "friend") return "people";
  if (room !== null) return `shared/${room}`;
  if (session === "0") return "inbox";
  if (session === null) return null;
  return cursor === null || kind === "question"
    ? session
    : messagePage(BigInt(session), BigInt(cursor));
}

interface InboxDestination extends Pick<Item, "kind" | "target"> {
  readonly mount: string;
  readonly page: string;
}

/** What a page opened with `navigate` has to do with the Inbox. */
interface InboxStep {
  /** The item it is opened for. */
  readonly item?: InboxDestination;
  /** Whether the Inbox stays the list it belongs to. */
  readonly stays: boolean;
}

/** The chat that the open page still belongs to the Inbox with, or null. */
function chatFromInbox(): string | null {
  const chat = (window.history.state as EntryState | null)?.fromInbox;
  return chat !== undefined && chat === currentChatPage().parent ? chat : null;
}

/** Another step within a chat leaves the list beside it alone. */
function sameChat(chat: string, page: string | null): boolean {
  return (
    parseChatPage(page).parent === chat &&
    (parseRouteId(chat) !== null || chat.startsWith("shared/"))
  );
}

/**
 * Ordinary messages have links. Decisions and shared posts do not: keep the
 * specific card to focus on Back and Forward only for this workspace mount.
 * `fromInbox` tells whether the open page was opened from the Inbox; `leave`
 * takes it, or `page` in its place, to the chat list as a step of its own.
 */
export function useInboxNavigation() {
  const [mount] = useState(historyMarker);
  const destination = useSyncExternalStore(subscribe, () => {
    const inbox = (window.history.state as EntryState | null)?.inbox;
    return inbox?.mount === mount && inbox.page === currentRoute().chat
      ? inbox
      : null;
  });
  const fromInbox = useSyncExternalStore(
    subscribe,
    () => chatFromInbox() !== null,
  );
  function open(item: Item, source: "inbox" | "chats") {
    const { kind, target } = item;
    const page = itemPage(item);
    if (page === null) {
      navigate("settings", "vault/items/vault-activity");
      return;
    }
    if (page === "inbox" && (kind === "approval" || kind === "question")) {
      navigate("workspace", page);
      const state = window.history.state as EntryState | null;
      writeTemporary({ ...state, inbox: { mount, kind, target, page } });
      return;
    }
    navigate("chat", page, "push", {
      item: { mount, kind, target, page },
      stays: source === "inbox" && page !== "inbox",
    });
  }
  function leave(page = currentRoute().chat) {
    navigate("workspace", page, "push", { stays: false });
  }
  return { destination, fromInbox, open, leave };
}

/** The page of a new chat to the bots `to`, its lead first; see `navigate`. */
export function newChatPage(to: readonly number[]): string {
  return to.length === 0 ? NEW : `${NEW}?${BOTS}=${to.join(",")}`;
}

/**
 * The page of the chat `sessionId`, led by `leadId`, with a screen open; see
 * `navigate`. Without a bot it is the computer `nodeId`, else that bot's
 * browser there, or the default one without a node.
 */
export function viewerPage(
  sessionId: bigint,
  target: Pick<ViewerRoute, "nodeId" | "botId">,
  leadId: number,
): string {
  const { nodeId, botId } = target;
  const node = nodeId === null ? DEFAULT_BROWSER : String(nodeId);
  if (botId === null) {
    return `${String(sessionId)}/screen/${node}`;
  }
  const page = `${String(sessionId)}/browser/${node}`;
  return botId === leadId ? page : `${page}/${BOTS}/${String(botId)}`;
}

/** The page of the message at `cursor` in the chat `sessionId`; see `navigate`. */
export function messagePage(sessionId: bigint, cursor: bigint): string {
  return `${String(sessionId)}/messages/${String(cursor)}`;
}

/** The link to the chat `id`; in development it stays in the design preview. */
export function chatHref(id: number): string {
  const preview = import.meta.env.DEV && window.location.hash === PREVIEW_HASH;
  return `${CHATS_PATH}/${String(id)}${preview ? PREVIEW_HASH : ""}`;
}

/**
 * The link to the message at `cursor` in the chat `sessionId`. It takes only
 * the origin of the open address, whose query and fragment may hold anything.
 */
export function messageUrl(sessionId: bigint, cursor: bigint): string {
  const url = new URL(
    `${CHATS_PATH}/${messagePage(sessionId, cursor)}`,
    window.location.origin,
  );
  if (import.meta.env.DEV && window.location.hash === PREVIEW_HASH) {
    url.hash = PREVIEW_HASH;
  }
  return url.href;
}

/**
 * Opens the chat or settings page that the absolute address `href` names, and
 * returns whether it is one of this app at this engine.
 */
export function followOwn(href: string): boolean {
  const { origin, pathname, search } = new URL(href);
  if (origin !== window.location.origin) {
    return false;
  }
  const settings = valueAt(pathname, SETTINGS_PATH);
  if (settings !== null) {
    navigate("settings", settings);
    return true;
  }
  const chat = chatPageAt(valueAt(pathname, CHATS_PATH), search.slice(1));
  if (chat === null) {
    return false;
  }
  navigate("workspace", chat);
  return true;
}

/**
 * Takes any query but the bots of a new chat out of the address, and out of
 * the chat page remembered under the settings, in the same history entry.
 * Only the app's own pages are cleaned; any other address, such as one of a
 * sign-in, stays as it is.
 */
function cleanAddress(): void {
  const route = currentRoute();
  if (!isAppPage(route)) return;
  const { chat, settings } = route;
  const url = new URL(window.location.href);
  url.search = settings === null && chat !== null ? splitPage(chat)[1] : "";
  const state = window.history.state as EntryState | null;
  const stale =
    settings !== null &&
    typeof state?.backgroundChat === "string" &&
    state.backgroundChat !== chat;
  // The address also differs for a bare `?`, which `location.search` does
  // not tell.
  if (stale || url.href !== window.location.href) {
    window.history.replaceState(
      stale ? { ...state, backgroundChat: chat } : state,
      "",
      url,
    );
    rememberEntry();
  }
}

/**
 * Keeps the address free of any query but the bots of a new chat: in the one
 * the app was opened with, and in older entries on Back and Forward.
 */
export function useCleanAddress(): void {
  useLayoutEffect(() => {
    cleanAddress();
    window.addEventListener("popstate", cleanAddress);
    return () => {
      window.removeEventListener("popstate", cleanAddress);
    };
  }, []);
}

/**
 * Opens the page `value` names, or closes it with null; closing the settings
 * returns to the chat under them. `workspace` opens a chat page instead of
 * Settings, even if that page was already underneath. `chat` alone can
 * update the page underneath without leaving Settings.
 * A page the user opens is pushed; one the app falls back to replaces the
 * current entry. Desktop Settings temporarily replace the address, retaining
 * the caller and any Forward visits; their nested pages are not visits.
 * On phones Settings are real pages. A chat under open settings replaces the
 * underlying page, keeping the settings address. Without a change it adds no
 * entry, so none repeats the one before it. A chat opened at a message or
 * with a screen is another page
 * than the chat itself, which thus lets go of either.
 * A chat opened from the Inbox stays with it, whatever opens in that chat,
 * until another page or `inbox` says otherwise.
 * The address keeps its fragment, but no query other than the page's own.
 * A page the user opens waits for them to agree where something open in
 * Settings or beside a chat is not saved (see `useStay`).
 */
export function navigate(
  name: RouteParam | "workspace",
  value: string | null,
  mode: "push" | "replace" = "push",
  inbox?: InboxStep,
): void {
  let before = currentRoute();
  const leaves =
    name === "settings"
      ? value !== before.settings
      : value !== before.chat ||
        (name === "workspace" && before.settings !== null);
  const beneath = name === "chat" && before.settings !== null;
  if (mode === "push" && leaves && !beneath && wouldLose()) {
    leaveThen(() => {
      navigate(name, value, mode, inbox);
    });
    return;
  }
  let uncovered = false;
  if (temporaryPage() !== undefined) {
    if (name === "settings" && value === null) {
      uncoverTemporary();
      changed(undefined, true);
      return;
    }
    if (name === "workspace") {
      uncovered = uncoverTemporary();
      before = currentRoute();
    }
    if (name === "chat") {
      uncoverTemporary();
      navigate("chat", value, "replace", inbox);
      navigate("settings", before.settings, "replace");
      return;
    }
  }
  const previous = window.history.state as EntryState | null;
  const chat = name === "settings" ? before.chat : value;
  const item = inbox?.item;
  const opened = chatFromInbox();
  const stays =
    inbox?.stays ??
    (opened !== null && (name === "settings" || sameChat(opened, chat)));
  const settings =
    name === "workspace" ? null : name === "settings" ? value : before.settings;
  if (
    before.chat === chat &&
    before.settings === settings &&
    previous?.botProfile === undefined &&
    previous?.chatDetails === undefined &&
    stays === (opened !== null) &&
    (item === undefined ||
      (previous?.inbox?.mount === item.mount &&
        previous.inbox.kind === item.kind &&
        previous.inbox.target === item.target))
  ) {
    cleanAddress();
    if (uncovered) changed(undefined, true);
    return;
  }
  const [root, page] =
    settings === null ? [CHATS_PATH, chat] : [SETTINGS_PATH, settings];
  const [path, query] = splitPage(page ?? "");
  const url = new URL(window.location.href);
  url.pathname = page === null ? "/" : page === LIST ? root : `${root}/${path}`;
  url.search = query;
  const state: EntryState = {
    ...previous,
    backgroundChat: settings === null ? null : chat,
  };
  if (!isAppPage(before)) delete state.workspaceEntry;
  delete state.botProfile;
  delete state.chatDetails;
  if (name !== "settings") {
    if (item === undefined) delete state.inbox;
    else state.inbox = item;
    const parent = stays ? parseChatPage(chat).parent : null;
    if (parent === null) delete state.fromInbox;
    else state.fromInbox = parent;
  }
  if (
    name === "settings" &&
    settings !== null &&
    (wideNavigation() || isTemporaryPage())
  ) {
    writeTemporary(state, url, false, true);
    return;
  }
  const closesModal =
    name === "settings" && before.settings !== null && wideNavigation();
  const push =
    mode === "push" &&
    !closesModal &&
    (name === "settings" || settings === null);
  writePage(
    state,
    push,
    url,
    uncovered || (name === "settings" && value === null),
  );
}

/**
 * The element ID of the panel with the approvals and questions of linked
 * channels.
 */
export const CHANNEL_APPROVALS_ID = "channel-approvals";

/**
 * A system alert names no particular request. Show the panel over the
 * chats, not over Inbox where only the selected request may appear, nor
 * beside it.
 */
export function openChannelApprovals(): void {
  const { chat } = currentRoute();
  if (chat === "inbox") navigate("chat", LIST);
  else if (chatFromInbox() !== null) {
    navigate("chat", chat, "push", { stays: false });
  }
  navigate("settings", null);
  const panel = document.getElementById(CHANNEL_APPROVALS_ID);
  if (panel !== null) {
    focusQuietly(panel);
    highlightOnce(panel);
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
