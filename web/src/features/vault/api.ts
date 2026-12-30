import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { invoke } from "../connection/domainRpc";
import { RpcError } from "../connection/rpc";
import type { Access } from "../settings/mcp";
import { kindTexts } from "./schema";

export interface Field {
  id: string;
  label: string;
  kind:
    | "text"
    | "email"
    | "url"
    | "password"
    | "concealed"
    | "otp"
    | "api_key"
    | "ssh_key"
    | "file"
    | "custom";
}

interface VaultEntry {
  id: string;
  name: string;
  fields: Field[];
}

export interface Item extends VaultEntry {
  origin: string;
  bots: Access;
  approval: "ask" | "auto";
  /** Bots may type the values into desktop apps, whatever the origin. */
  desktop: boolean;
  expires_at: number | null;
  provider: string | null;
}

export interface Provider extends VaultEntry {
  kind: string;
  node: number | null;
  bots: Access;
}

/** The bots that have both. */
export function commonAccess(one: Access, other: Access): Access {
  if (one === null) return other;
  return other === null ? one : one.filter((id) => other.includes(id));
}

export interface Activity {
  at: number;
  bot: number;
  origin: string;
  outcome: string;
}

export interface TrustedSite {
  id: string;
  bot: number;
  /** Where the login may be used, not the site it belongs to. */
  origin: string;
  name: string;
  /** A saved login's own site, or the live provider's name. */
  source: string;
}

export interface VaultOverview {
  locked: boolean;
  epoch: number;
  key_version: number;
  protected_bots: number[];
  provider_states: Record<
    string,
    "ready" | "offline" | "unavailable" | "failed" | "untested"
  >;
  items: Item[];
  providers: Provider[];
  activity: Activity[];
  /** Absent from engines without site trust. */
  trusted_sites?: TrustedSite[];
  available: Pick<Provider, "kind" | "node" | "fields">[];
}

export type ControlAction = "unlock" | "rotate_key";

export type Change =
  | { op: "lock" }
  | { op: ControlAction; epoch: number }
  | {
      op: "save_item";
      epoch: number;
      item: Item;
      values: Record<string, string>;
    }
  | {
      op: "save_provider";
      epoch: number;
      provider: Provider;
      values: Record<string, string>;
    }
  | {
      op: "edit_provider_item";
      epoch: number;
      id: string;
      edit: {
        vault: string;
        item: string;
        version: number;
        no_passkey: true;
        title?: string;
        website?: string;
        values: Record<string, string>;
      };
    }
  | {
      op: "delete_item" | "delete_provider" | "revoke_trusted_site";
      id: string;
    };

/** Never include request data, a response body or a parser diagnostic. */
export class VaultError extends Error {
  readonly status: number;
  constructor(status: number) {
    super("Vault request failed");
    this.status = status;
  }
}

type VaultMethod =
  | typeof RpcMethod.VAULT_GET
  | typeof RpcMethod.VAULT_CHANGE
  | typeof RpcMethod.VAULT_REQUESTS_GET
  | typeof RpcMethod.VAULT_REQUESTS_CHANGE;

export async function vaultRequest<T>(
  engineKey: string,
  method: VaultMethod,
  body?: unknown,
  signal?: AbortSignal,
): Promise<T> {
  if (
    ![
      RpcMethod.VAULT_GET,
      RpcMethod.VAULT_CHANGE,
      RpcMethod.VAULT_REQUESTS_GET,
      RpcMethod.VAULT_REQUESTS_CHANGE,
    ].includes(method) ||
    !engineKey ||
    (window.location.protocol !== "https:" &&
      window.location.protocol !== "http:")
  ) {
    throw new VaultError(403);
  }
  try {
    const payload = body === undefined ? undefined : JSON.stringify(body);
    if (payload !== undefined && new Blob([payload]).size > 256 * 1024)
      throw new VaultError(413);
    const limit = 4 * 1024 * 1024;
    const response = await invoke(engineKey, method, {
      ...(payload === undefined ? {} : { body: payload }),
      ...(signal === undefined ? {} : { signal }),
      maxBytes: limit,
      timeoutMs: 180_000,
    });
    if (response.status < 200 || response.status >= 300)
      throw new VaultError(response.status);
    if (response.raw.length > limit || response.mime !== "")
      throw new VaultError(502);
    return JSON.parse(response.raw) as T;
  } catch (error) {
    if (error instanceof VaultError) throw error;
    // Keep revocation actionable without exposing transport diagnostics.
    if (error instanceof RpcError && error.code === "unauthorized")
      throw new VaultError(401);
    // Neither codecs nor transport diagnostics may expose secret material.
    throw new VaultError(502);
  }
}

export type Browse =
  | { action: "test" }
  | { action: "vaults" }
  | { action: "items"; vault: string }
  | { action: "fields"; vault: string; item: string };

export interface CatalogEntry {
  id: string;
  label: string;
  username?: string;
  version?: number;
  website_editable?: true;
}

export interface CatalogField extends Field {
  editable?: true;
}

export const editableKinds: readonly Field["kind"][] = [
  "text",
  "email",
  "password",
  "concealed",
  "url",
];

export type Catalog =
  | { action: "test" }
  | {
      action: "vaults" | "items";
      entries: CatalogEntry[];
      /** Some items could not be read or did not fit. */
      partial: boolean;
    }
  | { action: "fields"; entries: CatalogField[] };

export type BrowseProvider = (
  provider: Provider,
  browse: Browse,
  signal: AbortSignal,
) => Promise<Catalog>;

function isEntry(value: unknown): value is CatalogEntry {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    typeof value.id === "string" &&
    "label" in value &&
    typeof value.label === "string" &&
    value.label.trim() !== ""
  );
}

export function validTitle(text: string) {
  return (
    text.trim() !== "" &&
    !/[\p{Cc}\u2028-\u202e\u2066-\u2069]/u.test(text) &&
    // Each UTF-16 code unit needs at most three UTF-8 bytes.
    (text.length * 3 <= 512 || new Blob([text]).size <= 512)
  );
}

export function validUsername(text: unknown) {
  return (
    typeof text === "string" &&
    validTitle(text) &&
    !text.includes("://") &&
    !text.trimStart().startsWith("ops_")
  );
}

function validItemMetadata(entry: CatalogEntry) {
  const { username, version } = entry;
  const website: unknown = entry.website_editable;
  return (
    Object.keys(entry).length ===
      2 +
        Number(username !== undefined) +
        Number(version !== undefined) +
        Number(website !== undefined) &&
    (username === undefined || validUsername(username)) &&
    (version === undefined || (Number.isSafeInteger(version) && version > 0)) &&
    (website === undefined || (website === true && version !== undefined))
  );
}

const dashlaneItem =
  /^[0-9A-F]{8}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{12}$/;

function validField(
  provider: string,
  id: string,
  kind: string,
): kind is Field["kind"] {
  if (provider === "dcli")
    return (
      (id === "username" && (kind === "text" || kind === "email")) ||
      (id === "password" && kind === "password") ||
      (id === "otp" && kind === "otp")
    );
  return (
    provider === "op" &&
    Object.hasOwn(kindTexts, kind) &&
    /^[A-Za-z0-9._ -]+(?:\/[A-Za-z0-9._ -]+)?$/.test(id)
  );
}

/** Only accept the metadata for the requested level. */
export async function browseProvider(
  engineKey: string,
  epoch: number,
  { id, kind }: Provider,
  browse: Browse,
  signal: AbortSignal,
): Promise<Catalog> {
  const response = await vaultRequest<{
    entries: unknown[];
    partial?: unknown;
  } | null>(
    engineKey,
    RpcMethod.VAULT_CHANGE,
    { op: "browse_provider", epoch, id, browse },
    signal,
  );
  const entries = response?.entries;
  if (
    !Array.isArray(entries) ||
    !entries.every(isEntry) ||
    new Set(entries.map((entry) => entry.id)).size !== entries.length
  )
    throw new VaultError(502);

  const { action } = browse;
  if (action === "test") {
    if (entries.length !== 0) throw new VaultError(502);
    return { action };
  }
  if (action === "fields") {
    if (
      !entries.every(
        (entry): entry is CatalogField =>
          "kind" in entry &&
          typeof entry.kind === "string" &&
          validField(kind, entry.id, entry.kind) &&
          ("editable" in entry
            ? kind === "op" &&
              entry.editable === true &&
              editableKinds.includes(entry.kind) &&
              Object.keys(entry).length === 4
            : Object.keys(entry).length === 3),
      )
    )
      throw new VaultError(502);
    return { action, entries };
  }
  if (
    !entries.every(
      (entry) =>
        (kind === "op" && action === "items"
          ? validItemMetadata(entry)
          : Object.keys(entry).length === 2) &&
        (kind === "dcli"
          ? action === "vaults"
            ? entry.id === "dashlane" && entry.label === "Dashlane"
            : dashlaneItem.test(entry.id)
          : kind === "op" && /^[A-Za-z0-9]{26}$/.test(entry.id)),
    )
  )
    throw new VaultError(502);
  return { action, entries, partial: response?.partial === true };
}

function hasValidAccess({ bots }: { bots: unknown }) {
  return (
    bots === null || (Array.isArray(bots) && bots.every(Number.isSafeInteger))
  );
}

export async function vaultOverview(
  key: string,
  change?: Change,
  signal?: AbortSignal,
) {
  const data = await vaultRequest<VaultOverview>(
    key,
    change === undefined ? RpcMethod.VAULT_GET : RpcMethod.VAULT_CHANGE,
    change,
    signal,
  );
  if (
    typeof data.locked !== "boolean" ||
    !Number.isSafeInteger(data.epoch) ||
    !Number.isSafeInteger(data.key_version) ||
    Object.is(data.provider_states, null) ||
    typeof data.provider_states !== "object" ||
    Array.isArray(data.provider_states) ||
    ![
      data.protected_bots,
      data.items,
      data.providers,
      data.available,
      data.activity,
      data.trusted_sites ?? [],
    ].every(Array.isArray) ||
    !data.items.every(hasValidAccess) ||
    !data.providers.every(hasValidAccess)
  )
    throw new VaultError(502);
  return data;
}
