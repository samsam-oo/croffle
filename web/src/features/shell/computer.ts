/**
 * The node on this computer, which the macOS and Windows apps run: what they
 * tell this page about it, and what it asks them to do. The app itself
 * confirms with the user whatever shares something, and refuses what no
 * longer fits its last answer, so nothing here grants access.
 */

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

import { useNodeState } from "../../desktop";
import type { NodeInfo } from "../connection";
import type { Access } from "../settings/mcp";

/** What the app tells about the node, for this page's server. */
export interface Computer {
  readonly origin: string;
  /** See `NODE_STATES`. */
  readonly state: string;
  /** Whether the home folder, where the node works, can be used now. */
  readonly home_available: boolean;
  /** Whether it was set up with another folder and has to be allowed anew. */
  readonly needs_review: boolean;
  /** Older apps can only change access by starting the node. */
  readonly can_apply?: boolean;
  /** Every bot of the server. */
  readonly bots: readonly { readonly id: number; readonly name: string }[];
  /** The bots that may use the node; before any setup, a suggestion. */
  readonly bot_ids: Access;
  /** What this computer allows; before any setup, a suggestion. */
  readonly scopes: number;
  /** What the server allows. */
  readonly granted_scopes: number;
  /** What works of that, null while it is not known. */
  readonly effective_scopes: number | null;
  readonly node_id: number | null;
  /** Why the state is `error`. */
  readonly problem: string | null;
}

/** The permissions and bots selected in the form. */
export interface Choices {
  readonly scopes: number;
  readonly access: Access;
}

/** The states in which the node's program is starting or running. */
const RUNNING = ["connecting", "ready", "busy", "waiting", "denied"];
/** The states without a node that was set up. */
const FRESH = ["off", "removed", "orphan"];
/** Failures to ask that say nothing about what is already shown. */
const PASSING = ["unavailable", "limited"];
/** The user's own no, in the app's question or with Stop. */
const QUIET = ["cancelled", "stopped"];

export function isRunning(state: string | undefined): boolean {
  return state !== undefined && RUNNING.includes(state);
}

function isFresh(state: string): boolean {
  return FRESH.includes(state);
}

/** The same failure can be reported by a start and by the next snapshot. */
export const HOME_PROBLEM =
  "Your home folder cannot be used right now. Check that you can open it.";

function describe(code: string): string {
  switch (code) {
    case "unpaired":
      return "Pair this app with your server first. Then you can set up the node here.";
    case "unavailable":
      return "No answer from the server. Check the connection and try again.";
    case "invalid":
      return "The server or its bots changed. Check your choices and try again.";
    case "folder":
      return HOME_PROBLEM;
    case "unsupported":
      return "Your server or this app may need an update.";
    case "forbidden":
      return "The access or the pairing may have changed. Check what is shown now, then try again.";
    case "limited":
      return "Too many tries. Wait a minute, then try again.";
    case "store":
      return "The app could not save or open the node's key on this computer. Try again.";
    case "removed":
      return "The server no longer accepts this node. Set it up again.";
    case "orphan":
      return "An earlier setup stopped halfway.";
    default:
      return "Something went wrong. Try again.";
  }
}

/** The app rejects with a code, never with details. */
function codeOf(error: unknown): string {
  return typeof error === "string" ? error : "";
}

interface View {
  readonly computer: Computer | null;
  /** The code of the last failure to ask the app, until it answers. */
  readonly failure: string | null;
  /** Whether the form is open for a node that has other things to show. */
  readonly editing: boolean;
  /** What was changed in the form, null while it shows what is allowed. */
  readonly choices: Choices | null;
}

const EMPTY: View = {
  computer: null,
  failure: null,
  editing: false,
  choices: null,
};

/** All includes future bots. Otherwise the order of selection doesn't matter. */
function sameBots(a: Access, b: Access): boolean {
  if (a === b) return true;
  if (a === null || b === null) return false;
  if (a.length === b.length && a.every((id, at) => id === b[at])) return true;
  return a.every((id) => b.includes(id)) && b.every((id) => a.includes(id));
}

/**
 * Whether choices made for `before` no longer hold: the node is gone, so
 * setting up a new one is a new decision, or its access changed elsewhere.
 * A setup that stopped halfway keeps them.
 */
function outdated(before: Computer, now: Computer): boolean {
  if (before.origin !== now.origin) return true;
  if (!isFresh(now.state)) {
    return (
      before.node_id !== now.node_id ||
      before.scopes !== now.scopes ||
      before.granted_scopes !== now.granted_scopes ||
      !sameBots(before.bot_ids, now.bot_ids)
    );
  }
  return (
    !isFresh(before.state) ||
    (now.state === "removed" && before.state !== "removed")
  );
}

function answered(view: View, computer: Computer): View {
  return view.computer !== null && outdated(view.computer, computer)
    ? { ...EMPTY, computer }
    : { ...view, computer, failure: null };
}

function failed(view: View, failure: string): View {
  return PASSING.includes(failure)
    ? { ...view, failure }
    : { ...EMPTY, failure };
}

/** Only setup and older apps couple a change of access to a start. */
type Change = "setup" | "none" | "bots" | "server" | "local";

function changeOf(computer: Computer, saved: Choices, draft: Choices): Change {
  if (
    computer.can_apply !== true ||
    computer.needs_review ||
    isFresh(computer.state)
  ) {
    return "setup";
  }
  // Keeping the intersection leaves both masks alone, even if they differ.
  if (draft.scopes !== saved.scopes) {
    return draft.scopes === computer.scopes ? "server" : "local";
  }
  return sameBots(saved.access, draft.access) ? "none" : "bots";
}

/** An action other than Stop, which works beside each of them. */
type Action = "allow" | "apply" | "start" | "cancel" | "retry";

export interface ComputerControl {
  /** The state of now, undefined while it is not known. */
  readonly state: string | undefined;
  /** Null before the first answer, and when the app cannot tell. */
  readonly computer: Computer | null;
  /** Undefined until either Devices or the app identifies this node. */
  readonly nodeId: number | null | undefined;
  readonly needsApproval: boolean;
  /** What the form shows, without bots that are gone. */
  readonly choices: Choices | null;
  readonly change: Change;
  readonly editing: boolean;
  readonly pending: Action | null;
  readonly stopping: boolean;
  /** What went wrong with the last action. */
  readonly problem: string | null;
  /** Why the app cannot tell about the node now. */
  readonly failure: string | null;
  /** Asks the app again; undefined where that cannot help. */
  readonly retry: (() => void) | undefined;
  readonly choose: (choices: Choices) => void;
  /** Opens or closes the access form, discarding unsaved choices. */
  readonly edit: (editing: boolean) => void;
  readonly submit: () => void;
  readonly start: () => void;
  readonly cancel: () => void;
  readonly stop: () => void;
}

/**
 * While Nodes is open, ask the app again on a state change or a change
 * to the linked node's server grant. A local action already asks on exit.
 */
export function useComputer(
  nodes: readonly NodeInfo[] | undefined,
  linkedId: number | undefined,
): ComputerControl {
  const live = useNodeState();
  const [view, setView] = useState(EMPTY);
  const { computer, failure, editing } = view;
  const state = live ?? computer?.state;
  // Devices may arrive first. A snapshot that says there's no node
  // supersedes even a cached link.
  const nodeId =
    state === "unsupported"
      ? null
      : computer === null
        ? linkedId
        : computer.node_id;
  const linked =
    typeof nodeId === "number"
      ? nodes?.find(({ id }) => id === nodeId)
      : undefined;
  const needsApproval =
    state === "waiting" ||
    linked?.scopes === 0 ||
    computer?.granted_scopes === 0;
  const [pending, setPending] = useState<Action | null>(null);
  const [stopping, setStopping] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** Whether the app is at an action, which asks again once it is done. */
  const acting = useRef(false);
  /** Counts the calls of `refresh`. */
  const wanted = useRef(0);
  const loading = useRef<Promise<void> | null>(null);

  /** One request at a time; done with an answer from after this call. */
  const refresh = useCallback((): Promise<void> => {
    const load = async () => {
      let served: number;
      do {
        served = wanted.current;
        try {
          const snapshot = await invoke<Computer>("computer_info");
          if (served === wanted.current) {
            setView((before) => answered(before, snapshot));
          }
        } catch (error) {
          if (served === wanted.current) {
            const code = codeOf(error);
            setView((before) => failed(before, code));
          }
        }
      } while (served !== wanted.current);
      loading.current = null;
    };
    wanted.current += 1;
    loading.current ??= load();
    return loading.current;
  }, []);

  // The end of a task changes nothing else.
  const phase = live === "busy" ? "ready" : live;
  // New snapshots may describe the same grant with a different array.
  const bots = linked?.bot_ids?.join(",");
  const observed = useRef({ phase, linkedId, nodeId });
  useEffect(() => {
    const before = observed.current;
    observed.current = { phase, linkedId, nodeId };
    // Learning (or losing) an identity from computer_info is not a new
    // server event. Don't ask again just because that answer arrived.
    if (
      before.nodeId !== nodeId &&
      before.phase === phase &&
      before.linkedId === linkedId
    )
      return;
    if (phase !== "unsupported" && !acting.current) void refresh();
  }, [
    phase,
    linkedId,
    nodeId,
    linked?.id,
    linked?.scopes,
    linked?.effective,
    bots,
    refresh,
  ]);

  const act = async (action: Action, work: () => Promise<unknown>) => {
    if (pending !== null || acting.current) return;
    acting.current = true;
    setPending(action);
    setProblem(null);
    let code: string | null = null;
    try {
      await work();
    } catch (error) {
      code = codeOf(error);
    }
    acting.current = false;
    await refresh();
    if ((code === null && action !== "retry") || code === "forbidden") {
      // A retry only refreshes the snapshot. Keep an unfinished form
      // unless the answer itself invalidated it.
      setView((before) => ({ ...before, editing: false, choices: null }));
    }
    if (code !== null && !QUIET.includes(code)) setProblem(describe(code));
    setPending(null);
  };

  const stop = async () => {
    if (stopping) return;
    setStopping(true);
    setProblem(null);
    try {
      await invoke("computer_stop");
    } catch (error) {
      setProblem(
        // It stopped, but the app could not store that it is to stay off.
        codeOf(error) === "store"
          ? "Node stopped, but it may start again when you reopen Croffle."
          : "The node did not stop. Quit Croffle to stop it.",
      );
    }
    setStopping(false);
    if (!acting.current) void refresh();
  };

  let choices: Choices | null = null;
  let change: Change = "none";
  if (computer !== null) {
    const { scopes, granted_scopes: granted, bots, bot_ids } = computer;
    const available = (access: Access): Access => {
      if (access === null) return null;
      return access.filter((id) => bots.some((bot) => bot.id === id));
    };
    const saved = {
      // A withdrawal may reach the page before the app's next answer.
      scopes: isFresh(computer.state)
        ? scopes
        : needsApproval
          ? 0
          : scopes & granted,
      access: available(bot_ids),
    };
    choices =
      view.choices === null
        ? saved
        : {
            scopes: view.choices.scopes,
            access: available(view.choices.access),
          };
    change = changeOf(computer, saved, choices);
  }
  return {
    state,
    computer,
    nodeId,
    needsApproval,
    choices,
    change,
    editing,
    pending,
    stopping,
    problem,
    failure: failure === null ? null : describe(failure),
    retry:
      failure === "unpaired"
        ? undefined
        : () => {
            void act("retry", () => Promise.resolve());
          },
    choose: (next) => {
      setProblem(null);
      setView((before) => ({ ...before, choices: next }));
    },
    edit: (next) => {
      setProblem(null);
      setView((before) => ({ ...before, editing: next, choices: null }));
    },
    submit: () => {
      if (choices === null || change === "none") return;
      const setup = { scopes: choices.scopes, bot_ids: choices.access };
      if (change === "setup") {
        void act("allow", () => invoke("computer_start", { setup }));
      } else {
        void act("apply", () => invoke("computer_apply", { setup }));
      }
    },
    start: () => {
      void act("start", () => invoke("computer_start", { setup: null }));
    },
    cancel: () => {
      void act("cancel", () => invoke("computer_cancel"));
    },
    stop: () => {
      void stop();
    },
  };
}
