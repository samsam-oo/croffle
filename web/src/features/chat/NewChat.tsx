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
 * account and model under it, together in the middle of the pane. On a short
 * narrow screen, as over a keyboard, the heading moves up into the header,
 * and what still does not fit scrolls, the message field in view. Sending
 * creates the chat (see `useNewChat`); leaving keeps the draft. In a chat
 * with several bots a leading mention chooses who answers, as it does in the
 * chat itself, and no model is chosen: the row for it stays, empty unless
 * the one bot asked has no account to answer with.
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
  wide,
  onChoose,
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
  /** Whether the panes show side by side. */
  readonly wide: boolean;
  /** Who it is to was changed here. */
  readonly onChoose: (to: Recipients) => void;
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
    models: participants === undefined ? models : undefined,
  });

  return (
    <section
      aria-labelledby={headingId}
      className="relative flex min-h-0 flex-1 flex-col bg-background chat-pane"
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
          flex min-h-0 new-chat-offset flex-1 flex-col overflow-y-auto
          overscroll-contain px-3
          max-lg:flex-col-reverse
          sm:px-6
        "
      >
        <div
          className="
            mx-auto flex w-full thread-width flex-1 flex-col justify-end gap-3
            pt-3 safe-bottom
            new-chat-short:gap-2 new-chat-short:pt-1
          "
        >
          <h2
            id={headingId}
            className="
              flex items-center justify-center pb-3 text-2xl font-semibold
              text-foreground
              new-chat-short:absolute new-chat-short:top-0
              new-chat-short:left-16 new-chat-short:h-12 new-chat-short:pb-0
              new-chat-short:text-lg
              new-chat-short:sm:left-20
              new-chat-short:pointer-coarse:top-1
            "
          >
            New chat
          </h2>
          <div
            className="
              flex flex-col gap-1
              new-chat-row:flex-row new-chat-row:items-center new-chat-row:gap-2
            "
          >
            <RecipientPicker
              bots={bots}
              labels={labels}
              to={to}
              wide={wide}
              disabled={draft.sending}
              onChoose={onChoose}
            />
            {participants === undefined ? null : (
              <p
                className="
                  px-2 text-xs text-muted-foreground
                  new-chat-row:w-1/2 new-chat-row:shrink-0
                "
              >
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
            modelRow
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
