import { t } from "../../i18n";

const pad = (value: number) => String(value).padStart(2, "0");

/** How long something took or has run, such as "4m 12s"; never negative. */
export function duration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const seconds = total % 60;
  const minutes = Math.floor(total / 60) % 60;
  const hours = Math.floor(total / 3600) % 24;
  const days = Math.floor(total / 86_400);
  if (days > 0) return t("jobs.days", { days, hours });
  if (hours > 0) return t("jobs.hours", { hours, minutes: pad(minutes) });
  if (minutes > 0) return t("jobs.minutes", { minutes, seconds: pad(seconds) });
  return t("jobs.seconds", { seconds });
}
