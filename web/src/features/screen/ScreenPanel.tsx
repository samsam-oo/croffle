import { Check, GlobeOff, Monitor, MonitorOff } from "lucide-react";
import {
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type { Bot, Engine } from "../connection";
import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import { particle, type PlainKey, t } from "../../i18n";
import { Button, cn, useShortcuts, useWorkspaceShortcut } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { BrowserViewer } from "../browser/BrowserViewer";
import { InactiveBrowser } from "../browser/InactiveBrowser";
import { useLocalAction } from "../chat/manageLocal";
import { botLabels, displayLabels } from "../labels";
import { chatTitle } from "../roster/explorer";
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
  workerOn,
} from "./lifecycle";
import { ViewerNotice } from "./Monitor";
import { nodeLabel } from "./nodeLabel";
import { useRaise } from "./raise";
import { BROWSER, openTo, SCREEN } from "./scopes";
import { ScreenViewer } from "./ScreenViewer";
import { useWorkFrame } from "../work/WorkPanel";
import type { Place as Rest } from "./useCorner";
import {
  ViewerContent,
  ViewerFrame,
  type ViewerProps,
  type ViewerStatus,
} from "./ViewerFrame";

/** Where a source can be shown: a node by its ID, or the default browser. */
type Place = Target["nodeId"];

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

/** What the window says while it holds no connection. */
function Idle({
  title,
  status,
  children,
}: {
  readonly title: string;
  readonly status: ViewerStatus;
  readonly children: ReactNode;
}) {
  return (
    <ViewerContent
      title={title}
      status={status}
      interactive={false}
      onExit={() => undefined}
    >
      {children}
    </ViewerContent>
  );
}

/** A window that only explains why nothing is shown. */
function Notice({
  source,
  status,
  title,
  children,
}: {
  readonly source: Source;
  readonly status: ViewerStatus;
  readonly title: string;
  readonly children?: ReactNode;
}) {
  const Icon = source === "computer" ? MonitorOff : GlobeOff;
  return (
    <Idle title="" status={status}>
      <ViewerNotice
        icon={
          <Icon aria-hidden="true" className="size-5 text-muted-foreground" />
        }
        title={<span role="status">{title}</span>}
      >
        {children}
      </ViewerNotice>
    </Idle>
  );
}

/** Why `source` has nothing to show for `bots`, and what to do about it. */
function unavailable(
  engine: Engine,
  online: boolean,
  source: Source,
  bots: readonly Bot[],
): PlainKey {
  if (!online) {
    return engine.status === "connecting"
      ? "screen.no.connecting"
      : source === "computer"
        ? "screen.no.screenWhileOffline"
        : "screen.no.browserWhileOffline";
  }
  const scope = source === "computer" ? SCREEN : BROWSER;
  const allowed = engine.nodes.filter((node) => (node.scopes & scope) !== 0);
  if (source === "computer") {
    if (allowed.length === 0) {
      return "screen.no.screenAllowed";
    }
    return allowed.some((node) => node.online)
      ? "screen.no.screenOffered"
      : "screen.no.screenOnline";
  }
  if (allowed.length === 0) {
    return "screen.no.browserService";
  }
  const open = allowed.filter((node) =>
    bots.some(({ id }) => openTo(node, id)),
  );
  if (open.length === 0) {
    return "screen.no.browserHere";
  }
  return open.some((node) => node.online)
    ? "screen.no.browserOffered"
    : "screen.no.browserOnline";
}

/** One choice among several in the menu, as a labeled list of toggle rows. */
function Choices<Id extends number | null>({
  label,
  selected,
  options,
  onChoose,
}: {
  readonly label: string;
  readonly selected: Id;
  readonly options: readonly {
    readonly id: Id;
    readonly title: string;
  }[];
  readonly onChoose: (id: Id) => void;
}) {
  return (
    <div role="group" aria-label={label} className="flex min-w-0 flex-col">
      <span
        aria-hidden="true"
        className="px-2 py-1 text-xs font-medium text-muted-foreground"
      >
        {label}
      </span>
      {options.map(({ id, title }) => (
        <Button
          key={String(id)}
          variant="ghost"
          size="sm"
          aria-pressed={id === selected}
          onClick={() => {
            onChoose(id);
          }}
          className="
            w-full justify-start gap-2 rounded-lg px-2 text-left text-foreground
            aria-pressed:bg-transparent aria-pressed:text-foreground
            aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
            aria-pressed:active:bg-secondary
          "
        >
          <Check
            aria-hidden="true"
            className={cn(
              "size-4 shrink-0",
              id === selected ? "opacity-100" : "opacity-0",
            )}
          />
          <span className="wrap-anywhere whitespace-normal">{title}</span>
        </Button>
      ))}
    </div>
  );
}

/** The computers there are to show, listed over a phone's picture. */
function ComputerCards({
  selected,
  options,
  onChoose,
}: {
  readonly selected: Place;
  readonly options: readonly { readonly id: Place; readonly title: string }[];
  readonly onChoose: (id: Place) => void;
}) {
  return (
    <div
      role="group"
      aria-label={t("screen.computersToView")}
      className="flex flex-col gap-2"
    >
      {options.map(({ id, title }) => (
        <Button
          key={String(id)}
          variant="ghost"
          aria-pressed={id === selected}
          onClick={() => {
            onChoose(id);
          }}
          className="
            w-full justify-start gap-3 rounded-xl bg-surface-raised py-3
            text-left text-foreground
            aria-pressed:bg-surface-raised aria-pressed:text-foreground
            aria-pressed:ring-2 aria-pressed:ring-foreground
            aria-pressed:hover:bg-muted aria-pressed:hover:text-foreground
          "
        >
          <Monitor
            aria-hidden="true"
            className="size-5 shrink-0 text-muted-foreground"
          />
          <span className="wrap-anywhere whitespace-normal">{title}</span>
        </Button>
      ))}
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
  const trigger = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const picture = useRef<HTMLButtonElement>(null);
  /** What connects: "Open", or "Reconnect" to an inactive browser. */
  const preview = useRef<HTMLButtonElement>(null);
  /** Changes the size of the live window, as its own button does. */
  const resize = useRef<((large: boolean) => void) | null>(null);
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
  const nodeNames = displayLabels(engine.nodes, nodeLabel);
  const botNames = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const placeName = (place: Place) =>
    place === null
      ? t("screen.defaultBrowser")
      : (nodeNames.get(place) ?? t("screen.theNode"));
  const botName = (id: number) => botNames.get(id) ?? t("screen.theBot");
  /** What the chat with the ID `chat` is called in the chat list. */
  const titleOf = (chat: string): string | null => {
    const room = engine.tree?.chats.find(({ id }) => String(id) === chat);
    return room === undefined ? null : chatTitle(room, botNames);
  };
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
  const work = useWorkFrame(sessionId, () => {
    // What is under it comes back as large as the window is.
    setHeld((current) =>
      current.viewing === null
        ? current
        : {
            ...current,
            viewing: { ...current.viewing, expanded: true, closingSince: null },
          },
    );
  });
  /** Something of the work is in front of whatever the window shows. */
  const covered = !away && work !== null && work.content !== null;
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
    work?.onLeave();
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
    if (viewing === null && !choosing && !covered) {
      throw new Error(t("screen.act.notOpen"));
    }
    leave();
  });
  useLocalAction("reconnect_screen", () => {
    if (viewing === null) {
      throw new Error(t("screen.act.notOpen"));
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

  /** Brings the open view forward: large, connected, and kept open. */
  const bringForward = (current: Viewing) => {
    if (current.inactive) {
      reconnect();
    }
    if (!pinned) {
      togglePin();
    }
    if (!current.expanded) {
      resize.current?.(true);
    }
  };
  useRaise((session, asked) => {
    if (
      session === sessionId &&
      shown !== null &&
      viewing !== null &&
      sameTarget(asked, shown)
    ) {
      bringForward(viewing);
    }
  });
  /** What the Screen button does: each press shows in the window. */
  const press = () => {
    if (covered) {
      // Back to the screen under it, or to the chat alone.
      focus.current = "wanted";
      work.onLeave();
    } else if (viewing !== null) {
      if (shown === null && !inactive) {
        // What it waits for cannot be shown, but another may be.
        choose(null, [...viewing.left, ...turnsOn(state, viewing.target)]);
      } else if (expanded && !inactive) {
        resize.current?.(false);
      } else {
        bringForward(viewing);
      }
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

  // The focus follows what the user does: to "Open" on standby, else to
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
  const nameOf = ({ nodeId, botId }: Target) =>
    botId === null
      ? placeName(nodeId)
      : `${botName(botId)} · ${placeName(nodeId)}`;
  const title = shown === null ? "" : nameOf(shown);
  /** The bot at work on what is shown or offered, also one of another chat. */
  const workerId = target === null ? null : workerOn(state, target);
  const worker = engine.bots.find(({ id }) => id === workerId) ?? null;
  const viewer: ViewerProps = {
    title,
    deviceKey: engine.key,
    // Under the work nobody controls it.
    expanded: expanded && !covered,
    onRetry: reconnect,
    worker,
  };
  /** Why the view open shows nothing now. */
  const waiting = ({ nodeId, botId }: Target): string => {
    if (!present) {
      const name = botNames.get(botId ?? 0);
      return name === undefined
        ? t("screen.botGone")
        : t("screen.botNotHere", { name });
    }
    if (!online && nodeId !== null && !nodeNames.has(nodeId)) {
      return t(unavailable(engine, online, source, bots));
    }
    const place = placeName(nodeId);
    if (botId === null) {
      return t("screen.waiting.screen", { place });
    }
    const name = botName(botId);
    if (denied({ nodeId, botId })) {
      return t("screen.notOpenTo", { place, name });
    }
    return nodeId === null
      ? t("screen.waiting.defaultBrowser", { name })
      : t("screen.waiting.browser", { name, place });
  };
  /** Connects to what standby offers. */
  const start = (offered: Target, large: boolean) => {
    if (source === "browser") {
      setPreferred(offered.nodeId);
    }
    focus.current = "wanted";
    update({
      choosing: false,
      viewing: { ...opened(offered, offered), left: carried, expanded: large },
    });
    locate(offered);
  };
  /** What standby says of what it offers. */
  const offering = ({ nodeId, botId }: Target): string => {
    if (worker !== null) {
      const who = particle(worker.name, "이", "가");
      return botId === null
        ? t("screen.usingComputer", { who, name: placeName(nodeId) })
        : t("screen.using", { who });
    }
    return botId === null
      ? t("screen.computerReady", { name: placeName(nodeId) })
      : t("screen.notUsing", { who: particle(botName(botId), "이", "가") });
  };
  const resting: ViewerStatus =
    worker === null
      ? { label: t("screen.resting"), tone: "idle" }
      : {
          label: t("screen.working", {
            who: particle(worker.name, "이", "가"),
          }),
          tone: "working",
        };
  let content: ReactNode;
  if (inactive) {
    content = (
      <InactiveBrowser
        title={title}
        bot={shownBot ?? null}
        onRetry={reconnect}
        button={preview}
      />
    );
  } else if (shown !== null && shownBot !== undefined) {
    content = (
      <BrowserViewer
        key={viewerKey}
        nodeId={shown.nodeId}
        {...viewer}
        bot={shownBot}
        chat={String(sessionId)}
        chatTitle={titleOf}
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
    content = (
      <Notice
        source={source}
        status={{ label: t("screen.waitingLabel"), tone: "pending" }}
        title={waiting(viewing.target)}
      />
    );
  } else if (target !== null) {
    content = (
      <Idle title={nameOf(target)} status={resting}>
        <ViewerNotice
          icon={
            shownBot === undefined ? (
              <Monitor
                aria-hidden="true"
                className="size-6 text-muted-foreground"
              />
            ) : (
              <BotAvatar name={shownBot.name} botId={shownBot.id} />
            )
          }
          title={<span className="screen-offer">{offering(target)}</span>}
          action={
            <Button
              ref={preview}
              variant="outline"
              size="sm"
              className="rounded-full bg-background px-4 text-sm"
              onKeyDown={(event) => {
                // The Enter that opened the window, still held down.
                if (event.repeat) {
                  event.preventDefault();
                }
              }}
              onClick={() => {
                start(target, false);
              }}
            >
              {t("screen.open")}
            </Button>
          }
        >
          {/* A browser other than the default one is named before it is
              connected to. */}
          {target.botId !== null && target.nodeId !== null ? (
            <p className="max-w-full truncate text-muted-foreground">
              {t("screen.onPlace", { place: placeName(target.nodeId) })}
            </p>
          ) : null}
        </ViewerNotice>
      </Idle>
    );
  } else if (online && source === "computer" && engine.nodes.length === 0) {
    content = (
      <Notice source={source} status={resting} title={t("screen.no.nodes")}>
        <p className="max-w-full text-muted-foreground">
          {t("screen.addNode")}
        </p>
      </Notice>
    );
  } else {
    content = (
      <Notice
        source={source}
        status={resting}
        title={t(unavailable(engine, online, source, bots))}
      />
    );
  }

  /** The bots to choose from at `nodeId`: all but those without a browser. */
  const botOptions = (nodeId: Place) =>
    bots
      .filter(
        ({ id }) => !denied({ nodeId, botId: id }) || placesOf(id).length > 0,
      )
      .map(({ id }) => ({ id, title: botName(id) }));
  const placeOptions = places.map((id) => ({ id, title: placeName(id) }));
  const choosePlace = (nodeId: Place) => {
    if (target !== null) {
      if (source === "browser") {
        setPreferred(nodeId);
      }
      onChoose({ nodeId, botId: target.botId });
    }
  };
  // Once one is shown they also name it where there is no other, else they
  // are there only to choose: another place, or another bot than the one of a
  // link that this chat does not have.
  const named = shown !== null && shown.botId !== null;
  const offersBots =
    target !== null &&
    target.botId !== null &&
    (named ||
      ((viewing === null || !present) &&
        botOptions(target.nodeId).some(({ id }) => id !== target.botId)));
  const offersPlaces =
    target !== null &&
    present &&
    (named || places.some((place) => place !== target.nodeId));
  const choices =
    offersBots || offersPlaces
      ? (closeMenu: () => void) => (
          <>
            {offersBots ? (
              <Choices
                label={t("screen.bot")}
                selected={target.botId}
                options={botOptions(target.nodeId)}
                onChoose={(botId) => {
                  closeMenu();
                  chooseBot(target.nodeId, botId);
                }}
              />
            ) : null}
            {offersPlaces ? (
              <Choices
                label={t(
                  target.botId === null
                    ? "screen.computersToView"
                    : "screen.browsersToView",
                )}
                selected={target.nodeId}
                options={placeOptions}
                onChoose={(nodeId) => {
                  closeMenu();
                  choosePlace(nodeId);
                }}
              />
            ) : null}
          </>
        )
      : null;
  const available: readonly Source[] = [
    ...(source === "browser" || offer("browser") !== null
      ? (["browser"] as const)
      : []),
    ...(source === "computer" || offer("computer") !== null
      ? (["computer"] as const)
      : []),
  ];

  const shows = open !== "none" || covered;

  return (
    <div
      className="flex shrink-0"
      onKeyDown={(event) => {
        // Escape that cancels a resize in the window is used up.
        if (
          choosing &&
          !covered &&
          event.key === "Escape" &&
          !event.defaultPrevented
        ) {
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
        aria-label={t("screen.label")}
        title={t("screen.label")}
        aria-pressed={pinned}
        aria-expanded={shows}
        aria-controls={shows ? frameId : undefined}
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
      {shows ? (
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
            resize={resize}
            title={target === null ? "" : nameOf(target)}
            face={shownBot ?? worker}
            viewKey={viewerKey}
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
            onOpenLarge={
              viewing === null && target !== null
                ? () => {
                    start(target, true);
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
            source={source}
            // With nothing but the work there is no screen to switch to.
            sources={open === "none" ? NO_SOURCES : available}
            onSwitch={onSwitch}
            choices={choices}
            computers={{
              count: source === "computer" ? places.length : 0,
              cards: (closeOverview) => (
                <ComputerCards
                  selected={target?.nodeId ?? null}
                  options={placeOptions}
                  onChoose={(nodeId) => {
                    closeOverview();
                    choosePlace(nodeId);
                  }}
                />
              ),
            }}
            work={work}
          >
            {open === "none" ? null : content}
          </ViewerFrame>
        </div>
      ) : null}
    </div>
  );
}

const NO_SOURCES: readonly Source[] = [];

/**
 * What the bots of the open chat work on, over or beside that chat: the
 * header's "Screen" button and one window. The button opens it on standby,
 * where "Open" connects to a node's own screen ("Computer") or a bot's browser
 * ("Browser"), and "Stop preview" leads back there. It also opens by itself,
 * live, when a bot of this chat, or a guest that answers in it, starts to act
 * on either in front of the user. While one is live, the button makes it large
 * and pins it, and makes a large one small again; while one is waited for, it
 * leads to standby. Unpinned in the menu, a view follows the bots' work and
 * closes after it. The window switches between the two sources, also while one
 * is live, and pins that choice. Every state belongs to one chat: opening
 * another closes the window and forgets what was chosen. Only a live browser is
 * remembered, in `views`: back in its chat it opens again as it was, view-only,
 * unless it would have closed by itself meanwhile.
 *
 * A bot's browser is the default one, a service of the engine's own, or one
 * on a paired node that offers it; where there are several, they are chosen
 * between, like the bot, in the menu behind the window's status. A node is
 * offered only for the bots that may use it, which says nothing of its own
 * screen. A view of one never moves to another because its own went away, and
 * the switch opens a node's browser only if the user chose it or a bot is at
 * work in it; else it leads to standby. Nodes are managed in Settings.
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
