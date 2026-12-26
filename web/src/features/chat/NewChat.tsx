import { useContext, useId, useMemo, useState, type ReactNode } from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { Button, cn } from "../../ui";
import { Composer } from "./Composer";
import { participantsOf } from "./mention";
import { RecipientPicker } from "./RecipientPicker";
import {
  friendRecipients,
  namesOf,
  type FriendRecipient,
  type Recipients,
  type Selection,
} from "./recipients";
import { SharedStart, type ChatOptions } from "./SharedStart";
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

const NO_OPTIONS: ChatOptions = { title: "", bot: null };

/**
 * A private draft creates a chat with its first message. A shared audience
 * never takes over that text, its images, or the private model choice.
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
  const [open, setOpen] = useState(false);
  // null shows the private draft from the address. Clearing the last chip
  // leaves an empty To field, not a fallback to that draft or its first bot.
  const [keys, setKeys] = useState<readonly string[] | null>(null);
  const [options, setOptions] = useState(NO_OPTIONS);
  const [suggestedBot, setSuggestedBot] = useState<number | null>(null);
  const privateChat = keys === null && lead !== undefined;
  const myBots = privateChat ? to : options.bot === null ? [] : [options.bot];
  const changeOptions = (next: ChatOptions) => {
    if (next.bot !== options.bot) setSuggestedBot(null);
    setOptions(next);
  };
  // Keep only the addresses: re-check availability and permissions on refresh.
  const selected: Selection[] =
    keys?.map(
      (key) =>
        friends.find((choice) => choice.key === key) ?? { key, friend: null },
    ) ?? [];
  const busy = draft.sending || (selected.length > 0 && people?.busy === true);
  const editing = wide && open;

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
        className={cn(
          `
            flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain px-3
            max-lg:flex-col-reverse
            sm:px-6
          `,
          !editing && "new-chat-offset",
        )}
      >
        <div
          className={cn(
            `
              mx-auto flex w-full thread-width flex-col gap-3 pt-3 safe-bottom
              new-chat-short:gap-2 new-chat-short:pt-1
            `,
            editing
              ? `
                mt-12 shrink-0
                new-chat-short:mt-0
              `
              : "flex-1 justify-end",
          )}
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
          <RecipientPicker
            bots={bots}
            labels={labels}
            to={myBots}
            friends={friends}
            selected={selected}
            wide={wide}
            disabled={busy}
            open={open}
            setOpen={setOpen}
            onChoose={(next) => {
              if (selected.length > 0) {
                changeOptions({ ...options, bot: next[0] ?? null });
              } else if (next.length === 0) {
                setKeys([]);
              } else {
                setKeys(null);
                onChoose(next);
              }
            }}
            onSelect={(next) => {
              setKeys(next.map((choice) => choice.key));
              // Only suggest a bot that was still in To when the first friend
              // joined. Only an explicit shared selection follows more friends.
              if (selected.length === 0) {
                setSuggestedBot(
                  privateChat && to.length === 1 ? (to[0] ?? null) : null,
                );
              }
              setOptions(
                next.length === 0
                  ? NO_OPTIONS
                  : { title: "", bot: options.bot },
              );
            }}
            profile={
              privateChat && to.length === 1 && profiles !== null ? (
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
              ) : null
            }
          >
            {selected.length === 0 ? null : people !== null &&
              selected.every(
                (choice): choice is FriendRecipient => choice.friend !== null,
              ) ? (
              <SharedStart
                key={`${keys?.join(",") ?? ""}/${String(options.bot)}`}
                people={people}
                selected={selected}
                labels={labels}
                online={engine.status === "online"}
                privateDraft={drafts.has(NEW_SESSION)}
                suggestedBot={suggestedBot}
                options={options}
                onChange={changeOptions}
                onStart={() => {
                  setOpen(false);
                }}
              />
            ) : (
              <p role="alert" className="px-2 py-2 text-sm text-destructive">
                A friend or bot is no longer available. Remove the unavailable
                recipient to continue.
              </p>
            )}
          </RecipientPicker>
          {privateChat ? (
            <>
              {to.length > 1 ? (
                <p className="px-2 text-xs text-muted-foreground">
                  Start with @ and a name to choose who answers, or @all for
                  everyone.
                </p>
              ) : null}
              <BotComposer
                {...local}
                autoFocus={local.autoFocus && !open}
                lead={lead}
                labels={labels}
              />
            </>
          ) : selected.length === 0 && !open ? (
            <p className="px-2 text-sm text-muted-foreground">
              Choose a friend or bot to start a chat.
            </p>
          ) : null}
        </div>
      </div>
    </section>
  );
}
