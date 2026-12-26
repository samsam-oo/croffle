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
  /** Which page of an MCP server's tools, from 1. */
  readonly page?: number;
  /** A later page of the tools whose number is not known. */
  readonly continued?: boolean;
}

/** The labels the engine writes more after, and whatever follows them. */
const DETAILED =
  /^(\/mcp (?:list|tools|call)|\/memory (?:read|edit|link)|\/doc context|\/browser(?:@[1-9][0-9]*)? [a-z_]+) ([\s\S]*)$/u;

/** What each label may carry, the browser's without its node. */
const FIELDS: Readonly<Record<string, readonly (keyof ToolDetail)[]>> = {
  "/mcp tools": ["service", "page", "continued"],
  "/mcp call": ["service", "tool"],
  "/memory read": ["scope"],
  "/memory edit": ["scope"],
  "/memory link": ["scope"],
  "/doc context": ["scope"],
  "/browser open": ["host"],
  "/browser new_tab": ["host"],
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
    case "page":
      return Number.isSafeInteger(value) && Number(value) >= 1;
    case "continued":
      return value === true;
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
  // Written back the same, it is compact and names no field twice.
  if (
    typeof value !== "object" ||
    value === null ||
    Array.isArray(value) ||
    JSON.stringify(value) !== json
  ) {
    return null;
  }
  const entries = Object.entries(value);
  return entries.length > 0 &&
    entries.every(([field, given]) =>
      fields.some((known) => known === field && isValid(action, known, given)),
    ) &&
    !(Object.hasOwn(value, "page") && Object.hasOwn(value, "continued"))
    ? value
    : null;
}

/**
 * Splits an `ai_tool` text into its action and the detail the engine may add,
 * as in `/mcp call {"service":"Gmail"}`. Whatever else follows such a label is
 * dropped, so it can never show; any other text is the action as it is.
 */
export function parseToolLabel(text: string): {
  readonly action: string;
  readonly detail: ToolDetail | null;
} {
  const [, action, json] = DETAILED.exec(text) ?? [];
  if (action === undefined || json === undefined) {
    return { action: text, detail: null };
  }
  const fields = FIELDS[action.replace(/@[0-9]+/u, "")];
  return {
    action,
    detail: fields === undefined ? null : parseDetail(action, json, fields),
  };
}
