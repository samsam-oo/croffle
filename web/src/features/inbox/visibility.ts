import { inAndroidApp } from "../../android";
import { onComputer } from "../../computer";
import {
  isWindowHidden,
  subscribeComputerInput,
  subscribeWindowHidden,
} from "../../desktop";
import { inIosApp } from "../../ios";
import { subscribeLiveNotifications } from "../../liveNotifications";
import { reportInput, setAlertView } from "../settings/api";

/**
 * A phone app shows one page, which is seen whenever it is not hidden: its web
 * view has the focus only after a tap in the page.
 */
export function focused(): boolean {
  if (inIosApp() || inAndroidApp()) return !document.hidden;
  return !document.hidden && !isWindowHidden() && document.hasFocus();
}

// The workspace owns the view; device opt-in owns its short-lived lease.
let current: { key: string; view: string | null } | null = null;
let changed: (() => void) | undefined;

export function setInboxView(key: string, view: string | null): () => void {
  const next = { key, view };
  current = next;
  changed?.();
  return () => {
    if (current !== next) return;
    current = null;
    changed?.();
  };
}

function active(key: string): string | null {
  return current?.key === key && focused() ? current.view : null;
}

/** Check again when a preview arrives: the user may have moved meanwhile. */
export function suppressAlert(key: string, chat: string | null): boolean {
  const view = active(key);
  return view !== null && (view === "inbox" || view === chat);
}

/** A closed or suspended page cannot silence alerts for more than 45 seconds. */
export function watchAlertView(key: string): () => void {
  const tab = crypto.getRandomValues(new Uint32Array(4)).join("-");
  let wanted: string | null = null;
  let timer: number | undefined;
  let sending = false;

  // Serialize updates and coalesce rapid route changes. A late heartbeat must
  // not overwrite a later blur or the cleanup of this particular tab.
  const send = async () => {
    if (sending) return;
    sending = true;
    let view: string | null;
    do {
      view = wanted;
      await setAlertView(key, tab, view).catch(() => undefined);
    } while (wanted !== view);
    sending = false;
  };
  const publish = (view: string | null) => {
    if (wanted === view) return;
    wanted = view;
    window.clearInterval(timer);
    if (view !== null) {
      timer = window.setInterval(() => {
        if (active(key) === null) publish(null);
        else void send();
      }, 20_000);
    }
    void send();
  };
  const update = () => {
    publish(active(key));
  };
  const hide = () => {
    publish(null);
  };
  const blur = () => {
    // On a phone, when the page is seen all the same.
    if (!inIosApp() && !inAndroidApp()) hide();
  };
  changed = update;
  const unsubscribe = subscribeWindowHidden(update);
  window.addEventListener("focus", update);
  window.addEventListener("blur", blur);
  window.addEventListener("pageshow", update);
  window.addEventListener("pagehide", hide);
  document.addEventListener("visibilitychange", update);
  update();
  return () => {
    if (changed === update) changed = undefined;
    unsubscribe();
    window.removeEventListener("focus", update);
    window.removeEventListener("blur", blur);
    window.removeEventListener("pageshow", update);
    window.removeEventListener("pagehide", hide);
    document.removeEventListener("visibilitychange", update);
    hide();
  };
}

/** Just under the 15 s between the desktop app's signals, so each reports. */
const REPORT_MS = 14_000;
/** The same for the first input in a view after something new arrived. */
const NEWS_MS = 3_000;
/** The engine takes no older input. */
const OLDEST_MS = 60_000;

/**
 * Tells the engine of real input, which confirms the alerts of the view it
 * was in and, on a computer that shows `alerts` itself, holds back those of
 * phones. A page that is merely open tells nothing.
 */
export function watchInput(key: string, alerts: boolean): () => void {
  const computer = alerts && onComputer();
  // Last input not yet reported, by view: neither another chat nor another
  // app (null) takes the place of one.
  const pending = new Map<string | null, number>();
  const reported = new Map<string | null, { at: number; sent: number }>();
  const listening = new AbortController();
  const { signal } = listening;
  let news = -Infinity;
  let x = NaN;
  let y = NaN;
  let timer: number | undefined;
  let sending = false;

  const send = async () => {
    window.clearTimeout(timer);
    sending = true;
    // The page may have been suspended since.
    const oldest = Date.now() - OLDEST_MS;
    const batch = [...pending].filter(([, at]) => at >= oldest);
    pending.clear();
    for (const [view, at] of batch) {
      // Input in a view already tells that the computer is in use.
      if (view === null && batch.length > 1) continue;
      const sent = Date.now();
      reported.set(view, { at, sent });
      if (computer) reported.set(null, { at, sent });
      // The next input reports again.
      await reportInput(key, Math.max(0, sent - at), view, computer).catch(
        () => undefined,
      );
      if (signal.aborted) return;
    }
    sending = false;
    check();
  };
  /** Reports all input once any of it is due. No input, no timer. */
  const check = () => {
    window.clearTimeout(timer);
    if (sending || pending.size === 0) return;
    const now = Date.now();
    let wait = Infinity;
    for (const [view, at] of pending) {
      const last = reported.get(view);
      const fresh =
        view !== null && last !== undefined && last.at <= news && news <= at;
      const due =
        last === undefined ? now : last.sent + (fresh ? NEWS_MS : REPORT_MS);
      wait = Math.min(wait, due - now);
    }
    if (wait <= 0) void send();
    else timer = window.setTimeout(check, wait);
  };
  const note = (view: string | null) => {
    if (view === null && !computer) return;
    const before = pending.get(view);
    pending.set(view, Date.now());
    if (before === undefined || before <= news) check();
  };
  const input = ({ isTrusted }: Event) => {
    if (isTrusted) note(active(key));
  };
  const move = (event: PointerEvent) => {
    // Some browsers send a move when only the page under the pointer moved.
    const { screenX, screenY } = event;
    const moved = !Number.isNaN(x) && (x !== screenX || y !== screenY);
    x = screenX;
    y = screenY;
    if (moved) input(event);
  };

  const options = { capture: true, passive: true, signal };
  for (const type of ["pointerdown", "keydown", "wheel", "touchstart"])
    window.addEventListener(type, input, options);
  window.addEventListener("pointermove", move, options);
  document.addEventListener(
    "visibilitychange",
    () => {
      // Timers may not run any more.
      if (document.hidden && pending.size > 0 && !sending) void send();
    },
    { signal },
  );
  const unsubscribe = [
    subscribeComputerInput(() => {
      note(null);
      // A hidden page's timer may be long overdue.
      check();
    }),
    subscribeLiveNotifications(() => {
      news = Date.now();
    }),
  ];
  return () => {
    listening.abort();
    window.clearTimeout(timer);
    for (const stop of unsubscribe) stop();
  };
}
