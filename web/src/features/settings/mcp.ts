/**
 * MCP server routes of the engine's JSON API (`/api/mcp`): the registered
 * servers, whether the engine or a paired node calls each one, and which
 * bots may use them. Same request rules as the rest of the app
 * (connection/http.ts). An endpoint URL is never a secret: it carries no
 * user, query, or fragment. Neither is a command a node runs instead, which
 * every paired device can read. A server the engine calls may also be signed in
 * to with OAuth (`/api/mcp/oauth`); the engine keeps those tokens itself and
 * no reply ever carries one.
 */
import {
  RequestError,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";
import { cancelNativeMcp, startNativeMcp } from "./nativeMcp";

export { RequestError };

/** The most servers the engine registers. */
export const MAX_SERVERS = 32;
/** The longest name, in UTF-8 bytes, once trimmed. */
export const MAX_NAME_BYTES = 64;
/** The longest endpoint URL, in UTF-8 bytes. */
export const MAX_URL_BYTES = 1024;
/** The most bots one server may be given to by name. */
export const MAX_BOTS = 128;
/** The longest sign-in or callback URL accepted from the engine. */
const MAX_LINK_BYTES = 8192;
/** The longest command with its arguments, in UTF-8 bytes as JSON. */
const MAX_COMMAND_BYTES = 2048;
/** The most arguments of a command. */
const MAX_ARGS = 64;
/** A program that the node looks up in its own fixed folders. */
const PROGRAM_NAME = /^[a-zA-Z0-9_][a-zA-Z0-9_.+-]*$/u;
/** The start of a program's full path: POSIX, or a Windows drive. */
const PROGRAM_PATH = /^(?:\/|[a-zA-Z]:[\\/])/u;
/** Control characters, and those that hide or reorder text around them. */
const HIDDEN =
  /[\p{Cc}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\uFFF9-\uFFFB]/u;

/** A server ID: 32 random lowercase hex digits, never reused. */
const SERVER_ID = /^[0-9a-f]{32}$/u;

const encoder = new TextEncoder();

/**
 * Who may use a server: `null` for every bot, including bots created later;
 * otherwise exactly these bots (none when empty).
 */
export type Access = readonly number[] | null;

/** A program that a node starts, without a shell, to reach a server. */
export interface StdioCommand {
  /** A program's name or its full path on the node. */
  readonly command: string;
  /** Passed to it exactly as they are. */
  readonly args: readonly string[];
}

/** An endpoint, or what a node runs. */
export type Target = string | StdioCommand;

interface Registration {
  readonly id: string;
  readonly name: string;
  /** The paired node that calls it; absent when the engine does. */
  readonly nodeId?: number;
  readonly botIds: Access;
}

interface UrlServer extends Registration {
  /** Its endpoint; on a node also `stdio://<alias>`. */
  readonly url: string;
  readonly stdio?: undefined;
}

interface CommandServer extends Registration {
  readonly nodeId: number;
  readonly url?: undefined;
  /** What its node runs, as entered in the app. */
  readonly stdio: StdioCommand;
}

/**
 * One registered MCP server, reached at a URL or by a command; only its ID
 * never changes. Its optional sign-in (`/api/mcp/oauth`) is separate from the
 * registration and ends when its target or caller changes.
 */
export type McpServer = UrlServer | CommandServer;

/** What a registered server is reached at. */
export function targetOf(server: McpServer): Target {
  if (server.stdio === undefined) return server.url;
  return server.stdio;
}

/**
 * Whether `server` is reached at exactly `target`, called by `nodeId` or, when
 * undefined, by the engine.
 */
export function isAt(
  server: McpServer,
  target: Target,
  nodeId: number | undefined,
): boolean {
  if (server.nodeId !== nodeId) return false;
  const stored = targetOf(server);
  if (typeof stored === "string" || typeof target === "string") {
    return stored === target;
  }
  return (
    stored.command === target.command &&
    stored.args.length === target.args.length &&
    stored.args.every((arg, index) => arg === target.args[index])
  );
}

function bytes(value: string): number {
  return encoder.encode(value).length;
}

function server(value: Json): McpServer {
  const fields = record(value);
  const serverId = text(fields["id"]);
  const name = text(fields["name"]);
  if (!SERVER_ID.test(serverId) || nameProblem(name) !== null) {
    throw invalid();
  }
  const raw = fields["bot_ids"];
  let botIds: Access = null;
  if (raw !== null) {
    const ids = list(raw ?? false).map((entry) => id(entry));
    if (ids.length > MAX_BOTS) {
      throw invalid();
    }
    botIds = ids;
  }
  const rawNode = fields["node_id"];
  const nodeId = rawNode === undefined ? undefined : id(rawNode);
  const base = { id: serverId, name, botIds };
  const stdio = fields["stdio"];
  if (stdio !== undefined) {
    if (nodeId === undefined || fields["url"] !== undefined) {
      throw invalid();
    }
    return { ...base, nodeId, stdio: stdioCommand(stdio) };
  }
  const url = text(fields["url"]);
  if (bytes(url) > MAX_URL_BYTES) {
    throw invalid();
  }
  return { ...base, url, ...(nodeId === undefined ? {} : { nodeId }) };
}

function stdioCommand(value: Json): StdioCommand {
  const fields = record(value);
  const command = text(fields["command"]);
  const raw = fields["args"];
  const args = raw === undefined ? [] : list(raw, MAX_ARGS).map(text);
  if (commandProblem(command) !== null || argsProblem(command, args) !== null) {
    throw invalid();
  }
  return { command, args };
}

function servers(value: Json): McpServer[] {
  const found = list(record(value)["servers"] ?? false).map(server);
  if (found.length > MAX_SERVERS) {
    throw invalid();
  }
  return found;
}

/** Why a (trimmed) name cannot be registered, or null when it can. */
export function nameProblem(name: string): string | null {
  if (name === "") {
    return "Enter a name.";
  }
  if (bytes(name) > MAX_NAME_BYTES) {
    return "Use a shorter name, up to 64 bytes.";
  }
  return null;
}

/**
 * Why an endpoint URL cannot be registered, or null when its shape can.
 * The engine still decides whether the address is allowed.
 */
export function urlProblem(url: string): string | null {
  if (url === "") {
    return "Enter the server's endpoint URL.";
  }
  if (bytes(url) > MAX_URL_BYTES) {
    return "Use a shorter URL, up to 1024 bytes.";
  }
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return "Enter a full URL, such as https://mcp.example.com/mcp.";
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return "Use an https:// URL.";
  }
  if (parsed.username !== "" || parsed.password !== "") {
    return "Leave out any user name or password; the URL must not hold secrets.";
  }
  if (parsed.search !== "" || url.includes("?")) {
    return "Leave out the query (?…); the URL must not hold secrets.";
  }
  if (parsed.hash !== "" || url.includes("#")) {
    return "Leave out the fragment (#…).";
  }
  return null;
}

/**
 * Why an endpoint URL cannot be registered for a node, or null when its
 * shape can. The node still decides whether it calls the address.
 */
export function nodeUrlProblem(url: string): string | null {
  if (/\s/u.test(url)) {
    return "Leave out spaces.";
  }
  if (/^[a-z][a-z0-9+.-]*:/iu.test(url) && !/^https?:\/\//iu.test(url)) {
    return "Start the URL with http:// or https://.";
  }
  return urlProblem(url);
}

/**
 * Why a (trimmed) program cannot be registered, or null when its shape can.
 * Whether the node has it shows only when a bot uses the server.
 */
export function commandProblem(command: string): string | null {
  if (command === "") {
    return "Enter the program to run.";
  }
  if (HIDDEN.test(command)) {
    return "Leave out line breaks, tabs, and hidden characters.";
  }
  if (PROGRAM_PATH.test(command)) {
    return command.trim() === command ? null : "Leave out spaces at the end.";
  }
  if (PROGRAM_NAME.test(command)) {
    return null;
  }
  if (/^[^\s\\/]+\s/u.test(command)) {
    return "Enter only the program here, and its arguments below.";
  }
  return "Use a program name such as npx, or a full path such as /opt/homebrew/bin/node.";
}

/**
 * Why arguments cannot be registered with their program, or null when their
 * shape can. The engine also refuses what looks like a secret.
 */
export function argsProblem(
  command: string,
  args: readonly string[],
): string | null {
  if (args.length > MAX_ARGS) {
    return `Use at most ${String(MAX_ARGS)} arguments.`;
  }
  if (args.some((arg) => HIDDEN.test(arg))) {
    return "Leave out tabs and hidden characters.";
  }
  if (bytes(JSON.stringify({ command, args })) > MAX_COMMAND_BYTES) {
    return "Use a shorter command, up to 2048 bytes with its arguments.";
  }
  return null;
}

/** The arguments typed one per line, exactly; empty lines are none. */
export function splitArgs(lines: string): string[] {
  return lines.split("\n").filter((line) => line !== "");
}

/**
 * A command on one line, only to be read: a part that is empty or has
 * spaces or quotes is quoted, so that it is plain where each one ends.
 */
export function commandText({ command, args }: StdioCommand): string {
  return [command, ...args]
    .map((part) => (/^[^\s"']+$/u.test(part) ? part : JSON.stringify(part)))
    .join(" ");
}

/** `GET /api/mcp`: every registered server, in registration order. */
export async function getServers(key: string): Promise<McpServer[]> {
  return servers(await request("GET", "/api/mcp", key));
}

/** How a request says what a server is reached at, and who calls it. */
function connection(target: Target, nodeId: number | undefined) {
  return {
    ...(typeof target === "string"
      ? { url: target }
      : { stdio: { command: target.command, args: target.args } }),
    ...(nodeId === undefined ? {} : { node_id: nodeId }),
  };
}

/**
 * Registers a server at a URL that the engine calls, or the paired node
 * `nodeId`, or one that this node runs with a command; answers the updated
 * list. Nothing runs yet.
 */
export async function addServer(
  key: string,
  name: string,
  target: Target,
  botIds: Access,
  nodeId?: number,
): Promise<McpServer[]> {
  return servers(
    await request("POST", "/api/mcp", key, {
      op: "add",
      name,
      ...connection(target, nodeId),
      bot_ids: botIds,
    }),
  );
}

/** Replaces which bots may use a server; answers the updated list. */
export async function assignServer(
  key: string,
  serverId: string,
  botIds: Access,
): Promise<McpServer[]> {
  return servers(
    await request("POST", "/api/mcp", key, {
      op: "assign",
      id: serverId,
      bot_ids: botIds,
    }),
  );
}

/**
 * Replaces the name, target, and caller of `server`; its bots stay. Answers
 * the updated list. The engine ends its sign-in when the target or caller is
 * another one, and so does the app.
 */
export async function updateServer(
  key: string,
  server: McpServer,
  name: string,
  target: Target,
  nodeId: number | undefined,
): Promise<McpServer[]> {
  const updated = servers(
    await request("POST", "/api/mcp", key, {
      op: "update",
      id: server.id,
      name,
      ...connection(target, nodeId),
    }),
  );
  if (!isAt(server, target, nodeId)) await cancelNativeMcp(server.id);
  return updated;
}

/** Removes a server for good; answers the updated list. */
export async function removeServer(
  key: string,
  serverId: string,
): Promise<McpServer[]> {
  const left = servers(
    await request("POST", "/api/mcp", key, { op: "remove", id: serverId }),
  );
  await cancelNativeMcp(serverId);
  return left;
}

/**
 * The engine's stored sign-in for a server: none (it is called without
 * signing in), a working one, or one the provider refused or let expire.
 */
export type SignIn = "none" | "connected" | "reconnect";

/**
 * How this device's latest sign-in for a server ended, while the engine
 * still remembers it; `null` while one runs or when none ended lately.
 */
export type Outcome = "connected" | "failed" | null;

/** One registered server's sign-in, as this device sees it. */
export interface OauthServer {
  readonly status: SignIn;
  /** A sign-in started on this device is waiting for the provider. */
  readonly pending: boolean;
  readonly outcome: Outcome;
}

/** `GET /api/mcp/oauth`: whether servers can be signed in to, and how. */
export interface OauthState {
  /** The engine has the key it encrypts sign-ins with. */
  readonly enabled: boolean;
  /**
   * Where the provider sends the browser back, or `null` when the app is
   * not opened on a secure origin (https, or http on loopback).
   */
  readonly redirectUri: string | null;
  /** By server ID; every registered server is listed. */
  readonly servers: ReadonlyMap<string, OauthServer>;
}

/** A started sign-in: the provider's page and its host, for the link. */
export interface SignInLink {
  readonly url: string;
  readonly host: string;
}

function signIn(value: Json | undefined): SignIn {
  if (value === "none" || value === "connected" || value === "reconnect") {
    return value;
  }
  throw invalid();
}

function outcome(value: Json | undefined): Outcome {
  if (value === null || value === "connected" || value === "failed") {
    return value;
  }
  throw invalid();
}

/** An absolute web URL without user information, or a refusal. */
export function webUrl(value: Json | undefined): URL {
  const raw = text(value);
  if (bytes(raw) > MAX_LINK_BYTES) {
    throw invalid();
  }
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    throw invalid();
  }
  if (
    (parsed.protocol !== "https:" && parsed.protocol !== "http:") ||
    parsed.username !== "" ||
    parsed.password !== ""
  ) {
    throw invalid();
  }
  return parsed;
}

function oauthState(value: Json): OauthState {
  const fields = record(value);
  const redirect = fields["redirect_uri"];
  const found = new Map<string, OauthServer>();
  for (const entry of list(fields["servers"] ?? false)) {
    const item = record(entry);
    const serverId = text(item["id"]);
    if (!SERVER_ID.test(serverId) || found.has(serverId)) {
      throw invalid();
    }
    found.set(serverId, {
      status: signIn(item["status"]),
      pending: flag(item["pending"]),
      outcome: outcome(item["outcome"]),
    });
  }
  if (found.size > MAX_SERVERS) {
    throw invalid();
  }
  return {
    enabled: flag(fields["enabled"]),
    redirectUri: redirect === null ? null : webUrl(redirect).href,
    servers: found,
  };
}

function done(value: Json): void {
  if (record(value)["ok"] !== true) {
    throw invalid();
  }
}

/** `GET /api/mcp/oauth`: every registered server's sign-in. */
export async function getSignIns(key: string): Promise<OauthState> {
  return oauthState(await request("GET", "/api/mcp/oauth", key));
}

/**
 * Starts signing in to a server; a sign-in already running for it ends.
 * The engine sets this browser's one-time sign-in cookie with the answer
 * (a same-origin request, so the browser keeps it), and the provider's page
 * must open in this same browser. Empty `clientId` lets the engine register
 * itself with the provider; empty `scope` asks for the provider's default.
 */
export async function startSignIn(
  key: string,
  serverId: string,
  clientId: string,
  scope: string,
): Promise<SignInLink> {
  const body: Record<string, string> = { op: "start", id: serverId };
  if (clientId !== "") body["client_id"] = clientId;
  if (scope !== "") body["scope"] = scope;
  const url = webUrl(
    record(await request("POST", "/api/mcp/oauth", key, body))["url"],
  );
  return { url: url.href, host: url.host };
}

/**
 * `startSignIn` in an app that can sign in itself (`nativeMcp`): the app opens
 * the provider's page in the system's browser, so there is no link. A sign-in
 * whose page did not open ends again.
 */
export async function startAppSignIn(
  key: string,
  serverId: string,
  clientId: string,
  scope: string,
): Promise<void> {
  try {
    await startNativeMcp({
      id: serverId,
      ...(clientId === "" ? {} : { client_id: clientId }),
      ...(scope === "" ? {} : { scope }),
    });
  } catch (error) {
    if (error instanceof RequestError && error.code === "open_failed") {
      await cancelSignIn(key, serverId).catch(() => undefined);
    }
    throw error;
  }
}

/**
 * Ends the sign-in this device started for a server, if one runs. The app
 * stops waiting for the provider's answer even if the engine cannot be told.
 */
export async function cancelSignIn(
  key: string,
  serverId: string,
): Promise<void> {
  const [answer] = await Promise.all([
    request("POST", "/api/mcp/oauth", key, { op: "cancel", id: serverId }),
    cancelNativeMcp(serverId),
  ]);
  done(answer);
}

/** Forgets a server's sign-in: bots call it without signing in again. */
export async function disconnectSignIn(
  key: string,
  serverId: string,
): Promise<void> {
  done(
    await request("POST", "/api/mcp/oauth", key, {
      op: "disconnect",
      id: serverId,
    }),
  );
  await cancelNativeMcp(serverId);
}

/**
 * Why an optional client ID cannot be sent, or null when it can: printable
 * ASCII only (RFC 6749 appendix A.1).
 */
export function clientIdProblem(clientId: string): string | null {
  return /^[\x20-\x7e]*$/u.test(clientId)
    ? null
    : "Use only printable ASCII characters.";
}

/**
 * The scopes to ask for, one space between them, or null when one is not
 * an OAuth scope token (RFC 6749 section 3.3).
 */
export function scopeText(scope: string): string | null {
  const tokens = scope.split(/\s+/u).filter((token) => token !== "");
  return tokens.every((token) => /^[\x21\x23-\x5b\x5d-\x7e]+$/u.test(token))
    ? tokens.join(" ")
    : null;
}
