import { useId, useMemo } from "react";

import { Composer } from "../chat/Composer";
import { participantsOf } from "../chat/mention";
import { FieldHint, FieldOverlay } from "../chat/MessageField";
import { namesOf } from "../chat/recipients";
import { NEW_SESSION, type NewChatDraft } from "../chat/useNewChat";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import { useT } from "../../i18n";

/** The normal send path and draft store, in the quick window's text-only field. */
export function QuickComposer({
  engine,
  bot,
  to,
  drafts,
  draft,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  readonly to: readonly number[];
  readonly drafts: Map<bigint, string>;
  readonly draft: NewChatDraft;
}) {
  const t = useT();
  const problemId = useId();
  const fresh = bot.sessionId === NEW_SESSION;
  const participants = useMemo(
    () => participantsOf(bot.id, to, engine.bots, t),
    [bot.id, to, engine.bots, t],
  );
  const labels = useMemo(() => botLabels(engine.bots), [engine.bots]);
  return (
    <div className="relative w-full">
      <Composer
        key={String(bot.sessionId)}
        engine={engine}
        bot={bot}
        name={namesOf(to, labels)}
        participants={participants}
        drafts={drafts}
        turn={0n}
        compact
        autoFocus
        unsent={!fresh && Boolean(drafts.get(bot.sessionId))}
        sending={fresh && draft.sending}
        onSend={
          fresh
            ? (text, override) => {
                draft.send(to, text, override);
              }
            : undefined
        }
      />
      {fresh && draft.problem !== null ? (
        <FieldOverlay>
          <FieldHint id={problemId} tone="problem" alert>
            {draft.problem}
          </FieldHint>
        </FieldOverlay>
      ) : null}
    </div>
  );
}
