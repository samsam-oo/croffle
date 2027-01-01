import {
  AtSign,
  Check,
  CircleAlert,
  Clock,
  LockKeyhole,
  MailOpen,
  MessageCircleQuestionMark,
  MessageSquare,
  MessagesSquare,
  ShieldAlert,
  UserPlus,
  type LucideIcon,
} from "lucide-react";
import { memo, useId, useRef, useState, type ReactNode } from "react";

import { dateFormat, t, useLocale, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  cn,
  menuTrigger,
  type MenuEvent,
  type QuickAction,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { startWithChatTitles } from "../chat/chatReferences";
import { ActionDetails, actionWords } from "../chat/ApprovalCard";
import { AnswerTo } from "../chat/asking/AnswerText";
import type { AskingView } from "../chat/asking/useAsking";
import { manageOp, manageText } from "../chat/manage";
import { PlainText } from "../chat/PlainText";
import { useDecision } from "../chat/useDecision";
import type { Engine } from "../connection";
import { ProfileAvatar } from "../people/ProfileAvatar";
import type { PeopleApi } from "../people/types";
import { chatTime } from "../roster/chatTime";
import type { Item } from "./api";
import { inlineQuestion, QuickAnswer } from "./QuickAnswer";
import type { InboxState } from "./useInbox";

/** What an item is, marked on its avatar. A plain reply needs no mark. */
const kinds: Readonly<
  Partial<
    Record<
      Item["kind"],
      { readonly Icon: LucideIcon; readonly label: PlainKey }
    >
  >
> = {
  mention: { Icon: AtSign, label: "inbox.kind.mention" },
  scheduled: { Icon: Clock, label: "inbox.kind.scheduled" },
  question: { Icon: MessageCircleQuestionMark, label: "inbox.kind.question" },
  failure: { Icon: CircleAlert, label: "inbox.kind.failure" },
  approval: { Icon: ShieldAlert, label: "inbox.kind.approval" },
  friend: { Icon: UserPlus, label: "inbox.kind.friend" },
  request: { Icon: LockKeyhole, label: "inbox.kind.request" },
  offer: { Icon: MessagesSquare, label: "inbox.kind.offer" },
};

const fullDate = dateFormat({ dateStyle: "medium", timeStyle: "short" });

/** What the rows under it have in common. */
export function ListHeading({ children }: { readonly children: string }) {
  return (
    <h3
      className="
        roster-label text-xs font-medium text-muted-foreground
        max-lg:text-sm
      "
    >
      {children}
    </h3>
  );
}

/** Stands in for an avatar where nobody in particular wrote. */
export function RowMark({ icon: Icon }: { readonly icon: LucideIcon }) {
  return (
    <span
      aria-hidden="true"
      className="
        flex avatar-row shrink-0 items-center justify-center rounded-full
        bg-secondary text-muted-foreground
      "
    >
      <Icon className="size-4" />
    </span>
  );
}

/** What every row of the list looks like: the same for an item as for ideas. */
export function RowLayout({
  avatar,
  labelId,
  before,
  name,
  strong = false,
  beside,
  end,
  mark,
  quiet = false,
  whole = false,
  children,
}: {
  readonly avatar: ReactNode;
  readonly labelId?: string;
  /** Said before the name, not shown. */
  readonly before?: ReactNode;
  readonly name: string;
  readonly strong?: boolean;
  /** What tells more about it, muted after the name. */
  readonly beside?: string | null;
  readonly end?: ReactNode;
  readonly mark?: ReactNode;
  readonly quiet?: boolean;
  /** Shows all of the text, which else ends after two lines. */
  readonly whole?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <>
      {avatar}{" "}
      <span id={labelId} className="flex min-w-0 flex-1 flex-col">
        <span className="flex items-baseline gap-2">
          {before}{" "}
          <bdi
            className={cn(
              `
                truncate text-sm
                max-lg:text-lg
              `,
              beside && "max-w-2/3 shrink-0",
              strong ? "font-semibold" : "font-medium",
            )}
          >
            <PlainText text={name} strict />
          </bdi>{" "}
          {beside ? (
            <bdi className="min-w-0 truncate text-xs text-muted-foreground">
              <PlainText text={beside} strict />
            </bdi>
          ) : null}{" "}
          {end}
        </span>{" "}
        <span className="flex items-end gap-2">
          <bdi
            className={cn(
              `
                min-w-0 flex-1 text-sm leading-snug wrap-anywhere
                max-lg:text-base max-lg:leading-snug
              `,
              !whole && "line-clamp-2",
              quiet && "text-muted-foreground",
            )}
          >
            {children}
          </bdi>
          {mark}
        </span>
      </span>
    </>
  );
}

// Streaming a reply elsewhere changes Workspace's callbacks but not the
// timestamps or untrusted text that the activity list needs to format.
const Summary = memo(function Summary({
  item,
  day,
  labelId,
  name,
  heading,
  aside,
  avatar,
  line,
  whole,
}: {
  readonly item: Item;
  readonly day: number;
  readonly labelId: string;
  /** Whom the avatar shows. */
  readonly name: string;
  readonly heading: string;
  readonly aside: string | undefined;
  /** Of a person, as their own profile has it. */
  readonly avatar: string;
  readonly line: string;
  readonly whole: boolean;
}) {
  useLocale();
  const { kind, at, pending, read, unread, sender } = item;
  const type = kinds[kind];
  const time = chatTime(at, day);
  const id = sender?.id ?? null;
  return (
    <RowLayout
      labelId={labelId}
      avatar={
        <span className="relative flex shrink-0">
          {kind === "vault" ? (
            <RowMark icon={LockKeyhole} />
          ) : sender?.kind === "person" ? (
            <ProfileAvatar name={name} avatar={avatar} size="row" />
          ) : (
            <BotAvatar
              name={name}
              botId={id === null ? undefined : Number(id)}
              size="row"
            />
          )}
          {type === undefined ? null : (
            <span
              title={t(type.label)}
              className={cn(
                `
                  absolute -right-1 -bottom-1 flex h-5 w-5 items-center
                  justify-center rounded-full cut-fill
                `,
                !pending
                  ? "text-muted-foreground"
                  : kind === "failure"
                    ? "text-destructive"
                    : "text-waiting",
              )}
            >
              <type.Icon aria-hidden="true" className="size-4 scale-90" />
            </span>
          )}
        </span>
      }
      before={
        <span className="sr-only">
          {read
            ? null
            : `${unread > 1 ? t("inbox.unread.count", { count: unread }) : t("inbox.unread")} `}
          {type === undefined ? null : `${t(type.label)}. `}
        </span>
      }
      name={heading}
      strong={!read}
      beside={aside ?? null}
      end={
        time === null ? null : (
          <time
            dateTime={new Date(at).toISOString()}
            title={fullDate(at)}
            className="
              ml-auto shrink-0 text-xs font-normal text-muted-foreground
              tabular-nums
            "
          >
            {time}
          </time>
        )
      }
      mark={
        read ? null : (
          <span aria-hidden="true" className="-my-0.5 flex h-5 items-center">
            {unread > 1 ? (
              <Badge
                className="
                  min-w-5 justify-center rounded-full px-1 tabular-nums
                "
              >
                {unread > 99 ? "99+" : unread}
              </Badge>
            ) : (
              <span
                className="
                  h-2 w-2 rounded-full bg-primary
                  forced-colors:border forced-colors:border-current
                "
              />
            )}
          </span>
        )
      }
      quiet={read && !pending}
      whole={whole}
    >
      <PlainText text={line} />
    </RowLayout>
  );
});

interface Answering {
  readonly item: Item;
  readonly state: InboxState;
  readonly labelId: string;
}

/** Approves or denies the action shown, by the way the chat's card does. */
function Decide({
  item,
  action,
  approvalId,
  engine,
  state,
  labelId,
}: Answering & {
  readonly action: string;
  readonly approvalId: string;
  readonly engine: Engine;
}) {
  const { sent, disabled, decide } = useDecision(engine, BigInt(approvalId));
  const status = useRef<HTMLParagraphElement>(null);
  const answer = (approve: boolean) => {
    decide(approve);
    if (!item.read) state.markRead([item.id]);
    // The buttons are off now, and would drop the focus.
    status.current?.focus({ preventScroll: true });
  };
  return (
    <div className="flex flex-col gap-2">
      <ActionDetails text={action} compact />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          aria-describedby={labelId}
          disabled={disabled}
          className="
            rounded-lg
            max-lg:text-base
          "
          onClick={() => {
            answer(true);
          }}
        >
          {t("inbox.approve")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          aria-describedby={labelId}
          disabled={disabled}
          className="
            rounded-lg
            max-lg:text-base
          "
          onClick={() => {
            answer(false);
          }}
        >
          {t("inbox.deny")}
        </Button>
        <p
          ref={status}
          role="status"
          tabIndex={-1}
          className="
            text-xs text-muted-foreground
            focus-visible:outline-none
          "
        >
          {sent ? t("inbox.decisionSent") : null}
        </p>
      </div>
    </div>
  );
}

/** Accepts or declines a friend request, as Friends does. */
function Befriend({
  item,
  user,
  people,
  state,
  labelId,
}: Answering & {
  readonly user: string;
  /** Null until the user's contacts are known. */
  readonly people: PeopleApi | null;
}) {
  const [problem, setProblem] = useState<{
    message: string;
    /** The key of that message, which follows the language. */
    key: PlainKey | undefined;
  } | null>(null);
  const answer = (op: "accept" | "reject") => {
    if (people === null) return;
    setProblem(null);
    if (!item.read) state.markRead([item.id]);
    // A refusal can also mean it was answered on another device.
    people
      .social({ op, user }, (message, key) => {
        setProblem({ message, key });
      })
      .catch(() => undefined)
      .finally(state.refresh);
  };
  const disabled = people === null || people.busy;
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          aria-describedby={labelId}
          disabled={disabled}
          className="
            rounded-lg
            max-lg:text-base
          "
          onClick={() => {
            answer("accept");
          }}
        >
          {t("inbox.accept")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          aria-describedby={labelId}
          disabled={disabled}
          className="
            rounded-lg
            max-lg:text-base
          "
          onClick={() => {
            answer("reject");
          }}
        >
          {t("inbox.decline")}
        </Button>
      </div>
      {problem === null ? null : (
        <p role="alert" className="text-sm wrap-anywhere text-destructive">
          {problem.key === undefined ? problem.message : t(problem.key)}
        </p>
      )}
    </div>
  );
}

export interface RowSource {
  readonly state: InboxState;
  readonly engine: Engine;
  readonly asking: AskingView;
  readonly people: PeopleApi | null;
}

export function InboxRow({
  item,
  day,
  name,
  heading,
  aside,
  avatar,
  chosen,
  answered,
  onOpen,
  onMenu,
  state,
  engine,
  asking,
  people,
}: RowSource & {
  readonly item: Item;
  /** The day the times under its heading are read on. */
  readonly day: number;
  /** Who it is from, or what the engine calls it. */
  readonly name: string;
  /** What the row says first, then dimmed; see `itemLabel`. */
  readonly heading: string;
  readonly aside: string | undefined;
  readonly avatar: string;
  /** Its chat is open beside the list because of it. */
  readonly chosen: boolean;
  /** Its answers stand somewhere else on the screen, or it takes none now. */
  readonly answered: boolean;
  readonly onOpen: (item: Item) => void;
  /** Opens the quick actions of the list. */
  readonly onMenu: (
    event: MenuEvent,
    actions: () => readonly QuickAction[],
  ) => void;
}) {
  const labelId = useId();
  const { kind, pending, target } = item;
  const question = inlineQuestion(item, asking.requests);
  const { action } = item;
  const managed = action === null ? null : manageOp(action);
  let line = startWithChatTitles(item.body);
  if (kind === "vault") line = item.title;
  else if (question !== null) line = question.body;
  else if (managed !== null) line = manageText(managed, null).label;
  else if (action !== null) {
    const words = actionWords(action, engine.nodes);
    if (words !== null) line = `${words.label} ${words.where}`;
  }

  const online = engine.status === "online";
  const actions = (): readonly QuickAction[] => [
    {
      label: t("menu.open"),
      icon: MessageSquare,
      onSelect: () => {
        onOpen(item);
      },
    },
    ...(online && !item.read
      ? [
          {
            label: t("inbox.markRead"),
            icon: MailOpen,
            onSelect: () => {
              state.markRead([item.id]);
            },
          },
        ]
      : []),
    ...(online && kind === "failure" && pending
      ? [
          {
            label: t("inbox.markResolved"),
            icon: Check,
            onSelect: () => {
              state.resolve(item.id);
            },
          },
        ]
      : []),
  ];

  let answers: ReactNode = null;
  if (kind === "failure" && pending) {
    // Its chat offers nothing like it, so this stays beside it.
    answers = (
      <Button
        size="sm"
        variant="outline"
        aria-describedby={labelId}
        disabled={!online}
        className="
          rounded-lg
          max-lg:text-base
        "
        onClick={() => {
          state.resolve(item.id);
        }}
      >
        <Check aria-hidden="true" className="size-4" />
        {t("inbox.markResolved")}
      </Button>
    );
  } else if (answered) {
    answers = null;
  } else if (question !== null) {
    answers = (
      <AnswerTo
        key={question.requestId}
        chat={BigInt(item.session ?? 0)}
        botId={question.botId}
        group={
          engine.tree?.chats.some(
            ({ id, members }) =>
              String(id) === item.session && members.length > 0,
          ) === true
        }
        bots={engine.bots}
      >
        <QuickAnswer
          requestId={question.requestId}
          question={question.question}
          labelId={labelId}
          item={item}
          state={state}
          submit={asking.submit}
          online={online}
        />
      </AnswerTo>
    );
  } else if (action !== null && managed === null && target !== null) {
    // A change of croffle itself is read and approved only on its card.
    answers = (
      <Decide
        key={target}
        item={item}
        action={action}
        approvalId={target}
        engine={engine}
        state={state}
        labelId={labelId}
      />
    );
  } else if (kind === "friend" && pending && target !== null) {
    answers = (
      <Befriend
        key={target}
        item={item}
        user={target}
        people={people}
        state={state}
        labelId={labelId}
      />
    );
  }
  return (
    <li
      data-chosen={chosen ? "" : undefined}
      className={cn("rounded-xl inbox-item", pending && "nest-card-1")}
    >
      <Button
        variant="ghost"
        aria-current={chosen ? "true" : undefined}
        className="
          w-full items-start justify-start inbox-row rounded-xl text-left
          font-normal whitespace-normal text-foreground
          hover:bg-transparent
          active:bg-transparent
          data-held:select-none
        "
        onClick={() => {
          onOpen(item);
        }}
        {...menuTrigger((event) => {
          onMenu(event, actions);
        })}
      >
        <Summary
          item={item}
          day={day}
          labelId={labelId}
          name={name}
          heading={heading}
          aside={aside}
          avatar={avatar}
          line={line}
          whole={question !== null}
        />
      </Button>
      {answers === null ? null : <div className="inbox-answers">{answers}</div>}
    </li>
  );
}
