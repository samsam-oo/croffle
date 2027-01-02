import {
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { renderSVG } from "uqr";

import { t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  Checkbox,
  CopyButton,
  DetailDialog,
  DialogCancel,
  Input,
} from "../../ui";
import { RequestError } from "../connection/http";
import { directoryProblem } from "./api";
import {
  dayBounds,
  deadline,
  EXPIRIES,
  limitsText,
  worksText,
  type AccountLink,
  type Expiry,
} from "./links";
import type { PeopleApi } from "./types";

const OPS = {
  pair: {
    kind: "device",
    title: "people.pair",
    made: "people.pair.private",
    description: "people.pair.hint",
  },
  invite: {
    kind: "invite",
    title: "people.invite",
    made: "people.invite",
    description: "people.invite.hint",
  },
} as const;

const EXPIRY_LABELS = {
  "5m": "people.link.expiry.5m",
  "1h": "people.link.expiry.1h",
  "1d": "people.link.expiry.1d",
  "7d": "people.link.expiry.7d",
  never: "people.link.expiry.never",
  date: "people.link.expiry.date",
} as const satisfies Readonly<Record<Expiry, PlainKey>>;

/** How often the times shown for a link not made yet move on, in ms. */
const TICK = 15_000;
/** The longest wait of a timer; a page is not open for so long. */
const MAX_WAIT = 2 ** 31 - 1;

function problemOf(
  reason: unknown,
  op: keyof typeof OPS,
  expiry: Expiry,
): PlainKey {
  if (op === "invite") {
    return directoryProblem(reason, { op, expiry, reusable: false });
  }
  if (!(reason instanceof RequestError) || reason.status !== 429) {
    return "people.link.failed";
  }
  return expiry === "never"
    ? "people.link.tooManyPermanent"
    : "people.link.tooMany";
}

/**
 * Makes a link that pairs another device of this account, or invites a
 * member: first for how long and how often it works, then the link itself.
 * The link is gone from the page as soon as this closes, which only its
 * buttons and Escape do. Render it for one account only.
 */
export function PairingDialog({
  api,
  op,
  returnFocus,
  onClose,
}: {
  readonly api: PeopleApi;
  readonly op: keyof typeof OPS;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
}) {
  const { kind, title, made, description } = OPS[op];
  const [expiry, setExpiry] = useState<Expiry>("5m");
  const [reusable, setReusable] = useState(false);
  const [now, setNow] = useState(Date.now);
  const [day, setDay] = useState(() => dayBounds(now).start);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [issued, setIssued] = useState<
    { readonly token: string; readonly link: AccountLink } | "expired" | null
  >(null);
  const field = useRef<HTMLInputElement>(null);
  const expiryId = useId();
  const hintId = useId();
  const choosing = issued === null;
  useEffect(() => {
    if (!choosing) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, TICK);
    return () => {
      window.clearInterval(timer);
    };
  }, [choosing]);

  const end = deadline(expiry, day, now);
  async function create() {
    setBusy(true);
    setProblem(null);
    try {
      const { token, link } = await api.account({
        op,
        expiry,
        reusable,
        ...(expiry === "date" && typeof end === "number"
          ? { expires_at_ms: end }
          : {}),
      });
      if (token === undefined || link === undefined) {
        setProblem("people.link.failed");
      } else {
        setIssued({ token, link });
      }
    } catch (reason) {
      setProblem(problemOf(reason, op, expiry));
    } finally {
      setBusy(false);
    }
  }

  const { min, max } = dayBounds(now);
  return (
    <DetailDialog
      instant={!choosing}
      dismiss={choosing ? "free" : "buttons"}
      title={t(choosing ? title : made)}
      description={t(description)}
      returnFocus={returnFocus}
      busy={busy}
      onClose={onClose}
      footer={
        choosing ? (
          <>
            <DialogCancel disabled={busy}>{t("common.cancel")}</DialogCancel>
            <Button
              disabled={busy || end === undefined}
              onClick={() => {
                void create();
              }}
            >
              {t(busy ? "people.link.creating" : "people.link.create")}
            </Button>
          </>
        ) : issued === "expired" ? (
          <Button onClick={onClose}>{t("people.pair.done")}</Button>
        ) : (
          <>
            <DialogCancel>{t("people.pair.done")}</DialogCancel>
            <CopyButton
              text={pairingUrl(issued.token)}
              failed={t("people.pair.copyFailed")}
              onRefused={() => {
                field.current?.select();
              }}
            >
              {t("people.pair.copy")}
            </CopyButton>
          </>
        )
      }
    >
      {!choosing ? (
        <MadeLink
          issued={issued}
          username={op === "pair" ? api.accounts.me.username : null}
          field={field}
          onExpire={() => {
            setIssued("expired");
          }}
        />
      ) : (
        <>
          <div className="flex flex-col gap-2">
            <span id={expiryId} className="text-sm font-medium">
              {t("people.link.expiry")}
            </span>
            <div
              role="group"
              aria-labelledby={expiryId}
              className="grid grid-cols-3 gap-1 rounded-lg bg-input p-1"
            >
              {EXPIRIES.map((value) => (
                <Button
                  key={value}
                  variant="ghost"
                  size="sm"
                  aria-pressed={expiry === value}
                  disabled={busy}
                  onClick={() => {
                    setNow(Date.now());
                    setExpiry(value);
                    setProblem(null);
                  }}
                >
                  {t(EXPIRY_LABELS[value])}
                </Button>
              ))}
            </div>
          </div>
          {expiry === "date" ? (
            <label className="flex items-center justify-between gap-4 text-sm">
              <span className="font-medium">{t("people.link.date")}</span>
              <Input
                type="date"
                className="w-min"
                value={day}
                min={min}
                max={max}
                disabled={busy}
                aria-invalid={end === undefined}
                aria-describedby={hintId}
                onChange={(event) => {
                  setDay(event.currentTarget.value);
                }}
              />
            </label>
          ) : null}
          <Checkbox
            className="self-start"
            label={t("people.link.reusable")}
            checked={reusable}
            disabled={busy}
            onCheckedChange={setReusable}
          />
          <p
            id={hintId}
            aria-live="polite"
            className="text-sm text-muted-foreground"
          >
            {end === undefined
              ? t("people.link.date.invalid")
              : worksText(kind, expiry, end, reusable)}
          </p>
          {problem === null ? null : (
            <p role="alert" className="text-sm text-destructive">
              {t(problem)}
            </p>
          )}
        </>
      )}
    </DetailDialog>
  );
}

function pairingUrl(token: string): string {
  return `${window.location.origin}/#pair=${token}`;
}

/** Keep the credential only on this page. Never pair the issuer. */
function MadeLink({
  issued,
  username,
  field,
  onExpire,
}: {
  readonly issued:
    { readonly token: string; readonly link: AccountLink } | "expired";
  /** Whose device it pairs; null for an invitation. */
  readonly username: string | null;
  readonly field: RefObject<HTMLInputElement | null>;
  readonly onExpire: () => void;
}) {
  const expire = useEffectEvent(onExpire);
  useEffect(() => {
    if (issued === "expired" || issued.link.expires_at_ms === null) return;
    // By how long it lasts, as the clock here may differ from the engine's.
    const wait = issued.link.expires_at_ms - issued.link.created_at_ms;
    if (wait > MAX_WAIT) return;
    const timer = window.setTimeout(() => {
      expire();
    }, wait);
    return () => {
      window.clearTimeout(timer);
    };
  }, [issued]);
  const heading = useRef<HTMLHeadingElement>(null);
  const limit = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    (heading.current ?? limit.current)?.focus();
  }, []);
  const url = issued === "expired" ? "" : pairingUrl(issued.token);
  return (
    <>
      {username === null ? null : (
        <h3
          ref={heading}
          tabIndex={-1}
          className="
            text-lg font-semibold
            focus:outline-none
          "
        >
          {t("people.pair.for", { username })}
        </h3>
      )}
      {issued === "expired" ? (
        <p role="status">{t("people.pair.expired")}</p>
      ) : (
        <>
          {username === null ? null : <DevicePairingCode url={url} />}
          <p
            ref={limit}
            tabIndex={-1}
            className="
              text-sm text-muted-foreground
              focus:outline-none
            "
          >
            {limitsText(issued.link)}
          </p>
          <Input
            ref={field}
            aria-label={t(
              username === null ? "people.pair.invitation" : "people.pair.link",
            )}
            readOnly
            value={url}
            autoComplete="off"
            spellCheck={false}
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        </>
      )}
    </>
  );
}

function DevicePairingCode({ url }: { readonly url: string }) {
  const qr = useMemo(() => {
    // Keep module edges sharp even when the image fits a fractional width.
    const svg = renderSVG(url, { border: 4, ecc: "M", pixelSize: 1 }).replace(
      "<svg ",
      '<svg shape-rendering="crispEdges" ',
    );
    return `data:image/svg+xml,${encodeURIComponent(svg)}`;
  }, [url]);
  return (
    <>
      <p>
        {tx("people.pair.scan", {
          button: <strong>{t("people.pair.scan.button")}</strong>,
        })}
      </p>
      <img
        src={qr}
        alt={t("people.pair.qr")}
        draggable={false}
        className="aspect-square w-2/3 self-center rounded-xl"
      />
    </>
  );
}
