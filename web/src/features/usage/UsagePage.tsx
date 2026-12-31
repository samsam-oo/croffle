import { useId, useState } from "react";

import { listFormat, t, useLocale, type PlainKey } from "../../i18n";
import { Badge, SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import type { Bot, ChatEvent } from "../connection";
import { botLabels } from "../labels";
import { ChannelPanel, ChannelTabs } from "../settings/ChannelTabs";
import { LoadingRows } from "../settings/LoadingRows";
import { Problem } from "../settings/Problem";
import type { BotSums, KindSums, ModelSums, Usage } from "./api";
import { PERIODS, type Period } from "./period";
import { UsageChart } from "./UsageChart";
import { UsageTable, type UsageRow } from "./UsageTable";
import { useUsage, type Loaded } from "./useUsage";
import { costWords, dateWords, exactWords, tokenWords } from "./words";

/** The page and its one setting, for the address and the search. */
export const USAGE_ID = "usage";

const NO_EVENTS: readonly ChatEvent[] = [];
const PERIOD_TITLES = {
  today: "usage.period.today",
  week: "usage.period.week",
  month: "usage.period.month",
  all: "usage.period.all",
} as const satisfies Record<Period, PlainKey>;
/** What the engine calls the side calls of all runs. */
const SIDE = "side";
const KIND_TITLES: ReadonlyMap<string, PlainKey> = new Map([
  ["chat", "usage.kind.chat"],
  ["group", "usage.kind.group"],
  ["guest", "usage.kind.guest"],
  ["connected", "usage.kind.connected"],
  ["scheduled", "usage.kind.scheduled"],
  ["automatic", "usage.kind.automatic"],
  ["channel", "usage.kind.channel"],
  ["people", "usage.kind.people"],
  ["capture", "usage.kind.capture"],
  ["learning", "usage.kind.learning"],
  ["dream", "usage.kind.dream"],
  ["helper", "usage.kind.helper"],
  ["image", "usage.kind.image"],
  ["compaction", "usage.kind.compaction"],
  [SIDE, "usage.kind.side"],
]);
const PROVIDERS: ReadonlyMap<string, string> = new Map([
  ["claude", "Claude"],
  ["codex", "Codex"],
]);
const list = listFormat();

function modelName(model: string): string {
  return model === "" ? t("usage.model.unknown") : model;
}

function botRow(sums: BotSums, labels: ReadonlyMap<number, string>): UsageRow {
  if (sums.id === null) {
    return {
      key: "engine",
      name: t("usage.bot.engine"),
      detail: t("usage.bot.engine.hint"),
      sums,
    };
  }
  const key = String(sums.id);
  return sums.deleted
    ? {
        key,
        name: sums.name,
        badge: <Badge variant="secondary">{t("usage.bot.deleted")}</Badge>,
        sums,
      }
    : { key, name: labels.get(sums.id) ?? sums.name, sums };
}

function modelRow(sums: ModelSums): UsageRow {
  return {
    key: `${sums.provider}/${sums.model}`,
    name: modelName(sums.model),
    detail: PROVIDERS.get(sums.provider) ?? sums.provider,
    sums,
  };
}

function kindRow(sums: KindSums): UsageRow {
  const title = KIND_TITLES.get(sums.kind);
  return {
    key: sums.kind,
    name: title === undefined ? sums.kind : t(title),
    sums,
    side: sums.kind === SIDE,
  };
}

function Tile({
  title,
  value,
  details,
}: {
  readonly title: string;
  readonly value: string;
  readonly details?: readonly string[];
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <dt className="text-sm text-muted-foreground">{title}</dt>
      <dd className="text-2xl font-semibold tracking-tight tabular-nums">
        {value}
      </dd>
      {details?.map((detail) => (
        <dd key={detail} className="text-xs text-muted-foreground tabular-nums">
          {detail}
        </dd>
      ))}
    </div>
  );
}

function TokenTile({
  title,
  value,
  details = [],
}: {
  readonly title: string;
  readonly value: number | null;
  readonly details?: readonly string[];
}) {
  const short = tokenWords(value);
  const exact = exactWords(value);
  return (
    <Tile
      title={title}
      value={short}
      details={short === exact ? details : [exact, ...details]}
    />
  );
}

function Totals({
  usage: { total, unpriced, prices_as_of },
}: {
  readonly usage: Usage;
}) {
  return (
    <SettingsSection
      id={USAGE_ID}
      title={t("usage.total")}
      description={
        <div className="flex flex-col gap-1">
          <p>{t("usage.estimate", { date: dateWords(prices_as_of) })}</p>
          {unpriced.length === 0 ? null : (
            <p>
              {t("usage.unpriced", { models: list(unpriced.map(modelName)) })}
            </p>
          )}
          {total.incomplete === 0 ? null : (
            <p>{t("usage.incomplete", { count: total.incomplete })}</p>
          )}
        </div>
      }
    >
      <SettingsGroup>
        <dl
          className="
            grid grid-cols-2 gap-x-6 gap-y-6 px-5 py-5
            sm:grid-cols-3
          "
        >
          <Tile title={t("usage.cost")} value={costWords(total)} />
          <TokenTile title={t("usage.runs")} value={total.runs} />
          <TokenTile title={t("usage.input")} value={total.input} />
          <TokenTile title={t("usage.cacheWrite")} value={total.cache_write} />
          <TokenTile title={t("usage.cacheRead")} value={total.cache_read} />
          <TokenTile
            title={t("usage.output")}
            value={total.output}
            details={[
              t("usage.reasoning", { tokens: tokenWords(total.reasoning) }),
            ]}
          />
        </dl>
      </SettingsGroup>
    </SettingsSection>
  );
}

function Numbers({
  period,
  loaded: { usage, range, today },
  bots,
}: {
  readonly period: Period;
  readonly loaded: Loaded;
  readonly bots: readonly Bot[];
}) {
  if (usage.total.runs === 0) {
    return (
      <SettingsSection id={USAGE_ID}>
        <SettingsGroup>
          <div className="flex flex-col items-center gap-2 p-6 text-center">
            <p className="text-base font-medium">{t("usage.empty")}</p>
            <p className="text-sm text-muted-foreground">
              {t("usage.empty.hint")}
            </p>
          </div>
        </SettingsGroup>
      </SettingsSection>
    );
  }
  const labels = botLabels(bots);
  return (
    <>
      <Totals usage={usage} />
      {period === "today" ? null : (
        <UsageChart days={usage.days} range={range} today={today} />
      )}
      <UsageTable
        title={t("usage.byBot")}
        of={t("usage.bot")}
        rows={usage.bots.map((sums) => botRow(sums, labels))}
      />
      <UsageTable
        title={t("usage.byModel")}
        of={t("usage.model")}
        rows={usage.models.map(modelRow)}
      />
      <UsageTable
        title={t("usage.byKind")}
        of={t("usage.kind")}
        rows={usage.kinds.map(kindRow)}
      />
    </>
  );
}

/**
 * Settings → Usage: the tokens and the estimated cost of every AI run, by day,
 * bot, model and kind (ADR 0357).
 */
export function UsagePage({
  engineKey,
  online,
  events = NO_EVENTS,
  bots,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly events?: readonly ChatEvent[] | undefined;
  readonly bots: readonly Bot[];
}) {
  useLocale();
  const base = useId();
  const [period, setPeriod] = useState<Period>("week");
  const { loaded, failed, reload } = useUsage(
    engineKey,
    online,
    events,
    period,
  );
  return (
    <SettingsPage
      title={t("settings.page.usage")}
      description={t("usage.description")}
      tabs={
        <ChannelTabs
          base={base}
          label={t("usage.period")}
          tabs={PERIODS.map((id) => ({ id, label: t(PERIOD_TITLES[id]) }))}
          active={period}
          onChange={setPeriod}
        />
      }
    >
      {PERIODS.map((id) => (
        <ChannelPanel key={id} base={base} id={id} active={id === period}>
          {id === period ? (
            <>
              <Status
                online={online}
                failed={failed}
                loaded={loaded !== null}
                onRetry={reload}
              />
              {loaded === null ? null : (
                <Numbers period={period} loaded={loaded} bots={bots} />
              )}
            </>
          ) : null}
        </ChannelPanel>
      ))}
    </SettingsPage>
  );
}

/** What stands above the numbers, or in their place until they are there. */
function Status({
  online,
  failed,
  loaded,
  onRetry,
}: {
  readonly online: boolean;
  readonly failed: boolean;
  readonly loaded: boolean;
  readonly onRetry: () => void;
}) {
  const id = loaded ? undefined : USAGE_ID;
  if (!online) {
    return (
      <SettingsSection
        id={id}
        description={<span role="status">{t("usage.offline")}</span>}
      >
        {null}
      </SettingsSection>
    );
  }
  if (failed) {
    return (
      <SettingsSection id={id}>
        <Problem onRetry={onRetry}>
          {t(loaded ? "usage.refreshFailed" : "usage.failed")}
        </Problem>
      </SettingsSection>
    );
  }
  if (loaded) return null;
  return (
    <SettingsSection id={id} busy>
      <SettingsGroup>
        <LoadingRows>{t("usage.loading")}</LoadingRows>
      </SettingsGroup>
    </SettingsSection>
  );
}
