import { useContext, type ReactNode } from "react";

import { BotAvatar } from "../bots/BotAvatar";
import { BotMenuContext } from "../bots/useBotMenu";
import type { Bot } from "../connection";
import { FaceContext } from "./moods";

/**
 * The avatar beside what `bot` says or does. Its face comes from around the
 * row, so that a change of it renders no message again.
 */
export function RowAvatar({ bot }: { readonly bot: Pick<Bot, "id" | "name"> }) {
  const { mood, alive } = useContext(FaceContext);
  return (
    <WithBotMenu bot={bot}>
      <BotAvatar
        name={bot.name}
        botId={bot.id}
        size="thread"
        mood={mood}
        alive={alive}
      />
    </WithBotMenu>
  );
}

/** The picture or the name of `bot` in a log, with its menu on a right click. */
export function WithBotMenu({
  bot,
  children,
}: {
  readonly bot: Pick<Bot, "id" | "name">;
  readonly children: ReactNode;
}) {
  const open = useContext(BotMenuContext);
  // One that was deleted has no name, and nothing to open.
  if (open === null || bot.name === "") return children;
  return (
    <span
      className="contents"
      onContextMenu={(event) => {
        open(event, bot.id);
      }}
    >
      {children}
    </span>
  );
}
