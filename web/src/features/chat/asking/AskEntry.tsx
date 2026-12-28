import { useLayoutEffect, useRef } from "react";

import { cn } from "../../../ui";
import { Arrival } from "../Arrival";
import { AskCard } from "./AskCard";
import type { AskRequest, Submission } from "./types";

/**
 * An open question at the end of the log, which scrolls it whatever its
 * height. While `shown` is false, older messages end the log instead; the
 * card only hides, as it holds what the user entered.
 */
export function AskEntry({
  request,
  botName,
  deviceKey,
  onSubmit,
  screenshot,
  onOpenBrowser,
  shown,
  arriving,
}: {
  readonly request: AskRequest;
  readonly botName: string;
  readonly deviceKey: string;
  readonly onSubmit: (submission: Submission) => Promise<void>;
  /** The newest picture of the bot's screen, as a `data:` URL. */
  readonly screenshot: string | undefined;
  readonly onOpenBrowser: () => void;
  readonly shown: boolean;
  readonly arriving: boolean;
}) {
  const entry = useRef<HTMLLIElement>(null);
  // The log keeps the keyboard's place once the card it was in goes away.
  useLayoutEffect(() => {
    const element = entry.current;
    return () => {
      if (element?.contains(document.activeElement) === true) {
        element
          .closest<HTMLElement>('[role="log"]')
          ?.focus({ preventScroll: true });
      }
    };
  }, []);
  return (
    <li
      ref={entry}
      data-slot="ask"
      className={cn(
        `
          mt-4 flex gap-3
          sm:mt-6 sm:pr-12
        `,
        !shown && "hidden",
      )}
    >
      {/* The inputs need a phone's full width. */}
      <span
        aria-hidden="true"
        className="
          hidden w-8 shrink-0
          sm:block
        "
      />
      <Arrival
        arriving={arriving && shown}
        className="flex min-w-0 flex-1 flex-col"
      >
        <AskCard
          request={request}
          botName={botName}
          deviceKey={deviceKey}
          onSubmit={onSubmit}
          screenshot={screenshot}
          onOpenBrowser={onOpenBrowser}
        />
      </Arrival>
    </li>
  );
}
