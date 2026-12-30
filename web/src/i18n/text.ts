import { createElement, Fragment, type ReactNode } from "react";

import { formatNumber, pluralForm } from "./format";
import { catalog, useLocale, type Locale } from "./locale";
import type { Args, Key } from "./messages";

type Values = Readonly<Record<string, unknown>>;

/** The text of `key` cut at its parameters, whose names are the odd parts. */
function parts(key: Key, values: Values): string[] {
  const message = catalog()[key];
  const text =
    typeof message === "string"
      ? message
      : (message[pluralForm(Number(values["count"]))] ?? message.other);
  return text.split(/\{(\w+)\}/u);
}

/**
 * The text of `key` in the language of the app. Numbers are written as in
 * that language; give an ID as a string. Never call it while a module loads,
 * and in `useMemo` take it from `useT` (`croffle/i18n`): the text would stay
 * in the language of that moment.
 */
export function t<K extends Key>(
  key: K,
  ...args: Args<K, string | number>
): string {
  const [values = {}]: readonly Values[] = args;
  return parts(key, values)
    .map((part, index) => {
      if (index % 2 === 0) return part;
      const value = values[part];
      return typeof value === "number" ? formatNumber(value) : String(value);
    })
    .join("");
}

/** `t` for a sentence with elements in it, such as a link or bold words. */
export function tx<K extends Key>(
  key: K,
  ...args: Args<K, ReactNode>
): ReactNode {
  const [values = {}]: readonly Values[] = args;
  return parts(key, values).map((part, index) => {
    if (index % 2 === 0) return part;
    const value = values[part] as ReactNode;
    return createElement(
      Fragment,
      { key: index },
      typeof value === "number" ? formatNumber(value) : value,
    );
  });
}

/** `t` once per language, so that it can be a dependency. */
const each: Readonly<Record<Locale, typeof t>> = {
  en: t.bind(null),
  ko: t.bind(null),
};

/**
 * `t` for a component, which renders again when the language changes. It is
 * another function then, for the dependencies of `useMemo`.
 */
export function useT(): typeof t {
  return each[useLocale()];
}
