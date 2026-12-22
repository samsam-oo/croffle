import {
  Bold,
  Code,
  Italic,
  Strikethrough,
  TextQuote,
  type LucideIcon,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
} from "react";
import { createPortal } from "react-dom";

import { Button, place, Tooltip, type Anchor } from "../../ui";
import type { Format } from "./format";

interface Tool {
  readonly format: Format;
  readonly label: string;
  readonly icon: LucideIcon;
  /** The letter that formats with Ctrl, or Command on Apple systems. */
  readonly key?: "B" | "I";
}

const TOOLS: readonly Tool[] = [
  { format: "bold", label: "Bold", icon: Bold, key: "B" },
  { format: "italic", label: "Italic", icon: Italic, key: "I" },
  { format: "strikethrough", label: "Strikethrough", icon: Strikethrough },
  { format: "code", label: "Inline code", icon: Code },
  { format: "quote", label: "Quote", icon: TextQuote },
];

/** Whether shortcuts use Command instead of Ctrl, as on Apple systems. */
function apple(): boolean {
  return /Mac|iPhone|iPad|iPod/u.test(navigator.userAgent);
}

/**
 * The format a key press in the message field asks for: Ctrl+B or Ctrl+I,
 * Command on Apple systems, where Ctrl+B moves the caret. Presses that an
 * input method is composing are left alone. The letter comes from the
 * layout, or from the key's position where the layout has no Latin letter.
 */
export function shortcutFormat(
  event: KeyboardEvent<HTMLElement>,
): Format | null {
  if (event.nativeEvent.isComposing || event.key === "Process") {
    return null;
  }
  const mac = apple();
  const command = mac ? event.metaKey : event.ctrlKey;
  const other = mac ? event.ctrlKey : event.metaKey;
  if (!command || other || event.altKey || event.shiftKey) {
    return null;
  }
  const letter = /^[a-z]$/iu.test(event.key)
    ? event.key.toUpperCase()
    : event.code.replace(/^Key/u, "");
  return TOOLS.find((tool) => tool.key === letter)?.format ?? null;
}

/**
 * A floating toolbar of quiet icon buttons, opened just above `anchor`, that
 * put Markdown into the message field `controls`: Bold, Italic,
 * Strikethrough, Inline code, and Quote. Opened from the keyboard, the first
 * tool takes focus, with the arrow keys, Home, and End between the tools;
 * otherwise focus stays in the field. A press never takes focus from the
 * field, so its selection stays; each tool's tooltip names it and shows its
 * shortcut. Escape and Tab close it and return focus to the field; a press
 * outside, resizing, or focus leaving both close it. A press on an element
 * that controls the toolbar leaves that element to toggle it.
 */
export function FormatTools({
  id,
  controls,
  anchor,
  keyboard,
  onFormat,
  onClose,
}: {
  readonly id: string;
  /** ID of the message field. */
  readonly controls: string;
  readonly anchor: Anchor;
  /** Whether a key opened the toolbar, so its first tool takes focus. */
  readonly keyboard: boolean;
  readonly onFormat: (format: Format) => void;
  readonly onClose: () => void;
}) {
  const [active, setActive] = useState(0);
  const toolbar = useRef<HTMLDivElement>(null);
  const tools = useRef<(HTMLButtonElement | null)[]>([]);
  const mac = apple();

  const dismiss = useCallback(() => {
    if (toolbar.current?.contains(document.activeElement) === true) {
      document.getElementById(controls)?.focus({ preventScroll: true });
    }
    onClose();
  }, [controls, onClose]);

  useLayoutEffect(() => {
    if (toolbar.current === null) {
      return;
    }
    place(toolbar.current, anchor, true);
    if (keyboard) {
      tools.current[0]?.focus({ preventScroll: true });
    }
  }, [anchor, keyboard]);

  useEffect(() => {
    const outside = (event: Event) => {
      const target = event.target;
      if (
        !(target instanceof Element) ||
        (toolbar.current?.contains(target) !== true &&
          target.closest(`[aria-controls="${id}"]`) === null)
      ) {
        dismiss();
      }
    };
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("resize", dismiss);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("resize", dismiss);
    };
  }, [id, dismiss]);

  const onBlur = (event: FocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget;
    if (
      next !== null &&
      !event.currentTarget.contains(next) &&
      next.id !== controls
    ) {
      onClose();
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      dismiss();
      return;
    }
    const last = TOOLS.length - 1;
    const moves: Record<string, number> = {
      ArrowRight: active === last ? 0 : active + 1,
      ArrowLeft: active === 0 ? last : active - 1,
      Home: 0,
      End: last,
    };
    const next = moves[event.key];
    if (next !== undefined) {
      event.preventDefault();
      setActive(next);
      tools.current[next]?.focus();
    }
  };

  return createPortal(
    <div
      ref={toolbar}
      id={id}
      role="toolbar"
      aria-label="Formatting"
      aria-controls={controls}
      data-slot="format-tools"
      className="
        fixed z-modal flex w-max animate-fade-in gap-1 rounded-xl
        bg-surface-raised p-1 text-foreground shadow-md
      "
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onContextMenu={(event) => {
        event.preventDefault();
      }}
    >
      {TOOLS.map((tool, index) => {
        const Icon = tool.icon;
        const key = tool.key;
        return (
          <Tooltip
            key={tool.format}
            label={tool.label}
            shortcut={
              key === undefined ? undefined : mac ? `⌘${key}` : `Ctrl+${key}`
            }
          >
            {(trigger) => (
              <Button
                ref={(node) => {
                  tools.current[index] = node;
                }}
                {...trigger}
                size="icon"
                variant="ghost"
                aria-keyshortcuts={
                  key === undefined
                    ? undefined
                    : mac
                      ? `Meta+${key}`
                      : `Control+${key}`
                }
                tabIndex={index === active ? 0 : -1}
                onMouseDown={(event) => {
                  // Keep focus, and with it the selection, in the field.
                  event.preventDefault();
                }}
                onFocus={() => {
                  setActive(index);
                }}
                onClick={() => {
                  onFormat(tool.format);
                }}
              >
                <Icon aria-hidden="true" className="size-4" />
              </Button>
            )}
          </Tooltip>
        );
      })}
    </div>,
    document.body,
  );
}
