import type { BotWait, Engine } from "../connection";
import { RequestError } from "../connection/http";

export type { BotWait } from "../connection";

/** Reads the stored original, never starting another turn or sending a reply. */
export async function readBotReply(
  engine: Pick<Engine, "key" | "log" | "botReply">,
  sessionId: bigint,
  wait: BotWait,
  signal: AbortSignal,
): Promise<string> {
  if (
    wait.state !== "done" ||
    wait.report_turn === null ||
    wait.source_rewound ||
    wait.handoff_state === "cancelled"
  ) {
    throw new RequestError(0, "invalid");
  }
  const read = engine.botReply;
  if (read === undefined) throw new RequestError(0, "unavailable");
  const pieces: string[] = [];
  let offset = 0;
  for (;;) {
    signal.throwIfAborted();
    const page = await read(sessionId, wait.job_id, offset, signal);
    signal.throwIfAborted();
    if (
      page.job_id !== wait.job_id ||
      page.target_bot_id !== wait.target_bot_id ||
      page.offset !== offset ||
      (page.next !== null &&
        (!Number.isSafeInteger(page.next) || page.next <= offset))
    ) {
      throw new RequestError(0, "invalid");
    }
    pieces.push(page.text);
    if (page.next === null) return pieces.join("");
    offset = page.next;
  }
}
