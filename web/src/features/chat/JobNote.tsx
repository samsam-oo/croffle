import { useT } from "../../i18n";
import { LogButton } from "../jobs/JobButtons";
import { JobIcon } from "../jobs/JobIcon";
import { endText } from "../jobs/JobTime";
import { useJob } from "../jobs/useJobs";
import { Arrival } from "./Arrival";
import { Lane } from "./Lane";
import { LogItem } from "./LogItem";
import { exactTime } from "./messageTime";
import { PlainText } from "./PlainText";
import type { JobEnd } from "./timeline";

/**
 * How a background command ended, on one line in the bot's lane with a rule
 * running on to the edge: what the bot called it, how long it took, and a way
 * to its log. On a phone the time goes below a long name. An older log says neither name nor time; the name may still be
 * known from elsewhere.
 */
export function JobNote({
  end: { job, state, name, tookMs, createdAtMs, replyFailed },
  bot,
  group,
  arriving,
}: {
  readonly end: JobEnd;
  /** The bot that started it, where several may. */
  readonly bot: string | null;
  /** In a group chat, whose bots' lane is past an avatar column. */
  readonly group: boolean;
  /** Came in in sight, so it arrives softly, once. */
  readonly arriving: boolean;
}) {
  const t = useT();
  const known = useJob(job)?.name;
  const shown = name ?? known ?? t("jobs.unnamed", { id: String(job) });
  return (
    <LogItem
      data-slot="job"
      className="
        mt-6 flex gap-2
        sm:gap-3
        lg:mt-4 lg:gap-2
      "
    >
      <Lane named={group} />
      <Arrival
        arriving={arriving}
        className="
          flex min-h-8 min-w-0 flex-1 items-center gap-3 pl-3 text-xs
          text-muted-foreground
          lg:pl-4
        "
      >
        <p className="flex min-w-0 items-center gap-2">
          <JobIcon state={state} />
          <span
            className="
              flex min-w-0 flex-wrap items-center gap-x-2
              sm:flex-nowrap
            "
          >
            <span className="min-w-0 truncate font-medium text-foreground">
              <PlainText text={shown} />
            </span>{" "}
            <span
              title={createdAtMs === 0 ? undefined : exactTime(createdAtMs)}
              className="flex shrink-0"
            >
              {bot === null ? null : (
                <>
                  <bdi className="max-w-24 truncate">
                    <PlainText text={bot} />
                  </bdi>
                  <span className="whitespace-pre"> · </span>
                </>
              )}
              {endText(state, tookMs)}
              {replyFailed ? ` · ${t("jobs.replyFailed")}` : null}
            </span>
          </span>
        </p>
        <LogButton
          id={job}
          name={shown}
          className="px-0 underline decoration-border underline-offset-4"
        />
        <span
          aria-hidden="true"
          className="min-w-4 flex-1 border-t border-border"
        />
      </Arrival>
    </LogItem>
  );
}
