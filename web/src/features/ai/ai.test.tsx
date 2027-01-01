import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { BotIcon } from "lucide-react";
import { StrictMode, useEffect, type ComponentProps } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { pressTwice } from "../../test/press";
import { openOptions, pickOption } from "../../test/select";
import {
  Input,
  SettingsJumpContext,
  SettingsShell,
  type SettingsShellSection,
  type SettingsTarget,
} from "../../ui";
import type { Bot } from "../connection";
import { AiSection } from "./AiSection";
import { AiSettings } from "./aiSettings";
import { cancelTurn } from "./api";
import { POLL_MS, VERIFY_MS } from "./login";
import { LoginDialog } from "./LoginDialog";
import { autoLabel, effortLabel } from "./models";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-ai-tests";
/**
 * Fake sign-in values on the providers' official hosts, as the engine
 * passes them on; no real sign-in state or code.
 */
const CODEX_URL = "https://auth.openai.com/codex/device";
/** Shaped like the pinned CLI's link: one opaque query token. */
const CLAUDE_URL =
  "https://claude.ai/oauth/authorize?fakeOpaqueToken_for-tests_0123456789abcdefABCDEF";
const DEVICE_CODE = "FAKE-0000";
const PAGE_CODE = "fake-page-code-for-tests";

const BOTS: Bot[] = [
  { id: 1, name: "Helper", sessionId: 11n },
  { id: 2, name: "Second", sessionId: 12n },
];

interface FakeAccount {
  id: number;
  provider: "codex" | "claude";
  label: string;
  status: "unknown" | "signed_in" | "signed_out";
  last_check: number | null;
  account_label: string | null;
}

/**
 * One model to try; a null account means every account of the provider.
 * No `effort` is Auto; no `fast` is Fast mode off. A null provider is the
 * unbound Auto step of a bot no account answers yet.
 */
interface FakeAnswer {
  readonly id: string;
  readonly question: string;
  readonly answer: unknown;
  readonly saved_at_ms: number;
}

interface FakeStep {
  provider: string | null;
  account_id: number | null;
  model: string;
  effort?: string;
  fast?: boolean;
}

/** A model as an account's CLI reports it to the engine. */
interface FakeModel {
  id: string;
  label: string;
  efforts: string[];
  fast: boolean;
  default: boolean;
}

/**
 * Synthetic catalogs, made up for these tests: no CLI has these IDs,
 * labels, or levels, so whatever the pickers show came from the engine.
 */
const CODEX_CATALOG: readonly FakeModel[] = [
  {
    id: "fake-codex-alpha",
    label: "Fake Alpha",
    efforts: ["low", "high"],
    fast: false,
    default: true,
  },
  {
    id: "fake-codex-beta",
    label: "Fake Beta",
    efforts: ["low", "medium", "zesty"],
    fast: true,
    default: false,
  },
  {
    id: "fake-codex-gamma",
    label: "Fake Gamma",
    efforts: [],
    fast: false,
    default: false,
  },
];
const CLAUDE_CATALOG: readonly FakeModel[] = [
  {
    id: "fake-claude-dawn",
    label: "Fake Dawn",
    efforts: ["low", "medium", "deep-think"],
    fast: false,
    default: true,
  },
  {
    id: "fake-claude-dusk",
    label: "Fake Dusk",
    efforts: ["low", "max"],
    fast: true,
    default: false,
  },
];

/** The engine's own check of an effort: its shape only, never a list. */
const EFFORT = /^[a-z][a-z0-9_-]{0,31}$/u;

/**
 * Whether the engine stores `steps`: never none, the unbound Auto step only
 * alone and bare, a well-formed effort, and Fast mode only with a model.
 */
function engineSteps(steps: readonly FakeStep[]): boolean {
  return (
    steps.length > 0 &&
    steps.every((entry) => {
      const { provider, effort, fast } = entry;
      if (provider === null) {
        return (
          steps.length === 1 &&
          entry.account_id === null &&
          entry.model === "" &&
          effort === undefined &&
          fast === undefined
        );
      }
      return (
        (provider === "codex" || provider === "claude") &&
        (effort === undefined ||
          (typeof effort === "string" && EFFORT.test(effort))) &&
        (fast !== true || entry.model !== "")
      );
    })
  );
}

interface FakeBot {
  bot_id: number;
  /** Tried in order; never empty. */
  steps: FakeStep[];
}

function step(
  provider: FakeAccount["provider"],
  accountId: number | null,
  model = "",
  extra: { readonly effort?: string; readonly fast?: boolean } = {},
): FakeStep {
  return { provider, account_id: accountId, model, ...extra };
}

/** The step of a bot no account answers yet: Auto, to be bound later. */
function unbound(): FakeStep {
  return { provider: null, account_id: null, model: "" };
}

type FakeMode = "auto" | "manual";

/** One bot's approval policy as the engine stores and answers it. */
interface FakePolicy {
  commands: FakeMode;
  mcp: FakeMode;
  mcp_setup: FakeMode;
  computer: FakeMode;
  channels: FakeMode;
  soul: FakeMode;
  skills: FakeMode;
  schedules: FakeMode;
  bots: FakeMode;
  manage: FakeMode;
}

const POLICY_KINDS = [
  "commands",
  "mcp",
  "mcp_setup",
  "computer",
  "channels",
  "soul",
  "skills",
  "schedules",
  "bots",
  "manage",
] as const satisfies readonly (keyof FakePolicy)[];

function policy(mode: FakeMode, extra: Partial<FakePolicy> = {}): FakePolicy {
  return {
    commands: mode,
    mcp: mode,
    mcp_setup: mode,
    computer: mode,
    channels: mode,
    soul: mode,
    skills: mode,
    schedules: mode,
    bots: mode,
    manage: mode,
    ...extra,
  };
}

const DEFAULT_POLICY = policy("auto");

/** The engine's strict check of a policy: all ten kinds, nothing else. */
function enginePolicy(value: unknown): value is FakePolicy {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return false;
  }
  const entries = Object.entries(value);
  return (
    entries.length === POLICY_KINDS.length &&
    entries.every(
      ([kind, mode]) =>
        (POLICY_KINDS as readonly string[]).includes(kind) &&
        (mode === "auto" || mode === "manual"),
    )
  );
}

/** What one bot learns as the engine stores and answers it. */
interface FakeLearning {
  memory: boolean;
  dream: boolean;
  dream_hour: number;
  dream_zone: string;
  skills: boolean;
  skill_steps: number;
  auto_enable: boolean;
}

/** What a bot learns until it is changed, with `extra` fields changed. */
function learning(extra: Partial<FakeLearning> = {}): FakeLearning {
  return {
    memory: true,
    dream: true,
    dream_hour: 3,
    dream_zone: "UTC",
    skills: true,
    skill_steps: 10,
    auto_enable: true,
    ...extra,
  };
}

/** The engine's strict check of what a bot learns. */
function engineLearning(value: unknown): value is FakeLearning {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const {
    memory,
    dream,
    dream_hour: hour,
    dream_zone: zone,
    skills,
    skill_steps: steps,
    auto_enable: enable,
    ...rest
  } = value as Record<string, unknown>;
  return (
    Object.keys(rest).length === 0 &&
    [memory, dream, skills, enable].every(
      (field) => typeof field === "boolean",
    ) &&
    typeof hour === "number" &&
    Number.isInteger(hour) &&
    hour >= 0 &&
    hour <= 23 &&
    typeof zone === "string" &&
    zone.length > 0 &&
    typeof steps === "number" &&
    Number.isInteger(steps) &&
    steps >= 3 &&
    steps <= 100
  );
}

interface Call {
  method: string;
  path: string;
  body: Record<string, unknown> | null;
}

const server = {
  accounts: [] as FakeAccount[],
  bots: [] as FakeBot[],
  /** The running sign-in, if any. */
  login: null as { accountId: number; polls: number } | null,
  /** Error code answered to a sign-in start, when set. */
  startError: null as string | null,
  /** Error code answered to a removal, when set. */
  removeError: null as string | null,
  /** Error code answered to a bot's AI choice, when set. */
  settingsError: null as string | null,
  /**
   * Each bot's stored approval policy; a bot missing here answers the
   * engine's fallback, every kind Auto.
   */
  approvals: new Map<number, FakePolicy>(),
  /** Error code answered to an approval policy write, when set. */
  approvalsError: null as string | null,
  /** Each bot's stored asking mode; a bot missing here is on Balanced. */
  asking: new Map<number, string>(),
  /** What each bot remembers of answers, the newest first. */
  answers: new Map<number, readonly FakeAnswer[]>(),
  /** What each bot learns; a bot missing here learns everything. */
  learning: new Map<number, FakeLearning>(),
  dreams: [] as { bot_id: number; ideas: string[]; expires_at_ms: number }[],
  /** A bot missing here may manage croffle. */
  permissions: new Map<number, { manage: boolean }>(),
  /** The stored helper model; null account and "" for Automatic. */
  helper: { account_id: null as number | null, model: "" },
  /**
   * The models each account's CLI reports, by account ID; an account
   * missing here reports its provider's catalog, a null one nothing.
   */
  models: new Map<number, readonly FakeModel[] | null>(),
  /** A cancel finds the sign-in already done. */
  cancelDone: false,
  /** Sign-in link returned by start instead of the official one. */
  url: null as string | null,
  /**
   * Answers to these login actions, paths, or "METHOD path" routes wait
   * until released.
   */
  gates: new Map<string, Promise<void>>(),
  /**
   * Sign-in actions, paths, or "METHOD path" routes whose requests never
   * reach the engine.
   */
  offline: new Set<string>(),
  nextId: 20,
  calls: [] as Call[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function waiting(account: FakeAccount) {
  return {
    phase: "waiting",
    url: server.url ?? (account.provider === "codex" ? CODEX_URL : CLAUDE_URL),
    code: account.provider === "codex" ? DEVICE_CODE : null,
  };
}

function signedIn(account: FakeAccount) {
  account.status = "signed_in";
  account.last_check = 1_800_000_000;
  account.account_label = "user@example.test";
  server.login = null;
  return { phase: "done", url: null, code: null };
}

function handle(path: string, init: RequestInit): Response {
  const headers = new Headers(init.headers);
  if (headers.get("Authorization") !== `Bearer ${KEY}` || path.includes(KEY)) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  const body =
    typeof init.body === "string"
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;
  server.calls.push({ method, path, body });
  const account = server.accounts.find(
    (entry) => entry.id === body?.["account_id"],
  );
  switch (`${method} ${path}`) {
    case "GET /api/chat/auto-organize":
      return json(200, { enabled: true });
    case "GET /api/ai":
      return json(200, { accounts: server.accounts, bots: server.bots });
    case "POST /api/ai/accounts": {
      const id = server.nextId;
      server.nextId += 1;
      server.accounts.push({
        id,
        provider: body?.["provider"] as FakeAccount["provider"],
        label: String(body?.["label"]),
        status: "unknown",
        last_check: null,
        account_label: null,
      });
      return json(201, { id });
    }
    case "POST /api/ai/rename":
      if (
        account === undefined ||
        !/^[A-Za-z0-9 ._-]{1,48}$/u.test(String(body?.["label"]))
      ) {
        return json(400, { error: "invalid" });
      }
      account.label = String(body?.["label"]);
      return json(200, { ok: true });
    case "POST /api/ai/settings": {
      const bot = server.bots.find(
        (entry) => entry.bot_id === body?.["bot_id"],
      );
      if (bot === undefined) {
        return json(400, { error: "invalid" });
      }
      if (server.settingsError !== null) {
        return json(server.settingsError === "limited" ? 429 : 400, {
          error: server.settingsError,
        });
      }
      const steps = body?.["steps"] as FakeStep[];
      if (!engineSteps(steps)) {
        return json(400, { error: "invalid" });
      }
      bot.steps = steps;
      return json(200, { ok: true });
    }
    case "GET /api/ai/helper":
      return json(200, server.helper);
    case "POST /api/ai/helper": {
      const id = body?.["account_id"];
      const model = body?.["model"];
      if (
        Object.keys(body ?? {}).length !== 2 ||
        (id === null ? model !== "" : account === undefined)
      ) {
        return json(400, { error: "invalid" });
      }
      if (account !== undefined && account.status !== "signed_in") {
        return json(409, { error: "conflict" });
      }
      server.helper = {
        account_id: account?.id ?? null,
        model: String(model),
      };
      return json(200, server.helper);
    }
    case "GET /api/ai/approvals":
      // Every bot's effective policy, in ID order.
      return json(200, {
        bots: server.bots
          .map((entry) => entry.bot_id)
          .toSorted((a, b) => a - b)
          .map((id) => ({
            bot_id: id,
            approvals: server.approvals.get(id) ?? DEFAULT_POLICY,
          })),
      });
    case "POST /api/ai/approvals": {
      const id = body?.["bot_id"];
      const approvals = body?.["approvals"];
      if (
        typeof id !== "number" ||
        !server.bots.some((entry) => entry.bot_id === id) ||
        Object.keys(body ?? {}).length !== 2 ||
        !enginePolicy(approvals)
      ) {
        return json(400, { error: "invalid" });
      }
      if (server.approvalsError !== null) {
        return json(server.approvalsError === "limited" ? 429 : 400, {
          error: server.approvalsError,
        });
      }
      server.approvals.set(id, { ...approvals });
      return json(200, { ok: true });
    }
    case "GET /api/ai/asking":
      return json(200, {
        bots: server.bots
          .map((entry) => entry.bot_id)
          .toSorted((a, b) => a - b)
          .map((id) => ({
            bot_id: id,
            mode: server.asking.get(id) ?? "balanced",
          })),
      });
    case "GET /api/ai/images":
      return json(200, {
        bots: server.bots
          .map((entry) => entry.bot_id)
          .toSorted((a, b) => a - b)
          .map((id) => ({ bot_id: id, images: { mode: "auto" } })),
      });
    case "POST /api/ai/asking": {
      const id = body?.["bot_id"];
      const mode = body?.["mode"];
      if (
        typeof id !== "number" ||
        !server.bots.some((entry) => entry.bot_id === id) ||
        Object.keys(body ?? {}).length !== 2
      ) {
        return json(400, { error: "invalid" });
      }
      if (body?.["forget"] === true) {
        server.answers.delete(id);
        return json(200, { ok: true });
      }
      if (
        typeof mode !== "string" ||
        !["autonomous", "balanced", "collaborative"].includes(mode)
      ) {
        return json(400, { error: "invalid" });
      }
      server.asking.set(id, mode);
      return json(200, { ok: true });
    }
    case "POST /api/ai/asking/answers": {
      const all = server.answers.get(Number(body?.["bot_id"])) ?? [];
      const from =
        all.findIndex((answer) => answer.id === body?.["before"]) + 1;
      const end = from + Number(body?.["limit"]);
      const answers = all.slice(from, end);
      return json(200, {
        answers,
        total: all.length,
        next: end < all.length ? answers.at(-1)?.id : null,
      });
    }
    case "POST /api/ai/asking/answers/delete": {
      const id = Number(body?.["bot_id"]);
      const kept = server.answers.get(id) ?? [];
      const left = kept.filter((answer) => answer.id !== body?.["id"]);
      if (left.length === kept.length) return json(400, { error: "invalid" });
      server.answers.set(id, left);
      return json(200, { ok: true });
    }
    case "GET /api/ai/dreams":
      return json(200, { bots: server.dreams });
    case "POST /api/ai/dreams": {
      const batch = server.dreams.find(
        (entry) => entry.bot_id === body?.["bot_id"],
      );
      const idea = body?.["idea"];
      if (
        body === null ||
        batch === undefined ||
        typeof idea !== "string" ||
        !batch.ideas.includes(idea) ||
        batch.expires_at_ms !== body["expires_at_ms"]
      ) {
        return json(409, { error: "conflict" });
      }
      if (body["cron"] === "invalid") return json(400, { error: "invalid" });
      batch.ideas = batch.ideas.filter((entry) => entry !== idea);
      if (batch.ideas.length === 0)
        server.dreams = server.dreams.filter((entry) => entry !== batch);
      if (body["op"] === "later") batch.expires_at_ms -= 1;
      return json(
        200,
        body["op"] === "schedule" || body["op"] === "skill"
          ? { ok: true, id: 42 }
          : { ok: true },
      );
    }
    case "GET /api/ai/learning":
      return json(200, {
        bots: server.bots
          .map((entry) => entry.bot_id)
          .toSorted((a, b) => a - b)
          .map((id) => ({
            bot_id: id,
            learning: server.learning.get(id) ?? learning(),
          })),
      });
    case "POST /api/ai/learning": {
      const id = body?.["bot_id"];
      const chosen = body?.["learning"];
      if (
        typeof id !== "number" ||
        !server.bots.some((entry) => entry.bot_id === id) ||
        Object.keys(body ?? {}).length !== 2 ||
        !engineLearning(chosen)
      ) {
        return json(400, { error: "invalid" });
      }
      server.learning.set(id, { ...chosen });
      return json(200, { ok: true });
    }
    case "GET /api/ai/permissions":
      return json(200, {
        bots: server.bots
          .map((entry) => entry.bot_id)
          .toSorted((a, b) => a - b)
          .map((id) => ({
            bot_id: id,
            permissions: server.permissions.get(id) ?? { manage: true },
          })),
      });
    case "POST /api/ai/permissions": {
      const id = body?.["bot_id"];
      const chosen = body?.["permissions"];
      if (
        typeof id !== "number" ||
        !server.bots.some((entry) => entry.bot_id === id) ||
        Object.keys(body ?? {}).length !== 2 ||
        typeof chosen !== "object" ||
        chosen === null ||
        Object.keys(chosen).length !== 1 ||
        !("manage" in chosen) ||
        typeof chosen.manage !== "boolean"
      ) {
        return json(400, { error: "invalid" });
      }
      server.permissions.set(id, { manage: chosen.manage });
      return json(200, { ok: true });
    }
    case "POST /api/ai/models": {
      if (account === undefined) {
        return json(400, { error: "invalid" });
      }
      const models = server.models.has(account.id)
        ? server.models.get(account.id)
        : account.provider === "codex"
          ? CODEX_CATALOG
          : CLAUDE_CATALOG;
      return models === null || models === undefined
        ? json(503, { error: "unavailable" })
        : json(200, { models });
    }
    case "POST /api/ai/remove":
      if (server.removeError !== null) {
        return json(409, { error: server.removeError });
      }
      server.accounts = server.accounts.filter((entry) => entry !== account);
      // The engine drops every step that used the account; an order left
      // empty goes back to the unbound Auto step.
      for (const bot of server.bots) {
        bot.steps = bot.steps.filter(
          (entry) => entry.account_id !== body?.["account_id"],
        );
        if (bot.steps.length === 0) {
          bot.steps = [unbound()];
        }
      }
      return json(200, { ok: true });
    case "POST /api/ai/login":
      if (account === undefined) {
        return json(400, { error: "invalid" });
      }
      switch (body?.["action"]) {
        case "start":
          if (server.startError !== null) {
            return json(503, { error: server.startError });
          }
          // A started sign-in drops the previous identity until it ends.
          account.status = "signed_out";
          account.account_label = null;
          server.login = { accountId: account.id, polls: 0 };
          return json(200, waiting(account));
        case "poll":
          if (server.login?.accountId !== account.id) {
            return json(409, { error: "conflict" });
          }
          server.login.polls += 1;
          return json(
            200,
            account.provider === "codex" && server.login.polls >= 2
              ? signedIn(account)
              : waiting(account),
          );
        case "submit":
          return json(
            200,
            body["code"] === PAGE_CODE
              ? signedIn(account)
              : { phase: "failed", url: null, code: null },
          );
        case "cancel":
          if (server.login?.accountId !== account.id) {
            return json(409, { error: "conflict" });
          }
          if (server.cancelDone) {
            return json(200, signedIn(account));
          }
          server.login = null;
          return json(200, { phase: "failed", url: null, code: null });
        case "check":
          if (account.status === "signed_in") {
            return json(200, { phase: "done", url: null, code: null });
          }
          account.status = "signed_out";
          return json(200, { phase: "failed", url: null, code: null });
        default:
          return json(400, { error: "invalid" });
      }
    case "POST /api/ai/cancel":
      return json(200, { ok: true });
    default:
      return json(404, { error: "not_found" });
  }
}

/**
 * Holds back the answers to `step` requests, a sign-in action, a path, or
 * a "METHOD path" route (already handled by the engine) until the returned
 * function runs.
 */
function hold(step: string): () => void {
  let release: () => void = () => undefined;
  server.gates.set(
    step,
    new Promise<void>((resolve) => {
      release = resolve;
    }),
  );
  return () => {
    server.gates.delete(step);
    release();
  };
}

/** The models requests so far, by account. */
function catalogLoads(): unknown[] {
  return posts("/api/ai/models").map(
    (body) => (body as Record<string, unknown>)["account_id"],
  );
}

function posts(path: string): unknown[] {
  return server.calls
    .filter((call) => call.method === "POST" && call.path === path)
    .map((call) => call.body);
}

function account(
  id: number,
  label: string,
  provider: FakeAccount["provider"],
): FakeAccount {
  return {
    id,
    provider,
    label,
    status: "unknown",
    last_check: null,
    account_label: null,
  };
}

/** Sign-in requests other than the periodic polls. */
function signInSteps(): unknown[] {
  return posts("/api/ai/login").filter(
    (body) => (body as Record<string, unknown>)["action"] !== "poll",
  );
}

/** Nothing the sign-in showed reached storage or any request path. */
function expectNoSignInLeak() {
  const requests = JSON.stringify(server.calls.map((call) => call.path));
  for (const secret of [DEVICE_CODE, PAGE_CODE, CODEX_URL, CLAUDE_URL]) {
    expect(requests).not.toContain(secret);
    for (const storage of [localStorage, sessionStorage]) {
      for (let index = 0; index < storage.length; index += 1) {
        const name = storage.key(index) ?? "";
        expect(name + (storage.getItem(name) ?? "")).not.toContain(secret);
      }
    }
  }
}

function setSecure(secure: boolean) {
  Object.defineProperty(window, "isSecureContext", {
    configurable: true,
    value: secure,
  });
}

beforeEach(() => {
  server.accounts = [
    account(3, "Work", "codex"),
    account(4, "Home", "claude"),
    account(5, "Spare", "codex"),
  ];
  server.bots = [
    { bot_id: 1, steps: [unbound()] },
    { bot_id: 2, steps: [step("claude", 4)] },
  ];
  server.helper = { account_id: null, model: "" };
  server.login = null;
  server.startError = null;
  server.removeError = null;
  server.settingsError = null;
  server.approvals.clear();
  server.approvalsError = null;
  server.asking.clear();
  server.answers.clear();
  server.learning.clear();
  server.dreams = [];
  server.permissions.clear();
  server.models.clear();
  server.cancelDone = false;
  server.url = null;
  server.gates.clear();
  server.offline.clear();
  server.nextId = 20;
  server.calls = [];
  setSecure(true);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit) => {
      const action =
        typeof init.body === "string"
          ? (JSON.parse(init.body) as Record<string, unknown>)["action"]
          : undefined;
      const step = typeof action === "string" ? action : path;
      // A path alone covers every method; "POST /path" only that one.
      const route = `${init.method ?? "GET"} ${path}`;
      if (server.offline.has(step) || server.offline.has(route)) {
        throw new TypeError("Failed to fetch");
      }
      const response = handle(path, init);
      const gate = server.gates.get(step) ?? server.gates.get(route);
      if (gate !== undefined) {
        await gate;
      }
      return response;
    }),
  );
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.useRealTimers();
  localStorage.clear();
  sessionStorage.clear();
});

type AiProps = ComponentProps<typeof AiSection>;

/** A shown AI page; `update` re-renders it changed, never mounted again. */
interface AiView {
  readonly update: (next: Partial<AiProps>) => void;
}

/** One Settings page of the AI section; `update` re-renders it changed. */
function showAi(props: Partial<AiProps> = {}) {
  let current: AiProps = {
    settings: new AiSettings(KEY),
    bots: BOTS,
    revision: 0n,
    approvalsRevision: 0n,
    askingRevision: 0n,
    learningRevision: 0n,
    imagesRevision: 0n,
    permissionsRevision: 0n,
    page: "bot-settings",
    ...props,
  };
  const view = render(<AiSection {...current} />);
  return {
    ...view,
    update: (next: Partial<AiProps>) => {
      current = { ...current, ...next };
      view.rerender(<AiSection {...current} />);
    },
  };
}

/** The ID of the first bot named `name` among `bots`. */
function idOf(name: string, bots: readonly Bot[] = BOTS): number {
  const found = bots.find((entry) => entry.name === name);
  if (found === undefined) {
    throw new Error(`Expected a bot named ${name}.`);
  }
  return found.id;
}

/**
 * Shows Bot settings on the detail of `name`, as the Settings menu opens
 * it: the page gets the chosen bot's ID.
 */
async function showBot(name = "Helper", props: Partial<AiProps> = {}) {
  const view = showAi({ botId: idOf(name, props.bots ?? BOTS), ...props });
  await screen.findByRole("region", { name });
  return view;
}

/**
 * Chooses another bot in the Settings menu: the same page, never mounted
 * again, shows the detail of `name`.
 */
async function chooseBot(view: AiView, name: string) {
  view.update({ botId: idOf(name) });
  return screen.findByRole("region", { name });
}

const BOT_TABS = ["General", "Access", "Channels", "Apps"] as const;

type BotTab = (typeof BOT_TABS)[number];

/** The name of a tab, also while a change on it is not saved. */
function tabName(name: BotTab): RegExp {
  return new RegExp(`^${name}(, not saved)?$`, "u");
}

function botTab(name: BotTab) {
  return within(
    screen.getByRole("tablist", { name: "Bot settings" }),
  ).getByRole("tab", { name: tabName(name) });
}

/** Shows the part `name` of the bot's page, unless it is shown already. */
function showTab(name: BotTab) {
  if (botTab(name).getAttribute("aria-selected") !== "true") {
    fireEvent.click(botTab(name));
  }
  expectTab(name);
}

/** Only the tab `name` is chosen, and only its part is shown. */
function expectTab(name: BotTab) {
  for (const tab of BOT_TABS) {
    expect(botTab(tab)).toHaveAttribute("aria-selected", String(tab === name));
  }
  const [panel, ...others] = screen.getAllByRole("tabpanel");
  expect(others).toEqual([]);
  expect(panel).toHaveAccessibleName(tabName(name));
}

/** The titles of the sections shown, top to bottom. */
function shownSections(): (string | null)[] {
  return within(screen.getByRole("tabpanel"))
    .queryAllByRole("region")
    .map((section) => within(section).getByRole("heading").textContent);
}

/**
 * The detail of `name` is shown on its own, titled by the bot, with no list
 * of bots or way back inside the page: the Settings menu holds those. Ends
 * on its tab General.
 */
function expectDetail(name: string) {
  const page = screen.getByRole("region", { name });
  expect(within(page).getByRole("heading", { name })).toBeInTheDocument();
  expect(within(page).getAllByRole("tab")).toEqual(BOT_TABS.map(botTab));
  showTab("Access");
  expect(shownSections()).toEqual(["Approvals", "Permissions"]);
  showTab("General");
  expect(shownSections()).toEqual([
    "Model order",
    "Image generation",
    "How often it asks back",
    "Remembered answers",
    "Automatic learning",
  ]);
  expect(within(page).queryByRole("list", { name: "Bots" })).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Back to bots" }),
  ).not.toBeInTheDocument();
}

/** The Model order section, on its tab. */
function orderSection() {
  showTab("General");
  return screen.getByRole("region", { name: "Model order" });
}

/** The Approvals section, on its tab. */
function approvalsSection() {
  showTab("Access");
  return screen.getByRole("region", { name: "Approvals" });
}

/** The select that sets every kind of action at once. */
function modeSelect() {
  return within(approvalsSection()).getByRole("combobox", {
    name: "Approval mode",
  });
}

/** The label of each kind's own select, under the one for all. */
const KIND_LABELS: Readonly<Record<keyof FakePolicy, string>> = {
  commands: "Commands and files",
  mcp: "MCP tools",
  mcp_setup: "MCP setup",
  computer: "Computer use",
  channels: "Channel messages",
  soul: "SOUL changes",
  skills: "Skills",
  schedules: "Schedules",
  bots: "Bot handoffs",
  manage: "Croffle settings",
};

function kindSelect(kind: keyof FakePolicy) {
  return within(approvalsSection()).getByRole("combobox", {
    name: KIND_LABELS[kind],
  });
}

/** The policy the per-kind selects show. */
function shownPolicy(): FakePolicy {
  const mode = (kind: keyof FakePolicy): FakeMode => {
    const value = kindSelect(kind).textContent;
    expect(["Auto", "Manual"]).toContain(value);
    return value === "Manual" ? "manual" : "auto";
  };
  return {
    commands: mode("commands"),
    mcp: mode("mcp"),
    mcp_setup: mode("mcp_setup"),
    computer: mode("computer"),
    channels: mode("channels"),
    soul: mode("soul"),
    skills: mode("skills"),
    schedules: mode("schedules"),
    bots: mode("bots"),
    manage: mode("manage"),
  };
}

/** The save status of the Approvals section. */
function approvalsStatus() {
  return within(approvalsSection()).getByRole("status");
}

const WORK = "Work (Codex)";
const HOME = "Home (Claude Code)";
const SPARE = "Spare (Codex)";

/** The choices a step opens from a button: its account and its effort. */
type Choice = "Account" | "Effort";

/**
 * Matches the name of the button that opens the `kind` choices of `row`
 * ("Account 1: Work (Codex)", "Effort 1 High effort"), capturing what it
 * shows, never "Account 10". `\d+` as `row` matches every row's.
 */
function opener(kind: Choice, row: number | string): RegExp {
  return kind === "Account"
    ? new RegExp(`^Account ${String(row)}: (.+)$`, "u")
    : new RegExp(`^Effort ${String(row)} (.+) effort$`, "u");
}

/** The button showing row `row`'s account and opening its choices. */
function accountButton(row: number) {
  return screen.getByRole("button", { name: opener("Account", row) });
}

/** Waits for row `row` of the model order, on its tab. */
function findAccount(row: number) {
  showTab("General");
  return screen.findByRole("button", { name: opener("Account", row) });
}

function effortButton(row: number) {
  return screen.getByRole("button", { name: opener("Effort", row) });
}

/** The model picker: the one select of a step. */
function modelPicker(row: number) {
  return screen.getByRole("combobox", { name: `Model ${String(row)}` });
}

function fastButton(row: number) {
  return screen.getByRole("button", { name: `Fast mode ${String(row)}` });
}

function queryFast(row: number) {
  return screen.queryByRole("button", { name: `Fast mode ${String(row)}` });
}

/** The expanded `kind` choices of `row`, or null while they are closed. */
function queryChoices(kind: Choice, row: number) {
  return screen.queryByRole("group", { name: `${kind} ${String(row)}` });
}

/**
 * What the `kind` buttons of `row` (every row by default) show, top to
 * bottom: an account, "Choose an account", or an effort level.
 */
function shown(kind: Choice, row: number | string = "\\d+"): string[] {
  const values: string[] = [];
  screen.queryAllByRole("button", {
    name: (name) => {
      const value = opener(kind, row).exec(name)?.[1];
      if (value !== undefined) {
        values.push(value);
      }
      return value !== undefined;
    },
  });
  return values;
}

/** What the model pickers show, top to bottom. */
function shownModels(): string[] {
  return screen
    .queryAllByRole("combobox", { name: /^Model \d+$/u })
    .map((select) => select.textContent);
}

/** The name of a select's option, marked when it cannot be chosen. */
function optionName(option: HTMLElement): string {
  return option.getAttribute("aria-disabled") === "true"
    ? `${option.textContent} (disabled)`
    : option.textContent;
}

/** Closes the open select without choosing. */
async function closeOptions(user: UserEvent) {
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
}

/** The options `select` lists, by name; it is closed again. */
async function options(
  user: UserEvent,
  select: HTMLElement,
): Promise<string[]> {
  const names = (await openOptions(user, select)).map(optionName);
  await closeOptions(user);
  return names;
}

/**
 * Waits until `select`, open meanwhile, lists exactly `names`; it is closed
 * again.
 */
async function offers(
  user: UserEvent,
  select: HTMLElement,
  names: readonly string[],
) {
  await openOptions(user, select);
  await waitFor(() => {
    expect(screen.getAllByRole("option").map(optionName)).toEqual(names);
  });
  await closeOptions(user);
}

/** Opens the `kind` choices of `row` unless they are open already. */
async function openChoices(user: UserEvent, kind: Choice, row: number) {
  const open = queryChoices(kind, row);
  if (open !== null) {
    return open;
  }
  await user.click(kind === "Account" ? accountButton(row) : effortButton(row));
  return screen.getByRole("group", { name: `${kind} ${String(row)}` });
}

/**
 * Picks `name` among the `kind` choices of `row`; they close and give the
 * focus back to their button.
 */
async function choose(
  user: UserEvent,
  kind: Choice,
  row: number,
  name: string,
) {
  const group = await openChoices(user, kind, row);
  await user.click(within(group).getByRole("button", { name }));
  expect(queryChoices(kind, row)).not.toBeInTheDocument();
}

/**
 * The `kind` choices `row` offers, by name, the current one marked with
 * "*"; Escape closes them again with the focus on their button.
 */
async function offered(
  user: UserEvent,
  kind: Choice,
  row: number,
): Promise<string[]> {
  const group = await openChoices(user, kind, row);
  const names = within(group)
    .getAllByRole("button")
    .filter((choice) => !(choice as HTMLButtonElement).disabled)
    .map(
      (choice) =>
        `${choice.getAttribute("aria-label") ?? choice.textContent}${choice.getAttribute("aria-pressed") === "true" ? "*" : ""}`,
    );
  await user.keyboard("{Escape}");
  expect(queryChoices(kind, row)).not.toBeInTheDocument();
  return names;
}

/** The names `row` offers for `kind`, without the current one's mark. */
async function choices(
  user: UserEvent,
  kind: Choice,
  row: number,
): Promise<string[]> {
  return (await offered(user, kind, row)).map((name) =>
    name.replace(/\*$/u, ""),
  );
}

/** Picks model `name` of `row` once its account's models offer it. */
async function pickModel(user: UserEvent, row: number, name: string) {
  await pickOption(user, modelPicker(row), name);
  expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
}

function customField(row: number) {
  return screen.getByRole("textbox", {
    name: `Custom model ID ${String(row)}`,
  });
}

function queryCustom(row: number) {
  return screen.queryByRole("textbox", {
    name: `Custom model ID ${String(row)}`,
  });
}

function rowButton(action: "Move" | "Remove", row: number, way = "") {
  const name = `${action} ${String(row)}${way === "" ? "" : ` ${way}`}`;
  return screen.getByRole("button", { name });
}

function queryRemove(row: number) {
  return screen.queryByRole("button", { name: `Remove ${String(row)}` });
}

function addButton() {
  return screen.getByRole("button", { name: "Add model" });
}

/** The account and model each row shows, top to bottom, on their tab. */
function shownSteps(): string[][] {
  showTab("General");
  const models = shownModels();
  return shown("Account").map((account, index) => [
    account,
    models[index] ?? "",
  ]);
}

const AUTO_LABEL = autoLabel();

/** The level names, as the effort picker writes them. */
function levels(...ids: readonly string[]): string[] {
  return ids.map((id) => effortLabel(id));
}

/** The default model's levels: what Auto offers, after Auto itself. */
const CODEX_AUTO_EFFORTS = [AUTO_LABEL, ...levels("low", "high")];
const CLAUDE_AUTO_EFFORTS = [
  AUTO_LABEL,
  ...levels("low", "medium", "deep-think"),
];

const CODEX_MODELS = [
  AUTO_LABEL,
  ...CODEX_CATALOG.map((model) => model.label),
  "Custom…",
];
const CLAUDE_MODELS = [
  AUTO_LABEL,
  ...CLAUDE_CATALOG.map((model) => model.label),
  "Custom…",
];

/** The unbound step's account picker, before any account is chosen. */
const UNCHOSEN = "Choose an account";
const UNBOUND_HINT = "Choose an account to connect this bot.";

/** The AI choices written so far. */
function saved(): unknown[] {
  return posts("/api/ai/settings");
}

/** The approval policies written so far. */
function policyWrites(): unknown[] {
  return posts("/api/ai/approvals");
}

/** Every account is signed in, so the engine can ask its CLI for models. */
function signInAll() {
  for (const entry of server.accounts) {
    entry.status = "signed_in";
  }
}

describe("bot AI choice", () => {
  beforeEach(signInAll);

  it("binds the unbound Auto step to an account, then adds models of the same account and another provider", async () => {
    const user = userEvent.setup();
    await showBot();

    expectDetail("Helper");
    // A bot is never without a step: until an account is chosen, its one
    // step is Auto with nothing else to pick.
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(shownSteps()).toEqual([[UNCHOSEN, AUTO_LABEL]]);
    expect(accountButton(1)).toBeEnabled();
    expect(modelPicker(1)).toBeDisabled();
    await user.click(modelPicker(1));
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(shown("Effort")).toEqual([]);
    expect(queryFast(1)).not.toBeInTheDocument();
    expect(queryRemove(1)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Add model" }),
    ).not.toBeInTheDocument();
    // One order of account and model pairs: no bot-wide provider or model.
    for (const gone of ["Provider", "Default model"]) {
      expect(
        screen.queryByRole("combobox", { name: gone }),
      ).not.toBeInTheDocument();
    }
    expect(await offered(user, "Account", 1)).toEqual([
      "All Codex accounts",
      WORK,
      SPARE,
      "All Claude Code accounts",
      HOME,
    ]);
    // No account was asked for models, and nothing was chosen for the user.
    expect(catalogLoads()).toEqual([]);
    expect(saved()).toEqual([]);

    await choose(user, "Account", 1, WORK);
    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(saved()).toEqual([{ bot_id: 1, steps: [step("codex", 3)] }]);
    expect(screen.queryByText(UNBOUND_HINT)).not.toBeInTheDocument();
    expect(accountButton(1)).toHaveFocus();
    expect(modelPicker(1).textContent).toBe(AUTO_LABEL);
    // The models are the ones the account's CLI reports.
    await offers(user, modelPicker(1), CODEX_MODELS);
    expect(shown("Effort", 1)).toEqual([AUTO_LABEL]);
    // The sole saved step stays: it can change, never go.
    expect(queryRemove(1)).not.toBeInTheDocument();
    expect(await offered(user, "Account", 1)).toEqual([
      "All Codex accounts",
      `${WORK}*`,
      SPARE,
      "All Claude Code accounts",
      HOME,
    ]);

    // The same account again needs a model it does not use yet.
    await user.click(addButton());
    expect(accountButton(2)).toHaveFocus();
    expect(accountButton(2)).toHaveAttribute("aria-expanded", "true");
    expect(shown("Account", 2)).toEqual([UNCHOSEN]);
    expect(modelPicker(2)).toBeDisabled();
    expect(shown("Effort", 2)).toEqual([]);
    expect(
      screen.queryByRole("button", { name: "Add model" }),
    ).not.toBeInTheDocument();
    expect(await choices(user, "Account", 2)).toEqual([WORK, SPARE, HOME]);
    await choose(user, "Account", 2, WORK);
    expect(modelPicker(2).textContent).toBe(AUTO_LABEL);
    expect(modelPicker(2)).toBeEnabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Model 1 already uses this account and model. Choose another model.",
    );
    expect(saved()).toHaveLength(1);
    await pickModel(user, 2, "Fake Beta");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(modelPicker(2)).toHaveFocus();

    // A Claude Code model may follow the Codex ones.
    await user.click(addButton());
    await choose(user, "Account", 3, HOME);
    expect(modelPicker(3)).toHaveFocus();
    expect(modelPicker(3).textContent).toBe(AUTO_LABEL);
    await offers(user, modelPicker(3), CLAUDE_MODELS);
    await pickModel(user, 3, "Fake Dusk");

    const three = [
      step("codex", 3),
      step("codex", 3, "fake-codex-beta"),
      step("claude", 4, "fake-claude-dusk"),
    ];
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual(three);
    });
    expect(saved().at(-1)).toEqual({ bot_id: 1, steps: three });
    expect(shownSteps()).toEqual([
      [WORK, AUTO_LABEL],
      [WORK, "Fake Beta"],
      [HOME, "Fake Dusk"],
    ]);
    expect(rowButton("Move", 1, "up")).toBeDisabled();
    expect(rowButton("Move", 3, "down")).toBeDisabled();
    expect(rowButton("Remove", 1)).toBeEnabled();
    // Each account's models were asked for once, however many rows use it.
    expect(catalogLoads()).toEqual([3, 4]);
  });

  it("moves a model with its account and keeps the focus on the arrows", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3),
        step("codex", 3, "fake-codex-beta"),
        step("claude", 4, "fake-claude-dusk"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(3);
    await waitFor(() => {
      expect(shownModels()).toEqual([AUTO_LABEL, "Fake Beta", "Fake Dusk"]);
    });
    await user.click(rowButton("Move", 3, "up"));
    await user.click(rowButton("Move", 2, "up"));
    expect(shownSteps()).toEqual([
      [HOME, "Fake Dusk"],
      [WORK, AUTO_LABEL],
      [WORK, "Fake Beta"],
    ]);
    // At the top only the other arrow is left to keep the focus.
    expect(rowButton("Move", 1, "up")).toBeDisabled();
    expect(rowButton("Move", 1, "down")).toHaveFocus();
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("claude", 4, "fake-claude-dusk"),
        step("codex", 3),
        step("codex", 3, "fake-codex-beta"),
      ]);
    });

    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(saved().at(-1)).toEqual({
        bot_id: 1,
        steps: [
          step("codex", 3),
          step("claude", 4, "fake-claude-dusk"),
          step("codex", 3, "fake-codex-beta"),
        ],
      });
    });
    expect(shownSteps()).toEqual([
      [WORK, AUTO_LABEL],
      [HOME, "Fake Dusk"],
      [WORK, "Fake Beta"],
    ]);
  });

  it("removes models one by one, but never the last one", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta"),
        step("claude", 4),
        step("codex", 5),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(3);
    // A new row that never got an account goes without a write.
    await user.click(addButton());
    await user.click(rowButton("Remove", 4));
    expect(shownSteps()).toHaveLength(3);
    expect(saved()).toEqual([]);

    await user.click(rowButton("Remove", 2));
    expect(accountButton(2)).toHaveFocus();
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [WORK, "Fake Beta"],
        [SPARE, AUTO_LABEL],
      ]);
    });
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [step("codex", 3, "fake-codex-beta"), step("codex", 5)],
        },
      ]);
    });

    await user.click(rowButton("Remove", 1));
    expect(accountButton(1)).toHaveFocus();
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([step("codex", 5)]);
    });
    expect(shownSteps()).toEqual([[SPARE, AUTO_LABEL]]);
    // The one step left cannot go, not even while another is being added.
    expect(queryRemove(1)).not.toBeInTheDocument();
    await user.click(addButton());
    expect(queryRemove(1)).not.toBeInTheDocument();
    await user.click(rowButton("Remove", 2));
    expect(queryRemove(1)).not.toBeInTheDocument();
    expect(shownSteps()).toEqual([[SPARE, AUTO_LABEL]]);
    expect(saved()).toHaveLength(2);
    expect(saved()).not.toContainEqual({ bot_id: 1, steps: [] });
  });

  it("holds back a repeated account and model until it differs", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3),
        step("claude", 4),
        step("codex", 3, "fake-codex-beta"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(3);
    await pickModel(user, 3, AUTO_LABEL);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Models 1 and 3 are the same account and model.",
    );
    expect(saved()).toEqual([]);

    // Another model on the same account is a fallback of its own.
    await pickModel(user, 3, "Fake Gamma");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3),
            step("claude", 4),
            step("codex", 3, "fake-codex-gamma"),
          ],
        },
      ]);
    });
  });

  it("starts a model over at Auto only when its account changes provider", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta"),
        step("codex", 5, "fake-codex-alpha"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    await choose(user, "Account", 2, WORK);
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("codex", 3, "fake-codex-beta"),
        step("codex", 3, "fake-codex-alpha"),
      ]);
    });

    await choose(user, "Account", 1, HOME);
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [HOME, AUTO_LABEL],
        [WORK, "Fake Alpha"],
      ]);
    });
    await offers(user, modelPicker(1), CLAUDE_MODELS);
    await waitFor(() => {
      expect(saved().at(-1)).toEqual({
        bot_id: 1,
        steps: [step("claude", 4), step("codex", 3, "fake-codex-alpha")],
      });
    });
  });

  it("walks a model's account choices with the arrow keys, choosing only on Enter", async () => {
    server.bots[0] = { bot_id: 1, steps: [step("codex", 3)] };
    const user = userEvent.setup();
    await showBot();

    await offers(user, modelPicker(1), CODEX_MODELS);
    act(() => {
      accountButton(1).focus();
    });
    await user.keyboard("{Enter}");
    const group = screen.getByRole("group", { name: "Account 1" });
    const choice = (name: string) =>
      within(group).getByRole("button", { name });
    // Opening leaves the focus on the button; the arrows enter the choices
    // at either end, walk them round, and Home and End jump to the ends.
    expect(accountButton(1)).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(choice("All Codex accounts")).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(choice(WORK)).toHaveFocus();
    await user.keyboard("{End}");
    expect(choice(HOME)).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(choice("All Codex accounts")).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(choice(HOME)).toHaveFocus();
    await user.keyboard("{Home}");
    expect(choice("All Codex accounts")).toHaveFocus();
    // Walking the choices chooses none of them.
    expect(choice(WORK)).toHaveAttribute("aria-pressed", "true");
    expect(choice("All Codex accounts")).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(shown("Account", 1)).toEqual([WORK]);
    // Escape from a choice closes them with the focus back on the button.
    await user.keyboard("{Escape}");
    expect(queryChoices("Account", 1)).not.toBeInTheDocument();
    expect(accountButton(1)).toHaveFocus();
    expect(accountButton(1)).toHaveAttribute("aria-expanded", "false");
    expect(saved()).toEqual([]);

    await user.keyboard("{Enter}");
    await user.keyboard("{ArrowUp}");
    const reopened = screen.getByRole("group", { name: "Account 1" });
    expect(within(reopened).getByRole("button", { name: HOME })).toHaveFocus();
    await user.keyboard("{ArrowUp}{ArrowUp}");
    expect(within(reopened).getByRole("button", { name: SPARE })).toHaveFocus();
    expect(saved()).toEqual([]);
    await user.keyboard("{Enter}");
    expect(queryChoices("Account", 1)).not.toBeInTheDocument();
    expect(accountButton(1)).toHaveFocus();
    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(saved()).toEqual([{ bot_id: 1, steps: [step("codex", 5)] }]);
  });

  it("closes a model's account choices without choosing on a press outside or when the focus leaves", async () => {
    server.bots[0] = { bot_id: 1, steps: [step("codex", 3)] };
    const user = userEvent.setup();
    await showBot();

    await offers(user, modelPicker(1), CODEX_MODELS);
    const closedUnchosen = () => {
      expect(queryChoices("Account", 1)).not.toBeInTheDocument();
      expect(accountButton(1)).toHaveAttribute("aria-expanded", "false");
      expect(accountButton(1)).not.toHaveFocus();
      expect(shownSteps()).toEqual([[WORK, AUTO_LABEL]]);
      expect(saved()).toEqual([]);
    };

    // Its own button closes them again and keeps the focus.
    await user.click(accountButton(1));
    expect(queryChoices("Account", 1)).toBeInTheDocument();
    expect(accountButton(1)).toHaveFocus();
    await user.click(accountButton(1));
    expect(queryChoices("Account", 1)).not.toBeInTheDocument();
    expect(accountButton(1)).toHaveFocus();

    // A press on another control closes them and leaves the focus there.
    await user.click(accountButton(1));
    await user.click(modelPicker(1));
    closedUnchosen();
    expect(modelPicker(1)).toHaveFocus();

    // So does a press on nothing in particular.
    await user.click(accountButton(1));
    await user.click(document.body);
    closedUnchosen();

    // The focus leaving the choices past the last one closes them.
    await user.click(accountButton(1));
    await user.keyboard("{End}");
    expect(
      within(screen.getByRole("group", { name: "Account 1" })).getByRole(
        "button",
        { name: HOME },
      ),
    ).toHaveFocus();
    await user.tab();
    closedUnchosen();

    // As does the focus leaving the button backwards.
    await user.click(accountButton(1));
    await user.tab({ shift: true });
    closedUnchosen();
  });

  it("keeps a new model's account choices unchosen until one is picked", async () => {
    server.bots[0] = { bot_id: 1, steps: [step("codex", 3)] };
    const user = userEvent.setup();
    await showBot();

    await offers(user, modelPicker(1), CODEX_MODELS);
    await user.click(addButton());
    // The new model's choices start open, the focus on their button.
    expect(accountButton(2)).toHaveFocus();
    expect(accountButton(2)).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{ArrowDown}");
    expect(
      within(screen.getByRole("group", { name: "Account 2" })).getByRole(
        "button",
        { name: WORK },
      ),
    ).toHaveFocus();
    expect(shown("Account", 2)).toEqual([UNCHOSEN]);

    // A press outside closes them with no account chosen.
    await user.click(document.body);
    expect(queryChoices("Account", 2)).not.toBeInTheDocument();
    expect(shown("Account", 2)).toEqual([UNCHOSEN]);
    expect(modelPicker(2)).toBeDisabled();
    expect(saved()).toEqual([]);

    // Picked from the keyboard, it is added, with the focus on its model.
    await user.click(accountButton(2));
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    expect(queryChoices("Account", 2)).not.toBeInTheDocument();
    await waitFor(() => {
      expect(saved()).toEqual([
        { bot_id: 1, steps: [step("codex", 3), step("codex", 5)] },
      ]);
    });
    expect(modelPicker(2)).toHaveFocus();
  });

  it("offers each account the models its own CLI reports, asking each account once", async () => {
    const special: FakeModel = {
      id: "fake-spare-only",
      label: "Spare Special",
      efforts: ["slow-burn"],
      fast: false,
      default: true,
    };
    server.models.set(5, [special]);
    server.bots[0] = {
      bot_id: 1,
      steps: [step("codex", 3, "fake-codex-beta"), step("codex", 5)],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    await offers(user, modelPicker(2), [
      AUTO_LABEL,
      "Spare Special",
      "Custom…",
    ]);
    await offers(user, modelPicker(1), CODEX_MODELS);
    // Auto offers the levels of the account's default model.
    expect(await choices(user, "Effort", 2)).toEqual([
      AUTO_LABEL,
      ...levels("slow-burn"),
    ]);
    expect(await choices(user, "Effort", 1)).toEqual([
      AUTO_LABEL,
      ...levels("low", "medium", "zesty"),
    ]);
    expect(catalogLoads()).toHaveLength(2);
    expect(catalogLoads()).toEqual(expect.arrayContaining([3, 5]));

    // Another account of the provider brings its own list, asked of no one.
    await choose(user, "Account", 2, WORK);
    await offers(user, modelPicker(2), CODEX_MODELS);
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("codex", 3, "fake-codex-beta"),
        step("codex", 3),
      ]);
    });
    expect(catalogLoads()).toHaveLength(2);
    expect(catalogLoads()).toEqual(expect.arrayContaining([3, 5]));
  });

  it("shows a saved model by its ID until the models arrive", async () => {
    const release = hold("/api/ai/models");
    server.bots[0] = {
      bot_id: 1,
      steps: [step("codex", 3, "fake-codex-beta", { effort: "zesty" })],
    };
    await showBot();

    await findAccount(1);
    expect(await screen.findByText("Loading models…")).toBeInTheDocument();
    expect(modelPicker(1).textContent).toBe("fake-codex-beta");
    expect(shown("Effort", 1)).toEqual(levels("zesty"));
    expect(queryCustom(1)).not.toBeInTheDocument();

    release();
    await waitFor(() => {
      expect(modelPicker(1).textContent).toBe("Fake Beta");
    });
    expect(screen.queryByText("Loading models…")).not.toBeInTheDocument();
    expect(shown("Effort", 1)).toEqual(levels("zesty"));
    expect(saved()).toEqual([]);
  });

  it("keeps the saved model, effort, and Fast mode when the account's models are unavailable", async () => {
    server.models.set(3, null);
    server.accounts = server.accounts.map((entry) =>
      entry.id === 5 ? { ...entry, status: "signed_out" } : entry,
    );
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "zesty", fast: true }),
        step("codex", 5, "fake-codex-alpha"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    expect(
      (await screen.findAllByText("Models unavailable.")).length,
    ).toBeGreaterThan(0);
    // Nothing is claimed about the model: it stays as its typed ID.
    expect(modelPicker(1).textContent).toBe("Custom…");
    expect(customField(1)).toHaveValue("fake-codex-beta");
    expect(await options(user, modelPicker(1))).toEqual([
      AUTO_LABEL,
      "Custom…",
    ]);
    expect(shown("Effort", 1)).toEqual(levels("zesty"));
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "true");
    expect(customField(2)).toHaveValue("fake-codex-alpha");
    // A signed-out account's CLI is never asked.
    expect(catalogLoads()).not.toContain(5);
    expect(saved()).toEqual([]);

    // Fast mode can still be turned off; nothing else changes.
    await user.click(fastButton(1));
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3, "fake-codex-beta", { effort: "zesty" }),
            step("codex", 5, "fake-codex-alpha"),
          ],
        },
      ]);
    });
  });

  it("keeps an automatic order with no accounts rather than drop it for a fallback", async () => {
    server.accounts = server.accounts.filter((entry) => entry.id !== 4);
    server.bots[1] = { bot_id: 2, steps: [step("claude", null)] };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    await user.click(addButton());
    await choose(user, "Account", 2, WORK);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Model 1 has no Claude Code account yet. Add one in AI Accounts.",
    );
    expect(shown("Account", 1)).toEqual(["All Claude Code accounts"]);
    expect(shown("Account", 2)).toEqual([WORK]);
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);
  });

  it("shows the seeded automatic order, and widens it into accounts only when another model is added", async () => {
    server.accounts.push({
      ...account(6, "Desk", "claude"),
      status: "signed_in",
    });
    server.bots[1] = {
      bot_id: 2,
      steps: [step("claude", null, "fake-claude-dawn")],
    };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    expect(shown("Account", 1)).toEqual(["All Claude Code accounts"]);
    // Every account tries the same model, as the first one's CLI lists it.
    await waitFor(() => {
      expect(modelPicker(1).textContent).toBe("Fake Dawn");
    });
    expect(catalogLoads()).toEqual([4]);

    await pickModel(user, 1, "Fake Dusk");
    await waitFor(() => {
      expect(saved()).toEqual([
        { bot_id: 2, steps: [step("claude", null, "fake-claude-dusk")] },
      ]);
    });

    await user.click(addButton());
    expect(await choices(user, "Account", 2)).not.toContain(
      "All Claude Code accounts",
    );
    expect(saved()).toHaveLength(1);
    await choose(user, "Account", 2, WORK);
    await waitFor(() => {
      expect(saved().at(-1)).toEqual({
        bot_id: 2,
        steps: [
          step("claude", 4, "fake-claude-dusk"),
          step("claude", 6, "fake-claude-dusk"),
          step("codex", 3),
        ],
      });
    });
    expect(shown("Account")).toEqual([HOME, "Desk (Claude Code)", WORK]);
  });

  it("shows the chosen bot's detail at once, and switches bots in place without writing", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [step("claude", 4), step("codex", 3, "fake-codex-alpha")],
    };
    server.approvals.set(2, policy("manual"));
    // The bot chosen in the Settings menu opens directly.
    const view = showAi({ botId: 2 });

    expect(await screen.findByRole("region", { name: "Second" })).toBeVisible();
    expectDetail("Second");
    expect(
      screen.queryByRole("region", { name: "Bot settings" }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [HOME, AUTO_LABEL],
        [WORK, "Fake Alpha"],
      ]);
    });
    await modeShown("Manual");
    expect(screen.queryByText(UNBOUND_HINT)).not.toBeInTheDocument();

    // Choosing another bot replaces the detail with that bot's own.
    await chooseBot(view, "Helper");
    expectDetail("Helper");
    expect(
      screen.queryByRole("region", { name: "Second" }),
    ).not.toBeInTheDocument();
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(shownSteps()).toEqual([[UNCHOSEN, AUTO_LABEL]]);
    await modeShown("Auto");

    await chooseBot(view, "Second");
    expectDetail("Second");
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [HOME, AUTO_LABEL],
        [WORK, "Fake Alpha"],
      ]);
    });
    await modeShown("Manual");

    expect(
      server.calls.filter(
        (call) =>
          call.method === "POST" &&
          call.path !== "/api/ai/models" &&
          call.path !== "/api/ai/asking/answers",
      ),
    ).toEqual([]);
  });

  it("opens the first bot when none is chosen, a single one too, and says when there are none", async () => {
    const view = showAi({ bots: BOTS.slice(0, 1) });

    expect(await screen.findByRole("region", { name: "Helper" })).toBeVisible();
    expectDetail("Helper");
    expect(await screen.findByText(UNBOUND_HINT)).toBeVisible();
    expect(screen.queryAllByRole("button", { pressed: true })).toEqual([]);

    view.update({ bots: [] });
    const empty = await screen.findByRole("region", { name: "Bot settings" });
    expect(within(empty).getByText("No bots yet.")).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Helper" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("tablist")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Model order" }),
    ).not.toBeInTheDocument();
    expect(saved()).toEqual([]);
    expect(policyWrites()).toEqual([]);
  });

  it("tells a bot apart from another of the same name, and opens that one", async () => {
    server.bots.push({ bot_id: 3, steps: [step("codex", 5)] });
    server.approvals.set(3, policy("auto", { soul: "manual" }));
    const bots = [...BOTS, { id: 3, name: "Helper", sessionId: 13n }];
    const view = showAi({ bots, botId: 3 });

    await screen.findByRole("region", { name: "Helper (2)" });
    expectDetail("Helper (2)");
    // Its own policy and order, not those of the first bot of that name.
    await modeShown("Custom");
    expect(kindSelect("soul")).toHaveTextContent("Manual");
    await findAccount(1);
    expect(shown("Account")).toEqual([SPARE]);

    view.update({ botId: 1 });
    await modeShown("Auto");
    expect(kindSelect("soul")).toHaveTextContent("Auto");
    expectDetail("Helper (1)");
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(saved()).toEqual([]);
  });

  it("writes a custom model once on Enter or blur, and never an unchanged or invalid one", async () => {
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    // The field starts from the current model; leaving it unchanged keeps it.
    expect(customField(1)).toHaveValue("");
    expect(customField(1)).toHaveFocus();
    await user.tab();
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);
    expect(modelPicker(1).textContent).toBe(AUTO_LABEL);
    expect(queryCustom(1)).not.toBeInTheDocument();

    await pickModel(user, 1, "Custom…");
    const field = customField(1);
    await user.type(field, "fake-model.1{Enter}");
    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(modelPicker(1).textContent).toBe("Custom…");
    // Leaving the field after Enter, or without a change, writes nothing.
    await user.tab();
    await user.click(field);
    await user.tab();
    expect(saved()).toEqual([
      { bot_id: 2, steps: [step("claude", 4, "fake-model.1")] },
    ]);

    await user.clear(field);
    await user.type(field, "bad model!");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Up to 96 letters, digits, . : - and _, starting with a letter or digit.",
    );
    expect(field).toHaveAttribute("aria-invalid", "true");
    await user.keyboard("{Enter}");
    await user.tab();
    expect(saved()).toHaveLength(1);

    // Clearing the field goes back to Auto, the CLI's default model.
    await user.clear(field);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.tab();
    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(saved()[1]).toEqual({ bot_id: 2, steps: [step("claude", 4)] });
    expect(modelPicker(1).textContent).toBe(AUTO_LABEL);
  });

  it("keeps a saved custom model until a listed one is chosen", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [step("codex", 3), step("claude", 4, "fake-model.1")],
    };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(2);
    await waitFor(() => {
      expect(modelPicker(2).textContent).toBe("Custom…");
    });
    expect(customField(2)).toHaveValue("fake-model.1");
    expect(queryCustom(1)).not.toBeInTheDocument();
    expect(saved()).toEqual([]);

    await pickModel(user, 2, "Fake Dusk");
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 2,
          steps: [step("codex", 3), step("claude", 4, "fake-claude-dusk")],
        },
      ]);
    });
    expect(modelPicker(2).textContent).toBe("Fake Dusk");
    expect(queryCustom(2)).not.toBeInTheDocument();
  });

  it("refuses a custom model another row already uses with that account", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [step("claude", 4, "fake-model.1"), step("claude", 4)],
    };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(2);
    await pickModel(user, 2, "Custom…");
    await user.type(customField(2), "fake-model.1");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Model 1 already uses this account and model.",
    );
    await user.keyboard("{Enter}");
    await user.tab();
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);

    await user.clear(customField(2));
    await user.type(customField(2), "fake-model.2{Enter}");
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 2,
          steps: [
            step("claude", 4, "fake-model.1"),
            step("claude", 4, "fake-model.2"),
          ],
        },
      ]);
    });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("keeps a custom model being typed with its row when the order changes", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [step("codex", 3), step("claude", 4)],
    };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(2);
    await pickModel(user, 2, "Custom…");
    await user.type(customField(2), "fake-model.4");
    await user.click(rowButton("Move", 2, "up"));

    expect(modelPicker(1).textContent).toBe("Custom…");
    expect(customField(1)).toHaveValue("fake-model.4");
    expect(shown("Account", 1)).toEqual([HOME]);
    expect(queryCustom(2)).not.toBeInTheDocument();
    await waitFor(() => {
      expect(server.bots[1]?.steps).toEqual([
        step("claude", 4, "fake-model.4"),
        step("codex", 3),
      ]);
    });
  });

  it("drops a custom model being typed when its account changes provider", async () => {
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "bad model!");
    await choose(user, "Account", 1, WORK);

    await waitFor(() => {
      expect(saved()).toEqual([{ bot_id: 2, steps: [step("codex", 3)] }]);
    });
    expect(modelPicker(1).textContent).toBe(AUTO_LABEL);
    expect(queryCustom(1)).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("saves a typed custom model when switching to another bot or closing", async () => {
    const user = userEvent.setup();
    const view = await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "fake-model.2");
    await chooseBot(view, "Helper");
    await waitFor(() => {
      expect(saved()).toEqual([
        { bot_id: 2, steps: [step("claude", 4, "fake-model.2")] },
      ]);
    });
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(queryCustom(1)).not.toBeInTheDocument();

    await chooseBot(view, "Second");
    expectDetail("Second");
    await findAccount(1);
    expect(modelPicker(1).textContent).toBe("Custom…");
    expect(customField(1)).toHaveValue("fake-model.2");
    // Switching with nothing typed writes nothing more.
    expect(saved()).toHaveLength(1);
    await user.clear(customField(1));
    await user.type(customField(1), "fake-model.3");
    view.unmount();

    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(saved()[1]).toEqual({
      bot_id: 2,
      steps: [step("claude", 4, "fake-model.3")],
    });
  });

  it("writes changes made during a save once, as the newest choice", async () => {
    const release = hold("/api/ai/settings");
    const user = userEvent.setup();
    await showBot();

    await findAccount(1);
    await choose(user, "Account", 1, WORK);
    expect(await screen.findByText("Saving…")).toBeInTheDocument();
    await pickModel(user, 1, "Fake Beta");
    await user.click(addButton());
    await choose(user, "Account", 2, SPARE);
    expect(saved()).toHaveLength(1);

    release();
    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(saved()).toEqual([
      { bot_id: 1, steps: [step("codex", 3)] },
      {
        bot_id: 1,
        steps: [step("codex", 3, "fake-codex-beta"), step("codex", 5)],
      },
    ]);
    expect(server.bots[0]?.steps).toEqual([
      step("codex", 3, "fake-codex-beta"),
      step("codex", 5),
    ]);
  });

  it("finishes a save after switching bots mid-save, without touching another bot", async () => {
    const release = hold("/api/ai/settings");
    const user = userEvent.setup();
    const view = await showBot();

    await findAccount(1);
    await choose(user, "Account", 1, WORK);
    expect(await screen.findByText("Saving…")).toBeInTheDocument();
    await chooseBot(view, "Second");
    // The other bot's page still says a save is running.
    expect(screen.getByText("Saving…")).toBeInTheDocument();
    await findAccount(1);
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);

    release();
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([step("codex", 3)]);
    });
    expect(screen.queryByText("Saving…")).not.toBeInTheDocument();
    expect(saved()).toEqual([{ bot_id: 1, steps: [step("codex", 3)] }]);
    expect(server.bots[1]?.steps).toEqual([step("claude", 4)]);
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);

    await chooseBot(view, "Helper");
    await findAccount(1);
    expect(shownSteps()).toEqual([[WORK, AUTO_LABEL]]);
    expect(saved()).toHaveLength(1);
  });

  it.each([
    ["unreachable", null, "Not saved: the engine is unreachable."],
    ["refused", "invalid", "Not saved: the engine refused this choice."],
    [
      "rate limited",
      "limited",
      "Not saved: too many changes. Retry in a moment.",
    ],
  ])(
    "keeps a choice the engine did not save (%s) until a retry",
    async (_case, code, text) => {
      if (code === null) {
        server.offline.add("/api/ai/settings");
      } else {
        server.settingsError = code;
      }
      const user = userEvent.setup();
      await showBot();

      await findAccount(1);
      await choose(user, "Account", 1, WORK);
      expect(await screen.findByRole("alert")).toHaveTextContent(text);
      expect(shown("Account", 1)).toEqual([WORK]);
      expect(server.bots[0]?.steps).toEqual([unbound()]);

      server.offline.clear();
      server.settingsError = null;
      await user.click(screen.getByRole("button", { name: "Retry" }));

      expect(await screen.findByText("Saved.")).toBeInTheDocument();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(server.bots[0]?.steps).toEqual([step("codex", 3)]);
    },
  );

  it("offers a retry for another bot's unsaved choice", async () => {
    server.offline.add("/api/ai/settings");
    const user = userEvent.setup();
    const view = await showBot();

    await findAccount(1);
    await choose(user, "Account", 1, WORK);
    await screen.findByRole("alert");
    // Another bot's page keeps the failure in view with a retry named for
    // its bot.
    await chooseBot(view, "Second");
    expectDetail("Second");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Not saved: the engine is unreachable.",
    );
    expect(
      screen.getByRole("button", { name: "Retry Helper" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Retry" }),
    ).not.toBeInTheDocument();
    await findAccount(1);
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);

    server.offline.clear();
    await user.click(screen.getByRole("button", { name: "Retry Helper" }));
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([step("codex", 3)]);
    });
    expect(
      screen.queryByRole("button", { name: "Retry Helper" }),
    ).not.toBeInTheDocument();
  });

  it("keeps a typed model another device changed, and writes it only on Enter", async () => {
    const user = userEvent.setup();
    const { update } = await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "mine");
    const loads = server.calls.length;
    server.bots[1] = { bot_id: 2, steps: [step("claude", 4, "theirs")] };
    update({ revision: 7n });

    expect(
      await screen.findByText(
        "Changed on another device. Press Enter to keep yours.",
      ),
    ).toBeInTheDocument();
    expect(server.calls.length).toBeGreaterThan(loads);
    expect(customField(1)).toHaveValue("mine");
    expect(customField(1)).toHaveFocus();

    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(server.bots[1]?.steps).toEqual([step("claude", 4, "mine")]);
    });
    expect(saved()).toEqual([
      { bot_id: 2, steps: [step("claude", 4, "mine")] },
    ]);
  });

  it("does not overwrite another device's model when the field is left", async () => {
    const user = userEvent.setup();
    const { update } = await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "mine");
    server.bots[1] = { bot_id: 2, steps: [step("claude", 4, "theirs")] };
    update({ revision: 7n });
    await screen.findByText(
      "Changed on another device. Press Enter to keep yours.",
    );

    await user.tab();
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);
    expect(server.bots[1].steps).toEqual([step("claude", 4, "theirs")]);
  });

  it("drops a typed model when another device moves its row to another provider", async () => {
    const user = userEvent.setup();
    const { update } = await showBot("Second");

    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "mine");
    server.bots[1] = { bot_id: 2, steps: [step("codex", 3)] };
    update({ revision: 7n });

    await waitFor(() => {
      expect(shown("Account", 1)).toEqual([WORK]);
    });
    expect(modelPicker(1).textContent).toBe(AUTO_LABEL);
    expect(queryCustom(1)).not.toBeInTheDocument();
    await user.tab();
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);
  });

  it("lets another device's change win over an unsaved failed one", async () => {
    server.offline.add("/api/ai/settings");
    const user = userEvent.setup();
    const { update } = await showBot();

    await findAccount(1);
    await choose(user, "Account", 1, WORK);
    await screen.findByRole("alert");

    server.offline.clear();
    server.bots[0] = { bot_id: 1, steps: [step("claude", 4)] };
    update({ revision: 8n });

    expect(
      await screen.findByText("Changed on another device."),
    ).toBeInTheDocument();
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Retry" }),
    ).not.toBeInTheDocument();
    expect(saved()).toEqual([]);
  });

  it("points to AI Accounts when there is no account, offering only every future account of a provider", async () => {
    server.accounts = [];
    const user = userEvent.setup();
    await showBot();

    expect(await screen.findByText("No accounts yet.")).toBeInTheDocument();
    expect(screen.getByText("Add one in AI Accounts.")).toBeInTheDocument();
    expect(shownSteps()).toEqual([[UNCHOSEN, AUTO_LABEL]]);
    // The account button stays usable, so a search can focus it.
    expect(accountButton(1)).toBeEnabled();
    expect(await offered(user, "Account", 1)).toEqual([
      "All Codex accounts",
      "All Claude Code accounts",
    ]);
    expect(accountButton(1)).toHaveFocus();
    expect(catalogLoads()).toEqual([]);
    expect(saved()).toEqual([]);
    // Approvals need no AI account.
    await modeShown("Auto");
    expect(modeSelect()).toBeEnabled();
  });

  it("shows on Bot settings an account renamed in AI Accounts", async () => {
    const user = userEvent.setup();
    const { update } = showAi({ page: "ai-accounts", botId: 2 });

    const row = await openAction(user, "Spare", "Rename");
    const field = within(row).getByRole("textbox", { name: "New name" });
    await user.clear(field);
    await user.type(field, "Travel{Enter}");
    await screen.findByText("Renamed to Travel.");

    update({ page: "bot-settings" });
    await screen.findByRole("region", { name: "Second" });
    await findAccount(1);
    const named = await choices(user, "Account", 1);
    expect(named).toContain("Travel (Codex)");
    expect(named).not.toContain(SPARE);
  });

  it("drops the models of an account removed in AI Accounts, and no more", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [
        step("codex", 5, "fake-codex-beta"),
        step("claude", 4),
        step("codex", 5),
      ],
    };
    const user = userEvent.setup();
    const { update } = showAi({ page: "ai-accounts", botId: 2 });

    const row = await openAction(user, "Spare", "Remove");
    await user.click(
      within(row).getByRole("button", { name: "Remove account" }),
    );
    await screen.findByText("Spare was removed.");

    update({ page: "bot-settings" });
    await screen.findByRole("region", { name: "Second" });
    await findAccount(1);
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);
    // Not widened to every Claude Code account, and nothing written.
    expect(await offered(user, "Account", 1)).toEqual([
      "All Codex accounts",
      WORK,
      "All Claude Code accounts",
      `${HOME}*`,
    ]);
    expect(saved()).toEqual([]);
  });

  it("goes back to the unbound Auto step when its only account is removed", async () => {
    const user = userEvent.setup();
    const { update } = showAi({ page: "ai-accounts", botId: 2 });

    const row = await openAction(user, "Home", "Remove");
    await user.click(
      within(row).getByRole("button", { name: "Remove account" }),
    );
    await screen.findByText("Home was removed.");

    update({ page: "bot-settings" });
    await screen.findByRole("region", { name: "Second" });
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(shownSteps()).toEqual([[UNCHOSEN, AUTO_LABEL]]);
    expect(modelPicker(1)).toBeDisabled();
    expect(shown("Effort")).toEqual([]);
    expect(queryRemove(1)).not.toBeInTheDocument();
    // No other account was put in its place.
    expect(server.bots[1]?.steps).toEqual([unbound()]);
    expect(saved()).toEqual([]);
  });
});

describe("bot AI effort and Fast mode", () => {
  beforeEach(signInAll);

  it("offers each model's levels as its CLI reports them and saves one with its step, Auto as no effort", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta"),
        step("claude", 4, "fake-claude-dusk"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    // Only the model is a select; account and effort are buttons, and the
    // effort reads as one, never as a second "Auto".
    expect(within(orderSection()).getAllByRole("combobox")).toHaveLength(2);
    expect(
      within(orderSection()).getAllByRole("combobox", {
        name: /^Model [12]$/u,
      }),
    ).toHaveLength(2);
    expect(effortButton(1)).toHaveAccessibleName(
      `Effort 1 ${AUTO_LABEL} effort`,
    );
    expect(effortButton(1)).toHaveTextContent(`${AUTO_LABEL} effort`);
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [WORK, "Fake Beta"],
        [HOME, "Fake Dusk"],
      ]);
    });
    expect(shown("Effort")).toEqual([AUTO_LABEL, AUTO_LABEL]);
    expect(effortButton(1)).toHaveAttribute("aria-expanded", "false");
    expect(await offered(user, "Effort", 1)).toEqual([
      `${AUTO_LABEL}*`,
      ...levels("low", "medium", "zesty"),
    ]);
    expect(effortButton(1)).toHaveFocus();
    // Each model offers only its own levels.
    expect(await choices(user, "Effort", 2)).toEqual([
      AUTO_LABEL,
      ...levels("low", "max"),
    ]);

    const [zesty = "", max = ""] = levels("zesty", "max");
    await choose(user, "Effort", 1, zesty);
    expect(effortButton(1)).toHaveFocus();
    expect(shown("Effort", 1)).toEqual([zesty]);
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3, "fake-codex-beta", { effort: "zesty" }),
            step("claude", 4, "fake-claude-dusk"),
          ],
        },
      ]);
    });
    await choose(user, "Effort", 2, max);
    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(saved()[1]).toEqual({
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "zesty" }),
        step("claude", 4, "fake-claude-dusk", { effort: "max" }),
      ],
    });
    expect(await offered(user, "Effort", 2)).toEqual([
      AUTO_LABEL,
      ...levels("low"),
      `${max}*`,
    ]);

    // Auto sends no effort at all.
    await choose(user, "Effort", 1, AUTO_LABEL);
    await waitFor(() => {
      expect(saved()).toHaveLength(3);
    });
    expect(saved()[2]).toEqual({
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta"),
        step("claude", 4, "fake-claude-dusk", { effort: "max" }),
      ],
    });
    expect(shown("Effort")).toEqual([AUTO_LABEL, max]);
  });

  it("walks a model's levels inside Settings with the arrow keys, choosing only on Enter, and Escape keeps Settings open", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [step("codex", 3, "fake-codex-beta", { effort: "medium" })],
    };
    const sections: readonly SettingsShellSection[] = [
      {
        id: "bot-settings",
        title: "Bots",
        group: "Bots",
        icon: BotIcon,
        items: [],
        subpages: {
          all: "All bots",
          entries: BOTS.map((bot) => ({ id: bot.id, title: bot.name })),
        },
      },
    ];
    const settings = new AiSettings(KEY);
    const user = userEvent.setup();
    render(
      <SettingsShell sections={sections}>
        {(_id, subpageId) => (
          <AiSection
            settings={settings}
            bots={BOTS}
            revision={0n}
            approvalsRevision={0n}
            askingRevision={0n}
            learningRevision={0n}
            imagesRevision={0n}
            permissionsRevision={0n}
            botId={subpageId}
            page="bot-settings"
          />
        )}
      </SettingsShell>,
    );

    const search = screen.getByRole("searchbox", { name: "Search settings" });
    await user.type(search, "Second{Enter}");
    await screen.findByRole("region", { name: "Second" });
    expectDetail("Second");
    await user.clear(search);
    await user.type(search, "Helper{Enter}");
    await screen.findByRole("region", { name: "Helper" });
    expectDetail("Helper");
    await user.clear(search);
    await waitFor(() => {
      expect(shownSteps()).toEqual([[WORK, "Fake Beta"]]);
    });
    const [low = "", medium = "", zesty = ""] = levels(
      "low",
      "medium",
      "zesty",
    );
    act(() => {
      effortButton(1).focus();
    });
    await user.keyboard("{Enter}");
    const group = screen.getByRole("group", { name: "Effort 1" });
    const choice = (name: string) =>
      within(group).getByRole("button", { name });
    // Auto and the model's levels, without the chat's Default, the saved
    // one checked; opening leaves the focus on the button.
    expect(within(group).getAllByRole("button")).toEqual(
      [AUTO_LABEL, low, medium, zesty].map(choice),
    );
    expect(within(group).getAllByRole("button", { pressed: true })).toEqual([
      choice(medium),
    ]);
    expect(effortButton(1)).toHaveFocus();
    expect(effortButton(1)).toHaveAttribute("aria-expanded", "true");
    // The arrows enter the levels at either end and walk them round; Home
    // and End jump to the ends.
    await user.keyboard("{ArrowDown}");
    expect(choice(AUTO_LABEL)).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(choice(low)).toHaveFocus();
    await user.keyboard("{End}");
    expect(choice(zesty)).toHaveFocus();
    await user.keyboard("{ArrowDown}");
    expect(choice(AUTO_LABEL)).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(choice(zesty)).toHaveFocus();
    await user.keyboard("{Home}");
    expect(choice(AUTO_LABEL)).toHaveFocus();
    expect(shown("Effort", 1)).toEqual([medium]);
    // Escape closes only the levels, back on their button.
    await user.keyboard("{Escape}");
    expect(queryChoices("Effort", 1)).not.toBeInTheDocument();
    expect(effortButton(1)).toHaveFocus();
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    expect(saved()).toEqual([]);

    await user.keyboard("{Enter}");
    await user.keyboard("{ArrowUp}");
    expect(
      within(screen.getByRole("group", { name: "Effort 1" })).getByRole(
        "button",
        { name: zesty },
      ),
    ).toHaveFocus();
    expect(saved()).toEqual([]);
    await user.keyboard("{Enter}");
    expect(queryChoices("Effort", 1)).not.toBeInTheDocument();
    expect(effortButton(1)).toHaveFocus();
    expect(shown("Effort", 1)).toEqual([zesty]);
    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(saved()).toEqual([
      {
        bot_id: 1,
        steps: [step("codex", 3, "fake-codex-beta", { effort: "zesty" })],
      },
    ]);

    // Another bot from the menu, inside Settings, which stays open; the
    // saved level stays with its own bot.
    await user.type(search, "Second{Enter}");
    await screen.findByRole("region", { name: "Second" });
    expectDetail("Second");
    await findAccount(1);
    expect(shownSteps()).toEqual([[HOME, AUTO_LABEL]]);
    expect(screen.getByRole("region", { name: "Settings" })).toBeVisible();
    await user.clear(search);
    await user.type(search, "Helper{Enter}");
    await screen.findByRole("region", { name: "Helper" });
    expectDetail("Helper");
    await findAccount(1);
    expect(shown("Effort", 1)).toEqual([zesty]);
    expect(saved()).toHaveLength(1);
  });

  it("keeps an effort the new model offers, drops one it does not, and shows a stored one it lacks", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "", { effort: "high" }),
        step("codex", 5, "fake-codex-gamma", { effort: "ancient" }),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    expect(shown("Effort")).toEqual(levels("high", "ancient"));
    await waitFor(() => {
      expect(shownModels()).toEqual([AUTO_LABEL, "Fake Gamma"]);
    });
    // Auto offers the levels of the CLI's default model.
    expect(await choices(user, "Effort", 1)).toEqual(CODEX_AUTO_EFFORTS);
    // A stored level the model does not list stays shown and chosen.
    expect(await offered(user, "Effort", 2)).toEqual([
      AUTO_LABEL,
      `${effortLabel("ancient")}*`,
    ]);

    const [low = ""] = levels("low");
    await choose(user, "Effort", 1, low);
    await pickModel(user, 1, "Fake Beta");
    expect(shown("Effort", 1)).toEqual([low]);
    await waitFor(() => {
      expect(server.bots[0]?.steps[0]).toEqual(
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
      );
    });
    // A model without levels has nothing to pick: Auto only.
    await pickModel(user, 1, "Fake Gamma");
    expect(shown("Effort", 1)).toEqual([AUTO_LABEL]);
    expect(effortButton(1)).toBeDisabled();
    await waitFor(() => {
      expect(server.bots[0]?.steps[0]).toEqual(
        step("codex", 3, "fake-codex-gamma"),
      );
    });

    // Back on Auto, the default model's levels come back, unchosen.
    await pickModel(user, 1, AUTO_LABEL);
    expect(effortButton(1)).toBeEnabled();
    expect(await offered(user, "Effort", 1)).toEqual([
      `${AUTO_LABEL}*`,
      ...CODEX_AUTO_EFFORTS.slice(1),
    ]);
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("codex", 3),
        step("codex", 5, "fake-codex-gamma", { effort: "ancient" }),
      ]);
    });
  });

  it("offers Fast mode only on models whose CLI runs it, and never turns it back on by itself", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
        step("claude", 4, "fake-claude-dawn"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    expect(
      await screen.findByRole("button", { name: "Fast mode 1" }),
    ).toHaveAttribute("aria-pressed", "false");
    expect(queryFast(2)).not.toBeInTheDocument();

    await user.click(fastButton(1));
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3, "fake-codex-beta", { effort: "low", fast: true }),
            step("claude", 4, "fake-claude-dawn"),
          ],
        },
      ]);
    });
    // Off sends no Fast mode at all.
    await user.click(fastButton(1));
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(saved()[1]).toEqual({
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
        step("claude", 4, "fake-claude-dawn"),
      ],
    });

    // A model without Fast mode drops it; back on one, it starts off.
    await user.click(fastButton(1));
    await waitFor(() => {
      expect(saved()).toHaveLength(3);
    });
    await pickModel(user, 1, "Fake Alpha");
    expect(queryFast(1)).not.toBeInTheDocument();
    await waitFor(() => {
      expect(server.bots[0]?.steps[0]).toEqual(
        step("codex", 3, "fake-codex-alpha", { effort: "low" }),
      );
    });
    await pickModel(user, 1, "Fake Beta");
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => {
      expect(server.bots[0]?.steps[0]).toEqual(
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
      );
    });

    // Dusk runs in Fast mode, Auto never does.
    await pickModel(user, 2, "Fake Dusk");
    await user.click(fastButton(2));
    await waitFor(() => {
      expect(server.bots[0]?.steps[1]).toEqual(
        step("claude", 4, "fake-claude-dusk", { fast: true }),
      );
    });
    await pickModel(user, 2, AUTO_LABEL);
    expect(queryFast(2)).not.toBeInTheDocument();
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
        step("claude", 4),
      ]);
    });
    // A typed ID the CLI does not report gets no Fast mode either.
    await pickModel(user, 2, "Custom…");
    await user.type(customField(2), "fake-model.9{Enter}");
    await waitFor(() => {
      expect(server.bots[0]?.steps[1]).toEqual(
        step("claude", 4, "fake-model.9"),
      );
    });
    expect(queryFast(2)).not.toBeInTheDocument();
  });

  it("never offers Fast mode for Auto, even when the default model has it", async () => {
    server.models.set(4, [
      {
        id: "fake-claude-zip",
        label: "Fake Zip",
        efforts: ["low"],
        fast: true,
        default: true,
      },
    ]);
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    await offers(user, modelPicker(1), [AUTO_LABEL, "Fake Zip", "Custom…"]);
    expect(await choices(user, "Effort", 1)).toEqual([
      AUTO_LABEL,
      ...levels("low"),
    ]);
    expect(queryFast(1)).not.toBeInTheDocument();

    await pickModel(user, 1, "Fake Zip");
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => {
      expect(saved()).toEqual([
        { bot_id: 2, steps: [step("claude", 4, "fake-claude-zip")] },
      ]);
    });
  });

  it("keeps effort and Fast mode with a step through moves, only its model on another account of its provider, and nothing with another provider", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "zesty", fast: true }),
        step("claude", 4, "fake-claude-dusk", { effort: "low" }),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    await user.click(rowButton("Move", 2, "up"));
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [HOME, "Fake Dusk"],
        [WORK, "Fake Beta"],
      ]);
    });
    expect(shown("Effort")).toEqual(levels("low", "zesty"));
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "false");
    expect(fastButton(2)).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("claude", 4, "fake-claude-dusk", { effort: "low" }),
        step("codex", 3, "fake-codex-beta", { effort: "zesty", fast: true }),
      ]);
    });

    // Another account of the provider keeps the model; its effort and Fast
    // mode start over, since that account was never asked about them.
    await choose(user, "Account", 2, SPARE);
    expect(accountButton(2)).toHaveFocus();
    expect(accountButton(2)).toHaveAccessibleName(`Account 2: ${SPARE}`);
    await waitFor(() => {
      expect(server.bots[0]?.steps[1]).toEqual(
        step("codex", 5, "fake-codex-beta"),
      );
    });
    expect(shown("Effort", 2)).toEqual([AUTO_LABEL]);
    await waitFor(() => {
      expect(fastButton(2)).toHaveAttribute("aria-pressed", "false");
    });
    // The model keeps an effort it offers, also across Claude Code models.
    await pickModel(user, 1, "Fake Dawn");
    expect(shown("Effort", 1)).toEqual(levels("low"));

    // Another provider starts over: model, effort, and Fast mode.
    await choose(user, "Account", 2, HOME);
    expect(shownSteps()).toEqual([
      [HOME, "Fake Dawn"],
      [HOME, AUTO_LABEL],
    ]);
    expect(shown("Effort")).toEqual([...levels("low"), AUTO_LABEL]);
    expect(queryFast(2)).not.toBeInTheDocument();
    await waitFor(() => {
      expect(server.bots[0]?.steps).toEqual([
        step("claude", 4, "fake-claude-dawn", { effort: "low" }),
        step("claude", 4),
      ]);
    });
    expect(await choices(user, "Effort", 2)).toEqual(CLAUDE_AUTO_EFFORTS);
  });

  it("holds back a repeated account and model whatever its effort or Fast mode", async () => {
    server.bots[0] = {
      bot_id: 1,
      steps: [
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
        step("codex", 3, "fake-codex-alpha"),
      ],
    };
    const user = userEvent.setup();
    await showBot();

    await findAccount(2);
    await pickModel(user, 2, "Fake Beta");
    const repeated = "Models 1 and 2 are the same account and model.";
    expect(screen.getByRole("alert")).toHaveTextContent(repeated);
    await choose(user, "Effort", 2, effortLabel("medium"));
    await user.click(fastButton(2));
    expect(screen.getByRole("alert")).toHaveTextContent(repeated);
    await act(() => Promise.resolve());
    expect(saved()).toEqual([]);

    // Once the other row differs, the held one is written as chosen.
    await pickModel(user, 1, "Fake Alpha");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3, "fake-codex-alpha", { effort: "low" }),
            step("codex", 3, "fake-codex-beta", {
              effort: "medium",
              fast: true,
            }),
          ],
        },
      ]);
    });
  });

  it("adds a model with the effort chosen while it waited, unless its account changed", async () => {
    server.bots[0] = { bot_id: 1, steps: [step("codex", 3)] };
    const user = userEvent.setup();
    await showBot();

    await findAccount(1);
    await offers(user, modelPicker(1), CODEX_MODELS);
    await user.click(addButton());
    expect(shown("Effort", 2)).toEqual([]);
    await choose(user, "Account", 2, WORK);
    const repeated =
      "Model 1 already uses this account and model. Choose another model.";
    expect(screen.getByRole("alert")).toHaveTextContent(repeated);
    expect(effortButton(2)).toBeEnabled();
    expect(await choices(user, "Effort", 2)).toEqual(CODEX_AUTO_EFFORTS);
    const [low = "", high = ""] = levels("low", "high");
    await choose(user, "Effort", 2, low);
    expect(screen.getByRole("alert")).toHaveTextContent(repeated);
    expect(saved()).toEqual([]);

    // A model that offers the level keeps it.
    await pickModel(user, 2, "Fake Beta");
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 1,
          steps: [
            step("codex", 3),
            step("codex", 3, "fake-codex-beta", { effort: "low" }),
          ],
        },
      ]);
    });
    expect(shown("Effort")).toEqual([AUTO_LABEL, low]);

    // Another account does not.
    await user.click(addButton());
    await choose(user, "Account", 3, WORK);
    await choose(user, "Effort", 3, high);
    expect(saved()).toHaveLength(1);
    await choose(user, "Account", 3, SPARE);
    await waitFor(() => {
      expect(saved()).toHaveLength(2);
    });
    expect(saved()[1]).toEqual({
      bot_id: 1,
      steps: [
        step("codex", 3),
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
        step("codex", 5),
      ],
    });
    expect(shown("Effort")).toEqual([AUTO_LABEL, low, AUTO_LABEL]);
  });

  it("spells out every account with the effort and Fast mode of the automatic step", async () => {
    server.accounts.push({
      ...account(6, "Desk", "claude"),
      status: "signed_in",
    });
    server.bots[1] = {
      bot_id: 2,
      steps: [
        step("claude", null, "fake-claude-dusk", { effort: "max", fast: true }),
      ],
    };
    const user = userEvent.setup();
    await showBot("Second");

    await findAccount(1);
    const [max = ""] = levels("max");
    expect(shown("Effort", 1)).toEqual([max]);
    expect(
      await screen.findByRole("button", { name: "Fast mode 1" }),
    ).toHaveAttribute("aria-pressed", "true");
    await user.click(addButton());
    await choose(user, "Account", 2, WORK);
    await waitFor(() => {
      expect(saved()).toEqual([
        {
          bot_id: 2,
          steps: [
            step("claude", 4, "fake-claude-dusk", {
              effort: "max",
              fast: true,
            }),
            step("claude", 6, "fake-claude-dusk", {
              effort: "max",
              fast: true,
            }),
            step("codex", 3),
          ],
        },
      ]);
    });
    expect(shown("Effort")).toEqual([max, max, AUTO_LABEL]);
  });

  it("keeps the saved effort and Fast mode after reopening, and follows another device", async () => {
    server.bots[1] = {
      bot_id: 2,
      steps: [
        step("claude", 4, "fake-claude-dusk", { effort: "max", fast: true }),
        step("codex", 3, "fake-codex-beta", { effort: "low" }),
      ],
    };
    const user = userEvent.setup();
    const first = await showBot("Second");

    await findAccount(2);
    const [max = "", low = "", zesty = ""] = levels("max", "low", "zesty");
    expect(shown("Effort")).toEqual([max, low]);
    await waitFor(() => {
      expect(shownSteps()).toEqual([
        [HOME, "Fake Dusk"],
        [WORK, "Fake Beta"],
      ]);
    });
    expect(fastButton(2)).toHaveAttribute("aria-pressed", "false");
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "true");
    await user.click(fastButton(2));
    await choose(user, "Effort", 1, low);
    const mine = [
      step("claude", 4, "fake-claude-dusk", { effort: "low", fast: true }),
      step("codex", 3, "fake-codex-beta", { effort: "low", fast: true }),
    ];
    await waitFor(() => {
      expect(server.bots[1]?.steps).toEqual(mine);
    });
    await screen.findByText("Saved.");
    first.unmount();

    const { update } = await showBot("Second");
    await findAccount(2);
    expect(shown("Effort")).toEqual([low, low]);
    expect(
      await screen.findByRole("button", { name: "Fast mode 1" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      await screen.findByRole("button", { name: "Fast mode 2" }),
    ).toHaveAttribute("aria-pressed", "true");

    const writes = saved().length;
    server.bots[1] = {
      bot_id: 2,
      steps: [
        step("claude", 4, "fake-claude-dusk", { effort: "max" }),
        step("codex", 3, "fake-codex-beta", { effort: "zesty", fast: true }),
      ],
    };
    update({ revision: 9n });
    await waitFor(() => {
      expect(shown("Effort")).toEqual([max, zesty]);
    });
    expect(fastButton(1)).toHaveAttribute("aria-pressed", "false");
    expect(fastButton(2)).toHaveAttribute("aria-pressed", "true");
    expect(saved()).toHaveLength(writes);
  });
});

/** How often the approval policies were loaded so far. */
function approvalLoads(): number {
  return server.calls.filter(
    (call) => call.method === "GET" && call.path === "/api/ai/approvals",
  ).length;
}

/** Waits until the Approvals section shows a loaded policy as `mode`. */
async function modeShown(mode: "Auto" | "Manual" | "Custom") {
  await waitFor(() => {
    expect(modeSelect().textContent).toBe(mode);
  });
}

describe("bot settings tabs", () => {
  it("shows the tab of the setting a link, a search, or Back leads to", async () => {
    const settings = new AiSettings(KEY);
    const page = (target: SettingsTarget | null, botId = 1) => (
      <SettingsJumpContext
        value={{
          target,
          jump: () => undefined,
          name: () => undefined,
          openPage: () => undefined,
        }}
      >
        <AiSection
          settings={settings}
          bots={BOTS}
          revision={0n}
          approvalsRevision={0n}
          askingRevision={0n}
          learningRevision={0n}
          imagesRevision={0n}
          permissionsRevision={0n}
          botId={botId}
          page="bot-settings"
        />
      </SettingsJumpContext>
    );
    // A link opens its tab at once, before anything loaded.
    const view = render(page({ id: "approvals" }));
    expectTab("Access");
    await modeShown("Auto");

    const places: readonly (readonly [string, BotTab])[] = [
      ["order", "General"],
      ["permissions", "Access"],
      ["asking", "General"],
      ["channel-permissions", "Channels"],
      ["learning", "General"],
      ["connected-apps", "Apps"],
      ["approvals", "Access"],
      ["app-inbox", "Apps"],
    ];
    for (const [id, tab] of places) {
      view.rerender(page({ id }));
      expectTab(tab);
    }
    view.rerender(page({ id: "approvals", by: "history" }));
    expectTab("Access");
    // Back to the bot's own address, and another bot, start on General.
    view.rerender(page(null));
    expectTab("General");
    view.rerender(page({ id: "approvals" }));
    view.rerender(page(null, 2));
    await screen.findByRole("region", { name: "Second" });
    expectTab("General");
    expect(policyWrites()).toEqual([]);
    expect(saved()).toEqual([]);
  });

  it("walks the tabs with the arrow keys, Home, and End, one of them in the Tab order", async () => {
    const user = userEvent.setup();
    await showBot();
    expectTab("General");
    act(() => {
      botTab("General").focus();
    });

    const steps: readonly (readonly [string, BotTab])[] = [
      ["{ArrowRight}", "Access"],
      ["{ArrowRight}", "Channels"],
      ["{ArrowRight}", "Apps"],
      ["{ArrowRight}", "General"],
      ["{ArrowLeft}", "Apps"],
      ["{Home}", "General"],
      ["{End}", "Apps"],
      ["{ArrowLeft}", "Channels"],
    ];
    for (const [key, tab] of steps) {
      await user.keyboard(key);
      expectTab(tab);
      expect(botTab(tab)).toHaveFocus();
      expect(
        screen.getAllByRole("tab").filter((entry) => entry.tabIndex === 0),
      ).toEqual([botTab(tab)]);
    }
  });

  it("starts the channels only once their tab is opened, then keeps what was typed there", async () => {
    const started = vi.fn<() => void>();
    function Channels() {
      useEffect(() => {
        started();
      }, []);
      return <Input aria-label="Channel draft" />;
    }
    const user = userEvent.setup();
    const view = await showBot("Helper", {
      channelPermissions: <Channels />,
      children: "Apps of this bot",
    });
    showTab("Access");
    showTab("Apps");
    expect(screen.getByText("Apps of this bot")).toBeVisible();
    expect(started).not.toHaveBeenCalled();

    showTab("Channels");
    expect(screen.getByText("Apps of this bot")).not.toBeVisible();
    await user.type(
      screen.getByRole("textbox", { name: "Channel draft" }),
      "general",
    );
    await user.click(botTab("General"));
    expectTab("General");
    expect(
      screen.queryByRole("textbox", { name: "Channel draft" }),
    ).not.toBeInTheDocument();
    await user.click(botTab("Channels"));
    expect(screen.getByRole("textbox", { name: "Channel draft" })).toHaveValue(
      "general",
    );
    expect(started).toHaveBeenCalledTimes(1);

    // Another bot starts on its General again.
    await chooseBot(view, "Second");
    expectTab("General");
  });

  it("keeps a custom model that cannot be saved while another tab is shown", async () => {
    const user = userEvent.setup();
    await showBot("Second");
    await findAccount(1);
    await pickModel(user, 1, "Custom…");
    await user.type(customField(1), "fake model!");

    await user.click(botTab("Access"));
    await modeShown("Auto");
    await user.click(botTab("General"));
    expect(customField(1)).toHaveValue("fake model!");
    expect(customField(1)).toBeInvalid();
    expect(saved()).toEqual([]);
  });

  it("names the tab of an unsaved change while another one is shown, for its own bot only", async () => {
    server.offline.add("POST /api/ai/approvals");
    const user = userEvent.setup();
    const view = await showBot();
    await modeShown("Auto");
    await pickOption(user, modeSelect(), "Manual");
    await within(approvalsSection()).findByText(
      "Not saved: the engine is unreachable.",
    );

    showTab("General");
    expect(botTab("Access")).toHaveAccessibleName("Access, not saved");
    expect(screen.getByText("Not saved: Access.")).toBeVisible();

    await chooseBot(view, "Second");
    expect(botTab("Access")).toHaveAccessibleName("Access");
    expect(screen.queryByText("Not saved: Access.")).not.toBeInTheDocument();
    await chooseBot(view, "Helper");
    expect(botTab("Access")).toHaveAccessibleName("Access, not saved");

    server.offline.clear();
    await user.click(
      within(approvalsSection()).getByRole("button", {
        name: "Retry saving approvals",
      }),
    );
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(policy("manual"));
    });
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    showTab("General");
    expect(botTab("Access")).toHaveAccessibleName("Access");
    expect(screen.queryByText("Not saved: Access.")).not.toBeInTheDocument();
  });
});

describe("bot approvals", () => {
  it("sets every kind at once for one bot, leaving the other bots as they are", async () => {
    server.approvals.set(2, policy("manual", { computer: "auto" }));
    const user = userEvent.setup();
    const view = await showBot();

    await modeShown("Auto");
    expect(await options(user, modeSelect())).toEqual(["Auto", "Manual"]);
    expect(shownPolicy()).toEqual(policy("auto"));
    expect(policyWrites()).toEqual([]);

    await pickOption(user, modeSelect(), "Manual");
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    expect(policyWrites()).toEqual([
      { bot_id: 1, approvals: policy("manual") },
    ]);
    expect(modeSelect().textContent).toBe("Manual");
    expect(shownPolicy()).toEqual(policy("manual"));

    // The shown mode again writes nothing.
    await pickOption(user, modeSelect(), "Manual");
    await act(() => Promise.resolve());
    expect(policyWrites()).toHaveLength(1);
    // Only this bot's policy changed, and no model order was written.
    expect(server.approvals.get(2)).toEqual(
      policy("manual", { computer: "auto" }),
    );
    expect(saved()).toEqual([]);

    // The other bot shows its own policy.
    await chooseBot(view, "Second");
    await modeShown("Custom");
    expect(shownPolicy()).toEqual(policy("manual", { computer: "auto" }));

    await pickOption(user, modeSelect(), "Auto");
    await waitFor(() => {
      expect(server.approvals.get(2)).toEqual(policy("auto"));
    });
    expect(server.approvals.get(1)).toEqual(policy("manual"));
    expect(await options(user, modeSelect())).toEqual(["Auto", "Manual"]);
    expect(policyWrites()).toEqual([
      { bot_id: 1, approvals: policy("manual") },
      { bot_id: 2, approvals: policy("auto") },
    ]);
    await chooseBot(view, "Helper");
    await modeShown("Manual");
    expect(policyWrites()).toHaveLength(2);
  });

  it("preserves saved Manual setup and disabled management until explicitly changed", async () => {
    const manualSetup = policy("auto", { mcp_setup: "manual" });
    server.approvals.set(1, manualSetup);
    server.permissions.set(1, { manage: false });
    const user = userEvent.setup();
    const view = await showBot();
    await modeShown("Custom");
    expect(kindSelect("mcp_setup")).toHaveTextContent("Manual");

    await pickOption(user, modeSelect(), "Auto");
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    expect(shownPolicy()).toEqual(policy("auto"));
    expect(await manageSwitch()).not.toBeChecked();

    view.unmount();
    await showBot();
    await modeShown("Auto");
    expect(kindSelect("mcp_setup")).toHaveTextContent("Auto");

    await pickOption(user, kindSelect("mcp_setup"), "Manual");
    await modeShown("Custom");
    expect(shownPolicy()).toEqual(manualSetup);
    await pickOption(user, kindSelect("mcp_setup"), "Auto");
    await modeShown("Auto");
    expect(shownPolicy()).toEqual(policy("auto"));

    await pickOption(user, modeSelect(), "Manual");
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(policy("manual"));
    });
    expect(modeSelect().textContent).toBe("Manual");
    expect(shownPolicy()).toEqual(policy("manual"));
    expect(policyWrites()).toEqual([
      { bot_id: 1, approvals: policy("auto") },
      { bot_id: 1, approvals: manualSetup },
      { bot_id: 1, approvals: policy("auto") },
      { bot_id: 1, approvals: policy("manual") },
    ]);
    expect(permissionWrites()).toEqual([]);
  });

  it("shows a mixed policy as Custom and changes each kind on its own", async () => {
    server.approvals.set(1, policy("auto", { computer: "manual" }));
    const user = userEvent.setup();
    await showBot();

    await modeShown("Custom");
    expect(await options(user, modeSelect())).toEqual([
      "Auto",
      "Manual",
      "Custom (disabled)",
    ]);
    for (const kind of POLICY_KINDS) {
      expect(await options(user, kindSelect(kind))).toEqual(["Auto", "Manual"]);
    }
    expect(shownPolicy()).toEqual(policy("auto", { computer: "manual" }));

    await pickOption(user, kindSelect("bots"), "Manual");
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(
        policy("auto", { computer: "manual", bots: "manual" }),
      );
    });
    expect(modeSelect().textContent).toBe("Custom");
    await pickOption(user, kindSelect("computer"), "Auto");
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(
        policy("auto", { bots: "manual" }),
      );
    });
    expect(policyWrites()).toEqual([
      {
        bot_id: 1,
        approvals: policy("auto", { computer: "manual", bots: "manual" }),
      },
      { bot_id: 1, approvals: policy("auto", { bots: "manual" }) },
    ]);

    // Turning every kind to Manual one by one reads as Manual.
    for (const kind of POLICY_KINDS) {
      if (kind !== "bots") {
        await pickOption(user, kindSelect(kind), "Manual");
      }
    }
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(policy("manual"));
    });
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    expect(modeSelect().textContent).toBe("Manual");
    expect(await options(user, modeSelect())).toEqual(["Auto", "Manual"]);
    expect(shownPolicy()).toEqual(policy("manual"));

    // The mode for all overrides every kind's own.
    await pickOption(user, kindSelect("soul"), "Auto");
    await modeShown("Custom");
    await pickOption(user, modeSelect(), "Auto");
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(policy("auto"));
    });
    expect(shownPolicy()).toEqual(policy("auto"));
  });

  it.each([
    ["unreachable", null, "Not saved: the engine is unreachable."],
    ["refused", "invalid", "Not saved: the engine refused this choice."],
    [
      "rate limited",
      "limited",
      "Not saved: too many changes. Retry in a moment.",
    ],
  ])(
    "keeps a policy the engine did not save (%s) until a retry",
    async (_case, code, text) => {
      const user = userEvent.setup();
      const view = await showBot();
      await modeShown("Auto");
      if (code === null) {
        server.offline.add("POST /api/ai/approvals");
      } else {
        server.approvalsError = code;
      }

      await pickOption(user, modeSelect(), "Manual");
      expect(
        await within(approvalsSection()).findByText(text),
      ).toBeInTheDocument();
      // The unsaved policy stays shown, but the engine kept the old one.
      expect(modeSelect().textContent).toBe("Manual");
      expect(server.approvals.has(1)).toBe(false);

      // Another bot's page has its own policy and nothing to retry; the
      // unsaved one is still there on coming back.
      await chooseBot(view, "Second");
      await modeShown("Auto");
      expect(within(approvalsSection()).queryByText(text)).toBeNull();
      expect(
        within(approvalsSection()).queryByRole("button", {
          name: "Retry saving approvals",
        }),
      ).not.toBeInTheDocument();
      await chooseBot(view, "Helper");
      expect(modeSelect().textContent).toBe("Manual");
      expect(within(approvalsSection()).getByText(text)).toBeInTheDocument();

      server.offline.clear();
      server.approvalsError = null;
      await user.click(
        within(approvalsSection()).getByRole("button", {
          name: "Retry saving approvals",
        }),
      );
      await waitFor(() => {
        expect(approvalsStatus()).toHaveTextContent("Saved.");
      });
      expect(within(approvalsSection()).queryByText(text)).toBeNull();
      expect(
        within(approvalsSection()).queryByRole("button", {
          name: "Retry saving approvals",
        }),
      ).not.toBeInTheDocument();
      expect(server.approvals.get(1)).toEqual(policy("manual"));
      // Neither the failed write nor the retry touched the model order.
      expect(saved()).toEqual([]);
    },
  );

  it("writes changes made during a save once, as the newest policy", async () => {
    const user = userEvent.setup();
    await showBot();
    await modeShown("Auto");
    const release = hold("POST /api/ai/approvals");

    await pickOption(user, kindSelect("commands"), "Manual");
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saving…");
    });
    await pickOption(user, kindSelect("computer"), "Manual");
    await pickOption(user, kindSelect("skills"), "Manual");
    const newest: FakePolicy = {
      ...DEFAULT_POLICY,
      commands: "manual",
      computer: "manual",
      skills: "manual",
    };
    expect(shownPolicy()).toEqual(newest);
    expect(policyWrites()).toHaveLength(1);

    release();
    await waitFor(() => {
      expect(policyWrites()).toHaveLength(2);
    });
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    expect(policyWrites()).toEqual([
      { bot_id: 1, approvals: { ...DEFAULT_POLICY, commands: "manual" } },
      { bot_id: 1, approvals: newest },
    ]);
    expect(server.approvals.get(1)).toEqual(newest);
    expect(shownPolicy()).toEqual(newest);
  });

  it("finishes a policy save after switching bots mid-save, and saves another bot's at the same time", async () => {
    server.approvals.set(2, policy("manual"));
    const user = userEvent.setup();
    const view = await showBot();
    await modeShown("Auto");
    const release = hold("POST /api/ai/approvals");

    await pickOption(user, modeSelect(), "Manual");
    await chooseBot(view, "Second");
    await modeShown("Manual");

    // Another bot's change does not wait behind the first one's.
    await pickOption(user, modeSelect(), "Auto");
    await waitFor(() => {
      expect(policyWrites()).toHaveLength(2);
    });
    release();
    await waitFor(() => {
      expect(approvalsStatus()).toHaveTextContent("Saved.");
    });
    expect(server.approvals.get(1)).toEqual(policy("manual"));
    expect(server.approvals.get(2)).toEqual(policy("auto"));
    expect(modeSelect().textContent).toBe("Auto");
    expect(policyWrites()).toEqual([
      { bot_id: 1, approvals: policy("manual") },
      { bot_id: 2, approvals: policy("auto") },
    ]);

    await chooseBot(view, "Helper");
    await modeShown("Manual");
    expect(policyWrites()).toHaveLength(2);
  });

  it("follows another device's policy, keeping a change still being saved", async () => {
    server.approvals.set(1, policy("manual"));
    const user = userEvent.setup();
    const { update } = await showBot();
    await modeShown("Manual");

    // Another device's change shows on refresh, writing nothing.
    server.approvals.set(1, policy("manual", { skills: "auto" }));
    update({ approvalsRevision: 3n });
    await modeShown("Custom");
    expect(policyWrites()).toEqual([]);

    // A refresh while a change is still being saved keeps the change shown.
    const release = hold("POST /api/ai/approvals");
    await pickOption(user, modeSelect(), "Auto");
    await waitFor(() => {
      expect(policyWrites()).toHaveLength(1);
    });
    server.approvals.set(1, policy("manual"));
    const loads = approvalLoads();
    update({ approvalsRevision: 4n });
    await waitFor(() => {
      expect(approvalLoads()).toBeGreaterThan(loads);
    });
    await act(() => Promise.resolve());
    expect(modeSelect().textContent).toBe("Auto");
    expect(approvalsStatus()).toHaveTextContent("Saving…");

    // Once confirmed, the engine's newest policy shows.
    release();
    await modeShown("Manual");
    expect(policyWrites()).toHaveLength(1);
  });

  it("lets another device's policy win over an unsaved failed one, and keeps the failed one otherwise", async () => {
    const user = userEvent.setup();
    const { update } = await showBot();
    await modeShown("Auto");
    server.offline.add("POST /api/ai/approvals");

    await pickOption(user, modeSelect(), "Manual");
    await within(approvalsSection()).findByText(
      "Not saved: the engine is unreachable.",
    );

    // A refresh that finds the policy unchanged keeps the failed change.
    let loads = approvalLoads();
    update({ approvalsRevision: 5n });
    await waitFor(() => {
      expect(approvalLoads()).toBeGreaterThan(loads);
    });
    await act(() => Promise.resolve());
    expect(modeSelect().textContent).toBe("Manual");
    expect(
      within(approvalsSection()).getByRole("button", {
        name: "Retry saving approvals",
      }),
    ).toBeInTheDocument();

    // Another device's change replaces it, and nothing is retried.
    server.offline.clear();
    server.approvals.set(1, policy("auto", { channels: "manual" }));
    loads = approvalLoads();
    update({ approvalsRevision: 6n });
    await modeShown("Custom");
    expect(approvalLoads()).toBeGreaterThan(loads);
    expect(approvalsStatus()).toHaveTextContent("Changed on another device.");
    expect(
      within(approvalsSection()).queryByRole("button", {
        name: "Retry saving approvals",
      }),
    ).not.toBeInTheDocument();
    expect(
      within(approvalsSection()).queryByText(
        "Not saved: the engine is unreachable.",
      ),
    ).toBeNull();
    expect(policyWrites()).toEqual([]);
    expect(server.approvals.get(1)).toEqual(
      policy("auto", { channels: "manual" }),
    );
  });

  it("refreshes approvals only for policy changes, not model order changes", async () => {
    const { update } = await showBot();
    await modeShown("Auto");

    const loads = approvalLoads();
    update({ revision: 2n });
    await waitFor(() => {
      expect(
        server.calls.filter(
          (call) => call.method === "GET" && call.path === "/api/ai",
        ).length,
      ).toBeGreaterThan(1);
    });
    await act(() => Promise.resolve());
    expect(approvalLoads()).toBe(loads);

    server.approvals.set(1, policy("manual"));
    update({ approvalsRevision: 2n });
    await modeShown("Manual");
    expect(approvalLoads()).toBe(loads + 1);
  });

  it("waits for approvals to load, and loads again on retry", async () => {
    const release = hold("GET /api/ai/approvals");
    const user = userEvent.setup();
    const { update } = await showBot();

    expect(approvalsSection()).toHaveAttribute("aria-busy", "true");
    expect(within(approvalsSection()).getByText("Loading…")).toBeVisible();
    release();
    await modeShown("Auto");
    expect(approvalsSection()).not.toHaveAttribute("aria-busy", "true");

    // A failed refresh keeps the last loaded policy usable.
    server.offline.add("GET /api/ai/approvals");
    server.approvals.set(1, policy("manual"));
    update({ approvalsRevision: 2n });
    expect(
      await within(approvalsSection()).findByRole("alert"),
    ).toHaveTextContent(/Could not refresh approvals/u);
    expect(modeSelect().textContent).toBe("Auto");
    expect(modeSelect()).toBeEnabled();

    server.offline.clear();
    await user.click(
      within(approvalsSection()).getByRole("button", {
        name: "Retry loading approvals",
      }),
    );
    await modeShown("Manual");
    expect(within(approvalsSection()).queryByRole("alert")).toBeNull();
    expect(policyWrites()).toEqual([]);
  });

  it("shows a bot's order, models, and approvals again at once after another page, then what changed", async () => {
    signInAll();
    server.bots[0] = {
      bot_id: 1,
      steps: [step("codex", 3, "fake-codex-beta")],
    };
    const { update } = await showBot();
    await modeShown("Auto");
    await waitFor(() => {
      expect(shownSteps()).toEqual([[WORK, "Fake Beta"]]);
    });

    update({ page: "ai-accounts" });
    await screen.findByRole("region", { name: "AI Accounts" });
    const releases = [
      "GET /api/ai",
      "GET /api/ai/approvals",
      "/api/ai/models",
    ].map(hold);
    server.approvals.set(1, policy("manual"));
    update({ page: "bot-settings" });
    expect(shownSteps()).toEqual([[WORK, "Fake Beta"]]);
    expect(within(orderSection()).queryByText(/^Loading/u)).toBeNull();
    expect(modeSelect().textContent).toBe("Auto");
    expect(within(approvalsSection()).queryByText(/^Loading/u)).toBeNull();

    for (const release of releases) {
      release();
    }
    await modeShown("Manual");
    expect(shownSteps()).toEqual([[WORK, "Fake Beta"]]);
  });

  it("keeps saying a refresh failed until one works", async () => {
    const { update } = await showBot();
    await modeShown("Auto");
    const problem = /Could not refresh approvals/u;
    server.offline.add("GET /api/ai/approvals");
    update({ approvalsRevision: 2n });
    await within(approvalsSection()).findByText(problem);

    server.offline.clear();
    const release = hold("GET /api/ai/approvals");
    update({ approvalsRevision: 3n });
    expect(within(approvalsSection()).getByText(problem)).toBeInTheDocument();
    release();
    await waitFor(() => {
      expect(
        within(approvalsSection()).queryByText(problem),
      ).not.toBeInTheDocument();
    });
    expect(modeSelect().textContent).toBe("Auto");
  });

  it("explains approvals that never loaded, while the model order still works", async () => {
    server.offline.add("GET /api/ai/approvals");
    const user = userEvent.setup();
    const view = await showBot();

    expect(
      await within(approvalsSection()).findByRole("alert"),
    ).toHaveTextContent(/Could not load approvals/u);
    expect(
      within(approvalsSection()).queryByRole("combobox", {
        name: "Approval mode",
      }),
    ).not.toBeInTheDocument();
    // No policy is made up in the meantime.
    expect(
      within(approvalsSection()).queryByText(/^(Auto|Manual|Custom)$/u),
    ).toBeNull();
    await findAccount(1);
    expect(shownSteps()).toEqual([[UNCHOSEN, AUTO_LABEL]]);

    // No other bot's policy is made up either.
    await chooseBot(view, "Second");
    expect(within(approvalsSection()).getByRole("alert")).toHaveTextContent(
      /Could not load approvals/u,
    );
    expect(
      within(approvalsSection()).queryByRole("combobox", {
        name: "Approval mode",
      }),
    ).not.toBeInTheDocument();
    await chooseBot(view, "Helper");

    server.offline.clear();
    await user.click(
      within(approvalsSection()).getByRole("button", {
        name: "Retry loading approvals",
      }),
    );
    await modeShown("Auto");
    expect(policyWrites()).toEqual([]);
  });

  it("explains a bot the engine has no policy for yet", async () => {
    await showBot("Third", {
      bots: [...BOTS, { id: 3, name: "Third", sessionId: 13n }],
    });

    expect(
      await within(approvalsSection()).findByText(
        /No approval settings for this bot yet/u,
      ),
    ).toBeVisible();
    expect(
      within(approvalsSection()).queryByRole("combobox", {
        name: "Approval mode",
      }),
    ).not.toBeInTheDocument();
    expect(policyWrites()).toEqual([]);
  });

  it("shows the first bot when the open bot is removed", async () => {
    const { update } = await showBot("Second");
    await modeShown("Auto");

    update({ bots: BOTS.slice(0, 1) });
    expect(await screen.findByRole("region", { name: "Helper" })).toBeVisible();
    expectDetail("Helper");
    expect(
      screen.queryByRole("region", { name: "Second" }),
    ).not.toBeInTheDocument();
    expect(await screen.findByText(UNBOUND_HINT)).toBeInTheDocument();
    expect(policyWrites()).toEqual([]);
    expect(saved()).toEqual([]);
  });
});

/** The section of how often the bot asks back, on its tab. */
function askingSection() {
  showTab("General");
  return screen.getByRole("region", { name: "How often it asks back" });
}

type AskingChoice = "Rarely" | "Normally" | "Often";

function askingChoice(name: AskingChoice) {
  return within(askingSection()).getByRole("radio", { name });
}

function askingStatus() {
  return within(askingSection()).getByRole("status", { name: "" });
}

/** Waits until the section shows a loaded mode as `mode`. */
async function askingShown(mode: AskingChoice) {
  await waitFor(() => {
    expect(askingChoice(mode)).toBeChecked();
  });
}

/** The asking modes written so far. */
function askingWrites(): unknown[] {
  return posts("/api/ai/asking");
}

/** How often the asking modes were loaded so far. */
function askingLoads(): number {
  return server.calls.filter(
    (call) => call.method === "GET" && call.path === "/api/ai/asking",
  ).length;
}

describe("asking mode", () => {
  it("saves a mode for one bot only, and leaves the approvals alone", async () => {
    const user = userEvent.setup();
    const view = await showBot();
    await askingShown("Normally");
    // Each says what the bot does with it, not only its name.
    for (const name of ["Rarely", "Normally", "Often"] as const) {
      expect(askingChoice(name)).toHaveAccessibleDescription(/Asks /u);
    }

    await user.click(askingChoice("Often"));
    await waitFor(() => {
      expect(askingStatus()).toHaveTextContent("Saved.");
    });
    expect(askingWrites()).toEqual([{ bot_id: 1, mode: "collaborative" }]);
    expect(policyWrites()).toEqual([]);
    expect(saved()).toEqual([]);
    expect(modeSelect().textContent).toBe("Auto");

    await chooseBot(view, "Second");
    await askingShown("Normally");
    expect(askingStatus()).toBeEmptyDOMElement();
    await chooseBot(view, "Helper");
    await askingShown("Often");
    expect(askingWrites()).toHaveLength(1);
  });

  it("writes only the newest of the modes chosen during a save, also the one it started from", async () => {
    const user = userEvent.setup();
    await showBot();
    await askingShown("Normally");
    const release = hold("POST /api/ai/asking");

    await user.click(askingChoice("Often"));
    await waitFor(() => {
      expect(askingWrites()).toHaveLength(1);
    });
    await user.click(askingChoice("Rarely"));
    await user.click(askingChoice("Normally"));
    expect(askingChoice("Normally")).toBeChecked();
    expect(askingWrites()).toHaveLength(1);

    release();
    await waitFor(() => {
      expect(askingStatus()).toHaveTextContent("Saved.");
    });
    expect(askingWrites()).toEqual([
      { bot_id: 1, mode: "collaborative" },
      { bot_id: 1, mode: "balanced" },
    ]);
    expect(askingChoice("Normally")).toBeChecked();
  });

  it("follows another device's change, and only an asking one", async () => {
    const { update } = await showBot();
    await askingShown("Normally");
    const before = askingLoads();

    server.asking.set(1, "autonomous");
    update({ revision: 2n, approvalsRevision: 2n, learningRevision: 2n });
    await act(() => Promise.resolve());
    expect(askingLoads()).toBe(before);
    expect(askingChoice("Normally")).toBeChecked();

    update({ askingRevision: 3n });
    await askingShown("Rarely");
    expect(askingLoads()).toBe(before + 1);
    expect(askingWrites()).toEqual([]);
  });

  it("keeps a mode the engine did not save until a retry", async () => {
    const user = userEvent.setup();
    await showBot();
    await askingShown("Normally");
    server.offline.add("POST /api/ai/asking");

    await user.click(askingChoice("Rarely"));
    expect(
      await within(askingSection()).findByText(
        "Not saved: the engine is unreachable.",
      ),
    ).toBeInTheDocument();
    expect(askingChoice("Rarely")).toBeChecked();
    expect(within(approvalsSection()).queryByRole("alert")).toBeNull();

    server.offline.clear();
    await user.click(
      within(askingSection()).getByRole("button", {
        name: "Retry saving how often it asks back",
      }),
    );
    await waitFor(() => {
      expect(server.asking.get(1)).toBe("autonomous");
    });
    await waitFor(() => {
      expect(within(askingSection()).queryByRole("alert")).toBeNull();
    });
  });

  it("lets another device's mode win over an unsaved failed one", async () => {
    const user = userEvent.setup();
    const { update } = await showBot();
    await askingShown("Normally");
    server.offline.add("POST /api/ai/asking");
    await user.click(askingChoice("Rarely"));
    await within(askingSection()).findByText(
      "Not saved: the engine is unreachable.",
    );

    server.offline.clear();
    server.asking.set(1, "collaborative");
    update({ askingRevision: 4n });
    await askingShown("Often");
    expect(askingStatus()).toHaveTextContent("Changed on another device.");
    expect(within(askingSection()).queryByRole("alert")).toBeNull();
    expect(askingWrites()).toEqual([]);
  });

  it("makes up no mode when loading fails, and loads again on retry", async () => {
    server.offline.add("GET /api/ai/asking");
    server.asking.set(1, "autonomous");
    const user = userEvent.setup();
    await showBot();

    expect(
      await within(askingSection()).findByText(
        "How often it asks back is not available right now.",
      ),
    ).toBeInTheDocument();
    expect(within(askingSection()).queryByRole("radio")).toBeNull();
    // The approvals still work.
    await modeShown("Auto");

    server.offline.clear();
    await user.click(
      within(askingSection()).getByRole("button", {
        name: "Retry loading how often it asks back",
      }),
    );
    await askingShown("Rarely");
    expect(askingWrites()).toEqual([]);
  });

  it("explains a bot the engine has no mode for yet", async () => {
    await showBot("Third", {
      bots: [...BOTS, { id: 3, name: "Third", sessionId: 13n }],
    });

    expect(
      await within(askingSection()).findByText(
        "How often this bot asks back is not available yet.",
      ),
    ).toBeInTheDocument();
    expect(within(askingSection()).queryByRole("radio")).toBeNull();
    expect(askingWrites()).toEqual([]);
  });
});

/** The section of what the bot remembers, on its tab. */
function answersSection() {
  showTab("General");
  return screen.getByRole("region", { name: "Remembered answers" });
}

/** The listed questions, from the newest on. */
function questions(scope: HTMLElement) {
  return within(scope)
    .queryAllByRole("listitem")
    .map((row) => row.textContent);
}

/** `count` answers, the newest first. */
function remembered(count: number): readonly FakeAnswer[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `answer-${String(index + 1)}`,
    question: `Question ${String(index + 1)}?`,
    answer: `Answer ${String(index + 1)}`,
    saved_at_ms: Date.now() - index * 86_400_000,
  }));
}

/** The requests to forget one answer so far. */
function forgotten(): unknown[] {
  return posts("/api/ai/asking/answers/delete");
}

describe("remembered answers", () => {
  it("shows the newest ones in words, and says when there are none", async () => {
    const saved_at_ms = Date.now();
    server.answers.set(1, [
      { id: "a", question: "How many?", answer: 7.5, saved_at_ms },
      { id: "b", question: "Send it?", answer: true, saved_at_ms },
      {
        id: "c",
        question: "Which ones?",
        answer: ["Short", "Quiet"],
        saved_at_ms: Date.UTC(2001, 4, 3),
      },
    ]);
    const view = await showBot();
    await waitFor(() => {
      expect(questions(answersSection())).toEqual([
        expect.stringMatching(/^How many\?7\.5/u),
        expect.stringMatching(/^Send it\?Yes/u),
        // An old one says its year.
        expect.stringMatching(/^Which ones\?Short, Quiet.*2001/u),
      ]);
    });
    // All of them show, so nothing opens more.
    expect(
      within(answersSection()).queryByRole("button", { name: /^Show all/u }),
    ).toBeNull();

    await chooseBot(view, "Second");
    expect(
      await within(answersSection()).findByText("No remembered answers yet."),
    ).toBeVisible();
    expect(
      within(answersSection()).queryByRole("button", { name: "Forget all" }),
    ).toBeNull();
  });

  it("forgets one on the second press, and moves on to the next", async () => {
    server.answers.set(1, remembered(3));
    const user = userEvent.setup();
    await showBot();
    const forget = await screen.findByRole("button", {
      name: "Forget the answer to Question 2?",
    });
    await user.click(forget);
    expect(forget).toHaveAccessibleName(
      "Confirm: Forget the answer to Question 2?",
    );
    expect(forgotten()).toEqual([]);
    // Another press elsewhere takes it back.
    await user.click(
      screen.getByRole("button", { name: "Forget the answer to Question 1?" }),
    );
    expect(forget).toHaveAccessibleName("Forget the answer to Question 2?");
    await pressTwice(user, forget);
    await waitFor(() => {
      expect(questions(answersSection())).toHaveLength(2);
    });
    expect(forgotten()).toEqual([{ bot_id: 1, id: "answer-2" }]);
    expect(
      within(answersSection()).getByText("Forgotten."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Forget the answer to Question 3?" }),
    ).toHaveFocus();
  });

  it("keeps one that the engine could not forget, and says so", async () => {
    server.answers.set(1, remembered(1));
    const user = userEvent.setup();
    await showBot();
    const forget = await screen.findByRole("button", {
      name: "Forget the answer to Question 1?",
    });
    server.offline.add("POST /api/ai/asking/answers/delete");
    await pressTwice(user, forget);
    expect(
      await within(answersSection()).findByRole("alert"),
    ).toHaveTextContent("Not forgotten: the engine is unreachable.");
    expect(questions(answersSection())).toHaveLength(1);

    server.offline.clear();
    await pressTwice(user, forget);
    expect(
      await within(answersSection()).findByText("No remembered answers yet."),
    ).toBeVisible();
    expect(within(answersSection()).queryByRole("alert")).toBeNull();
  });

  it("opens all of them, which takes several reads, and returns to the button", async () => {
    server.answers.set(1, remembered(40));
    const user = userEvent.setup();
    await showBot();
    const all = await screen.findByRole("button", { name: /^Show all/u });
    expect(all).toHaveTextContent("40");
    expect(questions(answersSection())).toHaveLength(3);

    await user.click(all);
    const list = await screen.findByRole("dialog", {
      name: "Remembered answers",
    });
    await waitFor(() => {
      expect(questions(list)).toHaveLength(40);
    });
    expect(questions(list)[39]).toMatch(/^Question 40\?/u);
    await user.keyboard("{Escape}");
    await waitFor(() => {
      expect(all).toHaveFocus();
    });
  });

  it("forgets all of them only once confirmed, keeping how often it asks", async () => {
    server.asking.set(1, "autonomous");
    server.answers.set(1, remembered(5));
    const user = userEvent.setup();
    await showBot();
    await askingShown("Rarely");
    const forget = await screen.findByRole("button", { name: "Forget all" });
    await user.click(forget);
    expect(askingWrites()).toEqual([]);
    await user.click(
      screen.getByRole("heading", { name: "Remembered answers" }),
    );
    await pressTwice(user, forget);
    expect(
      await within(answersSection()).findByText("No remembered answers yet."),
    ).toBeVisible();
    expect(askingWrites()).toEqual([{ bot_id: 1, forget: true }]);
    expect(askingChoice("Rarely")).toBeChecked();
  });

  it("says when they cannot be read, and reads them again", async () => {
    server.answers.set(1, remembered(2));
    server.offline.add("POST /api/ai/asking/answers");
    const user = userEvent.setup();
    await showBot();
    expect(
      await within(answersSection()).findByRole("alert"),
    ).toHaveTextContent("Could not load the remembered answers.");
    server.offline.clear();
    await user.click(
      within(answersSection()).getByRole("button", { name: "Try again" }),
    );
    await waitFor(() => {
      expect(questions(answersSection())).toHaveLength(2);
    });
  });
});

/** The Automatic learning section, on its tab. */
function learningSection() {
  showTab("General");
  return screen.getByRole("region", { name: "Automatic learning" });
}

type LearningSwitch =
  "Learn memories" | "Dream" | "Learn skills" | "Turn on new skills";

function dreamHour() {
  return within(learningSection()).getByRole("combobox", {
    name: "Dream hour",
  });
}

function dreamZone() {
  return within(learningSection()).getByRole("combobox", {
    name: "Dream time zone",
  });
}

function learningSwitch(name: LearningSwitch) {
  return within(learningSection()).getByRole("switch", { name });
}

/** The field for the tool steps, there only while skills are learned. */
function stepsField() {
  return within(learningSection()).getByRole<HTMLInputElement>("textbox", {
    name: "Tool steps before a skill review",
  });
}

/** Waits until the section shows loaded values. */
async function learningShown() {
  await within(learningSection()).findByRole("switch", {
    name: "Learn memories",
  });
}

/** What the section shows for a bot that learns skills. */
function shownLearning(): FakeLearning {
  return {
    memory: learningSwitch("Learn memories").matches('[aria-checked="true"]'),
    dream: learningSwitch("Dream").matches('[aria-checked="true"]'),
    dream_hour: Number.parseInt(dreamHour().textContent, 10),
    dream_zone: dreamZone().textContent,
    skills: learningSwitch("Learn skills").matches('[aria-checked="true"]'),
    skill_steps: Number(stepsField().value),
    auto_enable: learningSwitch("Turn on new skills").matches(
      '[aria-checked="true"]',
    ),
  };
}

/** Nothing shows of what only matters while skills are learned. */
function expectSkillsHidden() {
  expect(learningSwitch("Learn skills")).not.toBeChecked();
  expect(within(learningSection()).queryByRole("textbox")).toBeNull();
  expect(
    within(learningSection()).queryByRole("switch", {
      name: "Turn on new skills",
    }),
  ).toBeNull();
}

/** What the bots learn, as written so far. */
function learningWrites(): unknown[] {
  return posts("/api/ai/learning");
}

/** Replaces the text of the steps field; `typed` may end in a key. */
async function typeSteps(user: UserEvent, typed: string) {
  await user.clear(stepsField());
  await user.type(stepsField(), typed);
}

describe("automatic learning", () => {
  it("keeps the saved IANA zone until explicitly using this device’s zone, without shifting the hour", async () => {
    const local = Intl.DateTimeFormat().resolvedOptions().timeZone;
    const original = local === "Asia/Seoul" ? "America/Denver" : "Asia/Seoul";
    server.learning.set(1, learning({ dream_zone: original, dream_hour: 23 }));
    const user = userEvent.setup();
    const view = await showBot();
    await learningShown();
    expect(dreamZone()).toHaveTextContent(original);
    expect(learningWrites()).toEqual([]);
    await user.click(
      within(learningSection()).getByRole("button", {
        name: "Use my local time",
      }),
    );
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(
        learning({ dream_zone: local, dream_hour: 23 }),
      );
    });
    await chooseBot(view, "Second");
    expect(dreamZone()).toHaveTextContent("UTC");
    await chooseBot(view, "Helper");
    expect(dreamZone()).toHaveTextContent(local);
    expect(dreamHour()).toHaveTextContent("23:00");
  });

  it("keeps the UTC hour through both switches, without loading ideas while paused", async () => {
    server.learning.set(1, learning({ memory: false, dream_hour: 0 }));
    const user = userEvent.setup();
    await showBot();
    await learningShown();
    expect(learningSwitch("Dream")).toBeDisabled();
    expect(dreamHour()).toBeDisabled();
    expect(dreamZone()).toBeDisabled();
    expect(dreamHour()).toHaveTextContent("00:00");
    expect(server.calls.some(({ path }) => path === "/api/ai/dreams")).toBe(
      false,
    );

    await user.click(learningSwitch("Learn memories"));
    await within(learningSection()).findByText(
      "No ideas in the last 24 hours.",
    );
    await pickOption(user, dreamHour(), "23:00");
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(learning({ dream_hour: 23 }));
    });
    await user.click(learningSwitch("Dream"));
    expect(dreamHour()).toBeDisabled();
    expect(within(learningSection()).queryByText("Ideas")).toBeNull();
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(
        learning({ dream: false, dream_hour: 23 }),
      );
    });
    await user.click(learningSwitch("Dream"));
    expect(dreamHour()).toBeEnabled();
    expect(dreamHour()).toHaveTextContent("23:00");
    await within(learningSection()).findByText(
      "No ideas in the last 24 hours.",
    );
  });

  it("shows only this bot's ideas as text, expires them and refreshes on return", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const expires = Date.now() + 60_000;
    const idea = "Compare <a> and <b>.";
    server.dreams = [
      { bot_id: 1, ideas: [idea], expires_at_ms: expires },
      { bot_id: 2, ideas: ["Already gone."], expires_at_ms: expires - 60_000 },
    ];
    const view = await showBot();
    const section = within(learningSection());
    expect(await section.findByText(idea)).toBeVisible();
    expect(section.queryByText("Already gone.")).toBeNull();
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(section.queryByText(idea)).toBeNull();

    await chooseBot(view, "Second");
    await within(learningSection()).findByText(
      "No ideas in the last 24 hours.",
    );
    server.dreams = [
      { bot_id: 1, ideas: ["New idea."], expires_at_ms: Date.now() + 60_000 },
    ];
    await chooseBot(view, "Helper");
    expect(
      await within(learningSection()).findByText("New idea."),
    ).toBeVisible();
    expect(learningWrites()).toEqual([]);
  });

  it("uses the refreshed batch for dismissal after Later, without changing the policy", async () => {
    const expires = Date.now() + 8_000_000;
    server.dreams = [
      { bot_id: 1, ideas: ["First", "Second"], expires_at_ms: expires },
    ];
    const user = userEvent.setup();
    await showBot();
    const section = within(learningSection());
    const first = await section.findByText("First");
    const [later] = section.getAllByRole("button", { name: "Later (1 hour)" });
    if (!later) throw new Error("Missing Later action");
    await user.click(later);
    await waitFor(() => {
      expect(first).not.toBeInTheDocument();
    });
    await section.findByText("Second");
    await user.click(
      section.getByRole("button", { name: "Don’t suggest again" }),
    );
    await section.findByText("No ideas in the last 24 hours.");
    expect(posts("/api/ai/dreams")).toEqual([
      { bot_id: 1, idea: "First", expires_at_ms: expires, op: "later" },
      { bot_id: 1, idea: "Second", expires_at_ms: expires - 1, op: "dismiss" },
    ]);
    expect(learningWrites()).toEqual([]);
  });

  it("keeps an invalid automation editable, then submits the explicit prompt only on confirmation", async () => {
    const expires = Date.now() + 60_000;
    const idea = "Send an update.";
    server.dreams = [{ bot_id: 1, ideas: [idea], expires_at_ms: expires }];
    const user = userEvent.setup();
    await showBot();
    const section = within(learningSection());
    await user.click(
      await section.findByRole("button", { name: "Create automation" }),
    );
    expect(
      section.queryByRole("button", { name: "Later (1 hour)" }),
    ).toBeNull();
    const confirm = section.getByRole("button", { name: "Confirm automation" });
    expect(confirm).toBeDisabled();
    const prompt = section.getByRole("textbox", { name: "Prompt" });
    const cron = section.getByRole("textbox", { name: "Cron expression" });
    await user.type(prompt, "Summarize progress.");
    await user.clear(cron);
    await user.type(cron, "invalid");
    expect(posts("/api/ai/dreams")).toEqual([]);
    await user.click(confirm);
    expect(await section.findByRole("alert")).toHaveTextContent("cron");
    expect(prompt).toHaveValue("Summarize progress.");
    await user.clear(cron);
    await user.type(cron, "0 11 * * 1");
    expect(
      section.getByRole("combobox", { name: "Runs in" }),
    ).toHaveTextContent("Existing chat");
    await user.click(confirm);
    await section.findByText(
      "Automation created for this bot’s primary direct chat.",
    );
    expect(posts("/api/ai/dreams").at(-1)).toEqual({
      bot_id: 1,
      idea,
      expires_at_ms: expires,
      op: "schedule",
      text: "Summarize progress.",
      cron: "0 11 * * 1",
      zone: "UTC",
      new_chat: false,
    });
  });

  it("keeps skill edits local until confirmed and prevents a second submission while saving", async () => {
    const expires = Date.now() + 60_000;
    const idea = "Outline the plan.";
    server.dreams = [{ bot_id: 1, ideas: [idea], expires_at_ms: expires }];
    const user = userEvent.setup();
    await showBot();
    const section = within(learningSection());
    await user.click(
      await section.findByRole("button", { name: "Save skill draft" }),
    );
    const save = section.getByRole("button", { name: "Save disabled draft" });
    expect(save).toBeDisabled();
    await user.type(
      section.getByRole("textbox", { name: "Skill title" }),
      "Plan",
    );
    const summary = section.getByRole("textbox", { name: "Summary" });
    fireEvent.change(summary, { target: { value: "계획".repeat(90) } });
    const content = section.getByRole("textbox", { name: "Instructions" });
    await user.clear(content);
    await user.type(content, "List stops.");
    await user.click(save);
    expect(section.getByRole("alert")).toHaveTextContent("512 bytes");
    await user.clear(summary);
    await user.type(summary, "Itinerary");
    expect(posts("/api/ai/dreams")).toEqual([]);
    const release = hold("POST /api/ai/dreams");
    try {
      await user.click(save);
      expect(save).toBeDisabled();
      expect(posts("/api/ai/dreams")).toEqual([
        {
          bot_id: 1,
          idea,
          expires_at_ms: expires,
          op: "skill",
          title: "Plan",
          summary: "Itinerary",
          content: "List stops.",
        },
      ]);
    } finally {
      release();
    }
    await section.findByText("Skill draft saved and disabled.");
    expect(learningWrites()).toEqual([]);
  });

  it("drops a draft on bot change, then reloads a stale idea instead of resubmitting it", async () => {
    const expires = Date.now() + 60_000;
    const idea = "Plan a trip.";
    server.dreams = [{ bot_id: 1, ideas: [idea], expires_at_ms: expires }];
    const user = userEvent.setup();
    const view = await showBot();
    await user.click(
      await within(learningSection()).findByRole("button", {
        name: "Save skill draft",
      }),
    );
    await user.type(
      within(learningSection()).getByRole("textbox", { name: "Skill title" }),
      "Planning",
    );
    await chooseBot(view, "Second");
    await within(learningSection()).findByText(
      "No ideas in the last 24 hours.",
    );
    expect(within(learningSection()).queryByText(idea)).toBeNull();
    expect(posts("/api/ai/dreams")).toEqual([]);
    await chooseBot(view, "Helper");
    const section = within(learningSection());
    await section.findByText(idea);
    server.dreams = [
      { bot_id: 1, ideas: ["Updated."], expires_at_ms: expires + 1 },
    ];
    await user.click(
      section.getByRole("button", { name: "Don’t suggest again" }),
    );
    await section.findByText("Updated.");
    expect(section.queryByText(idea)).toBeNull();
    expect(posts("/api/ai/dreams")).toHaveLength(1);
  });

  it("retries ideas separately without blocking or resaving learning settings", async () => {
    server.offline.add("GET /api/ai/dreams");
    const user = userEvent.setup();
    await showBot();
    const section = within(learningSection());
    await section.findByText("Could not load ideas.");
    expect(learningSwitch("Dream")).toBeEnabled();
    server.offline.clear();
    await user.click(section.getByRole("button", { name: "Try again" }));
    await section.findByText("No ideas in the last 24 hours.");
    expect(learningWrites()).toEqual([]);
  });

  it("saves each choice for one bot only, and keeps what turning skills off hides", async () => {
    const user = userEvent.setup();
    const view = await showBot();
    await learningShown();
    expect(shownLearning()).toEqual(learning());

    await user.click(learningSwitch("Learn memories"));
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(learning({ memory: false }));
    });
    await typeSteps(user, "25{Enter}");
    await user.click(learningSwitch("Turn on new skills"));
    await user.click(learningSwitch("Learn skills"));
    expectSkillsHidden();
    const off = learning({
      memory: false,
      skills: false,
      skill_steps: 25,
      auto_enable: false,
    });
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(off);
    });

    // The other bot still learns everything.
    await chooseBot(view, "Second");
    expect(shownLearning()).toEqual(learning());
    expect(server.learning.has(2)).toBe(false);

    // On again, the hidden choices are as they were; memories stay off.
    await chooseBot(view, "Helper");
    expectSkillsHidden();
    await user.click(learningSwitch("Learn skills"));
    expect(shownLearning()).toEqual({ ...off, skills: true });
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual({ ...off, skills: true });
    });
    await waitFor(() => {
      expect(within(learningSection()).getByRole("status")).toHaveTextContent(
        "Saved.",
      );
    });
    expect(policyWrites()).toEqual([]);
    expect(saved()).toEqual([]);
  });

  it.each(["2", "101", "0", "-5", "10.5", "1e1", "ten", " "])(
    "refuses %j as tool steps and saves nothing",
    async (typed) => {
      const user = userEvent.setup();
      await showBot();
      await learningShown();

      await typeSteps(user, `${typed}{Enter}`);
      expect(within(learningSection()).getByRole("alert")).toHaveTextContent(
        "Enter a whole number from 3 to 100.",
      );
      expect(stepsField()).toBeInvalid();
      expect(stepsField()).toHaveValue(typed);

      await user.keyboard("{Escape}");
      expect(stepsField()).toHaveValue("10");
      expect(within(learningSection()).queryByRole("alert")).toBeNull();
      expect(learningWrites()).toEqual([]);
    },
  );

  it("takes the fewest and most tool steps, also when the field is left, and not the same again", async () => {
    const user = userEvent.setup();
    await showBot();
    await learningShown();

    await typeSteps(user, "10{Enter}");
    expect(learningWrites()).toEqual([]);
    await typeSteps(user, "3");
    expect(learningWrites()).toEqual([]);
    await user.tab();
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(learning({ skill_steps: 3 }));
    });
    await typeSteps(user, "100{Enter}");
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(learning({ skill_steps: 100 }));
    });
    expect(learningWrites()).toHaveLength(2);
  });

  it("follows another device's change, and only a learning one", async () => {
    const { update } = await showBot();
    await learningShown();
    const loads = () =>
      server.calls.filter(
        (call) => call.method === "GET" && call.path === "/api/ai/learning",
      ).length;
    const before = loads();

    server.learning.set(1, learning({ memory: false, skill_steps: 40 }));
    update({ revision: 2n, approvalsRevision: 2n });
    await act(() => Promise.resolve());
    expect(loads()).toBe(before);

    update({ learningRevision: 3n });
    await waitFor(() => {
      expect(shownLearning()).toEqual(
        learning({ memory: false, skill_steps: 40 }),
      );
    });
    expect(loads()).toBe(before + 1);
    expect(learningWrites()).toEqual([]);
  });

  it("keeps a choice the engine did not save until a retry", async () => {
    const user = userEvent.setup();
    await showBot();
    await learningShown();
    server.offline.add("POST /api/ai/learning");

    await user.click(learningSwitch("Learn skills"));
    expect(
      await within(learningSection()).findByText(
        "Not saved: the engine is unreachable.",
      ),
    ).toBeInTheDocument();
    expectSkillsHidden();
    expect(server.learning.has(1)).toBe(false);
    // The approvals have nothing to do with it.
    expect(within(approvalsSection()).queryByRole("alert")).toBeNull();

    server.offline.clear();
    await user.click(
      within(learningSection()).getByRole("button", {
        name: "Retry saving automatic learning",
      }),
    );
    await waitFor(() => {
      expect(server.learning.get(1)).toEqual(learning({ skills: false }));
    });
    await waitFor(() => {
      expect(within(learningSection()).queryByRole("alert")).toBeNull();
    });
  });

  it("makes up no choice when loading fails, and loads again on retry", async () => {
    server.offline.add("GET /api/ai/learning");
    server.learning.set(1, learning({ memory: false }));
    const user = userEvent.setup();
    await showBot();

    expect(
      await within(learningSection()).findByText(
        "Automatic learning settings are not available right now.",
      ),
    ).toBeInTheDocument();
    expect(within(learningSection()).queryByRole("switch")).toBeNull();
    // The approvals still work.
    await modeShown("Auto");

    server.offline.clear();
    await user.click(
      within(learningSection()).getByRole("button", {
        name: "Retry loading automatic learning",
      }),
    );
    await learningShown();
    expect(shownLearning()).toEqual(learning({ memory: false }));
    expect(learningWrites()).toEqual([]);
  });
});

/** The Permissions section, on its tab. */
function permissionsSection() {
  showTab("Access");
  return screen.getByRole("region", { name: "Permissions" });
}

/** The switch of the shown bot, once the engine's choice is loaded. */
function manageSwitch() {
  return within(permissionsSection()).findByRole("switch", {
    name: "Manage Croffle",
  });
}

/** The permissions written so far. */
function permissionWrites(): unknown[] {
  return posts("/api/ai/permissions");
}

/** What is said while turning the permission off failed. */
const STILL_ON = "Turning this off was not saved. This bot still has access.";

describe("bot permissions", () => {
  it("starts on with Auto approvals and saves a revocation only for the chosen bot", async () => {
    const user = userEvent.setup();
    const view = await showBot();
    await modeShown("Auto");
    expect(await manageSwitch()).toBeChecked();
    expect(permissionWrites()).toEqual([]);

    await user.click(await manageSwitch());
    await waitFor(() => {
      expect(
        within(permissionsSection()).getByRole("status"),
      ).toHaveTextContent("Saved.");
    });
    expect(await manageSwitch()).not.toBeChecked();
    expect(permissionWrites()).toEqual([
      { bot_id: 1, permissions: { manage: false } },
    ]);
    expect(modeSelect().textContent).toBe("Auto");

    await chooseBot(view, "Second");
    expect(await manageSwitch()).toBeChecked();
    await chooseBot(view, "Helper");
    expect(await manageSwitch()).not.toBeChecked();

    // Opened anew, it shows what the engine kept, and can be enabled again.
    view.unmount();
    await showBot();
    expect(await manageSwitch()).not.toBeChecked();
    await user.click(await manageSwitch());
    await waitFor(() => {
      expect(server.permissions.get(1)).toEqual({ manage: true });
    });
    expect(server.permissions.has(2)).toBe(false);
    expect(policyWrites()).toEqual([]);
    expect(saved()).toEqual([]);
  });

  it("stays as it is when the approvals change to Manual and back to Auto", async () => {
    server.permissions.set(1, { manage: true });
    server.approvals.set(1, policy("auto"));
    const user = userEvent.setup();
    await showBot();
    await modeShown("Auto");
    for (const mode of ["Manual", "Auto"] as const) {
      await pickOption(user, modeSelect(), mode);
      await modeShown(mode);
      expect(await manageSwitch()).toBeChecked();
    }
    await waitFor(() => {
      expect(policyWrites()).toHaveLength(2);
    });
    expect(permissionWrites()).toEqual([]);
  });

  it("keeps showing a permission the engine did not take back, until a retry", async () => {
    server.permissions.set(1, { manage: true });
    const user = userEvent.setup();
    await showBot();
    server.offline.add("POST /api/ai/permissions");

    await user.click(await manageSwitch());
    expect(
      await within(permissionsSection()).findByText(
        "Not saved: the engine is unreachable.",
      ),
    ).toBeInTheDocument();
    expect(await manageSwitch()).toBeChecked();
    expect(within(permissionsSection()).getByText(STILL_ON)).toBeVisible();
    expect(within(approvalsSection()).queryByRole("alert")).toBeNull();

    server.offline.clear();
    await user.click(
      within(permissionsSection()).getByRole("button", {
        name: "Retry saving permissions",
      }),
    );
    await waitFor(() => {
      expect(server.permissions.get(1)).toEqual({ manage: false });
    });
    await waitFor(() => {
      expect(within(permissionsSection()).queryByRole("alert")).toBeNull();
    });
    expect(await manageSwitch()).not.toBeChecked();
    expect(within(permissionsSection()).queryByText(STILL_ON)).toBeNull();
  });

  it("stays off when turning it on was not saved, until it is pressed again", async () => {
    server.permissions.set(1, { manage: false });
    const user = userEvent.setup();
    await showBot();
    server.offline.add("POST /api/ai/permissions");

    await user.click(await manageSwitch());
    expect(
      await within(permissionsSection()).findByText(
        "Not saved: the engine is unreachable.",
      ),
    ).toBeInTheDocument();
    expect(await manageSwitch()).not.toBeChecked();
    expect(within(permissionsSection()).queryByText(STILL_ON)).toBeNull();

    server.offline.clear();
    await user.click(await manageSwitch());
    await waitFor(() => {
      expect(
        within(permissionsSection()).getByRole("status"),
      ).toHaveTextContent("Saved.");
    });
    expect(await manageSwitch()).toBeChecked();
    expect(permissionWrites()).toEqual([
      { bot_id: 1, permissions: { manage: true } },
    ]);
  });

  it("shows no switch while the permissions are unknown, and loads them on retry", async () => {
    server.offline.add("GET /api/ai/permissions");
    server.permissions.set(1, { manage: true });
    const user = userEvent.setup();
    await showBot();
    const retry = await within(permissionsSection()).findByRole("button", {
      name: "Retry loading permissions",
    });
    expect(within(permissionsSection()).queryByRole("switch")).toBeNull();

    server.offline.clear();
    await user.click(retry);
    expect(await manageSwitch()).toBeChecked();
    expect(permissionWrites()).toEqual([]);
  });

  it("follows a permission taken back on another device, and only that change", async () => {
    server.permissions.set(1, { manage: true });
    const { update } = await showBot();
    expect(await manageSwitch()).toBeChecked();
    const loads = () =>
      server.calls.filter(
        (call) => call.method === "GET" && call.path === "/api/ai/permissions",
      ).length;
    const before = loads();

    server.permissions.set(1, { manage: false });
    update({
      revision: 2n,
      approvalsRevision: 2n,
      askingRevision: 2n,
      learningRevision: 2n,
    });
    await act(() => Promise.resolve());
    expect(loads()).toBe(before);

    update({ permissionsRevision: 3n });
    await waitFor(async () => {
      expect(await manageSwitch()).not.toBeChecked();
    });
    expect(loads()).toBe(before + 1);
    expect(permissionWrites()).toEqual([]);
  });
});

function codexDialog() {
  return screen.getByRole("dialog", { name: "Sign in with ChatGPT (Codex)" });
}

function claudeDialog() {
  return screen.getByRole("dialog", { name: "Sign in with Claude" });
}

function accountRow(label: string) {
  return screen.findByRole("group", { name: `Account ${label}` });
}

/** Picks `action` from an account's actions, returning its row. */
async function openAction(
  user: UserEvent,
  label: string,
  action: "Check" | "Sign in" | "Rename" | "Remove",
) {
  const row = await accountRow(label);
  await user.click(
    within(row).getByRole("button", { name: `Actions for ${label}` }),
  );
  await user.click(
    within(row).getByRole("button", { name: `${action} ${label}` }),
  );
  return row;
}

/** The stage the sign-in in `dialog` marks as current, as read aloud. */
function currentStage(dialog: HTMLElement): string | null | undefined {
  const stages = within(dialog).getByRole("list", { name: "Sign-in steps" });
  return within(stages)
    .getAllByRole("listitem")
    .find((item) => item.getAttribute("aria-current") === "step")?.textContent;
}

describe("accounts", () => {
  it("adds a Codex account and signs it in with a device code", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const changed = vi.fn();
    showAi({ page: "ai-accounts", botId: 1, onAccountsChanged: changed });

    const add = await screen.findByRole("button", { name: "Add account" });
    expect(add).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();
    await user.click(add);
    expect(add).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("combobox", { name: "Provider" }).textContent).toBe(
      "Codex",
    );
    await user.type(screen.getByLabelText("Account name"), " Laptop ");
    await user.click(screen.getByRole("button", { name: "Add and sign in" }));

    const link = await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    expect(link).toHaveAttribute("href", CODEX_URL);
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noreferrer noopener");
    expect(within(codexDialog()).getByText(DEVICE_CODE)).toBeInTheDocument();
    expect(posts("/api/ai/accounts")).toEqual([
      { provider: "codex", label: "Laptop" },
    ]);
    expect(posts("/api/ai/login")[0]).toEqual({
      account_id: 20,
      action: "start",
      bot_id: 1,
    });
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();

    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));

    // Done at once: the verify stage still shows first, without the code.
    expect(
      await within(codexDialog()).findByText("Verifying the connection…"),
    ).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    await act(() => vi.advanceTimersByTimeAsync(VERIFY_MS));
    expect(
      within(codexDialog()).getByText("ChatGPT is connected"),
    ).toBeInTheDocument();
    expect(screen.getByText("Laptop is signed in.")).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    expect(within(codexDialog()).queryByRole("link")).not.toBeInTheDocument();
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Done" }),
    );

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const row = await accountRow("Laptop");
    await waitFor(() => {
      expect(
        within(row).getByText(/Signed in · user@example\.test/u),
      ).toBeInTheDocument();
    });
    expect(posts("/api/ai/login")).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "poll" },
      { account_id: 20, action: "poll" },
    ]);
    expect(changed).toHaveBeenCalled();
    expectNoSignInLeak();
  });

  it("signs in a first account with one tap, named as the chat names it", async () => {
    server.accounts = [];
    const user = userEvent.setup();
    showAi({ page: "ai-accounts", botId: 1 });

    expect(await screen.findByText("No accounts yet.")).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Sign in with Claude" }),
    );

    expect(
      await within(claudeDialog()).findByLabelText(
        "Code from the sign-in page",
      ),
    ).toBeInTheDocument();
    expect(posts("/api/ai/accounts")).toEqual([
      { provider: "claude", label: "Claude 1" },
    ]);
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
    ]);
  });

  it("identifies each account's provider and opens actions for the chosen account", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const accounts = within(
      await screen.findByRole("region", { name: "Connected accounts" }),
    );
    const work = accounts.getByRole("group", { name: "Account Work" });
    const spare = accounts.getByRole("group", { name: "Account Spare" });
    const home = accounts.getByRole("group", { name: "Account Home" });
    expect(work).toHaveTextContent("Codex");
    expect(spare).toHaveTextContent("Codex");
    expect(home).toHaveTextContent("Claude Code · Not checked");

    await openAction(user, "Home", "Rename");
    expect(within(home).getByRole("textbox", { name: "New name" })).toHaveValue(
      "Home",
    );
    expect(within(work).queryByRole("textbox")).not.toBeInTheDocument();
    expect(within(spare).queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("sends a Claude page code once from a masked field", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await openAction(user, "Home", "Sign in");
    const field = await within(claudeDialog()).findByLabelText(
      "Code from the sign-in page",
    );
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveAttribute("autocomplete", "off");
    expect(screen.queryByText(DEVICE_CODE)).not.toBeInTheDocument();

    await user.type(field, PAGE_CODE);
    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Submit code" }),
    );

    // Accepted at once, yet the verify stage shows before the success.
    expect(
      await within(claudeDialog()).findByText("Verifying the connection…"),
    ).toBeInTheDocument();
    expect(
      screen.queryByLabelText("Code from the sign-in page"),
    ).not.toBeInTheDocument();
    expect(
      await within(claudeDialog()).findByText(
        "Claude is connected",
        {},
        { timeout: VERIFY_MS + 1000 },
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Home is signed in.")).toBeInTheDocument();
    expect(
      screen.queryByLabelText("Code from the sign-in page"),
    ).not.toBeInTheDocument();
    expect(signInSteps()).toEqual([
      { account_id: 4, action: "start" },
      { account_id: 4, action: "submit", code: PAGE_CODE },
    ]);
    expect(document.body).not.toHaveTextContent(PAGE_CODE);
    expectNoSignInLeak();
  });

  it("cancels a waiting sign-in, retries it, and keeps the account", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await openAction(user, "Work", "Sign in");
    await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );

    expect(
      await within(codexDialog()).findByText("Sign-in cancelled."),
    ).toBeInTheDocument();
    expect(currentStage(codexDialog())).toBe("Sign in, stopped");
    expect(within(codexDialog()).queryByRole("link")).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);

    // The way back is the focused action.
    const again = within(codexDialog()).getByRole("button", {
      name: "Try again",
    });
    expect(again).toHaveFocus();
    await user.click(again);
    await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Close sign-in" }),
    );

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(signInSteps()).toEqual([
      { account_id: 3, action: "start" },
      { account_id: 3, action: "cancel" },
      { account_id: 3, action: "start" },
      { account_id: 3, action: "cancel" },
    ]);
    expect(posts("/api/ai/accounts")).toEqual([]);
    expect(posts("/api/ai/remove")).toEqual([]);
    expect(await accountRow("Work")).toBeInTheDocument();
  });

  it.each([
    ["not plain https", "javascript:alert(1)"],
    ["not the provider's own page", "https://sign-in.example.test/device"],
  ])("refuses a sign-in link that is %s", async (_case, url) => {
    server.url = url;
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await openAction(user, "Work", "Sign in");

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "The engine refused this.",
    );
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);

    // The engine may still run it, so closing stops it.
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Close" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(signInSteps()).toEqual([
      { account_id: 3, action: "start" },
      { account_id: 3, action: "cancel" },
    ]);
  });

  it("explains a missing sign-in tool", async () => {
    server.startError = "unavailable";
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await openAction(user, "Work", "Sign in");

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "The sign-in tool is not available on this engine right now.",
    );
    expect(
      within(codexDialog()).queryByRole("button", { name: "Cancel sign-in" }),
    ).not.toBeInTheDocument();
    expect(
      within(codexDialog()).getByRole("button", { name: "Try again" }),
    ).toBeInTheDocument();
  });

  it("checks an account's status and offers sign-in once it is signed out", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const row = await accountRow("Spare");
    expect(
      within(row).queryByRole("button", { name: "Sign in Spare" }),
    ).not.toBeInTheDocument();
    const actions = within(row).getByRole("button", {
      name: "Actions for Spare",
    });

    // Escape closes the actions and returns to their button.
    await user.click(actions);
    expect(actions).toHaveAttribute("aria-expanded", "true");
    act(() => {
      within(row).getByRole("button", { name: "Check Spare" }).focus();
    });
    await user.keyboard("{Escape}");
    expect(actions).toHaveAttribute("aria-expanded", "false");
    expect(actions).toHaveFocus();
    expect(
      within(row).queryByRole("button", { name: "Check Spare" }),
    ).not.toBeInTheDocument();

    await openAction(user, "Spare", "Check");
    expect(actions).toHaveAttribute("aria-expanded", "false");
    expect(await screen.findByText("Spare is signed out.")).toBeInTheDocument();
    expect(within(row).getByText(/Signed out/u)).toBeInTheDocument();

    // Signed out: one visible sign-in, not repeated among the actions.
    await user.click(actions);
    expect(
      within(row).getAllByRole("button", { name: "Sign in Spare" }),
    ).toHaveLength(1);
    expect(posts("/api/ai/login")).toEqual([
      { account_id: 5, action: "check" },
    ]);
  });

  it("renames an account on Enter with the same rules as a new one", async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    showAi({ page: "ai-accounts", onAccountsChanged: changed });

    const row = await openAction(user, "Spare", "Rename");
    const field = within(row).getByRole("textbox", { name: "New name" });
    expect(field).toHaveFocus();
    expect(field).toHaveValue("Spare");
    await user.clear(field);
    await user.type(field, "a/b{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("Use 1 to 48 letters");
    expect(field).toBeInTheDocument();
    expect(posts("/api/ai/rename")).toEqual([]);

    await user.clear(field);
    await user.type(field, " Travel {Enter}");

    expect(await screen.findByText("Renamed to Travel.")).toBeInTheDocument();
    // Enter commits once; leaving the field does not send it again.
    expect(posts("/api/ai/rename")).toEqual([
      { account_id: 5, label: "Travel" },
    ]);
    expect(await accountRow("Travel")).toBeInTheDocument();
    expect(screen.queryByLabelText("New name")).not.toBeInTheDocument();
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("renames on blur, and leaves an unchanged or cancelled name alone", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    let row = await openAction(user, "Home", "Rename");
    let field = within(row).getByRole("textbox", { name: "New name" });
    await user.clear(field);
    await user.type(field, "Desk");
    await user.tab();
    expect(await screen.findByText("Renamed to Desk.")).toBeInTheDocument();
    expect(posts("/api/ai/rename")).toEqual([{ account_id: 4, label: "Desk" }]);

    row = await openAction(user, "Work", "Rename");
    await user.tab();
    expect(
      within(row).queryByRole("textbox", { name: "New name" }),
    ).not.toBeInTheDocument();

    row = await openAction(user, "Work", "Rename");
    field = within(row).getByRole("textbox", { name: "New name" });
    await user.type(field, " Laptop");
    await user.keyboard("{Escape}");
    expect(
      within(row).queryByRole("textbox", { name: "New name" }),
    ).not.toBeInTheDocument();
    expect(
      within(row).getByRole("button", { name: "Actions for Work" }),
    ).toHaveFocus();
    expect(posts("/api/ai/rename")).toHaveLength(1);
    expect(server.accounts.map((entry) => entry.label)).toEqual([
      "Work",
      "Desk",
      "Spare",
    ]);
  });

  it("keeps a name that did not reach the engine and sends it once on retry", async () => {
    server.offline.add("/api/ai/rename");
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const row = await openAction(user, "Spare", "Rename");
    const field = within(row).getByRole("textbox", { name: "New name" });
    await user.clear(field);
    await user.type(field, "Trip{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine is unavailable right now. Try again.",
    );
    expect(field).toHaveValue("Trip");

    server.offline.clear();
    // Leaving the field for the button must not send the name twice.
    await user.click(screen.getByRole("button", { name: "Try again" }));

    expect(await screen.findByText("Renamed to Trip.")).toBeInTheDocument();
    expect(posts("/api/ai/rename")).toEqual([{ account_id: 5, label: "Trip" }]);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("removes an account only after confirmation", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const row = await openAction(user, "Spare", "Remove");
    expect(within(row).getByText("Remove Spare?")).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: "Keep" })).toHaveFocus();
    await user.click(within(row).getByRole("button", { name: "Keep" }));
    expect(
      within(row).queryByRole("button", { name: "Remove account" }),
    ).not.toBeInTheDocument();

    // Escape keeps it too.
    await openAction(user, "Spare", "Remove");
    await user.keyboard("{Escape}");
    expect(
      within(row).queryByRole("button", { name: "Remove account" }),
    ).not.toBeInTheDocument();
    expect(posts("/api/ai/remove")).toEqual([]);

    server.removeError = "conflict";
    await openAction(user, "Spare", "Remove");
    await user.click(
      within(row).getByRole("button", { name: "Remove account" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This account is in use.",
    );
    expect(row).toBeInTheDocument();

    server.removeError = null;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Spare was removed.")).toBeInTheDocument();
    expect(
      screen.queryByRole("group", { name: "Account Spare" }),
    ).not.toBeInTheDocument();
    expect(posts("/api/ai/remove")).toEqual([
      { account_id: 5 },
      { account_id: 5 },
    ]);
  });

  it("opens an account's actions and name field by address, but never its removal", async () => {
    vi.stubGlobal("matchMedia", () => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }));
    window.history.replaceState(null, "", "/settings/ai-accounts/5/edit");
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const row = await accountRow("Spare");
    const field = within(row).getByRole("textbox", { name: "New name" });
    expect(field).toHaveFocus();
    // Going to the address bar takes the focus from the window only.
    fireEvent.blur(field);
    expect(field).toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/ai-accounts/5/edit");

    await user.keyboard("{Escape}");
    expect(window.location.pathname).toBe("/settings/ai-accounts");
    await openAction(user, "Spare", "Remove");
    expect(window.location.pathname).toBe("/settings/ai-accounts/5");
    act(() => {
      window.history.back();
    });
    await waitFor(() => {
      expect(
        within(row).queryByRole("button", { name: "Remove account" }),
      ).not.toBeInTheDocument();
    });
    act(() => {
      window.history.forward();
    });
    expect(
      await within(row).findByRole("button", { name: "Rename Spare" }),
    ).toBeInTheDocument();
    expect(
      within(row).queryByRole("button", { name: "Remove account" }),
    ).not.toBeInTheDocument();
    expect(posts("/api/ai/rename")).toEqual([]);
    expect(posts("/api/ai/remove")).toEqual([]);
  });

  it("opens the form for a new account by address without signing in", async () => {
    window.history.replaceState(null, "", "/settings/ai-accounts/new");
    showAi({ page: "ai-accounts" });

    expect(await screen.findByLabelText("Account name")).toHaveFocus();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(posts("/api/ai/accounts")).toEqual([]);
    expect(signInSteps()).toEqual([]);
  });

  it("keeps a name typed for a new account while a row opens and closes", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await user.click(
      await screen.findByRole("button", { name: "Add account" }),
    );
    await user.type(screen.getByLabelText("Account name"), "Travel");
    const row = await openAction(user, "Spare", "Rename");
    expect(window.location.pathname).toBe("/settings/ai-accounts/5/edit");
    expect(screen.getByLabelText("Account name")).toHaveValue("Travel");

    await user.keyboard("{Escape}");
    expect(within(row).queryByLabelText("New name")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/ai-accounts/new");
    expect(screen.getByLabelText("Account name")).toHaveValue("Travel");

    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();
    expect(window.location.pathname).toBe("/settings/ai-accounts");
  });

  it("lets go of an address only once a load shows that its account is gone", async () => {
    window.history.replaceState(null, "", "/settings/ai-accounts/99");
    server.offline.add("/api/ai");
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    await screen.findByRole("alert");
    expect(window.location.pathname).toBe("/settings/ai-accounts/99");

    server.offline.clear();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await accountRow("Work");
    await waitFor(() => {
      expect(window.location.pathname).toBe("/settings/ai-accounts");
    });
  });

  it("refuses an invalid account name without a request, and cancels the form", async () => {
    const user = userEvent.setup();
    showAi({ page: "ai-accounts" });

    const add = await screen.findByRole("button", { name: "Add account" });
    await user.click(add);
    await user.type(screen.getByLabelText("Account name"), "a/b");
    await user.click(screen.getByRole("button", { name: "Add and sign in" }));

    expect(screen.getByRole("alert")).toHaveTextContent("Use 1 to 48 letters");
    expect(posts("/api/ai/accounts")).toEqual([]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Account name")).toHaveValue("a/b");

    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();
    expect(add).toHaveAttribute("aria-expanded", "false");

    await user.click(add);
    await user.click(screen.getByLabelText("Account name"));
    await user.keyboard("{Escape}");
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();

    // Escape closes the open provider list first, only then the form.
    await user.click(add);
    const provider = screen.getByRole("combobox", { name: "Provider" });
    expect(await options(user, provider)).toEqual(["Codex", "Claude Code"]);
    expect(provider).toHaveFocus();
    expect(screen.getByLabelText("Account name")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByLabelText("Account name")).not.toBeInTheDocument();
    expect(posts("/api/ai/accounts")).toEqual([]);
  });
});

/** The shared dialog on its own, as the chat opens it. */
function openDialog(
  props: {
    provider?: "codex" | "claude";
    accountId?: number;
    strict?: boolean;
  } = {},
) {
  const onConnected = vi.fn();
  const onClose = vi.fn();
  const onChanged = vi.fn();
  const provider = props.provider ?? "codex";
  const dialog = (
    <LoginDialog
      engineKey={KEY}
      botId={1}
      provider={provider}
      label={provider === "codex" ? "ChatGPT 1" : "Claude 1"}
      accountId={props.accountId}
      onConnected={onConnected}
      onClose={onClose}
      onChanged={onChanged}
    />
  );
  const view = render(
    props.strict === true ? <StrictMode>{dialog}</StrictMode> : dialog,
  );
  return { ...view, onConnected, onClose, onChanged };
}

describe("login dialog", () => {
  describe("in the native app", () => {
    afterEach(() => {
      clearMocks();
    });

    const nativeOpener = () => {
      const native =
        vi.fn<(command: string, args?: unknown) => Promise<unknown>>();
      vi.stubGlobal("isTauri", true);
      mockIPC(native);
      return native;
    };

    it.each([
      ["codex", CODEX_URL],
      ["claude", CLAUDE_URL],
    ] as const)("opens %s once on request", async (provider, url) => {
      const native = nativeOpener();
      const release = hold("open_ai_sign_in");
      const pending = Promise.resolve(server.gates.get("open_ai_sign_in"));
      native.mockReturnValue(pending);
      const user = userEvent.setup();
      openDialog({ provider });
      const button = await screen.findByRole("button", {
        name: "Open sign-in page",
      });
      expect(button).toHaveFocus();
      expect(native).not.toHaveBeenCalled();
      await user.keyboard("{Enter}");
      await user.click(button);
      expect(native.mock.calls).toEqual([["open_ai_sign_in", { url }]]);
      await act(async () => {
        release();
        await pending;
      });
      expect(button).toHaveFocus();
    });

    it("keeps the Claude code and link available after opener failure and allows retry", async () => {
      const native = nativeOpener();
      native.mockRejectedValueOnce(`Command not found: ${CLAUDE_URL}`);
      native.mockResolvedValue(null);
      const user = userEvent.setup();
      const { onClose } = openDialog({ provider: "claude" });
      const button = await screen.findByRole("button", {
        name: "Open sign-in page",
      });
      const code = screen.getByLabelText("Code from the sign-in page");
      await user.type(code, PAGE_CODE);
      await user.click(button);
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "Copy the sign-in link below",
      );
      expect(document.body).not.toHaveTextContent("Command not found");
      expect(screen.getByLabelText("Sign-in link")).toHaveValue(CLAUDE_URL);
      expect(code).toHaveValue(PAGE_CODE);
      await user.click(button);
      expect(native).toHaveBeenCalledTimes(2);
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
      expect(onClose).not.toHaveBeenCalled();
      expectNoSignInLeak();
    });
  });

  it("creates an account once and reports success once", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { onConnected, onClose, onChanged } = openDialog({ strict: true });

    const link = await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    expect(link).toHaveFocus();
    expect(link).toHaveAttribute("referrerpolicy", "no-referrer");
    expect(currentStage(codexDialog())).toBe("Sign in");
    expect(posts("/api/ai/accounts")).toEqual([
      { provider: "codex", label: "ChatGPT 1" },
    ]);
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
    ]);

    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await waitFor(() => {
      expect(onConnected).toHaveBeenCalledTimes(1);
    });
    // Reported at once, while the verify stage stays for a moment.
    expect(within(codexDialog()).getByRole("status")).toHaveTextContent(
      "Verifying the connection…",
    );
    expect(currentStage(codexDialog())).toBe("Verify");
    expect(within(codexDialog()).queryByRole("link")).not.toBeInTheDocument();
    expect(
      within(codexDialog()).queryByRole("button", { name: "Cancel sign-in" }),
    ).not.toBeInTheDocument();
    await act(() => vi.advanceTimersByTimeAsync(VERIFY_MS / 2));
    expect(within(codexDialog()).getByRole("status")).toHaveTextContent(
      "Verifying the connection…",
    );

    await act(() => vi.advanceTimersByTimeAsync(VERIFY_MS));
    expect(within(codexDialog()).getByRole("status")).toHaveTextContent(
      "ChatGPT is connected",
    );
    expect(currentStage(codexDialog())).toBe("Done");
    expect(
      within(codexDialog()).getByRole("button", { name: "Done" }),
    ).toHaveFocus();
    expect(onConnected).toHaveBeenCalledTimes(1);
    expect(onChanged).toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    // No more polls once it is done.
    const polls = posts("/api/ai/login").length;
    await act(() => vi.advanceTimersByTimeAsync(3 * POLL_MS));
    expect(posts("/api/ai/login")).toHaveLength(polls);

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Done" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(onConnected).toHaveBeenCalledTimes(1);
    expect(posts("/api/ai/remove")).toEqual([]);
    expectNoSignInLeak();
  });

  it("removes a new account abandoned after a confirmed cancel, and retries without a second one", async () => {
    const user = userEvent.setup();
    const { onConnected, onClose } = openDialog();

    await within(codexDialog()).findByText(DEVICE_CODE);
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );
    await within(codexDialog()).findByText("Sign-in cancelled.");
    // Cancelled, not yet abandoned: the account stays for a retry.
    expect(posts("/api/ai/remove")).toEqual([]);

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Try again" }),
    );
    await within(codexDialog()).findByText(DEVICE_CODE);
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );
    await user.click(
      await within(codexDialog()).findByRole("button", { name: "Close" }),
    );

    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(posts("/api/ai/accounts")).toHaveLength(1);
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "cancel" },
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "cancel" },
    ]);
    expect(posts("/api/ai/remove")).toEqual([{ account_id: 20 }]);
    expect(server.accounts.map((entry) => entry.id)).toEqual([3, 4, 5]);
    expect(onConnected).not.toHaveBeenCalled();
  });

  it("waits for a slow start before cancelling a dismissed sign-in", async () => {
    const release = hold("start");
    const user = userEvent.setup();
    const { onClose } = openDialog();

    await waitFor(() => {
      expect(signInSteps()).toHaveLength(1);
    });
    await user.keyboard("{Escape}");
    expect(
      await within(codexDialog()).findByText("Stopping sign-in…"),
    ).toBeInTheDocument();
    // Still the dialog: a cancel sent now would miss the starting sign-in.
    await act(() => Promise.resolve());
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
    ]);
    expect(onClose).not.toHaveBeenCalled();

    release();
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "cancel" },
    ]);
    expect(posts("/api/ai/remove")).toEqual([{ account_id: 20 }]);
    // The late start never showed its link.
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("shows success when the sign-in finished before the cancel", async () => {
    server.cancelDone = true;
    const user = userEvent.setup();
    const { onConnected, onClose } = openDialog({ provider: "claude" });

    await within(claudeDialog()).findByLabelText("Code from the sign-in page");
    await user.keyboard("{Escape}");

    expect(
      await within(claudeDialog()).findByText(
        "Claude is connected",
        {},
        { timeout: VERIFY_MS + 1000 },
      ),
    ).toBeInTheDocument();
    expect(onConnected).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    expect(posts("/api/ai/remove")).toEqual([]);

    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Done" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("ignores a poll answer that crossed a cancel", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    openDialog({ accountId: 3 });

    await within(codexDialog()).findByText(DEVICE_CODE);
    const release = hold("poll");
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    expect(posts("/api/ai/login")).toHaveLength(2);
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );
    await within(codexDialog()).findByText("Sign-in cancelled.");

    release();
    await act(() => vi.advanceTimersByTimeAsync(3 * POLL_MS));
    expect(within(codexDialog()).getByRole("status")).toHaveTextContent(
      "Sign-in cancelled.",
    );
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    expect(posts("/api/ai/login")).toEqual([
      { account_id: 3, action: "start", bot_id: 1 },
      { account_id: 3, action: "poll" },
      { account_id: 3, action: "cancel" },
    ]);
  });

  it("confirms a sign-in that ended on the engine before closing", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { onClose } = openDialog({ accountId: 3 });

    await within(codexDialog()).findByText(DEVICE_CODE);
    server.login = null;
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "This sign-in has ended. Start it again.",
    );
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Close" }),
    );
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    // It might have finished unseen, so the account's status decides.
    expect(signInSteps()).toEqual([
      { account_id: 3, action: "start", bot_id: 1 },
      { account_id: 3, action: "cancel" },
      { account_id: 3, action: "check" },
    ]);
  });

  it("shows a sign-in that finished unseen instead of removing the account", async () => {
    const user = userEvent.setup();
    const { onConnected, onClose } = openDialog();

    await within(codexDialog()).findByText(DEVICE_CODE);
    // Finished while the page slept; the engine forgot the flow.
    server.login = null;
    const created = server.accounts.find((entry) => entry.id === 20);
    if (created !== undefined) created.status = "signed_in";
    await user.keyboard("{Escape}");

    expect(
      await within(codexDialog()).findByText(
        "ChatGPT is connected",
        {},
        { timeout: VERIFY_MS + 1000 },
      ),
    ).toBeInTheDocument();
    expect(onConnected).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "cancel" },
      { account_id: 20, action: "check" },
    ]);
    expect(posts("/api/ai/remove")).toEqual([]);
  });

  it("keeps a new account and says so when closing cannot confirm the end", async () => {
    const user = userEvent.setup();
    const { onClose } = openDialog();

    await within(codexDialog()).findByText(DEVICE_CODE);
    server.offline.add("cancel");
    await user.keyboard("{Escape}");

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "The new account was kept in Settings.",
    );
    expect(onClose).not.toHaveBeenCalled();

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Close" }),
    );
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(posts("/api/ai/remove")).toEqual([]);
    expect(server.accounts.map((entry) => entry.id)).toContain(20);
  });

  it("explains an explicit cancel it cannot confirm", async () => {
    const user = userEvent.setup();
    openDialog({ accountId: 3 });

    await within(codexDialog()).findByText(DEVICE_CODE);
    server.offline.add("cancel");
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "The engine is unavailable right now.",
    );
    expect(
      within(codexDialog()).queryByText("Sign-in cancelled."),
    ).not.toBeInTheDocument();
  });

  it("says so when the new account cannot be deleted on close", async () => {
    server.removeError = "conflict";
    const user = userEvent.setup();
    const { onClose } = openDialog();

    await within(codexDialog()).findByText(DEVICE_CODE);
    await user.keyboard("{Escape}");

    expect(await within(codexDialog()).findByRole("alert")).toHaveTextContent(
      "Could not delete the new account.",
    );
    expect(onClose).not.toHaveBeenCalled();

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Close" }),
    );
    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1);
    });
    expect(posts("/api/ai/remove")).toEqual([
      { account_id: 20 },
      { account_id: 20 },
    ]);
  });

  it("checks a Claude page code locally and explains a refused one", async () => {
    const user = userEvent.setup();
    openDialog({ provider: "claude", accountId: 4 });

    const field = await within(claudeDialog()).findByLabelText(
      "Code from the sign-in page",
    );
    await user.type(field, "two words");
    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Submit code" }),
    );
    expect(within(claudeDialog()).getByRole("alert")).toHaveTextContent(
      "The code was refused. Copy it again from the sign-in page.",
    );
    expect(field).toHaveValue("");

    await user.type(field, "wrong-code");
    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Submit code" }),
    );
    expect(await within(claudeDialog()).findByRole("alert")).toHaveTextContent(
      "Sign-in failed. Try again.",
    );
    expect(signInSteps()).toEqual([
      { account_id: 4, action: "start", bot_id: 1 },
      { account_id: 4, action: "submit", code: "wrong-code" },
    ]);

    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Try again" }),
    );
    expect(
      await within(claudeDialog()).findByLabelText(
        "Code from the sign-in page",
      ),
    ).toHaveValue("");
    expect(signInSteps()).toHaveLength(3);
  });

  it("keeps verifying a Claude code the engine took until the sign-in ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const engine = vi.mocked(fetch).getMockImplementation();
    if (engine === undefined) throw new Error("no fake engine");
    let confirmed = false;
    // The CLI took the code but has not finished: the engine still waits.
    vi.mocked(fetch).mockImplementation(async (path, init) => {
      const body =
        typeof init?.body === "string"
          ? (JSON.parse(init.body) as Record<string, unknown>)
          : {};
      const home = server.accounts.find((entry) => entry.id === 4);
      const action = body["action"];
      if (
        home !== undefined &&
        (action === "submit" || (action === "poll" && confirmed))
      ) {
        server.calls.push({ method: "POST", path: "/api/ai/login", body });
        return json(200, action === "submit" ? waiting(home) : signedIn(home));
      }
      return engine(path, init);
    });
    const { onConnected } = openDialog({ provider: "claude", accountId: 4 });

    await user.type(
      await within(claudeDialog()).findByLabelText(
        "Code from the sign-in page",
      ),
      PAGE_CODE,
    );
    await user.click(
      within(claudeDialog()).getByRole("button", { name: "Submit code" }),
    );
    expect(
      await within(claudeDialog()).findByText("Verifying the connection…"),
    ).toBeInTheDocument();

    await act(() => vi.advanceTimersByTimeAsync(2 * POLL_MS));
    expect(within(claudeDialog()).getByRole("status")).toHaveTextContent(
      "Verifying the connection…",
    );
    expect(currentStage(claudeDialog())).toBe("Verify");
    expect(
      within(claudeDialog()).queryByLabelText("Code from the sign-in page"),
    ).not.toBeInTheDocument();
    expect(within(claudeDialog()).queryByRole("link")).not.toBeInTheDocument();
    // Not confirmed yet, so it can still be cancelled.
    expect(
      within(claudeDialog()).getByRole("button", { name: "Cancel sign-in" }),
    ).toBeInTheDocument();
    expect(onConnected).not.toHaveBeenCalled();

    confirmed = true;
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    expect(
      await within(claudeDialog()).findByText("Claude is connected"),
    ).toBeInTheDocument();
    expect(onConnected).toHaveBeenCalledTimes(1);
    expect(signInSteps()).toEqual([
      { account_id: 4, action: "start", bot_id: 1 },
      { account_id: 4, action: "submit", code: PAGE_CODE },
    ]);
    expect(
      posts("/api/ai/login").filter(
        (entry) => (entry as Record<string, unknown>)["action"] === "poll",
      ).length,
    ).toBeGreaterThanOrEqual(3);
    expect(document.body).not.toHaveTextContent(PAGE_CODE);
    expectNoSignInLeak();
  });

  it("copies the link and code where the browser offers the clipboard", async () => {
    const user = userEvent.setup();
    openDialog({ accountId: 3 });

    await within(codexDialog()).findByText(DEVICE_CODE);
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Copy link" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(CODEX_URL);
    expect(
      await within(codexDialog()).findByText("Copied."),
    ).toBeInTheDocument();

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Copy code" }),
    );
    await expect(navigator.clipboard.readText()).resolves.toBe(DEVICE_CODE);
  });

  it("selects the text when the browser refuses to copy", async () => {
    const user = userEvent.setup();
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
      new Error("refused"),
    );
    openDialog({ accountId: 3 });

    await within(codexDialog()).findByText(DEVICE_CODE);
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Copy code" }),
    );
    // Over the page, so that nothing in the dialog moves.
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /The browser refused to copy/u,
    );
    expect(codexDialog()).not.toHaveTextContent(/refused to copy/u);
    expect(window.getSelection()?.toString()).toBe(DEVICE_CODE);
  });

  it("offers select-all text without a clipboard, as on plain HTTP", async () => {
    setSecure(false);
    const user = userEvent.setup();
    openDialog({ accountId: 3 });

    const code = await within(codexDialog()).findByText(DEVICE_CODE);
    expect(
      within(codexDialog()).queryByRole("button", { name: /^Copy/u }),
    ).not.toBeInTheDocument();
    const link = within(codexDialog()).getByLabelText("Sign-in link");
    expect(link).toHaveValue(CODEX_URL);
    expect(link).toHaveAttribute("readonly");

    await user.click(link);
    const field = link as HTMLInputElement;
    expect([field.selectionStart, field.selectionEnd]).toEqual([
      0,
      CODEX_URL.length,
    ]);
    await user.click(code);
    expect(window.getSelection()?.toString()).toBe(DEVICE_CODE);
  });

  it("stops the sign-in and removes the new account when the app closes it", async () => {
    const { unmount, onClose } = openDialog();

    await within(codexDialog()).findByText(DEVICE_CODE);
    unmount();

    await waitFor(() => {
      expect(posts("/api/ai/remove")).toEqual([{ account_id: 20 }]);
    });
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
      { account_id: 20, action: "cancel" },
    ]);
    expect(onClose).not.toHaveBeenCalled();
  });
});

describe("helper model", () => {
  /** Shows the page once its choice loaded; Work and Home are signed in. */
  async function showHelper() {
    for (const entry of server.accounts) {
      entry.status = entry.label === "Spare" ? "signed_out" : "signed_in";
    }
    const view = showAi({ page: "helper-model" });
    const page = await screen.findByRole("region", { name: "Helper model" });
    await within(page).findByRole("combobox", { name: "Account" });
    return { ...view, page };
  }

  function select(page: HTMLElement, name: "Account" | "Model") {
    return within(page).getByRole("combobox", { name });
  }

  it("starts on Automatic and saves a signed-in account, then one of its models", async () => {
    const user = userEvent.setup();
    const { page } = await showHelper();

    expect(select(page, "Account").textContent).toBe("Automatic");
    expect(await options(user, select(page, "Account"))).toEqual([
      "Automatic",
      "Work (Codex)",
      "Home (Claude Code)",
    ]);
    expect(
      within(page).queryByRole("combobox", { name: "Model" }),
    ).not.toBeInTheDocument();

    await pickOption(user, select(page, "Account"), "Home (Claude Code)");
    expect(await within(page).findByText("Saved.")).toBeInTheDocument();
    await offers(user, select(page, "Model"), [
      "Default model",
      "Fake Dawn",
      "Fake Dusk",
    ]);
    await pickOption(user, select(page, "Model"), "Fake Dusk");
    await waitFor(() => {
      expect(server.helper).toEqual({
        account_id: 4,
        model: "fake-claude-dusk",
      });
    });

    // Another account starts on its own default, not on that model.
    await pickOption(user, select(page, "Account"), "Work (Codex)");
    expect(select(page, "Model").textContent).toBe("Default model");
    await waitFor(() => {
      expect(posts("/api/ai/helper")).toEqual([
        { account_id: 4, model: "" },
        { account_id: 4, model: "fake-claude-dusk" },
        { account_id: 3, model: "" },
      ]);
    });
  });

  it("keeps a choice made during a write and sends only the newest", async () => {
    const release = hold("POST /api/ai/helper");
    const user = userEvent.setup();
    const { page } = await showHelper();

    await pickOption(user, select(page, "Account"), "Work (Codex)");
    await pickOption(user, select(page, "Account"), "Automatic");
    await pickOption(user, select(page, "Account"), "Home (Claude Code)");
    expect(select(page, "Account").textContent).toBe("Home (Claude Code)");
    expect(within(page).getByText("Saving…")).toBeInTheDocument();
    expect(posts("/api/ai/helper")).toHaveLength(1);

    release();
    await waitFor(() => {
      expect(server.helper).toEqual({ account_id: 4, model: "" });
    });
    expect(posts("/api/ai/helper")).toEqual([
      { account_id: 3, model: "" },
      { account_id: 4, model: "" },
    ]);
  });

  it("keeps a failed choice for a retry until another device changes it", async () => {
    server.offline.add("POST /api/ai/helper");
    const user = userEvent.setup();
    const { page, update } = await showHelper();

    await pickOption(user, select(page, "Account"), "Work (Codex)");
    expect(await within(page).findByRole("alert")).toHaveTextContent(
      "Not saved: the engine is unreachable.",
    );
    expect(select(page, "Account").textContent).toBe("Work (Codex)");

    server.offline.clear();
    await user.click(
      within(page).getByRole("button", {
        name: "Retry saving the helper model",
      }),
    );
    await waitFor(() => {
      expect(server.helper).toEqual({ account_id: 3, model: "" });
    });
    expect(within(page).queryByRole("alert")).not.toBeInTheDocument();

    server.offline.add("POST /api/ai/helper");
    await pickOption(user, select(page, "Account"), "Automatic");
    await within(page).findByRole("alert");
    server.helper = { account_id: 4, model: "" };
    update({ revision: 9n });
    await waitFor(() => {
      expect(select(page, "Account").textContent).toBe("Home (Claude Code)");
    });
    expect(
      within(page).getByText("Changed on another device."),
    ).toBeInTheDocument();
    expect(within(page).queryByRole("alert")).not.toBeInTheDocument();
  });

  it.each([
    ["signed out", 5, "Spare (Codex)", "Spare is not signed in."],
    ["removed", 99, "Removed account", "This account was removed."],
  ])(
    "shows a chosen account that is %s and lets it be replaced",
    async (_case, id, name, problem) => {
      server.helper = { account_id: id, model: "fake-codex-beta" };
      const user = userEvent.setup();
      const { page } = await showHelper();

      expect(select(page, "Account").textContent).toBe(name);
      expect(select(page, "Model").textContent).toBe("fake-codex-beta");
      expect(select(page, "Model")).toBeDisabled();
      expect(within(page).getByRole("alert")).toHaveTextContent(problem);
      expect(await options(user, select(page, "Account"))).toEqual([
        "Automatic",
        WORK,
        HOME,
        `${name} (disabled)`,
      ]);
      expect(posts("/api/ai/helper")).toEqual([]);

      await pickOption(user, select(page, "Account"), "Automatic");
      await waitFor(() => {
        expect(server.helper).toEqual({ account_id: null, model: "" });
      });
      expect(within(page).queryByRole("alert")).not.toBeInTheDocument();
    },
  );

  /** Lets every answer that is not held arrive and render. */
  async function settled() {
    await act(async () => {
      await new Promise((resolve) => {
        setTimeout(resolve, 0);
      });
    });
  }

  it("shows the last choice and its model at once when the page comes back", async () => {
    server.helper = { account_id: 4, model: "fake-claude-dusk" };
    const settings = new AiSettings(KEY);
    signInAll();
    const first = showAi({ page: "helper-model", settings });
    await waitFor(() => {
      expect(select(first.container, "Model").textContent).toBe("Fake Dusk");
    });
    // Another Settings page takes the place of every AI page.
    first.unmount();

    const releases = [
      "GET /api/ai",
      "GET /api/ai/helper",
      "/api/ai/models",
    ].map(hold);
    const { container } = showAi({ page: "helper-model", settings });
    expect(select(container, "Account").textContent).toBe(HOME);
    expect(select(container, "Model").textContent).toBe("Fake Dusk");
    expect(within(container).queryByText(/^Loading/u)).toBeNull();

    // A change made before the refresh answers is not undone by it.
    const user = userEvent.setup();
    await pickOption(user, select(container, "Account"), WORK);
    for (const release of releases) {
      release();
    }
    await settled();
    expect(select(container, "Account").textContent).toBe(WORK);
    expect(posts("/api/ai/helper")).toEqual([{ account_id: 3, model: "" }]);
  });

  it("keeps a failed choice and its retry when the page comes back", async () => {
    const settings = new AiSettings(KEY);
    signInAll();
    const first = showAi({ page: "helper-model", settings });
    await within(first.container).findByRole("combobox", { name: "Account" });
    server.offline.add("POST /api/ai/helper");
    const user = userEvent.setup();
    await pickOption(user, select(first.container, "Account"), WORK);
    await within(first.container).findByRole("alert");
    first.unmount();

    server.offline.clear();
    const { container } = showAi({ page: "helper-model", settings });
    await settled();
    expect(select(container, "Account").textContent).toBe(WORK);
    await user.click(
      within(container).getByRole("button", {
        name: "Retry saving the helper model",
      }),
    );
    await waitFor(() => {
      expect(server.helper).toEqual({ account_id: 3, model: "" });
    });
  });

  it.each(["GET /api/ai", "GET /api/ai/helper"])(
    "changes the account and the choice together when %s answers last",
    async (late) => {
      server.helper = { account_id: 3, model: "" };
      const { page, update } = await showHelper();
      expect(select(page, "Account").textContent).toBe(WORK);

      // Another device removes the chosen account for one it just added.
      server.accounts = [
        ...server.accounts.filter((entry) => entry.id !== 3),
        { ...account(6, "Fresh", "codex"), status: "signed_in" },
      ];
      server.helper = { account_id: 6, model: "" };
      const release = hold(late);
      update({ revision: 2n });
      await settled();
      expect(select(page, "Account").textContent).toBe(WORK);
      expect(within(page).queryByRole("alert")).not.toBeInTheDocument();

      release();
      await waitFor(() => {
        expect(select(page, "Account").textContent).toBe("Fresh (Codex)");
      });
      expect(within(page).queryByRole("alert")).not.toBeInTheDocument();
    },
  );

  it("never shows the models of an account's previous user", async () => {
    server.helper = { account_id: 3, model: "fake-codex-beta" };
    for (const entry of server.accounts) {
      entry.account_label = "first@example.test";
    }
    const { page, update } = await showHelper();
    await waitFor(() => {
      expect(select(page, "Model").textContent).toBe("Fake Beta");
    });

    update({ page: "ai-accounts" });
    server.accounts = server.accounts.map((entry) =>
      entry.id === 3
        ? { ...entry, account_label: "other@example.test" }
        : entry,
    );
    update({ revision: 2n });
    await screen.findByText(/other@example\.test/u);
    const release = hold("/api/ai/models");
    update({ page: "helper-model" });
    const again = await screen.findByRole("region", { name: "Helper model" });
    expect(select(again, "Model").textContent).toBe("fake-codex-beta");
    expect(within(again).getByText("Loading models…")).toBeInTheDocument();

    release();
    await waitFor(() => {
      expect(select(again, "Model").textContent).toBe("Fake Beta");
    });
  });

  it("loads again on retry when the choice could not be loaded", async () => {
    server.offline.add("GET /api/ai/helper");
    const user = userEvent.setup();
    showAi({ page: "helper-model" });
    const page = await screen.findByRole("region", { name: "Helper model" });
    expect(await within(page).findByRole("alert")).toHaveTextContent(
      "The helper model is not available right now.",
    );

    server.offline.clear();
    await user.click(
      within(page).getByRole("button", {
        name: "Retry loading the helper model",
      }),
    );
    const account = await within(page).findByRole("combobox", {
      name: "Account",
    });
    expect(account.textContent).toBe("Automatic");
  });
});

describe("api", () => {
  it("stops a turn by session and turn cursor as exact numbers", async () => {
    await cancelTurn(KEY, 9_007_199_254_740_993n, 42n);

    const call = vi.mocked(fetch).mock.calls.at(-1);
    expect(call?.[0]).toBe("/api/ai/cancel");
    expect(call?.[1]?.body).toBe('{"session_id":9007199254740993,"turn":42}');
  });

  it("shows nothing it cannot read, and loads again on retry", async () => {
    server.bots = [
      { bot_id: 1, steps: [{ provider: "openai", account_id: 3, model: "" }] },
    ];
    const user = userEvent.setup();
    showAi();

    // The first bot's page still shows; only its AI is missing.
    await screen.findByRole("region", { name: "Helper" });
    expect(
      await within(orderSection()).findByText(
        "AI settings are not available right now.",
      ),
    ).toBeInTheDocument();
    expect(
      within(orderSection()).queryByRole("button", { name: /^Account/u }),
    ).not.toBeInTheDocument();

    // Approvals do not wait for the AI settings.
    await modeShown("Auto");
    await pickOption(user, modeSelect(), "Manual");
    await waitFor(() => {
      expect(server.approvals.get(1)).toEqual(policy("manual"));
    });

    server.bots = [
      { bot_id: 1, steps: [step("codex", 3, "fake-codex-alpha")] },
    ];
    signInAll();
    await user.click(
      within(orderSection()).getByRole("button", { name: "Retry" }),
    );
    await findAccount(1);
    expect(shown("Account", 1)).toEqual([WORK]);
    await waitFor(() => {
      expect(modelPicker(1).textContent).toBe("Fake Alpha");
    });
  });
});
