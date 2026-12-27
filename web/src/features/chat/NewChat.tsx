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
import { Button, Dialog } from "../../ui";
import { Composer } from "./Composer";
import { participantsOf } from "./mention";
import { PlainText } from "./PlainText";
import { RecipientPicker } from "./RecipientPicker";
import { namesOf, sameRecipients, type Recipients } from "./recipients";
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

interface Picker {
  readonly original: Recipients;
  readonly multiple: boolean;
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
  const { engine, draft, to, drafts } = local;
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

  const multiple = picker?.multiple ?? false;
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
        initial={multiple ? [] : to}
        multiple={multiple}
        privateDraft={drafts.has(NEW_SESSION)}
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
            mx-auto flex w-full recipient-width flex-1 flex-col justify-end
            gap-3 pt-3 safe-bottom
            new-chat-short:gap-2 new-chat-short:pt-1
          "
        >
          <div
            className="
              flex items-center justify-between gap-2
              new-chat-short:absolute new-chat-short:top-0
              new-chat-short:right-3 new-chat-short:left-16 new-chat-short:h-12
              new-chat-short:sm:right-6 new-chat-short:sm:left-20
              new-chat-short:pointer-coarse:top-1
            "
          >
            <h2
              id={headingId}
              className="
                text-xl font-semibold
                new-chat-short:text-lg
              "
            >
              New chat
            </h2>
            <Button
              variant="secondary"
              size="sm"
              className="gap-2 text-sm"
              aria-haspopup="dialog"
              disabled={draft.sending || busy}
              onClick={(event) => {
                opener.current = event.currentTarget;
                setPicker({ original: to, multiple: true });
              }}
            >
              <UserPlus aria-hidden="true" className="size-4" />
              Add people
            </Button>
          </div>
          <div className="flex min-w-0 items-center gap-2">
            <Button
              variant="ghost"
              className="-ml-1 min-w-0 shrink px-1 text-base text-foreground"
              title={`To ${names}`}
              aria-haspopup="dialog"
              disabled={draft.sending || busy}
              onClick={(event) => {
                opener.current = event.currentTarget;
                setPicker({ original: to, multiple: false });
              }}
            >
              <span className="font-normal text-muted-foreground">To</span>{" "}
              <BotAvatar name={lead.name} />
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
