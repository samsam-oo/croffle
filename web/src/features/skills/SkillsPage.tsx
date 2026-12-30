import { ArrowLeft, BookOpen, ChevronRight, Plus, Search } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  DialogExit,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import type { Bot, ChatEvent } from "../connection";
import { botLabels } from "../labels";
import { Pager } from "../profile/DocumentParts";
import { useRead } from "../profile/useProfileRead";
import { useSettingsSheet } from "../settings/detailRoute";
import { LoadingRows } from "../settings/LoadingRows";
import { Announcer } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import { parseRouteId } from "../shell/navigation";
import { listSkills, type Skill } from "./api";
import { failureText, SkillDetail } from "./SkillDetail";
import { SkillForm } from "./SkillForm";

export const SKILLS_ID = "skills";
const NEW = "new";
const PAGE = 50;
const NO_EVENTS: readonly ChatEvent[] = [];

/** All skills, with explicit reach and one selected document beside the library. */
export function SkillsPage({
  engineKey,
  online,
  events = NO_EVENTS,
  bots,
  botId,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly events?: readonly ChatEvent[] | undefined;
  readonly bots: readonly Bot[];
  readonly botId: number | undefined;
}) {
  const revision = useMemo(
    () => events.findLast((event) => event.kind === "document_changed")?.cursor,
    [events],
  );
  const [offset, setOffset] = useState(0);
  const [query, setQuery] = useState("");
  const load = useCallback(
    async () => ({
      ...(await listSkills(engineKey, offset, PAGE, query)),
      offset,
    }),
    [engineKey, offset, query],
  );
  const { data, failure, refresh, accept } = useRead(
    online ? load : null,
    revision,
  );
  if (data?.items.length === 0 && offset > 0 && data.offset === offset)
    setOffset(Math.max(0, offset - PAGE));
  const { id: openId, show, close } = useSettingsSheet(SKILLS_ID);
  const [note, setNote] = useState<PlainKey | null>(null);
  const returnFocus = useRef<HTMLElement>(null);
  const remember = (button: HTMLButtonElement | null) => {
    if (button !== null) returnFocus.current = button;
  };
  const wasOpen = useRef(false);
  useEffect(() => {
    if (openId !== null) {
      wasOpen.current = true;
      return;
    }
    if (wasOpen.current) {
      wasOpen.current = false;
      returnFocus.current?.focus({ preventScroll: true });
    }
  }, [openId]);
  const put = (skill: Skill) => {
    if (data !== undefined)
      accept({
        ...data,
        items: data.items.map((item) => (item.id === skill.id ? skill : item)),
      });
    refresh();
  };
  const target =
    openId === null || openId === NEW
      ? data?.items[0]?.id
      : parseRouteId(openId);
  const detailOpen = openId !== null && openId !== NEW;
  const error = failureText(failure);
  const names = botLabels(bots);
  const add = (
    <Button
      ref={openId === NEW ? remember : undefined}
      size="sm"
      disabled={!online || data === undefined}
      onClick={() => {
        setNote(null);
        show(NEW);
      }}
    >
      <Plus aria-hidden="true" className="size-4" />
      {t("skills.new")}
    </Button>
  );
  return (
    <SettingsPage
      wide
      title={t("settings.page.skills")}
      description={t("skills.page.description")}
      action={add}
    >
      <Announcer note={note === null ? null : t(note)} />
      <SettingsSection
        id={SKILLS_ID}
        busy={online && data === undefined && error === null}
        description={
          online ? undefined : <span role="status">{t("skills.offline")}</span>
        }
      >
        <Problem onRetry={refresh}>{online ? error : null}</Problem>
        <SettingsGroup layout="list">
          <div
            className="
              grid min-w-0 items-start gap-8
              lg:grid-cols-3
            "
          >
            <div
              className={cn(
                "min-w-0 flex-col gap-4",
                detailOpen
                  ? `
                    hidden
                    lg:flex
                  `
                  : "flex",
              )}
            >
              <div className="relative">
                <Search
                  aria-hidden="true"
                  className="absolute top-3 left-3 size-4 text-muted-foreground"
                />
                <Input
                  aria-label={t("skills.search")}
                  placeholder={t("skills.search")}
                  maxLength={256}
                  className="w-full rounded-full pl-10"
                  value={query}
                  onChange={(event) => {
                    setQuery(event.currentTarget.value);
                    setOffset(0);
                  }}
                />
              </div>
              <div
                className="
                  flex justify-between gap-2 px-1 text-xs text-muted-foreground
                "
              >
                <span>
                  {t("skills.list.count", { count: data?.total ?? 0 })}
                </span>
                <span>{t("skills.list.columns")}</span>
              </div>
              {data === undefined ? (
                online && error === null ? (
                  <LoadingRows>{t("skills.loading")}</LoadingRows>
                ) : null
              ) : data.total === 0 ? (
                <div
                  className="
                    flex flex-col gap-3 rounded-2xl bg-surface p-5 text-sm
                    text-muted-foreground
                  "
                >
                  <p>
                    {t(
                      query.trim() === ""
                        ? "skills.page.empty"
                        : "skills.search.empty",
                    )}
                  </p>
                  {query.trim() === "" ? (
                    <p>{t("skills.page.empty.hint")}</p>
                  ) : null}
                </div>
              ) : (
                <>
                  <ul className="flex flex-col gap-1 rounded-2xl bg-surface p-1">
                    {data.items.map((skill) => (
                      <li key={skill.id}>
                        <Button
                          ref={
                            String(skill.id) === openId ? remember : undefined
                          }
                          variant="ghost"
                          aria-current={
                            skill.id === target ? "true" : undefined
                          }
                          className={cn(
                            `
                              w-full justify-start gap-3 rounded-xl px-3 py-5
                              text-left font-normal whitespace-normal
                            `,
                            skill.id === target && "bg-background shadow-sm",
                          )}
                          onClick={() => {
                            setNote(null);
                            show(String(skill.id));
                          }}
                        >
                          <span className="flex min-w-0 flex-1 flex-col gap-2">
                            <bdi className="text-sm font-medium wrap-anywhere">
                              {skill.title}
                            </bdi>
                            <span
                              className="
                                flex items-center justify-between gap-2 text-xs
                                text-muted-foreground
                              "
                            >
                              <span>
                                {skill.visibility === "all"
                                  ? t("skills.allBots")
                                  : skill.visibility === "selected"
                                    ? t("skills.selectedBots.count", {
                                        count: new Set([
                                          ...(skill.bot_ids ?? []),
                                          ...(skill.bot_id === null
                                            ? []
                                            : [skill.bot_id]),
                                        ]).size,
                                      })
                                    : (names.get(skill.bot_id ?? 0) ??
                                      t("skills.ownerRemoved"))}
                              </span>
                              <span
                                className={cn(
                                  skill.enabled
                                    ? "text-success"
                                    : "text-muted-foreground",
                                )}
                              >
                                {t(
                                  skill.enabled
                                    ? "skills.status.enabled"
                                    : "skills.status.disabled",
                                )}
                              </span>
                            </span>
                          </span>
                          <ChevronRight
                            aria-hidden="true"
                            className="size-4 shrink-0 text-muted-foreground"
                          />
                        </Button>
                      </li>
                    ))}
                  </ul>
                  <Pager
                    offset={data.offset}
                    count={data.items.length}
                    total={data.total}
                    size={PAGE}
                    onOffset={setOffset}
                  />
                </>
              )}
              <p
                className="
                  flex items-start gap-2 px-1 text-xs text-muted-foreground
                "
              >
                <BookOpen aria-hidden="true" className="size-4 shrink-0" />
                {t("skills.list.hint")}
              </p>
            </div>
            <div
              className={cn(
                `
                  min-w-0 flex-col gap-5
                  lg:col-span-2
                `,
                detailOpen
                  ? "flex"
                  : `
                    hidden
                    lg:flex
                  `,
              )}
            >
              <Button
                variant="ghost"
                size="sm"
                className="
                  self-start
                  lg:hidden
                "
                onClick={() => {
                  close();
                }}
              >
                <ArrowLeft aria-hidden="true" className="size-4" />
                {t("skills.back")}
              </Button>
              {target === null || target === undefined ? null : (
                <SkillDetail
                  embedded
                  key={target}
                  engineKey={engineKey}
                  online={online}
                  id={target}
                  bots={bots}
                  botId={botId}
                  revision={revision}
                  returnFocus={returnFocus}
                  onChanged={put}
                  onDeleted={() => {
                    setNote("skills.deleted");
                    close();
                    refresh();
                  }}
                  onClose={close}
                />
              )}
            </div>
          </div>
        </SettingsGroup>
      </SettingsSection>
      <DialogExit>
        {openId === NEW ? (
          <SkillForm
            engineKey={engineKey}
            online={online}
            skill={null}
            botId={botId ?? null}
            bots={bots}
            returnFocus={returnFocus}
            onSaved={(skill) => {
              setNote("skills.created");
              show(String(skill.id));
              refresh();
            }}
            onStale={refresh}
            onClose={close}
          />
        ) : null}
      </DialogExit>
    </SettingsPage>
  );
}
