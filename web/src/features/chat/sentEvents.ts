import { create } from "@bufbuild/protobuf";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, PendingSend } from "../connection";
import { recipientsOf, type Participant } from "./mention";

/**
 * The events the messages `sent` from device `deviceId` to one chat will be
 * once the engine stores them, under their pending IDs, so that they show the
 * same before and after. `bot` is the chat's bot or its lead, and
 * `participants` whom its messages can name.
 */
export function sentEvents(
  sent: readonly PendingSend[],
  deviceId: bigint,
  bot: Bot,
  participants: readonly Participant[] | undefined,
): readonly ChatEvent[] {
  return sent.map((message) => {
    const { id, sessionId, text, imageCount, files, sentAtMs } = message;
    return create(EventSchema, {
      cursor: id,
      kind: "user",
      sessionId,
      actorId: deviceId,
      // As in the engine, the first bot asked.
      botId: BigInt(
        (participants && recipientsOf(text, participants)?.[0]?.id) ?? bot.id,
      ),
      text,
      imageCount,
      fileCount: files?.length ?? 0,
      createdAtMs: BigInt(sentAtMs),
      replyTo: message.replyTo ?? 0n,
    });
  });
}
