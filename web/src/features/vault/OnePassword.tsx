import { ChevronRight } from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";

import { Button, LiveSearchInput } from "../../ui";
import { Problem } from "../settings/Problem";
import type {
  Browse,
  BrowseProvider,
  Catalog,
  CatalogEntry,
  Provider,
  VaultOverview,
} from "./api";
import { OnePasswordFields, type Destination } from "./OnePasswordFields";

interface Connection {
  provider: Provider;
  browse: BrowseProvider;
}

export function OnePasswordActions({
  provider,
  browse,
  state,
  disabled,
  onOpen,
}: Connection & {
  state: VaultOverview["provider_states"][string] | undefined;
  disabled: boolean;
  onOpen: (button: HTMLElement) => void;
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
  const offline = !state || state === "offline" || state === "unavailable";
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
  return (
    <>
      {testing ? (
        <>
          <span role="status" className="text-sm text-muted-foreground">
            Testing connection…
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
      ) : (
        <>
          {outcome === "ready" && state === outcome && (
            <span role="status" className="text-sm">
              Connection successful
            </span>
          )}
          {outcome === "failed" && state === outcome && (
            <Problem>
              Connection failed. Check the service account and reader.
            </Problem>
          )}
          <Button
            size="sm"
            variant="outline"
            disabled={disabled || offline}
            onClick={() => {
              void test();
            }}
          >
            Test connection
          </Button>
        </>
      )}
      <Button
        size="sm"
        variant="secondary"
        disabled={disabled || offline || testing}
        onClick={(event) => {
          onOpen(event.currentTarget);
        }}
      >
        Browse 1Password
      </Button>
    </>
  );
}

function Entries({
  entries,
  items,
  onSelect,
}: {
  entries: CatalogEntry[];
  items: boolean;
  onSelect: (entry: CatalogEntry) => void;
}) {
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(40);
  const term = query.trim().toLocaleLowerCase();
  const matches = term
    ? entries.filter(({ label }) => label.toLocaleLowerCase().includes(term))
    : entries;
  return (
    <>
      {items && (
        <LiveSearchInput
          aria-label="Search 1Password items"
          placeholder="Search by title"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            setLimit(40);
          }}
        />
      )}
      {matches.length === 0 && (
        <p role="status" className="text-sm text-muted-foreground">
          No matching items. Try a different title.
        </p>
      )}
      <div className="flex min-w-0 flex-col gap-1">
        {matches.slice(0, limit).map((entry) => (
          <Button
            key={entry.id}
            variant="outline"
            className="
              justify-between gap-2 py-2 text-left text-sm whitespace-normal
            "
            onClick={() => {
              onSelect(entry);
            }}
          >
            <bdi className="min-w-0 wrap-anywhere">{entry.label}</bdi>
            <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
          </Button>
        ))}
        {matches.length > limit && (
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
      </div>
    </>
  );
}

interface Location {
  vault?: CatalogEntry;
  item?: CatalogEntry;
}

const empty = {
  vaults: "No vaults available. Check the service account’s vault access.",
  items: "No items in this vault.",
  fields:
    "No linkable fields in this item. You can enter a reference manually.",
};

/** A single metadata page lives only as long as this step of the picker. */
export function OnePasswordPicker({
  provider,
  browse,
  onCancel,
  ...destination
}: Connection & Destination & { onCancel: () => void }) {
  const [location, setLocation] = useState<Location>({});
  const [result, setResult] = useState<Catalog | "failed" | null>(null);
  const { vault, item } = location;
  const navigate = (next: Location) => {
    setResult(null);
    setLocation(next);
  };
  const load = useEffectEvent(async (request: Browse, signal: AbortSignal) => {
    try {
      const page = await browse(provider.id, request, signal);
      if (!signal.aborted) setResult(page);
    } catch {
      if (!signal.aborted) setResult("failed");
    }
  });
  useLayoutEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const { vault, item } = location;
    // Let a discarded mount cancel before dispatching a private request.
    queueMicrotask(() => {
      if (signal.aborted) return;
      void load(
        !vault
          ? { action: "vaults" }
          : !item
            ? { action: "items", vault: vault.id }
            : { action: "fields", vault: vault.id, item: item.id },
        signal,
      );
    });
    return () => {
      controller.abort();
    };
  }, [location]);
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {vault && (
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              navigate(item ? { vault } : {});
            }}
          >
            {item ? "Back to items" : "Back to vaults"}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          className="ml-auto"
          onClick={onCancel}
        >
          Cancel browsing
        </Button>
      </div>
      <p className="text-sm wrap-anywhere text-muted-foreground">
        <bdi>{provider.name}</bdi>
        {vault && (
          <>
            {" "}
            / <bdi>{vault.label}</bdi>
          </>
        )}
        {item && (
          <>
            {" "}
            / <bdi>{item.label}</bdi>
          </>
        )}
      </p>
      <h3 className="text-base font-semibold">
        {item ? "Choose fields" : vault ? "Choose an item" : "Choose a vault"}
      </h3>
      {!vault && (
        <p className="text-sm text-muted-foreground">
          The reader may process values to list fields. You see names and labels
          only. Bots can’t browse.
        </p>
      )}
      {result === null ? (
        <p role="status" className="text-sm text-muted-foreground">
          {item
            ? "Loading fields…"
            : vault
              ? "Loading items…"
              : "Loading vaults…"}
        </p>
      ) : result === "failed" ? (
        <Problem
          onRetry={() => {
            navigate({ ...location });
          }}
        >
          Could not browse 1Password. Check the connection or enter references
          manually. Readers restricted to specific references cannot browse.
        </Problem>
      ) : (
        result.action !== "test" &&
        (result.entries.length === 0 ? (
          <p role="status" className="text-sm text-muted-foreground">
            {empty[result.action]}
          </p>
        ) : result.action === "fields" ? (
          <OnePasswordFields {...destination} entries={result.entries} />
        ) : (
          <Entries
            entries={result.entries}
            items={result.action === "items"}
            onSelect={(entry) => {
              navigate(vault ? { vault, item: entry } : { vault: entry });
            }}
          />
        ))
      )}
    </>
  );
}
