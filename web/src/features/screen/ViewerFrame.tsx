import {
  CircleAlert,
  EyeOff,
  Hourglass,
  Minimize2,
  Pin,
  X,
} from "lucide-react";
import {
  createContext,
  type ReactNode,
  type RefObject,
  use,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";

import { Button, WindowDragStrip, cn } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { FIRST, type Place, useCorner } from "./useCorner";
import { usePreviewWidth } from "./usePreviewWidth";
import { useScreenZoom } from "./useScreenZoom";

declare module "react" {
  interface CSSProperties {
    /** The small view's width as a CSS length, read by `screen-float`. */
    "--screen-preview-width"?: string | undefined;
    /** How far it is from the sides of its corner, for `screen-float`. */
    "--screen-offset-x"?: string | undefined;
    "--screen-offset-y"?: string | undefined;
  }
}

/** What the Screen panel gives a viewer, whichever source it shows. */
export interface ViewerProps {
  /** What the picture is called: the node, or the bot and its browser. */
  readonly title: string;
  readonly deviceKey: string;
  readonly expanded: boolean;
  /** Replaces the viewer with a new connection (through its `key`). */
  readonly onRetry: () => void;
}

export interface ViewerStatus {
  readonly label: string;
  readonly tone: "pending" | "live" | "attention" | "ended" | "failed";
}

/** What only a live view offers in its window. */
export interface LiveControls {
  readonly pinned: boolean;
  readonly onPin: () => void;
  readonly expanded: boolean;
  readonly onExpand: (expanded: boolean) => void;
}

/** The user's control of what is shown, only in the large view. */
interface Control {
  readonly leave: () => void;
}

/** Where a viewer puts its parts in the window around it. */
interface Shell {
  readonly expanded: boolean;
  readonly status: HTMLElement | null;
  readonly toolbar: HTMLElement | null;
  readonly footer: HTMLElement | null;
  readonly setControl: (control: Control | null) => void;
}

const ShellContext = createContext<Shell | null>(null);

function useShell(): Shell {
  const shell = use(ShellContext);
  if (shell === null) {
    throw new Error("ViewerContent is only for the inside of a ViewerFrame.");
  }
  return shell;
}

/**
 * A round control on the small picture, readable over any content. On touch
 * the target grows around the disc, less to the sides: at the smallest width
 * three of them leave room for the status, and "Preview" lies clear of them.
 */
const ON_PICTURE = `
  pointer-events-auto bg-monitor/80 text-monitor-foreground
  focus-visible:-outline-offset-2
  aria-pressed:focus-visible:outline-primary-foreground
  pointer-coarse:w-10 pointer-coarse:bg-clip-content pointer-coarse:px-1
  pointer-coarse:py-2 pointer-coarse:focus-visible:-outline-offset-6
`;

/**
 * A control of the large picture, closer to the next on a phone, where the
 * target grows around the disc, so that it stays round.
 */
const ON_STAGE = `
  phone-stage:pointer-coarse:h-11 phone-stage:pointer-coarse:w-10
  phone-stage:pointer-coarse:bg-clip-content
  phone-stage:pointer-coarse:px-0.5 phone-stage:pointer-coarse:py-1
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
 * What one connection shows in the window of `ViewerFrame`: `children` fill
 * its picture, a flex column, and the other parts go to their places around
 * it. While `interactive`, keys and presses on the picture belong to what is
 * shown: only Shift+Esc, which calls `onExit`, is taken from it.
 */
export function ViewerContent({
  title,
  status,
  interactive,
  onExit,
  toolbar,
  footer,
  children,
}: {
  readonly title: string;
  readonly status: ViewerStatus;
  /** The user controls what is shown, only while expanded. */
  readonly interactive: boolean;
  readonly onExit: () => void;
  /**
   * Controls above the picture, only while expanded. Brings its backing, but
   * none on a phone (`phone-stage`), where it lies on the window's.
   */
  readonly toolbar?: ReactNode;
  /** Text and buttons under the picture, on a backing of the window's. */
  readonly footer?: ReactNode;
  readonly children: ReactNode;
}) {
  const shell = useShell();
  const { expanded, setControl } = shell;
  const leave = useEffectEvent(onExit);
  const live = status.tone === "live";
  const StatusIcon = status.tone === "pending" ? Hourglass : CircleAlert;

  useLayoutEffect(() => {
    if (!interactive) {
      return;
    }
    setControl({
      leave: () => {
        leave();
      },
    });
    return () => {
      setControl(null);
    };
  }, [interactive, setControl]);

  return (
    <>
      {children}
      {shell.status === null
        ? null
        : createPortal(
            <>
              <p
                role="status"
                className="flex min-w-0 items-center gap-2 font-medium"
              >
                {/* A narrow window has room for "Live" and nothing longer. */}
                {live ? null : (
                  <StatusIcon
                    aria-hidden="true"
                    className="screen-narrow-only size-4 shrink-0"
                  />
                )}
                <span
                  aria-hidden="true"
                  className={cn(
                    "h-2 w-2 shrink-0 rounded-full",
                    !live && "screen-wide-text",
                    status.tone === "pending" && "bg-muted-foreground",
                    status.tone === "live" && "bg-success",
                    status.tone === "attention" && "bg-warning",
                    status.tone === "ended" && "bg-idle",
                    status.tone === "failed" && "bg-destructive",
                  )}
                />
                <span className={cn("truncate", !live && "screen-wide-text")}>
                  {status.label}
                </span>
              </p>
              {/* The name takes only what the status leaves. */}
              <span
                title={title}
                className={cn(
                  "screen-wide-text min-w-0 flex-1 truncate",
                  expanded && "text-muted-foreground",
                )}
              >
                {title}
              </span>
            </>,
            shell.status,
          )}
      {shell.toolbar === null ||
      !expanded ||
      toolbar === undefined ||
      toolbar === null
        ? null
        : createPortal(
            <div
              className="
                pointer-events-auto flex min-w-0 shrink-0 animate-fade-in
                flex-col
                phone-stage:relative phone-stage:z-sticky phone-stage:bg-monitor
                phone-stage:px-2 phone-stage:pb-1
              "
            >
              {toolbar}
            </div>,
            shell.toolbar,
          )}
      {shell.footer === null || footer === undefined || footer === null
        ? null
        : createPortal(
            expanded ? (
              footer
            ) : (
              <div
                className="
                  pointer-events-auto flex w-0 min-w-full flex-wrap items-center
                  justify-between gap-2 rounded-lg bg-surface-raised p-3
                  shadow-md
                "
              >
                {footer}
              </div>
            ),
            shell.footer,
          )}
    </>
  );
}

/**
 * Whether the small `box`, at `place` and `width`, lies over any part of
 * `trigger`. Measured at rest: useCorner starts a glide after the commit.
 */
function useCovers(
  box: RefObject<HTMLElement | null>,
  trigger: RefObject<HTMLElement | null>,
  place: Place,
  width: string | undefined,
  expanded: boolean,
): boolean {
  const [covers, setCovers] = useState(false);

  useLayoutEffect(() => {
    if (expanded) {
      return;
    }
    const update = () => {
      const over = box.current?.getBoundingClientRect();
      const under = trigger.current?.getBoundingClientRect();
      setCovers(
        over !== undefined &&
          under !== undefined &&
          over.left < under.right &&
          over.right > under.left &&
          over.top < under.bottom &&
          over.bottom > under.top,
      );
    };
    update();
    // Undefined, despite its type, in browsers without the API.
    const viewport: EventTarget = window.visualViewport ?? window;
    viewport.addEventListener("resize", update);
    return () => {
      viewport.removeEventListener("resize", update);
    };
  }, [box, trigger, place, width, expanded]);

  return covers && !expanded;
}

/**
 * The window of the Screen panel, floating over the page wherever the user
 * puts it or, while expanded, large. It is one from standby through every
 * connection: only its `children` change, a standby notice or a viewer that
 * fills in its parts with `ViewerContent`, so the window keeps its place, its
 * width, and the focus, and a stream runs on when the size changes.
 *
 * In neither size has it a panel. Small, the header lies on the picture, what
 * is around it brings its own backing, and presses between them reach the
 * page. The picture moves the window, and expands it once live; its edge
 * towards the middle of the page resizes it. Large, the picture stands alone
 * on a dark backdrop, with every control beside it, and only there can the
 * user control what is shown. On a phone (`phone-stage`) the large view is
 * one dark surface that fills the screen: the controls at its upper and lower
 * edge, the picture in all the room between, and nothing of the page.
 *
 * Opening it never moves the focus; expanding and minimizing it does. What
 * changes with the size has `transition-none`, so the old size is never
 * painted on the way.
 */
export function ViewerFrame({
  id,
  box,
  trigger,
  picture,
  live,
  onStop,
  onClose,
  previewWidth,
  onPreviewWidth,
  previewPlace,
  onPreviewPlace,
  picker,
  controls,
  targets,
  choices,
  children,
}: {
  readonly id?: string;
  /** Gets the window, which can take the focus a control inside it loses. */
  readonly box: RefObject<HTMLDivElement | null>;
  /** The page's button for the window, hidden while the small one covers it. */
  readonly trigger: RefObject<HTMLElement | null>;
  /** Gets the button that moves the small window; null while expanded. */
  readonly picture: RefObject<HTMLButtonElement | null>;
  /** Null on standby, which can neither be pinned nor expanded. */
  readonly live: LiveControls | null;
  /** Ends the preview and goes back to standby; null while on standby. */
  readonly onStop: (() => void) | null;
  readonly onClose: () => void;
  /** The small view's width the user chose, in CSS px; null for the default. */
  readonly previewWidth: number | null;
  readonly onPreviewWidth: (width: number | null) => void;
  /** Where the user put the small view; null for where it first rests. */
  readonly previewPlace: Place | null;
  readonly onPreviewPlace: (place: Place) => void;
  /**
   * Puts the button for other `choices` or `targets` around the `status` of a
   * live view, which it renders as it is and always. While small, only what
   * takes `pointer-events-auto` in it can be pressed.
   */
  readonly picker?: (status: ReactNode, chooser: ReactNode) => ReactNode;
  /** Switches what is shown, under the picture. */
  readonly controls: ReactNode;
  /** Choices shown on standby, below the picture. */
  readonly targets?: ReactNode;
  /** More choices shown on standby, below the picture. */
  readonly choices?: ReactNode;
  readonly children: ReactNode;
}) {
  const hintId = useId();
  const resizeHintId = useId();
  const layer = useRef<HTMLDivElement>(null);
  const media = useRef<HTMLDivElement>(null);
  const wasExpanded = useRef(false);
  const [status, setStatus] = useState<HTMLElement | null>(null);
  const [toolbar, setToolbar] = useState<HTMLElement | null>(null);
  const [footer, setFooter] = useState<HTMLElement | null>(null);
  const [control, setControl] = useState<Control | null>(null);
  const standby = live === null;
  const expanded = live?.expanded ?? false;
  const shell = useMemo(
    () => ({ expanded, status, toolbar, footer, setControl }),
    [expanded, status, toolbar, footer],
  );

  const place = previewPlace ?? FIRST;
  const { move, endsDrag, onKeyDown, handle } = useCorner(
    box,
    media,
    place,
    onPreviewPlace,
    expanded,
  );
  const { corner, x, y } = place;
  const { width, handle: resizeHandle } = usePreviewWidth(
    box,
    corner,
    previewWidth,
    onPreviewWidth,
    expanded,
  );
  const covers = useCovers(box, trigger, place, width, expanded);
  const onRight = corner.endsWith("right");
  const zoom = useScreenZoom(media);
  useModalLayer(layer, expanded);

  useLayoutEffect(() => {
    if (expanded === wasExpanded.current) {
      return;
    }
    wasExpanded.current = expanded;
    if (expanded) {
      box.current?.focus({ preventScroll: true });
    } else if (!standby) {
      picture.current?.focus({ preventScroll: true });
    }
  }, [box, picture, expanded, standby]);

  const expand = (next: boolean) => {
    zoom(() => {
      live?.onExpand(next);
    });
  };

  useLocalAction("screen_view", (action) => {
    if (
      live === null &&
      (action.size !== undefined || action.pinned !== undefined)
    ) {
      throw new Error("No live screen is open to change.");
    }
    if (action.corner !== undefined) {
      move(action.corner);
    }
    if (action.width !== undefined) {
      onPreviewWidth(action.width);
    }
    if (action.pinned !== undefined && action.pinned !== live?.pinned) {
      live?.onPin();
    }
    if (action.size !== undefined && (action.size === "large") !== expanded) {
      expand(!expanded);
    }
  });

  const statusSlot = <div ref={setStatus} className="contents" />;

  return createPortal(
    <div
      ref={layer}
      data-theme={expanded ? "dark" : undefined}
      className={cn(
        "transition-none",
        expanded ? "screen-stage z-overlay flex" : "contents",
      )}
      onClick={(event) => {
        if (event.target === event.currentTarget && control === null) {
          expand(false);
        }
      }}
    >
      {/* Apart from the picture, which would else fade in with it. */}
      {expanded ? (
        <div
          aria-hidden="true"
          className="pointer-events-none screen-backdrop animate-fade-in"
        />
      ) : null}
      <div
        ref={box}
        id={id}
        role={expanded || standby ? "dialog" : "group"}
        aria-modal={expanded ? true : undefined}
        aria-label={standby ? "Screen" : "Screen preview"}
        tabIndex={-1}
        data-corner={expanded ? undefined : corner}
        data-over-trigger={covers ? "" : undefined}
        style={{
          "--screen-preview-width": expanded ? undefined : width,
          "--screen-offset-x": expanded ? undefined : `${String(x)}px`,
          "--screen-offset-y":
            expanded || y === null ? undefined : `${String(y)}px`,
        }}
        className={cn(
          `
            pointer-events-none flex animate-fade-in flex-col text-foreground
            transition-none outline-none
          `,
          expanded
            ? `
              relative h-full w-full min-w-0 justify-center gap-2 screen-parts
              phone-stage:pointer-events-auto phone-stage:justify-start
              phone-stage:gap-0
            `
            : "screen-float z-sticky",
        )}
        onKeyDownCapture={(event) => {
          if (control !== null && event.key === "Escape" && event.shiftKey) {
            event.preventDefault();
            event.stopPropagation();
            control.leave();
          }
        }}
        onKeyDown={(event) => {
          // Held down, the Shift+Esc that ended the takeover repeats here.
          if (
            expanded &&
            control === null &&
            event.key === "Escape" &&
            !event.shiftKey &&
            !event.repeat
          ) {
            event.preventDefault();
            event.stopPropagation();
            expand(false);
          }
        }}
      >
        {/* Small, it takes no height of its own and hangs over the picture,
            dark in either theme; all but its buttons lets a press through.
            On a phone, the choices it opens lie over the toolbar below. */}
        <div
          data-theme="dark"
          className={cn(
            "flex shrink-0 transition-none",
            expanded
              ? `
                pointer-events-auto max-w-full min-w-0 animate-fade-in
                items-center gap-1 self-center bg-surface-raised p-0.5 shadow-md
                pointer-coarse:gap-0
                phone-stage:relative phone-stage:z-overlay phone-stage:w-full
                phone-stage:self-auto phone-stage:bg-monitor phone-stage:px-1
                phone-stage:shadow-none
                desktop-stage:rounded-full
              `
              : `
                relative top-2 z-sticky mx-2 h-0 items-start justify-end gap-1
                pointer-coarse:top-0 pointer-coarse:mr-0 pointer-coarse:gap-0
              `,
          )}
        >
          {live === null ? null : (
            <div
              className={cn(
                "relative flex min-w-0 items-center text-xs transition-none",
                expanded
                  ? `
                    gap-2 px-3 text-foreground
                    phone-stage:mr-auto
                  `
                  : `
                    mr-auto h-8 gap-1 rounded-full bg-monitor/80 px-2
                    text-monitor-foreground
                    pointer-coarse:mt-2
                  `,
              )}
            >
              {picker === undefined
                ? statusSlot
                : picker(
                    statusSlot,
                    <div
                      className="
                        screen-live-chooser z-sticky rounded-lg
                        bg-surface-raised p-2 shadow-md
                      "
                    >
                      {targets}
                      {choices}
                    </div>,
                  )}
            </div>
          )}
          {onStop === null ? null : (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Stop preview"
              title="Stop preview"
              className={cn(expanded ? ON_STAGE : ON_PICTURE)}
              onClick={onStop}
            >
              <EyeOff aria-hidden="true" className="size-4" />
            </Button>
          )}
          {live === null ? null : (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Pin screen"
              title="Pin screen"
              aria-pressed={live.pinned}
              className={cn(expanded ? ON_STAGE : ON_PICTURE)}
              onClick={live.onPin}
            >
              <Pin aria-hidden="true" className="size-4" />
            </Button>
          )}
          {expanded ? (
            <Button
              variant="ghost"
              size="icon"
              aria-label="Minimize screen"
              title="Minimize screen"
              className={cn(ON_STAGE)}
              onClick={() => {
                expand(false);
              }}
            >
              <Minimize2 aria-hidden="true" className="size-4" />
            </Button>
          ) : null}
          <Button
            variant="ghost"
            size="icon"
            aria-label="Close screen"
            title="Close screen"
            className={cn(expanded ? ON_STAGE : ON_PICTURE)}
            onClick={onClose}
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </div>

        <div ref={setToolbar} className="contents" />

        {/* Large, the picture takes what the controls leave and stays 16:9,
            but on a phone it fills that and has no color of its own, so that
            only what it shows is seen to zoom.
            Small, it is always 16:9, however tall a canvas in it still is
            (`min-h-0`): `screen-float` narrows on a short viewport, and what
            is under the picture scrolls. Only a long notice makes it
            taller. */}
        <div
          className={cn(
            "transition-none",
            expanded ? "screen-area grid place-items-center" : "contents",
          )}
        >
          <div
            ref={media}
            className={cn(
              `
                pointer-events-auto relative flex flex-col shadow-md
                transition-none
              `,
              expanded
                ? `
                  screen-picture
                  phone-stage:shadow-none
                  phone-stage:*:bg-transparent
                  desktop-stage:rounded-xl
                  desktop-stage:*:rounded-xl
                `
                : `
                  aspect-video w-full shrink-0 rounded-xl
                  *:rounded-xl
                `,
              !standby && "min-h-0",
            )}
          >
            <ShellContext value={shell}>{children}</ShellContext>
            {/* Covers the small picture: a drag or an arrow key moves it, a
                press expands a live one. The resize handle lies over its
                inner edge. Neither has a `title`, whose tooltip would cover
                what the user watches. */}
            {expanded ? null : (
              <div className="absolute inset-0 grid">
                <Button
                  ref={picture}
                  variant="ghost"
                  aria-label={standby ? "Move screen preview" : "Expand screen"}
                  aria-describedby={hintId}
                  className={cn(
                    `
                      touch-none rounded-xl
                      hover:bg-transparent
                      active:cursor-grabbing active:bg-transparent
                    `,
                    standby && "cursor-grab",
                  )}
                  {...handle}
                  onKeyDown={onKeyDown}
                  onClick={(event) => {
                    if (live !== null && !endsDrag(event)) {
                      expand(true);
                    }
                  }}
                />
              </div>
            )}
            {/* At the right it starts below the buttons in that corner; at
                the left only the status is there. */}
            {expanded ? null : (
              <div
                role="separator"
                tabIndex={0}
                aria-orientation="vertical"
                aria-label="Resize screen preview"
                aria-describedby={resizeHintId}
                className={cn(
                  `
                    group absolute bottom-0 flex w-6 cursor-ew-resize touch-none
                    items-center justify-center outline-none select-none
                  `,
                  onRight ? "top-0 left-0" : "top-12 right-0",
                )}
                {...resizeHandle}
              >
                {/* The lower corner takes a press further in. */}
                <span
                  aria-hidden="true"
                  className={cn(
                    "absolute bottom-0 h-12 w-12",
                    onRight
                      ? "left-0 cursor-nesw-resize"
                      : "right-0 cursor-nwse-resize",
                  )}
                />
                {/* The grip: a light line on a dark one, for any content. */}
                <span
                  aria-hidden="true"
                  className="
                    h-6 w-1 rounded-full bg-monitor-foreground opacity-0 ring-2
                    ring-monitor/80 transition-opacity
                    group-hover:opacity-100
                    group-focus-visible:opacity-100
                    group-focus-visible:outline-2
                    group-focus-visible:outline-offset-2
                    group-focus-visible:outline-ring
                    pointer-coarse:opacity-100
                  "
                />
              </div>
            )}
          </div>
        </div>

        {/* Small, what is centered here starts 8px under the picture and may
            be wider than it; `screen-controls` keeps it in the viewport.
            The padding keeps focus rings and shadows from being clipped. */}
        <div
          className={cn(
            "flex gap-2 overflow-y-auto overscroll-contain transition-none",
            expanded
              ? `
                pointer-events-auto min-h-0 max-w-full screen-dock
                animate-fade-in flex-wrap items-center self-center
                bg-surface-raised px-2 py-1 shadow-md
                pointer-coarse:py-2
                phone-stage:relative phone-stage:z-sticky phone-stage:min-h-16
                phone-stage:w-full phone-stage:self-auto phone-stage:bg-monitor
                phone-stage:px-4 phone-stage:shadow-none
                desktop-stage:rounded-xl
              `
              : `
                screen-controls -mt-0.5 -mb-5 flex-col self-center px-3 pt-2
                pb-5
                pointer-coarse:mt-0 pointer-coarse:pt-0
              `,
          )}
        >
          <div
            className={cn(
              "transition-none",
              expanded ? "contents" : "flex shrink-0 justify-center",
            )}
          >
            {controls}
          </div>

          <div ref={setFooter} className="contents" />
        </div>
        {/* Choices without a live browser title remain below the picture. */}
        {picker === undefined &&
        ((targets !== null && targets !== undefined) ||
          (choices !== null && choices !== undefined)) ? (
          <div
            className={cn(
              `
                -mx-3 flex min-h-0 flex-col gap-2 overflow-y-auto
                overscroll-contain px-3 pt-2 pb-5 transition-none
              `,
              // There the window has no edge to reach past.
              expanded && "phone-stage:mx-0",
            )}
          >
            {targets}
            {choices}
          </div>
        ) : null}
        <span id={hintId} hidden>
          Drag it to any place, or press an arrow key to move it to that edge.
        </span>
        <span id={resizeHintId} hidden>
          Drag it, or press the left or right arrow key, to resize. Double-click
          to reset.
        </span>
      </div>
      {/* The large view covers the page's strip. */}
      {expanded ? <WindowDragStrip /> : null}
    </div>,
    document.body,
  );
}
