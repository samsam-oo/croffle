import { useSyncExternalStore } from "react";

const clock = new Intl.DateTimeFormat(undefined, {
  hour: "numeric",
  minute: "2-digit",
});
const day = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
});
/** The format of a day outside the current year. */
const dayWithYear = new Intl.DateTimeFormat(undefined, { dateStyle: "short" });

/**
 * The local midnight `days` calendar days from the day of `time`. Counts
 * days, not hours, so a day of 23 or 25 hours is still one day.
 */
function midnight(time: number, days: number): number {
  const date = new Date(time);
  return new Date(
    date.getFullYear(),
    date.getMonth(),
    date.getDate() + days,
  ).getTime();
}

/**
 * When a chat's latest message came, as briefly as a list row needs: the
 * local time on the day that starts at `today`, "Yesterday", or a short
 * date. Null for a message logged without a time (0).
 */
export function chatTime(time: number, today: number): string | null {
  if (time === 0) return null;
  if (time >= today && time < midnight(today, 1)) return clock.format(time);
  if (time < today && time >= midnight(today, -1)) return "Yesterday";
  return new Date(time).getFullYear() === new Date(today).getFullYear()
    ? day.format(time)
    : dayWithYear.format(time);
}

// The current local day, worked out again only once it is over. Every row
// shares it and the one timer that waits for its end.
let today = 0;
let tomorrow = 0;
let timer: number | undefined;
const listeners = new Set<() => void>();

function currentDay(): number {
  const now = Date.now();
  if (now < today || now >= tomorrow) {
    today = midnight(now, 0);
    tomorrow = midnight(now, 1);
  }
  return today;
}

/** Tells the rows to look at the day again, and waits for its end. */
function refresh() {
  window.clearTimeout(timer);
  currentDay();
  timer = window.setTimeout(refresh, tomorrow - Date.now());
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (listeners.size === 1) {
    refresh();
    // Timers stand still while the device sleeps.
    document.addEventListener("visibilitychange", refresh);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", refresh);
    }
  };
}

/** When the current local day began; renders again as the next one does. */
export function useToday(): number {
  return useSyncExternalStore(subscribe, currentDay);
}
