import { ChevronRight, ShieldAlert } from "lucide-react";
import {
  useContext,
  useEffect,
  useRef,
  type MouseEvent,
  type ReactNode,
} from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { JobIcon } from "../jobs/JobIcon";
import { hasEnded, type Job } from "../jobs/jobs";
import { JobTime } from "../jobs/JobTime";
import { OpenLogContext, useChatJobs } from "../jobs/useJobs";
import { useWide } from "../shell/useWide";
import { useOutOfSight } from "./useOutOfSight";
import { useChatWorks, useWorkAccess } from "./useWork";
import { stateWord, WorkIcon, WorkTime } from "./WorkIcon";
import { WorkSheet } from "./WorkSheet";

/** One thing at work, by its name, and how far it is. */
function Chip({
  sight,
  icon,
  name,
  aside = null,
  end,
  waits = false,
  popup,
  onPress,
}: {
  readonly sight: string;
  readonly icon: ReactNode;
  readonly name: string;
  /** The bot it is of, where several may have some. */
  readonly aside?: string | null;
  readonly end: ReactNode;
  /** It waits for the user. */
  readonly waits?: boolean;
  readonly popup: boolean;
  readonly onPress: (event: MouseEvent<HTMLButtonElement>) => void;
}) {
  return (
    <li data-sight={sight} className="flex shrink-0">
      <Button
        variant="ghost"
        size="sm"
        title={name}
        aria-haspopup={popup ? "dialog" : undefined}
        onClick={onPress}
        className={cn(
          `
            gap-2 rounded-xl bg-surface-sunken px-3 text-sm text-foreground
            lg:rounded-lg lg:text-xs
          `,
          waits &&
            `
              bg-warning/10 inset-ring-2 inset-ring-warning/50
              hover:bg-warning/15
            `,
        )}
      >
        {icon}
        <span className="chip-name truncate">
          <PlainText text={name} />
        </span>
        {aside === null ? null : (
          <bdi className="max-w-24 truncate font-normal text-muted-foreground">
            <PlainText text={aside} />
          </bdi>
        )}
        <span
          className={cn(
            "font-normal",
            waits ? "text-warning" : "text-muted-foreground",
          )}
        >
          {end}
        </span>
      </Button>
    </li>
  );
}

/** What runs, oldest first, and what ended since the first of it began. */
function listedJobs(jobs: readonly Job[]): readonly Job[] {
  const running = jobs.filter(({ state }) => !hasEnded(state));
  const [oldest] = running;
  return oldest === undefined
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
}

/**
 * Over the message field while something is at work for the chat: its coding
 * sessions and background commands, one chip each in one row that scrolls
 * sideways. Those that wait for the user come first; while one of them is
 * scrolled away, their number stands at the left and opens the first. A session
 * that ended stays until it was looked at. Only the times render each second,
 * and nothing of it is announced. Beside a keyboard on a phone on its side
 * there is no room for it.
 */
export function WorkChips({
  sessionId,
  bot,
  nameOf,
  visible,
}: {
  readonly sessionId: bigint;
  /** The bot of a direct chat; null in a group, whose chips name theirs. */
  readonly bot: string | null;
  readonly nameOf: (botId: bigint) => string;
  /** The chat is in sight. */
  readonly visible: boolean;
}) {
  const t = useT();
  const wide = useWide();
  const access = useWorkAccess();
  const views = access?.views;
  const openLog = useContext(OpenLogContext);
  const works = useChatWorks(sessionId);
  const jobs = listedJobs(useChatJobs(sessionId));
  const row = useRef<HTMLUListElement>(null);
  const opener = useRef<HTMLButtonElement | null>(null);
  const waiting = works.filter(({ needsUser }) => needsUser);
  const away = useOutOfSight(
    row,
    waiting.map(({ id }) => `w:${String(id)}`).join(),
  );
  const missed = waiting.filter(({ id }) => away.has(`w:${String(id)}`));
  const narrow = !wide && visible;
  useEffect(() => {
    // Back in the chat later, nothing opens over it by itself.
    if (!wide && !visible) views?.show(sessionId, null);
  }, [views, sessionId, wide, visible]);

  const openWork = (id: number, from: HTMLButtonElement) => {
    opener.current = from;
    const tab = { kind: "work", id } as const;
    if (wide) views?.open(sessionId, tab);
    else views?.show(sessionId, tab);
  };
  const owner = (id: bigint) => {
    const name = nameOf(id);
    // One in a direct chat is of a guest, unless it is the chat's own bot.
    return name === bot ? null : name;
  };
  const [first] = missed;
  return (
    <>
      {works.length + jobs.length === 0 ? null : (
        <section
          aria-label={t("work.title")}
          className="
            mx-auto mb-2 flex w-full thread-width shrink-0 items-center gap-2
            chat-flat:hidden
          "
        >
          {first === undefined ? null : (
            <Button
              variant="ghost"
              size="sm"
              aria-label={t("work.missed", { count: missed.length })}
              aria-haspopup={wide ? undefined : "dialog"}
              onClick={(event) => {
                openWork(first.id, event.currentTarget);
              }}
              className="
                gap-1 rounded-xl bg-warning/15 px-3 text-sm text-warning
                inset-ring-2 inset-ring-warning/50
                hover:bg-warning/15 hover:text-warning
                lg:rounded-lg lg:text-xs
              "
            >
              <ShieldAlert aria-hidden="true" className="size-4" />
              {missed.length}
            </Button>
          )}
          <ul ref={row} className="flex min-w-0 flex-1 chip-row gap-2">
            {works.map((work) => (
              <Chip
                key={work.id}
                sight={`w:${String(work.id)}`}
                icon={<WorkIcon state={work.state} />}
                name={work.title}
                aside={owner(BigInt(work.botId))}
                end={stateWord(work.state) ?? <WorkTime work={work} />}
                waits={work.needsUser}
                popup={!wide}
                onPress={(event) => {
                  openWork(work.id, event.currentTarget);
                }}
              />
            ))}
            {jobs.map((job) => (
              <Chip
                key={`job:${String(job.id)}`}
                sight={`j:${String(job.id)}`}
                icon={<JobIcon state={job.state} />}
                name={job.name ?? t("jobs.unnamed", { id: String(job.id) })}
                aside={owner(job.botId)}
                end={<JobTime job={job} />}
                popup
                onPress={(event) => {
                  const from = event.currentTarget;
                  if (wide || views === undefined) {
                    openLog(job.id, from);
                    return;
                  }
                  opener.current = from;
                  views.show(sessionId, { kind: "job", id: job.id });
                }}
              />
            ))}
            {views === undefined ? null : (
              <li className="flex shrink-0">
                <Button
                  variant="ghost"
                  size="sm"
                  aria-haspopup={wide ? undefined : "dialog"}
                  onClick={(event) => {
                    opener.current = event.currentTarget;
                    views.show(sessionId, { kind: "list", over: null });
                  }}
                  className="
                    rounded-xl px-3 text-sm
                    lg:rounded-lg lg:text-xs
                  "
                >
                  {t("work.all")}
                  <ChevronRight aria-hidden="true" className="size-4" />
                </Button>
              </li>
            )}
          </ul>
        </section>
      )}
      {access === null ? null : (
        <WorkSheet chat={sessionId} visible={narrow} opener={opener} />
      )}
    </>
  );
}
