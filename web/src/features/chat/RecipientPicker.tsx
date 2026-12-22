import { Check, ChevronDown, Plus, SearchIcon } from "lucide-react";
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";

import { useFloatingList } from "../ai/floatingList";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { searchKey } from "../roster/TreeDialogModel";
import { Button, cn, Input } from "../../ui";
import { namesOf, type Recipients } from "./recipients";

/** Avatars the button shows at most; the names say the rest. */
const SHOWN_AVATARS = 3;

/**
 * One choice that alone becomes the recipient: media, a name, a detail. Its
 * visible text names it, detail included.
 */
function Choice({
  label,
  detail,
  media,
  pressed,
  onPick,
}: {
  readonly label: string;
  readonly detail?: string | undefined;
  readonly media: ReactNode;
  readonly pressed: boolean;
  readonly onPick: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="md"
      aria-pressed={pressed}
      onClick={onPick}
      className="
        min-w-0 flex-1 justify-start gap-3 px-2 py-1 text-left font-normal
        whitespace-normal text-foreground
        aria-pressed:bg-transparent aria-pressed:text-foreground
        aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
        aria-pressed:active:bg-secondary
      "
    >
      {media}
      <span className="flex min-w-0 flex-1 flex-col items-start">
        <span
          className={cn("min-w-0 wrap-break-word", pressed && "font-medium")}
        >
          {label}
        </span>
        {detail === undefined ? null : (
          <>
            {/* Parts the words of the button's name, as under To. */}{" "}
            <span className="text-xs text-muted-foreground">{detail}</span>
          </>
        )}
      </span>
    </Button>
  );
}

/**
 * Who a new chat is to: a button naming them, whose list floats over it,
 * clear of the message field and its controls, while it fits there.
 * A press on a bot makes it the one recipient and closes the list; the
 * button at the end of its row adds it to the ones already chosen, or takes
 * it out, and keeps the list open. The first bot chosen leads. The search
 * narrows the list, and Enter in it picks the first match.
 */
export function RecipientPicker({
  bots,
  labels,
  to,
  disabled,
  onChoose,
}: {
  readonly bots: readonly Bot[];
  /** Each bot's name, told apart from others of the same name. */
  readonly labels: ReadonlyMap<number, string>;
  readonly to: Recipients;
  readonly disabled: boolean;
  readonly onChoose: (to: Recipients) => void;
}) {
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const shown = open && !disabled;
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(shown, setOpen, "above");

  const names = namesOf(to, labels);
  const several = to.length > 1;
  const full = to.length >= MAX_MEMBERS;
  const key = searchKey(query);
  const matches = bots.filter((bot) =>
    searchKey(labels.get(bot.id) ?? bot.name).includes(key),
  );

  const pick = (id: number) => {
    close();
    onChoose([id]);
  };
  const inSearch = (event: KeyboardEvent<HTMLInputElement>) => {
    // The caret's keys stay in the field; the arrows walk the list.
    if (event.key === "Home" || event.key === "End") {
      event.stopPropagation();
      return;
    }
    if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
    event.preventDefault();
    const first = matches[0];
    if (key !== "" && first !== undefined) pick(first.id);
  };

  return (
    <div
      ref={root}
      className="relative flex w-full min-w-0"
      onKeyDown={onKeyDown}
      onBlur={onBlur}
    >
      <Button
        ref={trigger}
        variant="ghost"
        title={names}
        aria-expanded={shown}
        aria-controls={shown ? listId : undefined}
        disabled={disabled}
        onClick={() => {
          if (shown) {
            close();
          } else {
            setQuery("");
            setOpen(true);
          }
        }}
        className="max-w-full min-w-0 shrink px-2 text-base text-foreground"
      >
        <span className="shrink-0 font-normal text-muted-foreground">To</span>
        {/* Parts the words of the button's name; a flex row shows no space. */}{" "}
        <span className="flex shrink-0 -space-x-2">
          {to.slice(0, SHOWN_AVATARS).map((id) => (
            <span key={id} className="flex rounded-full ring-2 ring-background">
              <BotAvatar
                name={bots.find((bot) => bot.id === id)?.name ?? ""}
                size="sm"
              />
            </span>
          ))}
        </span>
        <span className="min-w-0 truncate">{names}</span>
        <ChevronDown
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            shown && "rotate-180",
          )}
        />
      </Button>
      {shown ? (
        <div
          {...attributes}
          ref={list}
          id={listId}
          role="group"
          aria-label="Recipients"
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          className="
            step-popover z-overlay flex recipients-width flex-col gap-1
            overflow-y-auto overscroll-contain rounded-xl bg-surface-raised p-1
            text-foreground shadow-md
            focus-visible:outline-none
          "
        >
          <div className="relative flex shrink-0 items-center p-1">
            <SearchIcon
              aria-hidden="true"
              className="
                pointer-events-none absolute left-4 size-4 text-muted-foreground
              "
            />
            <Input
              type="search"
              aria-label="Search bots"
              placeholder="Search bots"
              autoComplete="off"
              spellCheck={false}
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
              onKeyDown={inSearch}
              className="pl-10"
            />
          </div>
          {matches.length === 0 ? (
            <p
              role="status"
              className="px-2 py-4 text-center text-sm text-muted-foreground"
            >
              No matching bots
            </p>
          ) : (
            <ul aria-label="Bots" className="flex flex-col">
              {matches.map((bot) => {
                const label = labels.get(bot.id) ?? bot.name;
                const on = to.includes(bot.id);
                return (
                  <li key={bot.id} className="flex items-center gap-1">
                    <Choice
                      label={label}
                      detail={several && bot.id === to[0] ? "Lead" : undefined}
                      media={<BotAvatar name={bot.name} />}
                      pressed={on}
                      onPick={() => {
                        pick(bot.id);
                      }}
                    />
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={`${on ? "Remove" : "Add"} ${label}`}
                      title={`${on ? "Remove" : "Add"} ${label}`}
                      disabled={on ? !several : full}
                      onClick={() => {
                        onChoose(
                          on
                            ? to.filter((id) => id !== bot.id)
                            : [...to, bot.id],
                        );
                      }}
                    >
                      {on ? (
                        <Check
                          aria-hidden="true"
                          className="size-4 text-foreground"
                        />
                      ) : (
                        <Plus aria-hidden="true" className="size-4" />
                      )}
                    </Button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      ) : null}
    </div>
  );
}
