import { useId, useMemo, useState, type KeyboardEvent } from "react";

import { t } from "../../i18n";
import { cn, SettingsGroup, SettingsSection } from "../../ui";
import type { DaySums, Sums } from "./api";
import { barsOf, tokensOf, type Bar, type Range, type Unit } from "./period";
import { barWords, costWords, tickWords, tokenWords } from "./words";

/** From the bottom of a bar to its top; the texts are keys. */
const PARTS = [
  { of: "input", title: "usage.input", fill: "fill-working" },
  { of: "cache_write", title: "usage.cacheWrite", fill: "fill-waiting" },
  { of: "cache_read", title: "usage.cacheRead", fill: "fill-idle/60" },
  { of: "output", title: "usage.output", fill: "fill-thinking" },
] as const;

const TITLES = {
  day: "usage.chart.day",
  week: "usage.chart.week",
  month: "usage.chart.month",
} as const;

/** Dates below the bars, at most. */
const TICKS = 7;

const percent = (share: number) => `${String(share * 100)}%`;

/** One bar, `most` being as high as the chart. */
function Column({
  sums,
  most,
}: {
  readonly sums: Sums | null;
  readonly most: number;
}) {
  let below = 0;
  return (
    <>
      <svg aria-hidden="true" className="min-h-0 w-full flex-1">
        {sums === null || most === 0
          ? null
          : PARTS.map(({ of, fill }) => {
              const share = (sums[of] ?? 0) / most;
              below += share;
              return share === 0 ? null : (
                <rect
                  key={of}
                  x="15%"
                  width="70%"
                  y={percent(1 - below)}
                  height={percent(share)}
                  className={cn(fill)}
                />
              );
            })}
      </svg>
      {/* Tells a day with too little to see from one without runs. */}
      <span
        aria-hidden="true"
        className={cn(
          "h-0.5 w-full",
          sums === null ? "bg-border" : "bg-muted-foreground",
        )}
      />
    </>
  );
}

function barLabel({ start, sums }: Bar, unit: Unit): string {
  const when = barWords(start, unit);
  if (sums === null) return t("usage.chart.noBar", { when });
  return t("usage.chart.bar", {
    when,
    tokens: tokenWords(tokensOf(sums)),
    input: tokenWords(sums.input),
    cacheWrite: tokenWords(sums.cache_write),
    cacheRead: tokenWords(sums.cache_read),
    output: tokenWords(sums.output),
    cost: costWords(sums),
  });
}

/**
 * A bar per day, or per week or month in a long time, and the numbers of one
 * of them above: the last with runs until another is pointed at or chosen,
 * also with the arrow keys.
 */
export function UsageChart({
  days,
  range,
  today,
}: {
  readonly days: readonly DaySums[];
  readonly range: Range;
  readonly today: string;
}) {
  const id = useId();
  const { unit, bars } = useMemo(
    () => barsOf(days, range, today),
    [days, range, today],
  );
  const [chosen, choose] = useState<string | null>(null);
  const [pointed, point] = useState<string | null>(null);
  const most = Math.max(
    ...bars.map(({ sums }) => (sums && tokensOf(sums)) ?? 0),
  );
  const at = (start: string | null) =>
    bars.findIndex((bar) => bar.start === start);
  const kept =
    at(chosen) >= 0
      ? at(chosen)
      : bars.findLastIndex(({ sums }) => sums !== null);
  const shown = bars[at(pointed) >= 0 ? at(pointed) : kept];
  const step = Math.ceil(bars.length / TICKS);
  const optionId = (index: number) => `${id}-${String(index)}`;

  const onKeyDown = (event: KeyboardEvent) => {
    const last = bars.length - 1;
    const to = {
      ArrowLeft: Math.max(kept - 1, 0),
      ArrowRight: Math.min(kept + 1, last),
      Home: 0,
      End: last,
    }[event.key];
    const bar = to === undefined ? undefined : bars[to];
    if (bar === undefined) return;
    event.preventDefault();
    point(null);
    choose(bar.start);
  };

  if (shown === undefined) return null;
  const tokens = shown.sums && tokensOf(shown.sums);
  return (
    <SettingsSection title={t(TITLES[unit])}>
      <SettingsGroup>
        <div className="flex flex-col gap-3 px-3 py-2">
          <div
            aria-hidden="true"
            className="flex flex-col gap-2 text-sm tabular-nums"
          >
            <div className="flex flex-wrap justify-between gap-x-3">
              <span className="text-base font-medium">
                {barWords(shown.start, unit)}
              </span>
              <span className="text-muted-foreground">
                {shown.sums === null
                  ? t("usage.chart.none")
                  : `${t("usage.chart.tokens", { tokens: tokenWords(tokens) })} · ${costWords(shown.sums)}`}
              </span>
            </div>
            <div
              className="
                grid grid-cols-2 gap-x-3 gap-y-1
                sm:grid-cols-4
              "
            >
              {PARTS.map(({ of, title, fill }) => (
                <span key={of} className="flex min-w-0 items-center gap-2">
                  <svg className="h-2 w-2 shrink-0">
                    <rect width="100%" height="100%" className={cn(fill)} />
                  </svg>
                  <span className="min-w-0 truncate text-muted-foreground">
                    {t(title)}
                  </span>
                  <span
                    className="
                      ml-auto
                      sm:ml-0
                    "
                  >
                    {shown.sums === null ? "–" : tokenWords(shown.sums[of])}
                  </span>
                </span>
              ))}
            </div>
          </div>
          <div className="flex gap-2">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <div
                role="listbox"
                aria-label={t(TITLES[unit])}
                aria-orientation="horizontal"
                aria-activedescendant={optionId(kept)}
                tabIndex={0}
                onKeyDown={onKeyDown}
                onPointerLeave={() => {
                  point(null);
                }}
                className="
                  flex usage-plot rounded-sm
                  focus-visible:outline-2 focus-visible:outline-offset-2
                  focus-visible:outline-ring
                "
              >
                {bars.map((bar, index) => (
                  <div
                    key={bar.start}
                    id={optionId(index)}
                    role="option"
                    aria-selected={index === kept}
                    aria-label={barLabel(bar, unit)}
                    onPointerEnter={(event) => {
                      if (event.pointerType !== "touch") point(bar.start);
                    }}
                    onClick={() => {
                      choose(bar.start);
                    }}
                    className={cn(
                      "flex min-w-0 flex-1 flex-col rounded-sm",
                      bar === shown && "bg-foreground/10",
                    )}
                  >
                    <Column sums={bar.sums} most={most} />
                  </div>
                ))}
              </div>
              <div
                aria-hidden="true"
                className="flex h-4 text-xs text-muted-foreground tabular-nums"
              >
                {bars.map(({ start }, index) => (
                  <span
                    key={start}
                    className="flex min-w-0 flex-1 justify-center"
                  >
                    {(bars.length - 1 - index) % step === 0 ? (
                      <span className="whitespace-nowrap">
                        {tickWords(start, unit)}
                      </span>
                    ) : null}
                  </span>
                ))}
              </div>
            </div>
            <div
              aria-hidden="true"
              className="
                flex usage-plot shrink-0 flex-col justify-between text-right
                text-xs text-muted-foreground tabular-nums
              "
            >
              <span>{tokenWords(most)}</span>
              <span>0</span>
            </div>
          </div>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}
