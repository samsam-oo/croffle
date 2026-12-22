import { Check } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "../../ui";
import * as api from "./integrations";
import { Problem } from "./Problem";

/** Where an account comes from: a connection the project has, or a sign-in. */
export type Source = "existing" | "new";

const SOURCES: readonly { readonly value: Source; readonly label: string }[] = [
  { value: "existing", label: "Use existing" },
  { value: "new", label: "Connect new" },
];

/** The most requests one load makes to get past pages without a connection. */
const MAX_PAGES = 5;

/** The connections listed so far; `profileId` and `round` tell for what. */
interface Listed {
  readonly profileId: string;
  readonly round: number;
  readonly accounts: readonly api.ExistingAccount[];
  readonly cursor: string | null;
  /** Why the first load failed, or null. */
  readonly error: unknown;
  readonly more: "idle" | "loading" | "failed";
}

export interface ExistingConnections {
  /** Null while the first load runs. */
  readonly list: Listed | null;
  /** The project has no connection left to use. */
  readonly none: boolean;
  /** Drops the list and loads it again. */
  readonly reload: () => void;
  readonly loadMore: () => void;
}

/** The next page with a connection on it, or the last one looked at. */
async function nextPage(
  engineKey: string,
  profileId: string,
  cursor: string | null,
  wanted: () => boolean,
): Promise<api.Existing> {
  let page = await api.getExisting(engineKey, profileId, cursor);
  for (
    let pages = 1;
    pages < MAX_PAGES &&
    page.accounts.length === 0 &&
    page.next_cursor !== null &&
    wanted();
    pages += 1
  ) {
    page = await api.getExisting(engineKey, profileId, page.next_cursor);
  }
  return page;
}

/**
 * The connections of a profile's project that no account here uses, loaded
 * while `wanted`. A caller that changes the profile also reloads, so a list
 * from before never comes back.
 */
export function useExisting(
  engineKey: string,
  profileId: string,
  wanted: boolean,
): ExistingConnections {
  const [round, setRound] = useState(0);
  const [found, setFound] = useState<Listed | null>(null);
  const list =
    found?.profileId === profileId && found.round === round ? found : null;

  useEffect(() => {
    if (!wanted) return undefined;
    let current = true;
    const answer = (page: api.Existing, error: unknown) => {
      if (!current) return;
      setFound({
        profileId,
        round,
        accounts: page.accounts,
        cursor: page.next_cursor,
        error,
        more: "idle",
      });
    };
    nextPage(engineKey, profileId, null, () => current).then(
      (page) => {
        answer(page, null);
      },
      (error: unknown) => {
        answer({ accounts: [], next_cursor: null }, error);
      },
    );
    return () => {
      current = false;
    };
  }, [engineKey, profileId, round, wanted]);

  const loadMore = () => {
    if (list === null || list.cursor === null || list.more === "loading") {
      return;
    }
    const from: Listed = { ...list, more: "loading" };
    setFound(from);
    nextPage(engineKey, profileId, list.cursor, () => true).then(
      (page) => {
        // A newer load replaced the list this page belongs to.
        setFound((now) => {
          if (now !== from) return now;
          const known = new Set(from.accounts.map((account) => account.id));
          return {
            ...from,
            accounts: [
              ...from.accounts,
              ...page.accounts.filter((account) => !known.has(account.id)),
            ],
            cursor: page.next_cursor,
            more: "idle",
          };
        });
      },
      () => {
        setFound((now) => (now === from ? { ...from, more: "failed" } : now));
      },
    );
  };

  return {
    list,
    none:
      list?.error === null &&
      list.accounts.length === 0 &&
      list.cursor === null,
    reload: () => {
      setRound((count) => count + 1);
    },
    loadMore,
  };
}

/** What tells a connection apart, from the plainest to the surest. */
const DETAILS: readonly ((account: api.ExistingAccount) => string)[] = [
  ({ identity, alias, id }) => identity ?? alias ?? id,
  ({ identity, alias, id }) =>
    identity !== null && alias !== null
      ? `${identity} · ${alias}`
      : (identity ?? alias ?? id),
  ({ identity, alias, id }) =>
    [identity, alias, id].filter((part) => part !== null).join(" · "),
];

/**
 * A text per connection, in order: whose it is, with the provider's own name
 * and ID for it only where two of one app would read the same.
 */
function detailsOf(accounts: readonly api.ExistingAccount[]): string[] {
  const levels = DETAILS.map((detail) => {
    const texts = accounts.map(detail);
    const keys = accounts.map(
      ({ app }, index) => `${app} ${(texts[index] ?? "").toLowerCase()}`,
    );
    const uses = new Map<string, number>();
    for (const key of keys) uses.set(key, (uses.get(key) ?? 0) + 1);
    return { texts, unique: keys.map((key) => uses.get(key) === 1) };
  });
  return accounts.map(
    ({ id }, index) =>
      levels.find(({ unique }) => unique[index] === true)?.texts[index] ?? id,
  );
}

/** The choice between a connection the project has and a new sign-in. */
export function SourceChoice({
  source,
  onSource,
}: {
  readonly source: Source;
  readonly onSource: (source: Source) => void;
}) {
  return (
    <div
      role="group"
      aria-label="Connection"
      className="grid grid-cols-2 gap-0.5 rounded-lg bg-input p-0.5"
    >
      {SOURCES.map(({ value, label }) => {
        const pressed = value === source;
        return (
          <Button
            key={value}
            variant="ghost"
            size="sm"
            aria-pressed={pressed}
            onClick={() => {
              if (!pressed) onSource(value);
            }}
            className="
              min-w-0 px-1 text-sm
              aria-pressed:bg-accent aria-pressed:text-accent-foreground
              aria-pressed:hover:bg-accent
              aria-pressed:hover:text-accent-foreground
              aria-pressed:active:bg-accent
            "
          >
            {pressed ? (
              <Check aria-hidden="true" className="size-4 shrink-0" />
            ) : null}
            {label}
          </Button>
        );
      })}
    </div>
  );
}

/** The connections a project has; picking one goes on without a sign-in. */
export function ExistingPicker({
  connections: { list, none, reload, loadMore },
  failure,
  onPick,
}: {
  readonly connections: ExistingConnections;
  /** Why the first load failed, in words, or null. */
  readonly failure: string | null;
  /** `detail` is how the list told the connection apart. */
  readonly onPick: (account: api.ExistingAccount, detail: string) => void;
}) {
  const accounts = list?.accounts ?? [];
  const details = detailsOf(accounts);
  let status = "";
  if (list === null) status = "Looking for existing connections…";
  else if (none) {
    status =
      "No other connections in this project. Use “Connect new” to sign in to an app.";
  } else if (failure === null && accounts.length === 0) {
    status = "No connections found so far.";
  }

  return (
    <div className="flex flex-col gap-2">
      <p
        role="status"
        className="
          text-sm text-muted-foreground
          empty:-mt-2
        "
      >
        {status}
      </p>
      <Problem onRetry={reload}>{failure}</Problem>
      {accounts.length > 0 ? (
        <>
          <p className="text-xs text-muted-foreground">
            Choose only accounts you are allowed to use. A project can hold
            accounts of several people.
          </p>
          <ul
            aria-label="Existing connections"
            className="
              flex bot-access-list flex-col overflow-y-auto rounded-lg bg-input
              p-1
            "
          >
            {accounts.map((account, index) => {
              const detail = details[index] ?? "";
              return (
                <li key={account.id} className="flex min-w-0 flex-col">
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      onPick(account, detail);
                    }}
                    className="
                      flex-wrap items-baseline justify-start gap-x-2 gap-y-0
                      py-1 text-left text-sm whitespace-normal text-foreground
                    "
                  >
                    <span className="max-w-full min-w-0 wrap-break-word">
                      {api.appName(account.app)}
                    </span>{" "}
                    <span
                      className="
                        max-w-full min-w-0 text-xs wrap-break-word
                        text-muted-foreground
                      "
                    >
                      {detail}
                    </span>
                  </Button>
                </li>
              );
            })}
          </ul>
        </>
      ) : null}
      {typeof list?.cursor === "string" ? (
        <Button
          variant="ghost"
          size="sm"
          disabled={list.more === "loading"}
          onClick={loadMore}
          className="self-start"
        >
          {list.more === "failed"
            ? "Could not load more. Try again"
            : "More connections"}
        </Button>
      ) : null}
    </div>
  );
}
