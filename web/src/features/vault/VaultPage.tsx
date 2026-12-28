import { ChevronLeft, Plus } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";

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
import { botLabels, displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { Problem } from "../settings/Problem";
import {
  browseProvider,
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
import { kinds, liveKinds, providerName } from "./schema";
import { providerLabel, VaultEditor, type Subject } from "./VaultEditor";

function botCount(count: number) {
  return count
    ? `${String(count)}\u00a0${count === 1 ? "bot" : "bots"}`
    : "No bot access";
}

function permissions(item: Item, provider: Provider | undefined) {
  if (!item.origin) return botCount(0);
  const inherited = provider?.kind === "op";
  const count = inherited
    ? provider.bots.length
    : provider
      ? item.bots.filter((id) => provider.bots.includes(id)).length
      : item.bots.length;
  if (!count) return botCount(0);
  const policy = inherited
    ? "Automatic via\u00a01Password"
    : item.approval === "ask"
      ? "Ask\u00a0each\u00a0time"
      : "Automatic";
  const expiry =
    item.expires_at === null
      ? ""
      : `\u00a0· Until ${new Date(item.expires_at * 1000).toLocaleString()}`;
  return `${botCount(count)}\u00a0· ${policy}${expiry}`;
}

const providerStatus = {
  ready: "Last check OK",
  failed: "Last check failed",
  untested: "Untested",
  offline: "Node offline",
  unavailable: "Reader unavailable",
};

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

const categories = [
  { value: "all", label: "All items" },
  { value: "local", label: "Built-in Vault" },
  { value: "linked", label: "Provider links" },
  ...Object.entries({ ...kinds, password: "Logins" }).map(([value, label]) => ({
    value,
    label,
  })),
];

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
  const [failure, setFailure] = useState<string | null>(null);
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
    let timer: number;
    async function check() {
      try {
        const next = await vaultOverview(engineKey, undefined, signal);
        if (signal.aborted) return;
        if (
          next.epoch === epoch &&
          next.locked === locked &&
          (!catalog || currentProvider(next, catalog.provider))
        ) {
          timer = window.setTimeout(() => {
            void check();
          }, 3000);
          return;
        }
        setData(next);
      } catch {
        if (signal.aborted) return;
        setData(null);
        setReload((current) => current + 1);
      }
      setSubject(null);
      setCatalog(null);
      setQuery("");
    }
    void check();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [engineKey, epoch, locked, subject, catalog]);
  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    void vaultOverview(engineKey, undefined, signal).then(
      (next) => {
        if (!signal.aborted) setData(next);
      },
      (error: unknown) => {
        if (!signal.aborted)
          setFailure(
            error instanceof VaultError && error.status === 403
              ? "Vault requires a paired device. Outside the local network, use HTTPS."
              : "Could not load Vault. Check your connection.",
          );
      },
    );
    return () => {
      controller.abort();
    };
  }, [engineKey, reload]);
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
            ? "Revocation not confirmed. Refresh to check."
            : "Deletion not confirmed. Refresh to check."
          : op === "lock"
            ? "Lock not confirmed. Lock again or refresh."
            : "Change not confirmed. Refresh to check.",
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
      Lock now
    </Button>
  );
  if (!data)
    return (
      <SettingsPage title="Vault" action={failure ? emergency : null}>
        <SettingsSection busy={!failure}>
          {failure ? (
            <Problem onRetry={refresh}>{failure}</Problem>
          ) : (
            <SettingsGroup>
              <SettingsRow
                label={busy ? "Locking…" : "Loading…"}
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
        title="Vault"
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
              Back to Vault
            </Button>
            <p className="min-w-0 text-sm wrap-anywhere text-muted-foreground">
              Connection: <bdi className="text-foreground">{provider.name}</bdi>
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
  const deleteOnly = (next: Subject) =>
    data.locked ||
    (next.type === "item" &&
      data.providers.some(
        (other) => other.kind === "op" && other.id === next.entry?.provider,
      ));
  const edit = (next: Subject) => {
    if (
      data.locked &&
      next.type === "provider" &&
      data.items.some((item) => item.provider === next.entry?.id)
    )
      return <span className="text-sm text-muted-foreground">In use</span>;
    const action = deleteOnly(next) ? "Delete" : "Edit";
    return (
      <Button
        variant="outline"
        size="sm"
        aria-label={`${action} ${next.entry?.name ?? next.type}`}
        disabled={busy}
        onClick={(event) => {
          open(next, event.currentTarget);
        }}
      >
        {action}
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
          Connect {providerName(kind)}
        </Button>
      );
    });
  const security = (
    <SettingsSection
      title="Vault security"
      id="vault-security"
      href="/settings/vault/items/vault-security"
      action={
        <VaultRefresh label="Refresh" disabled={busy} onRefresh={refresh} />
      }
    >
      <SettingsGroup>
        <SettingsRow
          label={
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>
                {data.locked ? "Locked" : "Unlocked"} · Key v{data.key_version}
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
                  {busy ? "Updating…" : data.locked ? "Unlock" : "Rotate key"}
                </Button>
              )}
            </div>
          }
          description={
            data.locked
              ? "Secure forms, saves and protected browsers are blocked."
              : "Locking blocks secure forms, saves and protected browsers. It won’t end site sessions or undo fills or submissions."
          }
          control={null}
        />
        {review && (
          <SettingsRow
            label={
              review === "unlock" ? "Unlock Vault?" : "Rotate encryption key?"
            }
            description={
              review === "unlock"
                ? "Restores access to protected browsers and lets bots fill or submit values under existing grants. Site scripts can read values filled on the page."
                : "Re-encrypt saved values and provider credentials. Website passwords, the engine secret and backups stay unchanged."
            }
            control={
              <div className="flex flex-wrap justify-end gap-2">
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    setReview(null);
                  }}
                >
                  Cancel
                </Button>
                <Button
                  size="sm"
                  onClick={() => {
                    void apply(review);
                  }}
                >
                  {review === "unlock" ? "Confirm unlock" : "Confirm rotation"}
                </Button>
              </div>
            }
          />
        )}
        {data.protected_bots.length > 0 && (
          <SettingsRow
            label="Protected default browsers"
            description={
              <>
                <p className="wrap-anywhere">
                  {data.protected_bots
                    .map((id) => botNames.get(id) ?? `Bot ${String(id)}`)
                    .join(" · ")}
                </p>
                <p>
                  Private direct chats and eligible schedules only. Auto can act
                  as you on signed-in sites and fill or submit authorized logins
                  without asking. Site scripts can read values filled on the
                  page. Manual asks per action.
                </p>
              </>
            }
            control={null}
          />
        )}
      </SettingsGroup>
    </SettingsSection>
  );
  return (
    <SettingsPage title="Vault" action={data.locked ? null : emergency}>
      {data.locked && security}
      <SettingsSection
        title={hasLive ? "Saved items" : "Items"}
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
              Add item
            </Button>
          )
        }
      >
        {data.items.length > 0 && (
          <SettingsGroup layout="list">
            <VaultSearch label="Search Vault" value={query} onChange={setQuery}>
              <SettingsSelect
                aria-label="Item category"
                mobileField
                options={categories}
                value={category}
                onValueChange={setCategory}
              />
            </VaultSearch>
          </SettingsGroup>
        )}
        <SettingsGroup>
          {items.length === 0 && (
            <SettingsRow
              label={
                data.items.length
                  ? "No matching items"
                  : hasLive
                    ? "No saved items"
                    : "No items"
              }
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
            const source = provider ? `Linked · ${provider.name}` : "Built-in";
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
        title="Vault providers"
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
                Add provider
              </Button>
            </div>
          )
        }
      >
        {(!data.available.length || data.providers.length > 0) && (
          <SettingsGroup>
            {!data.providers.length && (
              <SettingsRow
                label="No providers available"
                control={
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    onClick={refresh}
                  >
                    Check again
                  </Button>
                }
              />
            )}
            {data.providers.map((entry) => {
              const state = data.provider_states[entry.id];
              const status = providerStatus[state ?? "unavailable"];
              const live = !data.locked && liveKinds.includes(entry.kind);
              return (
                <ProviderRow
                  key={entry.id}
                  provider={entry}
                  details={`${providerLabel(entry, nodeNames)} · ${botCount(entry.bots.length)}`}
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
        title="Trusted sites"
        id="vault-trusted-sites"
        href="/settings/vault/items/vault-trusted-sites"
        description={
          trusted.length
            ? "With Computer use on Auto, the listed bot can use the login at the trusted site without asking, including passwords and one-time codes. Revoking won’t end site sessions."
            : undefined
        }
      >
        <SettingsGroup>
          {!trusted.length && (
            <SettingsRow label="No trusted sites" control={null} />
          )}
          {trusted.map(({ id, bot, origin, name, source }) => {
            const botName = botNames.get(bot) ?? `Bot ${String(bot)}`;
            const saved = source.startsWith("https://");
            return (
              <SettingsRow
                key={id}
                label={<bdi className="wrap-anywhere">{name}</bdi>}
                description={
                  <div className="wrap-anywhere">
                    <p>
                      Trusted at <bdi dir="ltr">{origin}</bdi>
                    </p>
                    <div className="flex flex-wrap gap-x-3">
                      <span>
                        {saved ? "Saved for" : "From"}{" "}
                        <bdi dir="ltr">{source}</bdi>
                      </span>
                      <span>
                        Bot: <bdi>{botName}</bdi>
                      </span>
                    </div>
                  </div>
                }
                control={
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    aria-label={`Revoke ${name} at ${origin} for ${botName}`}
                    onClick={() => {
                      void apply({ op: "revoke_trusted_site", id });
                    }}
                  >
                    Revoke
                  </Button>
                }
              />
            );
          })}
        </SettingsGroup>
      </SettingsSection>
      {!data.locked && security}
      <SettingsSection
        title="Vault activity"
        id="vault-activity"
        href="/settings/vault/items/vault-activity"
        action={
          <VaultRefresh
            label="Refresh activity"
            disabled={busy}
            onRefresh={refresh}
          />
        }
      >
        <SettingsGroup>
          {!data.activity.length && (
            <SettingsRow label="No recent activity" control={null} />
          )}
          {data.activity.slice(0, limit).map((entry, index) => {
            const at = new Date(entry.at * 1000);
            return (
              <SettingsRow
                key={index}
                label={
                  <span className="wrap-anywhere">
                    {entry.origin || "Vault"}
                  </span>
                }
                description={
                  <span className="wrap-anywhere">
                    {botNames.get(entry.bot) ?? `Bot ${String(entry.bot)}`} ·{" "}
                    {at.toLocaleDateString()}{" "}
                    <span className="inline-block">
                      {at.toLocaleTimeString()}
                    </span>
                  </span>
                }
                control={
                  <span className="text-sm wrap-anywhere">
                    {entry.outcome.charAt(0).toUpperCase() +
                      entry.outcome.slice(1).replaceAll("_", " ")}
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
            Show more
          </Button>
        )}
      </SettingsSection>
      {subject && deleteOnly(subject) && subject.entry && (
      <DialogExit>
        {subject && data.locked && subject.entry ? (
          <ConnectionDialog
            title={`Delete ${subject.type}?`}
            description="Deletion is permanent."
            action={null}
            onEscape={undefined}
            returnFocus={opener}
            onClose={() => {
              if (!busy) setSubject(null);
            }}
          >
            <p className="text-sm wrap-anywhere">
              Permanently remove “{subject.entry.name}” from Vault. Site
              sessions and provider data stay intact.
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
                Keep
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
                Delete {subject.type}
              </Button>
            </div>
          </ConnectionDialog>
        ) : null}
      </DialogExit>
      {subject && !data.locked && (
      {subject && !deleteOnly(subject) && (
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
