import { useContext } from "react";

import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { FaceContext } from "./moods";

/**
 * The avatar beside what `bot` says or does. Its face comes from around the
 * row, so that a change of it renders no message again.
 */
export function RowAvatar({ bot }: { readonly bot: Pick<Bot, "id" | "name"> }) {
  const { mood, alive } = useContext(FaceContext);
  return (
    <BotAvatar
      name={bot.name}
      botId={bot.id}
      size="thread"
      mood={mood}
      alive={alive}
    />
  );
}
