import { ChevronDown, UserPlus } from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useChatAi, type AiView } from "../ai/ChatAi";
import type { ChatModels } from "../ai/ChatAiModel";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { Button, cn, Dialog } from "../../ui";
import { Composer } from "./Composer";
import {
  participantsOf,
  recipientsOf,
  unmentioned,
  type Participant,
} from "./mention";
import { PlainText } from "./PlainText";
import { RecipientPicker } from "./RecipientPicker";
import { namesOf, sameRecipients, type Recipients } from "./recipients";
import { Sending } from "./SendState";
import { parseAction } from "./text";
import {
  NEW_SESSION,
  type FirstMessage,
  type NewChatDraft,
} from "./useNewChat";
import { UserMessage } from "./UserMessage";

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
      {draft.message === null ? null : (
        <FirstThread
          message={draft.message}
          engine={engine}
          participants={participants}
        />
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
        large={!draft.sending}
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

interface Picker {
  readonly original: Recipients;
  readonly initial: Recipients;
}

/** No event has this cursor; the page shows one such message at most. */
const FIRST = 2n ** 63n;

const ignore = () => undefined;

/**
 * The first message at the end of an otherwise empty thread, where the chat
 * being created will show it.
 */
function FirstThread({
  message: { text, images, sentAtMs },
  engine,
  participants,
}: {
  readonly message: FirstMessage;
  readonly engine: Engine;
  readonly participants: readonly Participant[] | undefined;
}) {
  const command = parseAction(unmentioned(text, participants)) !== null;
  return (
    <div
      role="log"
      aria-label="New conversation"
      tabIndex={0}
      className="
        relative mb-2 flex min-h-0 flex-1 flex-col overflow-y-auto
        overscroll-contain
        focus-visible:inset-ring-2 focus-visible:inset-ring-ring
        focus-visible:outline-none
      "
    >
      <ol
        className="
          mt-auto flex flex-col py-3
          max-lg:overflow-y-clip
          lg:py-6
          sm:max-lg:pointer-coarse:pb-1
          sm:pointer-fine:py-6
        "
      >
        <UserMessage
          engine={engine}
          cursor={FIRST}
          text={text === "" ? null : text}
          images={images.length}
          previews={images}
          from={null}
          to={
            participants === undefined
              ? null
              : (recipientsOf(text, participants)
                  ?.map(({ label }) => label)
                  .join(", ") ?? null)
          }
          start
          end
          arriving
          literal={command}
          command={command}
          participants={participants}
          onQuickActions={ignore}
        >
          <Sending since={sentAtMs} />
        </UserMessage>
      </ol>
    </div>
  );
}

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
  const { engine, draft, to } = local;
  const { bots } = engine;
  const labels = useMemo(() => botLabels(bots), [bots]);
  const [picker, setPicker] = useState<Picker | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  // Back/Forward to a different private address cancels an in-progress edit.
  if (picker && (lead === undefined || !sameRecipients(picker.original, to))) {
    setPicker(null);
  }
  useLayoutEffect(() => {
    if (picker === null) {
      opener.current?.focus({ preventScroll: true });
      opener.current = null;
    }
  }, [picker]);

  const busy = engine.status === "online" && people?.busy === true;
  const cancel = () => {
    if (!busy) setPicker(null);
  };
  const recipients =
    lead === undefined || picker !== null ? (
      <RecipientPicker
        navigation={lead === undefined ? navigation : null}
        engine={engine}
        labels={labels}
        people={people}
        initial={picker?.initial ?? to}
        wide={wide}
        onBack={lead === undefined ? undefined : cancel}
        onChoose={(next) => {
          if (!sameRecipients(next, to)) onChoose(next);
          setPicker(null);
        }}
      />
    ) : null;

  if (lead === undefined) {
    return (
      <section
        aria-label="New chat"
        className="
          relative flex min-h-0 flex-1 flex-col bg-background chat-pane
        "
      >
        {recipients}
      </section>
    );
  }

  const names = namesOf(to, labels);
  return (
    <section
      aria-labelledby={headingId}
      className="relative flex min-h-0 flex-1 flex-col bg-background chat-pane"
    >
      <div
        className="
          flex shrink-0 items-center pane-header
          lg:hidden
        "
      >
        {navigation}
      </div>
      <div
        // While its message is sent it is laid out as the chat to come, so
        // nothing jumps as that takes its place.
        className={cn(
          `
            flex min-h-0 flex-1 flex-col px-3
            sm:px-6
          `,
          !draft.sending &&
            `
              overflow-y-auto overscroll-contain new-chat-offset
              max-lg:flex-col-reverse
            `,
        )}
      >
        <div
          className={cn(
            "mx-auto flex w-full flex-1 flex-col pt-3 safe-bottom",
            draft.sending
              ? "min-h-0 thread-width"
              : `
                recipient-width justify-end gap-3
                new-chat-short:gap-2
              `,
            "new-chat-short:pt-1",
          )}
        >
          <h2
            id={headingId}
            className="
              flex items-center text-xl font-semibold
              new-chat-short:absolute new-chat-short:top-1
              new-chat-short:right-3 new-chat-short:left-12 new-chat-short:ml-3
              new-chat-short:h-12 new-chat-short:text-lg
            "
          >
            New chat
          </h2>
          <div className="flex min-w-0 items-center gap-2">
            <Button
              variant="ghost"
              className="-ml-1 min-w-0 shrink px-1 text-base text-foreground"
              title={`To ${names}`}
              aria-haspopup="dialog"
              disabled={draft.sending || busy}
              onClick={(event) => {
                opener.current = event.currentTarget;
                setPicker({ original: to, initial: to });
              }}
            >
              <span className="font-normal text-muted-foreground">To</span>{" "}
              <BotAvatar name={lead.name} botId={lead.id} />
              <bdi className="truncate">
                <PlainText text={names} strict />
              </bdi>
              <ChevronDown
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            </Button>
            {to.length === 1 && profiles !== null ? (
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
            <Button
              variant="ghost"
              size="sm"
              className="
                ml-auto gap-2 px-2 text-sm
                pointer-coarse:min-w-12
              "
              aria-label="Add people"
              title="Add people"
              aria-haspopup="dialog"
              disabled={draft.sending || busy}
              onClick={(event) => {
                opener.current = event.currentTarget;
                setPicker({ original: to, initial: [] });
              }}
            >
              <UserPlus aria-hidden="true" className="size-4" />
              <span
                className="
                  hidden
                  sm:inline
                "
              >
                Add people
              </span>
            </Button>
          </div>
          <BotComposer {...local} lead={lead} labels={labels} />
        </div>
      </div>
      <Dialog
        open={picker !== null}
        onOpenChange={(open) => {
          if (!open) cancel();
        }}
      >
        {recipients}
      </Dialog>
    </section>
  );
}
