import { Trash2 } from "lucide-react";
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { dateFormat, t, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  ConfirmButton,
  DetailPage,
  DialogExit,
  releaseStays,
  SettingsGroup,
  SettingsJumpContext,
  SettingsRow,
  SettingsSection,
  usePhoneLayout,
  useSecondPress,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { watch } from "../connection/changes";
import { useRead, type Read } from "../profile/useProfileRead";
import { ANSWERS_ID } from "../settings/botPanels";
import { LoadingRows } from "../settings/LoadingRows";
import { Announcer } from "../settings/McpPage";
import { OpenRow } from "../settings/OpenRow";
import { Problem } from "../settings/Problem";
import { stepBack } from "../shell/navigation";
import { forgetAnswers } from "./askingMode";
import { errorCode } from "./names";
import {
  answerText,
  forgetAnswer,
  listAnswers,
  type RememberedAnswer,
  type RememberedAnswers as Remembered,
} from "./rememberedAnswers";

/** How many show below the asking mode; the rest are on a page of their own. */
const SHOWN = 3;

const day = dateFormat({ month: "long", day: "numeric" });
const fullDay = dateFormat({ dateStyle: "long" });

/** A day of more than about ten months ago needs its year. */
const RECENT_MS = 300 * 24 * 60 * 60_000;

function whenText(savedAtMs: number): string {
  return Date.now() - savedAtMs < RECENT_MS
    ? day(savedAtMs)
    : fullDay(savedAtMs);
}

function failureOf(error: unknown): PlainKey {
  switch (errorCode(error)) {
    case "invalid":
      return "policies.asking.forget.refused";
    case "limited":
      return "policies.asking.forget.limited";
    default:
      return "policies.asking.forget.unreachable";
  }
}

/** What the bot remembers, read again whenever that changed anywhere. */
function useAnswers(
  engineKey: string,
  botId: number,
  most?: number,
): Read<Remembered> {
  const load = useCallback(
    () => listAnswers(engineKey, botId, most),
    [engineKey, botId, most],
  );
  const read = useRead(load, null);
  const { refresh } = read;
  useEffect(
    () => watch(engineKey, [RpcMethod.AI_ASKING_ANSWERS_LIST], refresh),
    [engineKey, refresh],
  );
  return read;
}

/** Forgets on its second press; see `useSecondPress`. */
function ForgetButton({
  question,
  disabled,
  onForget,
}: {
  readonly question: string;
  readonly disabled: boolean;
  readonly onForget: () => void;
}) {
  const { asking, props } = useSecondPress(onForget);
  const action = t("policies.asking.forget.one", { question });
  return (
    // As wide as the wider of its two looks, so that the text stays.
    <span className="flex w-16 shrink-0 justify-end">
      <Button
        {...props}
        variant={asking ? "destructive" : "ghost"}
        size={asking ? "sm" : "icon"}
        aria-label={asking ? t("ui.secondPress.of", { action }) : action}
        // Not `disabled`, which would drop the focus.
        aria-disabled={disabled || undefined}
      >
        {asking ? (
          t("ui.secondPress")
        ) : (
          <Trash2 aria-hidden="true" className="size-4 text-muted-foreground" />
        )}
      </Button>
    </span>
  );
}

/** Some of the answers, each with a button that forgets it. */
function AnswerList({
  engineKey,
  botId,
  answers,
  whole = false,
  onForgotten,
}: {
  readonly engineKey: string;
  readonly botId: number;
  readonly answers: readonly RememberedAnswer[];
  /** Shows all of a long answer. */
  readonly whole?: boolean;
  readonly onForgotten: () => void;
}) {
  const rows = useRef<HTMLUListElement>(null);
  /** Those being forgotten, and those that are, until they are read again. */
  const [asked, setAsked] = useState<ReadonlySet<string>>(new Set());
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [note, setNote] = useState<PlainKey | null>(null);
  const clamp = whole ? "" : "line-clamp-2";

  const forget = (id: string) => {
    if (asked.has(id)) return;
    setAsked((before) => new Set(before).add(id));
    setProblem(null);
    setNote(null);
    forgetAnswer(engineKey, botId, id).then(
      () => {
        // The button goes with its row, and the focus to the one after it.
        const row = rows.current?.querySelector(`[data-answer="${id}"]`);
        if (row?.contains(document.activeElement) === true) {
          (row.nextElementSibling ?? row.previousElementSibling)
            ?.querySelector("button")
            ?.focus({ preventScroll: true });
        }
        setGone((before) => new Set(before).add(id));
        setNote("policies.asking.forgotten");
        onForgotten();
      },
      (error: unknown) => {
        setAsked((before) => {
          const next = new Set(before);
          next.delete(id);
          return next;
        });
        setProblem(failureOf(error));
      },
    );
  };

  return (
    <>
      <ul ref={rows} aria-label={t("policies.asking.remembered")}>
        {answers
          .filter(({ id }) => !gone.has(id))
          .map(({ id, question, answer, savedAtMs }) => (
            <li
              key={id}
              data-answer={id}
              className="flex items-center gap-3 px-5 py-3"
            >
              <div
                className="
                  flex min-w-0 flex-1 flex-col gap-0.5 text-sm wrap-anywhere
                  select-text
                "
              >
                <span className={cn("text-xs text-muted-foreground", clamp)}>
                  <PlainText text={question} />
                </span>
                <span className={cn("font-medium text-foreground", clamp)}>
                  <PlainText text={answerText(answer)} />
                </span>
                <time
                  dateTime={new Date(savedAtMs).toISOString()}
                  className="text-xs text-muted-foreground"
                >
                  {whenText(savedAtMs)}
                </time>
              </div>
              <ForgetButton
                question={question}
                disabled={asked.has(id)}
                onForget={() => {
                  forget(id);
                }}
              />
            </li>
          ))}
      </ul>
      <p role="status" className="sr-only">
        {note === null ? "" : t(note)}
      </p>
      {problem === null ? null : (
        <div className="px-5 pb-3">
          <Problem>{t(problem)}</Problem>
        </div>
      )}
    </>
  );
}

/** Every answer on a page of its own. */
function AllAnswers({
  engineKey,
  botId,
  returnFocus,
  onClose,
}: {
  readonly engineKey: string;
  readonly botId: number;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
}) {
  const { data, failure, refresh } = useAnswers(engineKey, botId);
  return (
    <DetailPage
      title={t("policies.asking.remembered")}
      description={t("policies.asking.remembered.hint")}
      returnFocus={returnFocus}
      onClose={onClose}
    >
      <SettingsSection busy={data === undefined && failure === null}>
        <SettingsGroup>
          {data === undefined ? (
            failure === null ? (
              <LoadingRows>{t("common.loading")}</LoadingRows>
            ) : null
          ) : data.answers.length === 0 ? (
            <SettingsRow
              label={t("policies.asking.remembered.none")}
              control={null}
            />
          ) : (
            <AnswerList
              engineKey={engineKey}
              botId={botId}
              answers={data.answers}
              whole
              onForgotten={refresh}
            />
          )}
        </SettingsGroup>
        <Problem onRetry={refresh}>
          {failure === null ? null : t("policies.asking.remembered.failed")}
        </Problem>
      </SettingsSection>
    </DetailPage>
  );
}

/**
 * Whether the page with all answers is open, which the address of the bot's
 * settings says, and elsewhere this component itself.
 */
function useAllOpen() {
  const jumps = useContext(SettingsJumpContext);
  const phone = usePhoneLayout();
  const [own, setOwn] = useState(false);
  /** Opened here, so the step before in history is the list. */
  const stepped = useRef(false);
  const open = jumps === null ? own : jumps.target?.id === ANSWERS_ID;
  return {
    open,
    show: () => {
      stepped.current = phone;
      if (jumps === null) setOwn(true);
      else jumps.name(ANSWERS_ID);
    },
    close: () => {
      if (jumps === null) setOwn(false);
      else if (stepped.current) {
        stepped.current = false;
        releaseStays();
        stepBack();
      } else jumps.name(null);
    },
  };
}

/**
 * The answers a bot remembers: the newest ones, to forget one by one, the way
 * to the others, and forgetting them all.
 */
export function RememberedAnswers({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const { data, failure, refresh } = useAnswers(engineKey, botId, SHOWN);
  const all = useAllOpen();
  const allButton = useRef<HTMLButtonElement>(null);
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const forgetAll = () => {
    setState("busy");
    setProblem(null);
    forgetAnswers(engineKey, botId).then(
      () => {
        setState("done");
        refresh();
      },
      (error: unknown) => {
        setState("idle");
        setProblem(failureOf(error));
      },
    );
  };
  const some = data !== undefined && data.total > 0;
  return (
    <SettingsSection
      title={t("policies.asking.remembered")}
      busy={data === undefined && failure === null}
      action={
        some ? (
          <ConfirmButton
            variant="ghost"
            size="sm"
            disabled={state === "busy"}
            onConfirm={forgetAll}
          >
            {t("policies.asking.forget.all")}
          </ConfirmButton>
        ) : undefined
      }
      description={t("policies.asking.remembered.hint")}
    >
      <SettingsGroup>
        {data === undefined ? (
          failure === null ? (
            <LoadingRows>{t("common.loading")}</LoadingRows>
          ) : null
        ) : data.total === 0 ? (
          <SettingsRow
            label={t("policies.asking.remembered.none")}
            control={null}
          />
        ) : (
          <>
            <AnswerList
              engineKey={engineKey}
              botId={botId}
              answers={data.answers}
              onForgotten={refresh}
            />
            {data.total > SHOWN ? (
              <OpenRow
                ref={allButton}
                label={t("policies.asking.remembered.all")}
                value={t("policies.asking.remembered.count", {
                  count: data.total,
                })}
                onOpen={all.show}
              />
            ) : null}
          </>
        )}
      </SettingsGroup>
      <Announcer
        note={
          state === "idle"
            ? null
            : t(
                state === "busy"
                  ? "policies.asking.forgetting"
                  : "policies.asking.forgotten",
              )
        }
      />
      <Problem onRetry={problem === null ? refresh : undefined}>
        {problem !== null
          ? t(problem)
          : failure !== null
            ? t("policies.asking.remembered.failed")
            : null}
      </Problem>
      <DialogExit>
        {all.open ? (
          <AllAnswers
            engineKey={engineKey}
            botId={botId}
            returnFocus={allButton}
            onClose={all.close}
          />
        ) : null}
      </DialogExit>
    </SettingsSection>
  );
}
