/**
 * What each bot learns by itself from its direct chats and its Discord
 * conversations: memories and skills, apart from each other. A bot nobody
 * changed has everything on; the engine reports every bot's effective choice.
 * Loaded and saved by policyAutosave.ts.
 */
import { flag, invalid, record, type Json } from "../connection/http";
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
  skills: boolean;
  /** Successful tool steps in one chat after which it is reviewed. */
  skill_steps: number;
  /** New skills start enabled where the Skills approval is `auto`. */
  auto_enable: boolean;
}>;

/** Exactly the known fields, with a step count in range. */
function policy(value: Json): LearningPolicy {
  const fields = record(value);
  const steps = fields["skill_steps"];
  if (
    Object.keys(fields).length !== 4 ||
    typeof steps !== "bigint" ||
    steps < MIN_SKILL_STEPS ||
    steps > MAX_SKILL_STEPS
  ) {
    throw invalid();
  }
  return {
    memory: flag(fields["memory"]),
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

/** The step count `typed` says, or null when it is none the engine takes. */
export function parseSkillSteps(typed: string): number | null {
  const text = typed.trim();
  const steps = /^\d+$/u.test(text) ? Number(text) : 0;
  return steps >= MIN_SKILL_STEPS && steps <= MAX_SKILL_STEPS ? steps : null;
}
