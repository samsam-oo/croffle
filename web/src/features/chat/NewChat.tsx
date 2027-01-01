import { ChevronDown, UserPlus, UserRound } from "lucide-react";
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
import { DropOverlay } from "./DropOverlay";
import { botLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import { ProfileContext } from "../shell/navigation";
import { t, useT } from "../../i18n";
import { Button, cn, Dialog } from "../../ui";
import { ChatHeader, HeadingPill } from "./ChatHeader";
import { Composer, type ComposerHandle } from "./Composer";
import {
  addresseesOf,
  participantsOf,
  unmentioned,
  type Participant,
} from "./mention";
import { trackPaneSize } from "./paneSize";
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
import { useChatDrop } from "./useFileDrop";
import { UserMessage } from "./UserMessage";

/** With `replace` it takes the page's place instead of a step for Back. */
type Choose = (to: Recipients, mode?: "replace") => void;

interface BotDraft {
  readonly engine: Engine;
  readonly draft: NewChatDraft;
  /** Only my own bots go in the private draft or the address. */
  readonly to: Recipients;
  readonly drafts: Map<bigint, string>;
  readonly ai: AiView;
  readonly models: ChatModels;
  readonly autoFocus: boolean;
  /** Whether it is in sight, not behind the list of a narrow screen. */
  readonly visible: boolean;
}

/**
 * The draft with its header. Leading mentions choose who answers, as in an
 * open chat.
 */
function Draft({
  engine,
  draft,
  to,
  lead,
  labels,
  drafts,
  ai,
  models,
  autoFocus,
  visible,
  navigation,
  wide,
  busy,
  onPick,
  onChoose,
}: BotDraft & {
  readonly lead: Bot;
  readonly labels: ReadonlyMap<number, string>;
  readonly navigation: ReactNode;
  readonly wide: boolean;
  /** The people directory is at work. */
  readonly busy: boolean;
  /** Chooses whom it is to, from `initial` on. */
  readonly onPick: (opener: HTMLButtonElement, initial: Recipients) => void;
  readonly onChoose: Choose;
}) {
  const headingId = useId();
  const composer = useRef<ComposerHandle>(null);
  const drop = useChatDrop(composer);
  const profiles = useContext(ProfileContext);
  const { bots } = engine;
  const { sending } = draft;
  const t = useT();
  const participants = useMemo(
    () => participantsOf(lead.id, to, bots, t),
    [to, lead.id, bots, t],
  );
  // The bot its leading mention names, else the lead; null for several.
  const [addressed, setAddressed] = useState<number | null>(lead.id);
  const bot = { ...lead, sessionId: NEW_SESSION };
  const other =
    addressed === lead.id
      ? undefined
      : bots.find((entry) => entry.id === addressed);
  const chatAi = useChatAi({
    engineKey: engine.key,
    bot: other === undefined ? bot : { ...other, sessionId: NEW_SESSION },
    online: engine.status === "online",
    ai,
    models: to.length > 1 || other !== undefined ? undefined : models,
    visible,
  });

  // The bot Tab changed it to last, for the status below.
  const [stepped, setStepped] = useState<number | null>(null);
  // Through my own bots in the order the picker lists them.
  const step =
    to.length === 1 && bots.length > 1 && !busy
      ? (by: 1 | -1) => {
          const at = bots.findIndex(({ id }) => id === lead.id);
          const next = bots[(at + by + bots.length) % bots.length];
          if (next !== undefined) {
            setStepped(next.id);
            onChoose([next.id], "replace");
          }
        }
      : undefined;

  const names = namesOf(to, labels);
  const shownNames = <PlainText text={names} strict />;
  const avatar = <BotAvatar name={lead.name} botId={lead.id} size="header" />;
  const chooseBots = (opener: HTMLButtonElement) => {
    onPick(opener, to);
  };
  const profileButton =
    to.length === 1 && profiles !== null ? (
      <Button
        variant="ghost"
        size={wide ? "icon" : "sm"}
        className="
          lg:bg-input
          lg:hover:bg-secondary
        "
        aria-label={t("composer.new.openProfile", { name: lead.name })}
        title={t("composer.new.profile")}
        aria-haspopup="dialog"
        disabled={!profiles.online || sending}
        onClick={(event) => {
          event.currentTarget.focus({ preventScroll: true });
          profiles.show(lead.id);
        }}
      >
        {wide ? (
          <UserRound aria-hidden="true" className="size-4" />
        ) : (
          t("composer.new.profile")
        )}
      </Button>
    ) : null;
  const peopleButton = (
    <Button
      variant="ghost"
      size={wide ? "icon" : "sm"}
      className="
        max-lg:ml-auto max-lg:gap-2 max-lg:px-2 max-lg:text-sm
        lg:bg-input
        lg:hover:bg-secondary
        max-lg:pointer-coarse:min-w-12
      "
      aria-label={t("composer.new.addPeople")}
      title={t("composer.new.addPeople")}
      aria-haspopup="dialog"
      disabled={sending || busy}
      onClick={(event) => {
        onPick(event.currentTarget, []);
      }}
    >
      <UserPlus aria-hidden="true" className="size-4" />
      {wide ? null : (
        <span
          className="
            hidden
            sm:inline
          "
        >
          {t("composer.new.addPeople")}
        </span>
      )}
    </Button>
  );

  const problem =
    draft.problem === null ? null : (
      <p role="alert" className="px-1 text-sm text-destructive">
        {draft.problem}
      </p>
    );

  return (
    <section
      ref={trackPaneSize}
      {...drop.bind}
      aria-labelledby={headingId}
      className="
        relative flex min-h-0 flex-1 flex-col bg-background chat-pane
        chat-container
      "
    >
      <ChatHeader
        navigation={navigation}
        model={wide && addressed !== null ? chatAi.model : null}
        actions={
          wide ? (
            <>
              {profileButton}
              {peopleButton}
            </>
          ) : null
        }
      >
        {wide ? (
          <div className="pointer-events-auto flex min-w-0">
            <HeadingPill
              lead={t("composer.new.to")}
              avatar={avatar}
              title={shownNames}
              tooltip={
                step === undefined ? undefined : t("composer.new.nextBot")
              }
              popup
              disabled={sending || busy}
              onClick={chooseBots}
            />
          </div>
        ) : null}
      </ChatHeader>
      {chatAi.dialogs}
      {/* Below lg nothing here scrolls under the header. */}
      <div
        aria-hidden="true"
        className="
          h-12 shrink-0
          lg:hidden
        "
      />
      <div
        // While its message is sent it is laid out as the chat to come, so
        // nothing jumps as that takes its place.
        className={cn(
          `
            flex min-h-0 flex-1 flex-col px-3
            sm:px-6
          `,
          !sending && "new-chat-offset",
        )}
      >
        <div
          className={cn(
            `
              mx-auto flex w-full flex-1 flex-col safe-bottom
              max-lg:pt-3
            `,
            sending
              ? "min-h-0 thread-width"
              : `
                min-h-0 recipient-width new-chat-content gap-3
                lg:gap-5
                new-chat-short:gap-2
              `,
            "new-chat-short:pt-1",
          )}
        >
          <h2
            id={headingId}
            className={cn(
              `
                flex items-center text-xl font-semibold
                lg:justify-center
                new-chat-short:absolute new-chat-short:header-line
                new-chat-short:right-3 new-chat-short:left-16
                new-chat-short:ml-1 new-chat-short:text-lg
              `,
              sending && "lg:sr-only",
            )}
          >
            {t("composer.new")}
          </h2>
          {wide ? null : (
            <div className="flex min-w-0 items-center gap-2">
              <Button
                variant="ghost"
                className="-ml-1 min-w-0 shrink px-1 text-base text-foreground"
                title={t("composer.new.toNames", { names })}
                aria-haspopup="dialog"
                disabled={sending || busy}
                onClick={(event) => {
                  chooseBots(event.currentTarget);
                }}
              >
                <span className="font-normal text-muted-foreground">
                  {t("composer.new.to")}
                </span>{" "}
                <BotAvatar name={lead.name} botId={lead.id} />
                <bdi className="truncate">{shownNames}</bdi>
                <ChevronDown
                  aria-hidden="true"
                  className="size-4 shrink-0 text-muted-foreground"
                />
              </Button>
              {profileButton}
              {peopleButton}
            </div>
          )}
          {/* On a phone the composer is at the bottom, where the chat will have
              its own, and grows upward. */}
          {wide || sending ? null : (
            <div aria-hidden="true" className="min-h-0 flex-1" />
          )}
          {wide && !sending ? null : problem}
          {draft.message === null ? null : (
            <FirstThread
              message={draft.message}
              engine={engine}
              participants={participants}
            />
          )}
          <Composer
            ref={composer}
            engine={engine}
            bot={bot}
            name={names}
            participants={participants}
            drafts={drafts}
            turn={0n}
            model={wide ? null : chatAi.model}
            modelRow={!wide}
            override={chatAi.override}
            onRecipient={setAddressed}
            onStep={step}
            autoFocus={autoFocus}
            large={!sending}
            onSend={(text, override) => {
              draft.send(to, text, override);
            }}
            sending={sending}
          />
          {wide && !sending ? problem : null}
          <p role="status" className="sr-only">
            {sending
              ? t("composer.new.starting")
              : stepped === lead.id
                ? t("composer.new.toNames", { names })
                : null}
          </p>
        </div>
      </div>
      {drop.over ? <DropOverlay /> : null}
    </section>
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
  message: { text, images, files, sentAtMs },
  engine,
  participants,
}: {
  readonly message: FirstMessage;
  readonly engine: Engine;
  readonly participants: readonly Participant[];
}) {
  const command = parseAction(unmentioned(text, participants)) !== null;
  return (
    <div
      role="log"
      aria-label={t("composer.new.log")}
      tabIndex={0}
      className="
        relative flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain
        focus-visible:inset-ring-2 focus-visible:inset-ring-ring
        focus-visible:outline-none
        max-lg:mb-2
      "
    >
      <ol
        className="
          mt-auto flex flex-col py-3
          max-lg:overflow-y-clip
          lg:pt-20 lg:pb-8
          sm:max-lg:pointer-fine:py-6
        "
      >
        <UserMessage
          engine={engine}
          cursor={FIRST}
          text={text === "" ? null : text}
          images={images.length}
          previews={images}
          files={files.length}
          sentFiles={files}
          from={null}
          to={addresseesOf(text, participants)}
          start
          end
          arriving
          literal={command}
          command={command}
          participants={participants}
          onQuickActions={ignore}
          state={<Sending since={sentAtMs} />}
        />
      </ol>
    </div>
  );
}

/**
 * A private draft creates a chat with its first message. A shared audience
 * never takes over that text, its images and files, or the private model
 * choice.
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
  readonly onChoose: Choose;
}) {
  const { engine, to } = local;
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
        aria-label={t("composer.new")}
        className="
          relative flex min-h-0 flex-1 flex-col bg-background chat-pane
        "
      >
        {/* Clear of Back and Forward, and drags the macOS app's window. */}
        <div
          data-tauri-drag-region="deep"
          className="
            h-10 shrink-0
            max-lg:hidden
          "
        />
        {recipients}
      </section>
    );
  }

  return (
    <>
      <Draft
        {...local}
        lead={lead}
        labels={labels}
        navigation={navigation}
        wide={wide}
        busy={busy}
        onChoose={onChoose}
        onPick={(button, initial) => {
          opener.current = button;
          setPicker({ original: to, initial });
        }}
      />
      <Dialog
        open={picker !== null}
        onOpenChange={(open) => {
          if (!open) cancel();
        }}
      >
        {recipients}
      </Dialog>
    </>
  );
}
