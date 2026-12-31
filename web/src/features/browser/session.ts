/**
 * Live view of a bot's browser, through the engine socket
 * `/rpc/media` with a typed browser target, default or on a node (ADR 0079).
 * Both speak the same. The device key travels only in the first frame.
 *
 * After the engine's binary `ready` two things go on side by side (ADR 0305).
 * The engine pushes pictures as the page changes; each is confirmed once drawn,
 * and it sends no more than a few ahead of that. What the user does is sent one
 * request at a time, each after the answer to the one before, so nothing piles
 * up at the engine and nothing is ever sent twice. Neither waits for the other.
 *
 * The picture is of the tab the bot works in, or of another one the user looks
 * at (`view`), which changes nothing for the bot. Only a service that names its
 * tabs with an `id` can show another one. Where the engine tells which chat a
 * tab belongs to, the tab of the chat the view is in stands for the active one.
 */
import { fromBinary } from "@bufbuild/protobuf";

import { EnvelopeSchema } from "../../generated/croffle/v1/envelope_pb";
import type { PlainKey } from "../../i18n";
import { MEDIA_PROTOCOL, mediaOpenFrame, mediaUrl } from "../screen/media";
import {
  type BrowserAction,
  byteLength,
  FULL_WIDTH,
  MAX_SCROLL,
  MAX_TYPE_BYTES,
} from "./input";

/** Time to reach `ready` before the attempt is given up. */
export const CONNECT_TIMEOUT_MS = 15_000;
/** Time for one reply; taking control waits for the bot's current step. */
export const REPLY_TIMEOUT_MS = 60_000;
/** The engine says at least every 2 s that it is there; after this it is not. */
export const SILENCE_MS = 20_000;
/**
 * Looks the browser missed in a row before the view of an unresponsive one
 * ends. The engine pauses between them, 2 s from the third on.
 */
export const MAX_MISSED = 10;
/**
 * Most actions waiting for their turn; text and scrolling are joined, and of
 * several zooms only the last one waits.
 */
export const MAX_WAITING = 64;
/** Most thumbnails asked for and not yet there. */
export const MAX_THUMBNAILS = 4;

/** The engine's `error` code for a view of a browser that nobody uses. */
const IDLE = "idle";

/** Largest refusal decoded; an `Error` envelope is tiny. */
const MAX_REFUSAL = 1024;
/** Largest JSON reply read. */
const MAX_REPLY_CHARS = 1024 * 1024;
/** Largest picture a browser sends. */
const MAX_PICTURE = 4 * 1024 * 1024;
const MAX_TABS = 1000;
const TAB_ID = /^[A-Za-z0-9._-]{1,64}$/;
/** The ID of a chat as the engine writes it. */
const CHAT_ID = /^[1-9][0-9]{0,18}$/;
/** Widest page at 100 % that is believed, in pixels. */
const MAX_WIDTH = 16_384;
/** Longest address of a tab in the list; the engine cuts it there. */
const MAX_TAB_URL = 300;

/** Why a view ends that says no more than that. */
export const LOST = "browser.reason.lost";
const UNEXPECTED = "browser.reason.unexpected";
const SILENT = "browser.reason.silent";

export interface BrowserTab {
  readonly index: number;
  readonly title: string;
  /** The bot, or the user in control, works in it. */
  readonly active: boolean;
  /** Names it for as long as the browser runs; null from an old service. */
  readonly id: string | null;
  readonly url: string | null;
  /** The ID of the chat whose bot works in it; null for nobody's tab. */
  readonly chat: string | null;
  /** The bot acts in it for that chat now. */
  readonly busy: boolean;
}

export interface BrowserPage {
  /** The address of the tab in the picture. */
  readonly url: string;
  readonly tabs: readonly BrowserTab[];
  /** The tab in the picture when that is not the active one. */
  readonly shown: string | null;
  /** Whether the tab in the picture can go there; null when unknown. */
  readonly back: boolean | null;
  readonly forward: boolean | null;
  /** How wide its picture is at 100 %, in pixels. */
  readonly width: number;
  /** All tabs have an `id`: the service can show others and thumbnails. */
  readonly named: boolean;
}

/** The tab in the picture of `page`. */
export function picturedTab({
  tabs,
  shown,
}: BrowserPage): BrowserTab | undefined {
  return tabs.find((tab) => (shown === null ? tab.active : tab.id === shown));
}

/** `taking` and `returning` wait for the engine; only `held` sends input. */
export type BrowserControl = "none" | "taking" | "held" | "returning";

export interface BrowserState {
  readonly phase: "connecting" | "live" | "failed";
  /** Why the view ended; null unless `failed`. */
  readonly reason: PlainKey | null;
  readonly control: BrowserControl;
  /** The page of the picture last drawn; null before the first. */
  readonly page: BrowserPage | null;
  /** The tab the user looks at; null while the active one is followed. */
  readonly viewing: string | null;
  /**
   * The picture shown is from before something that made the page another one,
   * so input aimed at it is refused until a newer one.
   */
  readonly settling: boolean;
  /** What went wrong last without ending the view. */
  readonly notice: PlainKey | null;
}

export const CONNECTING: BrowserState = {
  phase: "connecting",
  reason: null,
  control: "none",
  page: null,
  viewing: null,
  settling: false,
  notice: null,
};

export interface BrowserSession {
  /** Asks for control or gives it back; input not yet sent is dropped. */
  setControl: (wanted: boolean) => void;
  /**
   * Queues an action; false when it was refused. A held key's `repeat` is
   * dropped while other input waits, so releasing the key stops it.
   */
  act: (action: BrowserAction, repeat?: boolean) => boolean;
  /**
   * Looks at another tab, or with null follows the active one again. It needs
   * no control and does nothing with it, as the user's tab is the active one
   * then: control taken meanwhile first makes the tab looked at the active one.
   * The chat's own tab, if it has one, is what null leads to.
   */
  view: (tab: string | null) => void;
  /**
   * While held, keeps what is to be drawn, and of several pictures only the
   * last one. That one is drawn once it is let go.
   */
  hold: (held: boolean) => void;
  /**
   * A small picture of a tab. They come one at a time, each after the input
   * that waits. Rejected when there is none, which leaves the view as it is.
   */
  thumbnail: (tab: string) => Promise<Blob>;
  /** Ends the view, which also gives control back. */
  close: () => void;
}

/** The request whose reply is awaited. */
interface Pending {
  readonly kind: "take" | "release" | "input" | "thumbnail";
  /** The picture shown says nothing about the page after it. */
  readonly moves: boolean;
}

interface Thumbnail {
  readonly tab: string;
  readonly resolve: (picture: Blob) => void;
  readonly reject: (reason: Error) => void;
}

/** What is to be drawn next. */
interface Upcoming {
  /** Null when only the page's address or tabs changed. */
  readonly picture: Blob | null;
  readonly page: BrowserPage;
  /** The value of `moves` it catches up with, or -1 for none. */
  readonly moves: number;
}

/** Actions that do not depend on the picture shown. */
const LEAVES: Partial<Record<BrowserAction["type"], true>> = {
  open: true,
  new_tab: true,
  back: true,
  forward: true,
  reload: true,
  zoom: true,
};
/** Actions after which the picture shown is of another page or size. */
const MOVES: Partial<Record<BrowserAction["type"], true>> = {
  ...LEAVES,
  tab: true,
  close_tab: true,
};

function refusalReason(code: string, nodeId: number | null): PlainKey {
  switch (code) {
    case "unauthorized":
      return "browser.reason.unpaired";
    case "forbidden":
      return nodeId === null
        ? "browser.reason.denied"
        : "browser.reason.deniedOnNode";
    case "unavailable":
      return nodeId === null
        ? "browser.reason.notRunning"
        : "browser.reason.nodeOffline";
    case "conflict":
      return "browser.reason.inUse";
    case "limited":
      return "browser.reason.tooMany";
    default:
      return "browser.reason.refused";
  }
}

/** The code of an engine `Error` envelope, or null for anything else. */
function refusalCode(data: ArrayBuffer): string | null {
  if (data.byteLength > MAX_REFUSAL) {
    return null;
  }
  try {
    const { payload } = fromBinary(EnvelopeSchema, new Uint8Array(data));
    return payload.case === "error" ? payload.value.code : null;
  } catch {
    return null;
  }
}

/** The picture in `data` when it is a PNG or JPEG of bounded size. */
export function picture(data: Uint8Array<ArrayBuffer>): Blob | null {
  if (data.length > MAX_PICTURE) {
    return null;
  }
  const starts = (magic: readonly number[]) =>
    magic.every((byte, index) => data[index] === byte);
  if (starts([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) {
    return new Blob([data], { type: "image/png" });
  }
  return starts([0xff, 0xd8, 0xff])
    ? new Blob([data], { type: "image/jpeg" })
    : null;
}

function object(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>)
    : null;
}

type Reply =
  | { readonly type: "ok" | "alive" }
  | { readonly type: "thumbnail"; readonly tab: string }
  | { readonly type: "error" | "missed"; readonly code: string }
  | { readonly type: "frame" | "page"; readonly page: BrowserPage };

function isTabId(value: unknown): value is string {
  return typeof value === "string" && TAB_ID.test(value);
}

/** The page of a `frame` or `page` message; null for a malformed one. */
function parsePage(value: Record<string, unknown>): BrowserPage | null {
  const { url, tabs: list, shown, back, forward, width } = value;
  if (
    typeof url !== "string" ||
    !Array.isArray(list) ||
    list.length > MAX_TABS ||
    (shown !== undefined && !isTabId(shown)) ||
    (back !== undefined && typeof back !== "boolean") ||
    (forward !== undefined && typeof forward !== "boolean")
  ) {
    return null;
  }
  const tabs: BrowserTab[] = [];
  const ids = new Set<string>();
  for (const item of list as readonly unknown[]) {
    const tab = object(item);
    if (tab === null) {
      return null;
    }
    const { index, title, active, id, url: address, chat, busy } = tab;
    if (
      typeof index !== "number" ||
      !Number.isSafeInteger(index) ||
      index < 0 ||
      typeof title !== "string" ||
      typeof active !== "boolean" ||
      (id !== undefined && (!isTabId(id) || ids.has(id))) ||
      (address !== undefined &&
        (typeof address !== "string" || address.length > MAX_TAB_URL))
    ) {
      return null;
    }
    if (id !== undefined) {
      ids.add(id);
    }
    // Only told apart by these, so a tab does without a malformed one.
    const owner = typeof chat === "string" && CHAT_ID.test(chat) ? chat : null;
    tabs.push({
      index,
      title,
      active,
      id: id ?? null,
      url: address ?? null,
      chat: owner,
      busy: owner !== null && busy === true,
    });
  }
  return {
    url,
    tabs,
    shown: shown ?? null,
    back: back ?? null,
    forward: forward ?? null,
    width:
      typeof width === "number" &&
      Number.isSafeInteger(width) &&
      width > 0 &&
      width <= MAX_WIDTH
        ? width
        : FULL_WIDTH,
    named: tabs.length > 0 && ids.size === tabs.length,
  };
}

function parseReply(text: string): Reply | null {
  if (text.length > MAX_REPLY_CHARS) {
    return null;
  }
  let value: Record<string, unknown> | null;
  try {
    value = object(JSON.parse(text));
  } catch {
    return null;
  }
  if (value === null) {
    return null;
  }
  const { type, code, tab } = value;
  switch (type) {
    case "ok":
    case "alive":
      return { type };
    case "error":
    case "missed":
      return typeof code === "string" ? { type, code } : null;
    case "thumbnail":
      return isTabId(tab) ? { type, tab } : null;
    case "frame":
    case "page": {
      const page = parsePage(value);
      return page === null ? null : { type, page };
    }
    default:
      return null;
  }
}

/**
 * Opens the browser of `botId` on `nodeId`, or its default browser for null,
 * view only until `setControl`. Pictures go to `draw` with their page, one at a
 * time and only the latest; null instead of one means that it still holds and
 * only the page's address or tabs changed. None come while the document is
 * hidden. Of the tabs, the one of `chat` is shown until the user looks at
 * another. Every change goes to `onState` until the view fails or `close` is
 * called; a view that ended is never resumed. `onIdle` is called instead when
 * the engine ended it because nobody used the browser, and `onUse` each time
 * that this view was use of it.
 */
export function openBrowser({
  nodeId,
  botId,
  chat = null,
  deviceKey,
  draw,
  onState,
  onIdle,
  onUse,
  base = window.location.href,
}: {
  readonly nodeId: number | null;
  readonly botId: bigint;
  /** The ID of the chat the view is in; null for none. */
  readonly chat?: string | null;
  readonly deviceKey: string;
  readonly draw: (picture: Blob | null, page: BrowserPage) => Promise<void>;
  readonly onState: (state: BrowserState) => void;
  readonly onIdle: () => void;
  readonly onUse?: () => void;
  readonly base?: string;
}): BrowserSession {
  let state = CONNECTING;
  let closed = false;
  let pending: Pending | null = null;
  /** What the user asked for, and what the engine last confirmed. */
  let wanted = false;
  let held = false;
  let waiting: BrowserAction[] = [];
  /** Counts what may have replaced the page shown. */
  let moves = 0;
  /** The page of the picture that comes next, once announced. */
  let announced: BrowserPage | null = null;
  /**
   * The tab looked at instead of the active one. With control it is only set
   * until the engine has made it the active one.
   */
  let viewing: string | null = null;
  /** The user chose that tab, which none of the bot's then takes the place of. */
  let picked = false;
  /** The tabs as last heard of, also with a picture that is not shown. */
  let latest: BrowserPage | null = null;
  /** The first one is the one asked for, if any is. */
  let thumbnails: Thumbnail[] = [];
  /** The next binary message is the thumbnail asked for. */
  let delivering = false;
  let upcoming: Upcoming | null = null;
  let drawing = false;
  /** Nothing is to be drawn now. */
  let resting = false;
  /** The engine was asked for pictures. */
  let watching = false;
  let missed = 0;
  /** The notice is about pictures, so the next one clears it. */
  let missNotice = false;
  /** The page last announced, which is not parsed again while it stays. */
  let last: { readonly text: string; readonly page: BrowserPage } | null = null;
  let silenceTimer: number | undefined;
  let replyTimer: number | undefined;

  const socket = new WebSocket(mediaUrl(base), MEDIA_PROTOCOL);
  socket.binaryType = "arraybuffer";

  const control = (): BrowserControl => {
    if (wanted) {
      return held ? "held" : "taking";
    }
    return held || pending?.kind === "take" || pending?.kind === "release"
      ? "returning"
      : "none";
  };

  const update = (change: Partial<BrowserState> = {}) => {
    if (closed) {
      return;
    }
    const next = { ...state, ...change, control: control(), viewing };
    if (
      next.phase !== state.phase ||
      next.control !== state.control ||
      next.page !== state.page ||
      next.viewing !== state.viewing ||
      next.settling !== state.settling ||
      next.notice !== state.notice
    ) {
      state = next;
      onState(next);
    }
  };

  const stop = () => {
    closed = true;
    waiting = [];
    upcoming = null;
    window.clearTimeout(silenceTimer);
    window.clearTimeout(replyTimer);
    document.removeEventListener("visibilitychange", watch);
    socket.onopen = null;
    socket.onmessage = null;
    socket.onclose = null;
    socket.close();
    const given = thumbnails;
    thumbnails = [];
    for (const { reject } of given) {
      reject(new Error("The view of the browser ended."));
    }
  };

  const fail = (reason: PlainKey) => {
    if (closed) {
      return;
    }
    wanted = false;
    held = false;
    pending = null;
    update({
      phase: "failed",
      reason,
      settling: false,
      notice: null,
      page: nodeId === null ? null : state.page,
    });
    stop();
  };

  const expectReply = (ms: number, reason: PlainKey) => {
    window.clearTimeout(replyTimer);
    replyTimer = window.setTimeout(() => {
      fail(reason);
    }, ms);
  };

  const tell = (message: object) => {
    socket.send(JSON.stringify(message));
  };

  const ask = (next: Pending, message: object) => {
    pending = next;
    expectReply(REPLY_TIMEOUT_MS, SILENT);
    tell(message);
  };

  /** Has the engine send pictures just while they can be seen. */
  function watch() {
    const wanted = document.visibilityState !== "hidden";
    if (state.phase === "live" && wanted !== watching) {
      watching = wanted;
      tell({ type: wanted ? "watch" : "pause" });
    }
  }

  /** Any message shows that the engine is there. */
  const heard = () => {
    window.clearTimeout(silenceTimer);
    silenceTimer = window.setTimeout(() => {
      fail(LOST);
    }, SILENCE_MS);
  };

  /** Sends the next request once the last one was answered. */
  const pump = () => {
    if (closed || state.phase !== "live" || pending !== null) {
      return;
    }
    if (wanted !== held) {
      // Letting go counts from now on, before the engine confirms it.
      held = false;
      const type = wanted ? "take" : "release";
      ask({ kind: type, moves: wanted }, { type });
      update();
      return;
    }
    const action = waiting.shift();
    if (action !== undefined) {
      ask({ kind: "input", moves: MOVES[action.type] === true }, action);
      return;
    }
    const [thumbnail] = thumbnails;
    if (thumbnail !== undefined) {
      ask(
        { kind: "thumbnail", moves: false },
        { type: "thumbnail", tab: thumbnail.tab },
      );
    }
  };

  const answered = () => {
    pending = null;
    window.clearTimeout(replyTimer);
  };

  /** The page may be another than the picture's: wait for a newer one. */
  const unsettle = () => {
    moves += 1;
    update({ settling: true });
  };

  /** Whether a picture with `page` is of the tab to be shown. */
  const isWanted = (page: BrowserPage) =>
    viewing === null ? page.shown === null : picturedTab(page)?.id === viewing;

  /** Leaves out what waits to be drawn, which the engine counts all the same. */
  const skip = () => {
    if ((upcoming?.picture ?? null) !== null) {
      tell({ type: "shown" });
    }
    upcoming = null;
  };

  /** Has the engine show the tab `next`, or with null the active one. */
  const look = (next: string | null) => {
    if (next === viewing) {
      return;
    }
    viewing = next;
    tell({ type: "view", tab: next });
    skip();
    unsettle();
  };

  /** The tab of the chat the view is in, if it has one. */
  const ownTab = ({ named, tabs }: BrowserPage): BrowserTab | undefined => {
    const own = tabs.filter((tab) => tab.chat !== null && tab.chat === chat);
    return named ? (own.find(({ busy }) => busy) ?? own[0]) : undefined;
  };

  /**
   * Goes to that tab, or to the active one, unless the user looks at one of
   * their choice or has control. Active, it is followed as such at first.
   * Returns the tab looked at then.
   */
  const goHome = (): string | null => {
    if (latest !== null && !picked && control() === "none") {
      const own = ownTab(latest);
      look(
        own === undefined || (viewing === null && own.active) ? null : own.id,
      );
    }
    return viewing;
  };

  const accepted = (request: Pending) => {
    if (request.kind === "take") {
      held = true;
      picked = false;
      missNotice = false;
      // The engine follows the active tab again. What the user looked at is
      // what they mean to control, so it becomes the active one first.
      const tab = wanted
        ? latest?.tabs.find(({ id }) => id !== null && id === viewing)
        : undefined;
      if (tab === undefined || tab.active) {
        viewing = null;
      } else {
        waiting = [{ type: "tab", index: tab.index }];
      }
      // The bot worked on since the picture shown.
      update({ notice: null });
      unsettle();
    } else if (
      request.kind === "input" &&
      waiting.length === 0 &&
      !missNotice
    ) {
      update({ notice: null });
    } else {
      update();
      goHome();
    }
  };

  /** Ends the request for a thumbnail, with its `picture` if there is one. */
  const settleThumbnail = (picture: Blob | null) => {
    const thumbnail = thumbnails.shift();
    if (picture === null) {
      thumbnail?.reject(new Error("There is no picture of this tab."));
    } else {
      thumbnail?.resolve(picture);
    }
  };

  const refused = (request: Pending | null, code: string) => {
    if (request === null || code === "unauthorized" || code === "forbidden") {
      fail(refusalReason(code, nodeId));
      return;
    }
    switch (request.kind) {
      case "take":
        wanted = false;
        missNotice = false;
        if (viewing !== null) {
          // The engine may have gone back to the active tab for it.
          tell({ type: "view", tab: viewing });
        }
        update({
          notice:
            code === "conflict"
              ? "browser.notice.controlled"
              : "browser.notice.notTaken",
        });
        return;
      case "release":
        if (code === "conflict") {
          // The engine had taken it back already.
          update();
        } else {
          // Closing the socket is the other way to give control back.
          fail("browser.reason.returned");
        }
        return;
      case "input":
        // What was still to come relied on this one.
        waiting = [];
        missNotice = false;
        if (code === "conflict") {
          wanted = false;
          held = false;
          update({ notice: "browser.notice.controlLost" });
        } else {
          update({
            notice:
              code === "limited"
                ? "browser.notice.busyInput"
                : "browser.notice.failed",
          });
          unsettle();
        }
        return;
      case "thumbnail":
        settleThumbnail(null);
    }
  };

  /** The browser gave no picture; the engine asks it again by itself. */
  const miss = (code: string) => {
    missed += 1;
    // A busy node, unlike a failing browser, is worth any wait.
    if (code !== "limited" && missed >= MAX_MISSED) {
      fail(SILENT);
    } else if (missed > 1) {
      missNotice = true;
      update({
        notice:
          code === "limited" ? "browser.notice.busy" : "browser.notice.missed",
      });
    }
  };

  /** Draws what is `upcoming`, then what came meanwhile. */
  const paint = () => {
    if (drawing || resting || upcoming === null) {
      return;
    }
    const { picture: image, page, moves: caughtUp } = upcoming;
    upcoming = null;
    drawing = true;
    draw(image, page).then(
      () => {
        drawing = false;
        if (closed) {
          return;
        }
        if (image !== null) {
          tell({ type: "shown" });
        }
        update({
          page,
          settling: state.settling && caughtUp !== moves,
          notice: missNotice ? null : state.notice,
        });
        missNotice = false;
        paint();
      },
      () => {
        fail("browser.reason.picture");
      },
    );
  };

  /** Takes in a picture, or a page whose picture still holds. */
  const show = (image: Blob | null, page: BrowserPage) => {
    missed = 0;
    latest = page;
    if (viewing !== null && page.tabs.every(({ id }) => id !== viewing)) {
      // The tab is gone, and the active one is followed as before.
      viewing = null;
      picked = false;
      skip();
      unsettle();
      if (goHome() === null && image === null) {
        tell({ type: "view", tab: null });
        return;
      }
    }
    goHome();
    if (!isWanted(page)) {
      // From before the engine heard which tab to show.
      if (image !== null) {
        tell({ type: "shown" });
      }
      return;
    }
    const skipped = upcoming?.picture ?? null;
    if (image === null) {
      // Before the first picture there is nothing it could be about.
      if (state.page !== null || drawing) {
        upcoming = { picture: skipped, page, moves: upcoming?.moves ?? -1 };
      }
    } else {
      if (skipped !== null) {
        // Never drawn, as this one is newer, but the engine counts them.
        tell({ type: "shown" });
      }
      // After the answer to what moved the page, the engine sends only
      // pictures from after it.
      const behind =
        pending?.moves === true ||
        waiting.some(({ type }) => MOVES[type] === true);
      upcoming = { picture: image, page, moves: behind ? -1 : moves };
    }
    paint();
  };

  const receiveText = (text: string) => {
    const reply: Reply | null =
      last?.text === text
        ? { type: "frame", page: last.page }
        : parseReply(text);
    if (reply === null) {
      fail(UNEXPECTED);
      return;
    }
    if (reply.type === "error" && reply.code === IDLE) {
      stop();
      onIdle();
      return;
    }
    if (announced !== null || delivering) {
      // The connection may end before the picture that was announced.
      fail(
        reply.type === "error" ? refusalReason(reply.code, nodeId) : UNEXPECTED,
      );
      return;
    }
    const request = pending;
    switch (reply.type) {
      case "alive":
        return;
      case "frame":
        last = { text, page: reply.page };
        announced = reply.page;
        return;
      case "page":
        show(null, reply.page);
        return;
      case "missed":
        miss(reply.code);
        return;
      case "thumbnail":
        if (request?.kind !== "thumbnail" || thumbnails[0]?.tab !== reply.tab) {
          fail(UNEXPECTED);
          return;
        }
        delivering = true;
        return;
      case "error":
        answered();
        if (request?.kind === "input") {
          viewing = null;
        }
        refused(request, reply.code);
        pump();
        return;
      case "ok":
        if (request === null || request.kind === "thumbnail") {
          fail(UNEXPECTED);
          return;
        }
        answered();
        if (request.kind === "input") {
          // The tab looked at, if any, is the active one now.
          viewing = null;
        }
        onUse?.();
        accepted(request);
        pump();
    }
  };

  const receivePicture = (data: ArrayBuffer) => {
    if (delivering) {
      delivering = false;
      answered();
      settleThumbnail(picture(new Uint8Array(data)));
      pump();
      return;
    }
    if (announced === null) {
      const code = refusalCode(data);
      fail(code === null ? UNEXPECTED : refusalReason(code, nodeId));
      return;
    }
    const image = picture(new Uint8Array(data));
    if (image === null) {
      fail(UNEXPECTED);
      return;
    }
    const page = announced;
    announced = null;
    show(image, page);
  };

  const receiveReady = (data: unknown) => {
    if (!(data instanceof ArrayBuffer)) {
      fail(UNEXPECTED);
      return;
    }
    if (new TextDecoder().decode(data.slice(0, 6)) === "ready") {
      window.clearTimeout(replyTimer);
      onUse?.();
      update({ phase: "live" });
      heard();
      watch();
      return;
    }
    const code = refusalCode(data);
    fail(code === null ? UNEXPECTED : refusalReason(code, nodeId));
  };

  expectReply(CONNECT_TIMEOUT_MS, "browser.reason.noAnswer");
  document.addEventListener("visibilitychange", watch);
  socket.onopen = () => {
    socket.send(
      mediaOpenFrame(deviceKey, {
        case: "browser",
        value: { bot: botId, node: BigInt(nodeId ?? 0) },
      }),
    );
  };
  socket.onmessage = (event: MessageEvent<unknown>) => {
    const { data } = event;
    if (state.phase !== "live") {
      receiveReady(data);
      return;
    }
    heard();
    if (typeof data === "string") {
      receiveText(data);
    } else if (data instanceof ArrayBuffer) {
      receivePicture(data);
    } else {
      fail(UNEXPECTED);
    }
  };
  socket.onclose = () => {
    fail(state.phase === "live" ? LOST : "browser.reason.closed");
  };

  return {
    setControl(next) {
      if (closed || state.phase !== "live" || next === wanted) {
        return;
      }
      if (!next && nodeId === null && pending?.kind === "take") {
        // A queued release can arrive only *after* the engine grants control
        // and protects the profile. Disconnect to withdraw a pending take.
        fail("browser.reason.cancelled");
        return;
      }
      wanted = next;
      waiting = [];
      if (next) {
        missNotice = false;
        update({ notice: null });
      } else {
        update({ settling: state.page !== null && !isWanted(state.page) });
      }
      pump();
    },
    act(action, repeat = false) {
      if (
        closed ||
        !wanted ||
        !held ||
        (state.settling && LEAVES[action.type] !== true) ||
        (repeat && waiting.length > 0)
      ) {
        return false;
      }
      if (action.type === "zoom") {
        waiting = waiting.filter(({ type }) => type !== "zoom");
      }
      const last = waiting.at(-1);
      if (
        action.type === "type" &&
        last?.type === "type" &&
        byteLength(last.text) + byteLength(action.text) <= MAX_TYPE_BYTES
      ) {
        waiting[waiting.length - 1] = {
          type: "type",
          text: last.text + action.text,
        };
      } else if (action.type === "scroll") {
        const before = last?.type === "scroll" ? last.delta : 0;
        const delta = Math.max(
          -MAX_SCROLL,
          Math.min(MAX_SCROLL, before + action.delta),
        );
        if (last?.type === "scroll") {
          waiting.pop();
        }
        if (delta !== 0) {
          waiting.push({ type: "scroll", delta });
        }
      } else if (waiting.length >= MAX_WAITING) {
        missNotice = false;
        update({ notice: "browser.notice.tooFast" });
        return false;
      } else {
        waiting.push(action);
      }
      if (MOVES[action.type] === true) {
        unsettle();
      }
      pump();
      return true;
    },
    view(tab) {
      if (closed || wanted || held || latest?.named !== true) {
        return;
      }
      const { tabs } = latest;
      const target = tabs.find(({ id }) => id === tab);
      // To look at the tab where the bot works is to follow it. Where the tabs
      // have chats, that is the one of this chat, and any other stays shown
      // also once it is the active one no more.
      if (
        target === undefined ||
        target === ownTab(latest) ||
        (target.active && tabs.every((other) => other.chat === null))
      ) {
        picked = false;
        goHome();
      } else {
        picked = true;
        look(target.id);
      }
    },
    hold(next) {
      if (closed || next === resting) {
        return;
      }
      resting = next;
      paint();
    },
    thumbnail(tab) {
      if (
        closed ||
        latest?.named !== true ||
        thumbnails.length >= MAX_THUMBNAILS
      ) {
        return Promise.reject(new Error("No thumbnail can be asked for now."));
      }
      return new Promise((resolve, reject) => {
        thumbnails.push({ tab, resolve, reject });
        pump();
      });
    },
    close() {
      if (!closed) {
        stop();
      }
    },
  };
}
