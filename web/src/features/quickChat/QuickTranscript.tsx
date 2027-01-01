import { CircleAlert, CircleStop, UserRound } from "lucide-react";
import { memo, useMemo, useState, type ReactNode } from "react";

import { useLocale, useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { actorName } from "../chat/actors";
import { Kept } from "../chat/kept";
import { Markdown } from "../chat/Markdown";
import {
  mentionRanges,
  participantsOf,
  type Participant,
} from "../chat/mention";
import { MessageTime } from "../chat/MessageFoot";
import { usePacedLength } from "../chat/paced";
import { NotSent, Sending } from "../chat/SendState";
import { sentEvents } from "../chat/sentEvents";
import { attachmentsLabel, replyErrorMessage } from "../chat/text";
import { Timeline, type Reply } from "../chat/timeline";
import { useChatHistory, type ChatHistoryWindow } from "../chat/useChatHistory";
import { useMessageLog } from "../chat/useMessageLog";
import { NEW_SESSION, type FirstMessage } from "../chat/useNewChat";
import {
  useLive,
  type Bot,
  type Engine,
  type PendingSend,
} from "../connection";
import { transcriptItems, type TranscriptItem } from "./transcript";

const NONE_SENT: readonly PendingSend[] = [];
const NO_ITEMS: readonly TranscriptItem[] = [];

/** The approved one-column transcript; the composer is its fixed sibling. */
export function QuickTranscript({
  engine,
  bot,
  to,
  first,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  readonly to: readonly number[];
  readonly first: FirstMessage | null;
}) {
  return bot.sessionId === NEW_SESSION ? (
    <Transcript
      engine={engine}
      bot={bot}
      participants={undefined}
      items={NO_ITEMS}
      pending={NONE_SENT}
      first={first}
    />
  ) : (
    <SessionTranscript
      key={String(bot.sessionId)}
      engine={engine}
      bot={bot}
      to={to}
    />
  );
}

function SessionTranscript({
  engine: settled,
  bot,
  to,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  readonly to: readonly number[];
}) {
  const t = useT();
  const engine = useLive(settled);
  const history = useChatHistory(engine, bot.sessionId);
  const participants = useMemo(
    () => participantsOf(bot.id, to, engine.bots, t),
    [bot.id, to, engine.bots, t],
  );
  const [timeline] = useState(() => new Timeline());
  const [sent] = useState(() => new Timeline());
  const pending = useMemo(
    () =>
      history.newer
        ? NONE_SENT
        : (engine.pending ?? NONE_SENT).filter(
            ({ sessionId }) => sessionId === bot.sessionId,
          ),
    [engine.pending, bot.sessionId, history.newer],
  );
  const items = useMemo(() => {
    const logged = timeline.of(history.events, bot.sessionId, participants);
    const sending =
      pending.length === 0
        ? NO_ITEMS
        : sent.of(
            sentEvents(pending, engine.deviceId, bot, participants),
            bot.sessionId,
            participants,
          );
    return transcriptItems(
      sending.length === 0 ? logged : [...logged, ...sending],
    );
  }, [
    timeline,
    sent,
    history.events,
    bot,
    participants,
    pending,
    engine.deviceId,
  ]);
  return (
    <Transcript
      engine={engine}
      bot={bot}
      participants={participants}
      items={items}
      pending={pending}
      first={null}
      history={history}
    />
  );
}

/** Name, time and words share the same left edge for every speaker. */
function Entry({
  avatar,
  name,
  state,
  mine = false,
  children,
}: {
  readonly avatar: ReactNode;
  readonly name: string;
  readonly state: ReactNode;
  readonly mine?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <li className="flex min-w-0 gap-3">
      <span
        aria-hidden="true"
        className="flex size-6 shrink-0 items-center justify-center"
      >
        {avatar}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div
          className="
            flex min-h-6 flex-wrap items-center gap-1 text-xs
            text-muted-foreground
          "
        >
          <span className={cn(!mine && "font-medium text-foreground")}>
            {name}
          </span>
          {state}
        </div>
        {children}
      </div>
    </li>
  );
}

const Words = memo(function Words({
  text,
  participants,
  length,
  writing = false,
}: {
  readonly text: string;
  readonly participants: readonly Participant[] | undefined;
  readonly length?: number;
  readonly writing?: boolean;
}) {
  useLocale();
  const mentions = useMemo(
    () =>
      participants === undefined
        ? undefined
        : mentionRanges(text, participants),
    [text, participants],
  );
  return (
    <div
      className="
        flex min-w-0 flex-col gap-2 text-sm leading-normal wrap-anywhere
        whitespace-pre-wrap select-text
      "
    >
      <Markdown
        text={text}
        length={length}
        writing={writing}
        mentions={mentions}
      />
    </div>
  );
});

function ReplyWords({
  reply,
  participants,
}: {
  readonly reply: Reply;
  readonly participants: readonly Participant[] | undefined;
}) {
  const t = useT();
  const streaming = reply.state === "streaming";
  const length = usePacedLength(
    reply.text,
    (streaming || reply.state === "done") && !reply.beforeStep,
    false,
    !streaming,
  );
  return (
    <>
      {reply.text.trim() === "" && streaming ? (
        <span role="status" className="text-xs text-muted-foreground">
          {t("chat.activity.replying")}
        </span>
      ) : (
        <Words
          text={reply.text}
          length={length}
          writing={streaming}
          participants={participants}
        />
      )}
      {reply.state === "failed" ? (
        <p
          role="alert"
          className="flex items-start gap-2 text-sm text-destructive"
        >
          <CircleAlert aria-hidden="true" className="size-4 shrink-0" />
          <span>
            {t("chat.reply.failed")} · {replyErrorMessage(reply.code)}
          </span>
        </p>
      ) : null}
    </>
  );
}

function Message({
  item,
  engine,
  bot,
  participants,
  pending,
}: {
  readonly item: TranscriptItem;
  readonly engine: Engine;
  readonly bot: Bot;
  readonly participants: readonly Participant[] | undefined;
  readonly pending: PendingSend | undefined;
}) {
  const t = useT();
  const mine = item.type === "user" || item.type === "import_user";
  const speaker = engine.bots.find(({ id }) => BigInt(id) === item.botId);
  const name = mine
    ? actorName(item.actorId, engine)
    : (participants?.find(({ id }) => BigInt(id) === item.botId)?.label ??
      speaker?.name ??
      (BigInt(bot.id) === item.botId ? bot.name : t("chat.bot.unknown")));
  const time = item.type === "reply" ? item.endedAtMs : item.createdAtMs;
  const images = item.type === "reply" ? 0 : item.images;
  const files = item.type === "user" ? item.files : 0;
  return (
    <Entry
      name={name}
      mine={mine}
      avatar={
        mine ? (
          <UserRound className="size-4 text-muted-foreground" />
        ) : (
          <BotAvatar
            name={speaker?.name ?? name}
            botId={speaker?.id}
            size="tile"
            mood={
              item.type === "reply" && item.state === "streaming"
                ? "thinking"
                : "idle"
            }
          />
        )
      }
      state={
        pending?.state === "failed" ? (
          <NotSent
            problem={pending.problem}
            online={
              engine.status === "online" && engine.retrySend !== undefined
            }
            onRetry={() => {
              void engine.retrySend?.(pending.id);
            }}
          />
        ) : pending !== undefined ? (
          <Sending since={pending.sentAtMs} />
        ) : time > 0 ? (
          <MessageTime time={time} mine={false} />
        ) : null
      }
    >
      {item.type === "reply" ? (
        <ReplyWords reply={item} participants={participants} />
      ) : (
        <Words text={item.text} participants={participants} />
      )}
      {images > 0 || files > 0 ? (
        <span className="text-xs text-muted-foreground">
          {attachmentsLabel(images, files, t)}
        </span>
      ) : null}
      {pending?.state === "failed" && pending.problem !== null ? (
        <p className="text-xs text-muted-foreground">{pending.problem}</p>
      ) : null}
      {item.type === "reply" && item.state === "stopped" ? (
        <p className="flex items-center gap-2 text-xs text-muted-foreground">
          <CircleStop aria-hidden="true" className="size-4" />
          {t(
            item.actorId === engine.deviceId
              ? "chat.reply.stopped"
              : "chat.reply.stoppedElsewhere",
          )}
        </p>
      ) : null}
    </Entry>
  );
}

function Transcript({
  engine,
  bot,
  participants,
  items,
  pending,
  first,
  history,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  readonly participants: readonly Participant[] | undefined;
  readonly items: readonly TranscriptItem[];
  readonly pending: readonly PendingSend[];
  readonly first: FirstMessage | null;
  readonly history?: ChatHistoryWindow;
}) {
  const t = useT();
  const [kept] = useState(() => new Kept<readonly string[]>());
  const older =
    history?.older === true ||
    history?.failed === "older" ||
    history?.loading === "older";
  const newer = history?.newer === true;
  const keys = useMemo(
    () =>
      kept.of([
        ...(older ? ["older"] : []),
        ...(first === null ? [] : ["first"]),
        ...items.map(({ key }) => key),
        ...(newer ? ["newer"] : []),
      ]),
    [kept, older, newer, items, first],
  );
  const writing = items.some(
    (item) => item.type === "reply" && item.state === "streaming",
  );
  const { scroller, content, list, onScroll, jumpToLatest } = useMessageLog({
    chat: bot.sessionId,
    keys,
    blank: keys.length === 0,
    pin: !newer,
    goal: null,
    linkedKey: null,
    writing,
    glides: true,
    joining: false,
    showEarlier: () => {
      history?.loadOlder("fill");
    },
  });
  return (
    <div
      role="log"
      tabIndex={0}
      aria-label={t("chat.log.ofBot", { name: bot.name })}
      aria-live="polite"
      ref={scroller}
      onScroll={onScroll}
      className="
        relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-6
        focus-visible:inset-ring-2 focus-visible:inset-ring-ring
        focus-visible:outline-none
      "
    >
      <div ref={content} className="mx-auto w-full thread-width py-8">
        <ol ref={list} className="flex flex-col gap-8">
          {older ? (
            <li className="text-center">
              <Button
                variant="ghost"
                size="sm"
                disabled={
                  history.loading !== null || engine.status !== "online"
                }
                onClick={() => {
                  history.loadOlder();
                }}
              >
                {t(
                  history.loading === "older"
                    ? "chat.log.earlier.loading"
                    : history.failed === "older"
                      ? "chat.log.earlier.retry"
                      : "chat.log.earlier.load",
                )}
              </Button>
            </li>
          ) : null}
          {first === null ? null : (
            <Entry
              mine
              name={t("chat.actor.you")}
              avatar={<UserRound className="size-4 text-muted-foreground" />}
              state={<Sending since={first.sentAtMs} />}
            >
              <Words text={first.text} participants={participants} />
              {first.images.length > 0 || first.files.length > 0 ? (
                <span className="text-xs text-muted-foreground">
                  {attachmentsLabel(first.images.length, first.files.length, t)}
                </span>
              ) : null}
            </Entry>
          )}
          {items.map((item) => (
            <Message
              key={engine.confirmed?.get(item.key) ?? item.key}
              item={item}
              engine={engine}
              bot={bot}
              participants={participants}
              pending={pending.find(({ id }) => id.toString() === item.key)}
            />
          ))}
          {newer ? (
            <li className="text-center">
              <Button
                variant="ghost"
                size="sm"
                disabled={
                  history.loading !== null || engine.status !== "online"
                }
                onClick={() => {
                  history.jumpToLatest();
                  jumpToLatest();
                }}
              >
                {t("chat.log.jump")}
              </Button>
            </li>
          ) : null}
        </ol>
      </div>
    </div>
  );
}
