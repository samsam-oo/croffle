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

import { t, tx } from "../../i18n";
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
import { ProviderItemEditor } from "./ProviderItemEditor";
import { kindTexts, providerName } from "./schema";

type ReaderState = VaultOverview["provider_states"][string] | undefined;

export function offline(state: ReaderState) {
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
        placeholder={t("vault.search")}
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
      <span className="max-sm:hidden">{t("vault.refresh")}</span>
    </Button>
  );
}

export function ProviderRow({
  details,
  edit,
  onView,
  returnFocus,
  provider,
  browse,
  state,
  status,
  disabled,
}: {
  details: string;
  edit: ReactNode;
  onView: (() => void) | null;
  returnFocus: boolean;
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
            <p role="status">{t("vault.providers.testing")}</p>
          ) : outcome === "failed" && state === outcome ? (
            <Problem>
              {t(
                provider.kind === "dcli"
                  ? "vault.providers.test.failedKeys"
                  : "vault.providers.test.failed",
              )}
            </Problem>
          ) : (
            <p role="status">
              {outcome === "ready" && state === outcome
                ? t("vault.providers.test.ok")
                : status}
            </p>
          )}
        </>
      }
      control={
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          {onView && (
            <Button
              autoFocus={returnFocus}
              size="sm"
              variant="outline"
              className="max-sm:px-2"
              aria-label={t("vault.providers.view.named", {
                name: provider.name,
              })}
              disabled={disabled || testing || offline(state)}
              onClick={onView}
            >
              {t("vault.providers.view")}
            </Button>
          )}
          {onView &&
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
                {t("vault.providers.test.cancel")}
              </Button>
            ) : (
              <Button
                size="sm"
                variant="outline"
                className="max-sm:px-2"
                disabled={disabled || offline(state)}
                onClick={() => {
                  void test();
                }}
              >
                {t("vault.providers.test")}
              </Button>
            ))}
          {edit}
        </div>
      }
    />
  );
}

interface Batch {
  vault: CatalogEntry;
  items: CatalogEntry[];
}

interface Inventory {
  batches: Batch[];
  loading: boolean;
  /** A vault, or the list of vaults, did not load. */
  failed: boolean;
  /** A vault loaded without some of its items, or the list without a vault. */
  partial: boolean;
}

/** Only the opened connection, with at most four vaults in flight. */
async function loadInventory(
  provider: Provider,
  browse: BrowseProvider,
  signal: AbortSignal,
  publish: (result: Inventory) => void,
) {
  let vaults: CatalogEntry[];
  let partial: boolean;
  try {
    const page = await browse(provider, { action: "vaults" }, signal);
    if (signal.aborted || page.action !== "vaults") return;
    ({ entries: vaults, partial } = page);
  } catch {
    if (!signal.aborted)
      publish({ batches: [], loading: false, failed: true, partial: false });
    return;
  }
  let index = 0;
  let active = 0;
  let failed = false;
  let batches: Batch[] = [];
  async function load(vault: CatalogEntry) {
    try {
      const page = await browse(
        provider,
        { action: "items", vault: vault.id },
        signal,
      );
      if (signal.aborted) return;
      if (page.action === "items") {
        partial ||= page.partial;
        if (page.entries.length)
          batches = [...batches, { vault, items: page.entries }];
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
      const next = vaults[index];
      if (!next) break;
      index++;
      active++;
      void load(next);
    }
    publish({ batches, loading: active > 0, failed, partial });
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

interface CatalogProps {
  engineKey: string;
  epoch: number;
  provider: Provider;
  browse: BrowseProvider;
  onLock: () => void;
  onSaved: (data: VaultOverview) => void;
}

function Fields({
  engineKey,
  epoch,
  browse,
  provider,
  vault,
  item,
  onLock,
  onSaved,
}: CatalogProps & { vault: CatalogEntry; item: CatalogEntry }) {
  const [fields, setFields] = useState<CatalogField[] | "failed" | null>(null);
  const load = useEffectEvent(async (signal: AbortSignal) => {
    try {
      const page = await browse(
        provider,
        { action: "fields", vault: vault.id, item: item.id },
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
  if (fields === "failed")
    return <Problem>{t("vault.live.fields.failed")}</Problem>;
  if (!fields)
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {t("vault.live.fields.loading")}
      </p>
    );
  return (
    <>
      {fields.length ? (
        <dl className="flex flex-col gap-2 text-sm text-foreground">
          {fields.map(({ id, label, kind }) => {
            const Icon =
              kind === "text" &&
              (id === "username" || /^username$/i.test(label))
                ? UserRound
                : fieldIcons[kind];
            const type = t(kindTexts[kind]);
            return (
              <div key={id} title={type}>
                <dt className="flex items-start gap-2">
                  <Icon
                    aria-hidden="true"
                    className="mt-0.5 size-4 shrink-0 text-muted-foreground"
                  />
                  <bdi className="wrap-anywhere">{label}</bdi>
                </dt>
                <dd className="sr-only">
                  {t("vault.live.fields.type", { type })}
                </dd>
              </div>
            );
          })}
        </dl>
      ) : (
        <p className="text-sm text-muted-foreground">
          {t("vault.live.fields.none")}
        </p>
      )}
      {provider.kind === "op" && item.version !== undefined && (
        <ProviderItemEditor
          engineKey={engineKey}
          epoch={epoch}
          provider={provider}
          vault={vault}
          item={item}
          fields={fields}
          onLock={onLock}
          onSaved={onSaved}
        />
      )}
    </>
  );
}

export function LiveProviderItems({
  engineKey,
  epoch,
  provider,
  browse,
  saved,
  onLock,
  onRefresh,
  onSaved,
}: CatalogProps & {
  saved: boolean;
  onRefresh: () => void;
}) {
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [showSaved, setShowSaved] = useState(saved);
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(40);
  const [expanded, setExpanded] = useState<string | null>(null);
  const load = useEffectEvent((signal: AbortSignal) => {
    void loadInventory(provider, browse, signal, setInventory);
  });
  useLayoutEffect(() => {
    const controller = new AbortController();
    queueMicrotask(() => {
      if (!controller.signal.aborted) load(controller.signal);
    });
    return () => {
      controller.abort();
    };
  }, [provider, epoch]);

  const loading = !inventory || inventory.loading;
  const brand = providerName(provider.kind);
  const failed = inventory?.failed
    ? t("vault.live.failed", { provider: brand })
    : null;
  const partial = !loading && !failed && inventory.partial;
  const term = query.trim().toLocaleLowerCase();
  const rows = [];
  let more = false;
  for (const { vault, items } of inventory?.batches ?? []) {
    const all = !term || vault.label.toLocaleLowerCase().includes(term);
    for (const item of items) {
      if (
        !all &&
        !item.label.toLocaleLowerCase().includes(term) &&
        !item.username?.toLocaleLowerCase().includes(term)
      )
        continue;
      if (rows.length === limit) {
        more = true;
        break;
      }
      const key = `${vault.id}:${item.id}`;
      const open = expanded === key;
      rows.push(
        <div key={key} className="flex min-w-0 flex-col gap-1 px-2 py-1">
          <Button
            variant="ghost"
            aria-expanded={open}
            aria-label={item.label}
            aria-description={[
              ...(item.username
                ? [t("vault.username", { username: item.username })]
                : []),
              t("vault.live.vault", { vault: vault.label }),
            ].join(" · ")}
            className="
              min-w-0 justify-between px-2 py-1 text-left whitespace-normal
              text-foreground
            "
            onClick={() => {
              setShowSaved(false);
              setExpanded(open ? null : key);
            }}
          >
            <span className="flex min-w-0 flex-col wrap-anywhere">
              <bdi className="font-medium">{item.label}</bdi>
              <span className="flex flex-wrap gap-x-4 text-sm font-normal">
                {item.username && (
                  <span>
                    {tx("vault.username", {
                      username: <bdi>{item.username}</bdi>,
                    })}
                  </span>
                )}
                <span className="text-muted-foreground">
                  {tx("vault.live.vault", { vault: <bdi>{vault.label}</bdi> })}
                </span>
              </span>
            </span>
            <ChevronRight
              aria-hidden="true"
              className={cn("size-4 shrink-0", open && "rotate-90")}
            />
          </Button>
          {open && (
            <div
              className="
                mb-2 ml-2 flex min-w-0 flex-col gap-3 border-l border-border/60
                pl-3
              "
            >
              <Fields
                engineKey={engineKey}
                epoch={epoch}
                browse={browse}
                provider={provider}
                vault={vault}
                item={item}
                onLock={onLock}
                onSaved={onSaved}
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
      title={t("vault.live.items", { provider: brand })}
      action={
        <VaultRefresh
          label={t("vault.live.refresh", { provider: brand })}
          disabled={false}
          onRefresh={onRefresh}
        />
      }
    >
      <VaultSearch
        label={t("vault.live.search", { provider: brand })}
        value={query}
        onChange={(value) => {
          setShowSaved(false);
          setQuery(value);
          setExpanded(null);
          setLimit(40);
        }}
      />
      {(showSaved || failed !== null || loading || partial || !rows.length) && (
        <SettingsGroup layout="list">
          {showSaved && (
            <p role="status" className="text-sm text-muted-foreground">
              {t("vault.live.saved")}
            </p>
          )}
          <Problem>{failed}</Problem>
          {loading && (
            <p role="status" className="text-sm text-muted-foreground">
              {t("common.loading")}
            </p>
          )}
          {partial && (
            <p role="status" className="text-sm text-muted-foreground">
              {t("vault.live.partial", { provider: brand })}
            </p>
          )}
          {!loading && !failed && !rows.length && (term || !partial) && (
            <p role="status" className="text-sm text-muted-foreground">
              {t(term ? "vault.item.noMatch" : "vault.item.none")}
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
          {t("vault.showMore")}
        </Button>
      )}
    </SettingsSection>
  );
}
