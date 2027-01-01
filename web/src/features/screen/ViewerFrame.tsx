import {
  ArrowRight,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronUp,
  CircleAlert,
  EyeOff,
  Globe,
  Hand,
  Layers,
  type LucideIcon,
  Maximize2,
  Minimize2,
  Monitor,
  Pin,
  ShieldAlert,
  Unplug,
  X,
} from "lucide-react";
import {
  createContext,
  type ReactNode,
  type Ref,
  type RefObject,
  use,
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";

import { t } from "../../i18n";
import { Button, WindowDragStrip, cn, place as placePopup } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { useLocalAction } from "../chat/manageLocal";
import type { Bot } from "../connection";
import { bringIntoSight, useOutOfSight } from "../work/useOutOfSight";
import { takeDock, useDock } from "./dock";
import type { Source } from "./lifecycle";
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
    /** The column beside the chat as a CSS length, for `screen-docked`. */
    "--screen-dock-width"?: string | undefined;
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
  /** The bot at work in what is shown now, else null. */
  readonly worker: Bot | null;
}

/**
 * How the window lies on the page: a small card anywhere on it, a column
 * beside the chat, over the whole page, or all of a phone's screen.
 */
export type ViewerLayout = "small" | "beside" | "full" | "phone";

/** Short words for what the view does, with a mark that fits them. */
export interface ViewerStatus {
  readonly label: string;
  /**
   * `working`: a bot acts in it now. `control`: the user has it. `failed`:
   * the connection was lost.
   */
  readonly tone:
    | "pending"
    | "working"
    | "idle"
    | "control"
    | "attention"
    | "ended"
    | "failed";
  /** Whose work `label` tells about: the bot, and its chat by its title. */
  readonly work?: {
    readonly bot: string;
    /** Null where it says no more than the bot. */
    readonly chat: string | null;
  };
}

/** What a phone lists over the picture: the tabs of a browser. */
export interface ViewerOverview {
  readonly count: number;
  /** Mounted only while it is open. */
  readonly cards: (close: () => void) => ReactNode;
  /** The button for a new tab, at the lower left. */
  readonly newTab?: (close: () => void) => ReactNode;
}

/** What only a live view offers in its window. */
export interface LiveControls {
  readonly pinned: boolean;
  readonly onPin: () => void;
  readonly expanded: boolean;
  readonly onExpand: (expanded: boolean) => void;
}

/** Where in the window a viewer's parts go. Each layout has only some. */
type Part =
  | "status"
  | "tabs"
  | "navigation"
  | "control"
  | "tools"
  | "address"
  | "cards"
  | "newTab"
  | "add";

/** A tab of the viewer, as the list of everything open has it. */
export interface ListedTab {
  readonly key: string;
  readonly title: string;
  /** What it is, and the chat it is of. */
  readonly detail: string;
  readonly current: boolean;
  readonly show: () => void;
}

/** What the window has to know of the viewer in it. */
interface Content {
  /** Gives back the user's control of what is shown; null without it. */
  readonly leave: (() => void) | null;
  /** The number of tabs its overview has; null without one. */
  readonly count: number | null;
  /** Its tabs for the list; empty where it has none. */
  readonly listed: readonly ListedTab[];
}

const NO_CONTENT: Content = { leave: null, count: null, listed: [] };

/**
 * The work that shares the window with the viewer: its tabs stand beside the
 * viewer's, and what is in front of the viewer covers the page.
 */
export interface FrameWork {
  /** Null while the viewer shows. */
  readonly content: ((listed: readonly ListedTab[]) => ReactNode) | null;
  /** What that is called. */
  readonly title: string;
  readonly tabs: ReactNode;
  /** The tabs that wait for the user, in the order of the row. */
  readonly waiting: readonly {
    /** Its `data-sight` in `tabs`. */
    readonly sight: string;
    readonly open: () => void;
  }[];
  /** The list of everything; null where there is nothing but the viewer. */
  readonly list: {
    readonly open: boolean;
    /** How much is in it, without the viewer's tabs. */
    readonly count: number;
    readonly onPress: () => void;
  } | null;
  /** Shows the viewer again, or what there is without the work. */
  readonly onLeave: () => void;
}

/** The window around a viewer. */
interface Shell {
  readonly layout: ViewerLayout;
  /** The work is in front of the viewer. */
  readonly covered: boolean;
  /** Brings the viewer to the front again. */
  readonly uncover: () => void;
  /** The bot whose browser is shown, or that works on the computer shown. */
  readonly face: Bot | null;
  readonly parts: Readonly<Partial<Record<Part, HTMLElement | null>>>;
  readonly setPart: (part: Part, element: HTMLElement | null) => void;
  readonly setContent: (content: Content) => void;
  readonly source: Source;
  /** Null where there is no browser to switch to. */
  readonly showBrowser: (() => void) | null;
  readonly closeOverview: () => void;
  /** Has `listener` hear when a zoom starts and ends. Returns what ends that. */
  readonly onMotion: (listener: MotionListener) => () => void;
}

type MotionListener = (moving: boolean) => void;

const ShellContext = createContext<Shell | null>(null);

function useShell(): Shell {
  const shell = use(ShellContext);
  if (shell === null) {
    throw new Error("ViewerContent is only for the inside of a ViewerFrame.");
  }
  return shell;
}

/**
 * Whether something lies in front of the viewer, and what brings the viewer
 * back. Inside a `ViewerFrame`.
 */
export function useViewerCover(): Pick<Shell, "covered" | "uncover"> {
  return useShell();
}

/** How the window around it lies on the page. Inside a `ViewerFrame`. */
export function useViewerLayout(): ViewerLayout {
  return useShell().layout;
}

/**
 * Tells `listener` when the window around it starts to zoom and when it is
 * there. Inside a `ViewerFrame`.
 */
export function useViewerMotion(listener: MotionListener): void {
  const { onMotion } = useShell();
  const tell = useEffectEvent(listener);
  useEffect(
    () =>
      onMotion((moving) => {
        tell(moving);
      }),
    [onMotion],
  );
}

/** Where the expanded view fills a phone, as `phone-stage` in tokens.css. */
const PHONE = "(width < 40rem), (height < 32rem)";

function subscribePhone(onChange: () => void): () => void {
  if (!("matchMedia" in window)) {
    return () => undefined;
  }
  const list = window.matchMedia(PHONE);
  list.addEventListener("change", onChange);
  return () => {
    list.removeEventListener("change", onChange);
  };
}

function usePhoneStage(): boolean {
  return useSyncExternalStore(
    subscribePhone,
    () => "matchMedia" in window && window.matchMedia(PHONE).matches,
  );
}

/** A round button on the window's gray, which has a tint in control. */
const ON_WINDOW = `
  screen-button text-muted-foreground
  hover:bg-foreground/8 hover:text-foreground
  active:bg-foreground/12
`;

/** One of several, the chosen one light on the window's gray. */
const CHOSEN_ON_WINDOW = `
  hover:bg-foreground/8
  active:bg-foreground/12
  aria-pressed:bg-background aria-pressed:text-foreground
  aria-pressed:hover:bg-background aria-pressed:hover:text-foreground
  aria-pressed:active:bg-background
`;

/** One of the tabs, whose own box has the look of the chosen one. */
const CHOSEN_TAB = `
  hover:bg-foreground/8
  active:bg-foreground/12
  aria-pressed:bg-transparent aria-pressed:text-foreground
  aria-pressed:hover:bg-transparent aria-pressed:hover:text-foreground
  aria-pressed:active:bg-transparent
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

/** Marks where the viewer's `part` goes; its box is none of its own. */
function PartPlace({
  part,
  setPart,
}: {
  readonly part: Part;
  readonly setPart: Shell["setPart"];
}) {
  const ref = useCallback(
    (element: HTMLDivElement | null) => {
      setPart(part, element);
    },
    [part, setPart],
  );
  return <div ref={ref} className="contents" />;
}

/** `content` with what closes the menu or the overview it is in. */
function Closing({
  content,
  close,
}: {
  readonly content: (close: () => void) => ReactNode;
  readonly close: () => void;
}) {
  return content(close);
}

/** Stands in for the tabs where a viewer has none, as a computer's. */
function BrowserTab() {
  const { source, showBrowser, covered, uncover } = useShell();
  const shown = source === "browser" && !covered;
  return showBrowser === null ? null : (
    <div data-shown={shown} className="flex window-tab items-stretch">
      <Button
        variant="ghost"
        size="sm"
        aria-pressed={shown}
        className={cn("gap-2 window-tab-fill text-sm", CHOSEN_TAB)}
        onClick={() => {
          if (source !== "browser") {
            showBrowser();
          }
          uncover();
        }}
      >
        <Globe aria-hidden="true" className="size-4" />
        {t("screen.browser")}
      </Button>
    </div>
  );
}

/** What stands before the words of a status: who it is about, or a sign. */
function StatusMark({ tone }: Pick<ViewerStatus, "tone">) {
  const { face } = useShell();
  if (tone === "control") {
    return <Hand aria-hidden="true" className="size-4 shrink-0" />;
  }
  if (tone === "failed") {
    return (
      <Unplug
        aria-hidden="true"
        className="mx-1 size-4 shrink-0 text-destructive"
      />
    );
  }
  if (tone === "attention") {
    return (
      <CircleAlert
        aria-hidden="true"
        className="mx-1 size-4 shrink-0 text-warning"
      />
    );
  }
  return face === null ? (
    <Monitor
      aria-hidden="true"
      className="mx-1 size-4 shrink-0 text-muted-foreground"
    />
  ) : (
    <BotAvatar name={face.name} botId={face.id} size="tile" />
  );
}

/**
 * What one connection shows in the window of `ViewerFrame`: `children` fill
 * its picture, a flex column, and the other parts go to their places around
 * it, as far as the layout has them. While `interactive`, keys and presses on
 * the picture belong to what is shown: only Shift+Esc, which calls `onExit`,
 * is taken from it.
 */
export function ViewerContent({
  title,
  status,
  interactive,
  onExit,
  tabs,
  add,
  listed = NO_CONTENT.listed,
  navigation,
  control,
  tools,
  address,
  overview,
  children,
}: {
  readonly title: string;
  readonly status: ViewerStatus;
  /** The user controls what is shown, only while expanded. */
  readonly interactive: boolean;
  readonly onExit: () => void;
  /** On a desktop, right of the computer's tab: the tabs. */
  readonly tabs?: ReactNode;
  /** On a desktop, right of all tabs: "+". */
  readonly add?: ReactNode;
  /** The same tabs, for the list of everything open. */
  readonly listed?: readonly ListedTab[];
  /** On a desktop, takes the free width under it: back, forward, address. */
  readonly navigation?: ReactNode;
  /** The button that takes or returns control; never while small. */
  readonly control?: ReactNode;
  /** On a phone in control, in place of the status: back, keyboard. */
  readonly tools?: ReactNode;
  /** On a phone, between the way back to the chat and the number of tabs. */
  readonly address?: ReactNode;
  readonly overview?: ViewerOverview;
  readonly children: ReactNode;
}) {
  const { parts, setContent, closeOverview } = useShell();
  const leave = useEffectEvent(onExit);
  const count = overview?.count ?? null;
  const show = useEffectEvent((key: string) => {
    listed.find((tab) => tab.key === key)?.show();
  });
  /** What the list shows of the tabs, which a viewer makes anew each time. */
  const rows = JSON.stringify(
    listed.map(({ key, title, detail, current }) => ({
      key,
      title,
      detail,
      current,
    })),
  );

  useLayoutEffect(() => {
    setContent({
      leave: interactive
        ? () => {
            leave();
          }
        : null,
      count,
      listed: (JSON.parse(rows) as Omit<ListedTab, "show">[]).map((tab) => ({
        ...tab,
        show: () => {
          show(tab.key);
        },
      })),
    });
    return () => {
      setContent(NO_CONTENT);
    };
  }, [interactive, count, rows, setContent]);

  const inPart = (part: Part, content: () => ReactNode) => {
    const element = parts[part] ?? null;
    return element === null ? null : createPortal(content(), element);
  };
  return (
    <>
      {children}
      {inPart("status", () => (
        <p
          role="status"
          className={cn(
            "flex min-w-0 items-center gap-2 text-sm font-medium",
            status.tone === "control" && "text-warning",
          )}
        >
          <StatusMark tone={status.tone} />
          {status.work === undefined ? (
            <span title={title} className="truncate">
              {status.label}
            </span>
          ) : (
            <>
              <span title={title} className="max-w-1/2 shrink-0 truncate">
                {status.work.bot}
              </span>{" "}
              {status.work.chat === null ? null : (
                <span
                  title={status.work.chat}
                  className="min-w-0 truncate font-normal text-muted-foreground"
                >
                  {status.work.chat}
                </span>
              )}{" "}
            </>
          )}
          {status.tone === "working" ? (
            <span
              aria-hidden="true"
              className="h-2 w-2 shrink-0 rounded-full bg-working"
            />
          ) : null}
          {status.work === undefined ? null : (
            <span className="shrink-0">{status.label}</span>
          )}
        </p>
      ))}
      {inPart("tabs", () => tabs ?? <BrowserTab />)}
      {inPart("add", () => add)}
      {inPart("navigation", () => navigation)}
      {inPart("control", () => control)}
      {inPart("tools", () => tools)}
      {inPart("address", () => address)}
      {inPart("cards", () => overview?.cards(closeOverview))}
      {inPart("newTab", () => overview?.newTab?.(closeOverview))}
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
 * The status as a button for the menu behind it. The button lies over the
 * words rather than around them: inside it, the live region would not be
 * announced.
 */
function StatusButton({
  button,
  title,
  menu,
  open,
  onPress,
  children,
}: {
  readonly button: RefObject<HTMLButtonElement | null>;
  readonly title: string;
  readonly menu: string;
  readonly open: boolean;
  readonly onPress: () => void;
  readonly children: ReactNode;
}) {
  const label =
    title === "" ? t("screen.options") : t("screen.optionsOf", { title });
  return (
    <div
      className="
        relative flex h-8 min-w-0 items-center pr-3 pl-1
        pointer-coarse:h-11 pointer-coarse:pl-2
      "
    >
      {children}
      <div className="absolute inset-0 grid">
        <Button
          ref={button}
          variant="ghost"
          size="sm"
          aria-label={label}
          title={label}
          aria-expanded={open}
          aria-controls={open ? menu : undefined}
          onClick={onPress}
          className="
            pointer-events-auto rounded-full
            hover:bg-foreground/8
            active:bg-foreground/12
          "
        />
      </div>
    </div>
  );
}

/** One action in the menu; with `pressed`, one that is on or off. */
function MenuAction({
  icon: Icon,
  label,
  pressed,
  onPress,
}: {
  readonly icon: LucideIcon;
  readonly label: string;
  readonly pressed?: boolean;
  readonly onPress: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      aria-pressed={pressed}
      onClick={onPress}
      className="
        w-full justify-start gap-2 rounded-lg px-2 text-foreground
        aria-pressed:bg-transparent aria-pressed:text-foreground
        aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
        aria-pressed:active:bg-secondary
      "
    >
      <Icon
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      <span className="mr-auto">{label}</span>
      {pressed === true ? (
        <Check aria-hidden="true" className="size-4 shrink-0" />
      ) : null}
    </Button>
  );
}

/**
 * What the status opens, next to it and in the top layer, so nothing clips
 * it. It takes the focus as it opens, and closes on a press outside or once
 * the focus leaves it.
 */
function OptionsMenu({
  id,
  button,
  onClose,
  children,
}: {
  readonly id: string;
  readonly button: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  const popup = useRef<HTMLDivElement>(null);
  const close = useEffectEvent(onClose);

  useLayoutEffect(() => {
    const element = popup.current;
    const from = button.current;
    if (element === null || from === null) {
      return;
    }
    if ("showPopover" in element) {
      element.popover = "manual";
      element.showPopover();
    }
    const fit = () => {
      const { left, top, right, bottom } = from.getBoundingClientRect();
      placePopup(
        element,
        { left, top, right, bottom },
        top + bottom > window.innerHeight ? { side: "above", gap: 8 } : {},
      );
    };
    fit();
    const first =
      element.querySelector<HTMLElement>('[aria-pressed="true"]') ??
      element.querySelector<HTMLElement>("button");
    first?.focus();
    const onPointerDown = ({ target }: PointerEvent) => {
      if (
        target instanceof Node &&
        !element.contains(target) &&
        !from.contains(target)
      ) {
        close();
      }
    };
    const listening = new AbortController();
    const { signal } = listening;
    document.addEventListener("pointerdown", onPointerDown, {
      capture: true,
      signal,
    });
    window.addEventListener("resize", fit, { signal });
    return () => {
      listening.abort();
    };
  }, [button]);

  return (
    <div
      ref={popup}
      id={id}
      role="group"
      aria-label={t("screen.options")}
      data-slot="viewer-options"
      className="
        fixed z-modal flex screen-options animate-pop-in flex-col gap-1
        overflow-y-auto overscroll-contain rounded-xl bg-popover p-1
        text-foreground shadow-md
      "
      onBlur={({ relatedTarget, currentTarget }) => {
        if (
          relatedTarget instanceof Node &&
          !currentTarget.contains(relatedTarget) &&
          relatedTarget !== button.current
        ) {
          onClose();
        }
      }}
    >
      {children}
    </div>
  );
}

const SOURCES = [
  { id: "browser", label: "screen.browser" },
  { id: "computer", label: "screen.computer" },
] as const;

/** Switches between a bot's browser and a node's own screen. */
function SourceSwitch({
  source,
  className,
  onSwitch,
}: {
  readonly source: Source;
  readonly className?: string;
  readonly onSwitch: (source: Source) => void;
}) {
  return (
    <div
      role="group"
      aria-label={t("screen.source")}
      className={cn("flex rounded-full screen-surface p-1", className)}
    >
      {SOURCES.map(({ id, label }) => (
        <Button
          key={id}
          variant="ghost"
          size="sm"
          aria-pressed={id === source}
          onClick={() => {
            if (id !== source) {
              onSwitch(id);
            }
          }}
          className={cn("flex-1 rounded-full px-5 text-sm", CHOSEN_ON_WINDOW)}
        >
          {t(label)}
        </Button>
      ))}
    </div>
  );
}

/** What is in front of the viewer, which gets the viewer's tabs. */
function Cover({
  content,
  listed,
}: {
  readonly content: (listed: readonly ListedTab[]) => ReactNode;
  readonly listed: readonly ListedTab[];
}) {
  return content(listed);
}

const NOBODY: FrameWork["waiting"] = [];

/**
 * All tabs in one row that scrolls sideways, with the wheel too, over a line
 * that shows where in it one is. While a tab that waits for the user is
 * scrolled away, their number stands at its end and goes to the first.
 */
function TabRow({
  waiting,
  children,
}: {
  readonly waiting: FrameWork["waiting"];
  readonly children: ReactNode;
}) {
  const row = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLSpanElement>(null);
  const away = useOutOfSight(row, waiting.map(({ sight }) => sight).join());
  const missed = waiting.filter(({ sight }) => away.has(sight));
  const [first] = missed;

  useEffect(() => {
    const element = row.current;
    if (element === null) {
      return;
    }
    const draw = () => {
      const { scrollLeft, scrollWidth, clientWidth } = element;
      const mark = line.current;
      if (mark === null || scrollWidth <= 0) {
        return;
      }
      const share = clientWidth / scrollWidth;
      mark.style.setProperty("width", `${String(share * 100)}%`);
      mark.style.setProperty(
        "left",
        `${String((scrollLeft / scrollWidth) * 100)}%`,
      );
      mark.style.setProperty("opacity", share < 0.999 ? "1" : "0");
    };
    const onWheel = (event: WheelEvent) => {
      if (
        event.ctrlKey ||
        Math.abs(event.deltaY) <= Math.abs(event.deltaX) ||
        element.scrollWidth <= element.clientWidth
      ) {
        return;
      }
      event.preventDefault();
      element.scrollLeft += event.deltaY;
    };
    draw();
    element.addEventListener("scroll", draw, { passive: true });
    element.addEventListener("wheel", onWheel, { passive: false });
    const sizes =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(draw);
    sizes?.observe(element);
    const tabs = new MutationObserver(draw);
    tabs.observe(element, { childList: true, subtree: true });
    return () => {
      element.removeEventListener("scroll", draw);
      element.removeEventListener("wheel", onWheel);
      sizes?.disconnect();
      tabs.disconnect();
    };
  }, []);

  return (
    <>
      <div className="relative flex min-w-0 flex-1">
        <div
          ref={row}
          className="flex min-w-0 flex-1 window-tabs items-stretch"
        >
          {children}
        </div>
        <span
          ref={line}
          aria-hidden="true"
          className="
            pointer-events-none absolute bottom-0 h-0.5 rounded-full
            bg-foreground/50 opacity-0
          "
        />
      </div>
      {first === undefined ? null : (
        <Button
          variant="ghost"
          size="sm"
          aria-label={t("work.missed", { count: missed.length })}
          className="
            window-tab-fill bg-warning/15 px-3 text-sm text-warning
            hover:bg-warning/15 hover:text-warning
          "
          onClick={() => {
            first.open();
            bringIntoSight(row, first.sight);
          }}
        >
          <ShieldAlert aria-hidden="true" className="size-4" />
          {missed.length}
          <ArrowRight aria-hidden="true" className="size-4" />
        </Button>
      )}
    </>
  );
}

/**
 * The window of the Screen panel. It is one from standby through every
 * connection: only its `children` change, a viewer that fills in its parts
 * with `ViewerContent`, so the window keeps its place, its width, and the
 * focus, and a stream runs on when the layout changes.
 *
 * - `small`: a card over the page, with the picture and one row under it.
 *   Dragged by either it goes anywhere, a press on the picture of a live one
 *   expands it, and its edge towards the middle of the page resizes it.
 * - `beside`: expanded where the workspace has room for a column (`useDock`).
 *   The chat next to it stays in use.
 * - `full`: expanded without that room, or by hand from `beside`: over a scrim.
 * - `phone`: expanded on a phone, it fills the screen, with every control at
 *   the bottom and the tabs in an overview over the picture.
 *
 * With `work` in front of the viewer, the window is expanded as well, whatever
 * the viewer under it was.
 *
 * Only an expanded view can be controlled, which gives the window a tint.
 * Opening it never moves the focus; expanding and minimizing it does. What
 * changes with the layout has `transition-none`, so the old one is never
 * painted on the way: only useScreenZoom moves it, with the plates.
 */
export function ViewerFrame({
  id,
  box,
  trigger,
  resize,
  picture,
  title,
  face,
  viewKey,
  live,
  onOpenLarge,
  onStop,
  onClose,
  previewWidth,
  onPreviewWidth,
  previewPlace,
  onPreviewPlace,
  source,
  sources,
  onSwitch,
  choices,
  computers,
  work = null,
  children,
}: {
  readonly id: string;
  /** Gets the window, which can take the focus a control inside it loses. */
  readonly box: RefObject<HTMLDivElement | null>;
  /** The page's button for the window, hidden while the small one covers it. */
  readonly trigger: RefObject<HTMLElement | null>;
  /** Gets what makes a live window large or small from outside it. */
  readonly resize?: Ref<(large: boolean) => void>;
  /** Gets the button that moves the small window; null while expanded. */
  readonly picture: RefObject<HTMLButtonElement | null>;
  /** What is shown or offered; empty while nothing is. */
  readonly title: string;
  readonly face: Bot | null;
  /** Names the connection shown. The menu closes when it changes. */
  readonly viewKey: string;
  /** Null on standby, which can neither be pinned nor minimized. */
  readonly live: LiveControls | null;
  /** On standby with something to show, connects to it in the large view. */
  readonly onOpenLarge: (() => void) | null;
  /** Ends the preview and goes back to standby; null while on standby. */
  readonly onStop: (() => void) | null;
  readonly onClose: () => void;
  /** The small view's width the user chose, in CSS px; null for the default. */
  readonly previewWidth: number | null;
  readonly onPreviewWidth: (width: number | null) => void;
  /** Where the user put the small view; null for where it first rests. */
  readonly previewPlace: Place | null;
  readonly onPreviewPlace: (place: Place) => void;
  readonly source: Source;
  /**
   * The sources that have something to show, `source` always. The small card
   * offers both, as standby says why one has nothing.
   */
  readonly sources: readonly Source[];
  readonly onSwitch: (source: Source) => void;
  /** The other bots and places to choose from, at the top of the menu. */
  readonly choices: ((close: () => void) => ReactNode) | null;
  /** The computers a phone lists in its overview while it shows one. */
  readonly computers: {
    readonly count: number;
    readonly cards: (close: () => void) => ReactNode;
  };
  readonly work?: FrameWork | null;
  /** The viewer; null where there is only the work. */
  readonly children: ReactNode;
}) {
  const hintId = useId();
  const resizeHintId = useId();
  const menuId = useId();
  const layer = useRef<HTMLDivElement>(null);
  const backdrop = useRef<HTMLDivElement>(null);
  const boxPlate = useRef<HTMLDivElement>(null);
  const pagePlate = useRef<HTMLDivElement>(null);
  const media = useRef<HTMLDivElement>(null);
  const listeners = useRef(new Set<MotionListener>());
  const options = useRef<HTMLButtonElement>(null);
  const counter = useRef<HTMLButtonElement>(null);
  const overview = useRef<HTMLDivElement>(null);
  const shown = useRef<ViewerLayout | null>(null);
  const [parts, setParts] = useState<Shell["parts"]>({});
  const [content, setContent] = useState(NO_CONTENT);
  /** Over the whole page by hand, though there is room beside the chat. */
  const [filled, setFilled] = useState(false);
  /** The view, as `viewKey` and layout, whose menu was opened. */
  const [menuIn, setMenuIn] = useState<string | null>(null);
  const [listing, setListing] = useState(false);
  const phone = usePhoneStage();
  const dock = useDock();

  const cover = work?.content ?? null;
  const covered = cover !== null;
  const standby = live === null && !covered;
  const expanded = covered || (live?.expanded ?? false);
  let layout: ViewerLayout = "small";
  if (expanded) {
    layout = phone
      ? "phone"
      : dock.width === null || filled
        ? "full"
        : "beside";
  }
  const small = layout === "small";
  const beside = layout === "beside";
  const desktop = beside || layout === "full";
  const covering = !small && !beside;
  const { leave, count, listed: viewerTabs } = content;
  const controlled = leave !== null;

  if (filled && !expanded) {
    setFilled(false);
  }
  const menuKey = `${viewKey}:${layout}`;
  const choosing = menuIn === menuKey && !controlled;
  if (menuIn !== null && !choosing) {
    setMenuIn(null);
  }
  const overviewOpen = listing && layout === "phone";
  if (listing && !overviewOpen) {
    setListing(false);
  }

  const setPart = useCallback((part: Part, element: HTMLElement | null) => {
    setParts((current) => ({ ...current, [part]: element }));
  }, []);
  const closeMenu = () => {
    options.current?.focus({ preventScroll: true });
    setMenuIn(null);
  };
  const closeOverview = useCallback(() => {
    counter.current?.focus({ preventScroll: true });
    setListing(false);
  }, []);

  const onMotion = useCallback((listener: MotionListener) => {
    const { current } = listeners;
    current.add(listener);
    return () => {
      current.delete(listener);
    };
  }, []);

  const withBrowser = sources.includes("browser");
  const onLeave = work?.onLeave;
  const shell = useMemo(
    () => ({
      layout,
      covered,
      uncover: () => {
        if (covered) onLeave?.();
      },
      face,
      parts,
      setPart,
      setContent,
      source,
      showBrowser: withBrowser
        ? () => {
            onSwitch("browser");
          }
        : null,
      closeOverview,
      onMotion,
    }),
    [
      layout,
      covered,
      onLeave,
      face,
      parts,
      setPart,
      source,
      withBrowser,
      onSwitch,
      closeOverview,
      onMotion,
    ],
  );

  const place = previewPlace ?? FIRST;
  const { move, endsDrag, onKeyDown, handle } = useCorner(
    box,
    media,
    place,
    onPreviewPlace,
    !small,
  );
  const { corner, x, y } = place;
  const { width, handle: resizeHandle } = usePreviewWidth(
    box,
    corner,
    previewWidth,
    onPreviewWidth,
    !small,
  );
  const covers = useCovers(box, trigger, place, width, !small);
  const onRight = corner.endsWith("right");
  const zoom = useScreenZoom(
    { box, page: media, boxPlate, pagePlate, backdrop },
    (moving) => {
      for (const listener of listeners.current) {
        listener(moving);
      }
    },
  );
  useModalLayer(layer, covering);
  useLayoutEffect(() => (beside ? takeDock(id) : undefined), [beside, id]);

  useLayoutEffect(() => {
    const before = shown.current;
    shown.current = layout;
    if (before === layout) {
      return;
    }
    const active = document.activeElement;
    const inside = box.current?.contains(active) === true;
    // What had it in the window went away with the old layout. In the chat
    // beside the window it stays, and nothing takes it as a view just opens.
    const held =
      before !== null &&
      (inside || active === null || active === document.body);
    if (small) {
      if (held && !standby) {
        picture.current?.focus({ preventScroll: true });
      }
    } else if (
      before === null || before === "small"
        ? covering || held
        : !inside && covering
    ) {
      box.current?.focus({ preventScroll: true });
    }
  }, [box, picture, layout, small, covering, standby]);

  useLayoutEffect(() => {
    if (overviewOpen) {
      overview.current?.focus({ preventScroll: true });
    }
  }, [overviewOpen]);

  // Ahead of the viewer, which may send Escape to the page, and of the window,
  // which it makes smaller: a layout effect here runs before the viewer's
  // effects, so this listener is the first on `window`.
  const onEscape = useEffectEvent((event: KeyboardEvent) => {
    if (
      (choosing || overviewOpen) &&
      event.key === "Escape" &&
      !event.shiftKey &&
      !event.isComposing &&
      event.target instanceof Node &&
      box.current?.contains(event.target) === true
    ) {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (choosing) {
        closeMenu();
      } else {
        closeOverview();
      }
    }
  });
  useLayoutEffect(() => {
    const listener = (event: KeyboardEvent) => {
      onEscape(event);
    };
    window.addEventListener("keydown", listener, true);
    return () => {
      window.removeEventListener("keydown", listener, true);
    };
  }, []);

  const expand = (next: boolean) => {
    zoom(() => {
      live?.onExpand(next);
    });
  };
  useImperativeHandle(resize, () => expand);
  const fill = (next: boolean) => {
    zoom(() => {
      setFilled(next);
    });
  };
  /** One step smaller: beside the chat again where there is room, or small. */
  const shrink = () => {
    if (layout === "full" && dock.width !== null) {
      fill(false);
    } else if (covered) {
      // Beside the chat it is no smaller, and nothing is under it there.
      if (layout === "full") work?.onLeave();
    } else {
      expand(false);
    }
  };

  useLocalAction("screen_view", (action) => {
    if (
      live === null &&
      (action.size !== undefined || action.pinned !== undefined)
    ) {
      throw new Error(t("screen.act.notLive"));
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

  const status = (
    <StatusButton
      button={options}
      title={title}
      menu={menuId}
      open={choosing}
      onPress={() => {
        if (choosing) {
          closeMenu();
        } else {
          setMenuIn(menuKey);
        }
      }}
    >
      <PartPlace part="status" setPart={setPart} />
    </StatusButton>
  );
  const closeButton = (
    <Button
      variant="ghost"
      size="icon"
      aria-label={t("screen.close")}
      title={t("screen.close")}
      className={cn(ON_WINDOW)}
      onClick={onClose}
    >
      <X aria-hidden="true" className="size-4" />
    </Button>
  );
  const larger = small
    ? { label: t("screen.expand"), Icon: Maximize2 }
    : beside
      ? { label: t("screen.fill"), Icon: Maximize2 }
      : dock.width === null
        ? { label: t("screen.minimize"), Icon: Minimize2 }
        : { label: t("screen.dock"), Icon: Minimize2 };
  // One button in both rows it can be in would be drawn anew in each anyway.
  const sizeButton =
    standby && onOpenLarge === null ? null : (
      <Button
        variant="ghost"
        size="icon"
        aria-label={larger.label}
        title={larger.label}
        className={cn(ON_WINDOW)}
        onClick={() => {
          if (standby) {
            onOpenLarge?.();
          } else if (small) {
            expand(true);
          } else if (beside) {
            fill(true);
          } else {
            shrink();
          }
        }}
      >
        <larger.Icon aria-hidden="true" className="size-4" />
      </Button>
    );
  const listed = source === "computer" ? computers.count : count;
  const list = work?.list ?? null;
  const ListChevron = list?.open === true ? ChevronUp : ChevronDown;

  return createPortal(
    <div
      ref={layer}
      className={cn(
        "transition-none",
        covering ? "screen-stage z-overlay flex" : "contents",
      )}
      onClick={(event) => {
        if (event.target === event.currentTarget && !controlled) {
          shrink();
        }
      }}
    >
      {/* Apart from the picture, which would else fade in with it. It stays to
          fade out as a large window becomes small. */}
      <div
        ref={backdrop}
        aria-hidden="true"
        data-control={covering && controlled ? "" : undefined}
        className={cn(
          "pointer-events-none screen-backdrop",
          covering ? "animate-fade-in" : "z-sticky hidden",
          phone && "screen-surface",
        )}
      />
      {/* What the window and the page are drawn on while they zoom. */}
      <div
        ref={boxPlate}
        aria-hidden="true"
        data-control={controlled ? "" : undefined}
        className={cn(
          "pointer-events-none fixed hidden origin-top-left screen-surface",
          !covering && "z-sticky",
        )}
      />
      <div
        ref={pagePlate}
        aria-hidden="true"
        className={cn(
          `pointer-events-none fixed hidden origin-top-left bg-surface-raised`,
          !covering && "z-sticky",
        )}
      />
      <div
        ref={box}
        id={id}
        role={covering ? "dialog" : beside ? "region" : "group"}
        aria-modal={covering ? true : undefined}
        aria-label={
          covered
            ? work?.title
            : standby
              ? t("screen.label")
              : t("screen.preview")
        }
        tabIndex={-1}
        data-slot="viewer-window"
        data-corner={small ? corner : undefined}
        data-over-trigger={covers ? "" : undefined}
        data-remote-keys={controlled ? "" : undefined}
        data-control={controlled ? "" : undefined}
        style={{
          "--screen-preview-width": small ? width : undefined,
          "--screen-offset-x": small ? `${String(x)}px` : undefined,
          "--screen-offset-y":
            small && y !== null ? `${String(y)}px` : undefined,
          "--screen-dock-width":
            beside && dock.width !== null
              ? `${String(dock.width)}px`
              : undefined,
        }}
        className={cn(
          `
            flex animate-fade-in flex-col screen-surface text-foreground
            transition-none
          `,
          !controlled && "outline-none",
          small && "screen-float z-sticky rounded-xl screen-card shadow-md",
          beside && "screen-docked z-sticky rounded-xl",
          layout === "full" &&
            "relative screen-inset min-w-0 flex-1 rounded-xl shadow-md",
          layout === "phone" && "relative screen-inset min-w-0 flex-1",
        )}
        onKeyDownCapture={(event) => {
          if (leave !== null && event.key === "Escape" && event.shiftKey) {
            event.preventDefault();
            event.stopPropagation();
            leave();
          }
        }}
        onKeyDown={(event) => {
          // Held down, the Shift+Esc that ended the takeover repeats here.
          if (
            expanded &&
            !controlled &&
            event.key === "Escape" &&
            !event.shiftKey &&
            !event.repeat
          ) {
            event.preventDefault();
            event.stopPropagation();
            shrink();
          }
        }}
      >
        <span className="sr-only">{title}</span>
        {/* Above the page, over which a hint of a button here may reach. */}
        {desktop ? (
          <div className="relative z-sticky shrink-0 animate-fade-in">
            <div
              className={cn(
                "flex min-w-0 items-stretch overflow-hidden rounded-t-xl",
                !controlled && "bg-sidebar",
              )}
            >
              {sources.includes("computer") ? (
                <div
                  data-shown={source === "computer" && !covered}
                  className="flex window-tab items-center"
                >
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={t("screen.computer")}
                    title={t("screen.computer")}
                    aria-pressed={source === "computer" && !covered}
                    className={cn("screen-button window-tab-fill", CHOSEN_TAB)}
                    onClick={() => {
                      if (source !== "computer") {
                        onSwitch("computer");
                      }
                      shell.uncover();
                    }}
                  >
                    <Monitor aria-hidden="true" className="size-4" />
                  </Button>
                </div>
              ) : null}
              <TabRow waiting={work?.waiting ?? NOBODY}>
                <PartPlace part="tabs" setPart={setPart} />
                {work?.tabs}
              </TabRow>
              <div className="flex shrink-0 items-center px-1">
                <PartPlace part="add" setPart={setPart} />
                {list === null ? null : (
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-expanded={list.open}
                    className="
                      font-normal text-foreground
                      hover:bg-foreground/8
                      active:bg-foreground/12
                    "
                    onClick={list.onPress}
                  >
                    {t("work.allCount", {
                      count: list.count + viewerTabs.length,
                    })}
                    <ListChevron aria-hidden="true" className="size-4" />
                  </Button>
                )}
                {sizeButton}
                {closeButton}
              </div>
            </div>
            {/* It stays, hidden, for the viewer that goes on under the work. */}
            <div
              hidden={covered}
              className={cn(
                "min-w-0 p-2",
                !covered && "flex items-center gap-2",
              )}
            >
              <div className="flex min-w-0 flex-1 items-center">
                <PartPlace part="navigation" setPart={setPart} />
              </div>
              <PartPlace part="control" setPart={setPart} />
            </div>
          </div>
        ) : null}

        <div
          inert={overviewOpen}
          className={cn(
            "relative flex min-h-0 flex-col transition-none",
            !small && "flex-1",
            desktop && !covered && "mx-2 mb-2",
            layout === "phone" && controlled && "mx-2 mt-2",
          )}
        >
          {cover === null ? null : (
            <div
              className="
                absolute inset-0 z-sticky flex min-w-0 flex-col overflow-hidden
                rounded-b-xl bg-background
              "
            >
              <Cover content={cover} listed={viewerTabs} />
            </div>
          )}
          {/* Small, it is always 16:9, however tall a canvas in it still is
              (`min-h-0`): `screen-float` narrows on a short viewport. Only a
              long notice makes it taller. */}
          <div
            ref={media}
            data-layout={layout}
            // Under the work it goes on, unseen and out of reach.
            inert={covered}
            className={cn(
              "relative flex flex-col screen-page transition-none",
              covered && "invisible",
              small ? "aspect-video w-full shrink-0" : "flex-1",
              !standby && "min-h-0",
            )}
          >
            <ShellContext value={shell}>{children}</ShellContext>
            {/* Covers the small picture: a drag or an arrow key moves it, a
                press expands a live one. The resize handle lies over its
                inner edge. Neither has a `title`, whose tooltip would cover
                what the user watches. */}
            {small ? (
              <div className="absolute inset-0 grid">
                <Button
                  ref={picture}
                  variant="ghost"
                  aria-label={t("screen.move")}
                  aria-describedby={hintId}
                  className={cn(
                    `
                      touch-none rounded-lg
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
            ) : null}
            {small ? (
              <div
                role="separator"
                tabIndex={0}
                aria-orientation="vertical"
                aria-label={t("screen.resizePreview")}
                aria-describedby={resizeHintId}
                className={cn(
                  `
                    group absolute inset-y-0 flex w-6 cursor-ew-resize
                    touch-none items-center justify-center outline-none
                    select-none
                  `,
                  onRight ? "-left-2" : "-right-2",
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
                    h-6 w-1 rounded-full bg-background opacity-0 ring-2
                    ring-foreground/60 transition-opacity
                    group-hover:opacity-100
                    group-focus-visible:opacity-100
                    group-focus-visible:outline-2
                    group-focus-visible:outline-offset-2
                    group-focus-visible:outline-ring
                    pointer-coarse:opacity-100
                  "
                />
              </div>
            ) : null}
          </div>
          {/* In control it takes no press, so it never blocks the page. */}
          {(desktop && !covered) || (layout === "phone" && controlled) ? (
            <div
              className="
                pointer-events-none absolute inset-x-2 bottom-4 flex
                animate-fade-in justify-center
              "
            >
              <div
                className="
                  flex min-w-0 items-center rounded-full bg-surface-raised p-0.5
                  shadow-md
                "
              >
                {controlled ? (
                  <div className="flex h-8 min-w-0 items-center px-3">
                    <PartPlace part="status" setPart={setPart} />
                  </div>
                ) : (
                  status
                )}
              </div>
            </div>
          ) : null}
        </div>

        {/* The row moves the card too. A press on its buttons that turns into
            a drag is none on them. */}
        {small ? (
          <div
            className="
              flex screen-row shrink-0 cursor-grab touch-none items-center
              justify-between select-none
              active:cursor-grabbing
              pointer-coarse:py-1
            "
            {...handle}
            onClickCapture={(event) => {
              if (endsDrag(event)) {
                event.preventDefault();
                event.stopPropagation();
              }
            }}
          >
            {status}
            <div className="flex shrink-0">
              {sizeButton}
              {closeButton}
            </div>
          </div>
        ) : null}

        {layout === "phone" ? (
          <div
            inert={overviewOpen}
            className="
              relative z-sticky flex shrink-0 animate-fade-in flex-col gap-2
              px-3 pt-2 safe-bottom
              sm:flex-row sm:items-center
            "
          >
            <div
              className="
                flex min-w-0 items-center justify-between gap-2
                sm:flex-1
              "
            >
              {controlled ? (
                <PartPlace part="tools" setPart={setPart} />
              ) : (
                status
              )}
              <div className="ml-auto flex shrink-0">
                <PartPlace part="control" setPart={setPart} />
              </div>
            </div>
            <div
              className="
                flex min-w-0 items-center gap-2
                sm:flex-1
              "
            >
              <Button
                variant="outline"
                className="
                  gap-1 rounded-full bg-background pr-4 pl-3
                  hover:bg-background
                "
                onClick={() => {
                  expand(false);
                }}
              >
                <ChevronLeft aria-hidden="true" className="size-4" />
                {t("screen.chat")}
              </Button>
              <div className="flex min-w-0 flex-1">
                <PartPlace part="address" setPart={setPart} />
              </div>
              {listed === null && sources.length < 2 ? null : (
                <Button
                  ref={counter}
                  variant="ghost"
                  size="icon"
                  aria-label={
                    listed === null
                      ? t("screen.source")
                      : source === "computer"
                        ? t("screen.computers", { count: listed })
                        : t("screen.tabs", { count: listed })
                  }
                  aria-haspopup="dialog"
                  aria-expanded={overviewOpen}
                  className={cn(ON_WINDOW, "text-foreground")}
                  onClick={() => {
                    setListing(true);
                  }}
                >
                  {source === "computer" ? (
                    <Monitor aria-hidden="true" className="size-5" />
                  ) : listed === null ? (
                    <Layers aria-hidden="true" className="size-5" />
                  ) : (
                    <span
                      className="
                        flex size-5 items-center justify-center rounded-sm
                        text-xs font-semibold text-foreground ring-2
                        ring-foreground
                      "
                    >
                      {listed}
                    </span>
                  )}
                </Button>
              )}
            </div>
          </div>
        ) : null}

        {overviewOpen ? (
          <div
            ref={overview}
            role="group"
            aria-label={t(
              source === "computer" ? "screen.computer" : "screen.browser",
            )}
            tabIndex={-1}
            className="
              absolute inset-0 z-overlay flex animate-fade-in flex-col edge-top
              edge-right edge-left bg-background outline-none
            "
          >
            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto p-3">
              {sources.length > 1 ? (
                <SourceSwitch
                  source={source}
                  className="mb-4 self-center"
                  onSwitch={onSwitch}
                />
              ) : null}
              {source === "computer" ? (
                <Closing content={computers.cards} close={closeOverview} />
              ) : (
                <PartPlace part="cards" setPart={setPart} />
              )}
            </div>
            <div
              className="
                grid shrink-0 grid-cols-3 items-center gap-2 px-3 pt-2
                safe-bottom
              "
            >
              <div className="flex">
                <PartPlace part="newTab" setPart={setPart} />
              </div>
              <p className="text-center text-sm text-muted-foreground">
                {listed === null
                  ? null
                  : source === "computer"
                    ? t("screen.computers", { count: listed })
                    : t("screen.tabs", { count: listed })}
              </p>
              <Button
                className="justify-self-end rounded-full px-5"
                onClick={closeOverview}
              >
                {t("screen.done")}
              </Button>
            </div>
          </div>
        ) : null}

        {choosing ? (
          <OptionsMenu
            id={menuId}
            button={options}
            onClose={() => {
              setMenuIn(null);
            }}
          >
            {choices === null ? null : (
              <Closing content={choices} close={closeMenu} />
            )}
            {small ? (
              <SourceSwitch
                source={source}
                onSwitch={(next) => {
                  closeMenu();
                  onSwitch(next);
                }}
              />
            ) : null}
            {live === null ? null : (
              <MenuAction
                icon={Pin}
                label={t("screen.pin")}
                pressed={live.pinned}
                onPress={() => {
                  closeMenu();
                  live.onPin();
                }}
              />
            )}
            {/* Elsewhere a button of its own does it. */}
            {desktop && dock.width !== null ? (
              <MenuAction
                icon={Minimize2}
                label={t("screen.minimize")}
                onPress={() => {
                  expand(false);
                }}
              />
            ) : null}
            {onStop === null ? null : (
              <MenuAction
                icon={EyeOff}
                label={t("screen.stop")}
                onPress={onStop}
              />
            )}
          </OptionsMenu>
        ) : null}
        <span id={hintId} hidden>
          {t(standby ? "screen.moveHint" : "screen.moveOrExpandHint")}
        </span>
        <span id={resizeHintId} hidden>
          {t("screen.resizeHint")}
        </span>
      </div>
      {/* The large view covers the page's strip. */}
      {covering ? <WindowDragStrip /> : null}
    </div>,
    document.body,
  );
}
