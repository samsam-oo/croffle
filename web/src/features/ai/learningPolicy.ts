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
  /** Earliest hour of the daily cross-chat review, in UTC. */
  dream_hour: number;
  skills: boolean;
  /** Successful tool steps in one chat after which it is reviewed. */
  skill_steps: number;
  /** New skills start enabled where the Skills approval is `auto`. */
  auto_enable: boolean;
}>;

/** Exactly the known fields, with an hour and step count in range. */
function policy(value: Json): LearningPolicy {
  const fields = record(value);
  const steps = fields["skill_steps"];
  const hour = fields["dream_hour"];
  if (
    Object.keys(fields).length !== 6 ||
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
    skills: flag(fields["skills"]),
    skill_steps: Number(steps),
    auto_enable: flag(fields["auto_enable"]),
  };
}

export const LEARNING: PolicyRoute<LearningPolicy> = {
  path: "/api/ai/learning",
  field: "learning",
  parse: policy,
};

/** Keep only the chosen bot's ideas, never in the editable policy. */
export async function loadIdeas(key: string, botId: number) {
  const reply = record(await request("GET", "/api/ai/dreams", key));
  let found: { ideas: string[]; expires: number } | null = null;
  let last = 0;
  for (const item of list(reply["bots"] ?? null)) {
    const entry = record(item);
    const bot = id(entry["bot_id"]);
    if (bot <= last) throw invalid();
    last = bot;
    if (bot === botId) {
      const ideas = list(entry["ideas"] ?? null, 3).map(text);
      if (ideas.length === 0 || ideas.some((idea) => !idea.trim())) {
        throw invalid();
      }
      found = { ideas, expires: id(entry["expires_at_ms"]) };
    }
  }
  return found;
}

/** The step count `typed` says, or null when it is none the engine takes. */
export function parseSkillSteps(typed: string): number | null {
  const text = typed.trim();
  const steps = /^\d+$/u.test(text) ? Number(text) : 0;
  return steps >= MIN_SKILL_STEPS && steps <= MAX_SKILL_STEPS ? steps : null;
}
