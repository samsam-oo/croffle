import { useLayoutEffect, useRef, useState } from "react";

import { t, tx } from "../../i18n";
import { Button, focusQuietly, highlightOnce, Textarea } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import {
  ApprovalFrame,
  Caution,
  ExactText,
  HIDDEN_CHARACTERS,
} from "../chat/ApprovalFrame";
import { withChatTitles } from "../chat/chatReferences";
import { PlainText } from "../chat/PlainText";
import { attachmentsLabel, reveal } from "../chat/text";
import { Audience, Speaker } from "./Conversation";
import { roomBotLabel, roomBotPhotoId } from "./roomMentions";
import {
  bytes,
  MAX_POST_BYTES,
  isDirectReview,
  ownRoomBot,
  type Local,
  type Pending,
  type RoomProps,
} from "./types";

/** Use the same scope for rendering a private request and marking it read. */
export function pendingForBot(local: Local, item: Pending, botId?: number) {
  if (item.room !== local.room.id || local.room.status !== "active")
    return false;
  const bot = ownRoomBot(local, item.target_bot);
  return (
    bot !== undefined &&
    (botId === undefined || (bot.id ?? local.bot_id) === botId)
  );
}

/** The complete proposed disclosure should be visible, including hidden characters. */
function ReviewField({
  label,
  value,
  change,
  disabled,
  error,
}: {
  readonly label: string;
  readonly value: string;
  readonly change: (value: string) => void;
  readonly disabled: boolean;
  readonly error: string | null;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <label className="flex min-w-0 flex-col gap-1 text-sm font-medium">
        {label}
        <Textarea
          className="max-h-max bg-background font-normal"
          autoComplete="off"
          maxLength={MAX_POST_BYTES + 1}
          readOnly={disabled}
          rows={2}
          value={value}
          aria-invalid={error !== null}
          onChange={(event) => {
            change(event.currentTarget.value);
          }}
        />
      </label>
      {error === null ? null : (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {reveal(value, true).some((part) => part.hidden) ? (
        <>
          <Caution>{HIDDEN_CHARACTERS}</Caution>
          <ExactText>{value}</ExactText>
        </>
      ) : null}
    </div>
  );
}

type Mode = "bot" | "direct";

/** A decision belongs to one confirmed question, even while the snapshot refreshes. */
function Question({
  local,
  item,
  bot,
  run,
  busy,
  selected,
}: Omit<RoomProps, "pending"> & {
  readonly selected: boolean;
  readonly item: Pending;
  readonly bot: string;
}) {
  const card = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (selected && card.current !== null) {
      focusQuietly(card.current);
      highlightOnce(card.current);
      if (typeof card.current.scrollIntoView === "function")
        card.current.scrollIntoView({ block: "start" });
    }
  }, [selected]);
  const [mode, setMode] = useState<Mode>("bot");
  const [reply, setReply] = useState(item.draft);
  const [direct, setDirect] = useState("");
  const [step, setStep] = useState<"editing" | "saving" | "saved">("editing");
  const directReview = isDirectReview(local);
  const locked = busy || step !== "editing";
  const text = mode === "direct" ? direct : reply;
  const long = bytes(text) > MAX_POST_BYTES;
  const invalid = text.trim() === "" || long;

  async function submit(decline: boolean) {
    const { request, room } = item;
    try {
      setStep("saving");
      await run({
        op: "resolve",
        room,
        request,
        action: decline ? "decline" : mode === "direct" ? "direct" : "once",
        text: decline ? "" : text,
      });
      setStep("saved");
    } catch {
      // The shell announces the error. Keep all edits private and available to retry.
      setStep("editing");
    }
  }

  if (step === "saved") return <p role="status">{t("people.review.saved")}</p>;
  const requester = (
    <Speaker
      local={local}
      author={item.requester}
      bot={item.via_bot}
      botId={item.author_bot}
    />
  );
  return (
    <ApprovalFrame
      ref={card}
      tone="waiting"
      icon={
        <BotAvatar
          name={bot}
          botId={roomBotPhotoId(local, local.me, item.target_bot)}
        />
      }
      title={tx("people.review.question", {
        bot: (
          <bdi>
            <PlainText text={bot} strict />
          </bdi>
        ),
      })}
      summary={
        <p className="text-sm wrap-anywhere text-muted-foreground">
          {directReview
            ? tx("people.review.shared", { who: requester })
            : tx("people.review.askedIn", {
                who: requester,
                room: (
                  <bdi>
                    <PlainText text={local.room.title} strict />
                  </bdi>
                ),
              })}
        </p>
      }
    >
      <blockquote className="text-base wrap-anywhere whitespace-pre-wrap">
        <PlainText
          text={
            withChatTitles(item.question) ||
            attachmentsLabel(
              item.attached?.images ?? 0,
              item.attached?.files.length ?? 0,
            )
          }
          strict
        />
      </blockquote>
      <Button
        className="self-start"
        size="sm"
        variant={mode === "bot" ? "outline" : "ghost"}
        disabled={locked}
        onClick={() => {
          setMode(mode === "bot" ? "direct" : "bot");
        }}
      >
        {t(
          mode === "bot" ? "people.review.direct" : "people.review.toBotReply",
        )}
      </Button>
      <Audience local={local} />
      <ReviewField
        key={mode}
        label={t(
          mode === "direct"
            ? directReview
              ? "people.review.yourReply"
              : "people.review.yourReplyAll"
            : directReview
              ? "people.review.botReply"
              : "people.review.botReplyAll",
        )}
        value={text}
        change={mode === "direct" ? setDirect : setReply}
        disabled={locked}
        error={long ? t("people.tooLong") : null}
      />
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button
          variant="ghost"
          disabled={locked}
          onClick={() => {
            void submit(true);
          }}
        >
          {t("people.decline")}
        </Button>
        <Button
          disabled={locked || invalid}
          onClick={() => {
            void submit(false);
          }}
        >
          {t(
            mode === "direct"
              ? "people.review.sendMine"
              : "people.review.allow",
          )}
        </Button>
      </div>
    </ApprovalFrame>
  );
}

export function Inbox({
  local,
  pending,
  run,
  busy,
  request,
}: RoomProps & { readonly request?: string | null }) {
  const { room, me } = local;
  const questions = pending.filter((item) => pendingForBot(local, item));
  if (questions.length === 0) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {t("people.review.none")}
      </p>
    );
  }
  return (
    <div className="flex min-w-0 flex-col gap-4">
      {questions.map((item) => (
        <Question
          key={`${room.id}:${item.request}`}
          local={local}
          bot={roomBotLabel(room.members, me, item.target_bot)}
          item={item}
          selected={item.request === request}
          run={run}
          busy={busy}
        />
      ))}
    </div>
  );
}
