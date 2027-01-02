import { ChevronDown, ChevronRight } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { useT, type PlainKey } from "../../i18n";
import { Button, cn, ConfirmButton } from "../../ui";
import { nearEnd } from "../chat/followEnd";
import { PlainText } from "../chat/PlainText";
import { navigate } from "../shell/navigation";
import { act } from "./api";
import { FilesCard, FilesLine } from "./FilesCard";
import { InstructField } from "./InstructField";
import { Loading } from "./Lines";
import {
  ApprovalButtons,
  ApprovalCard,
  QuestionButtons,
  QuestionCard,
  useDraft,
} from "./PendingCard";
import { Timeline } from "./Timeline";
import { useAct, type Acting } from "./useAct";
import { useWorkHere } from "./useWork";
import type { DetailState } from "./useWorkDetail";
import type { Tab } from "./views";
import { stateWord, WorkIcon, WorkTime } from "./WorkIcon";
import { isOver, type Work, type WorkDetail } from "./work";

/** What a session is called, by whom and where it is done, and for how long. */
export function WorkHeading({
  work,
  title,
}: {
  readonly work: Work;
  /** The element that names what it is in. */
  readonly title: (name: ReactNode) => ReactNode;
}) {
  const word = stateWord(work.state);
  return (
    <div className="flex min-w-0 flex-1 items-center gap-3">
      <WorkIcon state={work.state} className="size-5" />
      <div className="flex min-w-0 flex-1 flex-col">
        {title(<PlainText text={work.title} />)}
        <p className="truncate text-xs text-muted-foreground">
          {work.agent}
          {work.node === null ? null : (
            <>
              {" · "}
              <PlainText text={work.node} />
            </>
          )}
          {" · "}
          {word === null ? null : `${word} · `}
          <WorkTime work={work} />
        </p>
      </div>
    </div>
  );
}

/** Stops it on the second press, as with a background command. */
export function StopWork({
  work,
  acting: { busy, run },
  className,
}: {
  readonly work: Work;
  readonly acting: Acting;
  readonly className?: string;
}) {
  const t = useT();
  const { store, online } = useWorkHere();
  const stopping = work.state === "stopping" || busy === "stop";
  return (
    <ConfirmButton
      variant="secondary"
      subject={stopping}
      disabled={!online}
      aria-disabled={stopping || undefined}
      aria-label={t(stopping ? "jobs.stoppingOf" : "jobs.stopOf", {
        name: work.title,
      })}
      onConfirm={() => {
        if (!stopping) run("stop", () => act.stop(store.key, work.id));
      }}
      className={cn(
        "aria-disabled:pointer-events-none aria-disabled:opacity-50",
        className,
      )}
    >
      {t(stopping ? "jobs.stopping" : "jobs.stop")}
    </ConfirmButton>
  );
}

/** What the bot handed over, in its own words. */
function TaskBox({ detail }: { readonly detail: WorkDetail }) {
  const t = useT();
  const [whole, setWhole] = useState(false);
  const long = detail.task.length > 300 || detail.task.split("\n").length > 4;
  return (
    <section className="rounded-xl bg-surface-sunken px-3 py-2">
      <h3 className="text-xs text-muted-foreground">{t("work.task")}</h3>
      <p
        className={cn(
          "text-sm wrap-anywhere whitespace-pre-wrap select-text",
          long && !whole && "line-clamp-4",
        )}
      >
        <PlainText text={detail.task} />
      </p>
      {long ? (
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={whole}
          className="-ml-3 font-normal"
          onClick={() => {
            setWhole(!whole);
          }}
        >
          {t(whole ? "work.fold" : "work.showAll")}
        </Button>
      ) : null}
    </section>
  );
}

/** The other chats the session belongs to, each a way there. */
function Links({
  detail: { links },
  chat,
}: {
  readonly detail: WorkDetail;
  readonly chat: bigint;
}) {
  const t = useT();
  const { chatTitle } = useWorkHere();
  const others = links
    .filter(({ id }) => BigInt(id) !== chat)
    .map(({ id }) => ({ id, title: chatTitle(id) }))
    .filter((one): one is { id: number; title: string } => one.title !== null);
  return others.length === 0 ? null : (
    <p className="flex min-w-0 flex-wrap items-center gap-x-1 text-sm">
      <span className="pl-3 text-muted-foreground">{t("work.links")}</span>
      {others.map(({ id, title }) => (
        <Button
          key={id}
          variant="ghost"
          size="sm"
          className="max-w-full min-w-0 text-foreground"
          onClick={() => {
            navigate("chat", String(id));
          }}
        >
          <span className="truncate">{title}</span>
        </Button>
      ))}
    </p>
  );
}

const ENDS: Readonly<Record<string, PlainKey>> = {
  login_required: "work.end.login",
  unsupported_node: "work.end.oldNode",
  adapter_missing: "work.end.noAgent",
  adapter_version: "work.end.version",
  adapter_crashed: "work.end.crashed",
  session_lost: "work.end.lost",
  link_lost: "work.end.lost",
  access_revoked: "work.end.access",
  worker_limit: "work.end.limit",
  invalid_folder: "work.end.folder",
  time_limit: "work.end.time",
  engine_restarted: "work.end.restarted",
  denied: "work.end.denied",
  request: "work.end.stopped",
};

/** How it ended, and what its agent said last. */
function Result({ detail: { work, result } }: { readonly detail: WorkDetail }) {
  const t = useT();
  const said = work.state === "done" ? (result ?? "").trim() : "";
  const [first = "", ...rest] = said.split("\n");
  // Its first line stands for a title where it is one.
  const titled = first !== "" && first.length <= 80 && rest.length > 0;
  const end = result === null ? undefined : ENDS[result];
  const text =
    work.state === "done"
      ? titled
        ? rest.join("\n").trim()
        : said
      : t(
          end ??
            (work.state === "stopped" ? "work.end.stopped" : "work.end.failed"),
        );
  return (
    <section className="flex gap-3 rounded-xl bg-surface-raised px-4 py-3">
      <WorkIcon state={work.state} className="size-5" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h3 className="text-base font-semibold wrap-anywhere select-text">
          {titled ? (
            <PlainText text={first.replace(/^#+\s*/u, "")} />
          ) : (
            (stateWord(work.state) ?? "")
          )}
        </h3>
        {text === "" ? null : (
          <p
            className="
              text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground
              select-text
            "
          >
            <PlainText text={text} />
          </p>
        )}
      </div>
    </section>
  );
}

/**
 * All of one session but its heading: what it did, and below that, always in
 * sight, what the user can do about it. `half`, on a phone, has only what
 * matters now; `onMore` then shows the rest.
 */
export function WorkContent({
  chat,
  state: { detail, problem, refresh, older },
  acting,
  half = false,
  stop = false,
  onMore,
  onOpen,
  onDecided,
}: {
  /** The chat it is shown with. */
  readonly chat: bigint;
  readonly state: DetailState;
  readonly acting: Acting;
  readonly half?: boolean;
  /** Has Stop beside the field, rather than in the heading. */
  readonly stop?: boolean;
  readonly onMore?: () => void;
  readonly onOpen: (tab: Tab) => void;
  /** The user decided or answered what it waited for. */
  readonly onDecided: () => void;
}) {
  const t = useT();
  const { store, online } = useWorkHere();
  const processId = useId();
  const draft = useDraft(detail?.pending ?? null);
  const [process, setProcess] = useState(false);
  /** As it was when the user decided: what it asked then is settled. */
  const [settled, setSettled] = useState<WorkDetail | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const work = detail?.work;
  const over = work !== undefined && isOver(work.state);
  const needs = work?.needsUser === true;
  const asking = needs ? (detail?.pending?.id ?? null) : null;
  const live = !over && !needs;
  /** At the end of what goes on, until the reader scrolls up. */
  const following = useRef(half);
  // What is asked is read from its first line on: nothing of it may be out of
  // sight above the buttons.
  useLayoutEffect(() => {
    if (asking !== null && scroller.current !== null) {
      scroller.current.scrollTop = 0;
    }
  }, [asking]);
  useLayoutEffect(() => {
    const element = scroller.current;
    if (element !== null && live && following.current) {
      element.scrollTop = element.scrollHeight;
    }
  }, [detail, live]);
  // The end was seen once this goes.
  useEffect(
    () =>
      work === undefined || !over
        ? undefined
        : () => {
            store.see(work);
          },
    [store, work, over],
  );

  if (detail === null || work === undefined) {
    return (
      <div className="p-3">
        {problem === "gone" ? (
          <p role="status" className="px-3 text-sm text-muted-foreground">
            {t("work.gone")}
          </p>
        ) : (
          <Loading failed={problem === "failed"} onRetry={refresh} />
        )}
      </div>
    );
  }
  const { pending } = detail;
  const asks = needs && pending !== null && detail !== settled;
  const decided = () => {
    setSettled(detail);
    store.settled(work.id);
    onDecided();
  };
  const allows = asks && pending.kind !== "question";
  const card = !asks ? null : allows ? (
    <ApprovalCard work={work} pending={pending} pinned={!half} />
  ) : (
    <QuestionCard draft={draft} pinned={!half} />
  );
  const timeline = <Timeline detail={detail} older={older} onOpen={onOpen} />;
  const fields = !needs && (work.canInstruct || (stop && !over));
  return (
    <>
      <div
        ref={scroller}
        onScroll={(event) => {
          following.current = nearEnd(event.currentTarget);
        }}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain"
      >
        <div className="mx-auto flex work-column flex-col gap-3 p-3">
          {problem === "failed" && online ? (
            <Loading failed onRetry={refresh} />
          ) : null}
          {half ? (
            <>
              {card}
              {over ? <Result detail={detail} /> : null}
              <FilesLine detail={detail} onPress={onMore ?? noop} />
              {asks ? null : over ? (
                <Button
                  variant="ghost"
                  onClick={onMore}
                  className="
                    w-full justify-start rounded-xl bg-surface-raised px-3
                    font-normal
                    hover:bg-accent
                    active:bg-accent
                  "
                >
                  {t("work.process")}
                  <ChevronRight
                    aria-hidden="true"
                    className="ml-auto size-4 shrink-0"
                  />
                </Button>
              ) : (
                timeline
              )}
            </>
          ) : (
            <>
              {over ? <Result detail={detail} /> : null}
              <TaskBox detail={detail} />
              <Links detail={detail} chat={chat} />
              <FilesCard detail={detail} onOpen={onOpen} />
              {over ? (
                <div className="flex min-w-0 flex-col">
                  <Button
                    variant="ghost"
                    aria-expanded={process}
                    aria-controls={processId}
                    onClick={() => {
                      setProcess(!process);
                    }}
                    className="self-start px-3 font-normal"
                  >
                    {t("work.process")}
                    {process ? (
                      <ChevronDown aria-hidden="true" className="size-4" />
                    ) : (
                      <ChevronRight aria-hidden="true" className="size-4" />
                    )}
                  </Button>
                  <div id={processId}>{process ? timeline : null}</div>
                </div>
              ) : (
                timeline
              )}
            </>
          )}
        </div>
      </div>
      {asks || fields || acting.problem !== null ? (
        <div className="shrink-0 border-t border-border">
          <div
            className="
              mx-auto flex work-column min-w-0 flex-col gap-2 px-3 py-2
            "
          >
            {half ? null : card}
            {acting.problem === null ? null : (
              <p role="alert" className="text-sm text-destructive">
                {t(acting.problem)}
              </p>
            )}
            {!asks ? null : allows ? (
              <ApprovalButtons
                work={work}
                pending={pending}
                acting={acting}
                onDecided={decided}
              />
            ) : (
              <QuestionButtons
                work={work}
                pending={pending}
                draft={draft}
                acting={acting}
                onDecided={decided}
              />
            )}
            {fields ? (
              <>
                {work.queued > 0 ? (
                  <p className="px-3 text-xs text-muted-foreground">
                    {t("work.queued", { count: work.queued })}
                  </p>
                ) : null}
                <div className="flex min-w-0 items-end gap-2">
                  {work.canInstruct ? (
                    <InstructField work={work} acting={acting} />
                  ) : null}
                  {stop && !over ? (
                    <StopWork
                      work={work}
                      acting={acting}
                      className={cn(!work.canInstruct && "flex-1")}
                    />
                  ) : null}
                </div>
              </>
            ) : null}
          </div>
        </div>
      ) : null}
    </>
  );
}

const noop = () => undefined;

/** The actions on a session whose detail is `state`, for its content. */
export function useWorkActing({ refresh }: DetailState): Acting {
  const { store } = useWorkHere();
  return useAct(() => {
    refresh();
    store.refresh();
  });
}
