import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { t } from "../../i18n";
import type { Engine, MessageHit } from "../connection";
import { RequestError } from "../connection/http";

type SearchMessages = NonNullable<Engine["searchMessages"]>;

/** How long the query rests, also within a composed syllable, before it is sent. */
export const MESSAGE_SEARCH_DELAY_MS = 250;
/** What the engine takes as a query. */
const MIN_CHARS = 2;
const MAX_CHARS = 256;
const MAX_WORDS = 8;
const CONTROL = /\p{Cc}/u;

/** A found message as both search surfaces show it. */
export interface FoundMessage {
  readonly key: string;
  readonly title: string;
  readonly speaker: string;
  /** Its chat is not in the chat list. */
  readonly hidden: boolean;
  /** 0 when unknown. */
  readonly createdAtMs: number;
  readonly snippet: string;
  readonly open: () => void;
}

/** One query to one engine; a new object whenever either changes. */
interface Query {
  readonly search: SearchMessages;
  readonly text: string;
}

interface Found {
  readonly query: Query;
  readonly state: "searching" | "failed" | "done";
  readonly hits: readonly MessageHit[];
  /** Where to go on; null at the start and once everything was searched. */
  readonly next: bigint | null;
  readonly partial: boolean;
}

export interface MessageSearch extends Pick<
  Found,
  "hits" | "next" | "partial"
> {
  /** `off`: messages are not searched, and nothing says so. */
  readonly state: Found["state"] | "off";
  /** Goes on from `next`, or repeats what failed; null before a first answer. */
  readonly more: (() => void) | null;
}

const NOTHING = { hits: [], next: null, partial: false, more: null } as const;
const OFF: MessageSearch = { ...NOTHING, state: "off" };
const SEARCHING: MessageSearch = { ...NOTHING, state: "searching" };

/** The words of a query, composed so that Hangul from separate jamo meets. */
export function queryWords(query: string): readonly string[] {
  return query.normalize("NFC").split(/\s+/u).filter(Boolean);
}

/** The query as the engine takes it, or null when it would refuse it. */
function searchable(query: string): string | null {
  const text = query.normalize("NFC").trim();
  const chars = Array.from(text).length;
  return chars < MIN_CHARS ||
    chars > MAX_CHARS ||
    CONTROL.test(text) ||
    queryWords(text).length > MAX_WORDS
    ? null
    : text;
}

/**
 * Searches message contents for `query` once it rests. Each new query drops
 * the results, and the request, of the one before. Pass no `search` while
 * offline. An engine from before message search answers 404 and is not asked
 * again until the next connection, which may be to an updated one.
 */
export function useMessageSearch(
  search: SearchMessages | undefined,
  query: string,
): MessageSearch {
  const [unsupported, setUnsupported] = useState(false);
  if (unsupported && search === undefined) setUnsupported(false);
  const text = searchable(query);
  const now = useMemo<Query | null>(
    () =>
      search === undefined || unsupported || text === null
        ? null
        : { search, text },
    [search, unsupported, text],
  );
  const [found, setFound] = useState<Found | null>(null);
  const running = useRef<AbortController>(null);

  const load = useCallback(async (from: Found) => {
    const { signal } = (running.current = new AbortController());
    const { query, hits, next } = from;
    let result: Found;
    try {
      const page = await query.search(query.text, next, signal);
      result = {
        query,
        state: "done",
        hits: [...hits, ...page.hits],
        next: page.next,
        partial: page.partial,
      };
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof RequestError && error.status === 404) {
        setUnsupported(true);
        return;
      }
      result = { ...from, state: "failed" };
    }
    if (!signal.aborted) setFound(result);
  }, []);

  useEffect(() => {
    if (now === null) return;
    const timer = window.setTimeout(() => {
      void load({
        query: now,
        state: "searching",
        hits: [],
        next: null,
        partial: false,
      });
    }, MESSAGE_SEARCH_DELAY_MS);
    return () => {
      window.clearTimeout(timer);
      running.current?.abort();
    };
  }, [now, load]);

  if (now === null) return OFF;
  if (found?.query !== now) return SEARCHING;
  return {
    ...found,
    more: () => {
      if (found.state === "searching") return;
      const again: Found = { ...found, state: "searching" };
      setFound(again);
      void load(again);
    },
  };
}

/**
 * What to say below the results: `titles` tells whether any chat matches by
 * title, `messages` how many messages show. Never that nothing matches while
 * older messages are left to search.
 */
export function searchNote(
  { state, next, partial }: MessageSearch,
  titles: boolean,
  messages: number,
): string | null {
  switch (state) {
    case "off":
      return titles ? null : t("roster.search.none");
    case "searching":
      return t("roster.messages.searching");
    case "failed":
      return t("roster.messages.failed");
    case "done":
      if (next !== null)
        return partial || messages === 0 ? t("roster.messages.partial") : null;
      if (messages > 0) return null;
      return t(titles ? "roster.messages.none" : "roster.messages.noneAtAll");
  }
}

/** The label of the option that calls `more`, or null without one. */
export function moreLabel(
  { state, next, partial, more }: MessageSearch,
  messages: number,
): string | null {
  if (more === null || (state === "done" && next === null)) return null;
  if (state === "failed" || next === null) return t("roster.messages.again");
  return t(
    partial || messages === 0
      ? "roster.messages.older"
      : "roster.messages.more",
  );
}

export interface Piece {
  readonly text: string;
  readonly match: boolean;
}

/**
 * `text` in pieces, split where any of `words` matches it, in any case and
 * also within a word. Pieces are plain text for the caller to render.
 */
export function highlight(
  text: string,
  words: readonly string[],
): readonly Piece[] {
  const source = text.normalize("NFC");
  // Lowercase text can be longer than its source, so each of its units knows
  // the character it came from.
  let folded = "";
  const starts: number[] = [];
  const ends: number[] = [];
  let at = 0;
  for (const char of source) {
    folded += char.toLowerCase();
    while (starts.length < folded.length) {
      starts.push(at);
      ends.push(at + char.length);
    }
    at += char.length;
  }

  const matches: { readonly start: number; end: number }[] = [];
  for (const word of words) {
    let key = "";
    for (const char of word) key += char.toLowerCase();
    if (key === "") continue;
    for (
      let from = folded.indexOf(key);
      from !== -1;
      from = folded.indexOf(key, from + key.length)
    ) {
      matches.push({
        start: starts[from] ?? 0,
        end: ends[from + key.length - 1] ?? at,
      });
    }
  }
  matches.sort((a, b) => a.start - b.start);
  // Words can overlap or touch, such as "ab" and "bc" in "abc".
  const ranges: typeof matches = [];
  for (const match of matches) {
    const last = ranges.at(-1);
    if (last !== undefined && match.start <= last.end)
      last.end = Math.max(last.end, match.end);
    else ranges.push(match);
  }

  const pieces: Piece[] = [];
  let shown = 0;
  for (const { start, end } of ranges) {
    if (start > shown)
      pieces.push({ text: source.slice(shown, start), match: false });
    pieces.push({ text: source.slice(start, end), match: true });
    shown = end;
  }
  if (shown < source.length)
    pieces.push({ text: source.slice(shown), match: false });
  return pieces;
}
