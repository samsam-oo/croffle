/**
 * AI routes of the engine's JSON API: accounts (metadata only), the per-bot
 * AI choice, the engine-wide helper model, the CLI-driven sign-in, and
 * stopping a reply. Same request rules as the rest of the app
 * (connection/http.ts). Sign-in links and device codes are only returned to
 * the caller; nothing here stores, logs, or puts them in a URL.
 */
import {
  RequestError,
  flag,
  id,
  invalid,
  list,
  record,
  request,
  text,
  type Body,
  type Json,
} from "../connection/http";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { MODEL, isEffort } from "../connection/protocol";
import type { ModelOption } from "./models";

export { RequestError };

export type Provider = "codex" | "claude";
/** The providers an account signs in with: every provider. */
export type AccountProvider = Provider;
export type AccountStatus = "unknown" | "signed_in" | "signed_out";
export type LoginPhase = "waiting" | "done" | "failed";
type LoginAction = "start" | "poll" | "cancel" | "check" | "submit";

/** Account names the engine accepts: letters, digits, spaces, - _ and dots. */
export const LABEL = /^[A-Za-z0-9 ._-]{1,48}$/u;
/** The most steps the engine keeps in one bot's model order. */
export const MAX_STEPS = 512;
/** A device code as the CLI prints it. */
const DEVICE_CODE = /^[A-Za-z0-9-]{1,32}$/u;
/** Who the provider reports the account belongs to, as plain text. */
const ACCOUNT_LABEL = /^[^\p{Cc}\p{Cf}]{1,254}$/u;
/** A model's name as its CLI reports it, as plain text. */
const MODEL_LABEL = /^[^\p{Cc}\p{Cf}]{1,128}$/u;
/** The most models one account's CLI may report. */
const MAX_MODELS = 256;
/** The most effort levels one model may report. */
const MAX_EFFORTS = 32;
/** How long setting a default model may take before it fails, in ms. */
const DEFAULT_LIMIT_MS = 12_000;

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

/**
 * One step of a bot's model order: an account of `provider` with a model,
 * an effort, and Fast mode. A null `accountId` tries every account of
 * `provider`, oldest first, and is only allowed as the bot's single step.
 * A null `provider` is the unbound Auto step (no account, model `""`, no
 * effort or Fast mode): the bot has no AI connected yet, and it too is
 * only allowed alone.
 */
export interface AiStep {
  provider: Provider | null;
  accountId: number | null;
  /** Empty for the provider's default model (Auto). */
  model: string;
  /**
   * An effort level the account's CLI reports for the model (`isEffort`
   * checks its shape); absent (or empty) for the CLI's own default (Auto),
   * which is never written.
   */
  effort?: string | undefined;
  /**
   * Fast mode, only for a named model whose CLI reports it; absent (or
   * false) when off, which is never written.
   */
  fast?: boolean | undefined;
}

/**
 * The AI choice of one bot: the steps the engine tries, in order; never
 * empty. The first step is the bot's own.
 */
export interface BotAi {
  botId: number;
  steps: AiStep[];
}

export interface AiState {
  accounts: Account[];
  bots: BotAi[];
}

/**
 * The account and model for croffle's own small tasks (naming chats and
 * organizing them), one choice for the whole engine. A null `accountId` is
 * Automatic, always with an empty `model`.
 */
export interface HelperModel {
  readonly accountId: number | null;
  /** Empty for the account's default model. */
  readonly model: string;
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

function step(value: Json): AiStep {
  const fields = record(value);
  const model = text(fields["model"]);
  if (!MODEL.test(model)) {
    throw invalid();
  }
  const effort = fields["effort"];
  const fast = fields["fast"];
  if (fields["provider"] === null) {
    // The unbound Auto step: nothing but Auto, and no account.
    if (
      fields["account_id"] !== null ||
      model !== "" ||
      effort !== undefined ||
      (fast !== undefined && fast !== false)
    ) {
      throw invalid();
    }
    return { provider: null, accountId: null, model };
  }
  const found: AiStep = {
    provider: oneOf(fields["provider"], ["codex", "claude"] as const),
    accountId: fields["account_id"] === null ? null : id(fields["account_id"]),
    model,
  };
  if (effort !== undefined) {
    // Auto is an absent effort: null or empty is not.
    if (typeof effort !== "string" || !isEffort(effort)) {
      throw invalid();
    }
    found.effort = effort;
  }
  if (fast !== undefined) {
    // Auto has no Fast mode; which named models do is the CLI's to say.
    if (typeof fast !== "boolean" || (fast && model === "")) {
      throw invalid();
    }
    if (fast) {
      found.fast = true;
    }
  }
  return found;
}

/**
 * Whether `steps` is an order the engine keeps: one to `MAX_STEPS` steps,
 * no account and model twice, and a step without an account only alone.
 */
function validOrder(steps: readonly AiStep[]): boolean {
  const pairs = new Set(
    steps.map((entry) => `${String(entry.accountId)} ${entry.model}`),
  );
  return (
    steps.length > 0 &&
    steps.length <= MAX_STEPS &&
    pairs.size === steps.length &&
    (steps.length === 1 || steps.every((entry) => entry.accountId !== null))
  );
}

function order(value: Json | undefined): AiStep[] {
  const steps = list(value ?? null).map(step);
  if (!validOrder(steps)) {
    throw invalid();
  }
  return steps;
}

/**
 * The order as the engine reads it: Auto effort and Fast mode off are
 * absent, and the unbound step has neither. Throws `invalid` for an order
 * the engine refuses.
 */
function wireOrder(steps: readonly AiStep[]): Body {
  if (!validOrder(steps)) {
    throw invalid();
  }
  return steps.map((entry) =>
    entry.provider === null
      ? { provider: null, account_id: null, model: "" }
      : {
          provider: entry.provider,
          account_id: entry.accountId,
          model: entry.model,
          ...(entry.effort === undefined || entry.effort === ""
            ? {}
            : { effort: entry.effort }),
          ...(entry.fast === true ? { fast: true } : {}),
        },
  );
}

function botAi(value: Json): BotAi {
  const fields = record(value);
  return { botId: id(fields["bot_id"]), steps: order(fields["steps"]) };
}

function modelOption(value: Json): ModelOption {
  const fields = record(value);
  const modelId = text(fields["id"]);
  const label = text(fields["label"]);
  const efforts = list(fields["efforts"] ?? null).map(text);
  if (
    modelId === "" ||
    !MODEL.test(modelId) ||
    !MODEL_LABEL.test(label) ||
    efforts.length > MAX_EFFORTS ||
    new Set(efforts).size !== efforts.length ||
    !efforts.every(isEffort)
  ) {
    throw invalid();
  }
  return {
    id: modelId,
    label,
    efforts,
    fast: flag(fields["fast"]),
    default: flag(fields["default"]),
  };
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
  const fields = record(await request(RpcMethod.AI_GET, key));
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
    record(
      await request(RpcMethod.AI_ACCOUNT_CREATE, key, { provider, label }),
    )["id"],
  );
}

/** Gives an account a new name; same rules as when it was added. */
export async function renameAccount(
  key: string,
  accountId: number,
  label: string,
): Promise<void> {
  ok(
    await request(RpcMethod.AI_ACCOUNT_RENAME, key, {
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
  ok(
    await request(RpcMethod.AI_ACCOUNT_REMOVE, key, { account_id: accountId }),
  );
}

/**
 * Saves the bot's whole model order. An order the engine refuses (no
 * steps, among others) throws `invalid` without a request; the unbound
 * Auto step stands for no AI connected.
 */
export async function saveBotAi(key: string, choice: BotAi): Promise<void> {
  ok(
    await request(RpcMethod.AI_SETTINGS_SET, key, {
      bot_id: choice.botId,
      steps: wireOrder(choice.steps),
    }),
  );
}

/**
 * Makes `choice` the default of a bot no signed-in account answers, and
 * returns its whole order as the engine saved it, the steps it had as
 * fallbacks. `bot` is the order the choice was made on: the engine refuses
 * with `conflict` once that changed or something answers the bot. Asks once
 * and gives up after `DEFAULT_LIMIT_MS`; the engine may still have saved it
 * then, or when its reply is not the order asked for.
 */
export async function setDefaultModel(
  key: string,
  bot: BotAi,
  choice: { readonly accountId: number; readonly model: string },
): Promise<BotAi> {
  const reply = await request(
    RpcMethod.AI_SETTINGS_SET,
    key,
    {
      bot_id: bot.botId,
      expected_steps: wireOrder(bot.steps),
      default_model: { account_id: choice.accountId, model: choice.model },
    },
    undefined,
    DEFAULT_LIMIT_MS,
  );
  ok(reply);
  const steps = order(record(reply)["steps"]);
  if (
    steps[0]?.accountId !== choice.accountId ||
    steps[0].model !== choice.model
  ) {
    throw invalid();
  }
  return { botId: bot.botId, steps };
}

function helperModel(value: Json): HelperModel {
  const fields = record(value);
  const accountId =
    fields["account_id"] === null ? null : id(fields["account_id"]);
  const model = text(fields["model"]);
  if (!MODEL.test(model) || (accountId === null && model !== "")) {
    throw invalid();
  }
  return { accountId, model };
}

export async function getHelperModel(key: string): Promise<HelperModel> {
  return helperModel(await request(RpcMethod.AI_HELPER_GET, key));
}

/** Saves the helper model and returns the engine's stored one. */
export async function saveHelperModel(
  key: string,
  choice: HelperModel,
): Promise<HelperModel> {
  return helperModel(
    await request(RpcMethod.AI_HELPER_SET, key, {
      account_id: choice.accountId,
      model: choice.model,
    }),
  );
}

/**
 * The models the signed-in account's CLI reports, with each one's effort
 * levels and Fast mode, and which one is its default (Auto). Asked of the
 * CLI itself, never a prompt; `refresh` bypasses the engine's cached list.
 */
export async function getModels(
  key: string,
  accountId: number,
  options?: { readonly limitMs?: number; readonly refresh?: true },
): Promise<ModelOption[]> {
  const entries = list(
    record(
      await request(
        RpcMethod.AI_MODELS,
        key,
        options?.refresh
          ? { account_id: accountId, refresh: true }
          : { account_id: accountId },
        undefined,
        options?.limitMs,
      ),
    )["models"] ?? null,
  );
  if (entries.length > MAX_MODELS) {
    throw invalid();
  }
  const models = entries.map(modelOption);
  if (
    new Set(models.map((model) => model.id)).size !== models.length ||
    models.filter((model) => model.default).length > 1
  ) {
    throw invalid();
  }
  return models;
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
      RpcMethod.AI_LOGIN,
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
    await request(RpcMethod.AI_LOGIN, key, {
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
    await request(RpcMethod.TURN_CANCEL, key, {
      session_id: sessionId,
      turn,
    }),
  );
}
