import { ChevronRight } from "lucide-react";
import { useMemo } from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import { DetailList } from "../chat/ChatDetails";
import type { Engine } from "../connection";
import { navigate } from "../shell/navigation";
import { placesOf, ScheduleRow, SCHEDULES_ID } from "./ScheduleParts";
import { useSchedules } from "./useSchedules";
import { grouped } from "./words";

/** In Chat details: the schedules of that chat, each opening in Settings. */
export function ChatSchedules({
  engine,
  sessionId,
}: {
  readonly engine: Engine;
  readonly sessionId: bigint;
}) {
  const { bots, events, key, status, tree } = engine;
  const { schedules, failed, now } = useSchedules(
    key,
    status === "online",
    events,
  );
  const places = useMemo(() => placesOf(bots, tree), [bots, tree]);
  const rows = grouped(
    schedules?.filter(({ session_id }) => session_id === Number(sessionId)) ??
      [],
    now,
  ).flatMap(({ members }) => members);
  const show = (page: string) => {
    navigate("settings", page);
  };
  return (
    <DetailList
      title={t("schedules.title")}
      label={t("schedules.title")}
      footer={
        <Button
          variant="secondary"
          size="sm"
          onClick={() => {
            show(SCHEDULES_ID);
          }}
        >
          {t("schedules.all")}
          <ChevronRight aria-hidden="true" className="size-4" />
        </Button>
      }
    >
      {rows.length === 0 ? (
        <li className="py-3 text-base text-muted-foreground">
          {schedules !== null
            ? t("schedules.empty.chat")
            : failed
              ? t("schedules.failed")
              : t("common.loading")}
        </li>
      ) : (
        rows.map((schedule) => (
          <li key={schedule.id} className="-mx-3 py-1">
            <ScheduleRow
              schedule={schedule}
              places={places}
              now={now}
              onOpen={() => {
                show(`${SCHEDULES_ID}/${String(schedule.id)}`);
              }}
            />
          </li>
        ))
      )}
    </DetailList>
  );
}
