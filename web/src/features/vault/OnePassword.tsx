import { ChevronRight } from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";

import {
  Button,
  cn,
  LiveSearchInput,
  SettingsGroup,
  SettingsSection,
} from "../../ui";
import { Problem } from "../settings/Problem";
import type {
  BrowseProvider,
  CatalogEntry,
  CatalogField,
  Provider,
  VaultOverview,
} from "./api";

type ReaderState = VaultOverview["provider_states"][string] | undefined;

function offline(state: ReaderState) {
  return !state || state === "offline" || state === "unavailable";
}

export function OnePasswordActions({
  provider,
  browse,
  state,
  status,
  disabled,
}: {
  provider: Provider;
  browse: BrowseProvider;
  state: ReaderState;
  status: string;
  disabled: boolean;
}) {
  const [testing, setTesting] = useState(false);
  const [outcome, setOutcome] = useState<"ready" | "failed" | null>(null);
  const request = useRef<AbortController | null>(null);
  useLayoutEffect(
    () => () => {
      request.current?.abort();
    },
    [provider, disabled],
  );
  const test = async () => {
    const controller = new AbortController();
    request.current = controller;
    setTesting(true);
    setOutcome(null);
    try {
      await browse(provider.id, { action: "test" }, controller.signal);
      if (!controller.signal.aborted) setOutcome("ready");
    } catch {
      if (!controller.signal.aborted) setOutcome("failed");
    } finally {
      if (request.current === controller) {
        request.current = null;
        setTesting(false);
      }
    }
  };
  if (testing)
    return (
      <>
        <span role="status" className="text-sm text-muted-foreground">
          Testing…
        </span>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            request.current?.abort();
            request.current = null;
            setTesting(false);
          }}
        >
          Cancel test
        </Button>
      </>
    );
  return (
    <>
      {outcome === "failed" && state === outcome ? (
        <Problem>
          Connection failed. Check the service account and reader.
        </Problem>
      ) : (
        <span role="status" className="text-sm text-muted-foreground">
          {outcome === "ready" && state === outcome
            ? "Connection successful"
            : status}
        </span>
      )}
      <Button
        size="sm"
        variant="outline"
        disabled={disabled || offline(state)}
        onClick={() => {
          void test();
        }}
      >
        Test connection
      </Button>
    </>
  );
}

interface Batch {
  provider: Provider;
  vault: CatalogEntry;
  items: CatalogEntry[];
}

interface Inventory {
  providers: Provider[];
  batches: Batch[];
  loading: boolean;
  failed: boolean;
}

/** Share the request limit across connections and the vaults they discover. */
function loadInventory(
  { providers, provider_states }: VaultOverview,
  browse: BrowseProvider,
  signal: AbortSignal,
  publish: (result: Inventory) => void,
) {
  const pending: { provider: Provider; vault?: CatalogEntry }[] = [];
  let failed = false;
  for (const provider of providers) {
    if (provider.kind !== "op") continue;
    if (offline(provider_states[provider.id])) failed = true;
    else pending.push({ provider });
  }
  let active = 0;
  let index = 0;
  let batches: Batch[] = [];
  async function load(provider: Provider, vault?: CatalogEntry) {
    try {
      const page = await browse(
        provider.id,
        vault ? { action: "items", vault: vault.id } : { action: "vaults" },
        signal,
      );
      if (signal.aborted) return;
      if (page.action === "vaults") {
        for (const entry of page.entries)
          pending.push({ provider, vault: entry });
      } else if (page.action === "items" && vault && page.entries.length) {
        batches = [...batches, { provider, vault, items: page.entries }];
      }
    } catch {
      if (signal.aborted) return;
      failed = true;
    }
    active--;
    dispatch();
  }
  function dispatch() {
    while (active < 4) {
      const next = pending[index];
      if (!next) break;
      index++;
      active++;
      void load(next.provider, next.vault);
    }
    publish({ providers, batches, loading: active > 0, failed });
  }
  dispatch();
}

function Fields({
  browse,
  provider,
  vault,
  item,
}: {
  browse: BrowseProvider;
  provider: string;
  vault: string;
  item: string;
}) {
  const [fields, setFields] = useState<CatalogField[] | "failed" | null>(null);
  const load = useEffectEvent(async (signal: AbortSignal) => {
    try {
      const page = await browse(
        provider,
        { action: "fields", vault, item },
        signal,
      );
      if (!signal.aborted && page.action === "fields") setFields(page.entries);
    } catch {
      if (!signal.aborted) setFields("failed");
    }
  });
  useLayoutEffect(() => {
    const controller = new AbortController();
    queueMicrotask(() => {
      if (!controller.signal.aborted) void load(controller.signal);
    });
    return () => {
      controller.abort();
    };
  }, [provider, vault, item]);
  if (fields === "failed") return <Problem>Could not load fields.</Problem>;
  if (!fields?.length)
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {fields ? "No fields" : "Loading fields…"}
      </p>
    );
  return (
    <dl className="flex min-w-0 flex-col gap-1 text-sm">
      {fields.map(({ id, label, kind }) => (
        <div key={id} className="flex flex-wrap justify-between gap-x-2">
          <dt className="min-w-0 wrap-anywhere">{label}</dt>
          <dd className="text-muted-foreground">{kind}</dd>
        </div>
      ))}
    </dl>
  );
}

export function OnePasswordItems({
  data,
  browse,
  paused,
  disabled,
  onRefresh,
}: {
  data: VaultOverview;
  browse: BrowseProvider;
  paused: boolean;
  disabled: boolean;
  onRefresh: () => void;
}) {
  const [result, setResult] = useState<Inventory | null>(null);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(40);
  const [expanded, setExpanded] = useState<string | null>(null);
  const load = useEffectEvent((signal: AbortSignal) => {
    loadInventory(data, browse, signal, setResult);
  });
  // A new overview replaces providers. Recording a reader's status does not.
  useLayoutEffect(() => {
    if (paused) return;
    const controller = new AbortController();
    queueMicrotask(() => {
      if (!controller.signal.aborted) load(controller.signal);
    });
    return () => {
      controller.abort();
    };
  }, [data.providers, paused]);

  const inventory = result?.providers === data.providers ? result : null;
  const loading = !paused && (!inventory || inventory.loading);
  const failed = paused || inventory?.failed === true;
  const term = query.trim().toLocaleLowerCase();
  const rows = [];
  let more = false;
  for (const { provider, vault, items } of inventory?.batches ?? []) {
    const source = `${provider.name} · ${vault.label}`;
    const all = !term || source.toLocaleLowerCase().includes(term);
    for (const item of items) {
      if (!all && !item.label.toLocaleLowerCase().includes(term)) continue;
      if (rows.length === limit) {
        more = true;
        break;
      }
      const key = `${provider.id}:${vault.id}:${item.id}`;
      const open = expanded === key;
      rows.push(
        <div key={key} className="flex min-w-0 flex-col gap-1 px-2 py-1">
          <Button
            variant="ghost"
            aria-expanded={open}
            aria-label={item.label}
            className="
              min-w-0 justify-between px-2 py-1 text-left whitespace-normal
              text-foreground
            "
            onClick={() => {
              setExpanded(open ? null : key);
            }}
          >
            <span className="flex min-w-0 flex-col wrap-anywhere">
              <bdi className="font-medium">{item.label}</bdi>
              <span className="text-sm text-muted-foreground">{source}</span>
            </span>
            <ChevronRight
              aria-hidden="true"
              className={cn("size-4 shrink-0", open && "rotate-90")}
            />
          </Button>
          {open && (
            <Fields
              browse={browse}
              provider={provider.id}
              vault={vault.id}
              item={item.id}
            />
          )}
        </div>,
      );
    }
    if (more) break;
  }
  return (
    <SettingsSection
      title="1Password items"
      action={
        <Button
          size="sm"
          variant="ghost"
          aria-label="Refresh 1Password"
          disabled={disabled}
          onClick={onRefresh}
        >
          Refresh
        </Button>
      }
    >
      <LiveSearchInput
        className="vault-fields"
        aria-label="Search 1Password items"
        placeholder="Item, vault or connection"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setExpanded(null);
          setLimit(40);
        }}
      />
      {(failed || loading || !rows.length) && (
        <SettingsGroup layout="list">
          {failed && <Problem>Could not load all items.</Problem>}
          {loading && (
            <p role="status" className="text-sm text-muted-foreground">
              Loading…
            </p>
          )}
          {!loading && !failed && (
            <p role="status" className="text-sm text-muted-foreground">
              {term ? "No matching items" : "No items"}
            </p>
          )}
        </SettingsGroup>
      )}
      {rows.length > 0 && <SettingsGroup>{rows}</SettingsGroup>}
      {more && (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            setLimit(limit + 40);
          }}
        >
          Show more
        </Button>
      )}
    </SettingsSection>
  );
}
