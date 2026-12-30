/**
 * What each bot learns by itself from its direct chats and its Discord
 * conversations: memories and skills, apart from each other. A bot nobody
 * changed has everything on; the engine reports every bot's effective choice.
 * Loaded and saved by policyAutosave.ts.
 */
import {
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";
import { MAX_TIME_MS } from "../connection/protocol";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { PolicyRoute } from "./policyAutosave";

/** The successful tool steps after which a chat may be reviewed. */
export const MIN_SKILL_STEPS = 3;
export const MAX_SKILL_STEPS = 100;

/**
 * One bot's choice, with the engine's field names; the engine requires all
 * of them in every write, so what skills being off hides is kept.
 */
export type LearningPolicy = Readonly<{
  memory: boolean;
  dream: boolean;
  /** Earliest hour of the daily review in the bot's chosen IANA zone. */
  dream_hour: number;
  dream_zone: string;
  skills: boolean;
  /** Successful tool steps in one chat after which it is reviewed. */
  skill_steps: number;
  /** New learned skills start enabled, whatever the Skills approval. */
  auto_enable: boolean;
}>;

/** Exactly the known fields, with an hour and step count in range. */
function policy(value: Json): LearningPolicy {
  const fields = record(value);
  const steps = fields["skill_steps"];
  const hour = fields["dream_hour"];
  const zone = text(fields["dream_zone"]);
  if (
    Object.keys(fields).length !== 7 ||
    !/^[A-Za-z][A-Za-z0-9_+./-]*$/u.test(zone) ||
    typeof hour !== "bigint" ||
    hour < 0n ||
    hour > 23n ||
    typeof steps !== "bigint" ||
    steps < MIN_SKILL_STEPS ||
    steps > MAX_SKILL_STEPS
  ) {
    throw invalid();
  }
  return {
    memory: flag(fields["memory"]),
    dream: flag(fields["dream"]),
    dream_hour: Number(hour),
    dream_zone: zone,
    skills: flag(fields["skills"]),
    skill_steps: Number(steps),
    auto_enable: flag(fields["auto_enable"]),
  };
}

export const LEARNING: PolicyRoute<LearningPolicy> = {
  get: RpcMethod.AI_LEARNING_GET,
  set: RpcMethod.AI_LEARNING_SET,
  field: "learning",
  parse: policy,
};

export interface IdeaBatch {
  readonly ideas: readonly string[];
  readonly expires: number;
}

type Batches = ReadonlyMap<number, IdeaBatch>;

const IDEAS_LIMIT_MS = 15_000;

async function readIdeas(key: string): Promise<Batches> {
  const reply = record(
    await request(
      RpcMethod.AI_DREAMS_GET,
      key,
      undefined,
      undefined,
      IDEAS_LIMIT_MS,
    ),
  );
  const found = new Map<number, IdeaBatch>();
  let last = 0;
  for (const item of list(reply["bots"] ?? null)) {
    const entry = record(item);
    const bot = id(entry["bot_id"]);
    const ideas = list(entry["ideas"] ?? null, 3).map(text);
    const expires = id(entry["expires_at_ms"]);
    if (
      bot <= last ||
      expires > MAX_TIME_MS ||
      ideas.length === 0 ||
      ideas.some((idea) => !idea.trim())
    ) {
      throw invalid();
    }
    last = bot;
    found.set(bot, { ideas, expires });
  }
  return found;
}

// A settings action also refreshes Ideas in Inbox. Share that read while
// in flight, never a cached result from before a write or a foregrounding.
const pending = new Map<string, Promise<Batches>>();

export function loadIdeaBatches(key: string): Promise<Batches> {
  const read = readIdeas(key).finally(() => {
    if (pending.get(key) === read) pending.delete(key);
  });
  pending.set(key, read);
  return read;
}

/** Keep only the chosen bot's ideas, never in the editable policy. */
export async function loadIdeas(
  key: string,
  botId: number,
): Promise<IdeaBatch | null> {
  const batches = await (pending.get(key) ?? loadIdeaBatches(key));
  return batches.get(botId) ?? null;
}

const changes = new Set<(key: string) => void>();

export function subscribeIdeaChanges(
  key: string,
  listener: () => void,
): () => void {
  const notify = (changed: string) => {
    if (changed === key) listener();
  };
  changes.add(notify);
  return () => {
    changes.delete(notify);
  };
}

export type IdeaAction =
  | { op: "later" | "dismiss" }
  | {
      op: "schedule";
      text: string;
      cron: string;
      zone: string;
      /** Every run opens its own new chat, not the bot's primary direct chat. */
      new_chat: boolean;
    }
  | { op: "skill"; title: string; summary: string; content: string };

/** Bind approval to the exact suggestion and batch shown on this device. */
export async function applyIdea(
  key: string,
  botId: number,
  idea: string,
  expires: number,
  action: IdeaAction,
): Promise<void> {
  const reply = record(
    await request(RpcMethod.AI_DREAMS_CHANGE, key, {
      bot_id: botId,
      idea,
      expires_at_ms: expires,
      ...action,
    }),
  );
  if (!flag(reply["ok"])) throw invalid();
  if (action.op === "schedule" || action.op === "skill") id(reply["id"]);
  pending.delete(key);
  for (const notify of changes) notify(key);
}

/** The step count `typed` says, or null when it is none the engine takes. */
export function parseSkillSteps(typed: string): number | null {
  const text = typed.trim();
  const steps = /^\d+$/u.test(text) ? Number(text) : 0;
  return steps >= MIN_SKILL_STEPS && steps <= MAX_SKILL_STEPS ? steps : null;
}
