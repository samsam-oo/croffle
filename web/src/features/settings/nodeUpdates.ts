/**
 * Updates of the nodes that run as a background service (ADR 0420): what the
 * engine tells of each node, and asking for an update, which happens only on
 * a press and is never sent again by itself.
 */
import { useEffect, useState, useSyncExternalStore } from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { PlainKey } from "../../i18n";
import { watch } from "../connection/changes";
import {
  RequestError,
  flag,
  invalid,
  record,
  request,
  text,
  type Json,
} from "../connection/http";

/** How often an update that runs is asked about, in milliseconds. */
const POLL_MS = 3000;

const RUNNING = ["downloading", "verifying", "restarting"] as const;
const STATES = ["idle", "busy", "done", "failed", ...RUNNING] as const;
type State = (typeof STATES)[number];

/** What the engine tells of a node; texts are empty while unknown. */
export interface NodeUpdateStatus {
  readonly version: string;
  /** Whether the newest release can be installed from here now. */
  readonly available: boolean;
  readonly latest: string;
  readonly state: State;
  /** Why the node did not do what was last asked of it. */
  readonly error: string;
  readonly busy: boolean;
  /** Whether it runs as a service, and as one that can replace itself. */
  readonly daemon: boolean;
  readonly canUpdate: boolean;
  /** Whether the node itself told this, on the connection it has now. */
  readonly current: boolean;
  /** What updates it in a terminal of its computer. */
  readonly command: string;
}

/** What is known of a node, and what was asked of it from here. */
export interface NodeUpdate {
  readonly status: NodeUpdateStatus;
  /** An update ran since the page opened, so that its end is news. */
  readonly followed: boolean;
  /** Asked for, and not answered yet. */
  readonly sending: boolean;
  /** The node turned out to be at work, so updating needs a yes to that. */
  readonly refused: boolean;
  readonly problem: PlainKey | null;
}

/** What to show of it; null while there is nothing to do or to tell. */
export type UpdateStep =
  | {
      readonly kind: "available";
      readonly version: string;
      readonly latest: string;
      readonly busy: boolean;
      readonly refused: boolean;
    }
  | { readonly kind: "running" }
  | { readonly kind: "done"; readonly version: string }
  | {
      readonly kind: "failed";
      /** What it still runs; null while that is not known. */
      readonly version: string | null;
      readonly busy: boolean;
      readonly refused: boolean;
      /** Whether it can be tried again now. */
      readonly again: boolean;
    }
  | {
      readonly kind: "manual";
      readonly latest: string;
      readonly daemon: boolean;
      readonly command: string;
    };

function isState(value: string): value is State {
  return (STATES as readonly string[]).includes(value);
}

function isRunning({ state }: NodeUpdateStatus): boolean {
  return (RUNNING as readonly string[]).includes(state);
}

function statusOf(reply: Json): NodeUpdateStatus {
  const fields = record(reply);
  const state = text(fields["state"]);
  if (!isState(state)) throw invalid();
  const online = flag(fields["online"]);
  const supported = flag(fields["supported"]);
  return {
    version: text(fields["version"]),
    available: flag(fields["available"]),
    latest: text(fields["latest_version"]),
    state,
    error: text(fields["error"]),
    busy: flag(fields["busy"]),
    daemon: flag(fields["daemon"]),
    canUpdate: flag(fields["can_update"]),
    current: online && supported,
    command: text(fields["manual_command"]),
  };
}

async function ask(
  key: string,
  nodeId: number,
  method: RpcMethod,
  body?: { readonly version: string; readonly force: boolean },
): Promise<NodeUpdateStatus> {
  return statusOf(
    await request(method, key, body, undefined, undefined, undefined, {
      target: BigInt(nodeId),
    }),
  );
}

/** Whether `version` comes after `other`, both as "1.0.6". */
function isNewer(version: string, other: string): boolean {
  const parts = (from: string) => from.split(".").map(Number);
  const [next, now] = [parts(version), parts(other)];
  if (next.length !== 3 || now.length !== 3) return false;
  const at = next.findIndex((part, index) => part !== now[index]);
  return at !== -1 && (next[at] ?? 0) > (now[at] ?? 0);
}

/** `app`: whether a desktop app runs the node, which then updates with it. */
export function updateStep(
  { status, followed, sending, refused }: NodeUpdate,
  app: boolean,
): UpdateStep | null {
  const { version, latest, state, busy, available, current } = status;
  if (sending || isRunning(status)) return { kind: "running" };
  if (state === "failed") {
    return {
      kind: "failed",
      version: current && version !== "" ? version : null,
      busy,
      refused,
      again: available,
    };
  }
  if (available) return { kind: "available", version, latest, busy, refused };
  if (state === "done" && followed) return { kind: "done", version };
  if (!app && current && !status.canUpdate && isNewer(latest, version)) {
    const { daemon, command } = status;
    return { kind: "manual", latest, daemon, command };
  }
  return null;
}

/** One page's view of the nodes `follow` names. */
class NodeUpdates {
  readonly #key: string;
  readonly #listeners = new Set<() => void>();
  /** Counts what was asked of each node: an older answer changes nothing. */
  readonly #turns = new Map<number, number>();
  /** The nodes being read, and whether one more read has to follow. */
  readonly #reading = new Map<number, { again: boolean; after: boolean }>();
  #entries: ReadonlyMap<number, NodeUpdate> = new Map();
  #nodes: readonly number[] = [];
  #timer: number | undefined;

  constructor(key: string) {
    this.#key = key;
  }

  readonly subscribe = (listener: () => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly getSnapshot = () => this.#entries;

  /** Keeps what is known of `nodes` current until the returned call. */
  follow(nodes: readonly number[]): () => void {
    this.#nodes = nodes;
    this.#readAll();
    const stop = watch(this.#key, [RpcMethod.NODE_UPDATE_STATUS], () => {
      this.#readAll();
    });
    return () => {
      stop();
      this.#nodes = [];
      window.clearTimeout(this.#timer);
      this.#timer = undefined;
    };
  }

  /** Asks for the newest version; with `force`, also over running work. */
  readonly start = (nodeId: number, force: boolean) => {
    const entry = this.#entries.get(nodeId);
    if (entry === undefined || entry.sending) return;
    const turn = this.#turn(nodeId);
    const asked = { ...entry, refused: false, problem: null };
    this.#put(nodeId, { ...asked, sending: true });
    ask(this.#key, nodeId, RpcMethod.NODE_UPDATE_START, {
      version: entry.status.latest,
      force,
    }).then(
      (status) => {
        if (this.#turns.get(nodeId) === turn) this.#answer(nodeId, status);
      },
      (error: unknown) => {
        if (this.#turns.get(nodeId) !== turn) return;
        const refused = error instanceof RequestError && error.status === 403;
        this.#put(nodeId, {
          ...asked,
          sending: false,
          problem: refused ? "nodes.update.forbidden" : "nodes.update.notSent",
        });
        // It may have started all the same, or have become busy meanwhile.
        this.#read(nodeId, !force);
      },
    );
  };

  #turn(nodeId: number): number {
    const turn = (this.#turns.get(nodeId) ?? 0) + 1;
    this.#turns.set(nodeId, turn);
    return turn;
  }

  #readAll() {
    for (const nodeId of this.#nodes) {
      // The answer to what was asked comes first.
      if (this.#entries.get(nodeId)?.sending !== true) this.#read(nodeId);
    }
  }

  /** `after` a start without force that was not taken. */
  #read(nodeId: number, after = false) {
    // One at a time: a slow answer must not take every call of the page.
    const held = this.#reading.get(nodeId);
    if (held !== undefined) {
      held.again = true;
      held.after ||= after;
      return;
    }
    const reading = { again: false, after: false };
    this.#reading.set(nodeId, reading);
    const turn = this.#turn(nodeId);
    const done = (show: () => void) => {
      this.#reading.delete(nodeId);
      const sending = this.#entries.get(nodeId)?.sending === true;
      if (reading.again && !sending && this.#nodes.includes(nodeId)) {
        this.#read(nodeId, reading.after);
      } else if (this.#turns.get(nodeId) === turn) {
        show();
      }
    };
    ask(this.#key, nodeId, RpcMethod.NODE_UPDATE_STATUS).then(
      (status) => {
        done(() => {
          this.#answer(nodeId, status, after);
        });
      },
      () => {
        // Not theirs to update, or out of reach: what is known stays.
        done(() => {
          this.#poll();
        });
      },
    );
  }

  #answer(nodeId: number, status: NodeUpdateStatus, after = false) {
    const before = this.#entries.get(nodeId);
    const running = isRunning(status);
    const followed = running || before?.followed === true;
    // The node itself says so when the engine could not know yet.
    const busy =
      status.busy &&
      (after ||
        before?.refused === true ||
        (followed && status.state === "busy" && status.error !== ""));
    this.#put(nodeId, {
      status,
      followed,
      sending: false,
      refused: busy && !running,
      problem: running || busy ? null : (before?.problem ?? null),
    });
    this.#poll();
  }

  #poll() {
    window.clearTimeout(this.#timer);
    this.#timer = undefined;
    const running = this.#nodes.some((nodeId) => {
      const entry = this.#entries.get(nodeId);
      return entry !== undefined && isRunning(entry.status);
    });
    if (running) {
      this.#timer = window.setTimeout(() => {
        this.#readAll();
      }, POLL_MS);
    }
  }

  #put(nodeId: number, entry: NodeUpdate) {
    this.#entries = new Map(this.#entries).set(nodeId, entry);
    for (const listener of this.#listeners) listener();
  }
}

/** The updates of `nodes`, asked about while the engine is `online`. */
export function useNodeUpdates(
  key: string,
  nodes: readonly { readonly id: number; readonly online: boolean }[],
  online: boolean,
): {
  readonly updates: ReadonlyMap<number, NodeUpdate>;
  readonly start: (nodeId: number, force: boolean) => void;
} {
  const [held, setHeld] = useState(() => ({
    key,
    store: new NodeUpdates(key),
  }));
  if (held.key !== key) setHeld({ key, store: new NodeUpdates(key) });
  const { store } = held;
  const updates = useSyncExternalStore(store.subscribe, store.getSnapshot);
  // Also when a node comes or goes, whose status then is another one.
  const followed = JSON.stringify(nodes.map((node) => [node.id, node.online]));
  useEffect(() => {
    if (!online) return;
    const listed = JSON.parse(followed) as readonly [number, boolean][];
    return store.follow(listed.map(([id]) => id));
  }, [store, followed, online]);
  return { updates, start: store.start };
}
