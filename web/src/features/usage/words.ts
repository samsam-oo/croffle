import { dateFormat, formatNumber, numberFormat, t } from "../../i18n";
import type { Sums } from "./api";
import { dayTime, type Unit } from "./period";

const compact = numberFormat({ notation: "compact", maximumFractionDigits: 1 });
const dollars = numberFormat({
  style: "currency",
  currency: "USD",
  currencyDisplay: "narrowSymbol",
});
const CENT = 0.01;

/** Days are counted in UTC here; see `dayTime`. */
const UTC = { timeZone: "UTC" } as const;
const fullDate = dateFormat({ dateStyle: "medium", ...UTC });
const weekday = dateFormat({
  weekday: "short",
  month: "short",
  day: "numeric",
  ...UTC,
});
const fullMonth = dateFormat({ year: "numeric", month: "long", ...UTC });
const shortDay = dateFormat({ month: "numeric", day: "numeric", ...UTC });
const shortMonth = dateFormat({ month: "short", ...UTC });

/** Such as "1.2M". */
export function tokenWords(value: number | null): string {
  return value === null ? t("usage.unknown") : compact(value);
}

/** Such as "1,234,567". */
export function exactWords(value: number | null): string {
  return value === null ? t("usage.unknown") : formatNumber(value);
}

/** At least so much, where tokens without a price are missing from it. */
export function costWords({
  cost,
  unpriced,
}: Pick<Sums, "cost" | "unpriced">): string {
  if (cost === null) return t("usage.unknown");
  if (cost > 0 && cost < CENT) {
    return unpriced ? `>${dollars(0)}` : `<${dollars(CENT)}`;
  }
  return unpriced ? `≥${dollars(cost)}` : dollars(cost);
}

export function dateWords(day: string): string {
  return fullDate(dayTime(day));
}

/** What the bar that begins on `start` is for. */
export function barWords(start: string, unit: Unit): string {
  const time = dayTime(start);
  switch (unit) {
    case "day":
      return weekday(time);
    case "week":
      return t("usage.chart.weekOf", { day: fullDate(time) });
    case "month":
      return fullMonth(time);
  }
}

/** The same below the bar. */
export function tickWords(start: string, unit: Unit): string {
  return (unit === "month" ? shortMonth : shortDay)(dayTime(start));
}
