/**
 * Notices that the engine serves a newer web client than this page runs. It
 * reads the client once at startup, so a new one can only come with a restart,
 * which drops the page's connection: that is when to look.
 */
import { useEffect, useRef, useState } from "react";

/** Longest wait for the document, which the engine has in memory. */
const CHECK_LIMIT_MS = 15_000;

/** The built files a document starts from; their names hash their content. */
const BUILT =
  'script[src^="/assets/"], link[rel="stylesheet"][href^="/assets/"]';

function builtFiles(page: Document): string[] {
  return Array.from(
    page.querySelectorAll(BUILT),
    (element) =>
      element.getAttribute("src") ?? element.getAttribute("href") ?? "",
  );
}

/**
 * The client the engine serves now, by its files: null when it is the one
 * running here, undefined when that cannot be told.
 */
async function servedClient(
  signal: AbortSignal,
): Promise<string | null | undefined> {
  const running = new Set(builtFiles(document));
  // The Vite dev server has none, and updates the page itself.
  if (running.size === 0) return undefined;
  const response = await fetch("/", {
    headers: { Accept: "text/html" },
    cache: "no-store",
    credentials: "same-origin",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.any([signal, AbortSignal.timeout(CHECK_LIMIT_MS)]),
  });
  const type = response.headers.get("Content-Type") ?? "";
  if (!response.ok || !type.startsWith("text/html")) return undefined;
  const served = builtFiles(
    new DOMParser().parseFromString(await response.text(), "text/html"),
  );
  if (served.length === 0) return undefined;
  // The running page also names stylesheets of parts it loaded later.
  return served.every((file) => running.has(file)) ? null : served.join(" ");
}

export interface ClientUpdate {
  /** A newer client is served, and not dismissed. */
  readonly available: boolean;
  /** Hides it until a still newer one is served. */
  readonly dismiss: () => void;
}

/** Looks each time `online` comes back, not the first time it comes. */
export function useClientUpdate(online: boolean): ClientUpdate {
  const [served, setServed] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const connection = useRef<"new" | "up" | "lost">("new");

  useEffect(() => {
    if (!online) {
      if (connection.current === "up") connection.current = "lost";
      return;
    }
    const again = connection.current === "lost";
    connection.current = "up";
    if (!again) return;
    // The next break ends a check still running; the reconnect starts anew.
    const check = new AbortController();
    servedClient(check.signal).then(
      (client) => {
        if (client !== undefined && !check.signal.aborted) setServed(client);
      },
      () => undefined,
    );
    return () => {
      check.abort();
    };
  }, [online]);

  return {
    available: served !== null && served !== dismissed,
    dismiss: () => {
      setDismissed(served);
    },
  };
}
