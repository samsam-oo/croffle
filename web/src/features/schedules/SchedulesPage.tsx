import { Plus } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { t } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import type { Bot, ChatEvent, ChatTree } from "../connection";
import { useSchedulesBot, useSettingsSheet } from "../settings/detailRoute";
import { LoadingRows } from "../settings/LoadingRows";
import { Announcer } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import { messagePage, navigate } from "../shell/navigation";
import { ScheduleDetail } from "./ScheduleDetail";
import { ScheduleForm } from "./ScheduleForm";
import { botName, placesOf, ScheduleRow, SCHEDULES_ID } from "./ScheduleParts";
import { useSchedules } from "./useSchedules";
import { grouped } from "./words";

const NEW = "new";
const NO_EVENTS: readonly ChatEvent[] = [];

function openChat(sessionId: number, cursor?: number): void {
  navigate(
    "workspace",
    cursor === undefined
      ? String(sessionId)
      : messagePage(BigInt(sessionId), BigInt(cursor)),
  );
}

/**
 * Settings → Schedules: every schedule of every bot, soonest first. The
 * address names the one open over the list, or the bot whose the list shows.
 */
export function SchedulesPage({
  engineKey,
  online,
  events = NO_EVENTS,
  bots,
  tree,
  botId,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly events?: readonly ChatEvent[] | undefined;
  readonly bots: readonly Bot[];
  /** The engine's chat tree; undefined until loaded. */
  readonly tree: ChatTree | undefined;
  /** The bot the chat shows, chosen first for a new schedule. */
  readonly botId: number | undefined;
}) {
  const { schedules, failed, now, reload, put, drop } = useSchedules(
    engineKey,
    online,
    events,
  );
  const { id: openId, view, show, close } = useSettingsSheet(SCHEDULES_ID);
  const wanted = useSchedulesBot();
  const places = useMemo(() => placesOf(bots, tree), [bots, tree]);
  const [note, setNote] = useState<string | null>(null);
  /** What the address named although it was not there. */
  const [lost, setLost] = useState<string | null>(null);
  const [deleted, setDeleted] = useState<string | null>(null);
  /** The button of what is open. */
  const returnFocus = useRef<HTMLElement>(null);
  const remember = (button: HTMLButtonElement | null) => {
    if (button !== null) returnFocus.current = button;
  };
  /** What had opened it is gone, so the page takes the focus. */
  const orphaned = useRef(false);
  useEffect(() => {
    if (openId !== null || !orphaned.current) return;
    orphaned.current = false;
    document
      .querySelector<HTMLElement>('[data-slot="settings-page-title"]')
      ?.focus({ preventScroll: true });
  }, [openId]);

  const filter = bots.some(({ id }) => id === wanted) ? wanted : null;
  const picked = schedules?.find(({ id }) => String(id) === openId);
  // It ended, or was deleted here or elsewhere.
  const gone =
    openId !== null &&
    schedules !== null &&
    !failed &&
    (openId === NEW ? bots.length === 0 : picked === undefined);
  if (gone && openId !== NEW && openId !== deleted && openId !== lost) {
    setLost(openId);
  }
  useEffect(() => {
    if (gone) close();
  }, [gone, close]);

  const open = (id: string) => {
    setLost(null);
    setNote(null);
    show(id);
  };
  const add = (
    <Button
      ref={openId === NEW ? remember : undefined}
      size="sm"
      disabled={schedules === null || bots.length === 0 || !online}
      onClick={() => {
        open(NEW);
      }}
    >
      <Plus aria-hidden="true" className="size-4" />
      {t("schedules.new")}
    </Button>
  );
  const used = bots.filter(
    ({ id }) =>
      id === filter || schedules?.some((schedule) => schedule.bot_id === id),
  );
  const shown = schedules?.filter(
    (schedule) => filter === null || schedule.bot_id === filter,
  );
  const empty = shown?.length === 0;
  const filterable = used.length > 1 || filter !== null;
  const details = (id: number) => {
    show(String(id), null, "replace");
  };

  return (
    <SettingsPage
      title={t("schedules.title")}
      description={t("schedules.description")}
      action={empty ? undefined : add}
      scope={
        schedules !== null && filterable ? (
          <SettingsSelect
            aria-label={t("schedules.bot")}
            value={filter ?? 0}
            options={[
              { value: 0, label: t("schedules.allBots") },
              ...used.map(({ id }) => ({
                value: id,
                label: botName(places, id),
              })),
            ]}
            onValueChange={(value) => {
              navigate(
                "settings",
                value === "0" ? SCHEDULES_ID : `${SCHEDULES_ID}/bots/${value}`,
                "replace",
              );
            }}
          />
        ) : undefined
      }
    >
      <Announcer note={note} />
      {lost === null && online && !(failed && schedules !== null) ? null : (
        <SettingsSection
          description={
            online && lost === null ? undefined : (
              <span role="status">
                {online ? t("schedules.gone") : t("schedules.offline")}
              </span>
            )
          }
        >
          {failed && schedules !== null ? (
            <Problem onRetry={() => void reload()}>
              {t("schedules.refreshFailed")}
            </Problem>
          ) : null}
        </SettingsSection>
      )}
      {shown === undefined ? (
        failed || online ? (
          <SettingsSection id={SCHEDULES_ID} busy={!failed}>
            {failed ? (
              <Problem onRetry={() => void reload()}>
                {t("schedules.failed")}
              </Problem>
            ) : (
              <SettingsGroup>
                <LoadingRows>{t("schedules.loading")}</LoadingRows>
              </SettingsGroup>
            )}
          </SettingsSection>
        ) : null
      ) : empty ? (
        <SettingsSection id={SCHEDULES_ID}>
          <SettingsGroup>
            <div className="flex flex-col items-center gap-3 p-6 text-center">
              <p className="text-base font-medium">
                {filter === null || schedules?.length === 0
                  ? t("schedules.empty")
                  : t("schedules.empty.bot", {
                      bot: botName(places, filter),
                    })}
              </p>
              <p className="text-sm text-muted-foreground">
                {bots.length === 0
                  ? t("schedules.empty.noBots")
                  : t("schedules.empty.hint")}
              </p>
              {add}
            </div>
          </SettingsGroup>
        </SettingsSection>
      ) : (
        grouped(shown, now).map(({ id, title, members }, at) => (
          <SettingsSection
            key={id}
            id={at === 0 ? SCHEDULES_ID : undefined}
            title={title}
          >
            <SettingsGroup>
              <ul>
                {members.map((schedule) => (
                  <li key={schedule.id}>
                    <ScheduleRow
                      ref={
                        String(schedule.id) === openId ? remember : undefined
                      }
                      grouped
                      schedule={schedule}
                      places={places}
                      now={now}
                      onOpen={() => {
                        open(String(schedule.id));
                      }}
                    />
                  </li>
                ))}
              </ul>
            </SettingsGroup>
          </SettingsSection>
        ))
      )}
      <DialogExit>
        {openId === NEW && schedules !== null && bots.length > 0 ? (
          <ScheduleForm
            key={NEW}
            engineKey={engineKey}
            online={online}
            schedule={null}
            places={places}
            botId={
              filter ??
              bots.find(({ id }) => id === botId)?.id ??
              bots[0]?.id ??
              0
            }
            returnFocus={returnFocus}
            onSaved={(schedule) => {
              if (schedule === null) return;
              setNote(t("schedules.created"));
              // The button of an empty page moves with its first schedule.
              orphaned.current = schedules.length === 0;
              close();
              put(schedule);
            }}
            onReload={reload}
            onClose={close}
          />
        ) : picked === undefined ? null : view === "edit" ? (
          <ScheduleForm
            key={`edit-${String(picked.id)}`}
            engineKey={engineKey}
            online={online}
            schedule={picked}
            places={places}
            botId={picked.bot_id}
            returnFocus={returnFocus}
            onSaved={(schedule) => {
              if (schedule !== null) {
                setNote(t("schedules.saved"));
                put(schedule);
              }
              details(picked.id);
            }}
            onReload={reload}
            onClose={() => {
              details(picked.id);
            }}
          />
        ) : (
          <ScheduleDetail
            key={picked.id}
            engineKey={engineKey}
            online={online}
            schedule={picked}
            places={places}
            now={now}
            returnFocus={returnFocus}
            onChanged={put}
            onReload={() => void reload()}
            onEdit={() => {
              show(String(picked.id), "edit", "replace");
            }}
            onDeleted={() => {
              setNote(t("schedules.deleted"));
              setDeleted(String(picked.id));
              orphaned.current = true;
              close();
              drop(picked.id);
            }}
            onOpenChat={openChat}
            onClose={close}
          />
        )}
      </DialogExit>
    </SettingsPage>
  );
}
