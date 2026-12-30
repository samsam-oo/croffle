import type { Json } from "../connection/http";
import { isManageOp, manageText, type ManageRequest } from "./manage";
import { byteLength, reveal } from "./text";

/** What the engine says a tool call acted on, checked and safe to show. */
export interface ToolDetail {
  /** The MCP server's name, or the connected app's. */
  readonly service?: string;
  /** The MCP tool called. */
  readonly tool?: string;
  /** Which memory: `soul`, `user`, `memory`, `thread`, or all as `context`. */
  readonly scope?: string;
  /** The site a browser opened. */
  readonly host?: string;
  /** A public web search and the sites reported by the provider. */
  readonly query?: string;
  readonly sources?: readonly string[];
  /** Which page of an MCP server's tools, from 1. */
  readonly page?: number;
  /** A later page of the tools whose number is not known. */
  readonly continued?: boolean;
  /** What the AI says a shell command is for: its own words, untrusted. */
  readonly purpose?: string;
  /** Programs of a shell command, by the engine's own names for them. */
  readonly programs?: readonly string[];
  /** The command runs more than `programs` names. */
  readonly more?: boolean;
  /** What changed croffle itself without an approval; `changeText` words it. */
  readonly change?: ManageRequest;
  /** All the engine keeps of that change, as JSON to read. */
  readonly request?: string;
}

/** The labels the engine writes more after, and whatever follows them. */
const DETAILED =
  /^(\/mcp (?:list|tools|call|query)|\/memory (?:read|edit|link)|\/doc context|\/browser(?:@[1-9][0-9]*)? [a-z_]+|\/web (?:search|read)|\/shell (?:tests|build|lint|status|diff|search|list|command)) ([\s\S]*)$/u;

const MANAGED = /^\/manage ([a-z_]+) (\{[\s\S]*\})$/u;

/** The change a `/manage` label tells, or null when it is not one. */
function parseManaged(op: string, json: string): ToolDetail | null {
  let body: Readonly<Record<string, Json>>;
  try {
    body = JSON.parse(json) as typeof body;
  } catch {
    return null;
  }
  if (!isManageOp(op)) {
    return null;
  }
  return { change: { op, body }, request: JSON.stringify(body, null, 2) };
}

/** What a change of croffle itself did, and to what. */
export function changeText(change: ManageRequest): string {
  const { label } = manageText(change.op, change);
  const { body = {} } = change;
  const name = [body["name"], body["label"], body["title"]].find(
    (text) => typeof text === "string" && text !== "",
  );
  return typeof name === "string" ? `${label} · ${name}` : label;
}

/**
 * What each label may carry: the browser's without its node, and one for all
 * kinds of shell command.
 */
const FIELDS: Readonly<Record<string, readonly (keyof ToolDetail)[]>> = {
  "/mcp tools": ["service", "page", "continued"],
  "/mcp call": ["service", "tool"],
  "/mcp query": ["service"],
  "/memory read": ["scope"],
  "/memory edit": ["scope"],
  "/memory link": ["scope"],
  "/doc context": ["scope"],
  "/browser open": ["host"],
  "/browser new_tab": ["host"],
  "/web search": ["query", "sources"],
  "/web read": ["sources"],
  "/shell": ["purpose", "programs", "more"],
};

const MAX_SERVICE_BYTES = 64;
const TOOL = /^[A-Za-z0-9_.-]{1,128}$/u;
const SCOPE = /^(?:soul|user|memory|thread)$/u;

/** A DNS name in canonical form, so without a port; never an IP address. */
const HOST =
  /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z](?:[a-z0-9-]{0,61}[a-z0-9])$/u;

/** Breaks a line, or looks like an email address or a URL. */
const NOT_A_NAME = /[\t\n\p{Zl}\p{Zp}]|\S@\S|:\/\//u;

function isService(value: string): boolean {
  return (
    value !== "" &&
    value === value.trim() &&
    byteLength(value) <= MAX_SERVICE_BYTES &&
    !NOT_A_NAME.test(value) &&
    !reveal(value).some((segment) => segment.hidden)
  );
}

/** Web labels contain neither addresses in the query nor private site names. */
const HIDDEN =
  /[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}]/u;
const ADDRESS = /[@/\\:]|\S\.\S|localhost/iu;
const SENSITIVE =
  /password|passwd|secret|token|api[ _-]?key|private[ _-]?key|credential|authorization|bearer|-----begin|[a-f0-9]{64}/iu;
const SOURCE = /^(?:www\.)?[a-z0-9-]{1,19}\.[a-z]{2,63}$/u;
const RESERVED =
  /\.(?:alt|arpa|corp|example|home|internal|intranet|invalid|lan|local|localdomain|localhost|onion|test)$/u;

/** Whether a part of it looks like a key: long, of mixed case and digits. */
function hasOpaqueRun(value: string): boolean {
  return value
    .split(/[^a-z0-9_+=]/iu)
    .some(
      (word) =>
        word.length >= 24 &&
        /[A-Z]/u.test(word) &&
        /[a-z]/u.test(word) &&
        /[0-9]/u.test(word),
    );
}

function isQuery(value: string): boolean {
  return (
    value !== "" &&
    value === value.trim() &&
    byteLength(value) <= 200 &&
    !HIDDEN.test(value) &&
    !ADDRESS.test(value) &&
    !SENSITIVE.test(value) &&
    !hasOpaqueRun(value)
  );
}

const MAX_PURPOSE_BYTES = 240;
const DIGEST = /[a-f0-9]{64}/iu;

function isPurpose(value: string): boolean {
  return (
    value !== "" &&
    value === value.trim() &&
    byteLength(value) <= MAX_PURPOSE_BYTES &&
    !HIDDEN.test(value) &&
    !NOT_A_NAME.test(value) &&
    !DIGEST.test(value) &&
    !hasOpaqueRun(value)
  );
}

const MAX_PROGRAMS = 4;

/** A program and up to two subcommands, as in `docker compose up`. */
const PROGRAM =
  /^(?=.{1,40}$)[a-z0-9][a-z0-9+._-]*(?: [a-z][a-z0-9_-]*){0,2}$/u;

function isSource(value: unknown): boolean {
  return (
    typeof value === "string" &&
    SOURCE.test(value) &&
    HOST.test(value) &&
    !RESERVED.test(value) &&
    !SENSITIVE.test(value) &&
    !/(?:\D*\d){4}/u.test(value)
  );
}

function isValid(
  action: string,
  field: keyof ToolDetail,
  value: unknown,
): boolean {
  switch (field) {
    case "service":
      return typeof value === "string" && isService(value);
    case "tool":
      return typeof value === "string" && TOOL.test(value);
    case "scope":
      return action === "/doc context"
        ? value === "context"
        : typeof value === "string" && SCOPE.test(value);
    case "host":
      return typeof value === "string" && HOST.test(value);
    case "query":
      return typeof value === "string" && isQuery(value);
    case "sources":
      return (
        Array.isArray(value) &&
        value.length > 0 &&
        value.length <= 5 &&
        value.every((host, i) => isSource(host) && value.indexOf(host) === i)
      );
    case "page":
      return Number.isSafeInteger(value) && Number(value) >= 1;
    case "purpose":
      return typeof value === "string" && isPurpose(value);
    case "programs":
      return (
        Array.isArray(value) &&
        value.length > 0 &&
        value.length <= MAX_PROGRAMS &&
        value.every(
          (name, i) =>
            typeof name === "string" &&
            PROGRAM.test(name) &&
            value.indexOf(name) === i,
        )
      );
    case "continued":
    case "more":
      return value === true;
    // Never in a label: `parseManaged` makes these.
    case "change":
    case "request":
      return false;
  }
}

/**
 * The detail of `action` written as `json` with only `fields`, or null when
 * any of it is not what the engine writes: a part of it is then not worth
 * trusting either.
 */
function parseDetail(
  action: string,
  json: string,
  fields: readonly (keyof ToolDetail)[],
): ToolDetail | null {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return null;
  }
  const entries = Object.entries(value);
  return entries.length > 0 &&
    entries.every(([field, given]) =>
      fields.some((known) => known === field && isValid(action, known, given)),
    ) &&
    !(Object.hasOwn(value, "page") && Object.hasOwn(value, "continued")) &&
    (!Object.hasOwn(value, "more") || Object.hasOwn(value, "programs")) &&
    // Only serialize checked fields: compact, with no field named twice.
    JSON.stringify(value) === json
    ? value
    : null;
}

/**
 * Splits an `ai_tool` text into its action and the detail the engine may add,
 * as in `/mcp call {"service":"Gmail"}`. Whatever else follows such a label is
 * dropped, so it can never show; any other text is the action as it is. A
 * shell label the engine did not write tells nothing sure of its kind either,
 * so it is then only some command.
 */
export function parseToolLabel(text: string): {
  readonly action: string;
  readonly detail: ToolDetail | null;
} {
  const [, op, request] = MANAGED.exec(text) ?? [];
  if (op !== undefined && request !== undefined) {
    return { action: `/manage ${op}`, detail: parseManaged(op, request) };
  }
  const [, action, json] = DETAILED.exec(text) ?? [];
  if (action === undefined || json === undefined) {
    return { action: text, detail: null };
  }
  const shell = action.startsWith("/shell ");
  const fields = FIELDS[shell ? "/shell" : action.replace(/@[0-9]+/u, "")];
  const detail =
    fields === undefined ? null : parseDetail(action, json, fields);
  return {
    action: shell && detail === null ? "/shell command" : action,
    detail,
  };
}
