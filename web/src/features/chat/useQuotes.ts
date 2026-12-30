import {
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { useT } from "../../i18n";
import type { ChatEvent, Engine } from "../connection";
import { Kept } from "./kept";
import { readersOf, shownMentions, type Participant } from "./mention";
import { loadedQuotes, Quotes, type Known } from "./quotes";
import { quoteText } from "./quoteText";
import type { Quoted } from "./ReplyQuote";
import { attachmentsLabel } from "./text";
import type { Item } from "./timeline";

const LOADING: Quoted = { state: "loading" };
const GONE: Quoted = { state: "gone" };

/**
 * The messages that those among `items` and the `draft` answer, by their
 * cursors: as loaded here, else as the engine tells. One that could not be
 * read shows as loading, and is asked for again once the chat shows again or
 * the engine is back.
 */
export function useQuotes({
  engine: { key, log = 0, status, quotes: read },
  sessionId,
  items,
  events,
  draft,
  visible,
  revision,
  nameOf,
  participants,
  mentionable,
}: {
  readonly engine: Pick<Engine, "key" | "log" | "status" | "quotes">;
  readonly sessionId: bigint;
  readonly items: readonly Item[];
  readonly events: readonly ChatEvent[];
  /** The cursor of the message the draft answers, or 0. */
  readonly draft: bigint;
  readonly visible: boolean;
  /** Changes when messages were taken back, or came back. */
  readonly revision: bigint;
  readonly nameOf: (botId: bigint) => string;
  /** Whom the bots' messages can mention. */
  readonly participants: readonly Participant[] | undefined;
  /** Whom the user's can. */
  readonly mentionable: readonly Participant[];
}): ReadonlyMap<string, Quoted> {
  // Cursors of another log, or another engine's, mean nothing here.
  const scope = `${key}:${String(log)}`;
  const [held, setHeld] = useState(() => ({ scope, quotes: new Quotes() }));
  if (held.scope !== scope) {
    setHeld({ scope, quotes: new Quotes() });
  }
  const { quotes } = held;
  // What was known then may show no longer.
  const told = useRef({ quotes, sessionId, revision });
  useEffect(() => {
    const last = told.current;
    told.current = { quotes, sessionId, revision };
    if (
      last.quotes === quotes &&
      last.sessionId === sessionId &&
      last.revision !== revision
    ) {
      quotes.forget(sessionId);
    }
  }, [quotes, sessionId, revision]);
  const known = useSyncExternalStore(quotes.subscribe, () =>
    quotes.of(sessionId),
  );
  const [kept] = useState(() => ({
    cursors: new Kept<readonly bigint[]>(),
    missing: new Kept<readonly bigint[]>(),
    shown: new Kept<ReadonlyMap<string, Quoted>>(),
  }));
  const cursors = useMemo(() => {
    const answered = new Set(
      items.map((item) => (item.type === "user" ? item.replyTo : 0n)),
    );
    answered.add(draft);
    answered.delete(0n);
    return kept.cursors.of([...answered]);
  }, [kept, items, draft]);
  const loaded = useMemo(
    () => loadedQuotes(items, events, cursors),
    [items, events, cursors],
  );
  const missing = useMemo(
    () =>
      kept.missing.of(
        cursors.filter((cursor) => !loaded.has(cursor) && !known.has(cursor)),
      ),
    [kept, cursors, loaded, known],
  );
  const online = status === "online";
  const t = useT();
  useEffect(() => {
    if (read !== undefined && online && visible && missing.length > 0) {
      quotes.load(sessionId, missing, read);
    }
  }, [quotes, sessionId, missing, read, online, visible]);

  return useMemo(() => {
    const shownAs = (message: Known | undefined): Quoted => {
      if (message === undefined) return LOADING;
      if (message === null) return GONE;
      const { role, botId, text, imageCount, fileCount } = message;
      const mine = role === "user";
      const words = quoteText(
        shownMentions(
          text,
          mine ? readersOf(text, botId, mentionable) : participants,
        ),
      );
      return {
        state: "shown",
        name: mine ? null : nameOf(botId),
        text: words === "" ? attachmentsLabel(imageCount, fileCount, t) : words,
      };
    };
    return kept.shown.of(
      new Map(
        cursors.map((cursor) => [
          cursor.toString(),
          shownAs(loaded.get(cursor) ?? known.get(cursor)),
        ]),
      ),
    );
  }, [kept, cursors, loaded, known, nameOf, participants, mentionable, t]);
}
