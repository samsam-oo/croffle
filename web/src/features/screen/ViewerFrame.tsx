import { Maximize2, Minimize2, Pin, X } from "lucide-react";
import {
  type ReactNode,
  type RefObject,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import type { NodeInfo } from "../connection";
import { Button, cn } from "../../ui";
import type { Step } from "./lifecycle";
import { type Corner, useCorner } from "./useCorner";

/** What the Screen panel gives a viewer, whichever source it shows. */
export interface ViewerProps {
  readonly node: NodeInfo;
  /** What the picture is called: the node, for a browser after its bot. */
  readonly title: string;
  readonly deviceKey: string;
  readonly pinned: boolean;
  readonly onPin: () => void;
  readonly expanded: boolean;
  readonly onExpand: (expanded: boolean) => void;
  readonly onStop: () => void;
  /** Replaces the viewer with a new connection (through its `key`). */
  readonly onRetry: () => void;
  /** Chooses the source, under the picture. */
  readonly switcher: ReactNode;
  /** Chooses whether the bot's steps show in the chat, beside the source. */
  readonly stepsChoice: ReactNode;
  /** The step whose picture the chat waits for; null for none. */
  readonly step: Step | null;
  /**
   * Answers `step` once: with the canvas that shows what it led to, or with
   * null when the viewer has nothing of the bot's work to show.
   */
  readonly onStep: (step: Step, picture: HTMLCanvasElement | null) => void;
}

export interface ViewerStatus {
  readonly label: string;
  readonly tone: "pending" | "live" | "attention" | "ended" | "failed";
}

/**
 * The frame on the page, or null. One that replaces it in the same commit (a
 * reconnect, another source or node) renders while it is still set, and
 * goes on in its corner and size.
 */
let shown: { readonly corner: Corner; readonly expanded: boolean } | null =
  null;

/** Where the focus was in a frame being replaced; null outside a commit. */
let handedOver: "switcher" | "window" | null = null;

/**
 * A round control on the small picture, readable over any content. On touch
 * the target grows around the disc, and the focus ring stays on the disc.
 */
const ON_PICTURE = `
  pointer-events-auto bg-monitor/80 text-monitor-foreground
  focus-visible:-outline-offset-2
  aria-pressed:focus-visible:outline-primary-foreground
  pointer-coarse:bg-clip-content pointer-coarse:p-2
  pointer-coarse:focus-visible:-outline-offset-10
`;

/** While `active`, only `layer` of the page takes focus and input. */
function useModalLayer(layer: RefObject<HTMLElement | null>, active: boolean) {
  useLayoutEffect(() => {
    if (!active) {
      return;
    }
    const covered = Array.from(document.body.children).filter(
      (element) => element !== layer.current && !element.hasAttribute("inert"),
    );
    for (const element of covered) {
      element.setAttribute("inert", "");
    }
    return () => {
      for (const element of covered) {
        element.removeAttribute("inert");
      }
    };
  }, [layer, active]);
}

/**
 * The window around a live picture, floating over the page in a corner or,
 * while expanded, large, where it covers a phone. The same elements serve
 * both, so `children` (the picture, filling a flex column) stay mounted and
 * the stream runs on when it changes size. While `interactive`, keys belong
 * to the picture: only Shift+Esc, which calls `onExit`, is taken from it.
 *
 * Small, it has no panel: the header lies on the picture, what is under it
 * brings its own backing, and presses between them reach the page.
 *
 * Opening it never moves the focus; expanding and minimizing it does. One
 * that replaces another keeps its corner and the focus it held.
 */
export function ViewerFrame({
  viewer: {
    title,
    pinned,
    onPin,
    expanded,
    onExpand,
    onStop,
    switcher: sourceSwitch,
    stepsChoice,
  },
  status,
  interactive,
  children,
  footer,
  onExit,
  toolbar,
  box: givenBox,
}: {
  readonly viewer: ViewerProps;
  readonly status: ViewerStatus;
  /** The user controls what is shown; only ever while expanded. */
  readonly interactive: boolean;
  readonly children: ReactNode;
  readonly footer?: ReactNode;
  readonly onExit: () => void;
  /** Controls above the picture, only while expanded. */
  readonly toolbar?: ReactNode;
  /** Gets the window, which takes the focus a control inside it loses. */
  readonly box?: RefObject<HTMLDivElement | null>;
}) {
  const hintId = useId();
  const layer = useRef<HTMLDivElement>(null);
  const ownBox = useRef<HTMLDivElement>(null);
  const box = givenBox ?? ownBox;
  const picture = useRef<HTMLButtonElement>(null);
  const switcher = useRef<HTMLDivElement>(null);
  const wasExpanded = useRef(false);
  const [replaced] = useState(() => shown);
  const { corner, endsDrag, onKeyDown, handle } = useCorner(
    box,
    replaced?.corner ?? "top-right",
    expanded,
  );
  useModalLayer(layer, expanded);

  // It only appears to someone who did not see the one it replaces.
  const appears = replaced?.expanded !== expanded;

  useLayoutEffect(() => {
    shown = { corner, expanded };
    return () => {
      shown = null;
    };
  }, [corner, expanded]);

  // The elements are still on the page when this is cleaned up, and the
  // effects of a frame that replaces this one run right after, before the
  // microtask.
  useLayoutEffect(() => {
    const frame = box.current;
    const sources = switcher.current;
    return () => {
      const focused = document.activeElement;
      if (sources?.contains(focused) === true) {
        handedOver = "switcher";
      } else if (frame?.contains(focused) === true) {
        handedOver = "window";
      }
      queueMicrotask(() => {
        handedOver = null;
      });
    };
  }, [box]);

  useLayoutEffect(() => {
    const pressed =
      handedOver === "switcher"
        ? switcher.current?.querySelector<HTMLElement>('[aria-pressed="true"]')
        : null;
    if (expanded || handedOver !== null) {
      (pressed ?? box.current)?.focus({ preventScroll: true });
    } else if (wasExpanded.current) {
      picture.current?.focus({ preventScroll: true });
    }
    handedOver = null;
    wasExpanded.current = expanded;
  }, [box, expanded]);

  return createPortal(
    <div
      ref={layer}
      className={cn(
        expanded ? "screen-stage z-overlay flex bg-overlay" : "contents",
        expanded && appears && "animate-fade-in",
      )}
      onClick={(event) => {
        if (event.target === event.currentTarget && !interactive) {
          onExpand(false);
        }
      }}
    >
      <div
        ref={box}
        role={expanded ? "dialog" : "group"}
        aria-modal={expanded ? true : undefined}
        aria-label="Screen preview"
        tabIndex={-1}
        data-corner={expanded ? undefined : corner}
        className={cn(
          "flex flex-col text-foreground outline-none",
          expanded
            ? "m-auto screen-window bg-surface-raised"
            : "pointer-events-none screen-float z-sticky",
          appears && (expanded ? "animate-dialog-in" : "animate-fade-in"),
        )}
        onKeyDownCapture={(event) => {
          if (interactive && event.key === "Escape" && event.shiftKey) {
            event.preventDefault();
            event.stopPropagation();
            onExit();
          }
        }}
        onKeyDown={(event) => {
          // Held down, the Shift+Esc that ended the takeover repeats here.
          if (
            expanded &&
            !interactive &&
            event.key === "Escape" &&
            !event.shiftKey &&
            !event.repeat
          ) {
            event.preventDefault();
            event.stopPropagation();
            onExpand(false);
          }
        }}
      >
        {/* On the small picture it is dark in either theme, and all but its
            buttons lets a press through to the picture. */}
        <div
          data-theme={expanded ? undefined : "dark"}
          className={cn(
            "flex min-w-0 shrink-0 items-center gap-1",
            expanded
              ? "px-3 py-2"
              : `
                absolute top-2 right-2 left-2 z-sticky
                pointer-coarse:top-0 pointer-coarse:right-0 pointer-coarse:gap-0
              `,
          )}
        >
          <div
            className={cn(
              "flex min-w-0 items-center gap-2 text-xs",
              expanded
                ? "flex-1 self-stretch text-foreground"
                : `
                  mr-auto h-8 rounded-full bg-monitor/80 px-3
                  text-monitor-foreground
                `,
            )}
          >
            <p
              role="status"
              className="flex min-w-0 items-center gap-2 font-medium"
            >
              <span
                aria-hidden="true"
                className={cn(
                  "h-2 w-2 shrink-0 rounded-full",
                  status.tone === "pending" && "bg-muted-foreground",
                  status.tone === "live" && "bg-success",
                  status.tone === "attention" && "bg-warning",
                  status.tone === "ended" && "bg-idle",
                  status.tone === "failed" && "bg-destructive",
                )}
              />
              <span className="truncate">{status.label}</span>
            </p>
            {/* In the small view the name takes only what the status leaves. */}
            <span
              title={title}
              className={cn(
                "min-w-0 truncate",
                expanded ? "text-muted-foreground" : "flex-1",
              )}
            >
              {title}
            </span>
          </div>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Pin screen"
            title="Pin screen"
            aria-pressed={pinned}
            className={cn(!expanded && ON_PICTURE)}
            onClick={onPin}
          >
            <Pin aria-hidden="true" className="size-4" />
          </Button>
          {expanded ? (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Minimize screen"
              title="Minimize screen"
              onClick={() => {
                onExpand(false);
              }}
            >
              <Minimize2 aria-hidden="true" className="size-4" />
            </Button>
          ) : null}
          <Button
            variant="ghost"
            size="icon"
            aria-label="Stop preview"
            title="Stop preview"
            className={cn(!expanded && ON_PICTURE)}
            onClick={onStop}
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </div>

        {expanded && toolbar !== undefined && toolbar !== null ? (
          <div className="flex min-w-0 shrink-0 flex-col gap-2 px-3 pb-2">
            {toolbar}
          </div>
        ) : null}

        {/* On a short viewport the small picture shrinks, down to the room
            its controls need, before anything under it does. */}
        <div
          className={cn(
            "relative flex flex-col",
            expanded
              ? "mx-2 min-h-0 flex-1"
              : `
                pointer-events-auto aspect-video min-h-24 w-full shrink-1000
                rounded-xl shadow-md
                *:rounded-xl
              `,
          )}
        >
          {children}
          {/* Covers the small picture: a press expands it, a drag or an
              arrow key moves it. */}
          {expanded ? null : (
            <div className="absolute inset-0 grid">
              <Button
                ref={picture}
                variant="ghost"
                aria-label="Expand screen"
                title="Expand screen"
                aria-describedby={hintId}
                className="
                  group touch-none items-end justify-end rounded-xl p-2
                  hover:bg-transparent
                  active:cursor-grabbing active:bg-transparent
                "
                {...handle}
                onKeyDown={onKeyDown}
                onClick={(event) => {
                  if (!endsDrag(event)) {
                    onExpand(true);
                  }
                }}
              >
                <span
                  aria-hidden="true"
                  className="
                    flex h-8 w-8 items-center justify-center rounded-full
                    bg-monitor/80 text-monitor-foreground opacity-0
                    transition-opacity
                    group-hover:opacity-100
                    group-focus-visible:opacity-100
                    pointer-coarse:opacity-100
                  "
                >
                  <Maximize2 className="size-4" />
                </span>
              </Button>
              <span id={hintId} hidden>
                Drag it, or press an arrow key, to move it to another corner.
              </span>
            </div>
          )}
        </div>

        {/* Large, the source and the controls share a row where it is wide
            enough. The padding keeps focus rings and, small, the shadows
            from being clipped. */}
        <div
          className={cn(
            "flex min-h-0 gap-2 overflow-y-auto overscroll-contain",
            expanded
              ? "flex-wrap items-center px-3 py-2"
              : `
                -mx-3 -mb-5 flex-col px-3 pt-2 pb-5
                *:pointer-events-auto
              `,
          )}
        >
          <div
            ref={switcher}
            className={cn(
              "flex shrink-0 justify-center",
              !expanded && "self-center",
            )}
          >
            {sourceSwitch}
          </div>
          <div
            className={cn(
              "min-w-0 shrink-0",
              !expanded &&
                `
                  max-w-full self-center rounded-lg bg-surface-raised px-3 pt-1
                  pb-2 shadow-md
                `,
            )}
          >
            {stepsChoice}
          </div>
          {footer === undefined || footer === null ? null : (
            <div
              className={cn(
                "flex min-w-0 flex-wrap items-center justify-between gap-2",
                expanded
                  ? "flex-1 basis-1/2"
                  : "shrink-0 rounded-lg bg-surface-raised p-3 shadow-md",
              )}
            >
              {footer}
            </div>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
