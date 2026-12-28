import { Plus } from "lucide-react";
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
  VaultError,
  vaultOverview,
  type Change,
  type ControlAction,
  type Item,
  type VaultOverview,
} from "./api";
import { approveRequest, passkeyStatus } from "./Passkey";
import { PasskeySettings } from "./PasskeySettings";
import { kinds } from "./schema";
import { providerLabel, VaultEditor, type Subject } from "./VaultEditor";

/** Verification only needs the public grant; never spread a write into it. */
function grantFor(change: Change, subject: Subject) {
  if (change.op === "save_item" && change.item.approval === "auto")
    return { item: change.item };
  if (change.op === "save_provider" && subject.type === "provider") {
    const previous = subject.entry;
    if (
      previous &&
      change.provider.bots.some((id) => !previous.bots.includes(id))
    )
      return { provider: change.provider };
  }
  return null;
}

function permissions(item: Item, allowed: number[] | undefined) {
  const count = allowed
    ? item.bots.filter((id) => allowed.includes(id)).length
    : item.bots.length;
  if (!count) return "No bot access";
  const policy = item.approval === "ask" ? "Ask each time" : "Automatic";
  const expiry =
    item.expires_at === null
      ? ""
      : ` · Until ${new Date(item.expires_at * 1000).toLocaleString()}`;
  return `${String(count)} ${count === 1 ? "bot" : "bots"} · ${policy}${expiry}`;
}

const providerStatus = {
  ready: "Last lookup succeeded",
  failed: "Last lookup failed",
  untested: "Not tested",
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
  // also checks this epoch on writes, including during a passkey ceremony.
  useEffect(() => {
    if (!subject) return;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: number;
    async function check() {
      try {
        const next = await passkeyStatus(engineKey, signal);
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
              ? "Vault requires a paired device over HTTPS or loopback."
              : "Could not load Vault. Check your connection and try again.",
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
        const epoch = data.epoch;
        const passkey = await approveRequest(
          engineKey,
          { op: "approve_control", action: op, epoch },
          signal,
        );
        signal.throwIfAborted();
        const change = { op, epoch, passkey };
        next = await vaultOverview(engineKey, change, signal);
      }
      if (!signal.aborted) setData(next);
    } catch {
      if (signal.aborted) return;
      setData(null);
      setFailure(
        typeof op === "object"
          ? "Could not confirm deletion. Refresh Vault to check the entry."
          : op === "lock"
            ? "Lock not confirmed. Retry now or refresh to check Vault."
            : "Could not confirm the change. Refresh Vault and check your connection and passkey.",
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
                label={busy ? "Locking Vault…" : "Loading Vault…"}
                control={null}
              />
            </SettingsGroup>
          )}
        </SettingsSection>
      </SettingsPage>
    );

  const botNames = botLabels(bots);
  const nodeNames = displayLabels(nodes, nodeLabel);
  const open = (next: Subject, button: HTMLElement) => {
    opener.current = button;
    setReview(null);
    setSubject(next);
  };
  const edit = (next: Subject) => {
    if (
      data.locked &&
      next.type === "provider" &&
      data.items.some((item) => item.provider === next.entry?.id)
    )
      return <span className="text-sm text-muted-foreground">In use</span>;
    const action = data.locked ? "Delete" : "Edit";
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
  return (
    <SettingsPage
      title="Vault"
      description="Store secrets on the engine or link individual fields from a provider. Bots can request a fill, never read the values."
      action={data.locked ? null : emergency}
    >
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
            label={`${data.locked ? "Locked" : "Unlocked"} · Key version ${String(data.key_version)}`}
            description={
              data.locked
                ? "Secure forms, saves and protected default browsers are blocked across this workspace, even after restart. Locking does not hide metadata or sign out websites. You can still delete entries."
                : "Lock to stop new secure forms, saves and protected browser use. This won’t sign out websites or recall submissions already sent."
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
                  {busy ? "Verifying…" : data.locked ? "Unlock" : "Rotate key"}
                </Button>
              )
            }
          />
          {review && (
            <SettingsRow
              label={
                review === "unlock"
                  ? "Resume Vault access?"
                  : "Rotate the Vault encryption key?"
              }
              description={
                <>
                  {review === "unlock"
                    ? "Existing grants, including automatic fills, and protected browser access will resume."
                    : "Re-encrypt saved values and provider credentials. This does not change website passwords, the engine secret or existing backups."}{" "}
                  Verify with your croffle passkey if enrolled.
                </>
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
                    {review === "unlock"
                      ? "Confirm unlock"
                      : "Confirm rotation"}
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
                    Secure forms and taking control can leave sites signed in.
                    Older browsers are protected as a precaution. When unlocked,
                    bots can use these browsers only in your private chats and
                    on eligible schedules. Computer use on Auto lets them act as
                    you without asking. Manual asks for each browser action.
                  </p>
                </>
              }
              control={null}
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection
        title="Items"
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
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <LiveSearchInput
                className="flex-1 basis-1/2"
                aria-label="Search Vault"
                placeholder="Search names or websites"
                value={query}
                onChange={(event) => {
                  setQuery(event.target.value);
                }}
              />
              <SettingsSelect
                aria-label="Item category"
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
              label={data.items.length ? "No matching items" : "No items yet"}
              description={
                data.items.length
                  ? "Change the category or search."
                  : "Add a login, key, file or custom item. You choose which bots can use it."
              }
              control={null}
            />
          )}
          {items.map((item) => {
            const provider = data.providers.find(
              (other) => other.id === item.provider,
            );
            const source = provider
              ? `References only · ${provider.name}`
              : "Built-in Vault";
            return (
              <SettingsRow
                key={item.id}
                label={item.name}
                description={
                  <div className="wrap-anywhere">
                    <p>
                      {item.origin || "Storage only"} · {source}
                    </p>
                    <p>{permissions(item, provider?.bots)}</p>
                  </div>
                }
                control={edit({ type: "item", entry: item })}
              />
            );
          })}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection
        title="Item templates"
        id="vault-templates"
        href="/settings/vault/items/vault-templates"
        description="Reuse a set of fields without saving any values. Changing a template leaves existing items alone."
        action={
          !data.locked && (
            <Button
              variant="outline"
              size="sm"
              onClick={(event) => {
                open({ type: "template" }, event.currentTarget);
              }}
              disabled={busy}
            >
              Add template
            </Button>
          )
        }
      >
        {data.templates.length > 0 && (
          <SettingsGroup>
            {data.templates.map((entry) => (
              <SettingsRow
                key={entry.id}
                label={entry.name}
                description={
                  <span className="wrap-anywhere">
                    {entry.fields.map((field) => field.label).join(" · ")}
                  </span>
                }
                control={edit({ type: "template", entry })}
              />
            ))}
          </SettingsGroup>
        )}
      </SettingsSection>
      <SettingsSection
        title="Vault providers"
        id="vault-providers"
        href="/settings/vault/items/vault-providers"
        description="Link individual fields by reference. Status reflects reader availability or the last lookup, not a live sign-in check. No importing, syncing or caching."
        action={
          !data.locked && (
            <Button
              variant="outline"
              size="sm"
              disabled={busy || data.available.length === 0}
              onClick={(event) => {
                open({ type: "provider" }, event.currentTarget);
              }}
            >
              Add provider
            </Button>
          )
        }
      >
        <SettingsGroup>
          {!data.available.length && (
            <SettingsRow
              label="No providers available"
              description="Ask the operator to enable a provider on the engine or a trusted node. Nodes need HTTPS, MCP access and an online connection. Refresh to check again."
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
          {data.providers.map((entry) => (
            <SettingsRow
              key={entry.id}
              label={entry.name}
              description={
                <span className="wrap-anywhere">
                  {providerLabel(entry, nodeNames)} ·{" "}
                  {
                    providerStatus[
                      data.provider_states[entry.id] ?? "unavailable"
                    ]
                  }{" "}
                  ·{" "}
                  {entry.bots.length
                    ? `${String(entry.bots.length)} allowed`
                    : "No bot access"}
                </span>
              }
              control={edit({ type: "provider", entry })}
            />
          ))}
        </SettingsGroup>
      </SettingsSection>
      {!data.locked && <PasskeySettings engineKey={engineKey} />}
      <SettingsSection
        title="Vault activity"
        id="vault-activity"
        href="/settings/vault/items/vault-activity"
        description="Recent use on this workspace, without field values."
        action={
          <Button size="sm" variant="ghost" disabled={busy} onClick={refresh}>
            Refresh activity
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
          {limit < data.activity.length && (
            <SettingsRow
              label="Older activity"
              control={
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setLimit(limit + 10);
                  }}
                >
                  Show more
                </Button>
              }
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      {subject && data.locked && subject.entry && (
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
            Delete “{subject.entry.name}” from Vault? This cannot be undone. It
            won’t sign out websites or delete anything at a provider.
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
      {subject && !data.locked && (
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
              const grant = grantFor(change, subject);
              const passkey = grant
                ? await approveRequest(
                    engineKey,
                    { op: "approve_grant", epoch: data.epoch, ...grant },
                    signal,
                  )
                : undefined;
              signal.throwIfAborted();
              const approved = passkey ? { ...change, passkey } : change;
              const next = await vaultOverview(engineKey, approved, signal);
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
