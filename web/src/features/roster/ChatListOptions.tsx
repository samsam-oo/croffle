import { Menu } from "lucide-react";
import { useId, useRef, useState } from "react";

import { haptic } from "../../ios";
import { Button, Switch, useLongPress } from "../../ui";
import { useFloatingList } from "../ai/floatingList";

/**
 * How the chat list looks, in a small panel under its button, which a tap
 * opens on release and a long press before it. A change
 * applies at once and leaves the panel open. Escape closes it and returns
 * the focus to the button; a press outside or the focus leaving closes it
 * without moving the focus (`useFloatingList`).
 */
export function ChatListOptions({
  compact,
  onCompactChange,
}: {
  readonly compact: boolean;
  readonly onCompactChange: (compact: boolean) => void;
}) {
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
        aria-label="Chat list options"
        title="Chat list options"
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
        className="rounded-md"
      >
        <Menu aria-hidden="true" className="size-4" />
      </Button>
      {open ? (
        <div
          ref={list}
          id={panelId}
          role="group"
          aria-label="Chat list options"
          // Focusable, so a press on its padding keeps the focus inside.
          tabIndex={-1}
          // Right under the button, which is taller on touch.
          className="
            absolute top-8 right-0 z-overlay mt-1 origin-top-right rounded-xl
            bg-surface-raised p-1 text-foreground shadow-md
            focus-visible:outline-none
            motion-safe:animate-pop-in
            pointer-coarse:top-12
          "
        >
          {/* A press on the text works the switch too. */}
          <label
            className="
              flex cursor-pointer items-center gap-4 rounded-lg px-2 text-sm
              whitespace-nowrap select-none
              hover:bg-muted
            "
          >
            <span aria-hidden="true">Compact Mode</span>
            <Switch
              label="Compact Mode"
              checked={compact}
              onCheckedChange={onCompactChange}
            />
          </label>
        </div>
      ) : null}
    </div>
  );
}
