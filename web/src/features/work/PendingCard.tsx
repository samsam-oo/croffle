import { MessageCircleQuestionMark } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { useT } from "../../i18n";
import { Badge, Button, Choice, cn, Textarea } from "../../ui";
import {
  ApprovalFrame,
  Caution,
  ExactText,
  HIDDEN_CHARACTERS,
} from "../chat/ApprovalFrame";
import { PlainText } from "../chat/PlainText";
import { reveal } from "../chat/text";
import { act } from "./api";
import type { Acting } from "./useAct";
import { useWorkHere } from "./useWork";
import {
  bytesOf,
  questionOf,
  requestOf,
  type Pending,
  type Question,
  type Work,
} from "./work";

/**
 * What a session wants to do, in full: the user decides only right below it.
 * `pinned`, a long request scrolls in itself, so that the buttons stay near.
 */
export function ApprovalCard({
  work,
  pending,
  pinned,
}: {
  readonly work: Work;
  readonly pending: Pending;
  readonly pinned: boolean;
}) {
  const t = useT();
  const frame = useRef<HTMLElement>(null);
  const { kind, tool, exact, note } = requestOf(pending);
  const what =
    kind === "start"
      ? t("work.ask.start")
      : kind === "command"
        ? t("work.ask.command")
        : tool === ""
          ? t("work.ask.tool")
          : t("work.ask.named", { tool });
  return (
    <ApprovalFrame
      ref={frame}
      title={t("work.state.approval")}
      tone="waiting"
      summary={
        <p className="text-sm wrap-anywhere text-muted-foreground">
          <span className="text-foreground">{what}</span>
          {work.node === null ? null : (
            <>
              {" · "}
              {t("work.onNode", { node: work.node })}
            </>
          )}
        </p>
      }
    >
      <ExactText compact={pinned}>{exact}</ExactText>
      {reveal(exact, true).some(({ hidden }) => hidden) ? (
        <Caution>{HIDDEN_CHARACTERS}</Caution>
      ) : null}
      {note === null ? null : (
        <p className="text-sm wrap-anywhere text-muted-foreground select-text">
          {work.agent}: <PlainText text={note} />
        </p>
      )}
    </ApprovalFrame>
  );
}

export function ApprovalButtons({
  work,
  pending,
  acting: { busy, run },
  onDecided,
}: {
  readonly work: Work;
  readonly pending: Pending;
  readonly acting: Acting;
  readonly onDecided: () => void;
}) {
  const t = useT();
  const { store, online } = useWorkHere();
  /** Until when a press may still be meant for the request before this. */
  const settling = useRef(0);
  useEffect(() => {
    const now = Date.now();
    settling.current = now - store.decidedAt < AFTER_MS ? now + DOUBLE_MS : 0;
  }, [store, pending.id]);
  const decide = (allow: boolean) => () => {
    if (Date.now() < settling.current) return;
    run(
      allow ? "approve" : "deny",
      () => act.decide(store.key, work.id, pending.id, allow),
      onDecided,
    );
  };
  return (
    <div className="grid grid-cols-2 gap-2">
      <Button
        variant="outline"
        className={cn(WIDE)}
        disabled={!online || busy !== null}
        aria-busy={busy === "deny" || undefined}
        onClick={decide(false)}
      >
        {t("work.deny")}
      </Button>
      <Button
        className={cn(WIDE)}
        disabled={!online || busy !== null}
        aria-busy={busy === "approve" || undefined}
        onClick={decide(true)}
      >
        {t("work.approve")}
      </Button>
    </div>
  );
}

/** A second press this soon belongs to the first. */
const DOUBLE_MS = 250;
/** A request shown this soon after a decision took the place of another. */
const AFTER_MS = 2000;

const WIDE = `
  min-w-0
  pointer-coarse:text-base
`;

/** The answer being given to one question. */
export interface Draft {
  readonly question: Question;
  /** The option chosen; its number of options stands for an own answer. */
  readonly chosen: number | null;
  readonly choose: (index: number) => void;
  readonly own: string;
  readonly write: (text: string) => void;
  /** What would be sent; empty where nothing is yet. */
  readonly answer: string;
  readonly tooLong: boolean;
}

/** The engine takes no longer answer, in bytes of UTF-8. */
const MAX_ANSWER = 4096;

export function useDraft(pending: Pending | null): Draft {
  const text = pending?.kind === "question" ? pending.text : "";
  const question = questionOf(text);
  const { options } = question;
  const first = options.findIndex(({ recommended }) => recommended);
  const fresh = {
    of: pending?.id,
    chosen: options.length === 0 ? 0 : first < 0 ? null : first,
    own: "",
  };
  const [kept, setKept] = useState(fresh);
  // Another question starts anew.
  const draft = kept.of === pending?.id ? kept : fresh;
  const answer =
    draft.chosen === null
      ? ""
      : (options[draft.chosen]?.answer ?? draft.own.trim());
  return {
    question,
    chosen: draft.chosen,
    own: draft.own,
    choose: (chosen) => {
      setKept({ ...draft, chosen });
    },
    write: (own) => {
      setKept({ ...draft, own, chosen: options.length });
    },
    answer,
    tooLong: bytesOf(answer) > MAX_ANSWER,
  };
}

/** A question only the user can settle, with what its agent offers. */
export function QuestionCard({
  draft: { question, chosen, own, choose, write, tooLong },
  pinned,
}: {
  readonly draft: Draft;
  readonly pinned: boolean;
}) {
  const t = useT();
  const name = useId();
  const titleId = useId();
  const ownAt = question.options.length;
  const field = (
    <div className="flex min-w-0 flex-col gap-1">
      <Textarea
        value={own}
        aria-label={t("work.ownAnswer")}
        aria-invalid={tooLong || undefined}
        placeholder={t("work.ownAnswer")}
        className="asking-text"
        onChange={(event) => {
          write(event.currentTarget.value);
        }}
      />
      {tooLong ? (
        <p role="alert" className="text-xs text-destructive">
          {t("work.tooLong")}
        </p>
      ) : null}
    </div>
  );
  return (
    <section
      aria-labelledby={titleId}
      className="
        flex min-w-0 flex-col gap-3 rounded-xl bg-surface-raised px-4 py-3
      "
    >
      <div className="flex items-start gap-3">
        <MessageCircleQuestionMark
          aria-hidden="true"
          className="size-5 shrink-0 text-waiting"
        />
        <h3
          id={titleId}
          className="
            min-w-0 text-base font-semibold wrap-anywhere whitespace-pre-wrap
            select-text
          "
        >
          <PlainText text={question.title} />
        </h3>
      </div>
      {question.options.length === 0 ? (
        field
      ) : (
        <div
          role="radiogroup"
          aria-labelledby={titleId}
          className={cn(
            "flex min-w-0 flex-col gap-2",
            pinned && "asking-options overflow-y-auto overscroll-contain",
          )}
        >
          {question.options.map(({ label, detail, recommended }, index) => (
            <Choice
              // Options never move; the position is their identity.
              key={index}
              type="radio"
              name={name}
              checked={chosen === index}
              onCheckedChange={() => {
                choose(index);
              }}
              label={<PlainText text={label} />}
              {...(detail === ""
                ? {}
                : { detail: <PlainText text={detail} /> })}
              {...(recommended
                ? {
                    badge: (
                      <Badge variant="secondary">{t("work.recommended")}</Badge>
                    ),
                  }
                : {})}
            />
          ))}
          <Choice
            type="radio"
            name={name}
            checked={chosen === ownAt}
            onCheckedChange={() => {
              choose(ownAt);
            }}
            label={t("work.ownAnswer")}
          />
          {chosen === ownAt ? field : null}
        </div>
      )}
    </section>
  );
}

export function QuestionButtons({
  work,
  pending,
  draft: { answer, tooLong },
  acting: { busy, run },
  onDecided,
}: {
  readonly work: Work;
  readonly pending: Pending;
  readonly draft: Draft;
  readonly acting: Acting;
  readonly onDecided: () => void;
}) {
  const t = useT();
  const { store, online, botName } = useWorkHere();
  const { key } = store;
  return (
    <div className="grid grid-cols-2 gap-2">
      <Button
        variant="outline"
        className={cn(WIDE)}
        disabled={!online || busy !== null}
        aria-busy={busy === "delegate" || undefined}
        onClick={() => {
          run(
            "delegate",
            () => act.delegate(key, work.id, pending.id),
            onDecided,
          );
        }}
      >
        <span className="truncate">
          {t("work.leaveToBot", { name: botName(work.botId) })}
        </span>
      </Button>
      <Button
        className={cn(WIDE)}
        disabled={!online || busy !== null || answer === "" || tooLong}
        aria-busy={busy === "answer" || undefined}
        onClick={() => {
          run(
            "answer",
            () => act.answer(key, work.id, pending.id, answer),
            onDecided,
          );
        }}
      >
        {t("work.sendAnswer")}
      </Button>
    </div>
  );
}
