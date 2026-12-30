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

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  matchesShortcut,
  place,
  Tooltip,
  useShortcuts,
  type Anchor,
} from "../../ui";
import type { Format } from "./format";

interface Tool {
  /** The format, which is also the name of its shortcut. */
  readonly format: Format;
  readonly label: PlainKey;
  readonly icon: LucideIcon;
  /** The end of the toolbar its tooltip lines up with; centered without. */
  readonly align?: "start" | "end";
}

const TOOLS: readonly Tool[] = [
  { format: "bold", label: "composer.format.bold", icon: Bold, align: "start" },
  {
    format: "italic",
    label: "composer.format.italic",
    icon: Italic,
    align: "start",
  },
  {
    format: "strikethrough",
    label: "composer.format.strikethrough",
    icon: Strikethrough,
  },
  { format: "code", label: "composer.format.code", icon: Code, align: "end" },
  {
    format: "quote",
    label: "composer.format.quote",
    icon: TextQuote,
    align: "end",
  },
];

/** The format a key press in the message field asks for, if any. */
export function shortcutFormat(
  event: KeyboardEvent<HTMLElement>,
): Format | null {
  return (
    TOOLS.find((tool) => matchesShortcut(event.nativeEvent, tool.format))
      ?.format ?? null
  );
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
  const shortcuts = useShortcuts();
  const [active, setActive] = useState(0);
  const toolbar = useRef<HTMLDivElement>(null);
  const tools = useRef<(HTMLButtonElement | null)[]>([]);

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
      aria-label={t("composer.format")}
      aria-controls={controls}
      data-slot="format-tools"
      className="
        fixed z-modal flex w-max animate-pop-in gap-1 rounded-xl
        bg-surface-raised px-1 text-foreground shadow-md
      "
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onContextMenu={(event) => {
        event.preventDefault();
      }}
    >
      {TOOLS.map((tool, index) => {
        const Icon = tool.icon;
        // Static, so the tooltip lines up with the toolbar, which stays
        // within the viewport and is wider than any tooltip, and not with a
        // tool at its end. The vertical padding is here, not on the toolbar,
        // so the pointer can move from the tool onto its tooltip.
        return (
          <Tooltip
            key={tool.format}
            label={t(tool.label)}
            shortcut={shortcuts.label(tool.format)}
            align={tool.align}
            className="static py-1"
          >
            {(trigger) => (
              <Button
                ref={(node) => {
                  tools.current[index] = node;
                }}
                {...trigger}
                size="icon"
                variant="ghost"
                aria-keyshortcuts={shortcuts.aria(tool.format)}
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
