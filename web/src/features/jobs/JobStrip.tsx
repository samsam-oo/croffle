import { ChevronDown, ChevronUp } from "lucide-react";
import { useId, useRef, useState, type ReactNode, type RefObject } from "react";

import { particle, tx, useT } from "../../i18n";
import {
  BottomSheetContent,
  Button,
  cn,
  detailContentProps,
  Dialog,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { useWide } from "../shell/useWide";
import { LogButton, StopButton, StopProblem } from "./JobButtons";
import { JobIcon } from "./JobIcon";
import { hasEnded, type Job } from "./jobs";
import { Elapsed, JobTime } from "./JobTime";
import { useChatJobs, useStopJob } from "./useJobs";

/** A command with its time and what can be done about it, on one line or two. */
function JobRow({
  job,
  bot,
  large,
}: {
  readonly job: Job;
  /** The bot it is of, where several may run some. */
  readonly bot: string | null;
  /** In the sheet of a phone. */
  readonly large: boolean;
}) {
  const t = useT();
  const stopping = useStopJob(job);
  const ended = hasEnded(job.state);
  const name = job.name ?? t("jobs.unnamed", { id: String(job.id) });
  return (
    <li
      className={cn(
        "flex flex-col justify-center",
        large ? "py-3" : "min-h-10 pr-3 pl-4",
      )}
    >
      <div className={cn("flex items-center", large ? "gap-3" : "gap-2")}>
        <JobIcon state={job.state} className={cn(large && "size-5")} />
        <span
          className={cn(
            "flex min-w-0 flex-1",
            large ? "flex-col" : "items-baseline gap-2 text-sm",
          )}
        >
          <span
            className={cn(
              large
                ? "line-clamp-2 text-lg leading-snug wrap-anywhere break-keep"
                : cn("truncate", ended && "text-muted-foreground"),
            )}
          >
            <PlainText text={name} />
          </span>
          <span
            className={cn(
              "flex text-muted-foreground",
              large ? "text-sm" : "shrink-0 text-xs",
            )}
          >
            {bot === null ? null : (
              <bdi className="max-w-24 truncate">
                <PlainText text={bot} />
              </bdi>
            )}
            <span className="shrink-0 whitespace-pre">
              {bot === null ? null : " · "}
              <JobTime job={job} />
            </span>
          </span>
        </span>
        <LogButton
          id={job.id}
          name={name}
          className={cn(large && "px-1 text-sm")}
        />
        {/* Hidden once it ended, so that the logs stay in line. */}
        <span className={cn("flex", ended && "invisible")}>
          <StopButton
            name={name}
            stopping={stopping}
            className={cn(
              large && ["text-sm", stopping.stopping ? "px-2" : "px-4"],
            )}
          />
        </span>
      </div>
      <StopProblem failed={stopping.failed} />
    </li>
  );
}

/** The list on a narrow screen, over the chat. */
function JobSheet({
  open,
  onOpenChange,
  bot,
  opener,
  children,
}: {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly bot: string | null;
  readonly opener: RefObject<HTMLElement | null>;
  readonly children: ReactNode;
}) {
  const t = useT();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <BottomSheetContent
        className="
          detail-sheet-height
          focus:outline-none
        "
        onDismiss={() => {
          onOpenChange(false);
        }}
        {...detailContentProps(opener, undefined)}
      >
        <div
          className="
            min-h-0 scroll-bottom overflow-y-auto overscroll-contain px-4 pt-2
          "
        >
          <DialogHeader>
            <DialogTitle>{t("jobs.title")}</DialogTitle>
            <DialogDescription>
              {bot === null
                ? t("jobs.keepTalkingGroup")
                : tx("jobs.keepTalking", {
                    name: <PlainText text={particle(bot, "과", "와")} />,
                  })}
            </DialogDescription>
          </DialogHeader>
          <ul className="flex flex-col pt-3">{children}</ul>
        </div>
      </BottomSheetContent>
    </Dialog>
  );
}

/**
 * Over the message field while background commands run in the chat: how many,
 * and the time of the one that has run longest. Pressed, it lists them with
 * those that ended since that one started, in place beside a mouse and in a
 * sheet on a narrow screen. Only the times render each second, and nothing of
 * it is announced. Beside a keyboard on a phone on its side there is no room
 * for it.
 */
export function JobStrip({
  sessionId,
  bot,
  nameOf,
  visible,
}: {
  readonly sessionId: bigint;
  /** The bot of a direct chat; null in a group, whose rows name theirs. */
  readonly bot: string | null;
  readonly nameOf: (botId: bigint) => string;
  /** The chat is in sight. */
  readonly visible: boolean;
}) {
  const t = useT();
  const wide = useWide();
  const listId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const jobs = useChatJobs(sessionId);
  const running = jobs.filter(({ state }) => !hasEnded(state));
  const [oldest] = running;
  if (open && (oldest === undefined || !visible)) {
    setOpen(false);
  }
  const listed =
    oldest === undefined
      ? []
      : [
          ...running,
          ...jobs
            .filter(
              ({ endedAtMs }) =>
                endedAtMs !== null && endedAtMs >= oldest.startedAtMs,
            )
            .sort((a, b) => Number(b.endedAtMs) - Number(a.endedAtMs)),
        ];
  const rows = listed.map((job) => (
    <JobRow
      key={job.id}
      job={job}
      // One in a direct chat is of a guest, unless it is the chat's own bot.
      bot={nameOf(job.botId) === bot ? null : nameOf(job.botId)}
      large={!wide}
    />
  ));
  const Chevron = open && wide ? ChevronDown : ChevronUp;
  return (
    <>
      {oldest === undefined ? null : (
        <section
          aria-label={t("jobs.title")}
          className="
            mx-auto mb-2 w-full thread-width shrink-0 rounded-xl
            bg-surface-sunken
            lg:rounded-lg
            chat-flat:hidden
          "
        >
          <Button
            ref={trigger}
            variant="ghost"
            size="sm"
            aria-expanded={open}
            {...(wide
              ? { "aria-controls": listId }
              : { "aria-haspopup": "dialog" as const })}
            onClick={() => {
              setOpen(!open);
            }}
            className="
              w-full justify-start gap-2 rounded-xl py-2 pr-3 pl-4 text-base
              text-foreground
              lg:rounded-lg lg:text-xs
            "
          >
            <JobIcon state="running" />
            <span className="min-w-0 truncate">
              {t("jobs.strip", { count: running.length })}
            </span>
            {/* Not part of the name, which would change each second. */}
            <span
              aria-hidden="true"
              className="ml-auto shrink-0 font-normal text-muted-foreground"
            >
              <Elapsed
                key={oldest.startedAtMs}
                startedAtMs={oldest.startedAtMs}
              />
            </span>
            <Chevron
              aria-hidden="true"
              className="my-0.5 size-4 shrink-0 text-muted-foreground"
            />
          </Button>
          {wide ? (
            <ul
              id={listId}
              hidden={!open}
              className="asking-options overflow-y-auto overscroll-contain pb-2"
            >
              {open ? rows : null}
            </ul>
          ) : null}
        </section>
      )}
      <JobSheet
        open={open && !wide}
        onOpenChange={setOpen}
        bot={bot}
        opener={trigger}
      >
        {rows}
      </JobSheet>
    </>
  );
}
