import { Check } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "../../ui";
import * as api from "./integrations";
import { Problem } from "./Problem";

/** Where an account comes from: a connection the profile has, or a sign-in. */
export type Source = "existing" | "new";

const SOURCES: readonly { readonly value: Source; readonly label: string }[] = [
  { value: "existing", label: "Use existing" },
  { value: "new", label: "Connect new" },
];

/** What a connection that cannot be added says instead. */
const REASONS: Readonly<
  Record<NonNullable<api.ExistingAccount["reason"]>, string>
> = {
  added: "Already added",
  disabled: "Disabled",
  expired: "Expired",
  pending: "Pending",
  failed: "Failed",
  unavailable: "Unavailable",
};

/** Where a load begins, and the connections an earlier one already found. */
interface Start {
  readonly cursor: string | null;
  readonly accounts: readonly api.ExistingAccount[];
}

const FIRST_PAGE: Start = { cursor: null, accounts: [] };

/** The connections found so far; `profileId` and `start` tell for what. */
interface Listed {
  readonly profileId: string;
  readonly start: Start;
  readonly accounts: readonly api.ExistingAccount[];
  /** The next page, or after a failure the one to try again with. */
  readonly cursor: string | null;
  /** Why the load stopped early, or null. */
  readonly error: unknown;
}

export interface ExistingConnections {
  /** Those found so far, also the ones that cannot be added. */
  readonly accounts: readonly api.ExistingAccount[];
  readonly loading: boolean;
  /** Why the load stopped early, or null. */
  readonly error: unknown;
  /** The profile has no connection at all. */
  readonly none: boolean;
  /** Drops the list and loads it again. */
  readonly reload: () => void;
  /** Goes on after a failure and keeps the list. */
  readonly retry: () => void;
}

/**
 * Every connection of a profile, loaded page by page while `wanted`. A
 * caller that changes the profile also reloads, so a list from before never
 * comes back.
 */
export function useExisting(
  engineKey: string,
  profileId: string,
  wanted: boolean,
): ExistingConnections {
  const [start, setStart] = useState(FIRST_PAGE);
  const [found, setFound] = useState<Listed | null>(null);
  const list =
    found?.profileId === profileId && found.start === start ? found : null;

  useEffect(() => {
    if (!wanted) return undefined;
    let current = true;
    const accounts = new Map(
      start.accounts.map((account) => [account.id, account]),
    );
    const show = (cursor: string | null, error: unknown) => {
      setFound({
        profileId,
        start,
        accounts: [...accounts.values()],
        cursor,
        error,
      });
    };
    const load = async () => {
      const asked = new Set<string | null>();
      let cursor = start.cursor;
      try {
        do {
          if (asked.has(cursor)) {
            // The pages go in circles; only the first one is a way out.
            cursor = null;
            throw new Error("repeated cursor");
          }
          asked.add(cursor);
          const page = await api.getExisting(engineKey, profileId, cursor);
          if (!current) return;
          for (const account of page.accounts) {
            accounts.set(account.id, account);
          }
          cursor = page.next_cursor;
          show(cursor, null);
        } while (cursor !== null);
      } catch (error) {
        if (!current) return;
        // A cursor the provider no longer takes would fail every time.
        const refused =
          error instanceof api.RequestError && error.code === "invalid";
        show(refused ? null : cursor, error);
      }
    };
    void load();
    return () => {
      current = false;
    };
  }, [engineKey, profileId, start, wanted]);

  const accounts = list?.accounts ?? start.accounts;
  const error = list?.error ?? null;
  const loading = list === null || (error === null && list.cursor !== null);
  return {
    accounts,
    loading,
    error,
    none: !loading && error === null && accounts.length === 0,
    reload: () => {
      setStart({ ...FIRST_PAGE });
    },
    retry: () => {
      if (list !== null) {
        setStart({ cursor: list.cursor, accounts: list.accounts });
      }
    },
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

/**
 * The way from a project to the connections made on Composio's own site,
 * which no project key can show.
 */
export function PersonalHint({ onAdd }: { readonly onAdd: () => void }) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <p className="min-w-0 flex-1 basis-1/2 text-xs text-muted-foreground">
        Missing an app you connected in Composio For You? This developer project
        does not include those.
      </p>
      <Button variant="secondary" size="sm" onClick={onAdd}>
        Add Composio For You
      </Button>
    </div>
  );
}

/** The choice between a connection the profile has and a new sign-in. */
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

/**
 * The connections a profile has; picking one goes on without a sign-in. One
 * that cannot be added is listed too, and says why. When `full`, the list is
 * only for reading.
 */
export function ExistingPicker({
  connections: { accounts, loading, none, retry },
  personal,
  full,
  failure,
  onPick,
}: {
  readonly connections: ExistingConnections;
  /** They are the user's own of Composio For You, not a project's. */
  readonly personal: boolean;
  /** The engine stores no further account. */
  readonly full: boolean;
  /** Why the load stopped early, in words, or null. */
  readonly failure: string | null;
  /** `detail` is how the list told the connection apart. */
  readonly onPick: (account: api.ExistingAccount, detail: string) => void;
}) {
  const details = detailsOf(accounts);
  const some = accounts.length > 0;
  const pickable =
    !full && accounts.some((account) => account.reason === undefined);
  let status = "";
  if (loading) {
    status = some
      ? "Looking for more connections…"
      : "Looking for existing connections…";
  } else if (none) {
    const empty = `No connections in ${personal ? "For You" : "this project"}.`;
    status = full ? empty : `${empty} Use “Connect new” to sign in to an app.`;
  } else if (failure === null && !full && !pickable) {
    status =
      "None of these can be added. Use “Connect new” to sign in to an app.";
  }

  return (
    <div className="flex flex-col gap-2">
      {some ? (
        <>
          {full ? null : (
            <p className="text-xs text-muted-foreground">
              Choose only accounts you are allowed to use.
              {personal
                ? null
                : " A project can hold accounts of several people."}
            </p>
          )}
          <ul
            aria-label="Existing connections"
            // Without a row to focus, the list itself scrolls by keyboard.
            tabIndex={pickable ? undefined : 0}
            className="
              flex bot-access-list flex-col overflow-y-auto rounded-lg bg-input
              p-1
              focus-visible:outline-2 focus-visible:outline-offset-2
              focus-visible:outline-ring
            "
          >
            {accounts.map((account, index) => {
              const detail = details[index] ?? "";
              const { reason } = account;
              return (
                <li key={account.id} className="flex min-w-0 flex-col">
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={full || reason !== undefined}
                    onClick={() => {
                      onPick(account, detail);
                    }}
                    // Not faded when disabled: the reason must stay readable.
                    className="
                      flex-wrap items-baseline justify-start gap-x-2 gap-y-0
                      py-1 text-left text-sm whitespace-normal text-foreground
                      disabled:text-muted-foreground disabled:opacity-100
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
                    {reason === undefined ? null : (
                      <>
                        {" "}
                        <span className="ml-auto text-xs">
                          {REASONS[reason]}
                        </span>
                      </>
                    )}
                  </Button>
                </li>
              );
            })}
          </ul>
        </>
      ) : null}
      {/* Below the list, so that it never moves what is being chosen. */}
      <p
        role="status"
        className="
          text-sm text-muted-foreground
          empty:-mt-2
        "
      >
        {status}
      </p>
      <Problem onRetry={retry}>
        {failure !== null && some
          ? `Some connections may be missing. ${failure}`
          : failure}
      </Problem>
    </div>
  );
}
