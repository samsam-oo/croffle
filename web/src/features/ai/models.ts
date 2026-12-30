/**
 * The models, effort levels, and Fast modes a signed-in account's CLI
 * reports (`/api/ai/models`), shared by the Model order of Bot settings and
 * the chat's model picker. Nothing here names a model or a level: whatever
 * the CLI does not report is not offered, while a saved or custom value
 * stays valid and shows as is. An empty model or effort is "Auto": the CLI
 * chooses its own default, so the literal "auto" is never sent.
 */
import { useCallback, useReducer, useSyncExternalStore } from "react";

import { t, type PlainKey } from "../../i18n";
import { type Account, type Provider, getModels } from "./api";

/** One model as the account's CLI reports it. */
export interface ModelOption {
  /** The model ID passed to the CLI; never empty. */
  readonly id: string;
  readonly label: string;
  /** Its effort levels; empty when the CLI reports none. */
  readonly efforts: readonly string[];
  /** Whether it has a Fast mode. */
  readonly fast: boolean;
  /** Whether it is the CLI's own default, the one Auto runs. */
  readonly default: boolean;
}

/** Null while loading; empty when the CLI's models are unavailable. */
type Models = readonly ModelOption[] | null;

/** The provider default, as the pickers name it. */
export function autoLabel(): string {
  return t("ai.auto");
}

/** The value of `customOption`; no model ID contains "@". */
export const CUSTOM_VALUE = "@custom";

/** The choice to type a model ID. */
export function customOption(): { value: string; label: string } {
  return { value: CUSTOM_VALUE, label: t("ai.model.custom") };
}

/** Leave room for the CLI probe, but let a stalled refresh be retried. */
const REFRESH_LIMIT_MS = 12_000;

const NONE: readonly ModelOption[] = [];
const NO_EFFORTS: readonly string[] = [];

/** One account's models, shared by every picker that shows them. */
interface Entry {
  /** The last answer, kept while asking again. */
  models: Models;
  /** A fresh CLI list is pending, even if another picker has a list. */
  refreshing: boolean;
  /** The last request failed: the next picker to subscribe asks again. */
  failed: boolean;
  /** The account's last check (`lastCheck`) the models were asked at. */
  checked: number | null;
  /** Counts requests, so only the latest one's answer is taken. */
  request: number;
  readonly listeners: Set<() => void>;
}

/**
 * Device key → account and its user (`keyOf`) → entry, kept only while
 * some picker shows it: the last one to go drops it, so a later picker asks
 * the CLI again. The next subscription asks again after a failure or a new
 * check of the account, never in a loop: a failed answer stays until then.
 */
const shared = new Map<string, Map<string, Entry>>();

/**
 * The last models of accounts whose pickers come and go, by `keyOf`: one
 * opening of Settings owns one and passes it to `useModels`, so its pages
 * start from them when shown again. A failed or empty answer removes them.
 */
export type KeptModels = Map<string, Pick<Entry, "models">>;

/**
 * An account signed in as `user` (`accountLabel`), or as no one the CLI
 * named: signing in again as someone else is another plan's models.
 */
function keyOf(accountId: number, user: string | null): string {
  return `${String(accountId)}:${user ?? ""}`;
}

/** Drops what `kept` has of accounts not signed in, or in as someone else. */
export function forgetModels(
  kept: KeptModels,
  accounts: readonly Account[],
): void {
  const current = new Set(
    accounts
      .filter((account) => account.status === "signed_in")
      .flatMap(({ id, accountLabel }) => [
        keyOf(id, accountLabel),
        keyOf(id, null),
      ]),
  );
  for (const key of kept.keys()) {
    if (!current.has(key)) {
      kept.delete(key);
    }
  }
}

/**
 * What is known of the account's models before it is asked: its entry's, or
 * those from before the CLI first named its user, as a reply may do.
 */
function known(
  entries: ReadonlyMap<string, Pick<Entry, "models">> | undefined,
  accountId: number,
  user: string | null,
): Models {
  const entry =
    entries?.get(keyOf(accountId, user)) ??
    entries?.get(keyOf(accountId, null));
  return entry?.models ?? null;
}

/**
 * Asks the engine for `entry`'s models. Every reply may check the account
 * again, so models already reported stay until the new answer, or its
 * failure, replaces them at once; only without any do they show as loading.
 */
function load(
  engineKey: string,
  accountId: number,
  checked: number | null,
  entry: Entry,
  refresh: boolean,
): void {
  entry.request += 1;
  entry.checked = checked;
  const request = entry.request;
  entry.failed = false;
  entry.refreshing = refresh;
  if (entry.models === NONE || refresh) {
    settle(entry, entry.models === NONE ? null : entry.models);
  }
  getModels(
    engineKey,
    accountId,
    refresh ? { refresh: true, limitMs: REFRESH_LIMIT_MS } : undefined,
  ).then(
    (models) => {
      if (entry.request === request) {
        entry.refreshing = false;
        settle(entry, models);
      }
    },
    () => {
      if (entry.request === request) {
        entry.refreshing = false;
        entry.failed = true;
        settle(entry, NONE);
      }
    },
  );
}

/** Brings `kept` up to an answer; while there is none it stays as it is. */
function keep(
  kept: KeptModels,
  accountId: number,
  user: string | null,
  models: Models,
): void {
  if (models === null) {
    return;
  }
  // Also those from before the CLI first named the user.
  kept.delete(keyOf(accountId, null));
  if (models.length === 0) {
    kept.delete(keyOf(accountId, user));
  } else {
    kept.set(keyOf(accountId, user), { models });
  }
}

/**
 * Watches the models of `accountId`, signed in as `user`, as of its check
 * `checked`. A fresh subscription bypasses both the shared answer and
 * the engine's cache, but joins a refresh in progress. `kept` follows
 * every answer.
 */
function watch(
  engineKey: string,
  accountId: number,
  user: string | null,
  checked: number | null,
  kept: KeptModels | undefined,
  refresh: boolean,
  onChange: () => void,
): () => void {
  const key = keyOf(accountId, user);
  let accounts = shared.get(engineKey);
  if (accounts === undefined) {
    accounts = new Map();
    shared.set(engineKey, accounts);
  }
  const byAccount = accounts;
  let entry = byAccount.get(key);
  if (entry === undefined) {
    entry = {
      models: known(byAccount, accountId, user),
      refreshing: false,
      failed: false,
      checked,
      request: 0,
      listeners: new Set(),
    };
    byAccount.set(key, entry);
  }
  if (
    entry.request === 0 ||
    entry.failed ||
    entry.checked !== checked ||
    (refresh && !entry.refreshing)
  ) {
    load(engineKey, accountId, checked, entry, refresh || entry.refreshing);
  }
  const current = entry;
  const remember = () => {
    if (kept !== undefined) {
      keep(kept, accountId, user, current.models);
    }
  };
  // The entry may have its answer already, from another picker.
  remember();
  const listener = () => {
    remember();
    onChange();
  };
  current.listeners.add(listener);
  return () => {
    current.listeners.delete(listener);
    // A picker that subscribes again right away (a re-render with new
    // props, Strict Mode) keeps the entry and its answer.
    queueMicrotask(() => {
      if (current.listeners.size > 0 || byAccount.get(key) !== current) {
        return;
      }
      byAccount.delete(key);
      if (byAccount.size === 0 && shared.get(engineKey) === byAccount) {
        shared.delete(engineKey);
      }
    });
  };
}

function settle(entry: Entry, models: Models): void {
  entry.models = models;
  for (const listener of entry.listeners) {
    listener();
  }
}

/**
 * The signed-in account whose CLI to ask: `accountId` when given (of
 * `provider`, when that is set), else the first signed-in account of
 * `provider`, which is the one an automatic step tries first.
 */
function source(
  accounts: readonly Account[],
  provider: Provider | null,
  accountId: number | null,
): Account | undefined {
  return accounts.find(
    (account) =>
      account.status === "signed_in" &&
      (accountId === null
        ? account.provider === provider
        : account.id === accountId &&
          (provider === null || account.provider === provider)),
  );
}

/**
 * The models of the account a step or chat runs on, from its CLI: null
 * while loading, empty when unavailable (no signed-in account, an unbound
 * step, or the CLI could not say). Pickers of the same account share one
 * request; switching accounts, or signing one in as someone else, never
 * shows the previous one's models. A new check asks again behind the models
 * already shown. A failure stays until a new picker or a new check of the
 * account asks again. With `kept`, the models it has of the same account
 * and user show instead of loading, for this picker only.
 */
export function useModels(
  engineKey: string,
  accounts: readonly Account[],
  provider: Provider | null,
  accountId: number | null,
  kept?: KeptModels,
): Models {
  return useCatalog(engineKey, source(accounts, provider, accountId), kept);
}

/**
 * A new bot asks for a fresh list on selection and on explicit refresh.
 * Only this picker waits for it before accepting a listed model. Other
 * pickers keep their last answer until the shared request settles.
 */
export function useFreshModels(
  engineKey: string,
  account: Account | undefined,
) {
  const [revision, refresh] = useReducer((n: number) => n + 1, 0);
  const models = useCatalog(engineKey, account, undefined, revision);
  return { models, refresh };
}

function useCatalog(
  engineKey: string,
  found: Account | undefined,
  kept: KeptModels | undefined,
  revision?: number,
): Models {
  const target = found?.id ?? null;
  const user = found?.accountLabel ?? null;
  // A new check of the account subscribes again and asks again.
  const checked = found?.lastCheck ?? null;
  const subscribe = useCallback(
    (listener: () => void) =>
      target === null
        ? () => undefined
        : watch(
            engineKey,
            target,
            user,
            checked,
            kept,
            revision !== undefined,
            listener,
          ),
    [engineKey, target, user, checked, kept, revision],
  );
  const snapshot = useCallback(() => {
    if (target === null) return NONE;
    const entries = shared.get(engineKey);
    if (revision !== undefined && entries?.get(keyOf(target, user))?.refreshing)
      return null;
    return known(entries, target, user) ?? known(kept, target, user);
  }, [engineKey, target, user, kept, revision]);
  return useSyncExternalStore(subscribe, snapshot);
}

/** `model` among `models`; Auto is the CLI's reported default, if any. */
function find(models: Models, model: string): ModelOption | undefined {
  return model === ""
    ? models?.find((option) => option.default)
    : models?.find((option) => option.id === model);
}

/**
 * The effort levels offered for `model` (Auto is not one): those the CLI
 * reports for it, or for its default when `model` is Auto. A step's level
 * missing here stays valid; the picker shows it anyway.
 */
export function effortOptions(
  models: Models,
  model: string,
): readonly string[] {
  return find(models, model)?.efforts ?? NO_EFFORTS;
}

/** Whether the CLI reports a Fast mode for `model`; never for Auto. */
export function supportsFast(models: Models, model: string): boolean {
  return model !== "" && find(models, model)?.fast === true;
}

/** The levels known to be reported, which have a name in every language. */
const LEVELS: ReadonlyMap<string, PlainKey> = new Map<string, PlainKey>([
  ["", "ai.auto"],
  ["none", "ai.effort.none"],
  ["minimal", "ai.effort.minimal"],
  ["low", "ai.effort.low"],
  ["medium", "ai.effort.medium"],
  ["high", "ai.effort.high"],
  ["xhigh", "ai.effort.xhigh"],
  ["max", "ai.effort.max"],
  ["ultra", "ai.effort.ultra"],
]);

/**
 * "Auto" for no level, the name of a known one, else the level itself with a
 * capital and spaces.
 */
export function effortLabel(level: string): string {
  const known = LEVELS.get(level);
  if (known !== undefined) {
    return t(known);
  }
  const words = level.replaceAll(/[-_]+/gu, " ");
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

/** "Auto" for the provider default, the CLI's name, or the ID itself. */
export function modelLabel(models: Models, model: string): string {
  if (model === "") {
    return autoLabel();
  }
  return find(models, model)?.label ?? model;
}
