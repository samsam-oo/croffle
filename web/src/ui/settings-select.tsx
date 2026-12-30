import { CheckIcon, ChevronsUpDownIcon } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
} from "react";

import { cn } from "./cn";
import { place } from "./place";

/** One choice of a `SettingsSelect`. */
interface SettingsSelectOption {
  readonly value: string | number;
  /** All that the list, and the button once chosen, show for it. */
  readonly label: string;
  /** Shown, and possibly the current value, but not to be picked. */
  readonly disabled?: boolean | undefined;
}

export type SettingsSelectProps = Omit<
  ComponentProps<"button">,
  | "children"
  | "className"
  | "onBlur"
  | "onChange"
  | "onClick"
  | "onKeyUp"
  | "role"
  | "type"
  | "value"
> & {
  readonly value: string | number;
  readonly options: readonly SettingsSelectOption[];
  /** Use input-sized text and let long selected values wrap below `lg`. */
  readonly mobileField?: boolean;
  /** Another option was picked; its value as a string, as a select's is. */
  readonly onValueChange: (value: string) => void;
  /** The current option was picked again, after the list closes. */
  readonly onReselect?: (() => void) | undefined;
};

/** Gap between the button and its list, in px (spacing 1). */
const GAP = 4;
/** Distance kept from the edges of the viewport and dialog, as `place`. */
const EDGE = 8;
/** How long after a letter the next one continues the same word. */
const TYPING_MS = 500;
const OPENERS = ["ArrowDown", "ArrowUp", "Enter", " "];

/**
 * A label as typed text is compared to it. Decomposed, so that the letters a
 * Korean keyboard sends one by one match the start of a syllable.
 */
function fold(text: string): string {
  return text.normalize("NFKD").toLocaleLowerCase();
}

/**
 * Sizes and places the list at its parent, which is as large as the button:
 * at least as wide, on the side of it with enough room, else with more, and
 * lined up with its right edge where it would leave the dialog or viewport.
 */
function fit(list: HTMLElement) {
  const box = list.parentElement?.getBoundingClientRect();
  if (box === undefined) {
    return;
  }
  const { offsetTop: ceiling, height } = window.visualViewport ?? {
    offsetTop: 0,
    height: window.innerHeight,
  };
  const room =
    Math.max(box.top - ceiling, ceiling + height - box.bottom) - GAP - EDGE;
  list.style.setProperty("--popup-min-width", `${String(box.width)}px`);
  list.style.setProperty("--popup-room", `${String(Math.floor(room))}px`);
  const width = list.offsetWidth;
  const edge =
    list.closest('[data-slot="dialog-content"]')?.getBoundingClientRect()
      .right ?? Infinity;
  place(list, {
    left: box.left + width > edge - EDGE ? box.right - width : box.left,
    right: box.right,
    top: box.top - GAP,
    bottom: box.bottom + GAP,
  });
}

/**
 * A compact select for a settings row, on the same soft fill as `Input`: a
 * button (`role="combobox"`) that shows the chosen label and opens the
 * options as a list, the chosen one checked. Give it an `aria-label`, or an
 * `id` for a `<label>`. It is as wide as the chosen label and never wider
 * than its box: a long one truncates here, or wraps on a phone, where the box
 * may be narrower than the label, as it does in the list.
 *
 * The focus stays on the button; the arrow keys, Home, End, and typing move
 * the highlight over the options that can be picked, as the pointer does.
 * Only Enter, Space, or a press picks, and only another option than the
 * current one reports `onValueChange`, once the list is closed and the
 * button focused. Picking the current option reports `onReselect` if given.
 * Escape, Tab, a press outside, and the focus leaving close
 * the list and change nothing. Escape then reaches nothing else, and a press
 * outside the dialog around does not dismiss that dialog.
 *
 * The list is in the top layer (a popover, where the browser has them) but
 * stays inside the dialog's DOM, so no pane clips it and the dialog's focus
 * trap and hiding of the rest of the page include it.
 */
export function SettingsSelect({
  value,
  options,
  onValueChange,
  onReselect,
  mobileField = false,
  onKeyDown,
  ...props
}: SettingsSelectProps) {
  const ownId = useId();
  const listId = useId();
  const root = useRef<HTMLSpanElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const typed = useRef({ text: "", at: 0 });
  /** The pointer set the highlight, so the list must not scroll under it. */
  const pointed = useRef(false);
  const [open, setOpen] = useState(false);
  /** The value of the highlighted option. */
  const [active, setActive] = useState("");

  if (open && props.disabled === true) {
    setOpen(false);
  }

  const triggerId = props.id ?? ownId;
  const current = String(value);
  const indexOf = (wanted: string) =>
    options.findIndex((option) => String(option.value) === wanted);
  const selected = options[indexOf(current)];
  const activeIndex = open ? indexOf(active) : -1;

  useLayoutEffect(() => {
    const popup = list.current;
    if (!open || popup === null) {
      return;
    }
    if ("showPopover" in popup) {
      popup.popover = "manual";
      popup.showPopover();
    }
    const refit = () => {
      fit(popup);
    };
    const onScroll = ({ target }: Event) => {
      const wrapper = popup.parentElement;
      if (
        wrapper === null ||
        !(target instanceof Node && target.contains(wrapper))
      ) {
        return;
      }
      if (target instanceof Element) {
        const pane = target.getBoundingClientRect();
        const box = wrapper.getBoundingClientRect();
        if (box.bottom < pane.top || box.top > pane.bottom) {
          setOpen(false);
          return;
        }
      }
      refit();
    };
    // A label forwards its click to the button, even from outside the wrapper.
    const trigger = root.current?.querySelector("button") ?? null;
    const inside = (target: Node) => {
      if (popup.contains(target)) return true;
      return (
        trigger !== null &&
        (trigger.contains(target) ||
          (target instanceof Element &&
            target.closest("label")?.control === trigger))
      );
    };
    const onMouseDown = (event: MouseEvent) => {
      // Keep focus until click. WebKit blurs even on the already focused
      // button; closing on that blur would make the click open it again.
      if (event.target instanceof Node && inside(event.target)) {
        event.preventDefault();
      }
    };
    const onPointerDown = (event: PointerEvent) => {
      const { target } = event;
      if (!(target instanceof Node) || inside(target)) {
        return;
      }
      if (
        popup.closest('[data-slot="dialog-content"]')?.contains(target) ===
        false
      ) {
        event.stopPropagation();
      }
      setOpen(false);
    };
    // On the window: a dialog listens in the document's capture phase.
    const onEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
      }
    };
    const listening = new AbortController();
    const { signal } = listening;
    const capture = { capture: true, signal };
    window.addEventListener("keydown", onEscape, capture);
    document.addEventListener("pointerdown", onPointerDown, capture);
    document.addEventListener("mousedown", onMouseDown, capture);
    // Capture: scrolling panes do not bubble their scroll events.
    window.addEventListener("scroll", onScroll, capture);
    window.addEventListener("resize", refit, { signal });
    window.visualViewport?.addEventListener("resize", refit, { signal });
    window.visualViewport?.addEventListener("scroll", refit, { signal });
    return () => {
      listening.abort();
    };
  }, [open]);

  // Again for options that arrive while the list is open.
  useLayoutEffect(() => {
    if (open && list.current !== null) {
      fit(list.current);
    }
  }, [open, options]);

  // Only the list scrolls to the highlight, never the pane behind it.
  useLayoutEffect(() => {
    const popup = list.current;
    const option = popup?.querySelector<HTMLElement>("[data-active]") ?? null;
    if (!open || pointed.current || popup === null || option === null) {
      return;
    }
    const top = option.offsetTop - GAP;
    const bottom = option.offsetTop + option.offsetHeight + GAP;
    if (top < popup.scrollTop) {
      popup.scrollTop = top;
    } else if (bottom > popup.scrollTop + popup.clientHeight) {
      popup.scrollTop = bottom - popup.clientHeight;
    }
  }, [open, active]);

  const highlight = (option: SettingsSelectOption, byPointer = false) => {
    pointed.current = byPointer;
    setActive(String(option.value));
  };

  const show = () => {
    const first =
      selected !== undefined && selected.disabled !== true
        ? selected
        : options.find(({ disabled }) => disabled !== true);
    if (first !== undefined) {
      highlight(first);
    }
    typed.current = { text: "", at: 0 };
    setOpen(true);
  };

  const pick = (option: SettingsSelectOption | undefined) => {
    if (option === undefined || option.disabled === true) {
      return;
    }
    // Before the change is reported: callers may move the focus on.
    root.current?.querySelector("button")?.focus({ preventScroll: true });
    setOpen(false);
    const next = String(option.value);
    if (next !== current) {
      onValueChange(next);
    } else {
      onReselect?.();
    }
  };

  /** Highlights the nearest option to pick after `from`, or before it. */
  const move = (from: number, step: 1 | -1) => {
    let index = from + step;
    while (options[index]?.disabled === true) {
      index += step;
    }
    const next = options[index];
    if (next !== undefined) {
      highlight(next);
    }
  };

  /** Highlights the next match; one letter again and again walks them all. */
  const typeAhead = (key: string, typing: boolean, at: number) => {
    const text = typing ? typed.current.text + key : key;
    typed.current = { text, at };
    const walking = text === key.repeat(text.length);
    const query = fold(walking ? key : text);
    const from = open ? activeIndex : indexOf(current);
    const start = Math.max(0, walking ? from + 1 : from);
    for (let offset = 0; offset < options.length; offset += 1) {
      const option = options[(start + offset) % options.length];
      if (
        option !== undefined &&
        option.disabled !== true &&
        fold(option.label).startsWith(query)
      ) {
        highlight(option);
        return;
      }
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    onKeyDown?.(event);
    if (event.defaultPrevented || event.ctrlKey || event.metaKey) {
      return;
    }
    const { key, timeStamp } = event;
    if (key === "Tab") {
      setOpen(false);
      return;
    }
    const typing =
      open &&
      typed.current.text !== "" &&
      timeStamp - typed.current.at < TYPING_MS;
    if (key.length === 1 && !event.altKey && (key !== " " || typing)) {
      if (!open) {
        show();
      }
      typeAhead(key, typing, timeStamp);
    } else if (!open) {
      if (!OPENERS.includes(key)) {
        return;
      }
      show();
    } else if (key === "Enter" || key === " ") {
      pick(options[activeIndex]);
    } else if (key === "ArrowDown") {
      move(activeIndex, 1);
    } else if (key === "ArrowUp") {
      move(activeIndex, -1);
    } else if (key === "Home") {
      move(-1, 1);
    } else if (key === "End") {
      move(options.length, -1);
    } else {
      return;
    }
    event.preventDefault();
  };

  return (
    <span ref={root} className="inline-flex max-w-full min-w-0">
      <button
        data-slot="settings-select"
        {...props}
        id={triggerId}
        type="button"
        role="combobox"
        value={current}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-activedescendant={
          activeIndex >= 0 ? `${listId}-${String(activeIndex)}` : undefined
        }
        onClick={(event) => {
          // Safari does not focus a pressed button.
          event.currentTarget.focus({ preventScroll: true });
          if (open) {
            setOpen(false);
          } else {
            show();
          }
        }}
        onBlur={() => {
          setOpen(false);
        }}
        onKeyDown={handleKeyDown}
        onKeyUp={(event) => {
          // Firefox clicks on Space even when its keydown was handled.
          if (event.key === " ") {
            event.preventDefault();
          }
        }}
        className={cn(
          `
            inline-flex min-h-8 max-w-full min-w-0 cursor-pointer items-center
            gap-2 rounded-full bg-input py-1 pr-2 pl-3 text-left text-sm
            text-foreground transition-colors duration-150 ease-standard
            select-none
            hover:bg-muted
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
            disabled:cursor-not-allowed disabled:opacity-50
            aria-expanded:bg-muted
            aria-invalid:inset-ring-2 aria-invalid:inset-ring-destructive
            pointer-coarse:min-h-11
          `,
          mobileField && "max-lg:text-lg",
        )}
      >
        <span
          className={cn(
            "min-w-0",
            mobileField
              ? `
                max-lg:wrap-anywhere max-lg:whitespace-normal
                lg:truncate
              `
              : `
                truncate
                max-sm:wrap-break-word max-sm:whitespace-normal
              `,
          )}
        >
          {selected?.label}
        </span>
        <ChevronsUpDownIcon
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </button>
      {open ? (
        <div
          ref={list}
          id={listId}
          data-slot="settings-select-list"
          role="listbox"
          // The button's own name, from its `aria-label` or `<label>`.
          aria-labelledby={props["aria-labelledby"] ?? triggerId}
          // Not a tab stop of its own, as a scroller else is.
          tabIndex={-1}
          // Don't let a wrapping label also click the trigger after a pick.
          onClick={(event) => {
            event.preventDefault();
          }}
          className="
            fixed z-overlay flex animate-pop-in flex-col overflow-y-auto
            overscroll-contain rounded-xl bg-popover p-1 text-foreground
            shadow-md
          "
        >
          {options.map((option, index) => {
            const chosen = option === selected;
            return (
              <div
                key={option.value}
                id={`${listId}-${String(index)}`}
                role="option"
                aria-selected={chosen}
                aria-disabled={option.disabled === true ? true : undefined}
                data-active={index === activeIndex ? "" : undefined}
                onPointerMove={() => {
                  if (option.disabled !== true) {
                    highlight(option, true);
                  }
                }}
                onClick={() => {
                  pick(option);
                }}
                className={cn(
                  `
                    flex min-h-8 shrink-0 cursor-pointer items-center gap-3
                    rounded-lg px-2 py-1 text-left text-base select-none
                    aria-disabled:cursor-not-allowed aria-disabled:opacity-50
                    data-active:bg-popover-active
                    pointer-coarse:min-h-11 pointer-coarse:text-lg
                  `,
                  mobileField && "max-lg:text-lg",
                  chosen && "font-medium",
                )}
              >
                <span className="min-w-0 flex-1 wrap-break-word">
                  {option.label}
                </span>
                <CheckIcon
                  aria-hidden="true"
                  className={cn("size-4 shrink-0", !chosen && "invisible")}
                />
              </div>
            );
          })}
        </div>
      ) : null}
    </span>
  );
}
