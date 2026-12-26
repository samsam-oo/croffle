/**
 * Integration routes of the engine's JSON API (`/api/integrations`,
 * ADR 0070): provider profiles, the app accounts connected through them, and
 * which bots may use each one. Same request rules as the rest of the app
 * (connection/http.ts). A profile's API key only ever travels to the engine;
 * no reply carries one, and nothing here is kept in the browser.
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
import { MAX_BOTS, nameProblem, type Access } from "./mcp";

export { RequestError, nameProblem };
export type { Access };

/** The most provider profiles the engine stores. */
export const MAX_PROFILES = 16;
/** The most connected accounts the engine stores, over every profile. */
export const MAX_ACCOUNTS = 64;
/** The most existing accounts the engine answers at once. */
const MAX_EXISTING = 50;

/** Where a Composio project's API keys are, for the selected project. */
export const COMPOSIO_KEYS_URL =
  "https://dashboard.composio.dev/~/project/settings/api-keys";
/** Where Composio explains how to get a user API key. */
export const COMPOSIO_USER_KEY_URL =
  "https://docs.composio.dev/reference/authenticating-to-composio#user-api-key";

/** Local IDs: random lowercase hex, never reused. */
const PROFILE_ID = /^[0-9a-f]{32}$/u;
const ACCOUNT_ID = /^app_[0-9a-f]{32}$/u;
/** A connection's or organization's ID at the provider, with any prefix. */
const PROVIDER_ID = /^[A-Za-z0-9_-]{1,128}$/u;
/** The key of an app that can be connected; Composio's own tools cannot. */
const APP = /^(?!composio)[a-z0-9_-]{1,64}$/u;
/** The key of any app, only for a listed connection that is `unavailable`. */
const UNAVAILABLE_APP = /^[a-z0-9_-]{1,128}$/u;
/** The hosts a sign-in page may be on, as the engine and the app shell check. */
const LINK_HOSTS: readonly string[] = [
  "connect.composio.dev",
  "app.composio.dev",
];

/** The provider of a project API key's profile. */
const COMPOSIO = "composio";
/**
 * The provider of a user API key's profile: the person's own connections in
 * Composio For You. The engine derives it from the key, so it is only ever
 * read, never sent.
 */
export const COMPOSIO_PERSONAL = "composio_personal";

/** One named credential of a provider; its key is never sent back. */
export interface Profile {
  readonly id: string;
  readonly name: string;
  /** `composio` or `composio_personal`. */
  readonly provider: string;
}

/** A Composio organization a user API key belongs to. */
export interface Organization {
  readonly id: string;
  readonly name: string;
}

/**
 * The stored profile's ID, or the two or more organizations to choose from
 * when nothing was stored yet.
 */
export type AddedProfile =
  { readonly id: string } | { readonly organizations: readonly Organization[] };

/**
 * `reconnect`: the sign-in ended. `revocation_failed`: no bot can use it any
 * more, but the provider still holds its sign-in.
 */
export type AccountStatus = "connected" | "reconnect" | "revocation_failed";

/** One app account; the engine keeps each apart from every other. */
export interface Account {
  readonly id: string;
  readonly profileId: string;
  readonly app: string;
  readonly label: string;
  /** Who the provider says is signed in, when it says so. */
  readonly identity: string | null;
  readonly status: AccountStatus;
  readonly botIds: Access;
  /**
   * Bots that lost another account of this app and ask before using this
   * one until the user confirms it.
   */
  readonly confirmBotIds: readonly number[];
  /**
   * Its sign-in was made in the provider's project, not here, so it is only
   * ever repaired or deleted there. Absent for every other account.
   */
  readonly imported?: boolean;
}

export interface Integrations {
  /** The engine has the key it seals credentials with. */
  readonly enabled: boolean;
  readonly profiles: readonly Profile[];
  readonly accounts: readonly Account[];
}

/** An app a profile can connect. */
export interface App {
  readonly slug: string;
  readonly name: string;
}

export interface Apps {
  readonly apps: readonly App[];
  readonly cursor: string | null;
}

/** A started sign-in: the provider's page, for the link only. */
export interface Attempt {
  readonly attempt: string;
  readonly url: string;
  readonly host: string;
}

export interface Progress {
  readonly status: "pending" | "ready" | "failed";
  readonly identity: string | null;
  /** A reconnect the engine verified to be the same account. */
  readonly sameAccount: boolean;
}

const UNUSABLE_REASONS = [
  "added",
  "disabled",
  "expired",
  "pending",
  "failed",
  "unavailable",
] as const;

/** Why a connection cannot be added; `added` when an account here uses it. */
type UnusableReason = (typeof UNUSABLE_REASONS)[number];

/** A sign-in a profile's project already has, usable or not. */
export interface ExistingAccount {
  /** The connection's ID at the provider, not an `Account` ID. */
  readonly id: string;
  readonly app: string;
  readonly identity: string | null;
  /** The provider's own name for the connection. */
  readonly alias: string | null;
  /** Adding it takes the provider's user ID it belongs to. */
  readonly needs_user_id: boolean;
  /** Absent only when it can be added. */
  readonly reason?: UnusableReason;
}

/** One page of them; it may be empty and still have a next one. */
export interface Existing {
  readonly accounts: readonly ExistingAccount[];
  readonly next_cursor: string | null;
}

/** What the provider confirmed of a disconnect that asked it to revoke. */
export interface Disconnected {
  readonly revoked: boolean;
  readonly deleted: boolean;
}

function matching(value: Json | undefined, pattern: RegExp): string {
  const found = text(value);
  if (!pattern.test(found)) throw invalid();
  return found;
}

function name(value: Json | undefined): string {
  const found = text(value);
  if (nameProblem(found) !== null) throw invalid();
  return found;
}

function botIds(value: Json | undefined): number[] {
  return list(value ?? false, MAX_BOTS).map((entry) => id(entry));
}

function nullable(value: Json | undefined): string | null {
  return value === null ? null : text(value);
}

function profile(value: Json): Profile {
  const fields = record(value);
  return {
    id: matching(fields["id"], PROFILE_ID),
    name: name(fields["name"]),
    provider: text(fields["provider"]),
  };
}

function organization(value: Json): Organization {
  const fields = record(value);
  const label = text(fields["name"]);
  if (label.trim() === "") throw invalid();
  return { id: matching(fields["id"], PROVIDER_ID), name: label };
}

function account(value: Json): Account {
  const fields = record(value);
  const status = fields["status"];
  if (
    status !== "connected" &&
    status !== "reconnect" &&
    status !== "revocation_failed"
  ) {
    throw invalid();
  }
  const access = fields["bot_ids"];
  const imported = fields["imported"];
  return {
    id: matching(fields["id"], ACCOUNT_ID),
    profileId: matching(fields["profile_id"], PROFILE_ID),
    app: matching(fields["app"], APP),
    label: name(fields["label"]),
    identity: nullable(fields["identity"]),
    status,
    botIds: access === null ? null : botIds(access),
    // With "All bots", as many as the engine has.
    confirmBotIds: list(fields["confirm_bot_ids"] ?? false).map((entry) =>
      id(entry),
    ),
    ...(imported !== undefined && flag(imported) ? { imported: true } : {}),
  };
}

function unusableReason(value: Json): UnusableReason {
  const reason = UNUSABLE_REASONS.find((known) => known === value);
  if (reason === undefined) throw invalid();
  return reason;
}

function existingAccount(value: Json): ExistingAccount {
  const fields = record(value);
  const reason = fields["reason"];
  return {
    id: matching(fields["id"], PROVIDER_ID),
    app: matching(
      fields["app"],
      reason === "unavailable" ? UNAVAILABLE_APP : APP,
    ),
    identity: nullable(fields["identity"]),
    alias: nullable(fields["alias"]),
    needs_user_id: flag(fields["needs_user_id"]),
    ...(reason === undefined ? {} : { reason: unusableReason(reason) }),
  };
}

function post(key: string, body: Parameters<typeof request>[3]): Promise<Json> {
  return request("POST", "/api/integrations", key, body);
}

/** Sends a change that answers nothing but its success. */
async function change(
  key: string,
  body: Parameters<typeof request>[3],
): Promise<void> {
  if (record(await post(key, body))["ok"] !== true) throw invalid();
}

/** `GET /api/integrations`: every profile and connected account. */
export async function getIntegrations(key: string): Promise<Integrations> {
  const fields = record(await request("GET", "/api/integrations", key));
  return {
    enabled: flag(fields["enabled"]),
    profiles: list(fields["profiles"] ?? false, MAX_PROFILES).map(profile),
    accounts: list(fields["accounts"] ?? false, MAX_ACCOUNTS).map(account),
  };
}

/**
 * Checks and stores a Composio project or user API key. A user key of several
 * organizations is not stored until it is sent again with the `orgId` chosen.
 */
export async function addProfile(
  key: string,
  profileName: string,
  apiKey: string,
  orgId?: string,
): Promise<AddedProfile> {
  const fields = record(
    await post(key, {
      op: "add_profile",
      provider: COMPOSIO,
      name: profileName,
      api_key: apiKey,
      ...(orgId === undefined ? {} : { org_id: orgId }),
    }),
  );
  if (fields["organizations"] === undefined) {
    return { id: matching(fields["id"], PROFILE_ID) };
  }
  const organizations = list(fields["organizations"]).map(organization);
  if (
    fields["id"] !== undefined ||
    organizations.length < 2 ||
    new Set(organizations.map((entry) => entry.id)).size !==
      organizations.length
  ) {
    throw invalid();
  }
  return { organizations };
}

/**
 * Replaces a profile's key with another one of the same project, or, for
 * Composio For You, of the same person and organization.
 */
export function replaceKey(
  key: string,
  profileId: string,
  apiKey: string,
): Promise<void> {
  return change(key, { op: "replace_key", id: profileId, api_key: apiKey });
}

/** Forgets a profile, its key, and its accounts; the provider keeps them. */
export function removeProfile(key: string, profileId: string): Promise<void> {
  return change(key, { op: "remove_profile", id: profileId });
}

/** One page of the apps a profile can connect. */
export async function getApps(
  key: string,
  profileId: string,
  search: string,
  cursor: string | null,
): Promise<Apps> {
  const fields = record(
    await post(key, {
      op: "apps",
      profile_id: profileId,
      search,
      ...(cursor === null ? {} : { cursor }),
    }),
  );
  return {
    apps: list(fields["apps"] ?? false).map((entry) => {
      const app = record(entry);
      return { slug: matching(app["slug"], APP), name: text(app["name"]) };
    }),
    cursor: nullable(fields["next_cursor"]),
  };
}

/** One page of all the sign-ins a profile's project has. */
export async function getExisting(
  key: string,
  profileId: string,
  cursor: string | null,
): Promise<Existing> {
  const fields = record(
    await post(key, {
      op: "existing",
      profile_id: profileId,
      ...(cursor === null ? {} : { cursor }),
    }),
  );
  return {
    accounts: list(fields["accounts"] ?? false, MAX_EXISTING).map(
      existingAccount,
    ),
    next_cursor: nullable(fields["next_cursor"]),
  };
}

/**
 * Adds an existing sign-in as an account; the engine checks it with the
 * provider again first. `userId` is the provider's user ID it belongs to,
 * given only when it `needs_user_id`. Answers the new account's ID.
 */
export async function importAccount(
  key: string,
  profileId: string,
  account: ExistingAccount,
  userId: string | null,
  label: string,
  access: Access,
): Promise<string> {
  const reply = await post(key, {
    op: "import",
    profile_id: profileId,
    id: account.id,
    app: account.app,
    identity: account.identity,
    ...(userId === null ? {} : { user_id: userId }),
    label,
    bot_ids: access,
  });
  return matching(record(reply)["id"], ACCOUNT_ID);
}

/** Composio's own sign-in page, or a refusal for any other address. */
export function signInPage(value: Json | undefined): URL {
  let url: URL;
  try {
    url = new URL(text(value));
  } catch {
    throw invalid();
  }
  if (
    url.protocol !== "https:" ||
    url.username !== "" ||
    url.password !== "" ||
    url.port !== "" ||
    // Also an empty fragment, which `hash` does not tell from none.
    url.href.includes("#") ||
    !LINK_HOSTS.includes(url.hostname) ||
    !/^\/link\/./u.test(url.pathname)
  ) {
    throw invalid();
  }
  return url;
}

/** Starts signing in to an app; `reconnectId` names the account to renew. */
export async function startConnect(
  key: string,
  profileId: string,
  app: string,
  reconnectId: string | null,
): Promise<Attempt> {
  const fields = record(
    await post(key, {
      op: "start",
      profile_id: profileId,
      app,
      ...(reconnectId === null ? {} : { reconnect_id: reconnectId }),
    }),
  );
  const url = signInPage(fields["url"]);
  return { attempt: text(fields["attempt"]), url: url.href, host: url.host };
}

/** How a sign-in this device started is going. */
export async function pollConnect(
  key: string,
  attempt: string,
): Promise<Progress> {
  const fields = record(await post(key, { op: "poll", attempt }));
  const status = fields["status"];
  if (status !== "pending" && status !== "ready" && status !== "failed") {
    throw invalid();
  }
  return {
    status,
    identity: nullable(fields["identity"]),
    sameAccount: flag(fields["same_account"]),
  };
}

/**
 * Keeps a finished sign-in as an account; no bot can use it before. Answers
 * whether the provider may still hold the sign-in a reconnect replaced.
 */
export async function finishConnect(
  key: string,
  attempt: string,
  label: string,
  access: Access,
): Promise<boolean> {
  const reply = await post(key, {
    op: "finish",
    attempt,
    label,
    bot_ids: access,
  });
  return flag(record(reply)["old_connection_kept"]);
}

/** Drops a sign-in this device started. */
export function cancelConnect(key: string, attempt: string): Promise<void> {
  return change(key, { op: "cancel", attempt });
}

/** Replaces which bots may use an account. */
export function assignAccount(
  key: string,
  accountId: string,
  access: Access,
): Promise<void> {
  return change(key, { op: "assign", id: accountId, bot_ids: access });
}

export function renameAccount(
  key: string,
  accountId: string,
  label: string,
): Promise<void> {
  return change(key, { op: "rename", id: accountId, label });
}

/** Lets a bot use the account that is left without asking first. */
export function confirmAccount(
  key: string,
  accountId: string,
  botId: number,
): Promise<void> {
  return change(key, { op: "confirm", id: accountId, bot_id: botId });
}

/** Stops an account's use; `revoke` also asks the provider to drop it. */
export async function disconnectAccount(
  key: string,
  accountId: string,
  revoke: boolean,
): Promise<Disconnected> {
  const fields = record(
    await post(key, { op: "disconnect", id: accountId, revoke }),
  );
  return {
    revoked: flag(fields["revoked"]),
    deleted: flag(fields["deleted"]),
  };
}

/** Whether a (trimmed) key is a user API key, for Composio For You. */
export function isUserKey(apiKey: string): boolean {
  return apiKey.startsWith("uak_");
}

/**
 * Why a (trimmed) API key cannot be sent, or null when it can. `provider` is
 * the one of the profile whose key it replaces; a new profile takes both kinds.
 */
export function keyProblem(apiKey: string, provider?: string): string | null {
  if (apiKey === "") return "Paste an API key.";
  if (!/^[\x21-\x7e]+$/u.test(apiKey)) {
    return "This does not look like an API key. Copy it again.";
  }
  if (
    provider === undefined ||
    isUserKey(apiKey) === (provider === COMPOSIO_PERSONAL)
  ) {
    return null;
  }
  return provider === COMPOSIO_PERSONAL
    ? "This provider uses Composio For You. Paste a user API key, which starts with uak_."
    : "This is a user API key, but this provider uses a project API key. To use Composio For You, add a provider.";
}

/**
 * App names that splitting and capitalizing the key would get wrong. A map,
 * so that no key from the provider reaches an object's own members.
 */
const APP_NAMES: ReadonlyMap<string, string> = new Map([
  ["clickup", "ClickUp"],
  ["github", "GitHub"],
  ["gitlab", "GitLab"],
  ["googleads", "Google Ads"],
  ["googlecalendar", "Google Calendar"],
  ["googledocs", "Google Docs"],
  ["googledrive", "Google Drive"],
  ["googlemeet", "Google Meet"],
  ["googlesheets", "Google Sheets"],
  ["googleslides", "Google Slides"],
  ["googletasks", "Google Tasks"],
  ["hubspot", "HubSpot"],
  ["linkedin", "LinkedIn"],
  ["one_drive", "OneDrive"],
  ["onedrive", "OneDrive"],
  ["share_point", "SharePoint"],
  ["youtube", "YouTube"],
]);

/** An app's display name: "gmail" is Gmail, "active_campaign" two words. */
export function appName(slug: string): string {
  return (
    APP_NAMES.get(slug) ??
    slug
      .split(/[_-]+/u)
      .filter((word) => word !== "")
      .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
      .join(" ")
  );
}

/** A provider's display name. */
export function providerName(provider: string): string {
  return provider === COMPOSIO_PERSONAL
    ? "Composio For You"
    : appName(provider);
}

/** A profile's name, marked when it is a Composio For You one. */
export function profileLabel(
  profile: Pick<Profile, "name" | "provider">,
): string {
  return profile.provider === COMPOSIO_PERSONAL
    ? `${profile.name} (For You)`
    : profile.name;
}

/** How an account is named everywhere: "Gmail · Work". */
export function accountName(entry: Pick<Account, "app" | "label">): string {
  return `${appName(entry.app)} · ${entry.label}`;
}

/** Whether another account of the app has this label; case is ignored. */
export function labelTaken(
  accounts: readonly Account[],
  app: string,
  label: string,
  exceptId: string | null,
): boolean {
  const lower = label.toLowerCase();
  return accounts.some(
    (entry) =>
      entry.app === app &&
      entry.id !== exceptId &&
      entry.label.toLowerCase() === lower,
  );
}

/** "`prefix` 1", or the first number whose name is not in use. */
export function nextName(prefix: string, used: readonly string[]): string {
  const taken = new Set(used.map((entry) => entry.toLowerCase()));
  let number = 1;
  while (taken.has(`${prefix} ${String(number)}`.toLowerCase())) number += 1;
  return `${prefix} ${String(number)}`;
}
