import { Plus, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import {
  Button,
  LiveSearchInput,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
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
import { LiveProviderActions, LiveProviderItems } from "./LiveProviders";
import { kinds, liveKinds, providerName } from "./schema";
import { providerLabel, VaultEditor, type Subject } from "./VaultEditor";

function botCount(count: number) {
  return count
    ? `${String(count)} ${count === 1 ? "bot" : "bots"}`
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
    ? "Automatic via 1Password"
    : item.approval === "ask"
      ? "Ask each time"
      : "Automatic";
  const expiry =
    item.expires_at === null
      ? ""
      : ` · Until ${new Date(item.expires_at * 1000).toLocaleString()}`;
  return `${botCount(count)} · ${policy}${expiry}`;
}

const providerStatus = {
  ready: "Last check OK",
  failed: "Last check failed",
  untested: "Untested",
  offline: "Node offline",
  unavailable: "Reader unavailable",
};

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
  const [catalogPaused, setCatalogPaused] = useState(false);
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
  // A lock followed by an unlock still invalidates this editor. The engine
  // also checks this epoch on writes and provider requests.
  useEffect(() => {
    if (!subject) return;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number;
    async function check() {
      try {
        const next = await vaultOverview(engineKey, undefined, signal);
        if (signal.aborted) return;
        if (next.epoch === epoch && next.locked === locked) {
          timer = window.setTimeout(() => {
            void check();
          }, 3000);
          return;
        }
      } catch {
        if (signal.aborted) return;
      }
      setSubject(null);
      setQuery("");
      setData(null);
      setReload((current) => current + 1);
    }
    void check();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [engineKey, epoch, locked, subject]);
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
    setCatalogPaused(false);
    setData(null);
    setReload((current) => current + 1);
  };
  const apply = async (
    op: ControlAction | "lock" | Extract<Change, { id: string }>,
  ) => {
    if (op !== "lock" && control.current) return;
    control.current?.abort();
    const controller = new AbortController();
    const { signal } = controller;
    control.current = controller;
    setSubject(null);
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
      if (!signal.aborted) {
        setCatalogPaused(false);
        setData(next);
      }
    } catch {
      if (signal.aborted) return;
      setData(null);
      setFailure(
        typeof op === "object"
          ? "Deletion not confirmed. Refresh to check."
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
  const emergency = (
    <Button
      size="sm"
      variant="destructive"
      onClick={() => {
        void apply("lock");
      }}
    >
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
          // Recheck the lock, but don't loop if the new overview is still
          // unlocked and the reader continues rejecting catalog requests.
          refresh();
          setCatalogPaused(true);
        } else record("failed");
      }
      throw error;
    }
  };
  const botNames = botLabels(bots);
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
        <Button variant="ghost" size="sm" disabled={busy} onClick={refresh}>
          Refresh
        </Button>
      }
    >
      <SettingsGroup>
        <SettingsRow
          label={`${data.locked ? "Locked" : "Unlocked"} · Key v${String(data.key_version)}`}
          description={
            data.locked
              ? "Secure forms, saves and protected browsers are blocked."
              : "Locking blocks secure forms, saves and protected browsers. It won’t end site sessions or undo submissions."
          }
          control={
            review ? null : (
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
            )
          }
        />
        {review && (
          <SettingsRow
            label={
              review === "unlock" ? "Unlock Vault?" : "Rotate encryption key?"
            }
            description={
              review === "unlock"
                ? "Grants, automatic fills and protected browser access resume."
                : "Re-encrypt saved values and provider credentials. Website passwords, the engine secret and backups stay unchanged."
            }
            control={
              <>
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
              </>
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
                  Private chats and eligible schedules only. Auto can act as you
                  on signed-in sites. Manual asks per action.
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
      {hasLive && !data.locked && (
        <LiveProviderItems
          key={data.epoch}
          data={data}
          connected={connected}
          browse={browse}
          paused={catalogPaused}
          disabled={busy}
          onRefresh={refresh}
        />
      )}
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
            <div
              className="
                relative flex min-w-0 items-stretch rounded-lg
                vault-item-filters bg-input
              "
            >
              <LiveSearchInput
                className="
                  flex-1 bg-transparent pr-1 pl-8
                  focus-visible:relative
                "
                aria-label="Search Vault"
                placeholder="Search"
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                }}
              />
              <Search
                aria-hidden="true"
                className="
                  pointer-events-none absolute left-2 size-4 self-center
                  text-muted-foreground
                "
              />
              <SettingsSelect
                aria-label="Item category"
                mobileField
                options={categories}
                value={category}
                onValueChange={setCategory}
              />
            </div>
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
                  <span className="wrap-anywhere">
                    {item.origin && <>{item.origin} · </>}
                    {source} · <span>{permissions(item, provider)}</span>
                  </span>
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
              const canTest = !data.locked && liveKinds.includes(entry.kind);
              return (
                <SettingsRow
                  key={entry.id}
                  label={entry.name}
                  description={
                    <span className="wrap-anywhere">
                      {providerLabel(entry, nodeNames)} ·{" "}
                      {botCount(entry.bots.length)}
                      {!canTest && ` · ${status}`}
                    </span>
                  }
                  control={
                    <div
                      className="
                        flex min-w-0 flex-wrap items-center justify-end gap-2
                      "
                    >
                      {canTest && (
                        <LiveProviderActions
                          provider={entry}
                          state={state}
                          status={status}
                          disabled={busy || subject !== null}
                          browse={browse}
                        />
                      )}
                      {edit({ type: "provider", entry })}
                    </div>
                  }
                />
              );
            })}
          </SettingsGroup>
        )}
      </SettingsSection>
      {!data.locked && security}
      <SettingsSection
        title="Vault activity"
        id="vault-activity"
        href="/settings/vault/items/vault-activity"
        action={
          <Button
            size="sm"
            variant="ghost"
            aria-label="Refresh activity"
            disabled={busy}
            onClick={refresh}
          >
            Refresh
          </Button>
        }
      >
        <SettingsGroup>
          {!data.activity.length && (
            <SettingsRow label="No recent activity" control={null} />
          )}
          {data.activity.slice(0, limit).map((entry, index) => (
            <SettingsRow
              key={index}
              label={
                <span className="wrap-anywhere">{entry.origin || "Vault"}</span>
              }
              description={`${botNames.get(entry.bot) ?? `Bot ${String(entry.bot)}`} · ${new Date(entry.at * 1000).toLocaleString()}`}
              control={
                <span className="text-sm wrap-anywhere">
                  {entry.outcome.replaceAll("_", " ")}
                </span>
              }
            />
          ))}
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
            Permanently remove “{subject.entry.name}” from Vault. Site sessions
            and provider data stay intact.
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
      )}
      {subject && !deleteOnly(subject) && (
        <VaultEditor
          subject={subject}
          data={data}
          bots={botNames}
          nodes={nodeNames}
          returnFocus={opener}
          onLock={() => {
            void apply("lock");
          }}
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
              setCatalogPaused(false);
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
