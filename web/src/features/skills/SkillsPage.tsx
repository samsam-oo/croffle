import { Plus, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  cn,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import type { Bot, ChatEvent } from "../connection";
import { Pager } from "../profile/DocumentParts";
import { useRead } from "../profile/useProfileRead";
import { useSettingsSheet } from "../settings/detailRoute";
import { LoadingRows } from "../settings/LoadingRows";
import { Announcer } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import { parseRouteId } from "../shell/navigation";
import { useWide } from "../shell/useWide";
import {
  batchSkills,
  listSkills,
  MAX_BATCH,
  skillProblem,
  type Skill,
  type SkillBatch,
  type SkillBatchResult,
  type SkillFilters,
} from "./api";
import { SkillBulkBar } from "./SkillBulkBar";
import { failureText, SkillDetail } from "./SkillDetail";
import { NO_FILTERS, SkillFilterBar } from "./SkillFilterBar";
import { SkillForm } from "./SkillForm";
import { SkillTable } from "./SkillTable";

export const SKILLS_ID = "skills";
const NEW = "new";
const PAGE = 50;
const NO_EVENTS: readonly ChatEvent[] = [];

/** A chosen skill as last seen. */
interface Chosen {
  readonly skill: Skill;
  /** The page that showed it; null while that may have changed. */
  readonly offset: number | null;
}
type Selection = ReadonlyMap<number, Chosen>;
const NOTHING: Selection = new Map();

/** The chosen skills once a page was read: as they are now, without those gone. */
function reconciled(
  chosen: Selection,
  items: readonly Skill[],
  offset: number,
): Selection {
  if (chosen.size === 0) return chosen;
  const seen = new Map(items.map((skill) => [skill.id, skill]));
  const next = new Map<number, Chosen>();
  for (const [id, entry] of chosen) {
    const skill = seen.get(id);
    if (skill !== undefined) next.set(id, { skill, offset });
    else if (entry.offset !== offset) next.set(id, entry);
  }
  return next;
}

/**
 * The requests that do `batch` to all of `skills`. To choose a bot alone
 * leaves its own skills unshared: sharing them with nobody else would only
 * remove their links.
 */
function requestsFor(
  skills: readonly Skill[],
  batch: SkillBatch,
): { readonly batch: SkillBatch; readonly skills: readonly Skill[] }[] {
  const alone =
    batch.action === "visibility" &&
    batch.visibility === "selected" &&
    batch.bot_ids.length === 1
      ? batch.bot_ids[0]
      : undefined;
  const isOwn = ({ bot_id }: Skill) => alone !== undefined && bot_id === alone;
  const parts: { batch: SkillBatch; skills: readonly Skill[] }[] = [
    { batch, skills: skills.filter((skill) => !isOwn(skill)) },
    {
      batch: { action: "visibility", visibility: "owner" },
      skills: skills.filter(isOwn),
    },
  ];
  return parts.flatMap((part) =>
    Array.from(
      { length: Math.ceil(part.skills.length / MAX_BATCH) },
      (_, index) => ({
        batch: part.batch,
        skills: part.skills.slice(index * MAX_BATCH, (index + 1) * MAX_BATCH),
      }),
    ),
  );
}

/** What became of a bulk change, and what kept it from going on. */
interface Outcome {
  readonly text: string;
  readonly problem: PlainKey | null;
}

function summary(
  batch: SkillBatch,
  done: number,
  failed: SkillBatchResult["failed"],
): string {
  // Only these take a skill as it is written; others miss it or its bot.
  const fits =
    batch.action === "enable" ||
    (batch.action === "visibility" && batch.visibility !== "owner");
  const count = { unfit: 0, conflict: 0, gone: 0 };
  for (const { error } of failed) {
    if (error === "conflict") count.conflict++;
    else if (error === "limited" || fits) count.unfit++;
    else count.gone++;
  }
  return [
    done === 0
      ? ""
      : t(
          batch.action === "delete"
            ? "skills.bulk.deleted"
            : "skills.bulk.changed",
          { count: done },
        ),
    count.unfit === 0
      ? ""
      : t("skills.bulk.failed.unfit", { count: count.unfit }),
    count.conflict === 0
      ? ""
      : t("skills.bulk.failed.conflict", { count: count.conflict }),
    count.gone === 0 ? "" : t("skills.bulk.failed.gone", { count: count.gone }),
  ]
    .filter((part) => part !== "")
    .join(" ");
}

/** All skills in one table, to find, open, turn on or off, and change together. */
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
  const wide = useWide();
  const revision = useMemo(
    () => events.findLast((event) => event.kind === "document_changed")?.cursor,
    [events],
  );
  const [offset, setOffset] = useState(0);
  const [filters, setFilters] = useState<SkillFilters>(NO_FILTERS);
  const load = useCallback(
    async () => ({
      ...(await listSkills(engineKey, offset, PAGE, filters)),
      offset,
      filters,
    }),
    [engineKey, offset, filters],
  );
  const { data, failure, refresh, accept } = useRead(
    online ? load : null,
    revision,
  );
  const [chosen, setChosen] = useState(NOTHING);
  const [read, setRead] = useState(data);
  if (read !== data) {
    setRead(data);
    if (data !== undefined)
      setChosen(reconciled(chosen, data.items, data.offset));
  }
  if (data?.items.length === 0 && offset > 0 && data.offset === offset)
    setOffset(Math.max(0, offset - PAGE));

  const { id: openId, show, close } = useSettingsSheet(SKILLS_ID);
  const [note, setNote] = useState<PlainKey | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [busy, setBusy] = useState(false);
  const returnFocus = useRef<HTMLElement>(null);
  const remember = (button: HTMLButtonElement | null) => {
    if (button !== null) returnFocus.current = button;
  };
  /** The checkbox of the page takes the focus once the bulk bar loses it. */
  const all = useRef<HTMLButtonElement>(null);
  const wasBusy = useRef(false);
  useEffect(() => {
    if (wasBusy.current && !busy && document.activeElement === document.body)
      all.current?.focus({ preventScroll: true });
    wasBusy.current = busy;
  }, [busy]);

  const change = (next: SkillFilters) => {
    setFilters(next);
    setOffset(0);
    setChosen(NOTHING);
    setProblem(null);
    setOutcome(null);
  };
  if (
    filters.botId !== undefined &&
    bots.length > 0 &&
    !bots.some((bot) => bot.id === filters.botId)
  )
    change({ ...filters, botId: undefined });

  const put = (skill: Skill) => {
    if (data !== undefined)
      accept({
        ...data,
        items: data.items.map((item) => (item.id === skill.id ? skill : item)),
      });
    setChosen((before) => {
      const entry = before.get(skill.id);
      return entry === undefined
        ? before
        : new Map(before).set(skill.id, { ...entry, skill });
    });
    refresh();
  };
  const choose = (skills: readonly Skill[], checked: boolean) => {
    if (data === undefined) return;
    const next = new Map(chosen);
    for (const skill of skills) {
      if (checked) next.set(skill.id, { skill, offset: data.offset });
      else next.delete(skill.id);
    }
    setChosen(next);
    setOutcome(null);
  };
  const run = async (batch: SkillBatch) => {
    if (busy) return;
    setBusy(true);
    setNote(null);
    setProblem(null);
    setOutcome(null);
    const asked = [...chosen.values()].map(({ skill }) => skill);
    const failed: SkillBatchResult["failed"][number][] = [];
    const left = new Set(asked.map(({ id }) => id));
    let stopped: PlainKey | null = null;
    try {
      for (const next of requestsFor(asked, batch)) {
        const result = await batchSkills(engineKey, next.skills, next.batch);
        for (const { id } of next.skills) left.delete(id);
        for (const { id } of result.failed) left.add(id);
        failed.push(...result.failed);
      }
    } catch (error) {
      stopped = skillProblem(error);
    }
    const kept = asked.filter(({ id }) => left.has(id));
    // What is left may be on another page now that others changed.
    setChosen(
      (before) =>
        new Map(
          kept.map((skill) => [
            skill.id,
            { skill: before.get(skill.id)?.skill ?? skill, offset: null },
          ]),
        ),
    );
    setOutcome({
      text: summary(batch, asked.length - kept.length, failed),
      problem: stopped,
    });
    setBusy(false);
    refresh();
  };

  const target =
    openId === null || openId === NEW ? null : parseRouteId(openId);
  const error = online ? failureText(failure) : null;
  // Skills found with other filters show only until the new ones are read.
  const shown =
    data === undefined ||
    (data.filters !== filters && (error !== null || !online))
      ? undefined
      : data;
  const filtered =
    (filters.query ?? "").trim() !== "" ||
    filters.enabled !== undefined ||
    filters.botId !== undefined;
  return (
    <SettingsPage
      wide
      title={t("settings.page.skills")}
      action={
        <Button
          ref={openId === NEW ? remember : undefined}
          size="sm"
          // Each belongs to a bot.
          disabled={!online || data === undefined || bots.length === 0}
          onClick={() => {
            setNote(null);
            show(NEW);
          }}
        >
          <Plus aria-hidden="true" className="size-4" />
          {t("skills.new")}
        </Button>
      }
    >
      <Announcer note={note === null ? null : t(note)} />
      <SettingsSection
        id={SKILLS_ID}
        busy={online && data === undefined && error === null}
        description={
          online ? undefined : <span role="status">{t("skills.offline")}</span>
        }
      >
        <SettingsGroup layout="list">
          <SkillFilterBar
            filters={filters}
            counts={shown}
            bots={bots}
            wide={wide}
            locked={busy}
            onChange={change}
          />
          <Problem onRetry={refresh}>{error}</Problem>
          <Problem>{problem === null ? null : t(problem)}</Problem>
          {shown === undefined ? (
            online && error === null ? (
              <LoadingRows>{t("skills.loading")}</LoadingRows>
            ) : null
          ) : shown.total === 0 ? (
            <div
              className="
                flex flex-col gap-3 rounded-2xl bg-surface p-5 text-sm
                text-muted-foreground
              "
            >
              <p>{t(filtered ? "skills.search.empty" : "skills.page.empty")}</p>
              {filtered ? null : <p>{t("skills.page.empty.hint")}</p>}
            </div>
          ) : (
            <>
              <SkillTable
                engineKey={engineKey}
                skills={shown.items}
                bots={bots}
                chosen={chosen}
                wide={wide}
                online={online}
                locked={busy}
                openId={openId}
                all={all}
                onOpen={(id) => {
                  setNote(null);
                  show(String(id));
                }}
                onChoose={choose}
                onChanged={put}
                onProblem={(next) => {
                  setProblem(next);
                  if (next === "skills.problem.changed") refresh();
                }}
                remember={remember}
              />
              <Pager
                offset={shown.offset}
                count={shown.items.length}
                total={shown.total}
                size={PAGE}
                onOffset={setOffset}
              />
            </>
          )}
          <div
            className="
              pointer-events-none sticky bottom-0 z-sticky flex min-w-0 flex-col
              items-center gap-2
              md:-bottom-6
            "
          >
            <div
              className={cn(
                outcome !== null &&
                  `
                    pointer-events-auto flex max-w-full items-center gap-2
                    rounded-2xl bg-popover py-1 pr-1 pl-4 text-sm shadow-md
                  `,
              )}
            >
              <div className="flex min-w-0 flex-col gap-1">
                <p role="status">{outcome?.text}</p>
                <Problem>
                  {outcome === null || outcome.problem === null
                    ? null
                    : t(outcome.problem)}
                </Problem>
              </div>
              {outcome === null ? null : (
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={t("common.close")}
                  onClick={() => {
                    setOutcome(null);
                  }}
                >
                  <X aria-hidden="true" className="size-4" />
                </Button>
              )}
            </div>
            {chosen.size === 0 ? null : (
              <SkillBulkBar
                count={chosen.size}
                bots={bots}
                wide={wide}
                online={online}
                busy={busy}
                onRun={(batch) => {
                  void run(batch);
                }}
                onClear={() => {
                  setChosen(NOTHING);
                  setOutcome(null);
                  all.current?.focus({ preventScroll: true });
                }}
              />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>
      <DialogExit>
        {target === null ? null : (
          <SkillDetail
            key={target}
            engineKey={engineKey}
            online={online}
            id={target}
            bots={bots}
            revision={revision}
            returnFocus={returnFocus}
            onChanged={put}
            onDeleted={() => {
              setNote("skills.deleted");
              setChosen((before) => {
                const next = new Map(before);
                next.delete(target);
                return next;
              });
              close();
              refresh();
            }}
            onClose={close}
          />
        )}
      </DialogExit>
      <DialogExit>
        {openId === NEW ? (
          <SkillForm
            engineKey={engineKey}
            online={online}
            botId={botId}
            bots={bots}
            returnFocus={returnFocus}
            onSaved={() => {
              setNote("skills.created");
              close();
              refresh();
            }}
            onClose={close}
          />
        ) : null}
      </DialogExit>
    </SettingsPage>
  );
}
