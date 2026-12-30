/**
 * What a bot may ask this page to do once its user approved it here: how
 * croffle looks on this device, and which chat, screen, or setting it shows.
 * A fixed list of named actions, each carried out by the part of the app that
 * owns it. An address, markup, or code is never taken from the request, and
 * what only the user may do stays a press of theirs: an action at most brings
 * them to the button that sends, takes control of a screen, or disconnects.
 */
import { useEffect, useEffectEvent } from "react";

import { t, type PlainKey } from "../../i18n";
import { MAX_MEMBERS } from "../connection/tree";

const CORNERS = [
  "top-left",
  "top-right",
  "bottom-left",
  "bottom-right",
] as const;

type LocalAction =
  | { readonly op: "theme"; readonly theme: "light" | "dark" }
  | { readonly op: "compact_chats"; readonly compact: boolean }
  /** In CSS px; null for the default. */
  | { readonly op: "pane_width"; readonly width: number | null }
  | {
      readonly op: "folder";
      readonly folder_id: number;
      readonly open: boolean;
    }
  | { readonly op: "search_chats"; readonly query: string }
  | { readonly op: "open_chats" }
  | {
      readonly op: "open_chat";
      readonly chat_id: number;
      /** The event cursor of the message it opens at. */
      readonly cursor?: number;
    }
  | {
      readonly op: "open_screen";
      readonly chat_id: number;
      readonly node_id: number;
    }
  | {
      readonly op: "open_browser";
      readonly chat_id: number;
      /** Absent for the default browser. */
      readonly node_id?: number;
      /** Absent for the chat's lead. */
      readonly bot_id?: number;
    }
  /** Changes the window of the screen open in the chat shown. */
  | {
      readonly op: "screen_view";
      readonly size?: "small" | "large";
      /** Where the small window rests. */
      readonly corner?: (typeof CORNERS)[number];
      /** Of the small window, in CSS px; null for the default. */
      readonly width?: number | null;
      readonly pinned?: boolean;
    }
  | { readonly op: "close_screen" }
  | { readonly op: "reconnect_screen" }
  /** Focuses the button that takes control, for the user to press. */
  | { readonly op: "offer_takeover" }
  | { readonly op: "return_control" }
  | { readonly op: "new_chat"; readonly bot_ids?: readonly number[] }
  /** Fills an empty message field, for the user to send or not. */
  | {
      readonly op: "draft";
      /** Absent for the new chat. */
      readonly chat_id?: number;
      readonly text: string;
    }
  | {
      readonly op: "chat_model";
      /** Absent for the new chat. */
      readonly chat_id?: number;
      /** Empty for Auto. */
      readonly model?: string;
      readonly account_id?: number;
      /** Empty for Auto. */
      readonly effort?: string;
      readonly fast?: boolean;
    }
  | {
      readonly op: "open_settings";
      readonly page?: string;
      readonly id?: string | number;
      readonly view?: string;
    }
  | { readonly op: "close_settings" }
  /** Asks the user whether to disconnect this browser. */
  | { readonly op: "open_disconnect" };

type LocalOp = LocalAction["op"];
type ActionOf<Op extends LocalOp> = Extract<LocalAction, { readonly op: Op }>;

/** A field's check, and whether the action may go without it. */
interface Field {
  readonly valid: (value: unknown) => boolean;
  readonly optional?: true;
}

type Shapes = {
  readonly [Op in LocalOp]: Readonly<
    Record<Exclude<keyof ActionOf<Op>, "op">, Field>
  >;
};

/** Longest name or search, and longest draft, in characters. */
const MAX_TEXT = 200;
const MAX_DRAFT = 4000;

const isId = (value: unknown): value is number =>
  Number.isSafeInteger(value) && Number(value) > 0;
const isText = (value: unknown, max = MAX_TEXT) =>
  typeof value === "string" && Array.from(value).length <= max;
/** One step of a page's address, so never a path or a URL. */
const isName = (value: unknown) =>
  typeof value === "string" && /^[\w-]{1,64}$/.test(value);

const ID: Field = { valid: isId };
const OPTIONAL_ID: Field = { valid: isId, optional: true };
const FLAG: Field = { valid: (value) => typeof value === "boolean" };
const OPTIONAL_FLAG: Field = { ...FLAG, optional: true };
const WIDTH: Field = { valid: (value) => value === null || isId(value) };
const TEXT: Field = { valid: (value) => isText(value) };
const OPTIONAL_TEXT: Field = { ...TEXT, optional: true };
const OPTIONAL_NAME: Field = { valid: isName, optional: true };

const SHAPES: Shapes = {
  theme: { theme: { valid: (value) => value === "light" || value === "dark" } },
  compact_chats: { compact: FLAG },
  pane_width: { width: WIDTH },
  folder: { folder_id: ID, open: FLAG },
  search_chats: { query: TEXT },
  open_chats: {},
  open_chat: { chat_id: ID, cursor: OPTIONAL_ID },
  open_screen: { chat_id: ID, node_id: ID },
  open_browser: { chat_id: ID, node_id: OPTIONAL_ID, bot_id: OPTIONAL_ID },
  screen_view: {
    size: {
      valid: (value) => value === "small" || value === "large",
      optional: true,
    },
    corner: {
      valid: (value) => CORNERS.some((corner) => corner === value),
      optional: true,
    },
    width: { ...WIDTH, optional: true },
    pinned: OPTIONAL_FLAG,
  },
  close_screen: {},
  reconnect_screen: {},
  offer_takeover: {},
  return_control: {},
  draft: {
    chat_id: OPTIONAL_ID,
    text: {
      valid: (value) => isText(value, MAX_DRAFT) && String(value).trim() !== "",
    },
  },
  new_chat: {
    bot_ids: {
      valid: (value) =>
        Array.isArray(value) &&
        value.length > 0 &&
        value.length <= MAX_MEMBERS &&
        value.every(isId) &&
        new Set(value).size === value.length,
      optional: true,
    },
  },
  chat_model: {
    chat_id: OPTIONAL_ID,
    model: OPTIONAL_TEXT,
    account_id: OPTIONAL_ID,
    effort: OPTIONAL_TEXT,
    fast: OPTIONAL_FLAG,
  },
  open_settings: {
    page: OPTIONAL_NAME,
    id: { valid: (value) => isId(value) || isName(value), optional: true },
    view: OPTIONAL_NAME,
  },
  close_settings: {},
  open_disconnect: {},
};

/** The action `body` spells out exactly, or null for anything else. */
function parseAction(body: unknown): LocalAction | null {
  if (typeof body !== "object" || body === null) {
    return null;
  }
  const { op, ...fields } = body as Readonly<Record<string, unknown>>;
  if (typeof op !== "string" || !Object.hasOwn(SHAPES, op)) {
    return null;
  }
  const shape: Readonly<Record<string, Field>> = SHAPES[op as LocalOp];
  if (
    Object.keys(fields).some((name) => !Object.hasOwn(shape, name)) ||
    Object.entries(shape).some(([name, { valid, optional }]) =>
      Object.hasOwn(fields, name) ? !valid(fields[name]) : optional !== true,
    )
  ) {
    return null;
  }
  const action = body as LocalAction;
  if (action.op === "screen_view") {
    return Object.keys(fields).length === 0 ? null : action;
  }
  // An account answers with a model of its own, and a view is of an entry.
  if (action.op === "chat_model") {
    return action.account_id !== undefined && action.model === undefined
      ? null
      : action;
  }
  if (action.op === "open_settings") {
    return (action.id !== undefined && action.page === undefined) ||
      (action.view !== undefined && action.id === undefined)
      ? null
      : action;
  }
  return action;
}

/**
 * Why an action cannot be done here. Its message is made when it is read, so
 * a card that keeps the error tells it in the language the app has then.
 */
export function localError(key: PlainKey): Error {
  return Object.defineProperty(new Error(), "message", { get: () => t(key) });
}

/** The part of the app that carries out each action, while it shows. */
const handlers = new Map<LocalOp, (action: LocalAction) => Promise<void>>();

/**
 * Carries out the action `op` while the caller is mounted. `run` throws an
 * `Error`, in words for the user (`localError`), when it cannot, and then
 * changes nothing.
 */
export function useLocalAction<Op extends LocalOp>(
  op: Op,
  run: (action: ActionOf<Op>) => void | Promise<void>,
): void {
  const latest = useEffectEvent(run);
  useEffect(() => {
    const handler = async (action: LocalAction) => {
      await latest(action as ActionOf<Op>);
    };
    handlers.set(op, handler);
    return () => {
      if (handlers.get(op) === handler) {
        handlers.delete(op);
      }
    };
  }, [op]);
}

/**
 * Carries out the approved `body` on this device. Rejects with an `Error`, in
 * words for the user, when it is not an action or cannot be done here now.
 */
export async function applyLocal(body: unknown): Promise<void> {
  const action = parseAction(body);
  if (action === null) {
    throw localError("chatManage.local.unknown");
  }
  const handler = handlers.get(action.op);
  if (handler === undefined) {
    throw localError("chatManage.local.unavailable");
  }
  await handler(action);
}
