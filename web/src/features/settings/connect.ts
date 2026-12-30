/**
 * Apps connected to a bot over the engine's own MCP server: the permissions
 * they may hold and the owner's ConnectedApps and ConnectedAppConsent RPC
 * methods (consent lives in the connect feature). Same request rules as the
 * rest of the app (connection/http.ts). Everything an app wrote (its name
 * and its messages) is untrusted text: it is shown as plain text and never
 * acted on.
 */
import { t, type PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  RequestError,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Body,
  type Json,
} from "../connection/http";
import { MAX_TIME_MS } from "../connection/protocol";

export { RequestError };

/** The permission that lets an app chat with the bot like the owner does. */
export const CHAT = "questions:ask";
/** The permission for direct searches; chatting does not depend on it. */
export const KNOWLEDGE = "knowledge:read";

/** Everything an app may be allowed. */
export const scopes: readonly string[] = [
  "messages:write",
  "messages:read",
  CHAT,
  "information:write",
  KNOWLEDGE,
  "tasks:create",
  "tasks:read",
];

const SCOPE_LABELS: ReadonlyMap<string, PlainKey> = new Map([
  ["messages:write", "connect.scope.messagesWrite"],
  ["messages:read", "connect.scope.messagesRead"],
  [CHAT, "connect.scope.chat"],
  ["information:write", "connect.scope.information"],
  [KNOWLEDGE, "connect.scope.knowledge"],
  ["tasks:create", "connect.scope.tasksCreate"],
  ["tasks:read", "connect.scope.tasksRead"],
]);

/**
 * What a permission lets the app do, seen from the owner's side, or the
 * permission itself when it is not a known one.
 */
export function scopeLabel(scope: string): string {
  const label = SCOPE_LABELS.get(scope);
  return label === undefined ? scope : t(label);
}

/** What a permission gives away, where its label alone does not say so. */
export function scopeDetail(scope: string): string | undefined {
  return scope === CHAT ? t("connect.scope.chat.detail") : undefined;
}

/** The longest message or reply the engine takes, in UTF-8 bytes. */
export const MAX_TEXT_BYTES = 8192;

/** Largest reply read: bounded lists of texts of up to 8 KiB, escaped. */
const MAX_REPLY_BYTES = 8 * 1024 * 1024;

/** Longest wait for a reply; the change may still have been applied. */
const LIMIT_MS = 30_000;

const encoder = new TextEncoder();

export function bytes(value: string): number {
  return encoder.encode(value).length;
}

/** Characters that could reorder, hide, or break the text around a name. */
const UNPRINTABLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]+/gu;

/**
 * What an app calls itself, unverified, as text safe to show in a line. It
 * may be empty; `appLabel` names such an app too.
 */
export function readAppName(value: Json | undefined): string {
  return text(value).replace(UNPRINTABLE, "").trim();
}

/** What to show for the name an app gave itself. */
export function appLabel(name: string): string {
  return name === "" ? t("connect.app.unnamed") : name;
}

/**
 * One typed call of a paired device, its reply checked by `read`; numbers arrive
 * as exact bigints. A refusal throws `RequestError` with the engine's code.
 */
export async function connectPost<T>(
  key: string,
  method:
    typeof RpcMethod.CONNECTED_APPS | typeof RpcMethod.CONNECTED_APP_CONSENT,
  body: Readonly<Record<string, Body>>,
  read: (value: Json) => T,
): Promise<T> {
  return read(await request(method, key, body, MAX_REPLY_BYTES, LIMIT_MS));
}

/** One app the owner connected to the bot. */
export interface Grant {
  readonly id: number;
  /** Empty if it gave none; see `appLabel`. */
  readonly clientName: string;
  readonly scopes: readonly string[];
  /** What was allowed when connecting; `scopes` never goes beyond it. */
  readonly allowedScopes: readonly string[];
  /** When the app last used the connection; null if it never did. */
  readonly lastUsedMs: number | null;
}

/** Something an app sent, was answered, or was sent by the owner. */
export interface Item {
  readonly id: number;
  readonly grantId: number;
  readonly kind: string;
  readonly text: string;
  readonly replyTo: number | null;
  readonly status: string;
  readonly createdMs: number;
}

/** A bot's connected apps and what they sent, as every change answers it. */
export interface ConnectState {
  /** The engine's one MCP address; null where it cannot be used safely. */
  readonly url: string | null;
  readonly grants: readonly Grant[];
  /** Newest first, only the most recent ones. */
  readonly items: readonly Item[];
}

/** One change of a bot's connected apps. */
export type ConnectChange =
  | { readonly op: "get" }
  | {
      readonly op: "permissions";
      readonly id: number;
      readonly scopes: readonly string[];
      /**
       * Only when the owner just turned `knowledge:read` on: without it the
       * engine refuses `scopes` that would, such as those of a page left
       * open while the permission was turned off.
       */
      readonly enable_knowledge?: boolean;
      /** The same for `questions:ask`, the full chat with the bot. */
      readonly enable_chat?: boolean;
    }
  | { readonly op: "disconnect" | "dismiss"; readonly id: number }
  | { readonly op: "reply"; readonly id: number; readonly text: string }
  | { readonly op: "send"; readonly grant_id: number; readonly text: string };

function nullable<T>(
  value: Json | undefined,
  read: (value: Json | undefined) => T,
): T | null {
  return value === null ? null : read(value);
}

/** A Unix millisecond time a `Date` can hold. */
function time(value: Json | undefined): number {
  if (typeof value !== "bigint" || value < 0n || value > MAX_TIME_MS) {
    throw invalid();
  }
  return Number(value);
}

/** A list of texts, such as permissions. */
export function texts(value: Json | undefined): string[] {
  return list(value ?? null).map(text);
}

function readState(value: Json): ConnectState {
  const fields = record(value);
  return {
    url: nullable(fields["url"], text),
    grants: list(fields["grants"] ?? null).map((entry) => {
      const grant = record(entry);
      return {
        id: id(grant["id"]),
        clientName: readAppName(grant["client_name"]),
        scopes: texts(grant["scopes"]),
        allowedScopes: texts(grant["allowed_scopes"]),
        lastUsedMs: nullable(grant["last_used_ms"], time),
      };
    }),
    items: list(fields["items"] ?? null).map((entry) => {
      const item = record(entry);
      return {
        id: id(item["id"]),
        grantId: id(item["grant_id"]),
        kind: text(item["kind"]),
        text: text(item["text"]),
        replyTo: nullable(item["reply_to"], id),
        status: text(item["status"]),
        createdMs: time(item["created_ms"]),
      };
    }),
  };
}

/** `ConnectedApps`: applies one change and answers the bot's new state. */
export async function changeConnect(
  key: string,
  botId: number,
  change: ConnectChange,
): Promise<ConnectState> {
  return connectPost(
    key,
    RpcMethod.CONNECTED_APPS,
    { ...change, bot_id: botId },
    readState,
  );
}
