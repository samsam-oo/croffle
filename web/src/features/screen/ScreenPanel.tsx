import {
  Check,
  ChevronDown,
  Eye,
  GlobeOff,
  Monitor,
  MonitorOff,
} from "lucide-react";
import {
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type { Bot, Engine } from "../connection";
import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import { Button, cn, useShortcuts, useWorkspaceShortcut } from "../../ui";
import { BrowserViewer } from "../browser/BrowserViewer";
import { InactiveBrowser } from "../browser/InactiveBrowser";
import { useLocalAction } from "../chat/manageLocal";
import { botLabels, displayLabels } from "../labels";
import {
  navigate,
  useChatDestination,
  usePageRevealed,
  useRouteParam,
  useViewerRoute,
  viewerPage,
} from "../shell/navigation";
import { LINGER_MS, type LeftViews } from "./leftViews";
import {
  advance,
  type Attention,
  finished,
  IDLE,
  opened,
  sameTarget,
  type ScreenState,
  type Source,
  sourceOf,
  type Target,
  turnsOn,
  type Viewing,
  visit,
} from "./lifecycle";
import { Standby } from "./Monitor";
import { nodeLabel } from "./nodeLabel";
import { BROWSER, openTo, SCREEN } from "./scopes";
import { ScreenViewer } from "./ScreenViewer";
import type { Place as Rest } from "./useCorner";
import { ViewerFrame, type ViewerProps } from "./ViewerFrame";

/** Where a source can be shown: a node by its ID, or the default browser. */
type Place = Target["nodeId"];

const SOURCES: readonly { readonly id: Source; readonly label: string }[] = [
  { id: "computer", label: "Computer" },
  { id: "browser", label: "Browser" },
];

/**
 * Turns whose screen the user closed on this page, as `<log>:<turn>`. Kept
 * past the chat, so leaving it and coming back opens none of them again.
 */
const dismissals = new Set<string>();

function subscribeAttention(onChange: () => void): () => void {
  document.addEventListener("visibilitychange", onChange);
  window.addEventListener("focus", onChange);
  window.addEventListener("blur", onChange);
  const unsubscribe = subscribeWindowHidden(onChange);
  return () => {
    unsubscribe();
    document.removeEventListener("visibilitychange", onChange);
    window.removeEventListener("focus", onChange);
    window.removeEventListener("blur", onChange);
  };
}

/** Read on every render, so a dialog needs no event of its own. */
function readAttention(): Attention {
  if (isWindowHidden()) {
    return "closed";
  }
  if (document.visibilityState !== "visible") {
    return "hidden";
  }
  return document.hasFocus() &&
    document.querySelector(
      '[data-slot="dialog-overlay"]:not([data-state="closed"])',
    ) === null
    ? "active"
    : "inactive";
}

/** An idle monitor that only explains why nothing is shown. */
function Notice({
  source,
  children,
}: {
  readonly source: Source;
  readonly children: ReactNode;
}) {
  const Icon = source === "computer" ? MonitorOff : GlobeOff;
  return (
    <Standby>
      <Icon aria-hidden="true" className="size-5" />
      <p role="status" className="max-w-full text-xs text-monitor-foreground">
        {children}
      </p>
    </Standby>
  );
}

/** Why `source` has nothing to show for `bots`, and what to do about it. */
function unavailable(
  engine: Engine,
  online: boolean,
  source: Source,
  bots: readonly Bot[],
): string {
  if (!online) {
    return engine.status === "connecting"
      ? "Connecting to the engine."
      : `No ${source === "computer" ? "screen" : "browser"} while the engine is offline.`;
  }
  const scope = source === "computer" ? SCREEN : BROWSER;
  const allowed = engine.nodes.filter((node) => (node.scopes & scope) !== 0);
  if (source === "computer") {
    if (allowed.length === 0) {
      return "No paired node is allowed Screen. Allow it in Settings, under Nodes.";
    }
    return allowed.some((node) => node.online)
      ? "The node allowed to use Screen does not offer one."
      : "No node allowed to use Screen is online.";
  }
  if (allowed.length === 0) {
    return "The browser service is not running.";
  }
  const open = allowed.filter((node) =>
    bots.some(({ id }) => openTo(node, id)),
  );
  if (open.length === 0) {
    return "No browser for this chat’s bots. Choose bots in Settings, under Nodes.";
  }
  return open.some((node) => node.online)
    ? "The node allowed to use Browser does not offer one."
    : "No node allowed to use Browser is online.";
}

/** Switches between a node's own screen and a bot's browser. */
function SourceSwitch({
  source,
  floating,
  onSwitch,
}: {
  readonly source: Source;
  /** Straight over the chat, so it brings a backing of its own. */
  readonly floating: boolean;
  readonly onSwitch: (source: Source) => void;
}) {
  // As tall as a button beside it, which comes and goes, so that the picture
  // of a window at the bottom of the page stays put.
  return (
    <div
      className="
        flex min-h-8 shrink-0 items-center
        pointer-coarse:min-h-11
      "
    >
      <div
        role="group"
        aria-label="Screen source"
        className={cn(
          "flex rounded-md",
          floating
            ? "pointer-events-auto bg-surface-raised shadow-md"
            : "bg-surface-sunken",
        )}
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
            className="source-choice"
          >
            <span>{label}</span>
          </Button>
        ))}
      </div>
    </div>
  );
}

/** One choice among several, as a row of toggle buttons. */
function Choices<Id extends number | null>({
  label,
  selected,
  options,
  floating,
  whole = false,
  dropdown = false,
  onChoose,
}: {
  readonly label: string;
  readonly selected: Id;
  readonly options: readonly {
    readonly id: Id;
    readonly title: string;
  }[];
  /** Straight over the chat, so it brings a backing of its own. */
  readonly floating: boolean;
  /** Long names wrap instead of being cut. */
  readonly whole?: boolean;
  /** A flat, labeled row list in the live browser dropdown. */
  readonly dropdown?: boolean;
  readonly onChoose: (id: Id) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className={cn(
        dropdown
          ? "flex min-w-0 flex-col items-stretch"
          : `
            flex screen-choices max-w-full shrink-0 flex-wrap gap-1 self-center
            overflow-y-auto rounded-lg p-1
          `,
        !dropdown &&
          (floating
            ? "pointer-events-auto bg-surface-raised shadow-md"
            : "bg-surface-sunken"),
      )}
    >
      {dropdown ? (
        <span className="mb-1 px-2 text-xs font-medium text-muted-foreground">
          {label}
        </span>
      ) : null}
      {options.map(({ id, title }) => (
        <Button
          key={String(id)}
          variant="ghost"
          size="sm"
          aria-pressed={id === selected}
          onClick={() => {
            onChoose(id);
          }}
          title={title}
          className={cn(
            dropdown
              ? `
                w-full justify-start gap-2 text-left
                aria-pressed:bg-transparent aria-pressed:text-foreground
                aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
                aria-pressed:active:bg-secondary
              `
              : "max-w-full min-w-0",
          )}
        >
          {dropdown ? (
            <Check
              aria-hidden="true"
              className={cn(
                "size-4 shrink-0",
                id === selected ? "opacity-100" : "opacity-0",
              )}
            />
          ) : null}
          <span
            className={cn(
              whole ? "text-left wrap-anywhere whitespace-normal" : "truncate",
            )}
          >
            {title}
          </span>
        </Button>
      ))}
    </div>
  );
}

/**
 * What the title of a live browser opens: the bots of the chat and the places
 * of their browsers, also where there is only the one shown. It takes the
 * focus as it opens.
 */
function BrowserChoices({
  id,
  children,
}: {
  readonly id: string;
  readonly children: ReactNode;
}) {
  const group = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Scrolls to it among many, unlike the other moves of the focus here.
    group.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
  }, []);
  return (
    <div
      ref={group}
      id={id}
      role="group"
      aria-label="Choose browser"
      className="flex w-full min-w-0 shrink-0 flex-col gap-2"
    >
      {children}
    </div>
  );
}

/** The places there are to choose from, the one of `target` among them. */
function PlaceChoices({
  target: { nodeId, botId },
  places,
  placeName,
  floating,
  onChoose,
}: {
  readonly target: Target;
  /** Where the source of `target` can be shown now. */
  readonly places: readonly Place[];
  readonly placeName: (place: Place) => string;
  readonly floating: boolean;
  readonly onChoose: (target: Target) => void;
}) {
  return (
    <div
      className={cn(
        "flex shrink-0",
        floating ? "w-0 min-w-full justify-center" : "max-w-full min-w-0",
      )}
    >
      <Choices
        label={botId === null ? "Node to view" : "Browser to view"}
        selected={nodeId}
        options={places.map((id) => ({ id, title: placeName(id) }))}
        floating={floating}
        onChoose={(id) => {
          onChoose({ nodeId: id, botId });
        }}
      />
    </div>
  );
}

interface ScreenPanelProps {
  readonly engine: Engine;
  /** The chat it floats over, whose turns may open it. */
  readonly sessionId: bigint;
  /** The bot that answers for the chat; its browser is offered first. */
  readonly bot: Bot;
  /** IDs of a group chat's bots; empty in a direct chat. */
  readonly members: readonly number[];
  /** IDs of the other bots that answer or have answered in the chat. */
  readonly guests?: readonly number[];
  /** Keeps the live browser open here for the way back; else none is. */
  readonly views?: LeftViews;
}

/** The screen of one chat; see `ScreenPanel`. */
function ChatScreen({
  engine,
  sessionId,
  bot,
  members,
  guests = [],
  views,
  away,
}: ScreenPanelProps & {
  /**
   * Another page is open, though a phone still slides this one away. Nothing
   * shows then, and what is open here is left as it is for the way back.
   */
  readonly away: boolean;
}) {
  const frameId = useId();
  const pickerId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  /** The title of a live browser, which opens the choices of another. */
  const titleButton = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const picture = useRef<HTMLButtonElement>(null);
  /** What connects: "Preview", or "Reconnect" to an inactive browser. */
  const preview = useRef<HTMLButtonElement>(null);
  /**
   * Where the focus was last: inside the window, or elsewhere. `wanted` while
   * what the user just did is to move it.
   */
  const focus = useRef<"elsewhere" | "inside" | "wanted">("elsewhere");
  const attention = useSyncExternalStore(subscribeAttention, readAttention);
  const [held, setHeld] = useState(IDLE);
  /**
   * Where the user last chose or previewed a browser, first the default one.
   * `chosen` also holds what only a bot used, or what was only offered.
   */
  const [preferred, setPreferred] = useState<Place>(null);
  /** The `left` of the view that went back to standby, for its next. */
  const [carried, setCarried] = useState<Viewing["left"]>([]);
  /** The small window's width the user chose, for either source. */
  const [previewWidth, setPreviewWidth] = useState<number | null>(null);
  /** Where the user put the small window, until it closes. */
  const [previewPlace, setPreviewPlace] = useState<Rest | null>(null);
  /** The view, as `pickerKey`, whose title was pressed to choose another. */
  const [pickingIn, setPickingIn] = useState<string | null>(null);
  /** The screen the address names in this chat, and the one last taken in. */
  const route = useViewerRoute(sessionId);
  const [visited, setVisited] = useState<typeof route>(null);
  /** What the address closed last, as `dismissals` keeps it. */
  const [letGo, setLetGo] = useState<readonly string[]>([]);
  /** The way here was Back, Forward, or the like, not a press on a link. */
  const revealed = usePageRevealed();
  /** The user came for something in the chat, which a large view would cover. */
  const directed = useChatDestination(sessionId);

  const online = engine.status === "online" && engine.key !== "";
  const reachable = online ? engine.nodes.filter((node) => node.online) : [];
  // Being allowed is not enough where the engine tells what a node offers.
  const browserNodes = reachable.filter(
    ({ effective = 0 }) => (effective & BROWSER) !== 0,
  );
  const screens: readonly Place[] = reachable
    .filter(({ scopes, effective = scopes }) => (effective & SCREEN) !== 0)
    .map(({ id }) => id);
  /** Where the browser of `botId`, or with null a computer, can be shown. */
  const placesOf = (botId: Target["botId"]): readonly Place[] => {
    if (botId === null) {
      return screens;
    }
    const nodes = browserNodes
      .filter((node) => openTo(node, botId))
      .map(({ id }) => id);
    return online && engine.defaultBrowser ? [null, ...nodes] : nodes;
  };
  const bots = [
    bot,
    ...engine.bots.filter(({ id }) => id !== bot.id && members.includes(id)),
    ...engine.bots.filter(
      ({ id }) => id !== bot.id && !members.includes(id) && guests.includes(id),
    ),
  ];
  // Told apart among all of them, so each has the name Settings gives it.
  const nodeNames = useMemo(
    () => displayLabels(engine.nodes, nodeLabel),
    [engine.nodes],
  );
  const botNames = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const placeName = (place: Place) =>
    place === null ? "Default browser" : (nodeNames.get(place) ?? "the node");
  const botName = (id: number) => botNames.get(id) ?? "the bot";
  const viewable = ({ nodeId, botId }: Target) =>
    placesOf(botId).includes(nodeId) &&
    (botId === null || bots.some(({ id }) => id === botId));
  /** Whether the user keeps the bot of `target` from its node. */
  const denied = ({ nodeId, botId }: Target) => {
    const node = engine.nodes.find(({ id }) => id === nodeId);
    return node !== undefined && botId !== null && !openTo(node, botId);
  };

  const log = engine.log ?? 0;
  /** The view the user left this chat with, until it is open again or not. */
  const [left, setLeft] = useState(() => views?.get(sessionId, log) ?? null);
  /** When the time after which the view closes by itself began. */
  const closingSince = useRef<number | null>(null);
  const turnKey = (turn: bigint) => `${String(log)}:${String(turn)}`;
  /** The turns at work on what `shown` shows, or showed before a switch. */
  const turnsIn = (shown: Viewing) =>
    [...shown.left, ...turnsOn(held, shown.target)].map(turnKey);

  const linked: Target | null =
    route === null
      ? null
      : {
          nodeId: route.nodeId,
          botId: route.source === "computer" ? null : (route.botId ?? bot.id),
        };
  const around = {
    events: engine.events,
    log,
    sessionId,
    online,
    viewable,
    dismissed: (turn: bigint) => dismissals.has(turnKey(turn)),
  };
  let current = held;
  let moved = route !== visited && !away;
  if (left !== null && !away) {
    // Another view that the address names goes first, and so does the popup.
    if (
      (linked !== null && !sameTarget(linked, left.state.viewing.target)) ||
      held.choosing ||
      attention === "closed"
    ) {
      setLeft(null);
    } else if (!online || attention === "hidden") {
      // Whether it is still there shows once the user and the engine are.
      moved = false;
    } else {
      setLeft(null);
      const back = views?.resume(left, around, linked !== null) ?? null;
      if (back !== null) {
        const { viewing } = back;
        current =
          directed && viewing !== null
            ? { ...back, viewing: { ...viewing, expanded: false } }
            : back;
        setPreviewWidth(left.width);
        setPreviewPlace(left.place);
      }
      // An entry of the history only tells what was open then. A link to a view
      // that closed opens it anew.
      if (back !== null || revealed) {
        setVisited(route);
        moved = false;
      }
    }
  }
  // Only a change of the address, such as Back or a link opened, moves the
  // view. What the user does here changes both at once, so nothing is left to
  // take in. A screen that is not there yet, or no more, is waited for.
  if (moved) {
    setVisited(route);
    current = visit(held, linked);
    if (current.viewing !== held.viewing) {
      if (linked === null) {
        // As with "Stop preview", the same turns do not open it again.
        setLetGo(held.viewing === null ? [] : turnsIn(held.viewing));
      } else if (linked.botId !== null) {
        setPreferred(linked.nodeId);
      }
    }
  }
  const state = advance(current, { ...around, attention });
  if (state !== held) {
    setHeld(state);
  }
  const { viewing, pinned, choosing, chosen, uses } = state;

  /** The screen of `source`, or of either, a bot at work used last. */
  const inUse = (source?: Source): Target | null =>
    uses.findLast(
      ({ target }) =>
        (source === undefined || sourceOf(target) === source) &&
        viewable(target),
    )?.target ?? null;
  /** The bot whose browser is offered while it has one: chosen, or the lead. */
  const owner =
    bots.find(({ id }) => id === chosen.browser?.botId)?.id ?? bot.id;
  /** What `source` offers: the last chosen if it still can, else the first. */
  const offer = (source: Source): Target | null => {
    const last = chosen[source];
    const owners =
      source === "computer" ? [null] : [owner, ...bots.map(({ id }) => id)];
    for (const botId of owners) {
      const places = placesOf(botId);
      const nodeId =
        last !== null && places.includes(last.nodeId) ? last.nodeId : places[0];
      if (nodeId !== undefined) {
        return { nodeId, botId };
      }
    }
    return null;
  };

  const source =
    viewing === null
      ? (state.source ??
        (screens.length === 0 && offer("browser") !== null
          ? "browser"
          : "computer"))
      : sourceOf(viewing.target);
  const target = viewing === null ? offer(source) : viewing.target;
  const shownBot = bots.find(({ id }) => id === target?.botId);
  const shown =
    viewing !== null && viewable(viewing.target) ? viewing.target : null;
  const inactive = viewing?.inactive ?? false;
  const expanded = viewing?.expanded ?? false;
  const closing = finished(state);
  const endedAt = viewing?.endedAt;
  const closesFrom = viewing?.closingSince ?? null;
  // What the one window shows, if it is open.
  let open: "none" | "idle" | "waiting" | "viewer" = "none";
  if (!away) {
    if (viewing !== null) {
      open = shown === null && !inactive ? "waiting" : "viewer";
    } else if (choosing) {
      open = "idle";
    }
  }
  if (open === "none" && previewPlace !== null && !away) {
    setPreviewPlace(null);
  }

  /**
   * Puts the screen the user keeps open in the address, or takes it out with
   * null. One a bot opened is there only once pinned.
   */
  const locate = (kept: Target | null) => {
    if (kept !== null) {
      navigate("chat", viewerPage(sessionId, kept, bot.id));
    } else if (route !== null) {
      navigate("chat", String(sessionId));
    }
  };
  const update = (change: Partial<ScreenState>) => {
    setHeld((current) => ({ ...current, ...change }));
  };
  const updateViewing = (change: (viewing: Viewing) => Partial<Viewing>) => {
    setHeld((current) =>
      current.viewing === null
        ? current
        : {
            ...current,
            viewing: { ...current.viewing, ...change(current.viewing) },
          },
    );
  };
  /** Puts the window on standby, where `source` offers what is in `chosen`. */
  const standBy = (
    source: Source | null,
    chosen: ScreenState["chosen"],
    left: Viewing["left"],
  ) => {
    setCarried(left);
    update({ viewing: null, pinned: true, choosing: true, source, chosen });
    locate(null);
  };
  /** Puts the window on standby, offering what a bot at work uses first. */
  const choose = (first: Source | null, left: Viewing["left"] = []) => {
    standBy(
      first,
      {
        computer: inUse("computer") ?? chosen.computer,
        browser: inUse("browser") ?? chosen.browser,
      },
      left,
    );
  };
  /** The turns at work on what is open do not open it again. */
  const dismiss = () => {
    if (viewing !== null) {
      for (const turn of turnsIn(viewing)) {
        dismissals.add(turn);
      }
    }
  };
  const leave = () => {
    dismiss();
    update({ pinned: false, choosing: false, viewing: null });
    locate(null);
  };
  const close = () => {
    focus.current = "wanted";
    leave();
  };
  const reconnect = () => {
    updateViewing(({ attempt }) => ({ attempt: attempt + 1, inactive: false }));
  };
  useLocalAction("close_screen", () => {
    if (viewing === null && !choosing) {
      throw new Error("No screen is open in this chat.");
    }
    leave();
  });
  useLocalAction("reconnect_screen", () => {
    if (viewing === null) {
      throw new Error("No screen is open in this chat.");
    }
    reconnect();
  });
  /** Ends the connection and offers the same screen again. */
  const stop = ({ target: before, left }: Viewing) => {
    dismiss();
    focus.current = "wanted";
    standBy(source, { ...chosen, [source]: before }, [
      ...left,
      ...turnsOn(state, before),
    ]);
  };
  const togglePin = () => {
    update({ pinned: !pinned });
    updateViewing(() => ({ closingSince: null }));
    // Unpinned, it follows the bots and closes by itself.
    locate(pinned || viewing === null ? null : viewing.target);
  };
  /** Shows `next` in the open view, which stays there until it is unpinned. */
  const show = (next: Target, picked: Target | null) => {
    update({ pinned: true });
    updateViewing(({ target: before, left }) => ({
      target: next,
      picked,
      left: [...left, ...turnsOn(state, before)],
      attempt: 0,
      inactive: false,
    }));
    locate(next);
  };
  const onSwitch = (next: Source) => {
    if (viewing === null) {
      update({ source: next });
      return;
    }
    const { picked } = viewing;
    const back =
      picked !== null && sourceOf(picked) === next && viewable(picked)
        ? picked
        : null;
    let to = back ?? inUse(next);
    if (to === null) {
      const first = offer(next);
      if (next === "computer") {
        to = first;
      } else {
        const known = { nodeId: preferred, botId: owner };
        to = viewable(known) ? known : null;
      }
    }
    // On standby, any other browser is named before it is connected to.
    if (to === null) {
      choose(next, [...viewing.left, ...turnsOn(state, viewing.target)]);
    } else {
      show(to, picked);
    }
  };
  const onChoose = (next: Target) => {
    if (viewing === null) {
      update({ source, chosen: { ...chosen, [source]: next } });
    } else if (!sameTarget(next, viewing.target)) {
      if (next.botId !== null) {
        setPreferred(next.nodeId);
      }
      show(next, next);
    }
  };
  /** Turns to the bot `botId`, which stays on `nodeId` if it may use it. */
  const chooseBot = (nodeId: Place, botId: number) => {
    const next = { nodeId, botId };
    if (viewing !== null && denied(next)) {
      // Standby names its other browser before it is connected to.
      standBy("browser", { ...chosen, browser: next }, [
        ...viewing.left,
        ...turnsOn(state, viewing.target),
      ]);
    } else {
      onChoose(next);
    }
  };

  useEffect(() => {
    for (const turn of letGo) {
      dismissals.add(turn);
    }
  }, [letGo]);

  // One address for each screen: a link may name the lead, which goes without
  // saying, and the lead may change under an open view. With the commit, so it
  // never replaces a page the user opened after it.
  const address =
    route !== null && pinned && viewing !== null
      ? viewerPage(sessionId, viewing.target, bot.id)
      : null;
  useLayoutEffect(() => {
    if (address !== null) {
      navigate("chat", address, "replace");
    }
  }, [address]);

  // What closed by itself, with the app's window or as nobody used it, is not
  // in the address either, so showing the page again connects to nothing.
  const abandoned = route !== null && open === "none" && left === null;
  useLayoutEffect(() => {
    if (abandoned) {
      navigate("chat", String(sessionId), "replace");
    }
  }, [abandoned, sessionId]);

  // A new connection for another device, log, screen, or attempt.
  const viewerKey = [
    engine.deviceId,
    log,
    source,
    target?.nodeId,
    target?.botId,
    viewing?.attempt,
  ].join(":");

  // The choices close with any change of the view they were opened in.
  const pickerKey = `${viewerKey}:${expanded ? "large" : "small"}`;
  const picking =
    pickingIn === pickerKey && shown !== null && shownBot !== undefined;
  if (pickingIn !== null && !picking) {
    setPickingIn(null);
  }
  const closePicker = (restoreFocus = true) => {
    if (restoreFocus) {
      titleButton.current?.focus({ preventScroll: true });
    }
    setPickingIn(null);
  };
  /** What the Screen button does. */
  const press = () => {
    if (viewing !== null) {
      togglePin();
    } else if (choosing) {
      close();
    } else {
      focus.current = "wanted";
      // A bot already at work on a screen makes that the one offered.
      const used = inUse();
      choose(used === null ? null : sourceOf(used));
    }
  };
  const shortcuts = useShortcuts();
  useWorkspaceShortcut("screen", away ? null : press);

  // Ahead of the viewer, which may send Escape to the page, and of the window,
  // which it minimizes: a layout effect here runs before the viewer's effects,
  // so this listener is the first on `window`.
  const onEscape = useEffectEvent((event: KeyboardEvent) => {
    if (
      picking &&
      event.key === "Escape" &&
      !event.shiftKey &&
      !event.isComposing &&
      event.target instanceof Node &&
      box.current?.contains(event.target) === true
    ) {
      event.preventDefault();
      event.stopImmediatePropagation();
      closePicker();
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
  useLayoutEffect(() => {
    if (!picking) {
      return;
    }
    const listener = (event: PointerEvent) => {
      if (
        event.target instanceof Node &&
        box.current?.contains(event.target) !== true
      ) {
        setPickingIn(null);
      }
    };
    document.addEventListener("pointerdown", listener, true);
    return () => {
      document.removeEventListener("pointerdown", listener, true);
    };
  }, [picking]);

  // The focus follows what the user does: to "Preview" on standby, else to
  // the picture, and back to the button once closed. What took it along as it
  // went away gives it to the same. A window that opens by itself takes none.
  useEffect(() => {
    if (focus.current === "elsewhere") {
      return;
    }
    const lost =
      document.activeElement === null ||
      document.activeElement === document.body;
    if (lost || focus.current === "wanted") {
      const next =
        open === "none"
          ? trigger.current
          : (preview.current ?? picture.current ?? box.current);
      next?.focus({ preventScroll: true });
    }
    focus.current =
      box.current?.contains(document.activeElement) === true
        ? "inside"
        : "elsewhere";
  }, [open, viewerKey, inactive]);

  // Each end of a turn that used it starts the time over, also when the turn
  // came and went within one render. Time that ran while the user was in
  // another chat counts.
  useEffect(() => {
    if (!closing) {
      closingSince.current = null;
      return;
    }
    const now = Date.now();
    const since = closesFrom ?? now;
    closingSince.current = since;
    const timer = window.setTimeout(
      () => {
        setHeld((current) => ({ ...current, viewing: null }));
      },
      since + LINGER_MS - now,
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [closing, endedAt, closesFrom]);

  // Always what is open now, so that nothing is left to do on the way out. It
  // comes after the effect above, whose time it takes.
  useEffect(() => {
    if (left !== null || away) {
      return;
    }
    const { viewing } = state;
    views?.keep(
      sessionId,
      viewing === null || viewing.target.botId === null
        ? null
        : {
            state: { ...state, viewing },
            closingSince: closingSince.current,
            width: previewWidth,
            place: previewPlace,
          },
    );
  }, [
    views,
    sessionId,
    left,
    away,
    state,
    closing,
    endedAt,
    closesFrom,
    previewWidth,
    previewPlace,
  ]);

  /** The bot whose browser is asked for is in this chat, or none is. */
  const present =
    target === null || target.botId === null || shownBot !== undefined;
  const places = target === null ? [] : placesOf(target.botId);
  // A live browser has its choices behind its title instead. Null where there
  // is no other place, or the window would keep room for them.
  const placeChoices =
    target === null ||
    !present ||
    (shown !== null && source === "browser") ||
    places.every((place) => place === target.nodeId) ? null : (
      <PlaceChoices
        target={target}
        places={places}
        placeName={placeName}
        floating={!expanded}
        onChoose={(next) => {
          if (source === "browser") {
            setPreferred(next.nodeId);
          }
          onChoose(next);
        }}
      />
    );
  const title =
    shown === null
      ? ""
      : shownBot === undefined
        ? placeName(shown.nodeId)
        : `${botName(shownBot.id)} · ${placeName(shown.nodeId)}`;
  const viewer: ViewerProps = {
    title,
    deviceKey: engine.key,
    expanded,
    onRetry: reconnect,
  };
  /** Why the view open shows nothing now. */
  const waiting = ({ nodeId, botId }: Target): string => {
    if (!present) {
      return `${botNames.get(botId ?? 0) ?? "The bot of this link"} is not in this chat.`;
    }
    if (!online && nodeId !== null && !nodeNames.has(nodeId)) {
      return unavailable(engine, online, source, bots);
    }
    if (botId === null) {
      return `Waiting for ${placeName(nodeId)} to share its screen again.`;
    }
    if (denied({ nodeId, botId })) {
      return `${placeName(nodeId)} is not open to ${botName(botId)}. Choose its bots in Settings, under Nodes.`;
    }
    return `Waiting for ${botName(botId)}'s ${
      nodeId === null ? "default browser" : `browser on ${placeName(nodeId)}`
    } to come back.`;
  };
  let content: ReactNode;
  if (inactive) {
    content = (
      <InactiveBrowser title={title} onRetry={reconnect} button={preview} />
    );
  } else if (shown !== null && shownBot !== undefined) {
    content = (
      <BrowserViewer
        key={viewerKey}
        nodeId={shown.nodeId}
        {...viewer}
        bot={shownBot}
        onIdle={() => {
          updateViewing(() => ({ inactive: true }));
        }}
        onUse={() => {
          views?.use(log, shown);
        }}
      />
    );
  } else if (shown !== null && shown.nodeId !== null) {
    content = (
      <ScreenViewer
        key={viewerKey}
        nodeId={shown.nodeId}
        {...viewer}
        box={box}
      />
    );
  } else if (viewing !== null) {
    content = <Notice source={source}>{waiting(viewing.target)}</Notice>;
  } else if (target !== null) {
    content = (
      <Standby>
        {/* Above the surface that moves the window, unlike the text. */}
        <Button
          ref={preview}
          onKeyDown={(event) => {
            // The Enter that opened the window, still held down.
            if (event.repeat) {
              event.preventDefault();
            }
          }}
          onClick={() => {
            if (source === "browser") {
              setPreferred(target.nodeId);
            }
            focus.current = "wanted";
            update({
              choosing: false,
              viewing: { ...opened(target, target), left: carried },
            });
            locate(target);
          }}
          className="
            relative z-sticky bg-monitor-foreground text-monitor
            hover:bg-monitor-foreground/88
            focus-visible:outline-monitor-foreground
            active:bg-monitor-foreground/80
            pointer-coarse:px-3
          "
        >
          <Eye aria-hidden="true" className="size-4" />
          Preview
        </Button>
        <p className="flex max-w-full text-xs text-monitor-foreground">
          {shownBot === undefined ? null : (
            <>
              <span className="truncate">{botName(shownBot.id)}</span>
              <span className="shrink-0 whitespace-pre">
                {target.nodeId === null ? "'s default browser" : " on "}
              </span>
            </>
          )}
          {target.nodeId === null ? null : (
            <span className="truncate">{placeName(target.nodeId)}</span>
          )}
          <span className="sr-only">, view only</span>
        </p>
      </Standby>
    );
  } else if (online && source === "computer" && engine.nodes.length === 0) {
    content = (
      <Notice source={source}>
        <span className="block text-sm font-medium">No nodes yet</span> Add one
        in Settings, under Nodes.
      </Notice>
    );
  } else {
    content = (
      <Notice source={source}>
        {unavailable(engine, online, source, bots)}
      </Notice>
    );
  }
  /** The bots to choose from at `nodeId`: all but those without a browser. */
  const botOptions = (nodeId: Place) =>
    bots
      .filter(
        ({ id }) => !denied({ nodeId, botId: id }) || placesOf(id).length > 0,
      )
      .map(({ id }) => ({ id, title: botName(id) }));
  const browserChoices =
    picking && shown.botId !== null ? (
      <BrowserChoices id={pickerId}>
        <Choices
          label="Bot"
          selected={shown.botId}
          options={botOptions(shown.nodeId)}
          floating={false}
          whole
          dropdown
          onChoose={(botId) => {
            closePicker();
            chooseBot(shown.nodeId, botId);
          }}
        />
        <Choices
          label="Browser to view"
          selected={shown.nodeId}
          options={placesOf(shown.botId).map((id) => ({
            id,
            title: placeName(id),
          }))}
          floating={false}
          whole
          dropdown
          onChoose={(nodeId) => {
            closePicker();
            onChoose({ nodeId, botId: shown.botId });
          }}
        />
      </BrowserChoices>
    ) : null;
  // Over the status rather than around it: inside a button, its live region
  // would not be announced.
  const picker = (status: ReactNode, chooser: ReactNode) => (
    <>
      {status}
      {/* Drawn in from its blank edges, so that "Live" stays whole beside it
          in the smallest window. */}
      <ChevronDown
        aria-hidden="true"
        className={cn(
          `
            -mr-2 -ml-1 size-4 shrink-0 transition-transform duration-150
            ease-standard
          `,
          picking && "rotate-180",
        )}
      />
      <div className="absolute inset-x-0 -inset-y-2 grid">
        <Button
          ref={titleButton}
          variant="ghost"
          aria-label={`Change browser: ${title}`}
          title={title}
          aria-expanded={picking}
          aria-controls={picking ? pickerId : undefined}
          onClick={() => {
            if (picking) {
              closePicker();
            } else {
              setPickingIn(pickerKey);
            }
          }}
          className="
            pointer-events-auto self-center rounded-full
            hover:bg-foreground/8
            active:bg-foreground/12
          "
        />
      </div>
      {picking ? chooser : null}
    </>
  );
  // On standby, and where a link named a bot this chat does not have.
  const botChoices =
    (viewing === null || !present) &&
    target !== null &&
    target.botId !== null &&
    botOptions(target.nodeId).some(({ id }) => id !== target.botId) ? (
      <Choices
        label="Bot"
        selected={target.botId}
        options={botOptions(target.nodeId)}
        floating
        onChoose={(id) => {
          chooseBot(target.nodeId, id);
        }}
      />
    ) : null;

  return (
    <div
      className="flex shrink-0"
      onKeyDown={(event) => {
        // Escape that cancels a resize in the window is used up.
        if (choosing && event.key === "Escape" && !event.defaultPrevented) {
          event.preventDefault();
          event.stopPropagation();
          close();
        }
      }}
    >
      <Button
        ref={trigger}
        variant="ghost"
        size="icon"
        aria-label="Screen"
        title="Screen"
        aria-pressed={pinned}
        aria-expanded={open !== "none"}
        aria-controls={open === "none" ? undefined : frameId}
        aria-keyshortcuts={shortcuts.aria("screen")}
        onClick={press}
        className="
          screen-trigger
          max-lg:-mr-2
          lg:bg-input
          lg:hover:bg-secondary
        "
      >
        <Monitor
          aria-hidden="true"
          className="
            size-5
            lg:size-4
          "
        />
      </Button>
      {open === "none" ? null : (
        <div
          className="contents"
          onFocus={() => {
            focus.current = "inside";
          }}
          onBlur={() => {
            focus.current = "elsewhere";
          }}
        >
          <ViewerFrame
            id={frameId}
            box={box}
            picture={picture}
            trigger={trigger}
            live={
              open === "viewer"
                ? {
                    pinned,
                    onPin: togglePin,
                    expanded,
                    onExpand: (next) => {
                      updateViewing(() => ({
                        expanded: next,
                        closingSince: null,
                      }));
                    },
                  }
                : null
            }
            onStop={
              viewing === null
                ? null
                : () => {
                    stop(viewing);
                  }
            }
            onClose={close}
            previewWidth={previewWidth}
            onPreviewWidth={setPreviewWidth}
            previewPlace={previewPlace}
            onPreviewPlace={setPreviewPlace}
            controls={
              <SourceSwitch
                source={source}
                floating={!expanded}
                onSwitch={onSwitch}
              />
            }
            {...(shown !== null && shownBot !== undefined ? { picker } : {})}
            targets={
              shown !== null && shownBot !== undefined
                ? browserChoices
                : placeChoices
            }
            choices={
              shown !== null && shownBot !== undefined ? null : botChoices
            }
          >
            {content}
          </ViewerFrame>
        </div>
      )}
    </div>
  );
}

/**
 * What the bots of the open chat work on, over that chat: the header's
 * "Screen" button and one floating window. The button opens it on standby,
 * where "Preview" connects to a node's own screen ("Computer") or a bot's
 * browser ("Browser"), and "Stop preview" leads back there. It also opens by
 * itself, live, when a bot of this chat, or a guest that answers in it,
 * starts to act on either in front of the user. The button pins what is live; unpinned, it follows the bots' work
 * and closes after it. One switch under the picture chooses between the two
 * sources, also while one is live, and pins that choice. Every state belongs
 * to one chat: opening another closes the window and forgets what was chosen.
 * Only a live browser is remembered, in `views`: back in its chat it opens
 * again as it was, view-only, unless it would have closed by itself meanwhile.
 *
 * A bot's browser is the default one, a service of the engine's own, or one
 * on a paired node that offers it; where there are several, they are chosen
 * between under the switch on standby, and once live, like the bot, by
 * pressing the view's title. A node is offered only for the bots that may use
 * it, which says nothing of its own screen. A view of one never moves to
 * another because its own went away, and the switch opens a node's browser
 * only if the user chose it or a bot is at work in it; else it leads to
 * standby. Nodes are managed in Settings.
 *
 * The address names the view while the user keeps it pinned, so a link, a
 * reload, Back, and Forward show the same one, small or in the size open, and
 * always view-only. A view that follows the bots is never in it.
 *
 * A view of a browser that nobody used for a while ends. Small, it closes,
 * also when pinned, and opens again by itself with the bot's next action;
 * large, it says so and offers to connect again.
 *
 * Closing the window of the macOS or Windows app hides it and ends any view,
 * also one that is pinned, large, or under control; none opens before the
 * window shows again.
 */
export function ScreenPanel(props: ScreenPanelProps) {
  const session = String(props.sessionId);
  const page = useRouteParam("chat");
  const away = page !== null && page !== session;
  // Back before the slide ended, the chat is entered like any other time.
  const [last, setLast] = useState({ away, entered: 0 });
  if (last.away !== away) {
    setLast({ away, entered: last.entered + (away ? 0 : 1) });
  }
  return (
    <ChatScreen
      key={`${session}:${String(last.entered)}`}
      {...props}
      away={away}
    />
  );
}
