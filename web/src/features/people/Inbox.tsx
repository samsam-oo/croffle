import { useLayoutEffect, useRef, useState } from "react";

import { Button, Checkbox, Textarea } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import {
  ApprovalFrame,
  Caution,
  ExactText,
  HIDDEN_CHARACTERS,
} from "../chat/ApprovalFrame";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import { Audience, Speaker } from "./Conversation";
import { roomBotLabel } from "./roomMentions";
import {
  bytes,
  isDirectReview,
  ownRoomBot,
  roomRules,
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
          maxLength={4097}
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

type Mode = "bot" | "instructions" | "direct";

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
    if (selected) {
      card.current?.focus({ preventScroll: true });
      if (typeof card.current?.scrollIntoView === "function")
        card.current.scrollIntoView({ block: "start" });
    }
  }, [selected]);
  const [mode, setMode] = useState<Mode>("bot");
  const [reply, setReply] = useState(item.draft);
  const [instructions, setInstructions] = useState("");
  const [direct, setDirect] = useState("");
  const [always, setAlways] = useState(false);
  const [rule, setRule] = useState(item.rule);
  const [step, setStep] = useState<"editing" | "drafting" | "saving" | "saved">(
    "editing",
  );
  const [previewed, setPreviewed] = useState(false);
  const directReview = isDirectReview(local);
  const locked = busy || step !== "editing";
  const saveRule = mode === "bot" && always;
  const text =
    mode === "instructions" ? instructions : mode === "direct" ? direct : reply;
  const long = bytes(text) > 4096;
  const existing = roomRules(local, item.target_bot);
  const ruleTooLong =
    saveRule &&
    bytes(rule) + (existing === "" ? 0 : bytes(existing) + 1) > 4096;
  const invalid =
    text.trim() === "" ||
    long ||
    (saveRule && (rule.trim() === "" || ruleTooLong));

  async function submit(decline: boolean) {
    const { request, room } = item;
    try {
      if (!decline && mode === "instructions") {
        setStep("drafting");
        const result = await run({
          op: "preview",
          room,
          request,
          text: instructions,
        });
        if (result.text !== undefined) {
          setReply(result.text);
          setMode("bot");
          setPreviewed(true);
          setAlways(false);
          card.current?.focus();
        }
        setStep("editing");
      } else {
        setStep("saving");
        await run({
          op: "resolve",
          room,
          request,
          action: decline
            ? "decline"
            : mode === "direct"
              ? "direct"
              : saveRule
                ? "always"
                : "once",
          text: decline ? "" : text,
          rule: !decline && saveRule ? rule : "",
        });
        setStep("saved");
      }
    } catch {
      // The shell announces the error. Keep all edits private and available to retry.
      setStep("editing");
    }
  }

  if (step === "saved") return <p role="status">Decision saved.</p>;
  return (
    <ApprovalFrame
      ref={card}
      tone="waiting"
      icon={<BotAvatar name={bot} />}
      title={
        <>
          <bdi>
            <PlainText text={bot} strict />
          </bdi>{" "}
          · How should I answer?
        </>
      }
      summary={
        <p className="text-sm wrap-anywhere text-muted-foreground">
          <Speaker
            local={local}
            author={item.requester}
            bot={item.via_bot}
            botId={item.author_bot}
          />{" "}
          {directReview ? (
            "shared this question for review."
          ) : (
            <>
              asked in{" "}
              <bdi>
                <PlainText text={local.room.title} strict />
              </bdi>
            </>
          )}
        </p>
      }
    >
      <blockquote className="text-base wrap-anywhere whitespace-pre-wrap">
        <PlainText text={item.question} strict />
      </blockquote>
      <p className="text-sm text-muted-foreground">
        {directReview
          ? "You can review this question, not the rest of the chat. Your edits stay private until you send a reply."
          : "Private review. Your edits stay here until you send a reply to everyone."}{" "}
        Declining shares no draft or explanation.
      </p>
      {mode === "bot" ? (
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="outline"
            disabled={locked}
            onClick={() => {
              setMode("instructions");
            }}
          >
            Give instructions
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={locked}
            onClick={() => {
              setMode("direct");
            }}
          >
            Answer directly
          </Button>
        </div>
      ) : (
        <Button
          className="self-start"
          size="sm"
          variant="ghost"
          disabled={locked}
          onClick={() => {
            setMode("bot");
          }}
        >
          Back to bot reply
        </Button>
      )}
      {mode === "instructions" ? (
        <p className="text-sm text-muted-foreground">
          Tell me what to say. Your AI provider sees the instructions. You’ll
          review the draft before anyone else sees the reply.
        </p>
      ) : (
        <Audience local={local} />
      )}
      {mode === "bot" && previewed ? (
        <p role="status" className="text-sm text-muted-foreground">
          Preview only. Edit the reply before sending.
        </p>
      ) : null}
      <ReviewField
        key={mode}
        label={
          mode === "instructions"
            ? "Private instructions"
            : mode === "direct"
              ? directReview
                ? "Your reply"
                : "Your reply to everyone"
              : directReview
                ? "Bot reply"
                : "Bot reply to everyone"
        }
        value={text}
        change={
          mode === "instructions"
            ? setInstructions
            : mode === "direct"
              ? setDirect
              : setReply
        }
        disabled={locked}
        error={long ? "Shorten this to 4,096 bytes or less." : null}
      />
      {mode === "bot" ? (
        <Checkbox
          label={
            directReview
              ? "Always allow in this chat"
              : "Always allow in this room"
          }
          checked={always}
          onCheckedChange={setAlways}
          disabled={locked}
        />
      ) : null}
      {saveRule ? (
        <>
          <p className="text-sm text-muted-foreground">
            <bdi>
              <PlainText text={bot} strict />
            </bdi>{" "}
            {directReview
              ? "will send this reply and follow the new rule only in this chat. It won’t apply to other bots."
              : "will send this reply and follow the new rule for everyone in this room, not just the person who asked."}{" "}
            The rule stays private.
          </p>
          <ReviewField
            label={
              directReview
                ? "Rule to add for this chat"
                : "Rule to add for this room"
            }
            value={rule}
            change={setRule}
            disabled={locked}
            error={
              ruleTooLong
                ? "Shorten the rule. All rules together must fit in 4,096 bytes."
                : null
            }
          />
        </>
      ) : null}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button
          variant="ghost"
          disabled={locked}
          onClick={() => {
            void submit(true);
          }}
        >
          Decline
        </Button>
        <Button
          disabled={locked || invalid}
          onClick={() => {
            void submit(false);
          }}
        >
          {mode === "instructions"
            ? step === "drafting"
              ? "Drafting…"
              : "Preview reply"
            : mode === "direct"
              ? "Send as myself"
              : saveRule
                ? "Allow always"
                : "Allow once"}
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
        No private questions waiting.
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
