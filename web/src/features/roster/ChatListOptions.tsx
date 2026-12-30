import { Ellipsis, LoaderCircle, Menu, type LucideIcon } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { t } from "../../i18n";
import { haptic } from "../../ios";
import { Button, cn, Switch, useLongPress, type ButtonProps } from "../../ui";
import { useFloatingList } from "../ai/floatingList";

/** An action among the list options, before the switch. */
export function ListOption({
  icon: Icon,
  children,
  ...props
}: Omit<ButtonProps, "variant" | "size" | "className"> & {
  readonly icon: LucideIcon;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      className="
        w-full justify-start gap-2 rounded-lg px-2 text-sm font-normal
        text-foreground
      "
      {...props}
    >
      <Icon
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      {children}
    </Button>
  );
}

/**
 * How the chat list looks, in a small panel by its button, which a tap
 * opens on release and a long press before it. At the foot of the wide rail
 * it opens upward and holds the list's `actions` too, given how to close it;
 * its button turns while the list is `busy` with one of them. A change
 * applies at once and leaves the panel open. Escape closes it and returns
 * the focus to the button; a press outside or the focus leaving closes it
 * without moving the focus (`useFloatingList`).
 */
export function ChatListOptions({
  compact,
  onCompactChange,
  actions,
  busy = false,
}: {
  readonly compact: boolean;
  readonly onCompactChange: (compact: boolean) => void;
  readonly actions?: ((close: () => void) => ReactNode) | undefined;
  readonly busy?: boolean;
}) {
  const Icon = busy ? LoaderCircle : actions === undefined ? Menu : Ellipsis;
  const panelId = useId();
  const [open, setOpen] = useState(false);
  const { root, trigger, list, close, onKeyDown, onBlur } =
    useFloatingList<HTMLDivElement>(open, setOpen);
  const followTouch = useLongPress();
  /** Whether the panel was open as the last press on the button began. */
  const pressedOpen = useRef(false);
  const show = () => {
    haptic("selection");
    setOpen(true);
  };

  return (
    <div
      ref={root}
      className="relative flex shrink-0"
      onKeyDown={onKeyDown}
      onBlur={onBlur}
    >
      <Button
        ref={trigger}
        variant="ghost"
        size="icon"
        aria-label={t("roster.options")}
        title={t("roster.options")}
        aria-expanded={open}
        aria-controls={open ? panelId : undefined}
        onPointerDown={() => {
          pressedOpen.current = open;
        }}
        onClick={(event) => {
          if (open) {
            close();
          } else if (event.detail !== 0 && pressedOpen.current) {
            // WebKit does not focus a pressed button, so the focus leaving
            // the panel closed it before this click. A click from a key
            // (detail 0) has no press of its own.
            event.currentTarget.focus();
          } else {
            show();
          }
        }}
        onTouchStart={(event) => {
          // Open already, it closes on the click of the release.
          if (open) return;
          followTouch(event, () => {
            show();
            return true;
          });
        }}
        aria-busy={busy || undefined}
        className={cn(actions === undefined && "rounded-md")}
      >
        <Icon
          aria-hidden="true"
          className={cn("size-4", busy && "sign-in-spinner")}
        />
      </Button>
      {open ? (
        <div
          ref={list}
          id={panelId}
          role="group"
          aria-label={t("roster.options")}
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          className={cn(
            `
              absolute right-0 z-overlay rounded-xl bg-surface-raised p-1
              text-foreground shadow-md
              focus-visible:outline-none
              motion-safe:animate-pop-in
            `,
            actions === undefined
              ? // Right under the button, which is taller on touch.
                `
                  top-8 mt-1 origin-top-right
                  pointer-coarse:top-12
                `
              : "roster-options mb-1 origin-bottom-right",
          )}
        >
          {actions?.(close)}
          {/* A press on the text works the switch too. */}
          <label
            className="
              flex cursor-pointer items-center justify-between gap-4 rounded-lg
              px-2 text-sm whitespace-nowrap select-none
              hover:bg-muted
            "
          >
            <span aria-hidden="true">{t("roster.options.compact")}</span>
            <Switch
              label={t("roster.options.compact")}
              checked={compact}
              onCheckedChange={onCompactChange}
            />
          </label>
        </div>
      ) : null}
    </div>
  );
}
