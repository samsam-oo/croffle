/**
 * `Skills`: the account's own and shared skills, and what this
 * device may do with any skill, a bot's own included (ADR 0359).
 */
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
import {
  exceedsBytes,
  MAX_ENABLED_SKILL_BYTES,
  timestamp,
  type Page,
  type Revision,
} from "../profile/api";

const LIMIT_MS = 15_000;

export const MAX_TITLE_CHARS = 180;
export const MAX_SUMMARY_BYTES = 512;
const MAX_SELECTED_BOTS = 256;
/** The most skills one `batchSkills` takes. */
export const MAX_BATCH = 100;

export type SkillVisibility = "owner" | "selected" | "all";

export interface Skill extends Revision {
  readonly id: number;
  readonly title: string;
  /** When to use it. */
  readonly summary: string;
  readonly enabled: boolean;
  /** Shared with chosen bots or with every current and future bot. */
  readonly shared: boolean;
  readonly visibility: SkillVisibility;
  /** Exact chosen IDs, never expanded to include future bots. */
  readonly bot_ids: readonly number[] | null;
  /** Its own or original bot; null once that bot is deleted. */
  readonly bot_id: number | null;
}

/** A skill with its steps. */
export interface SkillText extends Skill {
  readonly content: string;
}

type Fields = Record<string, Json>;

async function post(
  key: string,
  body: Readonly<Record<string, Body>>,
): Promise<Fields> {
  return record(
    await request(RpcMethod.SKILLS, key, body, undefined, LIMIT_MS),
  );
}

function revision(fields: Fields): Revision {
  return {
    version: id(fields["version"]),
    updated_at: timestamp(fields["updated_at"]),
  };
}

function skill(fields: Fields): Skill {
  const owner = fields["bot_id"];
  const visibility = fields["visibility"];
  const shared = flag(fields["shared"]);
  if (
    (visibility !== "owner" &&
      visibility !== "selected" &&
      visibility !== "all") ||
    shared !== (visibility !== "owner")
  )
    throw invalid();
  const botIds =
    visibility === "selected"
      ? list(fields["bot_ids"] ?? null, MAX_SELECTED_BOTS).map(id)
      : null;
  if (
    (botIds !== null && new Set(botIds).size !== botIds.length) ||
    (visibility !== "selected" && fields["bot_ids"] !== null)
  )
    throw invalid();
  return {
    ...revision(fields),
    id: id(fields["id"]),
    title: text(fields["title"]),
    summary: text(fields["summary"]),
    enabled: flag(fields["enabled"]),
    shared,
    visibility,
    bot_ids: botIds,
    bot_id: owner === null ? null : id(owner),
  };
}

function count(value: Json | undefined): number {
  return value === 0n ? 0 : id(value);
}

function pageOf<T>(
  fields: Fields,
  offset: number,
  limit: number,
  parse: (fields: Fields) => T,
): Page<T> {
  const total = count(fields["total"]);
  const items = list(fields["items"] ?? null, limit);
  if (items.length > 0 && offset + items.length > total) throw invalid();
  return { total, items: items.map((item) => parse(record(item))) };
}

/** Which skills to list; what is absent does not narrow the list. */
export interface SkillFilters {
  readonly query?: string;
  readonly enabled?: boolean | undefined;
  readonly visibility?: SkillVisibility | undefined;
  /** Only those that this bot can use. */
  readonly botId?: number | undefined;
  /** By title unless the last changed come first. */
  readonly sort?: "title" | "updated";
}

export interface SkillPage extends Page<Skill> {
  /** Those on and off that match everything but `enabled`. */
  readonly enabled: number;
  readonly disabled: number;
}

/** All managed skills that match, including each bot's own. */
export async function listSkills(
  key: string,
  offset: number,
  limit: number,
  { query = "", enabled, visibility, botId, sort }: SkillFilters = {},
): Promise<SkillPage> {
  const q = query.trim();
  if (!/^.{0,256}$/su.test(q) || /\p{Cc}/u.test(q)) throw invalid();
  const fields = await post(key, {
    op: "list",
    include_private: true,
    ...(q === "" ? {} : { q }),
    ...(enabled === undefined ? {} : { enabled }),
    ...(visibility === undefined ? {} : { visibility }),
    ...(botId === undefined ? {} : { bot_id: botId }),
    ...(sort === undefined ? {} : { sort }),
    offset,
    limit,
  });
  const found = {
    ...pageOf(fields, offset, limit, skill),
    enabled: count(fields["enabled"]),
    disabled: count(fields["disabled"]),
  };
  const matching =
    enabled === undefined
      ? found.enabled + found.disabled
      : enabled
        ? found.enabled
        : found.disabled;
  if (found.total !== matching) throw invalid();
  return found;
}

export async function readSkill(
  key: string,
  target: number,
  version?: number,
): Promise<SkillText> {
  const fields = await post(key, {
    op: "read",
    id: target,
    ...(version === undefined ? {} : { version }),
  });
  const found = { ...skill(fields), content: text(fields["content"]) };
  if (
    found.id !== target ||
    (version !== undefined && found.version !== version)
  )
    throw invalid();
  return found;
}

/** Newest first, the current one included. */
export async function listVersions(
  key: string,
  target: number,
  offset: number,
  limit: number,
): Promise<Page<Revision>> {
  const fields = await post(key, { op: "history", id: target, offset, limit });
  return pageOf(fields, offset, limit, revision);
}

type CreateFields = {
  readonly title: string;
  readonly summary: string;
  readonly content: string;
  readonly enabled: boolean;
} & (
  | {
      readonly visibility: "owner";
      readonly bot_id: number;
      readonly bot_ids?: never;
      readonly shared?: never;
    }
  | {
      readonly visibility: "selected";
      readonly bot_id: number;
      readonly bot_ids: readonly number[];
      readonly shared?: never;
    }
  | {
      readonly visibility: "all";
      readonly bot_id?: number;
      readonly bot_ids?: never;
      readonly shared?: never;
    }
  | {
      readonly shared: boolean;
      readonly bot_id?: number;
      readonly visibility?: never;
      readonly bot_ids?: never;
    }
);

function selectedIds(botIds: readonly number[] | undefined): readonly number[] {
  if (
    botIds === undefined ||
    botIds.length > MAX_SELECTED_BOTS ||
    new Set(botIds).size !== botIds.length ||
    botIds.some((botId) => !Number.isSafeInteger(botId) || botId <= 0)
  )
    throw invalid();
  return botIds;
}

function sameIds(left: readonly number[], right: readonly number[]): boolean {
  return left.length === right.length && left.every((id) => right.includes(id));
}

export async function createSkill(
  key: string,
  fields: CreateFields,
): Promise<Skill> {
  if (fields.visibility === "selected") selectedIds(fields.bot_ids);
  const made = skill(await post(key, { op: "create", ...fields }));
  const visibility = fields.visibility ?? (fields.shared ? "all" : "owner");
  if (
    made.visibility !== visibility ||
    (fields.bot_id !== undefined && made.bot_id !== fields.bot_id) ||
    (fields.visibility === "selected" &&
      !sameIds(made.bot_ids ?? [], fields.bot_ids))
  )
    throw invalid();
  return made;
}

/** Sends a change of `from`, which the engine refuses if it changed since. */
async function change(
  key: string,
  from: Skill,
  body: Readonly<Record<string, Body>>,
): Promise<Skill> {
  const changed = skill(
    await post(key, { ...body, id: from.id, version: from.version }),
  );
  if (changed.id !== from.id) throw invalid();
  return changed;
}

/** What an edit changes; the rest stays. */
export interface Edit {
  readonly title?: string;
  readonly summary?: string;
  readonly content?: string;
}

/** Every edit turns a skill off, unless it says that it is `enabled`. */
export function updateSkill(
  key: string,
  from: Skill,
  edit: Edit,
  enabled: boolean,
): Promise<Skill> {
  return change(key, from, { op: "update", ...edit, enabled });
}

export function actOnSkill(
  key: string,
  from: Skill,
  op: "enable" | "disable" | "promote",
): Promise<Skill> {
  return change(key, from, { op });
}

/** Changes reach without editing the text or changing its activation. */
export async function setSkillVisibility(
  key: string,
  from: Skill,
  visibility: SkillVisibility,
  botIds?: readonly number[],
): Promise<Skill> {
  const chosen = visibility === "selected" ? selectedIds(botIds) : null;
  if (visibility !== "selected" && botIds !== undefined) throw invalid();
  const changed = await change(key, from, {
    op: "visibility",
    visibility,
    ...(chosen === null ? {} : { bot_ids: chosen }),
  });
  if (
    changed.visibility !== visibility ||
    changed.bot_id !== from.bot_id ||
    changed.enabled !== from.enabled ||
    (chosen !== null && !sameIds(changed.bot_ids ?? [], chosen))
  )
    throw invalid();
  return changed;
}

/** Leaves the skill to the bot `botId` alone. */
export function demoteSkill(
  key: string,
  from: Skill,
  botId: number,
): Promise<Skill> {
  return change(key, from, { op: "demote", bot_id: botId });
}

export async function deleteSkill(key: string, from: Skill): Promise<void> {
  const reply = await post(key, {
    op: "delete",
    id: from.id,
    version: from.version,
  });
  if (Object.keys(reply).length !== 0) throw invalid();
}

/** What `batchSkills` does with each skill, as the change of one does. */
export type SkillBatch =
  | { readonly action: "enable" | "disable" | "delete" }
  | { readonly action: "visibility"; readonly visibility: "owner" | "all" }
  | {
      readonly action: "visibility";
      readonly visibility: "selected";
      readonly bot_ids: readonly number[];
    };

const REFUSALS = ["invalid", "conflict", "limited"] as const;
export type SkillRefusal = (typeof REFUSALS)[number];

export interface SkillBatchResult {
  /** Those that are now as asked, except deleted ones. */
  readonly items: readonly Skill[];
  /** Those left as they were. */
  readonly failed: readonly {
    readonly id: number;
    readonly error: SkillRefusal;
  }[];
}

/** Whether `changed` is as `batch` asked. */
function isDone(changed: Skill, batch: SkillBatch): boolean {
  switch (batch.action) {
    case "enable":
      return changed.enabled;
    case "disable":
      return !changed.enabled;
    case "delete":
      return false;
    case "visibility":
      return (
        changed.visibility === batch.visibility &&
        (batch.visibility !== "selected" ||
          sameIds(changed.bot_ids ?? [], batch.bot_ids))
      );
  }
}

/** Does the same to at most `MAX_BATCH` skills; one may fail alone. */
export async function batchSkills(
  key: string,
  from: readonly Pick<Skill, "id" | "version">[],
  batch: SkillBatch,
): Promise<SkillBatchResult> {
  const asked = new Set(from.map((entry) => entry.id));
  if (
    from.length === 0 ||
    from.length > MAX_BATCH ||
    asked.size !== from.length
  )
    throw invalid();
  if (batch.action === "visibility" && batch.visibility === "selected")
    selectedIds(batch.bot_ids);
  const fields = await post(key, {
    op: "batch",
    ...batch,
    skills: from.map(({ id, version }) => ({ id, version })),
  });
  const items = list(fields["items"] ?? null, from.length).map((item) =>
    skill(record(item)),
  );
  const failed = list(fields["failed"] ?? null, from.length).map((item) => {
    const entry = record(item);
    const error = REFUSALS.find((code) => code === entry["error"]);
    if (error === undefined) throw invalid();
    return { id: id(entry["id"]), error };
  });
  const answered = [...items, ...failed];
  if (
    answered.some((entry) => !asked.delete(entry.id)) ||
    items.some((item) => !isDone(item, batch)) ||
    (batch.action !== "delete" && asked.size > 0)
  )
    throw invalid();
  return { items, failed };
}

/** Why a skill can neither be turned on nor shared, or null. */
export function unfit({
  summary,
  content,
}: Pick<SkillText, "summary" | "content">): "long" | "blank" | null {
  if (
    exceedsBytes(summary, MAX_SUMMARY_BYTES) ||
    exceedsBytes(content, MAX_ENABLED_SKILL_BYTES)
  )
    return "long";
  return summary.trim() === "" || content.trim() === "" ? "blank" : null;
}

/** Never shows what the engine wrote. For a conflict see `conflictOf`. */
export function skillProblem(error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.status : 0) {
    case 409:
      return "skills.problem.changed";
    case 401:
    case 403:
      return "skills.problem.access";
    case 400:
      return "skills.problem.refused";
    case 404:
      return "skills.problem.unsupported";
    case 429:
      return "skills.problem.limited";
    default:
      return "skills.problem.unconfirmed";
  }
}

/**
 * Whether the engine refused a change of `from` because of a name that is
 * taken. It answers the same when the skill changed meanwhile, so the skill
 * is read again: `latest` is what it is then, or null if that is unknown.
 */
export async function conflictOf(
  key: string,
  from: Skill,
): Promise<{ readonly taken: boolean; readonly latest: SkillText | null }> {
  try {
    const latest = await readSkill(key, from.id);
    return {
      latest,
      taken: latest.version === from.version && latest.shared === from.shared,
    };
  } catch {
    return { latest: null, taken: false };
  }
}

export function isConflict(error: unknown): boolean {
  return error instanceof RequestError && error.status === 409;
}
