import { ArrowUpRight, Smartphone, UserPlus } from "lucide-react";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, tx, useT, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  ConfirmDialog,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  useHeld,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { watch } from "../connection/changes";
import { RequestError } from "../connection/http";
import { changeAccount, links as loadLinks } from "../people/api";
import { timeText, type AccountLink, type LinkKind } from "../people/links";
import type { Accounts } from "../people/types";
import { useRead } from "../profile/useProfileRead";
import { navigate } from "../shell/navigation";
import { LoadingRows } from "./LoadingRows";
import { Problem } from "./Problem";

export const LINKS_ID = "links";

/** How many show beside the devices or members; the page has them all. */
const SHOWN = 3;
/** How many more the page shows at a time. */
const STEP = 10;
/** The longest wait of a timer. */
const MAX_WAIT = 2 ** 31 - 1;

const KINDS = {
  device: {
    icon: Smartphone,
    name: "settings.links.device",
    title: "settings.links.cancel.device",
    once: "settings.links.cancel.device.detail",
    reusable: "settings.links.cancel.device.kept",
  },
  invite: {
    icon: UserPlus,
    name: "settings.links.invite",
    title: "settings.links.cancel.invite",
    once: "settings.links.cancel.invite.detail",
    reusable: "settings.links.cancel.invite.kept",
  },
} as const;

/**
 * The links that can still be used, read again when that changes anywhere.
 * One that expires leaves at that moment, also while the engine is silent.
 */
function useLinks(engineKey: string) {
  const load = useCallback(() => loadLinks(engineKey), [engineKey]);
  const { data, failure, refresh } = useRead(load, null);
  useEffect(
    () => watch(engineKey, [RpcMethod.LINKS_LIST], refresh),
    [engineKey, refresh],
  );
  const [now, setNow] = useState(Date.now);
  const usable = useMemo(
    () => data?.filter(({ expires_at_ms: end }) => end === null || end > now),
    [data, now],
  );
  const next = usable?.reduce(
    (first, { expires_at_ms: end }) => Math.min(first, end ?? Infinity),
    Infinity,
  );
  useEffect(() => {
    if (next === undefined || next === Infinity) return;
    const timer = window.setTimeout(
      () => {
        setNow(Date.now());
      },
      Math.min(Math.max(next - Date.now(), 0) + 1, MAX_WAIT),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [next, now]);
  return { links: usable, failure, refresh };
}

type Directory = Pick<Accounts, "me" | "members">;

function issuerOf(link: AccountLink, accounts: Directory | undefined) {
  if (accounts === undefined) return undefined;
  const { me, members } = accounts;
  return link.issued_by === me.id
    ? me.name
    : members.find(({ id }) => id === link.issued_by)?.name;
}

/** What tells a link from the others, as its address cannot be shown again. */
function LinkFacts({
  link,
  issuer,
}: {
  readonly link: AccountLink;
  /** Who made it, where that is not always the same person. */
  readonly issuer: string | undefined;
}) {
  const { icon: Icon, name } = KINDS[link.kind];
  const time = (
    <time dateTime={new Date(link.created_at_ms).toISOString()}>
      {timeText(link.created_at_ms)}
    </time>
  );
  const expiry =
    link.expires_at_ms === null
      ? t("people.link.expiry.never")
      : t("settings.links.expires", { time: timeText(link.expires_at_ms) });
  return (
    <>
      <span
        aria-hidden="true"
        className="
          flex h-5 w-8 shrink-0 items-center justify-center self-start
          text-muted-foreground
        "
      >
        <Icon className="size-4" />
      </span>
      <span
        className="
          flex min-w-0 flex-1 flex-col text-sm wrap-anywhere
          text-muted-foreground tabular-nums
        "
      >
        <span className="flex flex-wrap items-center gap-x-2">
          <span className="font-semibold text-foreground">{t(name)}</span>
          {link.reusable ? (
            <Badge variant="outline">{t("people.link.reusable")}</Badge>
          ) : null}
        </span>
        <span>
          {issuer === undefined
            ? tx("settings.links.created", { time })
            : tx("settings.links.createdBy", {
                name: (
                  <bdi>
                    <PlainText text={issuer} strict />
                  </bdi>
                ),
                time,
              })}
        </span>
        <span>
          {link.reusable
            ? t("settings.links.expiresUsed", {
                expiry,
                count: link.use_count,
              })
            : expiry}
        </span>
      </span>
    </>
  );
}

/** Links, each with a button that asks before it cancels the link. */
function LinkList({
  engineKey,
  online,
  links,
  most,
  accounts,
  refresh,
  children,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly links: readonly AccountLink[];
  readonly most: number;
  /** To name who made each; left out where they are all this account's. */
  readonly accounts: Directory | undefined;
  readonly refresh: () => void;
  /** Below the rows, given how many more there are. */
  readonly children: (more: number) => ReactNode;
}) {
  const list = useRef<HTMLDivElement>(null);
  const [asked, setAsked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  /** Cancelled here, until the links are read again. */
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const [note, setNote] = useState<PlainKey | null>(null);
  const left = links.filter(({ id }) => !gone.has(id));
  // The question goes with its link, such as when that expires meanwhile.
  const target = left.find(({ id }) => id === asked);
  const shown = useHeld(target, target === undefined);

  const cancel = ({ id, kind }: AccountLink) => {
    setBusy(true);
    setProblem(null);
    changeAccount(engineKey, { op: "cancel_link", kind, id })
      .then(
        () => {
          setNote("settings.links.cancelled");
          setGone((before) => new Set(before).add(id));
          refresh();
        },
        (error: unknown) => {
          // The engine no longer knows it: used or cancelled elsewhere.
          if (error instanceof RequestError && error.status === 400) {
            setGone((before) => new Set(before).add(id));
            refresh();
          } else {
            setProblem("settings.links.cancel.failed");
          }
        },
      )
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <div ref={list} tabIndex={-1} className="flex flex-col outline-none">
      {left.length === 0 ? (
        <p
          className="
            flex settings-row items-center px-5 py-4 text-sm
            text-muted-foreground
          "
        >
          {t("settings.links.none")}
        </p>
      ) : (
        <ul aria-label={t("settings.links.usable")}>
          {left.slice(0, most).map((link) => (
            <li key={link.id} className="flex items-center gap-3 px-5 py-4">
              <LinkFacts link={link} issuer={issuerOf(link, accounts)} />
              <Button
                variant="secondary"
                size="sm"
                disabled={!online}
                data-link={link.id}
                aria-haspopup="dialog"
                aria-label={t("settings.links.cancelOf", {
                  link: t(KINDS[link.kind].name),
                  time: timeText(link.created_at_ms),
                })}
                onClick={() => {
                  setNote(null);
                  setProblem(null);
                  setAsked(link.id);
                }}
              >
                {t("settings.links.cancel")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {left.length > most ? children(left.length - most) : null}
      <p role="status" className="sr-only">
        {note === null ? "" : t(note)}
      </p>
      <ConfirmDialog
        open={target !== undefined}
        onOpenChange={(open) => {
          if (!open) setAsked(null);
        }}
        title={shown && t(KINDS[shown.kind].title)}
        description={
          shown && t(KINDS[shown.kind][shown.reusable ? "reusable" : "once"])
        }
        cancel={t("common.close")}
        confirm={t("settings.links.cancel.confirm")}
        destructive
        busy={busy}
        problem={problem === null ? null : t(problem)}
        onConfirm={() => {
          if (target !== undefined) cancel(target);
        }}
        onCloseAutoFocus={(event) => {
          // Without a trigger Radix would focus nothing: return focus here.
          event.preventDefault();
          const button = list.current?.querySelector<HTMLButtonElement>(
            `button[data-link="${asked ?? shown?.id ?? ""}"]`,
          );
          (button ?? list.current)?.focus({ preventScroll: true });
        }}
      >
        {shown === undefined ? null : (
          <div className="flex gap-3 rounded-xl bg-surface-sunken p-3">
            <LinkFacts link={shown} issuer={issuerOf(shown, accounts)} />
          </div>
        )}
      </ConfirmDialog>
    </div>
  );
}

interface LinksProps {
  readonly engineKey: string;
  readonly online: boolean;
  /** Undefined until the directory loaded; names then follow. */
  readonly accounts: Directory | undefined;
}

/**
 * The newest links of one kind, on the page of what they are for: this
 * account's own sign-in links, or the invitations of everyone who manages
 * the server.
 */
export function UsableLinks({
  engineKey,
  online,
  accounts,
  kind,
}: LinksProps & { readonly kind: LinkKind }) {
  const { links, failure, refresh } = useLinks(engineKey);
  const own = useMemo(
    () => links?.filter((link) => link.kind === kind),
    [links, kind],
  );
  const showAll = () => {
    navigate("settings", LINKS_ID);
  };
  return (
    <SettingsSection
      title={t("settings.links.usable")}
      action={
        <Button variant="ghost" size="sm" onClick={showAll}>
          {t("settings.links.all")}
          <ArrowUpRight aria-hidden="true" className="size-4" />
        </Button>
      }
      description={
        own === undefined || own.length === 0
          ? undefined
          : t("settings.links.hint")
      }
    >
      <SettingsGroup>
        {own === undefined ? (
          failure === null ? (
            <LoadingRows>{t("common.loading")}</LoadingRows>
          ) : null
        ) : (
          <LinkList
            engineKey={engineKey}
            online={online}
            links={own}
            most={SHOWN}
            accounts={kind === "invite" ? accounts : undefined}
            refresh={refresh}
          >
            {(more) => (
              <Button
                variant="ghost"
                className="mb-2 self-center"
                onClick={showAll}
              >
                {t("settings.links.more", { count: more })}
              </Button>
            )}
          </LinkList>
        )}
      </SettingsGroup>
      <Problem onRetry={refresh}>
        {failure === null ? null : t("settings.links.failed")}
      </Problem>
    </SettingsSection>
  );
}

/** Every link that can still be used, of both kinds, newest first. */
export function LinksPage({ engineKey, online, accounts }: LinksProps) {
  const t = useT();
  const { links, failure, refresh } = useLinks(engineKey);
  const [most, setMost] = useState(STEP);
  return (
    <SettingsPage title={t("settings.page.links")}>
      <SettingsSection
        id={LINKS_ID}
        busy={links === undefined && failure === null}
      >
        <SettingsGroup>
          {links === undefined ? (
            failure === null ? (
              <LoadingRows>{t("common.loading")}</LoadingRows>
            ) : null
          ) : (
            <LinkList
              engineKey={engineKey}
              online={online}
              links={links}
              most={most}
              accounts={accounts}
              refresh={refresh}
            >
              {() => (
                <Button
                  variant="ghost"
                  className="mb-2 self-center"
                  onClick={() => {
                    setMost((shown) => shown + STEP);
                  }}
                >
                  {t("settings.links.showMore")}
                </Button>
              )}
            </LinkList>
          )}
        </SettingsGroup>
        <Problem onRetry={refresh}>
          {failure === null ? null : t("settings.links.failed")}
        </Problem>
      </SettingsSection>
    </SettingsPage>
  );
}
