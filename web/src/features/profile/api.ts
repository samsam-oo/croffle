/** Paired-device access to one bot. The device key selects the workspace. */
import type { PlainKey } from "../../i18n";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import {
  RequestError,
  flag,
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
import type { Bot, Engine } from "../connection/types";
import type { SkillVisibility } from "../skills/api";

export interface PanelProps {
  readonly engine: Engine;
  readonly bot: Bot;
  readonly onClose: () => void;
  readonly onNewChat: () => void;
  readonly onSettings: () => void;
  readonly onSource: (sessionId: bigint, cursor: bigint) => void;
}

export interface BrowseProps extends PanelProps {
  readonly profile: Profile;
  readonly onOpen: (id: number) => void;
  readonly onChanged: () => void;
}

export interface Page<T> {
  readonly items: readonly T[];
  readonly total: number;
}

export interface Revision {
  readonly version: number;
  readonly updated_at: string;
}

interface Named {
  readonly id: number;
  readonly title: string;
}

export type Activity = Named & Revision;

interface Summary extends Activity {
  readonly summary: string;
  readonly tags: readonly string[];
  readonly links: readonly number[];
  readonly status: string;
}

export interface Entry extends Summary {
  readonly snippet: string;
  readonly role: "memory" | null;
  readonly enabled: boolean;
  /** A shared skill; absent from an engine that has none. */
  readonly shared?: boolean;
  readonly visibility?: SkillVisibility;
  readonly bot_ids?: readonly number[] | null;
  /** The bot's own skill of the same name is used instead. */
  readonly overridden?: boolean;
}

export interface Doc extends Summary {
  readonly role: "soul" | "user" | "memory" | null;
  readonly skill: boolean;
  readonly content: string;
  readonly created_at: string;
  readonly backlinks: readonly number[];
  readonly related: readonly Named[];
  /** Of a skill: shared with chosen or all bots. Absent on older engines. */
  readonly shared?: boolean;
  readonly visibility?: SkillVisibility;
  readonly bot_ids?: readonly number[] | null;
  /** Of the current version of such a skill. */
  readonly enabled?: boolean;
  /** Its own or original bot; null once that bot is deleted. */
  readonly bot_id?: number | null;
}

/** What a bot's avatar shows beyond its name. */
export interface Picture {
  /** Base64 JPEG without a data URL prefix, or empty for the drawn avatar. */
  readonly photo: string;
  /** Chosen parts of the drawn avatar, separated by spaces (bots/look.ts). */
  readonly look: string;
}

export interface Profile extends Picture {
  readonly name: string;
  readonly bio: string;
  readonly created_at: string;
  readonly soul: Doc;
  readonly user: Doc;
  readonly memory: Doc;
}

export interface Source {
  readonly cursor: bigint;
  readonly session_id: bigint;
  readonly preview: string;
  readonly created_at_ms: number;
}

type Fields = Record<string, Json>;
const MAX_INT64 = 2n ** 63n - 1n;
const MAX_PHOTO_BYTES = 32 * 1024;
const encoder = new TextEncoder();

export const MAX_DOCUMENT_BYTES = 64 * 1024;
export const MAX_USER_BYTES = 8 * 1024;
export const MAX_ENABLED_SKILL_BYTES = 8 * 1024;

function positive(value: number): number {
  if (!Number.isSafeInteger(value) || value <= 0) throw invalid();
  return value;
}

async function post(
  key: string,
  botId: number,
  body: Readonly<Record<string, Body>>,
): Promise<Fields> {
  // A full page can contain 50 sets of tags, escaped summaries and link IDs.
  return record(
    await request(
      RpcMethod.BOT_PROFILE,
      key,
      { ...body, bot_id: positive(botId) },
      2 * 1024 * 1024,
      15_000,
    ),
  );
}

export function timestamp(value: Json | undefined): string {
  const date = text(value);
  if (!/^\d{4}-\d\d-\d\dT/u.test(date) || !Number.isFinite(Date.parse(date)))
    throw invalid();
  return date;
}

function revision(fields: Fields): Revision {
  return {
    version: id(fields["version"]),
    updated_at: timestamp(fields["updated_at"]),
  };
}

function named(fields: Fields): Named {
  return { id: id(fields["id"]), title: text(fields["title"]) };
}

function activity(fields: Fields): Activity {
  return { ...named(fields), ...revision(fields) };
}

function summary(fields: Fields, maxLinks: number): Summary {
  return {
    ...activity(fields),
    summary: text(fields["summary"]),
    tags: list(fields["tags"] ?? null, 32).map(text),
    links: list(fields["links"] ?? null, maxLinks).map(id),
    status: text(fields["status"]),
  };
}

/** New scope fields are absent on engines predating selected-bot sharing. */
function visibility(fields: Fields): Pick<Doc, "visibility" | "bot_ids"> {
  const scope = fields["visibility"];
  if (scope === undefined) return {};
  if (
    (scope !== "owner" && scope !== "selected" && scope !== "all") ||
    flag(fields["shared"]) !== (scope !== "owner")
  )
    throw invalid();
  const botIds =
    scope === "selected" ? list(fields["bot_ids"] ?? null, 256).map(id) : null;
  if (
    (botIds !== null && new Set(botIds).size !== botIds.length) ||
    (scope !== "selected" && fields["bot_ids"] !== null)
  )
    throw invalid();
  return { visibility: scope, bot_ids: botIds };
}

/** What a skill's own fields say; none from an engine without shared ones. */
function sharing(
  fields: Fields,
): Pick<Doc, "shared" | "enabled" | "bot_id" | "visibility" | "bot_ids"> {
  const { shared, enabled, bot_id: owner } = fields;
  if (shared === undefined) return {};
  return {
    shared: flag(shared),
    ...visibility(fields),
    ...(enabled === undefined ? {} : { enabled: flag(enabled) }),
    ...(owner === undefined
      ? {}
      : { bot_id: owner === null ? null : id(owner) }),
  };
}

function doc(
  fields: Fields,
  op: "get" | "save" | "read" | "history" | "edit",
): Doc {
  const role = fields["role"];
  const skill =
    op === "get" && fields["skill"] === undefined
      ? false
      : flag(fields["skill"]);
  if (
    (role !== null &&
      role !== "soul" &&
      role !== "user" &&
      role !== "memory") ||
    (role === "soul" && op !== "get" && op !== "save") ||
    (skill && (role !== null || op === "edit"))
  )
    throw invalid();
  const backlinks = fields["backlinks"];
  return {
    ...summary(fields, 256),
    role,
    skill,
    content: content(
      text(fields["content"]),
      role === "user" ? MAX_USER_BYTES : MAX_DOCUMENT_BYTES,
    ),
    created_at: timestamp(fields["created_at"]),
    backlinks:
      backlinks === undefined && op === "history"
        ? []
        : list(backlinks ?? null, 256).map(id),
    related: list(fields["related"] ?? null, 512).map((item) =>
      named(record(item)),
    ),
    ...(skill && sharing(fields)),
  };
}

function photo(value: Json | undefined): string {
  const data = text(value);
  if (data === "") return data;
  const padding = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;
  // JPEG starts with ff d8 ff. Never interpret a server-supplied URL.
  if (
    data.length % 4 !== 0 ||
    (data.length / 4) * 3 - padding > MAX_PHOTO_BYTES ||
    !/^\/9j\/[A-Za-z0-9+/]+={0,2}$/u.test(data)
  )
    throw invalid();
  return data;
}

/** Only the form: a newer version may know more parts. */
function look(value: Json | undefined): string {
  const data = text(value);
  if (data === "") return data;
  const words = data.split(" ");
  if (
    words.length > 5 ||
    new Set(words).size !== words.length ||
    !words.every((word) => /^[a-z][a-z-]{0,15}$/u.test(word))
  )
    throw invalid();
  return data;
}

function picture(fields: Fields): Picture {
  return { photo: photo(fields["photo"]), look: look(fields["look"]) };
}

function identity(name: string, bio: string): void {
  if (
    !name.trim() ||
    !/^[^\p{Cc}]{1,64}$/u.test(name) ||
    !/^.{0,160}$/su.test(bio) ||
    bio.includes("\0")
  )
    throw invalid();
}

export function exceedsBytes(value: string, maxBytes: number): boolean {
  return (
    value.length > maxBytes ||
    (value.length * 3 > maxBytes && encoder.encode(value).length > maxBytes)
  );
}

function content(value: string, maxBytes: number): string {
  if (exceedsBytes(value, maxBytes) || value.includes("\0")) throw invalid();
  return value;
}

function profile(fields: Fields, op: "get" | "save"): Profile {
  const name = text(fields["name"]);
  const bio = text(fields["bio"]);
  identity(name, bio);
  const soul = doc(record(fields["soul"] ?? null), op);
  const user = doc(record(fields["user"] ?? null), op);
  const memory = doc(record(fields["memory"] ?? null), op);
  if (
    soul.role !== "soul" ||
    user.role !== "user" ||
    memory.role !== "memory" ||
    soul.id === user.id ||
    soul.id === memory.id ||
    user.id === memory.id
  )
    throw invalid();
  return {
    name,
    bio,
    ...picture(fields),
    created_at: timestamp(fields["created_at"]),
    soul,
    user,
    memory,
  };
}

export async function loadPicture(
  key: string,
  botId: number,
): Promise<Picture> {
  return picture(await post(key, botId, { op: "photo" }));
}

export async function loadProfile(
  key: string,
  botId: number,
): Promise<Profile> {
  return profile(await post(key, botId, { op: "get" }), "get");
}

export async function saveProfile(
  key: string,
  botId: number,
  input: {
    name: string;
    bio: string;
    photo: string;
    look: string;
    version: number;
    soul: string;
  },
): Promise<Profile> {
  const { name, bio, version, soul } = input;
  identity(name, bio);
  const reply = await post(key, botId, {
    op: "save",
    name,
    bio,
    photo: photo(input.photo),
    look: look(input.look),
    version: positive(version),
    soul: content(soul, MAX_DOCUMENT_BYTES),
  });
  return profile(reply, "save");
}

async function page<T>(
  key: string,
  botId: number,
  body: Readonly<Record<string, Body>>,
  offset: number,
  limit: number,
  parse: (fields: Fields) => T,
): Promise<Page<T>> {
  if (
    !Number.isInteger(offset) ||
    offset < 0 ||
    offset > 10_000 ||
    !Number.isInteger(limit) ||
    limit < 1 ||
    limit > 50
  )
    throw invalid();
  const fields = await post(key, botId, { ...body, offset, limit });
  const total = fields["total"] === 0n ? 0 : id(fields["total"]);
  const items = list(fields["items"] ?? null, limit);
  if (items.length > 0 && offset + items.length > total) throw invalid();
  return { total, items: items.map((item) => parse(record(item))) };
}

export async function listEntries(
  key: string,
  botId: number,
  section: "memories" | "skills",
  q: string,
  offset: number,
  limit: number,
  linkedTo?: number,
): Promise<Page<Entry>> {
  if (
    !/^.{0,512}$/su.test(q) ||
    q.includes("\0") ||
    (linkedTo !== undefined && section !== "memories")
  )
    throw invalid();
  return page<Entry>(
    key,
    botId,
    {
      op: "list",
      section,
      q,
      ...(linkedTo === undefined ? {} : { linked_to: positive(linkedTo) }),
    },
    offset,
    limit,
    (fields) => {
      const role = fields["role"];
      const enabled = flag(fields["enabled"]);
      const shared = fields["shared"];
      if (
        (role !== null && (role !== "memory" || section !== "memories")) ||
        (section === "memories" && enabled)
      )
        throw invalid();
      return {
        ...summary(fields, 512),
        role,
        enabled,
        ...(shared === undefined ? {} : { shared: flag(shared) }),
        ...visibility(fields),
        ...(flag(fields["overridden"] ?? false) ? { overridden: true } : {}),
        snippet: text(fields["snippet"]),
      };
    },
  );
}

export async function listActivity(
  key: string,
  botId: number,
  offset: number,
  limit: number,
): Promise<Page<Activity>> {
  return page(key, botId, { op: "activity" }, offset, limit, activity);
}

export async function listHistory(
  key: string,
  botId: number,
  docId: number,
  offset: number,
  limit: number,
): Promise<Page<Revision>> {
  return page(
    key,
    botId,
    { op: "history", id: positive(docId) },
    offset,
    limit,
    revision,
  );
}

export async function readDoc(
  key: string,
  botId: number,
  docId: number,
  version?: number,
): Promise<Doc> {
  const fields = await post(key, botId, {
    op: "read",
    id: positive(docId),
    ...(version === undefined ? {} : { version: positive(version) }),
  });
  const result = doc(fields, version === undefined ? "read" : "history");
  if (
    result.id !== docId ||
    (version !== undefined && result.version !== version)
  )
    throw invalid();
  return result;
}

export async function editDoc(
  key: string,
  botId: number,
  docId: number,
  version: number,
  body: string,
): Promise<Doc> {
  const fields = await post(key, botId, {
    op: "edit",
    id: positive(docId),
    version: positive(version),
    content: content(body, MAX_DOCUMENT_BYTES),
  });
  const result = doc(fields, "edit");
  if (result.id !== docId || result.version < version) throw invalid();
  return result;
}

export async function forgetDoc(
  key: string,
  botId: number,
  docId: number,
  version: number,
): Promise<void> {
  const fields = await post(key, botId, {
    op: "forget",
    id: positive(docId),
    version: positive(version),
  });
  if (Object.keys(fields).length !== 0) throw invalid();
}

function sourceId(value: Json | undefined): bigint {
  if (typeof value !== "bigint" || value < 1n || value > MAX_INT64)
    throw invalid();
  return value;
}

export async function listSources(
  key: string,
  botId: number,
  docId: number,
): Promise<readonly Source[]> {
  const fields = await post(key, botId, { op: "sources", id: positive(docId) });
  return list(fields["items"] ?? null, 256).map((item) => {
    const row = record(item);
    const time = row["created_at_ms"];
    if (typeof time !== "bigint" || time < 0n || time > MAX_TIME_MS)
      throw invalid();
    return {
      cursor: sourceId(row["cursor"]),
      session_id: sourceId(row["session_id"]),
      preview: text(row["preview"]),
      created_at_ms: Number(time),
    };
  });
}

/** Never present arbitrary server text or request content in the UI. */
export function profileProblem(error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.status : 0) {
    case 409:
      return "profile.problem.changed";
    case 401:
    case 403:
      return "profile.problem.access";
    case 400:
    case 404:
      return "profile.problem.refused";
    case 429:
      return "profile.problem.limited";
    default:
      return "profile.problem.unconfirmed";
  }
}
