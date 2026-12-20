import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot } from "../connection";
import { AiSection } from "./AiSection";
import { cancelTurn } from "./api";
import { POLL_MS } from "./login";
import { LoginDialog } from "./LoginDialog";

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

interface FakeBot {
  bot_id: number;
  provider: string;
  model: string;
  accounts: number[];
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
  /** A cancel finds the sign-in already done. */
  cancelDone: false,
  /** Sign-in link returned by start instead of the official one. */
  url: null as string | null,
  /** Answers to these login actions wait until released. */
  gates: new Map<string, Promise<void>>(),
  /** Sign-in actions whose requests never reach the engine. */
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
      Object.assign(bot, {
        provider: body?.["provider"],
        model: body?.["model"],
        accounts: body?.["accounts"],
      });
      return json(200, { ok: true });
    }
    case "POST /api/ai/remove":
      if (server.removeError !== null) {
        return json(409, { error: server.removeError });
      }
      server.accounts = server.accounts.filter((entry) => entry !== account);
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
 * Holds back the answers to `action` sign-in requests (already handled by
 * the engine) until the returned function runs.
 */
function hold(action: string): () => void {
  let release: () => void = () => undefined;
  server.gates.set(
    action,
    new Promise<void>((resolve) => {
      release = resolve;
    }),
  );
  return () => {
    server.gates.delete(action);
    release();
  };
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
    { bot_id: 1, provider: "echo", model: "", accounts: [] },
    { bot_id: 2, provider: "claude", model: "", accounts: [4] },
  ];
  server.login = null;
  server.startError = null;
  server.removeError = null;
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
      if (typeof action === "string" && server.offline.has(action)) {
        throw new TypeError("Failed to fetch");
      }
      const response = handle(path, init);
      const gate =
        typeof action === "string" ? server.gates.get(action) : undefined;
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

function bots() {
  return screen.getByRole("group", { name: "Bot" });
}

function provider() {
  return screen.getByRole("group", { name: "Provider" });
}

describe("bot AI choice", () => {
  it("saves a provider, a model, and an ordered fallback list", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    await screen.findByRole("group", { name: "Bot" });
    expect(
      within(bots()).getByRole("button", { name: "Helper" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      within(provider()).getByRole("button", { name: "Echo (test)" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(screen.queryByLabelText("Model (optional)")).not.toBeInTheDocument();

    await user.click(within(provider()).getByRole("button", { name: "Codex" }));
    await user.type(screen.getByLabelText("Model (optional)"), "fake-model.1");
    await user.click(screen.getByRole("checkbox", { name: "Spare (Codex)" }));
    await user.click(
      screen.getByRole("checkbox", { name: "Home (Claude Code)" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "Work (Codex)" }));
    // Work moves from third to first; a Claude account may follow.
    await user.click(screen.getByRole("button", { name: "Move Work up" }));
    await user.click(screen.getByRole("button", { name: "Move Work up" }));
    expect(screen.getByRole("button", { name: "Move Work up" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Save AI choice" }));

    expect(await screen.findByText("Saved.")).toBeInTheDocument();
    expect(posts("/api/ai/settings")).toEqual([
      {
        bot_id: 1,
        provider: "codex",
        model: "fake-model.1",
        accounts: [3, 5, 4],
      },
    ]);
    expect(
      screen.getByRole("checkbox", { name: "1. Work (Codex)" }),
    ).toBeChecked();

    // Back to Echo: no model and no accounts.
    await user.click(
      within(provider()).getByRole("button", { name: "Echo (test)" }),
    );
    await user.click(screen.getByRole("button", { name: "Save AI choice" }));
    await waitFor(() => {
      expect(posts("/api/ai/settings")).toHaveLength(2);
    });
    expect(posts("/api/ai/settings")[1]).toEqual({
      bot_id: 1,
      provider: "echo",
      model: "",
      accounts: [],
    });
  });

  it("refuses an order that starts with another provider's account", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    await screen.findByRole("group", { name: "Bot" });
    await user.click(within(bots()).getByRole("button", { name: "Second" }));
    expect(
      screen.getByRole("checkbox", { name: "1. Home (Claude Code)" }),
    ).toBeChecked();
    await user.click(screen.getByRole("checkbox", { name: "Work (Codex)" }));
    await user.click(screen.getByRole("button", { name: "Move Work up" }));
    await user.click(screen.getByRole("button", { name: "Save AI choice" }));

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Put a Claude Code account first",
    );
    expect(posts("/api/ai/settings")).toEqual([]);

    await user.type(screen.getByLabelText("Model (optional)"), "bad model!");
    await user.click(screen.getByRole("button", { name: "Move Work down" }));
    await user.click(screen.getByRole("button", { name: "Save AI choice" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Use up to 96");
    expect(posts("/api/ai/settings")).toEqual([]);
  });

  it("keeps unsaved changes when another device changes the choice", async () => {
    const user = userEvent.setup();
    const { rerender } = render(
      <AiSection engineKey={KEY} bots={BOTS} revision={0n} />,
    );

    await screen.findByRole("group", { name: "Bot" });
    await user.click(within(provider()).getByRole("button", { name: "Codex" }));
    await user.type(screen.getByLabelText("Model (optional)"), "mine");

    const loads = server.calls.length;
    server.bots[0] = { bot_id: 1, provider: "claude", model: "", accounts: [] };
    rerender(<AiSection engineKey={KEY} bots={BOTS} revision={7n} />);

    expect(
      await screen.findByText(
        "Another device changed this bot's choice. Saving replaces it.",
      ),
    ).toBeInTheDocument();
    expect(server.calls.length).toBeGreaterThan(loads);
    expect(screen.getByLabelText("Model (optional)")).toHaveValue("mine");

    await user.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(
      within(provider()).getByRole("button", { name: "Claude Code" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByLabelText("Model (optional)")).toHaveValue("");
  });
});

function codexDialog() {
  return screen.getByRole("dialog", { name: "Sign in with ChatGPT (Codex)" });
}

function claudeDialog() {
  return screen.getByRole("dialog", { name: "Sign in with Claude" });
}

describe("accounts", () => {
  it("adds a Codex account and signs it in with a device code", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const changed = vi.fn();
    render(
      <AiSection
        engineKey={KEY}
        bots={BOTS}
        revision={0n}
        botId={1}
        onAccountsChanged={changed}
      />,
    );

    await user.type(await screen.findByLabelText("Account name"), " Laptop ");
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
    expect(screen.getByLabelText("Account name")).toHaveValue("");

    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));

    expect(
      await within(codexDialog()).findByText("ChatGPT is connected"),
    ).toBeInTheDocument();
    expect(screen.getByText("Laptop is signed in.")).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    expect(within(codexDialog()).queryByRole("link")).not.toBeInTheDocument();
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Done" }),
    );

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const row = await screen.findByRole("group", { name: "Account Laptop" });
    await waitFor(() => {
      expect(
        within(row).getByText(/Codex · Signed in · user@example\.test/u),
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

  it("sends a Claude page code once from a masked field", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Home" });
    await user.click(within(row).getByRole("button", { name: "Sign in Home" }));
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

    expect(
      await within(claudeDialog()).findByText("Claude is connected"),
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
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));
    await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    await user.click(
      within(codexDialog()).getByRole("button", { name: "Cancel sign-in" }),
    );

    expect(
      await within(codexDialog()).findByText("Sign-in cancelled."),
    ).toBeInTheDocument();
    expect(within(codexDialog()).queryByRole("link")).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);

    await user.click(
      within(codexDialog()).getByRole("button", { name: "Try again" }),
    );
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
    expect(
      await screen.findByRole("group", { name: "Account Work" }),
    ).toBeInTheDocument();
  });

  it.each([
    ["not plain https", "javascript:alert(1)"],
    ["not the provider's own page", "https://sign-in.example.test/device"],
  ])("refuses a sign-in link that is %s", async (_case, url) => {
    server.url = url;
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));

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
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));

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

  it("checks an account's status", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Spare" });
    await user.click(within(row).getByRole("button", { name: "Check Spare" }));

    expect(await screen.findByText("Spare is signed out.")).toBeInTheDocument();
    expect(within(row).getByText(/Codex · Signed out/u)).toBeInTheDocument();
  });

  it("renames an account with the same rules as a new one", async () => {
    const user = userEvent.setup();
    const changed = vi.fn();
    render(
      <AiSection
        engineKey={KEY}
        bots={BOTS}
        revision={0n}
        onAccountsChanged={changed}
      />,
    );

    const row = await screen.findByRole("group", { name: "Account Spare" });
    await user.click(within(row).getByRole("button", { name: "Rename Spare" }));
    const field = within(row).getByLabelText("New name");
    expect(field).toHaveValue("Spare");
    await user.clear(field);
    await user.type(field, "a/b");
    await user.click(within(row).getByRole("button", { name: "Save name" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Use 1 to 48 letters");
    expect(posts("/api/ai/rename")).toEqual([]);

    await user.clear(field);
    await user.type(field, " Travel ");
    await user.click(within(row).getByRole("button", { name: "Save name" }));

    expect(await screen.findByText("Renamed to Travel.")).toBeInTheDocument();
    expect(posts("/api/ai/rename")).toEqual([
      { account_id: 5, label: "Travel" },
    ]);
    expect(
      screen.getByRole("group", { name: "Account Travel" }),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText("New name")).not.toBeInTheDocument();
    expect(changed).toHaveBeenCalledTimes(1);
  });

  it("removes an account only after confirmation", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Spare" });
    await user.click(within(row).getByRole("button", { name: "Remove Spare" }));
    expect(
      within(row).getByText(
        "Remove Spare? Its sign-in files are deleted from the engine.",
      ),
    ).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: "Keep" })).toHaveFocus();
    await user.click(within(row).getByRole("button", { name: "Keep" }));
    expect(posts("/api/ai/remove")).toEqual([]);

    server.removeError = "conflict";
    await user.click(within(row).getByRole("button", { name: "Remove Spare" }));
    await user.click(
      within(row).getByRole("button", { name: "Remove account" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This account is in use.",
    );
    expect(row).toBeInTheDocument();

    server.removeError = null;
    await user.click(
      within(row).getByRole("button", { name: "Remove account" }),
    );
    expect(await screen.findByText("Spare was removed.")).toBeInTheDocument();
    expect(
      screen.queryByRole("group", { name: "Account Spare" }),
    ).not.toBeInTheDocument();
    expect(posts("/api/ai/remove")).toEqual([
      { account_id: 5 },
      { account_id: 5 },
    ]);
  });

  it("refuses an invalid account name without a request", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    await user.type(await screen.findByLabelText("Account name"), "a/b");
    await user.click(screen.getByRole("button", { name: "Add and sign in" }));

    expect(screen.getByRole("alert")).toHaveTextContent("Use 1 to 48 letters");
    expect(posts("/api/ai/accounts")).toEqual([]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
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
  it("creates an account once and reports success once", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { onConnected, onClose, onChanged } = openDialog({ strict: true });

    await within(codexDialog()).findByRole("link", {
      name: "Open sign-in page",
    });
    expect(posts("/api/ai/accounts")).toEqual([
      { provider: "codex", label: "ChatGPT 1" },
    ]);
    expect(signInSteps()).toEqual([
      { account_id: 20, action: "start", bot_id: 1 },
    ]);

    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    expect(await within(codexDialog()).findByRole("status")).toHaveTextContent(
      "ChatGPT is connected",
    );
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
      await within(claudeDialog()).findByText("Claude is connected"),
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
      await within(codexDialog()).findByText("ChatGPT is connected"),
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
      "The engine is unavailable right now. The sign-in ends by itself. The new account was kept in Settings, where you can check or remove it. Close again to leave it as it is.",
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
      "The engine is unavailable right now. The sign-in ends by itself.",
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
      "Could not delete the new account. It stays in Settings, where you can remove it.",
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
    expect(
      await within(codexDialog()).findByText(
        "The browser refused to copy. Select the text and copy it yourself.",
      ),
    ).toBeInTheDocument();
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
    expect(
      within(codexDialog()).getByText(
        "Tap the link or code to select it, then copy it.",
      ),
    ).toBeInTheDocument();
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

describe("api", () => {
  it("stops a turn by session and turn cursor as exact numbers", async () => {
    await cancelTurn(KEY, 9_007_199_254_740_993n, 42n);

    const call = vi.mocked(fetch).mock.calls.at(-1);
    expect(call?.[0]).toBe("/api/ai/cancel");
    expect(call?.[1]?.body).toBe('{"session_id":9007199254740993,"turn":42}');
  });

  it("shows nothing it cannot read", async () => {
    server.bots = [{ bot_id: 1, provider: "openai", model: "", accounts: [] }];
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    expect(
      await screen.findByText("AI settings are not available right now."),
    ).toBeInTheDocument();
  });
});
