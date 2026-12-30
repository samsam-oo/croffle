/**
 * Dates, numbers and lists in the language of the app. Each takes the options
 * once and may stand at the top of a module, unlike a text:
 *
 *     const clock = dateFormat({ timeStyle: "short" });
 *     clock(time);
 */
import { formatTag } from "./locale";

/** Makes `make` anew only when the language changed. */
function perLanguage<T>(make: (tag: string) => T): () => T {
  let made: { readonly tag: string; readonly format: T } | undefined;
  return () => {
    const tag = formatTag();
    if (made?.tag !== tag) made = { tag, format: make(tag) };
    return made.format;
  };
}

export function dateFormat(options: Intl.DateTimeFormatOptions) {
  const format = perLanguage((tag) => new Intl.DateTimeFormat(tag, options));
  return (time: Date | number): string => format().format(time);
}

export function numberFormat(options?: Intl.NumberFormatOptions) {
  const format = perLanguage((tag) => new Intl.NumberFormat(tag, options));
  return (value: number | bigint): string => format().format(value);
}

/** Such as "3 minutes ago" for `-3` and `minute`. */
export function relativeTimeFormat(options?: Intl.RelativeTimeFormatOptions) {
  const format = perLanguage(
    (tag) => new Intl.RelativeTimeFormat(tag, options),
  );
  return (value: number, unit: Intl.RelativeTimeFormatUnit): string =>
    format().format(value, unit);
}

/** Such as "A, B, and C", or "or" with the type `disjunction`. */
export function listFormat(options?: Intl.ListFormatOptions) {
  const format = perLanguage((tag) => new Intl.ListFormat(tag, options));
  return (items: Iterable<string>): string => format().format(items);
}

const rules = perLanguage((tag) => new Intl.PluralRules(tag));

export function pluralForm(count: number): Intl.LDMLPluralRule {
  return rules().select(count);
}

/** A plain number, such as "1,234". */
export const formatNumber = numberFormat();
