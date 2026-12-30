/**
 * The language of the app: the one chosen on this device, else the browser's.
 * English is always there. Korean is a download of its own, which the first
 * render and a change wait for, so no text shows in the wrong language first.
 */
import { useSyncExternalStore } from "react";

import { loadLanguage, saveLanguage, type Language } from "../preferences";
import { en } from "./en";
import type { Catalog } from "./messages";

export type Locale = Exclude<Language, "system">;

let choice: Language = "system";
let current: Locale = "en";
let texts: Catalog = en;
let tag = tagFor(current);
/** Counts the changes; one that a later one overtook does nothing. */
let turns = 0;
const listeners = new Set<() => void>();

/** Dates and numbers keep the region of the browser, such as `en-GB`. */
function tagFor(locale: Locale): string {
  return (
    navigator.languages.find((language) => speaks(language, locale)) ?? locale
  );
}

function speaks(language: string, locale: Locale): boolean {
  return language.toLowerCase().split("-", 1)[0] === locale;
}

/** The supported language of the browser, falling back to English. */
export function systemLocale(): Locale {
  return speaks(navigator.language, "ko") ? "ko" : "en";
}

/** The language of the texts now. */
export function locale(): Locale {
  return current;
}

/** The texts in it. */
export function catalog(): Catalog {
  return texts;
}

/** The language tag for `Intl`. */
export function formatTag(): string {
  return tag;
}

async function show(next: Language): Promise<boolean> {
  turns += 1;
  const turn = turns;
  const to = next === "system" ? systemLocale() : next;
  const loaded = to === "ko" ? (await import("./ko")).ko : en;
  if (turn !== turns) return false;
  choice = next;
  current = to;
  texts = loaded;
  tag = tagFor(to);
  document.documentElement.lang = to;
  for (const notify of listeners) notify();
  return true;
}

/**
 * Shows the app in `next` at once and remembers it on this device. Rejects,
 * and changes nothing, if the texts cannot be loaded.
 */
export async function setLocale(next: Language): Promise<void> {
  if (await show(next)) saveLanguage(next);
}

/** Before the first render. Never rejects: without its texts, in English. */
export async function prepareLocale(): Promise<void> {
  window.addEventListener("languagechange", () => {
    if (choice === "system") show(choice).catch(() => undefined);
  });
  try {
    await show(loadLanguage());
  } catch (error) {
    console.error(error);
  }
}

function subscribe(onChange: () => void): () => void {
  listeners.add(onChange);
  return () => {
    listeners.delete(onChange);
  };
}

/** The language of the texts, rendering again when it changes. */
export function useLocale(): Locale {
  return useSyncExternalStore(subscribe, locale);
}

function chosen(): Language {
  return choice;
}

/** What is chosen in Settings, which may be the system's language. */
export function useLocaleChoice(): Language {
  return useSyncExternalStore(subscribe, chosen);
}
