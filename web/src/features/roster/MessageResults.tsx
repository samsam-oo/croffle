import { useLayoutEffect, useRef } from "react";

import { t } from "../../i18n";
import { Button, cn } from "../../ui";
import { chatTime, useToday } from "./chatTime";
import {
  highlight,
  moreLabel,
  type FoundMessage,
  type MessageSearch,
} from "./messageSearch";

/** The row that goes on searching, where `treeKeys` finds it. */
const MORE = "messages:more";
const ROW = `
  w-full min-w-0 justify-start py-2 text-left text-sm font-normal
  max-lg:py-3 max-lg:text-lg
`;

/** The text of a found message, in the wide panel and the narrow list. */
export function MessageResult({
  message,
  words,
}: {
  readonly message: FoundMessage;
  readonly words: readonly string[];
}) {
  const { title, speaker, hidden, createdAtMs, snippet } = message;
  const time = chatTime(createdAtMs, useToday());
  return (
    <span className="flex min-w-0 flex-1 flex-col whitespace-normal">
      <span className="flex min-w-0 items-baseline gap-2">
        <span className="min-w-0 truncate font-medium">{title}</span>
        <span
          className="
            max-w-1/3 shrink-0 truncate text-sm font-normal
            text-muted-foreground
          "
        >
          <span className="sr-only">, </span>
          {speaker}
        </span>
        {hidden ? (
          <span className="shrink-0 text-xs font-normal text-muted-foreground">
            <span className="sr-only">, </span>
            {t("chat.hidden")}
          </span>
        ) : null}
        {time === null ? null : (
          <time
            dateTime={new Date(createdAtMs).toISOString()}
            className="ml-auto shrink-0 text-xs text-muted-foreground"
          >
            <span className="sr-only">, </span>
            {time}
          </time>
        )}
      </span>
      <span className="sr-only">: </span>
      <bdi
        className="
          line-clamp-2 text-sm wrap-anywhere text-muted-foreground
          max-lg:text-base
        "
      >
        {highlight(snippet, words).map(({ text, match }, index) =>
          match ? (
            <mark key={index} className="mention-highlight text-foreground">
              {text}
            </mark>
          ) : (
            text
          ),
        )}
      </bdi>
    </span>
  );
}

/** The messages under the chats the narrow list filters in place. */
export function MessageRows({
  search,
  messages,
  words,
}: {
  readonly search: MessageSearch;
  readonly messages: readonly FoundMessage[];
  readonly words: readonly string[];
}) {
  const { state, more } = search;
  const section = useRef<HTMLElement>(null);
  /** The place in the section where further messages will start. */
  const resume = useRef<number | null>(null);

  // Go on from the first further message, unless the user moved elsewhere.
  useLayoutEffect(() => {
    if (resume.current === null || state === "searching") return;
    const place = resume.current;
    resume.current = null;
    const focused = document.activeElement;
    if (
      focused !== document.body &&
      !(focused instanceof HTMLElement && focused.dataset["treeRow"] === MORE)
    )
      return;
    const rows =
      section.current?.querySelectorAll<HTMLElement>("[data-tree-row]");
    (rows?.[place] ?? rows?.[rows.length - 1])?.focus();
  }, [state]);

  const label = moreLabel(search, messages.length);
  if (messages.length === 0 && label === null) return null;
  return (
    <section ref={section} aria-label={t("roster.messages.title")}>
      <h3
        className="
          roster-label text-xs font-medium text-muted-foreground
          max-lg:text-base
        "
      >
        {t("roster.messages.title")}
      </h3>
      <ul className="flex flex-col">
        {messages.map((message) => (
          <li key={message.key} className="flex">
            <Button
              variant="ghost"
              size="sm"
              data-tree-row={message.key}
              onClick={message.open}
              className={cn(ROW, "text-foreground")}
            >
              <MessageResult message={message} words={words} />
            </Button>
          </li>
        ))}
        {label === null || more === null ? null : (
          <li key={MORE} className="flex">
            <Button
              variant="ghost"
              size="sm"
              data-tree-row={MORE}
              aria-disabled={state === "searching" || undefined}
              onClick={() => {
                resume.current = messages.length;
                more();
              }}
              className={cn(ROW)}
            >
              {label}
            </Button>
          </li>
        )}
      </ul>
    </section>
  );
}
