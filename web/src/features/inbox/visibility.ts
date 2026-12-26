import { isWindowHidden, subscribeWindowHidden } from "../../desktop";
import { setAlertView } from "../settings/api";

export function focused(): boolean {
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
  changed = update;
  const unsubscribe = subscribeWindowHidden(update);
  window.addEventListener("focus", update);
  window.addEventListener("blur", hide);
  window.addEventListener("pageshow", update);
  window.addEventListener("pagehide", hide);
  document.addEventListener("visibilitychange", update);
  update();
  return () => {
    if (changed === update) changed = undefined;
    unsubscribe();
    window.removeEventListener("focus", update);
    window.removeEventListener("blur", hide);
    window.removeEventListener("pageshow", update);
    window.removeEventListener("pagehide", hide);
    document.removeEventListener("visibilitychange", update);
    hide();
  };
}
