import { useSyncExternalStore } from "react";

import { useLocale } from "../../i18n";
import { LogItem } from "./LogItem";
import { dayName } from "./messageTime";

/** `YYYY-MM-DD` of the local day of `time`, for a `<time>` element. */
function localDate(time: number): string {
  const day = new Date(time);
  const pad = (value: number, width: number) =>
    String(value).padStart(width, "0");
  return `${pad(day.getFullYear(), 4)}-${pad(day.getMonth() + 1, 2)}-${pad(day.getDate(), 2)}`;
}

/** Tells when another day began, also after the device slept through it. */
function onNewDay(tell: () => void): () => void {
  let timer: number | undefined;
  const wait = () => {
    const now = new Date();
    const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
    timer = window.setTimeout(update, next.getTime() - now.getTime() + 1);
  };
  const update = () => {
    window.clearTimeout(timer);
    tell();
    wait();
  };
  wait();
  document.addEventListener("visibilitychange", update);
  return () => {
    window.clearTimeout(timer);
    document.removeEventListener("visibilitychange", update);
  };
}

const today = () => new Date().toDateString();

/**
 * The date above the first entry of a new local day, or "Today": a quiet
 * tone, no line, centered in the log.
 */
export function DayDivider({ time }: { readonly time: number }) {
  useLocale();
  const now = Date.parse(useSyncExternalStore(onNewDay, today));
  return (
    <LogItem
      className="
        mt-6 flex justify-center
        lg:mt-4
      "
    >
      <time
        dateTime={localDate(time)}
        className="
          rounded-full bg-muted px-3 py-0.5 text-center text-xs
          text-muted-foreground
        "
      >
        {dayName(time, now)}
      </time>
    </LogItem>
  );
}
