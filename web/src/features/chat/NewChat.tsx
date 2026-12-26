import { useContext, useId, useMemo, useState, type ReactNode } from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { Button } from "../../ui";
import { Composer } from "./Composer";
import { participantsOf } from "./mention";
import { RecipientPicker } from "./RecipientPicker";
import { friendRecipients, namesOf, type Recipients } from "./recipients";
import { SharedStart } from "./SharedStart";
import { NEW_SESSION, type NewChatDraft } from "./useNewChat";

interface BotDraft {
  readonly engine: Engine;
  readonly draft: NewChatDraft;
  /** Only my own bots go in the private draft or the address. */
  readonly to: Recipients;
  readonly drafts: Map<bigint, string>;
  readonly ai: AiView;
  readonly models: ChatModels;
  readonly autoFocus: boolean;
}

/** A leading mention in a group chooses who answers, as in an open chat. */
function BotComposer({
  engine,
  draft,
  to,
  lead,
  labels,
  drafts,
  ai,
  models,
  autoFocus,
}: BotDraft & {
  readonly lead: Bot;
  readonly labels: ReadonlyMap<number, string>;
}) {
  const { bots } = engine;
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
    <>
      {chatAi.dialogs}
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
    </>
  );
}

/**
 * A private draft creates a chat with its first message. Picking friends
 * instead opens a separate start step, never carrying that text, its images
 * or model into a shared chat. Only the room knows how to send a brief.
 */
export function NewChat({
  lead,
  people,
  navigation,
  wide,
  onChoose,
  ...local
}: BotDraft & {
  readonly lead: Bot | undefined;
  readonly people: PeopleApi | null;
  readonly navigation: ReactNode;
  readonly wide: boolean;
  readonly onChoose: (to: Recipients) => void;
}) {
  const headingId = useId();
  const profiles = useContext(ProfileContext);
  const { engine, draft, to, drafts } = local;
  const { bots } = engine;
  const labels = useMemo(() => botLabels(bots), [bots]);
  const contacts = people?.contacts;
  const friends = useMemo(() => friendRecipients(contacts ?? []), [contacts]);
  // Keep only the addresses: re-check availability and permissions on refresh.
  const [keys, setKeys] = useState<readonly string[]>([]);
  const selected = keys.flatMap(
    (key) => friends.find((choice) => choice.key === key) ?? [],
  );
  const shared = keys.length > 0;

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
            <div className="flex min-w-0 flex-1 items-center gap-2">
              <RecipientPicker
                bots={bots}
                labels={labels}
                to={shared ? [] : to}
                friends={friends}
                selected={selected}
                wide={wide}
                disabled={draft.sending || (shared && people?.busy === true)}
                onChoose={(next) => {
                  if (shared) setKeys([]);
                  onChoose(next);
                }}
                onSelect={(next) => {
                  setKeys(next.map((choice) => choice.key));
                }}
              />
              {!shared &&
              to.length === 1 &&
              lead !== undefined &&
              profiles !== null ? (
                <Button
                  variant="ghost"
                  size="sm"
                  aria-label={`Open profile for ${lead.name}`}
                  aria-haspopup="dialog"
                  disabled={!profiles.online || draft.sending}
                  onClick={(event) => {
                    event.currentTarget.focus({ preventScroll: true });
                    profiles.show(lead.id);
                  }}
                >
                  Profile
                </Button>
              ) : null}
            </div>
            {shared || to.length < 2 ? null : (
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
          {shared ? (
            people === null || selected.length !== keys.length ? (
              <p role="alert" className="px-2 text-sm text-destructive">
                A friend or bot is no longer available. Choose recipients again.
              </p>
            ) : (
              <SharedStart
                key={keys.join(",")}
                people={people}
                selected={selected}
                labels={labels}
                online={engine.status === "online"}
                privateDraft={drafts.has(NEW_SESSION)}
              />
            )
          ) : lead === undefined ? (
            <p className="px-2 text-sm text-muted-foreground">
              Choose a friend or a shared bot to start a chat.
            </p>
          ) : (
            <BotComposer {...local} lead={lead} labels={labels} />
          )}
        </div>
      </div>
    </section>
  );
}
