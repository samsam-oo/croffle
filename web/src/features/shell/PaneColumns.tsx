import {
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { t } from "../../i18n";
import { cn, glide } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { offerDock, useDock } from "../screen/dock";
import { usePaneGlide } from "../screen/usePaneGlide";
import {
  loadRosterWidth,
  loadScreenWidth,
  rosterBox,
  saveRosterWidth,
  saveScreenWidth,
  screenBox,
  type PaneBox,
} from "./paneWidths";

declare module "react" {
  interface CSSProperties {
    /**
     * The bot list's width in CSS px, also while the Inbox has its place. Read
     * by `workspace-columns` and `rail-list`.
     */
    "--workspace-roster"?: number | undefined;
    /** The width of the screen's column beside the chat, as above. */
    "--workspace-screen"?: number | undefined;
  }
}

/** How far an arrow key moves the divider, in CSS px. */
const STEP = 16;

/** A divider being dragged. */
interface Drag {
  readonly pointerId: number;
  /** Pointer x where the drag started, in CSS px. */
  readonly x: number;
  /** The pane's box when the drag started; the drag stays within it. */
  readonly box: PaneBox;
  /** The width dragged to; null until the pointer moves. */
  readonly width: number | null;
}

/** `width` rounded and kept within `box`. */
function within(box: PaneBox, width: number): number {
  return Math.min(box.max, Math.max(box.min, Math.round(width)));
}

/**
 * What a divider that resizes one pane remembers of its drag. `outward` is 1
 * where moving it right widens the pane, and -1 where moving it left does. It
 * goes away with `shown`, which ends a drag without saving.
 */
function useDivider(outward: 1 | -1, shown: boolean) {
  const [drag, setDrag] = useState<Drag | null>(null);
  if (drag !== null && !shown) {
    setDrag(null);
  }
  const cancel = () => {
    setDrag(null);
  };

  const handlers = (
    box: PaneBox | null,
    chosen: boolean,
    /** Saves a width, or with undefined the default. */
    save: (width: number | undefined) => void,
  ) => ({
    onPointerDown: (event: PointerEvent<HTMLDivElement>) => {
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
      setDrag({
        pointerId: event.pointerId,
        x: event.clientX,
        box,
        width: null,
      });
    },
    onPointerMove: (event: PointerEvent<HTMLDivElement>) => {
      if (drag?.pointerId !== event.pointerId) {
        return;
      }
      const moved = (event.clientX - drag.x) * outward;
      const width = within(drag.box, drag.box.width + moved);
      if (width !== (drag.width ?? drag.box.width)) {
        setDrag({ ...drag, width });
      }
    },
    onPointerUp: (event: PointerEvent<HTMLDivElement>) => {
      if (drag?.pointerId !== event.pointerId) {
        return;
      }
      // Use the release position even if the last move hasn't rendered.
      const moved = (event.clientX - drag.x) * outward;
      const width = within(drag.box, drag.box.width + moved);
      // A press, or a drag back to where it started, saves nothing.
      if (width !== drag.box.width) {
        save(width);
      }
      setDrag(null);
    },
    onPointerCancel: cancel,
    onLostPointerCapture: cancel,
    onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => {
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
          width = box.width - STEP * outward;
          break;
        case "ArrowRight":
          width = box.width + STEP * outward;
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
    },
    onDoubleClick: () => {
      if (chosen) {
        save(undefined);
      }
    },
    "aria-valuenow": box?.width,
    "aria-valuemin": box?.min,
    "aria-valuemax": box?.max,
    "data-dragging": drag === null ? undefined : "",
  });

  /** `width` is the one dragged to, not saved yet. */
  return { width: drag?.width ?? undefined, handlers };
}

/** The line between two panes. During capture it keeps the resize cursor. */
function Divider({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      data-slot="pane-resizer"
      className={cn(
        `
          group relative z-sticky row-start-1 my-2 cursor-col-resize touch-none
          select-none
          data-dragging:before:fixed data-dragging:before:inset-0
        `,
        className,
      )}
      {...props}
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
  );
}

/**
 * The workspace grid: the bot list, the conversation, and while a screen is
 * docked a column for its window, which lies over that from outside
 * (screen/dock.ts). On wide screens the dividers between them are dragged or
 * moved with the arrow keys (Home and End for the smallest and largest width)
 * and reset to the default with a double click. A chosen width is saved on
 * this device; while the window has no room for it, the pane is narrower
 * without forgetting it. The Inbox in the bot list's place shares the width,
 * but is never narrower than its messages need. When that moves the
 * conversation, it is laid out once and glides there with the Inbox, and so it
 * does with a screen that comes to its side or leaves it.
 *
 * Until a width is chosen for the bot list, the default in tokens.css applies
 * untouched. The panes come in as children, so a drag re-renders the grid
 * and its dividers, never the chat.
 */
export function PaneColumns({
  wide,
  inbox = false,
  slides = false,
  covered = false,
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
  /** Settings occupies the grid; its background dividers stay out of use. */
  readonly covered?: boolean;
  readonly conversation?: RefObject<HTMLElement | null>;
  readonly rosterId: string;
  readonly children: ReactNode;
}) {
  const grid = useRef<HTMLDivElement>(null);
  const plate = useRef<HTMLDivElement>(null);
  const [preferred, setPreferred] = useState(loadRosterWidth);
  const [screenPreferred, setScreenPreferred] = useState(loadScreenWidth);
  const [room, setRoom] = useState<{ width: number; rem: number } | null>(null);
  const dock = useDock();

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

  const rosterDivider = useDivider(1, wide && !covered);
  const chosen = rosterDivider.width ?? preferred;
  const measured = wide && room !== null && room.width > 0 ? room : null;
  // Known before a window docks, so that it goes right to its place.
  const screenDivider = useDivider(
    -1,
    wide && !covered && dock.window !== null,
  );
  const beside =
    measured === null
      ? null
      : screenBox(
          screenDivider.width ?? screenPreferred,
          chosen,
          measured.width,
          measured.rem,
          inbox,
        );
  const docked = beside !== null && dock.window !== null;
  const box =
    measured === null
      ? null
      : rosterBox(chosen, measured.width, measured.rem, inbox, docked);

  // Its own also under the Inbox, which the style sheet gives what it needs.
  const list =
    chosen !== undefined && measured !== null
      ? rosterBox(chosen, measured.width, measured.rem, false, docked).width
      : undefined;

  const offered = beside?.width ?? null;
  useLayoutEffect(() => {
    offerDock(offered);
  }, [offered]);
  useLayoutEffect(
    () => () => {
      offerDock(null);
    },
    [],
  );

  const railWidth = box?.width;
  /** What the screen's column takes at the other side of the conversation. */
  const screenWidth = docked ? beside.width : 0;
  const shown = useRef({ inbox, railWidth, screenWidth });
  const gliding = useRef<Animation | null>(null);
  useLayoutEffect(() => {
    const before = shown.current;
    shown.current = { inbox, railWidth, screenWidth };
    if (before.inbox === inbox) return;
    const pane = conversation?.current ?? null;
    // Half of what the columns beside it give or take: the messages stand in
    // the middle of the pane, so they leave from where they were.
    const by =
      ((railWidth ?? 0) -
        (before.railWidth ?? railWidth ?? 0) -
        (screenWidth - before.screenWidth)) /
      2;
    if (slides && pane !== null && by !== 0) {
      gliding.current = glide(pane, by, gliding.current);
    } else gliding.current?.cancel();
  }, [conversation, inbox, railWidth, screenWidth, slides]);
  useLayoutEffect(
    () => () => {
      gliding.current?.cancel();
    },
    [wide],
  );

  usePaneGlide(conversation, plate);

  /** Saves `width`, or without one the default. */
  const save = (width: number | undefined) => {
    setPreferred(width);
    saveRosterWidth(width);
  };
  useLocalAction("pane_width", ({ width }) => {
    if (width === null) {
      save(undefined);
    } else if (box === null || room === null) {
      throw new Error(t("shell.act.noWidth"));
    } else {
      // Of the chat list, also while the Inbox stands in its place.
      save(rosterBox(width, room.width, room.rem).width);
    }
  });

  return (
    <div
      ref={grid}
      data-inbox={wide && inbox ? "" : undefined}
      style={{
        "--workspace-roster": list,
        "--workspace-screen": docked ? beside.width : undefined,
      }}
      className="
        grid min-h-0 flex-1 grid-cols-1
        max-lg:grid-rows-1
        lg:workspace-columns lg:bg-sidebar
      "
    >
      <div
        ref={plate}
        aria-hidden="true"
        className="
          pointer-events-none fixed hidden origin-top-left bg-background
        "
      />
      {children}
      {/* Widen toward the chat, not over the roster scrollbar. */}
      {wide ? (
        <Divider
          inert={covered}
          aria-hidden={covered || undefined}
          aria-label={t(inbox ? "shell.resize.inbox" : "shell.resize.list")}
          aria-controls={rosterId}
          className="col-start-2 -ml-1 w-3 justify-self-start"
          {...rosterDivider.handlers(box, preferred !== undefined, save)}
        />
      ) : null}
      {/* In the gap beside the chat, and for a finger a little over its end. */}
      {docked ? (
        <Divider
          inert={covered}
          aria-hidden={covered || undefined}
          aria-label={t("screen.resizeDocked")}
          aria-controls={dock.window}
          className="
            col-start-2 w-2 justify-self-end
            pointer-coarse:w-4
          "
          {...screenDivider.handlers(
            beside,
            screenPreferred !== undefined,
            (width) => {
              setScreenPreferred(width);
              saveScreenWidth(width);
            },
          )}
        />
      ) : null}
    </div>
  );
}
