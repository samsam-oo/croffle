import { useId, useMemo, useState, type ReactNode } from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import { Composer } from "./Composer";
import { participantsOf } from "./mention";
import { RecipientPicker } from "./RecipientPicker";
import { namesOf, type Recipients } from "./recipients";
import { NEW_SESSION, type NewChatDraft } from "./useNewChat";

/**
 * A chat before its first message: who it is to, the message, and the
 * account and model under it, together in the middle of a wide screen and at
 * the bottom of a narrow one, where the chat's own field will be. Sending
 * creates the chat (see `useNewChat`); leaving keeps the draft. In a chat
 * with several bots a leading mention chooses who answers, as it does in the
 * chat itself, and the model choices are the mentioned bot's.
 */
export function NewChat({
  engine,
  draft,
  to,
  lead,
  drafts,
  ai,
  models,
  navigation,
  autoFocus,
}: {
  readonly engine: Engine;
  readonly draft: NewChatDraft;
  /** Who it is to: at least one bot, the lead first. */
  readonly to: Recipients;
  /** The first bot of `to`. */
  readonly lead: Bot;
  readonly drafts: Map<bigint, string>;
  readonly ai: AiView;
  readonly models: ChatModels;
  /** The way back to the list on a narrow screen. */
  readonly navigation: ReactNode;
  readonly autoFocus: boolean;
}) {
  const headingId = useId();
  const { bots } = engine;
  const labels = useMemo(() => botLabels(bots), [bots]);
  const participants = useMemo(
    () => (to.length > 1 ? participantsOf(lead.id, to, bots) : undefined),
    [to, lead.id, bots],
  );
  const [addressed, setAddressed] = useState<number | null>(null);
  const bot = { ...lead, sessionId: NEW_SESSION };
  const other =
    participants?.some((participant) => participant.id === addressed) === true
      ? bots.find((entry) => entry.id === addressed)
      : undefined;
  const chatAi = useChatAi({
    engineKey: engine.key,
    bot: other === undefined ? bot : { ...other, sessionId: NEW_SESSION },
    online: engine.status === "online",
    ai,
    models,
    empty: false,
  });

  return (
    <section
      aria-labelledby={headingId}
      className="flex min-h-0 flex-1 flex-col bg-background"
    >
      <div
        className="
          flex min-h-12 shrink-0 items-center px-3 py-1
          sm:px-6
          lg:hidden
        "
      >
        {navigation}
      </div>
      {chatAi.dialogs}
      <div
        className="
          flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain px-3
          new-chat-offset
          sm:px-6
        "
      >
        <div
          className="
            mx-auto flex w-full thread-width flex-1 flex-col gap-3 pt-3
            safe-bottom
            lg:justify-end
          "
        >
          <h2
            id={headingId}
            className="
              flex flex-1 items-center justify-center text-2xl font-semibold
              text-foreground
              lg:flex-none lg:pb-3
            "
          >
            New chat
          </h2>
          {chatAi.card}
          <div className="flex flex-col gap-1">
            <RecipientPicker
              bots={bots}
              labels={labels}
              to={to}
              disabled={draft.sending}
              onChoose={draft.choose}
            />
            {participants === undefined ? null : (
              <p className="px-2 text-xs text-muted-foreground">
                Start with @ and a name to choose who answers, or @all for
                everyone.
              </p>
            )}
          </div>
          {draft.problem === null ? null : (
            <p role="alert" className="px-1 text-sm text-destructive">
              {draft.problem}
            </p>
          )}
          <Composer
            engine={engine}
            bot={bot}
            name={namesOf(to, labels)}
            participants={participants}
            drafts={drafts}
            turn={0n}
            model={chatAi.model}
            modelLoading={ai.state === null}
            override={chatAi.override}
            onRecipient={setAddressed}
            autoFocus={autoFocus}
            large
            onSend={(text, override) => {
              draft.send(to, text, override);
            }}
            sending={draft.sending}
          />
          <p role="status" className="sr-only">
            {draft.sending ? "Starting the chat…" : null}
          </p>
        </div>
      </div>
    </section>
  );
}
