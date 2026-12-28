import { isLoopback } from "../screen/invite";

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

export interface Template {
  id: string;
  name: string;
  fields: Field[];
}

export interface Item extends Template {
  origin: string;
  bots: number[];
  approval: "ask" | "auto";
  expires_at: number | null;
  provider: string | null;
}

export interface Provider extends Template {
  kind: string;
  node: number | null;
  bots: number[];
}

export interface Activity {
  at: number;
  bot: number;
  origin: string;
  outcome: string;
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
  templates: Template[];
  providers: Provider[];
  activity: Activity[];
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
  | { op: "save_template"; epoch: number; template: Template }
  | { op: "delete_item" | "delete_template" | "delete_provider"; id: string };

/** Never include request data, a response body or a parser diagnostic. */
export class VaultError extends Error {
  readonly status: number;
  constructor(status: number) {
    super("Vault request failed");
    this.status = status;
  }
}

export async function vaultRequest<T>(
  engineKey: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
): Promise<T> {
  if (
    !/^\/api\/vault(?:\/[a-z0-9_-]+)*$/.test(path) ||
    !engineKey ||
    (window.location.protocol !== "https:" &&
      !(
        window.location.protocol === "http:" &&
        isLoopback(window.location.hostname)
      ))
  ) {
    throw new VaultError(403);
  }
  const headers = new Headers({
    Accept: "application/json",
    Authorization: `Bearer ${engineKey}`,
  });
  const payload = body === undefined ? null : JSON.stringify(body);
  if (payload !== null) {
    if (new Blob([payload]).size > 256 * 1024) throw new VaultError(413);
    headers.set("Content-Type", "application/json");
  }
  const response = await fetch(path, {
    method: payload === null ? "GET" : "POST",
    headers,
    body: payload,
    signal: signal ?? null,
    mode: "same-origin",
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
    referrerPolicy: "strict-origin",
  });
  if (!response.ok) throw new VaultError(response.status);
  const limit = 4 * 1024 * 1024;
  if (Number(response.headers.get("Content-Length")) > limit)
    throw new VaultError(502);
  const raw = await response.text();
  if (raw.length > limit) throw new VaultError(502);
  try {
    return JSON.parse(raw) as T;
  } catch {
    throw new VaultError(502);
  }
}

export async function vaultOverview(
  key: string,
  change?: Change,
  signal?: AbortSignal,
) {
  const data = await vaultRequest<VaultOverview>(
    key,
    "/api/vault",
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
      data.templates,
      data.activity,
    ].every(Array.isArray)
  )
    throw new VaultError(502);
  return data;
}
