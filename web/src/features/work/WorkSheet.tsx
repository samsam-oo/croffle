import {
  ChevronLeft,
  ChevronRight,
  ChevronsDown,
  Maximize2,
  X,
} from "lucide-react";
import { useState, type ReactNode, type RefObject } from "react";

import { useT } from "../../i18n";
import {
  BottomSheetContent,
  Button,
  detailContentProps,
  Dialog,
  DialogClose,
  DialogDescription,
  DialogTitle,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { StopButton, StopProblem } from "../jobs/JobButtons";
import { JobIcon } from "../jobs/JobIcon";
import { LogBody } from "../jobs/JobLogs";
import { hasEnded } from "../jobs/jobs";
import { JobTime } from "../jobs/JobTime";
import { useJobLog } from "../jobs/useJobLog";
import { useStopJob } from "../jobs/useJobs";
import { FileEdits, OutputLines, usePlaced } from "./FileView";
import { useFront, useWorkHere } from "./useWork";
import { useWorkDetail } from "./useWorkDetail";
import type { Front, Tab } from "./views";
import { useWorkActing, WorkContent, WorkHeading } from "./WorkContent";
import { Counts, WorkIcon } from "./WorkIcon";
import { splitPath } from "./work";
import { WorkList } from "./WorkList";

/** The top of the sheet, which pulls it up and down like its handle. */
function Head({
  full,
  onFull,
  children,
}: {
  readonly full: boolean;
  readonly onFull: (full: boolean) => void;
  readonly children: ReactNode;
}) {
  const t = useT();
  const Size = full ? ChevronsDown : Maximize2;
  return (
    <div
      data-sheet-grip=""
      className="
        flex shrink-0 items-center border-b border-border pr-2 pb-2 pl-4
      "
    >
      {children}
      <Button
        variant="ghost"
        size="icon"
        aria-label={t(full ? "work.half" : "work.full")}
        className="ml-auto"
        onClick={() => {
          onFull(!full);
        }}
      >
        <Size aria-hidden="true" className="size-5" />
      </Button>
      <DialogClose asChild>
        <Button variant="ghost" size="icon" aria-label={t("common.close")}>
          <X aria-hidden="true" className="size-5" />
        </Button>
      </DialogClose>
    </div>
  );
}

/** One session, by itself: another is opened from the chat. */
function WorkPage({
  chat,
  id,
  full,
  onFull,
  onShow,
  onDecided,
}: {
  readonly chat: bigint;
  readonly id: number;
  readonly full: boolean;
  readonly onFull: (full: boolean) => void;
  readonly onShow: (front: Front) => void;
  readonly onDecided: () => void;
}) {
  const t = useT();
  const { store } = useWorkHere();
  const state = useWorkDetail(id);
  const acting = useWorkActing(state);
  const work = state.detail?.work ?? store.work(id);
  return (
    <>
      <Head full={full} onFull={onFull}>
        {work === undefined ? (
          <DialogTitle className="text-base">{t("work.title")}</DialogTitle>
        ) : (
          <WorkHeading
            work={work}
            title={(name) => (
              <DialogTitle className="truncate text-base">{name}</DialogTitle>
            )}
          />
        )}
      </Head>
      <div className="flex min-h-0 flex-1 flex-col safe-bottom">
        <WorkContent
          chat={chat}
          state={state}
          acting={acting}
          half={!full}
          stop
          onMore={() => {
            onFull(true);
          }}
          onOpen={onShow}
          onDecided={onDecided}
        />
      </div>
    </>
  );
}

/** The top of what takes the whole sheet, with the way back to the session. */
function BackHead({
  title,
  detail,
  end,
  onBack,
}: {
  readonly title: string;
  readonly detail: string;
  readonly end?: ReactNode;
  readonly onBack: () => void;
}) {
  const t = useT();
  return (
    <div
      className="
        flex shrink-0 items-center gap-2 border-b border-border pr-4 pb-2 pl-2
      "
    >
      <Button
        variant="ghost"
        size="icon"
        aria-label={t("work.back")}
        onClick={onBack}
      >
        <ChevronLeft aria-hidden="true" className="size-5" />
      </Button>
      <div className="min-w-0 flex-1">
        <DialogTitle className="truncate font-mono text-base">
          <PlainText text={title} />
        </DialogTitle>
        {detail === "" ? null : (
          <p className="truncate font-mono text-xs text-muted-foreground">
            <PlainText text={detail} />
          </p>
        )}
      </div>
      {end}
    </div>
  );
}

/**
 * While the session waits, the way back to where its request is shown whole:
 * nothing is decided next to a file.
 */
function WaitingBar({
  workId,
  onBack,
}: {
  readonly workId: number;
  readonly onBack: () => void;
}) {
  const t = useT();
  const { store } = useWorkHere();
  const work = store.work(workId);
  return work?.needsUser !== true ? null : (
    <div
      className="
        flex items-center gap-2 rounded-xl bg-warning/15 py-1 pr-1 pl-3 text-sm
      "
    >
      <WorkIcon state={work.state} />
      <span className="min-w-0 flex-1 truncate font-medium text-warning">
        {t(
          work.state === "question"
            ? "work.state.question"
            : "work.state.approval",
        )}
      </span>
      <Button size="sm" onClick={onBack}>
        {t(work.state === "question" ? "work.seeQuestion" : "work.seeRequest")}
      </Button>
    </div>
  );
}

/** One changed file as a whole, with the ways to the others. */
function FilePage({
  tab,
  onShow,
}: {
  readonly tab: Extract<Tab, { kind: "file" }>;
  readonly onShow: (front: Front) => void;
}) {
  const t = useT();
  const placed = usePlaced(tab.id, tab.file);
  const { name, dir } = splitPath(tab.file, tab.folder);
  const back = () => {
    onShow({ kind: "work", id: tab.id });
  };
  const step = (by: 1 | -1) => {
    const next = placed.files[placed.index + by];
    return placed.index < 0 || next === undefined
      ? undefined
      : () => {
          onShow({ ...tab, file: next.file });
        };
  };
  const [before, after] = [step(-1), step(1)];
  return (
    <>
      <BackHead
        title={name}
        detail={dir}
        end={
          placed.file === null ? null : (
            <Counts added={placed.file.added} removed={placed.file.removed} />
          )
        }
        onBack={back}
      />
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <FileEdits key={tab.file} workId={tab.id} placed={placed} name={name} />
      </div>
      <div
        className="
          flex shrink-0 flex-col gap-2 border-t border-border px-3 pt-2
          safe-bottom
        "
      >
        {placed.file === null || placed.files.length < 2 ? null : (
          <div className="flex items-center justify-between gap-2">
            <Button
              variant="outline"
              disabled={before === undefined}
              onClick={before}
            >
              <ChevronLeft aria-hidden="true" className="size-4" />
              {t("work.previousFile")}
            </Button>
            <span className="text-sm text-muted-foreground tabular-nums">
              {t("work.place", {
                number: placed.index + 1,
                all: placed.files.length,
              })}
              {placed.state.more ? "+" : null}
            </span>
            <Button
              variant="outline"
              disabled={after === undefined}
              onClick={after}
            >
              {t("work.nextFile")}
              <ChevronRight aria-hidden="true" className="size-4" />
            </Button>
          </div>
        )}
        <WaitingBar workId={tab.id} onBack={back} />
      </div>
    </>
  );
}

function OutputPage({
  tab,
  onShow,
}: {
  readonly tab: Extract<Tab, { kind: "output" }>;
  readonly onShow: (front: Front) => void;
}) {
  const t = useT();
  const back = () => {
    onShow({ kind: "work", id: tab.id });
  };
  return (
    <>
      <BackHead title={tab.title} detail={t("jobs.log.output")} onBack={back} />
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <OutputLines key={tab.step} workId={tab.id} step={tab.step} />
      </div>
      <div className="shrink-0 px-3 pt-2 safe-bottom">
        <WaitingBar workId={tab.id} onBack={back} />
      </div>
    </>
  );
}

/** A background command with what it wrote, as its log has it. */
function JobPage({
  id,
  full,
  onFull,
}: {
  readonly id: number;
  readonly full: boolean;
  readonly onFull: (full: boolean) => void;
}) {
  const t = useT();
  const { job, log, problem, retry } = useJobLog(id);
  const stopping = useStopJob({ id, state: job?.state ?? "lost" });
  const name = job?.name ?? t("jobs.unnamed", { id: String(id) });
  const over = job === undefined || hasEnded(job.state);
  return (
    <>
      <Head full={full} onFull={onFull}>
        <div className="flex min-w-0 flex-1 items-center gap-3">
          <JobIcon state={job?.state ?? "lost"} className="size-5" />
          <div className="min-w-0 flex-1">
            <DialogTitle className="truncate text-base">
              <PlainText text={name} />
            </DialogTitle>
            <p className="truncate text-xs text-muted-foreground">
              {t("work.job")}
              {job === undefined ? null : (
                <>
                  {" · "}
                  <JobTime job={job} />
                </>
              )}
            </p>
          </div>
        </div>
      </Head>
      <div
        data-full={full || undefined}
        className="
          min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 py-3 job-page
        "
      >
        <LogBody log={log} problem={problem} onRetry={retry} />
      </div>
      <div className="flex shrink-0 flex-col gap-2 px-3 pt-2 safe-bottom">
        <StopProblem failed={stopping.failed} />
        {over ? null : <StopButton name={name} stopping={stopping} size="md" />}
      </div>
    </>
  );
}

/**
 * On a narrow screen, what of the work is open over the chat: half way up at
 * first, so that the chat stays in mind, and pulled up over all of it. One
 * session at a time; a file or an output of it takes the whole sheet.
 */
export function WorkSheet({
  chat,
  visible,
  opener,
}: {
  readonly chat: bigint;
  /** The chat is in sight, and the screen is narrow. */
  readonly visible: boolean;
  readonly opener: RefObject<HTMLElement | null>;
}) {
  const t = useT();
  const { store, views } = useWorkHere();
  const front = useFront(chat);
  const [raised, setFull] = useState(false);
  const open = visible && front !== null;
  // Each opening starts half way up.
  const [was, setWas] = useState(open);
  if (was !== open) {
    setWas(open);
    if (open) setFull(false);
  }
  const whole = front?.kind === "file" || front?.kind === "output";
  const full = raised || whole;
  const show = (next: Front | null) => {
    if (next?.kind === "file" || next?.kind === "output") setFull(true);
    views.show(chat, next);
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) show(null);
      }}
    >
      <BottomSheetContent
        {...detailContentProps(opener, undefined)}
        // Its cards stand a step above it, as in the chat.
        className="bg-background"
        stops={{
          full,
          onFull: (next) => {
            // Half of a file is the session it is of.
            if (!next && whole) show({ kind: "work", id: front.id });
            setFull(next);
          },
        }}
      >
        <DialogDescription className="sr-only">
          {t("work.description")}
        </DialogDescription>
        {front === null ? null : front.kind === "work" ? (
          <WorkPage
            key={front.id}
            chat={chat}
            id={front.id}
            full={full}
            onFull={setFull}
            onShow={show}
            onDecided={() => {
              const next = store
                .chat(Number(chat))
                .find(({ id, needsUser }) => needsUser && id !== front.id);
              show(next === undefined ? null : { kind: "work", id: next.id });
            }}
          />
        ) : front.kind === "file" ? (
          <FilePage tab={front} onShow={show} />
        ) : front.kind === "output" ? (
          <OutputPage tab={front} onShow={show} />
        ) : front.kind === "job" ? (
          <JobPage key={front.id} id={front.id} full={full} onFull={setFull} />
        ) : (
          <>
            <Head full={full} onFull={setFull}>
              <DialogTitle className="text-base">{t("work.all")}</DialogTitle>
            </Head>
            <div className="flex min-h-0 flex-1 flex-col safe-bottom">
              <WorkList
                chat={chat}
                tabs={NO_TABS}
                front={null}
                onOpen={show}
                onJob={(id) => {
                  show({ kind: "job", id });
                }}
              />
            </div>
          </>
        )}
      </BottomSheetContent>
    </Dialog>
  );
}

const NO_TABS: readonly Tab[] = [];
