/**
 * Same-origin JSON API of the engine (ADR 0016 item 5, ADR 0017, ADR 0007).
 * Requests use path-only URLs; the device key travels only in the
 * `Authorization` header, never in a URL.
 */
import type { Bot, Device, NodeInfo } from "./types";

import { isKey } from "./protocol";

/** Largest response body read. */
const MAX_BODY_BYTES = 1024 * 1024;
/** Largest list accepted from the engine. */
const MAX_ITEMS = 10_000;
/** Highest node scope bit set: shell, files, screen. */
const ALL_SCOPES = 7;

/** A refused or failed request; `code` is the engine's error code. */
export class RequestError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string) {
    super(code);
    this.name = "RequestError";
    this.status = status;
    this.code = code;
  }
}

export interface Paired {
  id: number;
  key: string;
}

/** A parsed JSON reply; every number is an exact bigint. */
export type Json =
  bigint | string | boolean | null | Json[] | { [key: string]: Json };

/** A JSON request value; a bigint is written as a bare JSON number. */
export type Body =
  | bigint
  | number
  | string
  | boolean
  | null
  | readonly Body[]
  | { readonly [key: string]: Body };

/**
 * Parses JSON with every number as an exact bigint. Uses the number's
 * source text where the browser exposes it; otherwise refuses numbers that
 * a double cannot hold exactly.
 */
function parse(raw: string): Json {
  return JSON.parse(
    raw,
    (_key: string, value: unknown, context?: { source?: string }) => {
      if (typeof value !== "number") {
        return value;
      }
      const source = context?.source;
      if (source !== undefined) {
        if (!/^-?(?:0|[1-9]\d*)$/.test(source)) {
          throw new RequestError(0, "invalid");
        }
        return BigInt(source);
      }
      if (!Number.isSafeInteger(value)) {
        throw new RequestError(0, "invalid");
      }
      return BigInt(value);
    },
  ) as Json;
}

/**
 * Serializes a request body. Unlike `JSON.stringify`, bigints become exact
 * JSON numbers; non-finite numbers are refused.
 */
function serialize(value: Body): string {
  switch (typeof value) {
    case "bigint":
      return value.toString();
    case "number":
      if (!Number.isFinite(value)) {
        throw invalid();
      }
      return JSON.stringify(value);
    case "string":
    case "boolean":
      return JSON.stringify(value);
    default:
      if (value === null) {
        return "null";
      }
      if (Array.isArray(value)) {
        return `[${(value as readonly Body[]).map(serialize).join(",")}]`;
      }
      return `{${Object.entries(value)
        .map(([key, item]) => `${JSON.stringify(key)}:${serialize(item)}`)
        .join(",")}}`;
  }
}

export function invalid(): RequestError {
  return new RequestError(0, "invalid");
}

export function record(value: Json): Record<string, Json> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw invalid();
  }
  return value;
}

export function list(value: Json): Json[] {
  if (!Array.isArray(value) || value.length > MAX_ITEMS) {
    throw invalid();
  }
  return value;
}

export function id(value: Json | undefined): number {
  if (typeof value !== "bigint" || value <= 0n) {
    throw invalid();
  }
  const number = Number(value);
  if (!Number.isSafeInteger(number)) {
    throw invalid();
  }
  return number;
}

export function text(value: Json | undefined): string {
  if (typeof value !== "string") {
    throw invalid();
  }
  return value;
}

export function flag(value: Json | undefined): boolean {
  if (typeof value !== "boolean") {
    throw invalid();
  }
  return value;
}

function bot(value: Json): Bot {
  const fields = record(value);
  const sessionId = fields["session_id"];
  if (typeof sessionId !== "bigint" || sessionId <= 0n) {
    throw invalid();
  }
  return { id: id(fields["id"]), name: text(fields["name"]), sessionId };
}

function node(value: Json): NodeInfo {
  const fields = record(value);
  const scopes = fields["scopes"];
  if (typeof scopes !== "bigint" || scopes < 0n || scopes > ALL_SCOPES) {
    throw invalid();
  }
  return {
    id: id(fields["id"]),
    scopes: Number(scopes),
    online: flag(fields["online"]),
  };
}

function device(value: Json): Device {
  const fields = record(value);
  return {
    id: id(fields["id"]),
    kind: text(fields["kind"]),
    revoked: flag(fields["revoked"]),
  };
}

/**
 * One same-origin JSON request: the key, if any, only in the
 * `Authorization` header, no caching or redirects, a bounded reply parsed
 * with exact numbers. A refusal throws `RequestError` with the engine's code.
 */
export async function request(
  method: "GET" | "POST",
  path: string,
  key: string | null,
  body?: Readonly<Record<string, Body>>,
): Promise<Json> {
  const headers = new Headers({ Accept: "application/json" });
  if (key !== null) {
    headers.set("Authorization", `Bearer ${key}`);
  }
  if (body !== undefined) {
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? null : serialize(body),
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
  });
  const length = Number(response.headers.get("Content-Length") ?? "0");
  if (length > MAX_BODY_BYTES) {
    throw new RequestError(response.status, "invalid");
  }
  const raw = await response.text();
  if (raw.length > MAX_BODY_BYTES) {
    throw new RequestError(response.status, "invalid");
  }
  if (!response.ok) {
    throw new RequestError(response.status, errorCode(raw));
  }
  return parse(raw);
}

function errorCode(raw: string): string {
  try {
    const code = record(parse(raw))["error"];
    return typeof code === "string" && /^[a-z][a-z0-9_]{0,63}$/.test(code)
      ? code
      : "unavailable";
  } catch {
    return "unavailable";
  }
}

/**
 * `POST /api/pair`: redeems a device pairing token. The engine refuses a
 * token of another kind like an invalid one, without spending it; a reply
 * for any other kind breaks the contract and is refused.
 */
export async function redeem(token: string): Promise<Paired> {
  const fields = record(
    await request("POST", "/api/pair", null, { token, kind: "device" }),
  );
  const key = text(fields["key"]);
  if (!isKey(key) || text(fields["kind"]) !== "device") {
    throw invalid();
  }
  return { id: id(fields["id"]), key };
}

export async function listBots(key: string): Promise<Bot[]> {
  return list(await request("GET", "/api/bots", key)).map(bot);
}

export async function createBot(key: string, name: string): Promise<void> {
  await request("POST", "/api/bots", key, { name });
}

export async function listNodes(key: string): Promise<NodeInfo[]> {
  return list(await request("GET", "/api/nodes", key)).map(node);
}

export async function grantNode(
  key: string,
  nodeId: number,
  scopes: number,
): Promise<NodeInfo> {
  return node(
    await request("POST", `/api/nodes/${String(nodeId)}/scopes`, key, {
      scopes,
    }),
  );
}

export async function listDevices(key: string): Promise<Device[]> {
  return list(await request("GET", "/api/devices", key)).map(device);
}

export async function revokeDevice(key: string, id: number): Promise<Device> {
  return device(
    await request("POST", `/api/devices/${String(id)}/revoke`, key, {}),
  );
}
