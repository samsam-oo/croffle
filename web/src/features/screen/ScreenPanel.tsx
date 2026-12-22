import { Eye, GlobeOff, Monitor, MonitorOff, X } from "lucide-react";
import {
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import type { Bot, Engine, NodeInfo } from "../connection";
import { Button, Checkbox, cn } from "../../ui";
import { BrowserViewer } from "../browser/BrowserViewer";
import { botLabels, displayLabels } from "../labels";
import {
  advance,
  type Attention,
  finished,
  IDLE,
  opened,
  type ScreenState,
  type Source,
  sourceOf,
  type Target,
  turnsOn,
  type Viewing,
} from "./lifecycle";
import { Standby } from "./Monitor";
import { nodeLabel } from "./nodeLabel";
import { BROWSER, SCREEN } from "./scopes";
import { ScreenViewer } from "./ScreenViewer";
import type { StepShots } from "./shots";
import type { ViewerProps } from "./ViewerFrame";

/** How long a screen stays after the turns that used it ended, in ms. */
const LINGER_MS = 30_000;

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
  return () => {
    document.removeEventListener("visibilitychange", onChange);
    window.removeEventListener("focus", onChange);
    window.removeEventListener("blur", onChange);
  };
}

/** Read on every render, so a dialog needs no event of its own. */
function readAttention(): Attention {
  if (document.visibilityState !== "visible") {
    return "hidden";
  }
  return document.hasFocus() &&
    document.querySelector('[data-slot="dialog-overlay"]') === null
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
    <Standby className="shadow-md">
      <Icon aria-hidden="true" className="size-5" />
      <p role="status" className="max-w-full text-xs text-monitor-foreground">
        {children}
      </p>
    </Standby>
  );
}

/** Why `source` has nothing to show, and what to do about it. */
function unavailable(engine: Engine, online: boolean, source: Source): string {
  if (!online) {
    return engine.status === "connecting"
      ? "Connecting to the engine."
      : `No ${source === "computer" ? "screen" : "browser"} while the engine is offline.`;
  }
  const scope = source === "computer" ? SCREEN : BROWSER;
  const allowed = engine.nodes.filter((node) => (node.scopes & scope) !== 0);
  if (source === "computer") {
    if (allowed.length === 0) {
      return "No screen to show. No paired node is allowed Screen. Allow it in Settings, under Nodes.";
    }
    return allowed.some((node) => node.online)
      ? "No screen to show. The node allowed to use Screen does not offer one."
      : "No screen to show. No node allowed to use Screen is online.";
  }
  if (allowed.length === 0) {
    return engine.nodes.length === 0
      ? "No browser yet. Pair a browser node, then allow Browser for it in Settings, under Nodes."
      : "No browser yet. No paired node is allowed Browser. Pair a browser node, then allow Browser for it in Settings, under Nodes.";
  }
  return allowed.some((node) => node.online)
    ? "The node allowed to use Browser does not offer one. Start it as a browser node."
    : "The browser node is offline. Start it to open its browser.";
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
  return (
    <div
      role="group"
      aria-label="Screen source"
      className={cn(
        "flex shrink-0 gap-1 self-center rounded-lg p-1",
        floating ? "bg-surface-raised shadow-md" : "bg-surface-sunken",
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
        >
          {label}
        </Button>
      ))}
    </div>
  );
}

/** Asks for screenshots of the bot's steps in the chat, saying what that risks. */
function StepsChoice({
  checked,
  onChange,
}: {
  readonly checked: boolean;
  readonly onChange: (checked: boolean) => void;
}) {
  const hintId = useId();
  return (
    <div className="flex min-w-0 flex-col items-start">
      <Checkbox
        checked={checked}
        onCheckedChange={onChange}
        label="Step screenshots in chat"
        aria-describedby={hintId}
      />
      <p id={hintId} className="text-xs text-muted-foreground">
        May show private content. Never saved.
      </p>
    </div>
  );
}

/** One choice among several, as a row of toggle buttons over the chat. */
function Choices({
  label,
  selected,
  options,
  onChoose,
}: {
  readonly label: string;
  readonly selected: number | null;
  readonly options: readonly {
    readonly id: number;
    readonly title: string;
  }[];
  readonly onChoose: (id: number) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="
        flex max-h-24 max-w-full shrink-0 flex-wrap gap-1 self-center
        overflow-y-auto rounded-lg bg-surface-raised p-1 shadow-md
      "
    >
      {options.map(({ id, title }) => (
        <Button
          key={id}
          variant="ghost"
          size="sm"
          aria-pressed={id === selected}
          onClick={() => {
            onChoose(id);
          }}
          title={title}
          className="max-w-full min-w-0"
        >
          <span className="truncate">{title}</span>
        </Button>
      ))}
    </div>
  );
}

/** The bots and nodes there are to choose from instead of `target`. */
function TargetChoices({
  target,
  nodes,
  bots,
  nodeName,
  botName,
  onChoose,
}: {
  readonly target: Target;
  /** Nodes that can show the source of `target` now. */
  readonly nodes: readonly NodeInfo[];
  /** The bots of the chat. */
  readonly bots: readonly Bot[];
  readonly nodeName: (id: number) => string;
  readonly botName: (id: number) => string;
  readonly onChoose: (target: Target) => void;
}) {
  const { nodeId, botId } = target;
  return (
    <>
      {botId !== null &&
      nodes.length > 0 &&
      bots.some(({ id }) => id !== botId) ? (
        <Choices
          label="Bot"
          selected={botId}
          options={bots.map(({ id }) => ({ id, title: botName(id) }))}
          onChoose={(id) => {
            onChoose({ nodeId, botId: id });
          }}
        />
      ) : null}
      {nodes.some(({ id }) => id !== nodeId) ? (
        <Choices
          label={botId === null ? "Node to view" : "Browser node"}
          selected={nodeId}
          options={nodes.map(({ id }) => ({ id, title: nodeName(id) }))}
          onChoose={(id) => {
            onChoose({ nodeId: id, botId });
          }}
        />
      ) : null}
    </>
  );
}

/** The screen of one chat; see `ScreenPanel`. */
function ChatScreen({
  engine,
  sessionId,
  bot,
  members,
  shots,
}: {
  readonly engine: Engine;
  readonly sessionId: bigint;
  readonly bot: Bot;
  readonly members: readonly number[];
  readonly shots: StepShots;
}) {
  const popupId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  /** The focus is in what is open, or the user closed it from the button. */
  const refocus = useRef(false);
  const attention = useSyncExternalStore(subscribeAttention, readAttention);
  const [held, setHeld] = useState(IDLE);
  const steps = useSyncExternalStore(shots.subscribe, shots.get);

  const online = engine.status === "online" && engine.key !== "";
  const reachable = online ? engine.nodes.filter((node) => node.online) : [];
  // Being allowed is not enough where the engine tells what a node offers.
  const nodes: Readonly<Record<Source, readonly NodeInfo[]>> = {
    computer: reachable.filter(
      ({ scopes, effective = scopes }) => (effective & SCREEN) !== 0,
    ),
    browser: reachable.filter(
      ({ effective = 0 }) => (effective & BROWSER) !== 0,
    ),
  };
  const bots = [
    bot,
    ...engine.bots.filter(({ id }) => id !== bot.id && members.includes(id)),
  ];
  // Told apart among all of them, so each has the name Settings gives it.
  const nodeNames = useMemo(
    () => displayLabels(engine.nodes, nodeLabel),
    [engine.nodes],
  );
  const botNames = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const nodeName = (id: number) => nodeNames.get(id) ?? "the node";
  const botName = (id: number) => botNames.get(id) ?? "the bot";
  const viewable = (target: Target) =>
    nodes[sourceOf(target)].some(({ id }) => id === target.nodeId) &&
    (target.botId === null || bots.some(({ id }) => id === target.botId));

  const log = engine.log ?? 0;
  const state = advance(held, {
    events: engine.events,
    log,
    sessionId,
    online,
    attention,
    viewable,
    dismissed: (turn) => dismissals.has(`${String(log)}:${String(turn)}`),
  });
  if (state !== held) {
    setHeld(state);
  }
  const { viewing, pinned, choosing, chosen, uses } = state;
  const step =
    steps.on && state.step !== null && state.step.cursor > steps.after
      ? state.step
      : null;

  /** The screen of `source`, or of either, a bot at work used last. */
  const inUse = (source?: Source): Target | null =>
    uses.findLast(
      ({ target }) =>
        (source === undefined || sourceOf(target) === source) &&
        viewable(target),
    )?.target ?? null;
  /** What `source` offers: the last chosen if it still can, else the first. */
  const offer = (source: Source): Target | null => {
    const last = chosen[source];
    const node =
      nodes[source].find(({ id }) => id === last?.nodeId) ?? nodes[source][0];
    if (node === undefined) {
      return null;
    }
    const owner = bots.find(({ id }) => id === last?.botId) ?? bot;
    return { nodeId: node.id, botId: source === "computer" ? null : owner.id };
  };

  const source =
    viewing === null
      ? (state.source ??
        (nodes.computer.length === 0 && nodes.browser.length > 0
          ? "browser"
          : "computer"))
      : sourceOf(viewing.target);
  const target = viewing === null ? offer(source) : viewing.target;
  const targetNode = engine.nodes.find(({ id }) => id === target?.nodeId);
  const shownBot = bots.find(({ id }) => id === target?.botId);
  const shown =
    viewing !== null && viewable(viewing.target) ? targetNode : undefined;
  const expanded = viewing?.expanded ?? false;
  const closing = finished(state);
  const endedAt = viewing?.endedAt;
  // What is open. One viewer that replaces another passes the focus on itself.
  let open: "none" | "idle" | "waiting" | "viewer" = choosing ? "idle" : "none";
  if (viewing !== null) {
    open = shown === undefined ? "waiting" : "viewer";
  }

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
  /** Opens the idle popup, offering what a bot at work uses first. */
  const choose = (first: Source | null) => {
    update({
      viewing: null,
      pinned: true,
      choosing: true,
      source: first,
      chosen: {
        computer: inUse("computer") ?? chosen.computer,
        browser: inUse("browser") ?? chosen.browser,
      },
    });
  };
  const close = () => {
    refocus.current = true;
    update({ pinned: false, choosing: false });
  };
  const togglePin = () => {
    setHeld((current) => ({ ...current, pinned: !current.pinned }));
  };
  const stop = () => {
    if (viewing !== null) {
      for (const turn of [...viewing.left, ...turnsOn(state, viewing.target)]) {
        dismissals.add(`${String(log)}:${String(turn)}`);
      }
    }
    refocus.current = true;
    update({ pinned: false, viewing: null });
  };
  /** Shows `next` in the open view, which stays there until it is unpinned. */
  const show = (next: Target, picked: Target | null) => {
    update({ pinned: true });
    updateViewing(({ target: before, left }) => ({
      target: next,
      picked,
      left: [...left, ...turnsOn(state, before)],
      attempt: 0,
    }));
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
    const to = back ?? inUse(next) ?? offer(next);
    if (to === null) {
      refocus.current = true;
      choose(next);
    } else {
      show(to, picked);
    }
  };
  const onChoose = (next: Target) => {
    if (viewing === null) {
      update({ source, chosen: { ...chosen, [source]: next } });
    } else {
      show(next, next);
    }
  };

  // What closes, or gives way to another, hands its focus to the button; one
  // that opens by itself takes none. An expanded viewer holds its own.
  const previous = useRef(open);
  useEffect(() => {
    if (previous.current === open) {
      return;
    }
    previous.current = open;
    if (refocus.current && !expanded) {
      refocus.current = false;
      trigger.current?.focus();
    }
  }, [open, expanded]);

  // Each end of a turn that used it starts the time over, also when the turn
  // came and went within one render.
  useEffect(() => {
    if (!closing) {
      return;
    }
    const timer = window.setTimeout(() => {
      setHeld((current) => ({ ...current, viewing: null }));
    }, LINGER_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [closing, endedAt]);

  // Screenshots end with the chat, as the view they are of does.
  useEffect(
    () => () => {
      shots.clear();
    },
    [shots],
  );

  const onEnter = () => {
    refocus.current = true;
  };
  const onLeave = () => {
    refocus.current = false;
  };

  const switcher = (
    <SourceSwitch source={source} floating={!expanded} onSwitch={onSwitch} />
  );
  const closeLabel = viewing === null ? "Close screen" : "Stop preview";
  const title =
    shown === undefined
      ? ""
      : shownBot === undefined
        ? nodeName(shown.id)
        : `${botName(shownBot.id)} · ${nodeName(shown.id)}`;
  const viewer: Omit<ViewerProps, "node"> = {
    title,
    deviceKey: engine.key,
    pinned,
    onPin: togglePin,
    expanded,
    onExpand: (next) => {
      updateViewing(() => ({ expanded: next }));
    },
    onStop: stop,
    onRetry: () => {
      updateViewing(({ attempt }) => ({ attempt: attempt + 1 }));
    },
    switcher,
    stepsChoice: (
      <StepsChoice
        checked={steps.on}
        onChange={(on) => {
          if (on) {
            shots.start(state.cursor);
          } else {
            shots.clear();
          }
        }}
      />
    ),
    step,
    onStep: (ended, picture) => {
      shots.settle(ended, title, picture);
    },
  };
  // A new connection for another device, log, screen, or attempt.
  const viewerKey = [
    engine.deviceId,
    log,
    source,
    target?.nodeId,
    target?.botId,
    viewing?.attempt,
  ].join(":");

  return (
    <>
      <div
        className="relative flex shrink-0"
        onKeyDown={(event) => {
          if (choosing && event.key === "Escape") {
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
          aria-controls={
            open === "idle" || open === "waiting" ? popupId : undefined
          }
          onClick={() => {
            if (viewing !== null) {
              togglePin();
            } else if (choosing) {
              close();
            } else {
              // Safari does not focus a pressed button, and Escape needs it.
              trigger.current?.focus();
              // A bot already at work on a screen makes that the one offered.
              const used = inUse();
              choose(used === null ? null : sourceOf(used));
            }
          }}
          className="-mr-2"
        >
          <Monitor aria-hidden="true" className="size-5" />
        </Button>
        {open === "idle" || open === "waiting" ? (
          <div
            onFocus={onEnter}
            onBlur={onLeave}
            id={popupId}
            role="dialog"
            aria-label="Screen"
            // Focusable, so a press on the picture keeps the focus inside.
            tabIndex={-1}
            // Only its parts show and take presses; the chat is between them.
            className="
              pointer-events-none screen-popover z-overlay flex animate-fade-in
              flex-col gap-2 overflow-y-auto overscroll-contain text-foreground
              *:pointer-events-auto
              focus-visible:outline-none
            "
          >
            <div className="relative shrink-0">
              <Button
                variant="ghost"
                size="icon"
                aria-label={closeLabel}
                title={closeLabel}
                onClick={viewing === null ? close : stop}
                className="
                  absolute top-2 right-2 z-sticky bg-monitor-foreground/15
                  text-monitor-foreground
                  hover:bg-monitor-foreground/25 hover:text-monitor-foreground
                  focus-visible:outline-monitor-foreground
                  active:bg-monitor-foreground/30 active:text-monitor-foreground
                "
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
              {viewing !== null ? (
                <Notice source={source}>
                  Waiting for{" "}
                  {viewing.target.botId === null
                    ? null
                    : `${botName(viewing.target.botId)}'s browser on `}
                  {nodeName(viewing.target.nodeId)}{" "}
                  {source === "browser"
                    ? "to come back."
                    : "to share its screen again."}
                </Notice>
              ) : target !== null && targetNode !== undefined ? (
                <Standby className="shadow-md">
                  <Button
                    onClick={() => {
                      update({
                        choosing: false,
                        viewing: opened(target, target),
                      });
                    }}
                    className="
                      bg-monitor-foreground text-monitor
                      hover:bg-monitor-foreground/88
                      focus-visible:outline-monitor-foreground
                    "
                  >
                    <Eye aria-hidden="true" className="size-4" />
                    Preview
                  </Button>
                  <p
                    className="
                      flex max-w-full min-w-0 text-xs text-monitor-foreground
                    "
                  >
                    {shownBot === undefined ? null : (
                      <>
                        <span className="truncate">{botName(shownBot.id)}</span>
                        <span className="shrink-0 whitespace-pre"> on </span>
                      </>
                    )}
                    <span className="truncate">{nodeName(targetNode.id)}</span>
                    <span className="shrink-0">, view only</span>
                  </p>
                </Standby>
              ) : online &&
                source === "computer" &&
                engine.nodes.length === 0 ? (
                <Notice source={source}>
                  <span className="block text-sm font-medium">
                    No nodes yet
                  </span>{" "}
                  Add one in Settings, under Nodes. Its screen shows here.
                </Notice>
              ) : (
                <Notice source={source}>
                  {unavailable(engine, online, source)}
                </Notice>
              )}
            </div>
            {switcher}
            {target === null ? null : (
              <TargetChoices
                target={target}
                nodes={nodes[source]}
                bots={bots}
                nodeName={nodeName}
                botName={botName}
                onChoose={onChoose}
              />
            )}
          </div>
        ) : null}
      </div>
      {shown === undefined ? null : (
        <div className="contents" onFocus={onEnter} onBlur={onLeave}>
          {shownBot === undefined ? (
            <ScreenViewer key={viewerKey} node={shown} {...viewer} />
          ) : (
            <BrowserViewer
              key={viewerKey}
              node={shown}
              {...viewer}
              bot={shownBot}
            />
          )}
        </div>
      )}
    </>
  );
}

/**
 * What the bots of the open chat work on, over that chat: the header's
 * "Screen" button, the popup it opens to preview a node's own screen
 * ("Computer") or a bot's browser on a node ("Browser"), and the floating
 * viewer, which also opens by itself when a bot of this chat starts to act
 * on either in front of the user. The button pins what is open, or the popup
 * when nothing is; unpinned, the viewer follows the bots' work and closes
 * after it. One switch under the picture chooses between the two sources,
 * also while one is live, and pins that choice. Every state belongs to one
 * chat: opening another closes the viewer and forgets what was chosen. Nodes
 * are managed in Settings.
 *
 * Under the picture the user can also ask for screenshots of the bots' steps
 * in the chat. They go to `shots`, which this clears once it goes away.
 */
export function ScreenPanel({
  engine,
  sessionId,
  bot,
  members,
  shots,
}: {
  readonly engine: Engine;
  /** The chat it floats over, whose turns may open it. */
  readonly sessionId: bigint;
  /** The bot that answers for the chat; its browser is offered first. */
  readonly bot: Bot;
  /** IDs of a group chat's bots; empty in a direct chat. */
  readonly members: readonly number[];
  /** The step screenshots of this chat, which the conversation shows. */
  readonly shots: StepShots;
}) {
  return (
    <ChatScreen
      key={String(sessionId)}
      engine={engine}
      sessionId={sessionId}
      bot={bot}
      members={members}
      shots={shots}
    />
  );
}
