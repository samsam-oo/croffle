import { LoaderCircle, Sparkles } from "lucide-react";
import { useState, type KeyboardEvent, type MouseEvent } from "react";

import { Button, cn } from "../../ui";
import { useFloatingList } from "../ai/floatingList";
import { ListOption } from "./ChatListOptions";

const DISCLOSURE =
  "The helper model gets chat and folder titles, bot names, short excerpts of your messages, chat topics and keywords from titles of chats already in folders.";
/** What the first press asks of a screen reader's user. */
const ASK =
  "Press Organize again to sort loose chats into folders, or Escape to cancel.";

/**
 * Whether a press is one of its own: 0 for a key or assistive technology, 1
 * for a click, more for the rest of what the browser counts as a
 * double-click.
 */
const separate = (event: MouseEvent) => event.detail <= 1;

/** A held Enter would press again and again. */
function ignoreHeldEnter(event: KeyboardEvent) {
  if (event.key === "Enter" && event.repeat) event.preventDefault();
}

/** "Organize" among the list options, which asks the same way. */
export function OrganizeOption({
  onOrganize,
}: {
  readonly onOrganize: () => void;
}) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <ListOption
        icon={Sparkles}
        onClick={(event) => {
          if (!asking) setAsking(true);
          else if (separate(event)) onOrganize();
        }}
        onKeyDown={ignoreHeldEnter}
      >
        {asking ? "Confirm organize" : "Organize"}
      </ListOption>
      <p role="status" className="sr-only">
        {asking ? ASK : null}
      </p>
    </>
  );
}

/**
 * "Organize", which asks before it starts: the first press opens the icon
 * button to the left, where it shows its name. The icon stays where it is,
 * so a separate second press there, or on the name, confirms.
 * Only the rest of what the browser counts as a double-click and a held
 * Enter confirm nothing. Escape takes the question back and keeps the focus
 * on the button; a press outside, the focus leaving (`useFloatingList`), and
 * `disabled` take it back too.
 *
 * It is one button throughout, so it keeps the focus, also at work (`busy`),
 * when it takes no press.
 */
export function OrganizeButton({
  busy,
  disabled,
  onOrganize,
}: {
  readonly busy: boolean;
  readonly disabled: boolean;
  readonly onOrganize: () => void;
}) {
  const [asking, setAsking] = useState(false);
  if (asking && disabled) setAsking(false);
  const { root, trigger, onKeyDown, onBlur } = useFloatingList<HTMLDivElement>(
    asking,
    setAsking,
  );

  const press = (event: MouseEvent<HTMLButtonElement>) => {
    if (busy) return;
    if (!asking) {
      // WebKit does not focus a pressed button; Escape needs it focused.
      event.currentTarget.focus();
      setAsking(true);
    } else if (separate(event)) {
      setAsking(false);
      onOrganize();
    }
  };

  return (
    <div
      ref={root}
      className="flex shrink-0 items-center"
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onMouseDown={(event) => {
        // In WebKit a press on a button takes the focus away, which would
        // take the question back before the click.
        if (asking) event.preventDefault();
      }}
    >
      <Button
        ref={trigger}
        variant={asking ? "secondary" : "ghost"}
        size="icon"
        aria-label={
          asking ? "Confirm organize" : busy ? "Organizing…" : "Organize"
        }
        title={
          asking
            ? `Confirm: ${DISCLOSURE}`
            : busy
              ? "Organizing…"
              : "Organize: sort loose chats into folders by topic"
        }
        disabled={disabled}
        // At work it stays focusable, so keyboard use keeps its place.
        aria-disabled={busy || undefined}
        aria-busy={busy || undefined}
        onClick={press}
        onKeyDown={ignoreHeldEnter}
        // The padding centers the icon while closed and holds it there as
        // the button opens.
        className={cn(
          `
            w-max min-w-8 justify-end rounded-md pr-2 text-xs
            aria-disabled:cursor-not-allowed aria-disabled:opacity-50
            aria-disabled:hover:bg-transparent
            aria-disabled:hover:text-muted-foreground
            aria-disabled:active:bg-transparent
            aria-disabled:active:text-muted-foreground
            max-lg:text-base
            pointer-coarse:w-max pointer-coarse:min-w-12 pointer-coarse:pr-4
          `,
          // Shrinking around its middle, the open button would move the icon.
          asking && "motion-safe:not-aria-disabled:active:scale-100",
        )}
      >
        <span
          data-open={asking}
          className="organize-label duration-200 ease-standard"
        >
          <span className="overflow-hidden">
            <span
              className="
                block pr-1 pl-2
                pointer-coarse:pr-2 pointer-coarse:pl-3
              "
            >
              Organize
            </span>
          </span>
        </span>
        {busy ? (
          <LoaderCircle
            aria-hidden="true"
            className="size-4 shrink-0 sign-in-spinner"
          />
        ) : (
          <Sparkles aria-hidden="true" className="size-4 shrink-0" />
        )}
      </Button>
      <p role="status" className="sr-only">
        {asking ? ASK : null}
      </p>
    </div>
  );
}
