/**
 * What the Screen permission of the node still needs from macOS, which only
 * the Mac app can tell. Checking never prompts; everything else follows a
 * press, and the app asks the user itself before macOS does.
 */

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

import type { PlainKey } from "../../i18n";
import { inMacApp } from "../../nativeNotifications";
import { isWindowHidden, subscribeWindowHidden } from "../../desktop";

const DRIVER_STATES = [
  "missing",
  "invalid",
  "outdated",
  "custom",
  "available",
  "needs_permissions",
  "granted",
  "ready",
  "included",
  "damaged",
  "unknown",
] as const;

/**
 * `available` is a verified app that does not run now, as after a restart of
 * the Mac, so its own access is not known. Nothing is wrong with it.
 * `granted` confirms both permissions but, unlike `ready`, not capture.
 * `included` is the one inside croffle, which uses croffle's own access;
 * `damaged` is that one when it fails its check.
 */
export type DriverState = (typeof DRIVER_STATES)[number];

/** Those that a new download from Cua resolves. */
const UNUSABLE: readonly DriverState[] = ["missing", "invalid", "outdated"];
const USABLE: readonly DriverState[] = [
  "available",
  "needs_permissions",
  "granted",
  "ready",
];

export interface ScreenStatus {
  /** Whether croffle has Screen Recording, for the live view and bots. */
  readonly recording: boolean;
  /** Whether croffle has Accessibility, for taking over and bots. */
  readonly accessibility: boolean;
  /** Cua Driver, which bots use. Unless `included`, its access is its own. */
  readonly driver: DriverState;
}

/** What the app answers; a newer one may know more states of the driver. */
interface Answer {
  readonly recording: boolean;
  readonly accessibility: boolean;
  readonly driver: string;
}

/** What a press asks the app to open. */
export type SetupAction = "recording" | "accessibility" | "driver" | "install";

/**
 * How this page can help: through the app, only with instructions in a Mac
 * app from before that, or not at all.
 */
export type SetupSupport = "app" | "manual" | null;

function supported(): SetupSupport {
  if (document.documentElement.dataset["croffleScreenSetup"] === "true") {
    return "app";
  }
  return inMacApp() ? "manual" : null;
}

async function ask(action: "status" | SetupAction): Promise<ScreenStatus> {
  const { recording, accessibility, driver } = await invoke<Answer>(
    "computer_screen_setup",
    { action },
  );
  return {
    recording,
    accessibility,
    driver: DRIVER_STATES.find((state) => state === driver) ?? "unknown",
  };
}

/** Whether the driver inside croffle still lacks some of croffle's access. */
export function lacksAccess({
  recording,
  accessibility,
  driver,
}: ScreenStatus): boolean {
  return driver === "included" && !(recording && accessibility);
}

/** The parts that need the user, as the rows of the setup call them. */
export function unsettled(status: ScreenStatus): PlainKey[] {
  const { recording, accessibility, driver } = status;
  // A driver of the user's own is theirs to check.
  const needsDriver =
    UNUSABLE.includes(driver) ||
    driver === "needs_permissions" ||
    driver === "damaged" ||
    driver === "unknown" ||
    lacksAccess(status);
  return [
    ...(recording ? [] : ["shell.screen.liveView" as const]),
    ...(accessibility ? [] : ["shell.screen.takeOver" as const]),
    ...(needsDriver ? ["shell.screen.computerUse" as const] : []),
  ];
}

interface View {
  /** Null until the app answered, and when it could not. */
  readonly status: ScreenStatus | null;
  /** Whether the last check failed. */
  readonly failed: boolean;
  readonly pending: SetupAction | null;
  /** Completed requests still awaiting confirmation from macOS or Cua. */
  readonly opened: readonly SetupAction[];
  /** The last press, if the app could not do it. */
  readonly refused: SetupAction | null;
  /** Whether the running node started before Cua Driver could be used. */
  readonly restart: boolean;
}

const EMPTY: View = {
  status: null,
  failed: false,
  pending: null,
  opened: [],
  refused: null,
  restart: false,
};

function answered(
  view: View,
  status: ScreenStatus,
  action?: SetupAction,
): View {
  const before = view.status?.driver;
  const needed = (step: SetupAction) => {
    if (step === "install") return UNUSABLE.includes(status.driver);
    if (step === "driver") {
      return (
        status.driver === "available" || status.driver === "needs_permissions"
      );
    }
    return !status[step];
  };
  // A later revocation is a new request, not a wait for the old one.
  let opened = view.opened;
  if (opened.some((step) => !needed(step))) opened = opened.filter(needed);
  if (
    action !== undefined &&
    action !== "install" &&
    needed(action) &&
    !opened.includes(action)
  ) {
    opened = [...opened, action];
  }
  return {
    ...view,
    status,
    failed: false,
    opened,
    refused:
      view.refused !== null && needed(view.refused) ? view.refused : null,
    restart:
      view.restart ||
      (before !== undefined &&
        UNUSABLE.includes(before) &&
        USABLE.includes(status.driver)),
  };
}

export interface ScreenSetupControl extends View {
  readonly support: SetupSupport;
  readonly check: () => void;
  readonly act: (action: SetupAction) => void;
}

/**
 * Follows it while `wanted`: asked once, and again whenever the user comes
 * back to the window, such as from System Settings. `started` tells whether
 * the node is past its start, when it looks for Cua Driver.
 */
export function useMacScreen(
  wanted: boolean,
  started: boolean,
): ScreenSetupControl {
  const support = supported();
  const [view, setView] = useState(EMPTY);
  if (view.restart && !started) setView({ ...view, restart: false });
  /** One request at a time, in order, so no older answer replaces a newer. */
  const queue = useRef(Promise.resolve());
  /** Whether a check waits in the queue, which then serves later calls too. */
  const waiting = useRef(false);

  const check = useCallback(() => {
    if (waiting.current) return;
    waiting.current = true;
    queue.current = queue.current.then(async () => {
      waiting.current = false;
      try {
        const status = await ask("status");
        setView((before) => answered(before, status));
      } catch {
        // What was known may no longer hold.
        setView((before) => ({ ...before, status: null, failed: true }));
      }
    });
  }, []);

  const following = wanted && support === "app";
  useEffect(() => {
    if (!following) return undefined;
    const onReturn = () => {
      if (document.visibilityState === "visible" && !isWindowHidden()) check();
    };
    check();
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);
    const unsubscribe = subscribeWindowHidden(onReturn);
    return () => {
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
      unsubscribe();
    };
  }, [following, check]);

  const act = (action: SetupAction) => {
    if (view.pending !== null) return;
    setView((before) => ({ ...before, pending: action, refused: null }));
    queue.current = queue.current.then(async () => {
      try {
        const status = await ask(action);
        setView((before) => ({
          ...answered(before, status, action),
          pending: null,
        }));
      } catch (error) {
        setView((before) => ({
          ...before,
          pending: null,
          // The user's own no is not a failure.
          refused: error === "cancelled" ? null : action,
        }));
      }
    });
  };

  return { ...view, support, check, act };
}
