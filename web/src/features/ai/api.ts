/**
 * AI routes of the engine's JSON API: accounts (metadata only), the per-bot
 * AI choice, the CLI-driven sign-in, and stopping a reply. Same request
 * rules as the rest of the app (connection/http.ts). Sign-in links and
 * device codes are only returned to the caller; nothing here stores, logs,
 * or puts them in a URL.
 */
import {
  RequestError,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Json,
} from "../connection/http";

export { RequestError };

export type Provider = "echo" | "codex" | "claude";
export type AccountProvider = Exclude<Provider, "echo">;
export type AccountStatus = "unknown" | "signed_in" | "signed_out";
export type LoginPhase = "waiting" | "done" | "failed";
type LoginAction = "start" | "poll" | "cancel" | "check" | "submit";

/** Account names the engine accepts: letters, digits, spaces, - _ and dots. */
export const LABEL = /^[A-Za-z0-9 ._-]{1,48}$/u;
/** Model names the engine accepts; empty means the provider's default. */
export const MODEL = /^(?:[A-Za-z0-9][A-Za-z0-9._:-]{0,95})?$/u;
/** A device code as the CLI prints it. */
const DEVICE_CODE = /^[A-Za-z0-9-]{1,32}$/u;
/** Who the provider reports the account belongs to, as plain text. */
const ACCOUNT_LABEL = /^[^\p{Cc}\p{Cf}]{1,254}$/u;

/** One signed-in CLI profile on the engine; never its credentials. */
export interface Account {
  id: number;
  provider: AccountProvider;
  label: string;
  status: AccountStatus;
  /** Unix seconds of the last status check, or null if never checked. */
  lastCheck: number | null;
  /** E-mail or user name the provider reported, if any. */
  accountLabel: string | null;
}

/** The effective AI choice of one bot. */
export interface BotAi {
  botId: number;
  provider: Provider;
  /** Empty for the provider's default model. */
  model: string;
  /** Account ids in fallback order; empty tries every account of `provider`. */
  accounts: number[];
}

export interface AiState {
  accounts: Account[];
  bots: BotAi[];
}

/** A running sign-in as the initiating device sees it. */
export interface Login {
  phase: LoginPhase;
  /** Official sign-in page to open, while waiting. */
  url: string | null;
  /** Device code to enter on that page (Codex), while waiting. */
  code: string | null;
}

function oneOf<T extends string>(
  value: Json | undefined,
  allowed: readonly T[],
) {
  const found = allowed.find((entry) => entry === value);
  if (found === undefined) {
    throw invalid();
  }
  return found;
}

/** Null, or text matching `pattern`. */
function optionalText(value: Json | undefined, pattern: RegExp): string | null {
  if (value === null) {
    return null;
  }
  const found = text(value);
  if (!pattern.test(found)) {
    throw invalid();
  }
  return found;
}

/** Null, or Unix seconds. */
function optionalTime(value: Json | undefined): number | null {
  if (value === null) {
    return null;
  }
  if (
    typeof value !== "bigint" ||
    value < 0n ||
    value > BigInt(Number.MAX_SAFE_INTEGER)
  ) {
    throw invalid();
  }
  return Number(value);
}

function account(value: Json): Account {
  const fields = record(value);
  const label = text(fields["label"]);
  if (!LABEL.test(label)) {
    throw invalid();
  }
  return {
    id: id(fields["id"]),
    provider: oneOf(fields["provider"], ["codex", "claude"] as const),
    label,
    status: oneOf(fields["status"], [
      "unknown",
      "signed_in",
      "signed_out",
    ] as const),
    lastCheck: optionalTime(fields["last_check"]),
    accountLabel: optionalText(fields["account_label"], ACCOUNT_LABEL),
  };
}

function botAi(value: Json): BotAi {
  const fields = record(value);
  const provider = oneOf(fields["provider"], [
    "echo",
    "codex",
    "claude",
  ] as const);
  const model = text(fields["model"]);
  const accounts = list(fields["accounts"] ?? null).map(id);
  if (
    !MODEL.test(model) ||
    new Set(accounts).size !== accounts.length ||
    (provider === "echo" && (model !== "" || accounts.length > 0))
  ) {
    throw invalid();
  }
  return { botId: id(fields["bot_id"]), provider, model, accounts };
}

/** An https link without credentials, port, or fragment; else null. */
function signInUrl(value: Json | undefined): string | null {
  if (value === null) {
    return null;
  }
  let url: URL;
  try {
    url = new URL(text(value));
  } catch {
    throw invalid();
  }
  if (
    url.protocol !== "https:" ||
    url.username !== "" ||
    url.password !== "" ||
    url.port !== "" ||
    url.hash !== ""
  ) {
    throw invalid();
  }
  return url.href;
}

function login(value: Json): Login {
  const fields = record(value);
  const phase = oneOf(fields["phase"], ["waiting", "done", "failed"] as const);
  const url = signInUrl(fields["url"]);
  const code = optionalText(fields["code"], DEVICE_CODE);
  // Links and codes only matter while waiting; drop them otherwise.
  return phase === "waiting"
    ? { phase, url, code }
    : { phase, url: null, code: null };
}

function ok(value: Json): void {
  if (record(value)["ok"] !== true) {
    throw invalid();
  }
}

export async function getAi(key: string): Promise<AiState> {
  const fields = record(await request("GET", "/api/ai", key));
  return {
    accounts: list(fields["accounts"] ?? null).map(account),
    bots: list(fields["bots"] ?? null).map(botAi),
  };
}

/** Adds an account (no sign-in yet) and returns its id. */
export async function createAccount(
  key: string,
  provider: AccountProvider,
  label: string,
): Promise<number> {
  return id(
    record(await request("POST", "/api/ai/accounts", key, { provider, label }))[
      "id"
    ],
  );
}

/** Gives an account a new name; same rules as when it was added. */
export async function renameAccount(
  key: string,
  accountId: number,
  label: string,
): Promise<void> {
  ok(
    await request("POST", "/api/ai/rename", key, {
      account_id: accountId,
      label,
    }),
  );
}

/** Deletes the account's sign-in files on the engine, then the account. */
export async function removeAccount(
  key: string,
  accountId: number,
): Promise<void> {
  ok(await request("POST", "/api/ai/remove", key, { account_id: accountId }));
}

export async function saveBotAi(key: string, choice: BotAi): Promise<void> {
  ok(
    await request("POST", "/api/ai/settings", key, {
      bot_id: choice.botId,
      provider: choice.provider,
      model: choice.model,
      accounts: choice.accounts,
    }),
  );
}

/**
 * One step of the CLI sign-in: start, poll, cancel, or check the stored
 * status. `submit` sends the code a Claude sign-in page shows, once.
 * `botId` names the bot the user signs in for (start only): a first
 * sign-in may make its provider that bot's default.
 */
export async function signIn(
  key: string,
  accountId: number,
  action: Exclude<LoginAction, "submit">,
  botId?: number,
): Promise<Login> {
  return login(
    await request(
      "POST",
      "/api/ai/login",
      key,
      action === "start" && botId !== undefined
        ? { account_id: accountId, action, bot_id: botId }
        : { account_id: accountId, action },
    ),
  );
}

/** Hosts of the providers' own sign-in pages; the engine checks the paths. */
const OFFICIAL_HOSTS: Readonly<Record<AccountProvider, readonly string[]>> = {
  codex: ["auth.openai.com"],
  claude: ["claude.ai", "claude.com", "platform.claude.com"],
};

/** Whether `url` (already a checked https link) is `provider`'s own page. */
export function official(provider: AccountProvider, url: string): boolean {
  return OFFICIAL_HOSTS[provider].includes(new URL(url).hostname);
}

export async function submitCode(
  key: string,
  accountId: number,
  code: string,
): Promise<Login> {
  return login(
    await request("POST", "/api/ai/login", key, {
      account_id: accountId,
      action: "submit",
      code,
    }),
  );
}

/** Stops the reply of `turn` (the cursor of its `ai_started` event). */
export async function cancelTurn(
  key: string,
  sessionId: bigint,
  turn: bigint,
): Promise<void> {
  ok(
    await request("POST", "/api/ai/cancel", key, {
      session_id: sessionId,
      turn,
    }),
  );
}
