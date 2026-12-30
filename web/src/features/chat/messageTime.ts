import { dateFormat, t } from "../../i18n";

const clock = dateFormat({ timeStyle: "short" });
const exact = dateFormat({ dateStyle: "full", timeStyle: "medium" });
const date = dateFormat({ dateStyle: "full" });

/** The time of day, such as "2:54 PM", as it stands under a message. */
export function clockTime(time: number): string {
  return clock(time);
}

/** The date and the time to the second. */
export function exactTime(time: number): string {
  return exact(time);
}

/** The local day of `time`: today by that name, another by its full date. */
export function dayName(time: number, now = Date.now()): string {
  return new Date(time).toDateString() === new Date(now).toDateString()
    ? t("chat.time.today")
    : date(time);
}
