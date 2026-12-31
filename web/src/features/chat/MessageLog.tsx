import { ArrowDown } from "lucide-react";
import type { ReactNode } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { Arrival } from "./Arrival";
import type { MessageLogView } from "./useMessageLog";

/**
 * The room a chat's log has, above its message field: MessageLog, LogEdges
 * right after it, and what floats over them, which stays within it.
 */
export function LogArea({ children }: { readonly children: ReactNode }) {
  return (
    <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      {children}
    </div>
  );
}

/**
 * The scrolling log of a chat, of every kind: `children` are its entries, one
 * list item for each key `log` was given (see useMessageLog). A short thread
 * stands at the bottom, by the message field.
 */
export function MessageLog({
  log: { scroller, runway: top, content, list, onScroll, joining, short },
  label,
  busy,
  older = false,
  runway,
  empty = null,
  blank,
  asks,
  veiled = false,
  children,
}: {
  readonly log: MessageLogView;
  readonly label: string;
  /** Messages are still to come, so assistive technology waits. */
  readonly busy?: boolean;
  /** Older messages are left to load. */
  readonly older?: boolean;
  /** Shown in the room above the messages while there are more. */
  readonly runway?: ReactNode;
  /** In place of the entries while the log is `blank`. */
  readonly empty?: ReactNode;
  readonly blank: boolean;
  /** The last entries are open questions. */
  readonly asks?: boolean;
  /** Laid out, but not to be seen yet. */
  readonly veiled?: boolean;
  readonly children: ReactNode;
}) {
  return (
    // The scrolling log takes focus, so the keyboard can scroll it too. It is
    // the containing block of what it positions, such as visually hidden
    // names, so nothing in it reaches past it to scroll the page.
    <div
      ref={scroller}
      role="log"
      tabIndex={0}
      aria-label={label}
      aria-busy={busy}
      onScroll={onScroll}
      className="
        peer relative flex min-h-0 flex-1 log-clear flex-col overflow-y-auto
        overscroll-contain px-3
        focus-visible:outline-none
        max-lg:focus-visible:inset-ring-2 max-lg:focus-visible:inset-ring-ring
        sm:px-6
      "
    >
      {/* A fast scroll can move past the first loaded message before
          its page arrives, without ever losing the whole thread. */}
      {(older || joining) && !short ? (
        <div
          ref={top}
          data-slot="history-runway"
          className="flex h-3/4 shrink-0 items-center justify-center"
        >
          {runway}
        </div>
      ) : null}
      {/* A touch screen that shows the chat alone at sm and up, such
          as a phone on its side, has little height once the keyboard
          is up: the last message sits almost at the log's bottom. */}
      <div
        ref={content}
        className="
          mx-auto flex w-full thread-width flex-1 flex-col overflow-y-clip py-3
          lg:log-clear-start lg:pb-8
          sm:max-lg:pointer-coarse:pb-1
          sm:max-lg:pointer-fine:py-6
        "
      >
        {blank ? (
          empty
        ) : (
          <ol
            ref={list}
            data-asks={asks === true || undefined}
            className={cn("isolate mt-auto log-rows", veiled && "invisible")}
          >
            {children}
          </ol>
        )}
      </div>
    </div>
  );
}

/** What an empty chat says, below `greeting`, who it is with. */
export function EmptyLog({
  greeting,
  title,
}: {
  readonly greeting?: ReactNode;
  readonly title?: ReactNode;
}) {
  const t = useT();
  return (
    <div className="flex flex-1 items-center justify-center">
      <div className="flex max-w-full flex-col items-center gap-3 text-center">
        {greeting}
        <div className="flex max-w-full flex-col gap-0.5">
          {title === undefined ? null : (
            <p className="truncate text-base font-medium">{title}</p>
          )}
          <p className="text-sm text-muted-foreground">{t("chat.log.empty")}</p>
        </div>
      </div>
    </div>
  );
}

/**
 * What floats over the end of the log, in a row right above the message
 * field. In a `short` one it has a place of its own, below the messages.
 */
export function LogFoot({
  short,
  children,
}: {
  readonly short: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "pointer-events-none z-sticky flex flex-col",
        short ? "shrink-0" : "absolute inset-0",
      )}
    >
      <div
        className="
          mt-auto flex shrink-0 flex-wrap items-center justify-center gap-2 px-4
        "
      >
        {children}
      </div>
      {/* The room below them, which a very short log gives up first,
          so they are not cut off at its top. */}
      <div aria-hidden="true" className="h-4" />
    </div>
  );
}

/** Takes the reader back to the end of the log. */
export function JumpToLatest({
  log,
  arriving,
  onJump,
}: {
  readonly log: Pick<MessageLogView, "jumpToLatest" | "focus">;
  /** The chat is in sight, so the button arrives softly. */
  readonly arriving: boolean;
  /** Called on the way, before the log takes the focus. */
  readonly onJump?: (() => void) | undefined;
}) {
  const t = useT();
  return (
    <Arrival arriving={arriving} className="flex">
      <Button
        variant="secondary"
        size="sm"
        className="pointer-events-auto rounded-full shadow-sm"
        onClick={() => {
          log.jumpToLatest();
          onJump?.();
          // The button goes away; the log keeps the keyboard's place.
          log.focus();
        }}
      >
        <ArrowDown aria-hidden="true" className="size-4" />
        {t("chat.log.jump")}
      </Button>
    </Arrival>
  );
}
