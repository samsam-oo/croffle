/**
 * How readily each bot asks the user a question while it works. Apart from
 * its approvals: a mode never lets an action run or makes it wait. The
 * engine reports every bot's effective mode, Balanced until it is changed.
 * Loaded and saved by policyAutosave.ts. The same route forgets answers
 * the bot kept for later direct chats.
 */
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invalid, request, type Json } from "../connection/http";
import { expectOk, type PolicyRoute } from "./policyAutosave";

/** The modes from the fewest questions to the most, as the page lists them. */
export const ASKING_MODES = [
  "autonomous",
  "balanced",
  "collaborative",
] as const;

export type AskingMode = (typeof ASKING_MODES)[number];

export function isAskingMode(value: unknown): value is AskingMode {
  return ASKING_MODES.some((mode) => mode === value);
}

function mode(value: Json): AskingMode {
  if (!isAskingMode(value)) {
    throw invalid();
  }
  return value;
}

export const ASKING: PolicyRoute<AskingMode> = {
  get: RpcMethod.AI_ASKING_GET,
  set: RpcMethod.AI_ASKING_SET,
  field: "mode",
  parse: mode,
};

/** Deletes every answer the bot remembers; its mode stays as it is. */
export async function forgetAnswers(key: string, botId: number): Promise<void> {
  expectOk(await request(ASKING.set, key, { bot_id: botId, forget: true }));
}
