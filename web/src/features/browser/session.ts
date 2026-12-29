/**
 * Live view of a bot's browser, through the engine socket
 * `GET /api/browser/{bot}` for the default one, or
 * `GET /api/nodes/{id}/browser/{bot}` for the one on a node (ADR 0079). Both
 * speak the same. The device key travels only in the first frame. After the
 * engine's binary `ready` the socket answers one JSON request at a time, so
 * every picture and every input waits for the reply before it: nothing piles
 * up at the engine, and what the user did is never sent twice.
 */
import { fromBinary } from "@bufbuild/protobuf";

import { EnvelopeSchema } from "../../generated/croffle/v1/envelope_pb";
import { PROTOCOL, authenticateFrame } from "../connection";
import {
  type BrowserAction,
  byteLength,
  MAX_SCROLL,
  MAX_TYPE_BYTES,
} from "./input";

/** Time to reach `ready` before the attempt is given up. */
export const CONNECT_TIMEOUT_MS = 15_000;
/** Time for one reply; taking control waits for the bot's current step. */
export const REPLY_TIMEOUT_MS = 60_000;
/** Shortest time from asking for one picture to asking for the next. */
export const FRAME_MS = 280;
/** Pause after a picture the browser did not deliver. */
export const FRAME_RETRY_MS = 2000;
/** Pictures missed in a row before the view of an unresponsive browser ends. */
export const MAX_FRAME_FAILURES = 5;
/**
 * Most actions waiting for their turn; text and scrolling are joined, and of
 * several zooms only the last one waits.
 */
export const MAX_WAITING = 64;

/** Largest refusal decoded; an `Error` envelope is tiny. */
const MAX_REFUSAL = 1024;
/** Largest JSON reply read. */
const MAX_REPLY_CHARS = 1024 * 1024;
/** Largest picture a browser sends. */
const MAX_PICTURE = 4 * 1024 * 1024;
const MAX_TABS = 1000;

const UNEXPECTED = "The engine sent an unexpected reply.";
const TOO_FAST = "The browser cannot keep up, so the last input was left out.";

export interface BrowserTab {
  readonly index: number;
  readonly title: string;
  readonly active: boolean;
}

export interface BrowserPage {
  readonly url: string;
  readonly tabs: readonly BrowserTab[];
}

/** `taking` and `returning` wait for the engine; only `held` sends input. */
export type BrowserControl = "none" | "taking" | "held" | "returning";

export interface BrowserState {
  readonly phase: "connecting" | "live" | "failed";
  /** Why the view ended; null unless `failed`. */
  readonly reason: string | null;
  readonly control: BrowserControl;
  /** The page of the picture last drawn; null before the first. */
  readonly page: BrowserPage | null;
  /**
   * The page may have changed since the picture shown, so input aimed at
   * that picture is refused until the next one.
   */
  readonly settling: boolean;
  /** What went wrong last without ending the view. */
  readonly notice: string | null;
}

export const CONNECTING: BrowserState = {
  phase: "connecting",
  reason: null,
  control: "none",
  page: null,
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
  /** Ends the view, which also gives control back. */
  close: () => void;
}

/** The request whose reply is awaited. */
type Pending =
  | { readonly kind: "take" | "release" | "input" }
  | {
      readonly kind: "frame";
      /** Value of `moves` this picture catches up with, or -1 for none. */
      readonly moves: number;
      /** The page of the picture that comes next, once announced. */
      page: BrowserPage | null;
    };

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

/**
 * Same-origin `ws:` or `wss:` URL of the browser of `botId` on `nodeId`, or
 * of its default browser for null.
 */
export function browserUrl(
  nodeId: number | null,
  botId: bigint,
  base: string,
): string {
  const place = nodeId === null ? "" : `/nodes/${String(nodeId)}`;
  const url = new URL(`/api${place}/browser/${String(botId)}`, base);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

function refusalReason(code: string, nodeId: number | null): string {
  switch (code) {
    case "unauthorized":
      return "This device is no longer paired.";
    case "forbidden":
      return nodeId === null
        ? "Browser access denied. Check Settings → Vault and reconnect if unlocked."
        : "This node does not allow the browser for this bot.";
    case "unavailable":
      return nodeId === null
        ? "The browser service is not running."
        : "The node is offline or does not offer a browser.";
    case "conflict":
      return "Another device is using this browser.";
    case "limited":
      return "Too many attempts. Try again shortly.";
    default:
      return "The engine refused the browser request.";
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
  | { readonly type: "ok" }
  | { readonly type: "error"; readonly code: string }
  | { readonly type: "frame"; readonly page: BrowserPage };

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
  switch (value?.["type"]) {
    case "ok":
      return { type: "ok" };
    case "error": {
      const code = value["code"];
      return typeof code === "string" ? { type: "error", code } : null;
    }
    case "frame": {
      const url = value["url"];
      const list = value["tabs"];
      if (
        typeof url !== "string" ||
        !Array.isArray(list) ||
        list.length > MAX_TABS
      ) {
        return null;
      }
      const tabs: BrowserTab[] = [];
      for (const item of list as readonly unknown[]) {
        const tab = object(item);
        const index = tab?.["index"];
        const title = tab?.["title"];
        const active = tab?.["active"];
        if (
          typeof index !== "number" ||
          !Number.isSafeInteger(index) ||
          index < 0 ||
          typeof title !== "string" ||
          typeof active !== "boolean"
        ) {
          return null;
        }
        tabs.push({ index, title, active });
      }
      return { type: "frame", page: { url, tabs } };
    }
    default:
      return null;
  }
}

/**
 * Opens the browser of `botId` on `nodeId`, or its default browser for null,
 * view only until `setControl`. Each picture goes to `draw` with its page, and
 * the next is asked for only once that settled. Every change goes to `onState`
 * until the view fails or `close` is called; a view that ended is never
 * resumed.
 */
export function openBrowser({
  nodeId,
  botId,
  deviceKey,
  draw,
  onState,
  base = window.location.href,
}: {
  readonly nodeId: number | null;
  readonly botId: bigint;
  readonly deviceKey: string;
  readonly draw: (picture: Blob, page: BrowserPage) => Promise<void>;
  readonly onState: (state: BrowserState) => void;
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
  let frameDue = true;
  let missed = 0;
  /** The last request was input, so a due picture goes first. */
  let afterInput = false;
  /** The notice is about pictures, so the next one clears it. */
  let frameNotice = false;
  let lastPage = "";
  let frameTimer: number | undefined;
  let replyTimer: number | undefined;

  const socket = new WebSocket(browserUrl(nodeId, botId, base), PROTOCOL);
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
    const next = { ...state, ...change, control: control() };
    if (
      next.phase !== state.phase ||
      next.control !== state.control ||
      next.page !== state.page ||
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
    window.clearTimeout(frameTimer);
    window.clearTimeout(replyTimer);
    document.removeEventListener("visibilitychange", pump);
    socket.onopen = null;
    socket.onmessage = null;
    socket.onclose = null;
    socket.close();
  };

  const fail = (reason: string) => {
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

  const expectReply = (ms: number, reason: string) => {
    window.clearTimeout(replyTimer);
    replyTimer = window.setTimeout(() => {
      fail(reason);
    }, ms);
  };

  const ask = (next: Pending, message: object) => {
    pending = next;
    afterInput = next.kind === "input";
    expectReply(REPLY_TIMEOUT_MS, "The browser stopped answering.");
    socket.send(JSON.stringify(message));
  };

  const scheduleFrame = (ms: number) => {
    frameDue = false;
    window.clearTimeout(frameTimer);
    frameTimer = window.setTimeout(() => {
      frameDue = true;
      pump();
    }, ms);
  };

  /** Sends the next request once the last one was answered. */
  function pump() {
    if (closed || state.phase !== "live" || pending !== null) {
      return;
    }
    if (wanted !== held) {
      // Letting go counts from now on, before the engine confirms it.
      held = false;
      const type = wanted ? "take" : "release";
      ask({ kind: type }, { type });
      update();
      return;
    }
    const wantsFrame = frameDue && document.visibilityState !== "hidden";
    if (!(wantsFrame && afterInput)) {
      const action = waiting.shift();
      if (action !== undefined) {
        ask({ kind: "input" }, action);
        return;
      }
    }
    if (wantsFrame) {
      scheduleFrame(FRAME_MS);
      ask(
        {
          kind: "frame",
          moves: waiting.length === 0 ? moves : -1,
          page: null,
        },
        { type: "frame" },
      );
    }
  }

  const answered = () => {
    pending = null;
    window.clearTimeout(replyTimer);
  };

  /** The page may differ from the picture: wait for the next one. */
  const unsettle = () => {
    moves += 1;
    update({ settling: true });
  };

  const accepted = (request: Pending) => {
    if (request.kind === "take") {
      held = true;
      frameNotice = false;
      // The bot worked on since the picture shown.
      update({ notice: null });
      unsettle();
    } else if (
      request.kind === "input" &&
      waiting.length === 0 &&
      !frameNotice
    ) {
      update({ notice: null });
    } else {
      update();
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
        frameNotice = false;
        update({
          notice:
            code === "conflict"
              ? "Another device has control of this browser."
              : "Could not take control. Try again.",
        });
        return;
      case "release":
        if (code === "conflict") {
          // The engine had taken it back already.
          update();
        } else {
          // Closing the socket is the other way to give control back.
          fail("Control was returned by disconnecting.");
        }
        return;
      case "input":
        // What was still to come relied on this one.
        waiting = [];
        frameNotice = false;
        if (code === "conflict") {
          wanted = false;
          held = false;
          update({ notice: "You no longer have control." });
        } else {
          update({
            notice:
              code === "limited"
                ? "The node is busy, so the last input was left out."
                : "The browser could not do that.",
          });
          unsettle();
        }
        return;
      case "frame":
        missed += 1;
        // A busy node, unlike a failing browser, is worth any wait.
        if (code !== "limited" && missed >= MAX_FRAME_FAILURES) {
          fail("The browser stopped answering.");
          return;
        }
        scheduleFrame(FRAME_RETRY_MS);
        if (missed > 1) {
          frameNotice = true;
          update({
            notice:
              code === "limited"
                ? "The node is busy. Trying again."
                : "The browser did not answer. Trying again.",
          });
        }
        return;
    }
  };

  const receiveText = (text: string) => {
    const request = pending;
    if (request?.kind === "frame" && request.page !== null) {
      fail(UNEXPECTED);
      return;
    }
    // A page that stays the same is not parsed again.
    const same = request?.kind === "frame" && text === lastPage;
    const reply: Reply | null =
      same && state.page !== null
        ? { type: "frame", page: state.page }
        : parseReply(text);
    if (reply === null) {
      fail(UNEXPECTED);
    } else if (reply.type === "frame") {
      if (request?.kind === "frame") {
        lastPage = text;
        request.page = reply.page;
      } else {
        fail(UNEXPECTED);
      }
    } else if (reply.type === "error") {
      answered();
      refused(request, reply.code);
      pump();
    } else if (request === null || request.kind === "frame") {
      fail(UNEXPECTED);
    } else {
      answered();
      accepted(request);
      pump();
    }
  };

  const receivePicture = (data: ArrayBuffer) => {
    const request = pending;
    if (request?.kind !== "frame" || request.page === null) {
      const code = refusalCode(data);
      fail(code === null ? UNEXPECTED : refusalReason(code, nodeId));
      return;
    }
    const { page } = request;
    const image = picture(new Uint8Array(data));
    if (image === null) {
      fail(UNEXPECTED);
      return;
    }
    draw(image, page).then(
      () => {
        if (closed || pending !== request) {
          return;
        }
        answered();
        missed = 0;
        update({
          page,
          settling: state.settling && request.moves !== moves,
          notice: frameNotice ? null : state.notice,
        });
        frameNotice = false;
        pump();
      },
      () => {
        fail("The browser picture could not be shown.");
      },
    );
  };

  const receiveReady = (data: unknown) => {
    if (!(data instanceof ArrayBuffer)) {
      fail(UNEXPECTED);
      return;
    }
    if (new TextDecoder().decode(data.slice(0, 6)) === "ready") {
      window.clearTimeout(replyTimer);
      update({ phase: "live" });
      pump();
      return;
    }
    const code = refusalCode(data);
    fail(code === null ? UNEXPECTED : refusalReason(code, nodeId));
  };

  expectReply(CONNECT_TIMEOUT_MS, "The engine did not answer.");
  document.addEventListener("visibilitychange", pump);
  socket.onopen = () => {
    socket.send(authenticateFrame(deviceKey, 0n));
  };
  socket.onmessage = (event: MessageEvent<unknown>) => {
    const { data } = event;
    if (state.phase !== "live") {
      receiveReady(data);
    } else if (typeof data === "string") {
      receiveText(data);
    } else if (data instanceof ArrayBuffer) {
      receivePicture(data);
    } else {
      fail(UNEXPECTED);
    }
  };
  socket.onclose = () => {
    fail(
      state.phase === "live"
        ? "The connection to the browser was lost."
        : "The engine closed the browser connection.",
    );
  };

  return {
    setControl(next) {
      if (closed || state.phase !== "live" || next === wanted) {
        return;
      }
      if (!next && nodeId === null && pending?.kind === "take") {
        // A queued release can arrive only *after* the engine grants control
        // and protects the profile. Disconnect to withdraw a pending take.
        fail("Takeover cancelled. Reconnect to watch.");
        return;
      }
      wanted = next;
      waiting = [];
      if (next) {
        frameNotice = false;
        update({ notice: null });
      } else {
        update({ settling: false });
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
        frameNotice = false;
        update({ notice: TOO_FAST });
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
    close() {
      if (!closed) {
        stop();
      }
    },
  };
}
