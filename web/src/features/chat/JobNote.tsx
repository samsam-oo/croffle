import { ChevronRight } from "lucide-react";
import { useContext } from "react";

import { useT } from "../../i18n";
import { Button } from "../../ui";
import { duration } from "../jobs/duration";
import { JobIcon } from "../jobs/JobIcon";
import { endText } from "../jobs/JobTime";
import { OpenLogContext, useJob, useJobLogs } from "../jobs/useJobs";
import {
  ActivityBot,
  ActivityLine,
  ActivityRow,
  type InRun,
} from "./ActivityRow";
import { Arrival } from "./Arrival";
import { exactTime } from "./messageTime";
import { PlainText } from "./PlainText";
import type { JobEnd } from "./timeline";

/**
 * How a background command ended, as a row of activity: what the bot called
 * it and how long it took, which stands alone where all went well, as the
 * icon says that. The whole row opens its log. An older log says neither name
 * nor time; the name may still be known from elsewhere.
 */
export function JobNote({
  end: { job, state, name, tookMs, createdAtMs, replyFailed },
  bot,
  arriving,
  ...run
}: InRun & {
  readonly end: JobEnd;
  /** The bot that started it, where several may. */
  readonly bot: string | null;
  /** Came in in sight, so it arrives softly, once. */
  readonly arriving: boolean;
}) {
  const t = useT();
  const openLog = useContext(OpenLogContext);
  const logs = useJobLogs();
  const known = useJob(job)?.name;
  const shown = name ?? known ?? t("jobs.unnamed", { id: String(job) });
  const ended = endText(state, tookMs);
  const failed = replyFailed ? t("jobs.replyFailed") : null;
  const line = (
    <ActivityLine
      icon={<JobIcon state={state} />}
      end={
        <>
          <span
            title={createdAtMs === 0 ? undefined : exactTime(createdAtMs)}
            className="flex whitespace-pre tabular-nums"
          >
            {bot === null ? null : (
              <>
                <ActivityBot name={bot} />
                {" · "}
              </>
            )}
            {state === "succeeded" && tookMs !== null ? (
              <>
                <span className="sr-only">{t("jobs.succeeded")} · </span>
                {duration(tookMs)}
              </>
            ) : (
              ended
            )}
            {failed === null ? null : ` · ${failed}`}
          </span>
          {logs ? (
            <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
          ) : null}
        </>
      }
    >
      <span className="min-w-0 truncate font-medium text-foreground">
        <PlainText text={shown} />
      </span>{" "}
    </ActivityLine>
  );
  return (
    <ActivityRow {...run} data-slot="job">
      <Arrival arriving={arriving} effect="fade">
        {logs ? (
          <Button
            variant="ghost"
            size="sm"
            aria-haspopup="dialog"
            aria-label={t("jobs.viewLogOf", {
              name: [shown, bot, ended, failed]
                .filter((part) => part !== null)
                .join(" · "),
            })}
            onClick={(event) => {
              openLog(job, event.currentTarget);
            }}
            className="
              activity-control w-full justify-start gap-0 rounded-lg px-0
              text-left font-normal
              hover:bg-transparent
              active:bg-transparent
            "
          >
            {line}
          </Button>
        ) : (
          <div className="flex text-xs text-muted-foreground">{line}</div>
        )}
      </Arrival>
    </ActivityRow>
  );
}
