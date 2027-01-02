import { dateFormat, t, type PlainKey } from "../../i18n";

/** A sign-in link of this account, or an invitation for a new member. */
export type LinkKind = "device" | "invite";

/** A link that can still be used. Its address is never part of it. */
export interface AccountLink {
  id: string;
  kind: LinkKind;
  /** Account ID of whoever made it. */
  issued_by: string;
  created_at_ms: number;
  /** Null for one that never expires. */
  expires_at_ms: number | null;
  reusable: boolean;
  use_count: number;
}

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;

const SPANS = {
  "5m": 5 * MINUTE,
  "1h": 60 * MINUTE,
  "1d": DAY,
  "7d": 7 * DAY,
} as const;

export const EXPIRIES = ["5m", "1h", "1d", "7d", "never", "date"] as const;
export type Expiry = (typeof EXPIRIES)[number];

// Not an interface, which could not be sent as the body of a request.
export type LinkOptions = Readonly<{
  expiry: Expiry;
  /** Only with `date`. */
  expires_at_ms?: number;
  reusable: boolean;
}>;

/** Most days ahead that the engine takes for a day of one's own choice. */
const MAX_DAYS = 366;

/** The local day of `time`, as a date field holds it. */
export function dayOf(time: number): string {
  const date = new Date(time);
  return [
    String(date.getFullYear()).padStart(4, "0"),
    String(date.getMonth() + 1).padStart(2, "0"),
    String(date.getDate()).padStart(2, "0"),
  ].join("-");
}

/** The days to choose from, and the one to start with. */
export function dayBounds(now: number) {
  return {
    min: endOf(dayOf(now)) > now ? dayOf(now) : dayOf(now + DAY),
    // Its evening is then within the limit, whatever the time is now.
    max: dayOf(now + (MAX_DAYS - 1) * DAY),
    start: dayOf(now + 30 * DAY),
  };
}

/** 11:59 pm of the local day `day`; not a number while it is no day. */
function endOf(day: string): number {
  return new Date(`${day}T23:59`).getTime();
}

/**
 * When a link made at `now` ends: null for never, undefined while the day is
 * none that can be chosen.
 */
export function deadline(
  expiry: Expiry,
  day: string,
  now: number,
): number | null | undefined {
  if (expiry === "never") return null;
  if (expiry !== "date") return now + SPANS[expiry];
  const end = endOf(day);
  return end > now && end <= now + MAX_DAYS * DAY ? end : undefined;
}

/** A time further away than about ten months needs its year. */
const NEAR = 300 * DAY;

const PARTS = {
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
} as const;
const near = dateFormat(PARTS);
const far = dateFormat({ ...PARTS, year: "numeric" });
const nearDay = dateFormat({ ...PARTS, weekday: "short" });
const farDay = dateFormat({ ...PARTS, weekday: "short", year: "numeric" });

function isNear(time: number): boolean {
  return Math.abs(time - Date.now()) < NEAR;
}

export function timeText(time: number): string {
  return isNear(time) ? near(time) : far(time);
}

/** With the day of the week, for a link about to be made or just made. */
function dayText(time: number): string {
  return isNear(time) ? nearDay(time) : farDay(time);
}

/** What a link made now with these choices can be used for. */
export function worksText(
  kind: LinkKind,
  expiry: Expiry,
  end: number | null,
  reusable: boolean,
): string {
  if (end === null) {
    return t(reusable ? "people.link.many.never" : ONCE_NEVER[kind]);
  }
  if (expiry === "5m") {
    return t(
      reusable ? "people.link.many.minutes" : "people.link.once.minutes",
    );
  }
  return t(reusable ? "people.link.many.until" : "people.link.once.until", {
    time: dayText(end),
  });
}

const ONCE_NEVER = {
  device: "people.link.once.never.device",
  invite: "people.link.once.never.invite",
} as const satisfies Readonly<Record<LinkKind, PlainKey>>;

/** How often and how long the link just made works. */
export function limitsText({
  created_at_ms,
  expires_at_ms,
  reusable,
}: AccountLink): string {
  const uses = t(reusable ? "people.link.reusable" : "people.link.once");
  const expiry =
    expires_at_ms === null
      ? t("people.link.expiry.never")
      : expires_at_ms - created_at_ms === SPANS["5m"]
        ? t("people.link.expires.minutes")
        : t("people.link.expires.at", { time: dayText(expires_at_ms) });
  return `${uses} · ${expiry}`;
}
