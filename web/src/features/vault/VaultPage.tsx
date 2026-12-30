import { ChevronLeft, Plus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { dateFormat, t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  useSettingsTarget,
  type SettingsTarget,
} from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { watch } from "../connection/changes";
import { botLabels, displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import type { Access } from "../settings/mcp";
import { Problem } from "../settings/Problem";
import {
  browseProvider,
  commonAccess,
  VaultError,
  vaultOverview,
  type BrowseProvider,
  type Change,
  type ControlAction,
  type Item,
  type Provider,
  type VaultOverview,
} from "./api";
import {
  LiveProviderItems,
  offline,
  ProviderRow,
  VaultRefresh,
  VaultSearch,
} from "./LiveProviders";
import { kindTexts, liveKinds, providerName } from "./schema";
import { providerLabel, VaultEditor, type Subject } from "./VaultEditor";

const day = dateFormat({ year: "numeric", month: "numeric", day: "numeric" });
const clock = dateFormat({
  hour: "numeric",
  minute: "numeric",
  second: "numeric",
});
const dayAndClock = dateFormat({
  year: "numeric",
  month: "numeric",
  day: "numeric",
  hour: "numeric",
  minute: "numeric",
  second: "numeric",
});

function accessSummary(access: Access) {
  if (access === null) return t("vault.access.all");
  const count = access.length;
  return count ? t("vault.access.count", { count }) : t("vault.access.none");
}

function permissions(item: Item, provider: Provider | undefined) {
  if (!item.origin && !item.desktop) return accessSummary([]);
  const inherited = provider?.kind === "op";
  const access = inherited
    ? provider.bots
    : provider
      ? commonAccess(item.bots, provider.bots)
      : item.bots;
  if (access?.length === 0) return accessSummary(access);
  const facts = [
    accessSummary(access),
    t(
      inherited
        ? "vault.policy.onePassword"
        : item.approval === "ask"
          ? "vault.policy.ask"
          : "vault.policy.auto",
    ),
  ];
  if (item.desktop) facts.push(t("vault.policy.desktop"));
  if (item.expires_at !== null)
    facts.push(
      t("vault.policy.until", { time: dayAndClock(item.expires_at * 1000) }),
    );
  return facts.join("\u00a0· ");
}

const providerStatus = {
  ready: "vault.providers.ready",
  failed: "vault.providers.failed",
  untested: "vault.providers.untested",
  offline: "vault.providers.offline",
  unavailable: "vault.providers.unavailable",
} as const;

const outcomes: Readonly<Record<string, PlainKey | undefined>> = {
  dispatched: "vault.activity.dispatched",
  submitted: "vault.activity.submitted",
  read: "vault.activity.read",
  failed: "vault.activity.failed",
  cancelled: "vault.activity.cancelled",
  expired: "vault.activity.expired",
  denied: "vault.activity.denied",
};

/** One that a newer engine added is shown as the engine names it. */
function outcomeLabel(outcome: string) {
  const text = outcomes[outcome];
  return text
    ? t(text)
    : outcome.charAt(0).toUpperCase() + outcome.slice(1).replaceAll("_", " ");
}

interface CatalogView {
  provider: Provider;
  target: SettingsTarget | null;
  generation: number;
  saved: boolean;
}

function currentProvider(data: VaultOverview, provider: Provider) {
  if (data.locked || offline(data.provider_states[provider.id])) return;
  return data.providers.find(
    (entry) => entry.id === provider.id && entry.kind === provider.kind,
  );
}

const categories = Object.entries({
  all: "vault.category.all",
  local: "vault.builtIn",
  linked: "vault.category.linked",
  ...kindTexts,
  password: "vault.category.logins",
} satisfies Record<string, PlainKey>);

function matches(item: Item, category: string, query: string) {
  if (category === "local" && item.provider !== null) return false;
  if (category === "linked" && item.provider === null) return false;
  if (
    category !== "all" &&
    category !== "local" &&
    category !== "linked" &&
    !item.fields.some((field) => field.kind === category)
  )
    return false;
  return (
    item.name.toLocaleLowerCase().includes(query) || item.origin.includes(query)
  );
}

export function VaultPage({
  engineKey,
  bots,
  nodes,
}: {
  engineKey: string;
  bots: readonly Bot[];
  nodes: readonly NodeInfo[];
}) {
  const [data, setData] = useState<VaultOverview | null>(null);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  const [reload, setReload] = useState(0);
  const target = useSettingsTarget();
  const [catalog, setCatalog] = useState<CatalogView | null>(null);
  const [returnTo, setReturnTo] = useState<string | null>(null);
  // A jump from Settings search must reveal the requested Vault section.
  if (catalog && catalog.target !== target) setCatalog(null);
  const [subject, setSubject] = useState<Subject | null>(null);
  const opener = useRef<HTMLElement>(null);
  const [category, setCategory] = useState("all");
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(10);
  const [review, setReview] = useState<ControlAction | null>(null);
  const [busy, setBusy] = useState(false);
  const control = useRef<AbortController | null>(null);
  const epoch = data?.epoch;
  const locked = data?.locked;
  // A lock followed by an unlock still invalidates all drafts. Check just
  // the overview, not the live inventory, and keep unchanged drafts mounted.
  useLayoutEffect(() => {
    if (!subject && !catalog) return;
    const controller = new AbortController();
    const { signal } = controller;
    let version = 0;
    async function check() {
      const own = ++version;
      try {
        const next = await vaultOverview(engineKey, undefined, signal);
        if (signal.aborted || own !== version) return;
        if (
          next.epoch === epoch &&
          next.locked === locked &&
          (!catalog || currentProvider(next, catalog.provider))
        ) {
          return;
        }
        setData(next);
      } catch {
        if (signal.aborted || own !== version) return;
        setData(null);
        setReload((current) => current + 1);
      }
      setSubject(null);
      setCatalog(null);
      setQuery("");
    }
    const unwatch = watch(engineKey, [RpcMethod.VAULT_GET], () => {
      void check();
    });
    void check();
    return () => {
      controller.abort();
      unwatch();
    };
  }, [engineKey, epoch, locked, subject, catalog]);
  useEffect(() => {
    if (subject || catalog) return;
    const controller = new AbortController();
    const { signal } = controller;
    let version = 0;
    const load = () => {
      const own = ++version;
      void vaultOverview(engineKey, undefined, signal).then(
        (next) => {
          if (!signal.aborted && own === version) {
            setData(next);
            setFailure(null);
          }
        },
        (error: unknown) => {
          if (!signal.aborted && own === version)
            setFailure(
              error instanceof VaultError && error.status === 403
                ? "vault.failed.unpaired"
                : "vault.failed.load",
            );
        },
      );
    };
    // The draft guard above owns refreshes while private inputs are open.
    const unwatch = watch(engineKey, [RpcMethod.VAULT_GET], load);
    load();
    return () => {
      controller.abort();
      unwatch();
    };
  }, [engineKey, reload, subject, catalog]);
  useEffect(
    () => () => {
      control.current?.abort();
    },
    [],
  );
  const refresh = () => {
    control.current?.abort();
    control.current = null;
    setReview(null);
    setBusy(false);
    setSubject(null);
    setFailure(null);
    setCatalog(null);
    setReturnTo(null);
    setData(null);
    setReload((current) => current + 1);
  };
  const apply = async (
    op:
      | ControlAction
      | "lock"
      | Extract<
          Change,
          { op: "delete_item" | "delete_provider" | "revoke_trusted_site" }
        >,
  ) => {
    if (op !== "lock" && control.current) return;
    control.current?.abort();
    const controller = new AbortController();
    const { signal } = controller;
    control.current = controller;
    setSubject(null);
    setCatalog(null);
    setReturnTo(null);
    setQuery("");
    setReview(null);
    setFailure(null);
    setBusy(true);
    if (op === "lock") setData(null);
    try {
      let next: VaultOverview;
      if (typeof op === "object") {
        next = await vaultOverview(engineKey, op, signal);
      } else if (op === "lock") {
        // Closing Settings must not cancel the emergency stop.
        next = await vaultOverview(engineKey, { op });
      } else {
        if (!data) return;
        next = await vaultOverview(
          engineKey,
          { op, epoch: data.epoch },
          signal,
        );
      }
      if (!signal.aborted) setData(next);
    } catch {
      if (signal.aborted) return;
      setData(null);
      setFailure(
        typeof op === "object"
          ? op.op === "revoke_trusted_site"
            ? "vault.failed.revoke"
            : "vault.failed.delete"
          : op === "lock"
            ? "vault.failed.lock"
            : "vault.failed.change",
      );
    } finally {
      if (!signal.aborted) {
        control.current = null;
        setBusy(false);
      }
    }
  };
  const lock = () => {
    void apply("lock");
  };
  const emergency = (
    <Button size="sm" variant="destructive" onClick={lock}>
      {t("vault.lockNow")}
    </Button>
  );
  if (!data)
    return (
      <SettingsPage
        title={t("vault.title")}
        action={failure ? emergency : null}
      >
        <SettingsSection busy={!failure}>
          {failure ? (
            <Problem onRetry={refresh}>{t(failure)}</Problem>
          ) : (
            <SettingsGroup>
              <SettingsRow
                label={t(busy ? "vault.locking" : "common.loading")}
                control={null}
              />
            </SettingsGroup>
          )}
        </SettingsSection>
      </SettingsPage>
    );

  const browse: BrowseProvider = async (provider, request, signal) => {
    const { id } = provider;
    const record = (state: "ready" | "failed") => {
      setData((current) =>
        current?.providers === data.providers &&
        current.provider_states[id] !== state
          ? {
              ...current,
              provider_states: { ...current.provider_states, [id]: state },
            }
          : current,
      );
    };
    try {
      const result = await browseProvider(
        engineKey,
        data.epoch,
        provider,
        request,
        signal,
      );
      signal.throwIfAborted();
      record("ready");
      return result;
    } catch (error) {
      if (!signal.aborted) {
        if (
          error instanceof VaultError &&
          [401, 403, 404, 409].includes(error.status)
        ) {
          // Recheck access. Only a deliberate View items can open it again.
          refresh();
        } else record("failed");
      }
      throw error;
    }
  };
  if (catalog) {
    const { provider, generation } = catalog;
    return (
      <SettingsPage
        title={t("vault.title")}
        action={emergency}
        scope={
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <Button
              autoFocus
              size="sm"
              variant="outline"
              onClick={() => {
                setReturnTo(provider.id);
                setCatalog(null);
              }}
            >
              <ChevronLeft aria-hidden="true" className="size-4" />
              {t("vault.live.back")}
            </Button>
            <p className="min-w-0 text-sm wrap-anywhere text-muted-foreground">
              {tx("vault.live.connection", {
                name: <bdi className="text-foreground">{provider.name}</bdi>,
              })}
            </p>
          </div>
        }
      >
        <LiveProviderItems
          key={generation}
          engineKey={engineKey}
          epoch={data.epoch}
          provider={provider}
          browse={browse}
          saved={catalog.saved}
          onLock={lock}
          onRefresh={() => {
            setCatalog({
              ...catalog,
              generation: generation + 1,
              saved: false,
            });
          }}
          onSaved={(next) => {
            const current = currentProvider(next, provider);
            // A lock or invalidation queued in the same turn wins over
            // a save that was already on its way back.
            setData((previous) =>
              previous?.providers === data.providers ? next : previous,
            );
            setCatalog((active) => {
              if (active !== catalog) return active;
              if (!current || next.epoch !== data.epoch) return null;
              return {
                ...catalog,
                provider: current,
                generation: generation + 1,
                saved: true,
              };
            });
          }}
        />
      </SettingsPage>
    );
  }
  const botNames = botLabels(bots);
  const trusted = data.trusted_sites ?? [];
  const nodeNames = displayLabels(nodes, nodeLabel);
  const open = (next: Subject, button: HTMLElement) => {
    opener.current = button;
    setReview(null);
    setSubject(next);
  };
  const botName = (id: number) =>
    botNames.get(id) ?? t("vault.bot", { id: String(id) });
  const edit = (next: Subject & { entry: Item | Provider }) => {
    const { id, name } = next.entry;
    if (
      data.locked &&
      next.type === "provider" &&
      data.items.some((item) => item.provider === id)
    )
      return (
        <span className="text-sm text-muted-foreground">
          {t("vault.items.inUse")}
        </span>
      );
    return (
      <Button
        variant="outline"
        size="sm"
        aria-label={t(data.locked ? "vault.delete.named" : "vault.edit.named", {
          name,
        })}
        disabled={busy}
        onClick={(event) => {
          open(next, event.currentTarget);
        }}
      >
        {t(data.locked ? "vault.delete" : "vault.edit")}
      </Button>
    );
  };
  const search = query.trim().toLocaleLowerCase();
  const items = data.items.filter((item) => matches(item, category, search));
  const connected = liveKinds.filter((kind) =>
    data.providers.some((entry) => entry.kind === kind),
  );
  const hasLive = connected.length > 0;
  const empty = !data.items.length && !hasLive;
  const shortcuts =
    !data.locked &&
    liveKinds.map((kind) => {
      if (connected.includes(kind)) return null;
      const adapter = data.available.findIndex((entry) => entry.kind === kind);
      if (adapter === -1) return null;
      return (
        <Button
          key={kind}
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={(event) => {
            open({ type: "provider", adapter }, event.currentTarget);
          }}
        >
          {t("vault.providers.connect", { provider: providerName(kind) })}
        </Button>
      );
    });
  const security = (
    <SettingsSection
      title={t("vault.security")}
      id="vault-security"
      href="/settings/vault/items/vault-security"
      action={
        <VaultRefresh
          label={t("vault.refresh")}
          disabled={busy}
          onRefresh={refresh}
        />
      }
    >
      <SettingsGroup>
        <SettingsRow
          label={
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>
                {t(
                  data.locked
                    ? "vault.security.locked"
                    : "vault.security.unlocked",
                )}
                {" · "}
                {t("vault.security.key", { version: String(data.key_version) })}
              </span>
              {!review && (
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => {
                    setReview(data.locked ? "unlock" : "rotate_key");
                  }}
                >
                  {t(
                    busy
                      ? "vault.security.updating"
                      : data.locked
                        ? "vault.security.unlock"
                        : "vault.security.rotate",
                  )}
                </Button>
              )}
            </div>
          }
          control={null}
        />
        {review && (
          <SettingsRow
            label={t(
              review === "unlock"
                ? "vault.security.unlock.question"
                : "vault.security.rotate.question",
            )}
            control={
              <div className="flex flex-wrap justify-end gap-2">
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    setReview(null);
                  }}
                >
                  {t("vault.cancel")}
                </Button>
                <Button
                  size="sm"
                  onClick={() => {
                    void apply(review);
                  }}
                >
                  {t(
                    review === "unlock"
                      ? "vault.security.unlock.confirm"
                      : "vault.security.rotate.confirm",
                  )}
                </Button>
              </div>
            }
          />
        )}
        {data.protected_bots.length > 0 && (
          <SettingsRow
            label={t("vault.security.protected")}
            description={
              <span className="wrap-anywhere">
                {data.protected_bots.map(botName).join(" · ")}
              </span>
            }
            control={null}
          />
        )}
      </SettingsGroup>
    </SettingsSection>
  );
  return (
    <SettingsPage
      title={t("vault.title")}
      description={t("vault.description")}
      action={data.locked ? null : emergency}
    >
      {data.locked && security}
      <SettingsSection
        title={t(hasLive ? "vault.items.saved" : "vault.items")}
        id="vault-items"
        href="/settings/vault/items/vault-items"
        action={
          !data.locked && (
            <Button
              size="sm"
              disabled={busy}
              onClick={(event) => {
                open({ type: "item" }, event.currentTarget);
              }}
            >
              <Plus aria-hidden="true" className="size-4" />
              {t("vault.addItem")}
            </Button>
          )
        }
      >
        {data.items.length > 0 && (
          <SettingsGroup layout="list">
            <VaultSearch
              label={t("vault.items.search")}
              value={query}
              onChange={setQuery}
            >
              <SettingsSelect
                aria-label={t("vault.category")}
                mobileField
                options={categories.map(([value, label]) => ({
                  value,
                  label: t(label),
                }))}
                value={category}
                onValueChange={setCategory}
              />
            </VaultSearch>
          </SettingsGroup>
        )}
        <SettingsGroup>
          {items.length === 0 && (
            <SettingsRow
              label={t(
                data.items.length
                  ? "vault.item.noMatch"
                  : hasLive
                    ? "vault.items.noneSaved"
                    : "vault.item.none",
              )}
              control={
                empty &&
                !data.locked && (
                  <div className="flex flex-wrap justify-end gap-2">
                    {shortcuts}
                  </div>
                )
              }
            />
          )}
          {items.map((item) => {
            const provider = data.providers.find(
              (other) => other.id === item.provider,
            );
            const source = provider
              ? t("vault.items.linked", { provider: provider.name })
              : t("vault.items.builtIn");
            return (
              <SettingsRow
                key={item.id}
                label={item.name}
                description={
                  <div className="wrap-anywhere">
                    {item.origin && <p>{item.origin}</p>}
                    <div className="flex flex-wrap gap-x-3">
                      <span>{source}</span>
                      <span className="text-pretty">
                        {permissions(item, provider)}
                      </span>
                    </div>
                  </div>
                }
                control={edit({ type: "item", entry: item })}
              />
            );
          })}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection
        title={t("vault.providers")}
        id="vault-providers"
        href="/settings/vault/items/vault-providers"
        action={
          !data.locked &&
          data.available.length > 0 && (
            <div className="flex flex-wrap gap-2">
              {!empty && shortcuts}
              <Button
                variant="outline"
                size="sm"
                disabled={busy}
                onClick={(event) => {
                  open({ type: "provider" }, event.currentTarget);
                }}
              >
                {t("vault.addProvider")}
              </Button>
            </div>
          )
        }
      >
        {(!data.available.length || data.providers.length > 0) && (
          <SettingsGroup>
            {!data.providers.length && (
              <SettingsRow
                label={t("vault.providers.none")}
                control={
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    onClick={refresh}
                  >
                    {t("vault.providers.checkAgain")}
                  </Button>
                }
              />
            )}
            {data.providers.map((entry) => {
              const state = data.provider_states[entry.id];
              const status = t(providerStatus[state ?? "unavailable"]);
              const live = !data.locked && liveKinds.includes(entry.kind);
              return (
                <ProviderRow
                  key={entry.id}
                  provider={entry}
                  details={`${providerLabel(entry, nodeNames)} · ${accessSummary(entry.bots)}`}
                  state={state}
                  status={status}
                  returnFocus={returnTo === entry.id}
                  onView={
                    live
                      ? () => {
                          setReview(null);
                          setReturnTo(null);
                          setCatalog({
                            provider: entry,
                            target,
                            generation: 0,
                            saved: false,
                          });
                        }
                      : null
                  }
                  disabled={busy || subject !== null}
                  browse={browse}
                  edit={edit({ type: "provider", entry })}
                />
              );
            })}
          </SettingsGroup>
        )}
      </SettingsSection>
      <SettingsSection
        title={t("vault.trusted")}
        id="vault-trusted-sites"
        href="/settings/vault/items/vault-trusted-sites"
      >
        <SettingsGroup>
          {!trusted.length && (
            <SettingsRow label={t("vault.trusted.none")} control={null} />
          )}
          {trusted.map(({ id, bot, origin, name, source }) => {
            const from = <bdi dir="ltr">{source}</bdi>;
            return (
              <SettingsRow
                key={id}
                label={<bdi className="wrap-anywhere">{name}</bdi>}
                description={
                  <div className="wrap-anywhere">
                    <p>
                      {tx("vault.trusted.at", {
                        site: <bdi dir="ltr">{origin}</bdi>,
                      })}
                    </p>
                    <div className="flex flex-wrap gap-x-3">
                      <span>
                        {source.startsWith("https://")
                          ? tx("vault.trusted.savedFor", { site: from })
                          : tx("vault.trusted.from", { provider: from })}
                      </span>
                      <span>
                        {tx("vault.trusted.bot", {
                          bot: <bdi>{botName(bot)}</bdi>,
                        })}
                      </span>
                    </div>
                  </div>
                }
                control={
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    aria-label={t("vault.trusted.revoke.named", {
                      name,
                      site: origin,
                      bot: botName(bot),
                    })}
                    onClick={() => {
                      void apply({ op: "revoke_trusted_site", id });
                    }}
                  >
                    {t("vault.trusted.revoke")}
                  </Button>
                }
              />
            );
          })}
        </SettingsGroup>
      </SettingsSection>
      {!data.locked && security}
      <SettingsSection
        title={t("vault.activity")}
        id="vault-activity"
        href="/settings/vault/items/vault-activity"
        action={
          <VaultRefresh
            label={t("vault.activity.refresh")}
            disabled={busy}
            onRefresh={refresh}
          />
        }
      >
        <SettingsGroup>
          {!data.activity.length && (
            <SettingsRow label={t("vault.activity.none")} control={null} />
          )}
          {data.activity.slice(0, limit).map((entry, index) => {
            const at = entry.at * 1000;
            return (
              <SettingsRow
                key={index}
                label={
                  <span className="wrap-anywhere">
                    {entry.origin === "desktop"
                      ? t("vault.activity.desktop")
                      : entry.origin || t("vault.title")}
                  </span>
                }
                description={
                  <span className="wrap-anywhere">
                    {botName(entry.bot)} · {day(at)}{" "}
                    <span className="inline-block">{clock(at)}</span>
                  </span>
                }
                control={
                  <span className="text-sm wrap-anywhere">
                    {outcomeLabel(entry.outcome)}
                  </span>
                }
              />
            );
          })}
        </SettingsGroup>
        {limit < data.activity.length && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setLimit(limit + 10);
            }}
          >
            {t("vault.showMore")}
          </Button>
        )}
      </SettingsSection>
      <DialogExit>
        {subject && data.locked && subject.entry ? (
          <ConnectionDialog
            title={t(
              subject.type === "item"
                ? "vault.deleteItem.question"
                : "vault.deleteProvider.question",
            )}
            description={t("vault.delete.permanent")}
            action={null}
            onEscape={undefined}
            returnFocus={opener}
            onClose={() => {
              if (!busy) setSubject(null);
            }}
          >
            <p className="text-sm wrap-anywhere">
              {t(
                subject.type === "item"
                  ? "vault.deleteItem.detail"
                  : "vault.deleteProvider.detail",
                { name: subject.entry.name },
              )}
            </p>
            <div className="flex justify-end gap-2">
              <Button
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={() => {
                  setSubject(null);
                }}
              >
                {t("vault.keep")}
              </Button>
              <Button
                size="sm"
                variant="destructive"
                disabled={busy}
                onClick={() => {
                  if (subject.entry)
                    void apply({
                      op: `delete_${subject.type}`,
                      id: subject.entry.id,
                    });
                }}
              >
                {t(
                  subject.type === "item"
                    ? "vault.deleteItem"
                    : "vault.deleteProvider",
                )}
              </Button>
            </div>
          </ConnectionDialog>
        ) : null}
      </DialogExit>
      {subject && !data.locked && (
        <VaultEditor
          subject={subject}
          data={data}
          bots={botNames}
          nodes={nodeNames}
          returnFocus={opener}
          onLock={lock}
          onClose={() => {
            setSubject(null);
          }}
          onSave={async (change, signal) => {
            try {
              const next = await vaultOverview(engineKey, change, signal);
              if (signal.aborted) return;
              if (change.op === "save_item") {
                setCategory("all");
                setQuery("");
              }
              setData(next);
              setSubject(null);
            } catch (error) {
              if (signal.aborted) return;
              if (
                error instanceof VaultError &&
                [401, 403].includes(error.status)
              ) {
                refresh();
                return;
              }
              throw error;
            }
          }}
        />
      )}
    </SettingsPage>
  );
}
