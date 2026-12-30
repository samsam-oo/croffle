/**
 * Changing the server in the apps that let their user choose it, which mark
 * the page before any script runs (native/). Everywhere else, browsers and
 * older apps included, nothing here has an effect.
 */

import { invoke } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef, useState } from "react";

import { t } from "./i18n";

/** Whether the app around this page can change its server. */
export function canChangeServer(): boolean {
  return document.documentElement.dataset["croffleServer"] === "true";
}

/**
 * Whether the app's server setup also takes the pairing link, so that this
 * page has no form for it. Older apps that can change their server do not.
 */
export function setupTakesPairingLink(): boolean {
  return document.documentElement.dataset["crofflePairingAddress"] === "true";
}

/** How long the app may take to replace this page once asked to. */
const LEAVE_MS = 10_000;

/**
 * Tells the app once that the page came up, also when it still has to pair.
 * Without that the app takes the page for one that failed to load and shows
 * its server setup, so a refusal needs no answer here.
 */
export function useServerReady(): void {
  const told = useRef(false);
  // Before any effect of the page asks for the setup, which ends its session.
  useLayoutEffect(() => {
    if (told.current || !canChangeServer()) return;
    told.current = true;
    invoke("server_ready").catch(() => undefined);
  }, []);
}

/**
 * The app's server setup, which takes the place of this page: only what the
 * user enters there chooses a server.
 */
export function useServerSetup(): {
  /** Asks the app for it. This page passes it nothing. */
  readonly open: () => void;
  /**
   * Asks for it to enter a pairing link for this server: none was given, or
   * the engine refused it. Counts as failed if this page is still here later.
   */
  readonly enterLink: (pairing: "required" | "failed") => void;
  /** Why it did not open, until it is asked for again. */
  readonly problem: string | null;
} {
  const [state, setState] = useState<"opening" | "failed" | null>(null);
  return {
    problem: state === "failed" ? t("app.serverSetupFailed") : null,
    open: () => {
      if (state === "opening") return;
      setState("opening");
      invoke("show_server_setup").then(
        () => {
          setState(null);
        },
        () => {
          setState("failed");
        },
      );
    },
    enterLink: (pairing) => {
      if (state === "opening") return;
      setState("opening");
      const fail = () => {
        setState("failed");
      };
      const late = window.setTimeout(fail, LEAVE_MS);
      invoke("show_server_setup", { pairing }).catch(() => {
        window.clearTimeout(late);
        fail();
      });
    },
  };
}
