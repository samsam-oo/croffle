/**
 * The live browser views the user left together with their chats, so that each
 * opens again on the way back (ADR 0324). In the memory of the page only.
 *
 * Opening a view counts as use of its browser and would start one that closed
 * for want of it, so one is opened again only while it is known to be in use:
 * by what this page did there, and by the bots' actions in the engine's log.
 */
import { useEffect, useRef, useState } from "react";

import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import type { ChatEvent, Engine } from "../connection";
import {
  advance,
  finished,
  IDLE,
  sameTarget,
  screenUse,
  type ScreenState,
  sourceOf,
  type Surroundings,
  type Target,
  type Viewing,
} from "./lifecycle";
import type { Place } from "./useCorner";

/** How long a screen stays after the turns that used it ended, in ms. */
export const LINGER_MS = 30_000;
/** Time without use after which the engine ends a view (`INACTIVE_AFTER`). */
const INACTIVE_MS = 10 * 60_000;

/** A view as it was when the user left its chat. */
export interface LeftView {
  readonly state: ScreenState & { readonly viewing: Viewing };
  /** When the time to close by itself began; null while it had not. */
  readonly closingSince: number | null;
  /** The small window's width and place the user chose; null for the first. */
  readonly width: number | null;
  readonly place: Place | null;
}

/** All times are of this device's clock, in ms. */
export class LeftViews {
  readonly #views = new Map<bigint, LeftView>();
  /** When this page last used each browser: opened a view, or acted in it. */
  readonly #used = new Map<string, number>();
  /** How far this clock is ahead of the engine's at most, for one log. */
  #clock: { readonly log: number; readonly ahead: number } | null = null;

  /** The view left in the chat `sessionId`, if it is of the same `log`. */
  get(sessionId: bigint, log: number): LeftView | null {
    const left = this.#views.get(sessionId);
    return left?.state.log === log ? left : null;
  }

  /** Keeps `view` for the chat `sessionId`, or with null none. */
  keep(sessionId: bigint, view: LeftView | null): void {
    if (view === null) {
      this.#views.delete(sessionId);
    } else {
      this.#views.set(sessionId, view);
    }
  }

  clear(): void {
    this.#views.clear();
  }

  /** Notes that this page used the browser `target` just now. */
  use(log: number, target: Target): void {
    this.#used.set(browserKey(log, target), Date.now());
  }

  /** Compares the clocks by an event of `log` that arrived just now. */
  heard(log: number, { createdAtMs }: ChatEvent): void {
    if (createdAtMs > 0n) {
      const ahead = Date.now() - Number(createdAtMs);
      if (this.#clock?.log !== log || ahead < this.#clock.ahead) {
        this.#clock = { log, ahead };
      }
    }
  }

  /**
   * The state to go on with in the chat that was left with `left`, or null when
   * its view closed: by itself, or because it cannot be shown any more. With
   * `pinned` it is kept as by the pin, also when it was not pinned.
   */
  resume(
    { state, closingSince }: LeftView,
    around: Omit<Surroundings, "attention">,
    pinned: boolean,
  ): ScreenState | null {
    const { events, log, viewable } = around;
    if (state.log !== log) {
      return null;
    }
    // What happened meanwhile moves the view as if the user had watched.
    const next = advance(
      {
        ...IDLE,
        ...state,
        source: IDLE.source,
        chosen: IDLE.chosen,
        online: true,
        pinned: state.pinned || pinned,
      },
      { ...around, attention: "active" },
    );
    // The log keeps the start of an open turn. Without it, the turn's end was
    // dropped from a long log.
    const open = next.turns.filter(({ turn }) =>
      events.some(({ cursor }) => cursor === turn),
    );
    const current: ScreenState = {
      ...next,
      turns: open,
      uses: next.uses.filter((use) =>
        open.some(({ turn }) => turn === use.turn),
      ),
    };
    const { viewing } = current;
    if (viewing === null || viewing.inactive || !viewable(viewing.target)) {
      return null;
    }
    const now = Date.now();
    if (
      sourceOf(viewing.target) === "browser" &&
      now >= this.#lastUse(events, log, viewing.target) + INACTIVE_MS
    ) {
      return null;
    }
    if (!finished(current)) {
      return current;
    }
    const since =
      viewing.endedAt > state.cursor
        ? this.#timeOf(
            events.findLast(({ cursor }) => cursor === viewing.endedAt),
            log,
          )
        : (closingSince ?? -Infinity);
    return now < since + LINGER_MS
      ? { ...current, viewing: { ...viewing, closingSince: since } }
      : null;
  }

  /** When the browser `target` was last used, as far as this page can tell. */
  #lastUse(events: readonly ChatEvent[], log: number, target: Target): number {
    return Math.max(
      this.#used.get(browserKey(log, target)) ?? -Infinity,
      this.#timeOf(
        events.findLast((event) => {
          const use = screenUse(event);
          return use !== null && sameTarget(use.target, target);
        }),
        log,
      ),
    );
  }

  /** When `event` happened, no earlier than it did only by its way here. */
  #timeOf(event: ChatEvent | undefined, log: number): number {
    return event === undefined ||
      event.createdAtMs === 0n ||
      this.#clock?.log !== log
      ? -Infinity
      : Math.min(Date.now(), Number(event.createdAtMs) + this.#clock.ahead);
  }
}

function browserKey(log: number, { nodeId, botId }: Target): string {
  return [log, botId, nodeId].join(":");
}

/**
 * The views left in the chats of `engine`, for the workspace, which stays
 * while the chats come and go.
 */
export function useLeftViews({
  status,
  log = 0,
  events,
}: Pick<Engine, "status" | "log" | "events">): LeftViews {
  const [views] = useState(() => new LeftViews());
  const seen = useRef({ online: false, log, cursor: 0n });
  const online = status === "online";
  useEffect(() => {
    const newest = events.at(-1);
    const before = seen.current;
    seen.current = { online, log, cursor: newest?.cursor ?? 0n };
    // The backlog of a reconnect tells nothing about the clocks.
    if (
      newest !== undefined &&
      online &&
      before.online &&
      before.log === log &&
      newest.cursor > before.cursor
    ) {
      views.heard(log, newest);
    }
  }, [views, events, log, online]);
  // Closing the app's window ends every view, whatever the user kept open.
  useEffect(
    () =>
      subscribeWindowHidden(() => {
        if (isWindowHidden()) {
          views.clear();
        }
      }),
    [views],
  );
  return views;
}
