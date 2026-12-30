/**
 * `/api/skills`: the skills every bot of the account uses, and what this
 * device may do with any skill, a bot's own included (ADR 0359).
 */
import type { PlainKey } from "../../i18n";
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

export interface Skill extends Revision {
  readonly id: number;
  readonly title: string;
  /** When to use it. */
  readonly summary: string;
  readonly enabled: boolean;
  /** Whether every bot uses it, or only its own. */
  readonly shared: boolean;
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
    await request("POST", "/api/skills", key, body, undefined, LIMIT_MS),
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
  return {
    ...revision(fields),
    id: id(fields["id"]),
    title: text(fields["title"]),
    summary: text(fields["summary"]),
    enabled: flag(fields["enabled"]),
    shared: flag(fields["shared"]),
    bot_id: owner === null ? null : id(owner),
  };
}

async function page<T>(
  key: string,
  body: Readonly<Record<string, Body>>,
  offset: number,
  limit: number,
  parse: (fields: Fields) => T,
): Promise<Page<T>> {
  const fields = await post(key, { ...body, offset, limit });
  const total = fields["total"] === 0n ? 0 : id(fields["total"]);
  const items = list(fields["items"] ?? null, limit);
  if (items.length > 0 && offset + items.length > total) throw invalid();
  return { total, items: items.map((item) => parse(record(item))) };
}

/** The shared skills, by title. */
export function listSkills(
  key: string,
  offset: number,
  limit: number,
): Promise<Page<Skill>> {
  return page(key, { op: "list" }, offset, limit, (fields) => {
    const found = skill(fields);
    if (!found.shared) throw invalid();
    return found;
  });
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
export function listVersions(
  key: string,
  target: number,
  offset: number,
  limit: number,
): Promise<Page<Revision>> {
  return page(key, { op: "history", id: target }, offset, limit, revision);
}

export async function createSkill(
  key: string,
  fields: {
    readonly title: string;
    readonly summary: string;
    readonly content: string;
    readonly shared: boolean;
    readonly enabled: boolean;
    /** Whose it is; a shared one may leave it out. */
    readonly bot_id?: number;
  },
): Promise<Skill> {
  const made = skill(await post(key, { op: "create", ...fields }));
  if (made.shared !== fields.shared) throw invalid();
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
