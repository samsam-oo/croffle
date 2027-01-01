import { useLayoutEffect, useRef } from "react";

import { cn } from "../../../ui";
import { Arrival } from "../Arrival";
import { Lane } from "../Lane";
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
  disabled,
  shown,
  group,
  arriving,
}: {
  readonly request: AskRequest;
  readonly botName: string;
  readonly deviceKey: string;
  readonly onSubmit: (submission: Submission) => Promise<void>;
  /** The newest picture of the bot's screen, as a `data:` URL. */
  readonly screenshot: string | undefined;
  readonly onOpenBrowser: () => void;
  readonly disabled: boolean;
  readonly shown: boolean;
  /** In a group chat, whose bots' lane is past an avatar column. */
  readonly group: boolean;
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
          sm:pr-12
          sm:max-lg:mt-6
          lg:gap-2 lg:pr-10
        `,
        !shown && "hidden",
      )}
    >
      {/* The inputs need a phone's full width. */}
      <Lane named={group} className="max-sm:hidden" />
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
          disabled={disabled}
        />
      </Arrival>
    </li>
  );
}
