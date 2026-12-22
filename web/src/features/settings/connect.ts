/**
 * Apps connected to a bot over the engine's own MCP server: the permissions
 * they may hold and the owner's JSON API for them (`/api/connect`, and
 * `/api/connect/consent` in the connect feature). Same request rules as the
 * rest of the app (connection/http.ts). Everything an app wrote (its name
 * and its messages) is untrusted text: it is shown as plain text and never
 * acted on.
 */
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

/** Everything an app may be allowed, in the order it is shown. */
export const scopes: readonly string[] = [
  "messages:write",
  "messages:read",
  "questions:ask",
  "information:write",
  "knowledge:read",
  "tasks:create",
  "tasks:read",
];

/** What each permission lets the app do, seen from the owner's side. */
export const scopeLabels: Readonly<Record<string, string>> = {
  "messages:write": "Send you messages and reply to yours",
  "messages:read": "Read the messages you send it",
  "questions:ask": "Ask the bot questions",
  "information:write": "Send information for you to review",
  "knowledge:read": "Search the notes you share",
  "tasks:create": "Request tasks for you to accept",
  "tasks:read": "Read the status and results of its tasks",
};

/** Limits the engine enforces; text sizes are in UTF-8 bytes. */
export const MAX_NAME_BYTES = 64;
export const MAX_DESCRIPTION_BYTES = 1024;
export const MAX_CAPABILITIES = 16;
export const MAX_CAPABILITY_BYTES = 64;
export const MAX_TITLE_BYTES = 128;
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

/** What an app calls itself, unverified, as text safe to show in a line. */
export function appName(value: Json | undefined): string {
  const name = text(value).replace(UNPRINTABLE, "").trim();
  return name === "" ? "Unnamed app" : name;
}

/**
 * One POST of a paired device, its reply checked by `read`; numbers arrive
 * as exact bigints. A refusal throws `RequestError` with the engine's code.
 */
export async function connectPost<T>(
  key: string,
  path: string,
  body: Readonly<Record<string, Body>>,
  read: (value: Json) => T,
): Promise<T> {
  return read(
    await request("POST", path, key, body, MAX_REPLY_BYTES, LIMIT_MS),
  );
}

/** What every connected app may read about the bot. */
export interface Profile {
  readonly name: string;
  readonly description: string;
  readonly capabilities: readonly string[];
}

/** One app the owner connected to the bot. */
export interface Grant {
  readonly id: number;
  readonly clientName: string;
  readonly scopes: readonly string[];
  /** What was allowed when connecting; `scopes` never goes beyond it. */
  readonly allowedScopes: readonly string[];
  /** When the app last used the connection; null if it never did. */
  readonly lastUsedMs: number | null;
}

/** A note connected apps may search. */
export interface Note {
  readonly id: number;
  readonly title: string;
  readonly body: string;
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

export interface ConnectState {
  /** The engine's one MCP address; null where it cannot be used safely. */
  readonly url: string | null;
  readonly profile: Profile;
  readonly grants: readonly Grant[];
  readonly notes: readonly Note[];
  /** Newest first, only the most recent ones. */
  readonly items: readonly Item[];
}

/** One change of a bot's connected apps. */
export type ConnectChange =
  | { readonly op: "get" }
  | ({ readonly op: "profile" } & Profile)
  | {
      readonly op: "permissions";
      readonly id: number;
      readonly scopes: readonly string[];
    }
  | {
      readonly op: "disconnect" | "unshare" | "dismiss";
      readonly id: number;
    }
  | { readonly op: "share"; readonly title: string; readonly body: string }
  | { readonly op: "reply"; readonly id: number; readonly text: string }
  | { readonly op: "send"; readonly grant_id: number; readonly text: string }
  | { readonly op: "publish"; readonly id: number; readonly title: string };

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

/** A list of texts, such as permissions or capabilities. */
export function texts(value: Json | undefined): string[] {
  return list(value ?? null).map(text);
}

function readState(value: Json): ConnectState {
  const fields = record(value);
  const profile = record(fields["profile"] ?? null);
  return {
    url: nullable(fields["url"], text),
    profile: {
      name: text(profile["name"]),
      description: text(profile["description"]),
      capabilities: texts(profile["capabilities"]),
    },
    grants: list(fields["grants"] ?? null).map((entry) => {
      const grant = record(entry);
      return {
        id: id(grant["id"]),
        clientName: appName(grant["client_name"]),
        scopes: texts(grant["scopes"]),
        allowedScopes: texts(grant["allowed_scopes"]),
        lastUsedMs: nullable(grant["last_used_ms"], time),
      };
    }),
    notes: list(fields["notes"] ?? null).map((entry) => {
      const note = record(entry);
      return {
        id: id(note["id"]),
        title: text(note["title"]),
        body: text(note["body"]),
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

/** `POST /api/connect`: applies one change and answers the bot's new state. */
export async function changeConnect(
  key: string,
  botId: number,
  change: ConnectChange,
): Promise<ConnectState> {
  return connectPost(
    key,
    "/api/connect",
    { ...change, bot_id: botId },
    readState,
  );
}
