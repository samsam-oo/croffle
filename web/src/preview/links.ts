/**
 * Design preview only: made-up sign-in and invitation links, which can be
 * made and cancelled until the frame reloads. Their addresses pair nothing.
 * `?links=many` has enough for "more", and `?links=none` has none.
 */
const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const LOADED = Date.now();
/** Read before the app replaces the address, which keeps no query. */
const SHOWN = new URLSearchParams(window.location.search).get("links");

interface Link {
  readonly id: string;
  readonly kind: "device" | "invite";
  readonly issued_by: string;
  readonly created_at_ms: number;
  readonly expires_at_ms: number | null;
  readonly reusable: boolean;
  readonly use_count: number;
}

let made = 0;

function link(
  kind: Link["kind"],
  issued_by: string,
  ago: number,
  lasts: number | null,
  uses?: number,
): Link {
  made += 1;
  return {
    id: made.toString(16).padStart(32, "0"),
    kind,
    issued_by,
    created_at_ms: LOADED - ago,
    expires_at_ms: lasts === null ? null : LOADED - ago + lasts,
    reusable: uses !== undefined,
    use_count: uses ?? 0,
  };
}

let links: readonly Link[] | undefined;

function start(me: string, other: string): readonly Link[] {
  if (SHOWN === "none") return [];
  const some = [
    link("device", me, MINUTE, 5 * MINUTE),
    link("invite", me, 15 * 60 * MINUTE, 7 * DAY, 3),
    link("invite", other, 22 * 60 * MINUTE, 7 * DAY),
    link("device", me, 3 * DAY, null, 2),
  ];
  return SHOWN === "many"
    ? some.concat(
        Array.from({ length: 10 }, (_, index) =>
          link(
            index % 2 === 0 ? "device" : "invite",
            index % 4 === 1 ? other : me,
            (8 + index) * DAY,
            40 * DAY,
          ),
        ),
      )
    : some;
}

const SPANS: Readonly<Record<string, number>> = {
  "5m": 5 * MINUTE,
  "1h": 60 * MINUTE,
  "1d": DAY,
  "7d": 7 * DAY,
};

/** Answers the two routes as the engine does; undefined for other changes. */
export function accountLinks(
  method: "list" | "change",
  me: string,
  other: string,
  sent: string,
): unknown {
  links ??= start(me, other);
  if (method === "list") return { links };
  const change = JSON.parse(sent) as {
    op: string;
    id?: string;
    expiry?: string;
    expires_at_ms?: number;
    reusable?: boolean;
  };
  if (change.op === "cancel_link") {
    links = links.filter(({ id }) => id !== change.id);
    return {};
  }
  if (change.op !== "pair" && change.op !== "invite") return undefined;
  const now = Date.now();
  const span = SPANS[change.expiry ?? "5m"];
  const issued: Link = {
    ...link(change.op === "pair" ? "device" : "invite", me, 0, null),
    created_at_ms: now,
    expires_at_ms:
      span === undefined ? (change.expires_at_ms ?? null) : now + span,
    reusable: change.reusable === true,
  };
  links = [issued, ...links];
  return { token: "0123456789abcdef".repeat(4), link: issued };
}
