import {
  ChevronRight,
  EyeOff,
  File,
  KeyRound,
  Link,
  Lock,
  Mail,
  RefreshCw,
  Search,
  Timer,
  Type,
  UserRound,
} from "lucide-react";
import {
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  Button,
  cn,
  LiveSearchInput,
  SettingsGroup,
  SettingsRow,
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
import { kinds, liveKinds, providerName } from "./schema";

type ReaderState = VaultOverview["provider_states"][string] | undefined;

function offline(state: ReaderState) {
  return !state || state === "offline" || state === "unavailable";
}

export function VaultSearch({
  label,
  value,
  onChange,
  children,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children?: ReactNode;
}) {
  return (
    <div
      className="
        relative flex min-w-0 items-stretch rounded-lg vault-item-filters
        bg-input
      "
    >
      <LiveSearchInput
        className="
          flex-1 bg-transparent pr-1 pl-8
          focus-visible:relative
        "
        aria-label={label}
        placeholder="Search"
        value={value}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
      <Search
        aria-hidden="true"
        className="
          pointer-events-none absolute left-2 size-4 self-center
          text-muted-foreground
        "
      />
      {children}
    </div>
  );
}

export function VaultRefresh({
  label,
  disabled,
  onRefresh,
}: {
  label: string;
  disabled: boolean;
  onRefresh: () => void;
}) {
  return (
    <Button
      size="sm"
      variant="ghost"
      className="max-sm:min-w-12"
      aria-label={label}
      disabled={disabled}
      onClick={onRefresh}
    >
      <RefreshCw
        aria-hidden="true"
        className="
          size-4
          sm:hidden
        "
      />
      <span className="max-sm:hidden">Refresh</span>
    </Button>
  );
}

export function ProviderRow({
  details,
  edit,
  canTest,
  provider,
  browse,
  state,
  status,
  disabled,
}: {
  details: string;
  edit: ReactNode;
  canTest: boolean;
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
      await browse(provider, { action: "test" }, controller.signal);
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
  return (
    <SettingsRow
      label={provider.name}
      description={
        <>
          <p className="wrap-anywhere">{details}</p>
          {testing ? (
            <p role="status">Testing…</p>
          ) : outcome === "failed" && state === outcome ? (
            <Problem>
              {provider.kind === "dcli"
                ? "Connection failed. Check the service device keys and reader."
                : "Connection failed. Check the service account and reader."}
            </Problem>
          ) : (
            <p role="status">
              {outcome === "ready" && state === outcome
                ? "Connection successful"
                : status}
            </p>
          )}
        </>
      }
      control={
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          {canTest &&
            (testing ? (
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
            ) : (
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
            ))}
          {edit}
        </div>
      }
    />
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
  failed: string[];
}

/** Share the request limit across connections and the vaults they discover. */
function loadInventory(
  { providers, provider_states }: VaultOverview,
  browse: BrowseProvider,
  signal: AbortSignal,
  publish: (result: Inventory) => void,
) {
  const pending: { provider: Provider; vault?: CatalogEntry }[] = [];
  let failed: string[] = [];
  function fail({ kind }: Provider) {
    if (!failed.includes(kind)) failed = [...failed, kind];
  }
  for (const provider of providers) {
    if (!liveKinds.includes(provider.kind)) continue;
    if (offline(provider_states[provider.id])) fail(provider);
    else pending.push({ provider });
  }
  let active = 0;
  let index = 0;
  let batches: Batch[] = [];
  async function load(provider: Provider, vault?: CatalogEntry) {
    try {
      const page = await browse(
        provider,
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
      fail(provider);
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

const fieldIcons = {
  text: Type,
  email: Mail,
  url: Link,
  password: Lock,
  concealed: EyeOff,
  otp: Timer,
  api_key: KeyRound,
  ssh_key: KeyRound,
  file: File,
  custom: Type,
};

function Fields({
  browse,
  provider,
  vault,
  item,
}: {
  browse: BrowseProvider;
  provider: Provider;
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
    <dl className="flex flex-col gap-2 text-sm text-foreground">
      {fields.map(({ id, label, kind }) => {
        const Icon =
          kind === "text" && (id === "username" || /^username$/i.test(label))
            ? UserRound
            : fieldIcons[kind];
        return (
          <div key={id} title={kinds[kind]}>
            <dt className="flex items-start gap-2">
              <Icon
                aria-hidden="true"
                className="mt-0.5 size-4 shrink-0 text-muted-foreground"
              />
              <bdi className="wrap-anywhere">{label}</bdi>
            </dt>
            <dd className="sr-only">Type: {kinds[kind]}</dd>
          </div>
        );
      })}
    </dl>
  );
}

export function LiveProviderItems({
  data,
  connected,
  browse,
  paused,
  disabled,
  onRefresh,
}: {
  data: VaultOverview;
  connected: string[];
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
  const names = connected.map(providerName).join(" and ");
  const failed = paused
    ? "Could not load all items."
    : inventory?.failed.length
      ? `Could not load all ${inventory.failed.map(providerName).join(" and ")} items.`
      : null;
  const term = query.trim().toLocaleLowerCase();
  const rows = [];
  let more = false;
  for (const { provider, vault, items } of inventory?.batches ?? []) {
    const brand = providerName(provider.kind);
    const source =
      provider.kind === "dcli"
        ? `${brand} · ${provider.name}`
        : `${connected.length > 1 ? `${brand} · ` : ""}${provider.name} · ${vault.label}`;
    const all =
      !term ||
      source.toLocaleLowerCase().includes(term) ||
      brand.toLocaleLowerCase().includes(term);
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
            aria-description={source}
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
            <div className="mb-2 ml-2 min-w-0 border-l border-border/60 pl-3">
              <Fields
                browse={browse}
                provider={provider}
                vault={vault.id}
                item={item.id}
              />
            </div>
          )}
        </div>,
      );
    }
    if (more) break;
  }
  return (
    <SettingsSection
      title={`${names} items`}
      action={
        <VaultRefresh
          label={`Refresh ${names}`}
          disabled={disabled}
          onRefresh={onRefresh}
        />
      }
    >
      <VaultSearch
        label={`Search ${names} items`}
        value={query}
        onChange={(value) => {
          setQuery(value);
          setExpanded(null);
          setLimit(40);
        }}
      />
      {(failed !== null || loading || !rows.length) && (
        <SettingsGroup layout="list">
          <Problem>{failed}</Problem>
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
