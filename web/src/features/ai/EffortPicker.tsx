import { CheckIcon, ChevronDownIcon, GaugeIcon } from "lucide-react";
import { useId, useState } from "react";

import { t } from "../../i18n";
import { Button, cn } from "../../ui";
import { focusPickerButton, useFloatingList } from "./floatingList";
import { type ModelOption, effortLabel, effortOptions } from "./models";

/**
 * The effort of a step or of one chat: a quiet gauge button that names the
 * current level and opens the levels as a short list, one per line, the
 * current one checked. Picking one, or Escape (which leaves Settings open),
 * closes the list and returns the focus to the button; the arrow keys,
 * Home, and End walk it; a press outside or the focus leaving closes it
 * without moving the focus (`useFloatingList`).
 *
 * For a step, `undefined` and `""` are Auto, and Auto is reported as
 * `undefined`. With `chat`, `undefined` follows `saved` (the bot's first
 * step, shown as that level, filled only while overridden), `""` is Auto,
 * and Default reports `undefined`; its hint names the saved level. The
 * levels are those the CLI reports for `model` (for Auto, its default's);
 * a current level it does not list still shows. The button names the
 * level as an effort ("High effort"), so it never reads like the model's
 * Auto.
 *
 * For a step, the button (with a chevron, like the account's) is an item of
 * the caller's `flex flex-wrap` line, and the list floats 4px over it while
 * all of it fits there, else under it where more of it shows
 * (`step-popover`), capped to what the Settings pane shows, with the current
 * level scrolled into view. With `chat`, the button shows only the level in
 * the pill of the chat header, from which the list hangs, and on mobile also
 * the gauge, under the message field, where the list floats above it
 * (`composer-menu`). Either way nothing in the flow moves.
 */
export function EffortPicker({
  label,
  models,
  model,
  value,
  saved,
  chat = false,
  onChange,
}: {
  /** "Effort 1", "Effort for this chat": the list's name, and the start of the button's. */
  readonly label: string;
  /** The account's models (`useModels`): null while first loading, empty when unavailable. */
  readonly models: readonly ModelOption[] | null;
  readonly model: string;
  readonly value: string | undefined;
  /** With `chat`: the bot's saved effort, empty or absent for Auto. */
  readonly saved?: string | undefined;
  readonly chat?: boolean;
  readonly onChange: (value: string | undefined) => void;
}) {
  const groupId = useId();
  const [open, setOpen] = useState(false);
  const levels = effortOptions(models, model);
  const current = value ?? "";
  const choices =
    current === "" || levels.includes(current) ? levels : [...levels, current];
  // A step with no level to offer has nothing to pick; a chat can still
  // switch between Default and Auto.
  const disabled = !chat && choices.length === 0;
  const shown = open && !disabled;
  const { root, trigger, list, attributes, close, onKeyDown, onBlur } =
    useFloatingList<HTMLSpanElement>(
      shown,
      setOpen,
      chat ? undefined : "above",
    );

  const following = chat && value === undefined;
  const savedText = effortLabel(saved ?? "");
  const text = following ? savedText : effortLabel(current);
  const changed = chat ? value !== undefined : current !== "";

  const pick = (next: string | undefined) => {
    close();
    onChange(next);
  };

  const choice = (
    name: string,
    pressed: boolean,
    next: string | undefined,
    hint?: string,
  ) => (
    <Button
      key={next ?? "@default"}
      variant="ghost"
      size="sm"
      aria-pressed={pressed}
      title={hint}
      onClick={() => {
        pick(next);
      }}
      className="
        w-full justify-between gap-3 rounded-lg px-2 text-left text-sm
        font-normal
        aria-pressed:bg-transparent aria-pressed:text-foreground
        aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
        aria-pressed:active:bg-secondary
        max-lg:py-1 max-lg:text-lg max-lg:whitespace-normal
      "
    >
      <span
        className="
          min-w-0 wrap-anywhere
          lg:truncate
        "
      >
        {name}
      </span>
      <CheckIcon
        aria-hidden="true"
        className={cn("size-4 shrink-0", !pressed && "invisible")}
      />
    </Button>
  );

  const fullName = t("ai.effort.full", { label, level: text });

  return (
    <span
      ref={root}
      className={cn(
        // Bound the effort's share, including the gauge, not the model.
        chat
          ? `
            flex shrink-0 composer-popover-anchor
            max-lg:max-w-2/5 max-lg:self-stretch
          `
          : "relative flex max-w-full min-w-0",
      )}
      data-settings-escape={shown ? "" : undefined}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onMouseDown={focusPickerButton}
    >
      <Button
        ref={trigger}
        variant="ghost"
        size="sm"
        disabled={disabled}
        aria-label={fullName}
        title={chat ? fullName : undefined}
        aria-expanded={shown}
        aria-controls={shown ? groupId : undefined}
        onClick={() => {
          if (shown) close();
          else setOpen(true);
        }}
        className={cn(
          "max-w-full min-w-0 shrink rounded-full px-2 text-sm",
          chat
            ? `
              max-lg:rounded-xl max-lg:px-1 max-lg:text-base
              lg:px-3 lg:text-xs
              lg:hover:bg-secondary
            `
            : "max-lg:text-lg max-lg:whitespace-normal",
          changed && "bg-surface text-foreground",
          changed && chat && "lg:bg-secondary",
        )}
      >
        <GaugeIcon
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0
              composer-tight:hidden
            `,
            chat && "lg:hidden",
          )}
        />
        <span
          className={cn(
            `
              min-w-0 wrap-anywhere
              lg:truncate
            `,
            chat &&
              `
                max-lg:composer-label
                lg:max-w-20
              `,
          )}
        >
          {chat ? text : t("ai.effort.short", { level: text })}
        </span>
        {chat ? null : (
          <ChevronDownIcon
            aria-hidden="true"
            className={cn(
              `
                size-4 shrink-0 text-muted-foreground transition-transform
                duration-150 ease-standard
              `,
              shown && "rotate-180",
            )}
          />
        )}
      </Button>
      {shown ? (
        <div
          ref={list}
          id={groupId}
          role="group"
          aria-label={label}
          {...attributes}
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          className={cn(
            chat
              ? `
                composer-menu composer-popover origin-bottom
                lg:origin-top-right
              `
              : "step-popover step-effort-width",
            `
              z-overlay flex animate-pop-in flex-col overflow-y-auto
              overscroll-contain rounded-xl bg-surface-raised p-1
              text-foreground shadow-md
              focus-visible:outline-none
            `,
          )}
        >
          <div
            aria-hidden="true"
            className="
              px-2 pt-1 pb-0.5 text-base font-medium wrap-anywhere
              text-muted-foreground
              lg:text-xs
            "
          >
            {t("ai.effort")}
            {chat ? <span className="lg:hidden">{` · ${text}`}</span> : null}
          </div>
          {chat
            ? choice(
                t("ai.default"),
                following,
                undefined,
                t("ai.effort.saved", { level: savedText }),
              )
            : null}
          {choice(
            effortLabel(""),
            chat ? value === "" : current === "",
            chat ? "" : undefined,
          )}
          {choices.map((level) =>
            choice(effortLabel(level), current === level, level),
          )}
        </div>
      ) : null}
    </span>
  );
}
