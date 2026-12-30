import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { glide } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import {
  loadRosterWidth,
  rosterBox,
  saveRosterWidth,
  type PaneBox,
} from "./paneWidths";

declare module "react" {
  interface CSSProperties {
    /**
     * The bot list's width in CSS px, also while the Inbox has its place. Read
     * by `workspace-columns` and `rail-list`.
     */
    "--workspace-roster"?: number | undefined;
  }
}

/** How far an arrow key moves the divider, in CSS px. */
const STEP = 16;

/** The divider being dragged. */
interface Drag {
  readonly pointerId: number;
  /** Pointer x where the drag started, in CSS px. */
  readonly x: number;
  /** The bot list's box when the drag started; the drag stays within it. */
  readonly box: PaneBox;
  /** The width dragged to; null until the pointer moves. */
  readonly width: number | null;
}

/** `width` rounded and kept within `box`. */
function within(box: PaneBox, width: number): number {
  return Math.min(box.max, Math.max(box.min, Math.round(width)));
}

/**
 * The workspace grid (the bot list and the conversation, in that order). On
 * wide screens a divider between them is dragged or moved with the arrow
 * keys (Home and End for the bot list's smallest and largest width) and
 * reset to the default with a double click. A chosen width is
 * saved on this device; while the window has no room for it, the bot list is
 * narrower without forgetting it. The Inbox in its place shares the width,
 * but is never narrower than its messages need. When that moves the
 * conversation, it is laid out once and glides there with the Inbox.
 *
 * Until a width is chosen, the default in tokens.css applies
 * untouched. The panes come in as children, so a drag re-renders the grid
 * and its divider, never the chat.
 */
export function PaneColumns({
  wide,
  inbox = false,
  slides = false,
  conversation,
  rosterId,
  children,
}: {
  /** Whether the panes show side by side. */
  readonly wide: boolean;
  /** Whether the Inbox has the bot list's place. */
  readonly inbox?: boolean;
  /** Whether the Inbox slides to and from that place. */
  readonly slides?: boolean;
  readonly conversation?: RefObject<HTMLElement | null>;
  readonly rosterId: string;
  readonly children: ReactNode;
}) {
  const grid = useRef<HTMLDivElement>(null);
  const [preferred, setPreferred] = useState(loadRosterWidth);
  const [room, setRoom] = useState<{ width: number; rem: number } | null>(null);
  const [drag, setDrag] = useState<Drag | null>(null);

  // A divider that goes away (the window narrows) ends its drag without
  // saving.
  if (drag !== null && !wide) {
    setDrag(null);
  }

  // Measured before the first paint (ResizeObserver reports a new target
  // before then), so a saved width shows from the first frame; the limits
  // follow the window. Without ResizeObserver, window resizes do.
  useLayoutEffect(() => {
    const element = grid.current;
    if (!wide || element === null) {
      return;
    }
    const measure = () => {
      const width = element.clientWidth;
      const rem = Number.parseFloat(
        getComputedStyle(document.documentElement).fontSize,
      );
      setRoom((last) =>
        last?.width === width && last.rem === rem ? last : { width, rem },
      );
    };
    if (typeof ResizeObserver === "undefined") {
      measure();
      window.addEventListener("resize", measure);
      return () => {
        window.removeEventListener("resize", measure);
      };
    }
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [wide]);

  const chosen = drag?.width ?? preferred;
  const box =
    wide && room !== null && room.width > 0
      ? rosterBox(chosen, room.width, room.rem, inbox)
      : null;
  const list =
    chosen !== undefined && room !== null && box !== null
      ? rosterBox(chosen, room.width, room.rem).width
      : undefined;

  const railWidth = box?.width;
  const shown = useRef({ inbox, railWidth });
  const gliding = useRef<Animation | null>(null);
  useLayoutEffect(() => {
    const before = shown.current;
    shown.current = { inbox, railWidth };
    if (before.inbox === inbox) return;
    const pane = conversation?.current ?? null;
    // Half of what the column gives or takes: the messages stand in the
    // middle of the pane, so they leave from where they were.
    const by = ((railWidth ?? 0) - (before.railWidth ?? railWidth ?? 0)) / 2;
    if (slides && pane !== null && by !== 0) {
      gliding.current = glide(pane, by, gliding.current);
    } else gliding.current?.cancel();
  }, [conversation, inbox, railWidth, slides]);
  useLayoutEffect(
    () => () => {
      gliding.current?.cancel();
    },
    [wide],
  );

  /** Saves `width`, or without one the default. */
  const save = (width: number | undefined) => {
    setPreferred(width);
    saveRosterWidth(width);
  };
  useLocalAction("pane_width", ({ width }) => {
    if (width === null) {
      save(undefined);
    } else if (box === null || room === null) {
      throw new Error("The chat list has no width to set in a narrow window.");
    } else {
      // Of the chat list, also while the Inbox stands in its place.
      save(rosterBox(width, room.width, room.rem).width);
    }
  });

  const start = (event: PointerEvent<HTMLDivElement>) => {
    if (
      !event.isPrimary ||
      event.button !== 0 ||
      drag !== null ||
      box === null
    ) {
      return;
    }
    // No text selection while dragging; focus comes here so Escape cancels.
    event.preventDefault();
    event.currentTarget.focus();
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag({ pointerId: event.pointerId, x: event.clientX, box, width: null });
  };
  const follow = (event: PointerEvent<HTMLDivElement>) => {
    if (drag?.pointerId !== event.pointerId) {
      return;
    }
    // Use the release position even if the last move hasn't rendered.
    const width = within(drag.box, drag.box.width + event.clientX - drag.x);
    if (event.type === "pointerup") {
      // A press, or a drag back to where it started, saves nothing.
      if (width !== drag.box.width) {
        save(width);
      }
      setDrag(null);
    } else if (width !== (drag.width ?? drag.box.width)) {
      setDrag({ ...drag, width });
    }
  };
  const press = (event: KeyboardEvent<HTMLDivElement>) => {
    if (drag !== null) {
      if (event.key === "Escape") {
        event.preventDefault();
        event.currentTarget.releasePointerCapture(drag.pointerId);
        setDrag(null);
      }
      return;
    }
    if (box === null) {
      return;
    }
    let width: number;
    switch (event.key) {
      case "ArrowLeft":
        width = box.width - STEP;
        break;
      case "ArrowRight":
        width = box.width + STEP;
        break;
      case "Home":
        width = box.min;
        break;
      case "End":
        width = box.max;
        break;
      default:
        return;
    }
    event.preventDefault();
    width = within(box, width);
    if (width !== box.width) {
      save(width);
    }
  };

  return (
    <div
      ref={grid}
      data-inbox={wide && inbox ? "" : undefined}
      style={{ "--workspace-roster": list }}
      className="
        grid min-h-0 flex-1 grid-cols-1
        max-lg:grid-rows-1
        lg:workspace-columns lg:bg-sidebar
      "
    >
      {children}
      {wide ? (
        <div
          role="separator"
          tabIndex={0}
          aria-orientation="vertical"
          aria-label={inbox ? "Resize Inbox" : "Resize bot list"}
          aria-controls={rosterId}
          aria-valuenow={box?.width}
          aria-valuemin={box?.min}
          aria-valuemax={box?.max}
          data-slot="pane-resizer"
          data-dragging={drag === null ? undefined : ""}
          onPointerDown={start}
          onPointerMove={follow}
          onPointerUp={follow}
          onPointerCancel={() => {
            setDrag(null);
          }}
          onLostPointerCapture={() => {
            setDrag(null);
          }}
          onKeyDown={press}
          onDoubleClick={() => {
            if (preferred !== undefined) {
              save(undefined);
            }
          }}
          // Widen toward the chat, not over the roster scrollbar. During
          // capture keep the resize cursor even past the width limits.
          className="
            group relative z-sticky col-start-2 row-start-1 my-2 -ml-1 w-3
            cursor-col-resize touch-none justify-self-start select-none
            data-dragging:before:fixed data-dragging:before:inset-0
          "
        >
          <span
            aria-hidden="true"
            className="
              pointer-events-none absolute inset-y-0 left-0.5 my-auto h-10 w-1
              rounded-full bg-transparent transition-colors
              group-hover:bg-muted-foreground/50
              group-focus-visible:bg-ring group-focus-visible:ring-2
              group-focus-visible:ring-ring/30
              group-data-dragging:bg-muted-foreground/75
            "
          />
        </div>
      ) : null}
    </div>
  );
}
