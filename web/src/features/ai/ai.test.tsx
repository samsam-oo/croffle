import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot } from "../connection";
import { AiSection } from "./AiSection";
import { POLL_MS } from "./Accounts";
import { cancelTurn } from "./api";

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-ai-tests";
/** Fake sign-in values; never real vendor pages or codes. */
const SIGN_IN_URL = "https://sign-in.example.test/device";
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
  /** Sign-in link returned by start, to test refused links. */
  url: SIGN_IN_URL,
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
    url: server.url,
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
          server.login = null;
          return json(200, { phase: "failed", url: null, code: null });
        case "check":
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

/** Nothing the sign-in showed reached storage or any request. */
function expectNoSignInLeak() {
  const requests = JSON.stringify(server.calls.map((call) => call.path));
  for (const secret of [DEVICE_CODE, PAGE_CODE, SIGN_IN_URL]) {
    expect(requests).not.toContain(secret);
    for (const storage of [localStorage, sessionStorage]) {
      for (let index = 0; index < storage.length; index += 1) {
        const name = storage.key(index) ?? "";
        expect(name + (storage.getItem(name) ?? "")).not.toContain(secret);
      }
    }
  }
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
  server.url = SIGN_IN_URL;
  server.nextId = 20;
  server.calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) =>
      Promise.resolve(handle(path, init)),
    ),
  );
});

afterEach(() => {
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

describe("accounts", () => {
  it("adds a Codex account and signs it in with a device code", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    await user.type(await screen.findByLabelText("Account name"), " Laptop ");
    await user.click(screen.getByRole("button", { name: "Add and sign in" }));

    const row = await screen.findByRole("group", { name: "Account Laptop" });
    const link = await within(row).findByRole("link", {
      name: "Open sign-in page",
    });
    expect(link).toHaveAttribute("href", SIGN_IN_URL);
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noreferrer noopener");
    expect(within(row).getByText(DEVICE_CODE)).toBeInTheDocument();
    expect(posts("/api/ai/accounts")).toEqual([
      { provider: "codex", label: "Laptop" },
    ]);
    expect(posts("/api/ai/login")[0]).toEqual({
      account_id: 20,
      action: "start",
    });
    expect(screen.getByLabelText("Account name")).toHaveValue("");

    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));
    await act(() => vi.advanceTimersByTimeAsync(POLL_MS));

    expect(await screen.findByText("Laptop is signed in.")).toBeInTheDocument();
    expect(
      within(row).getByText(/Codex · Signed in · user@example\.test/u),
    ).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    expect(within(row).queryByRole("link")).not.toBeInTheDocument();
    expect(posts("/api/ai/login")).toEqual([
      { account_id: 20, action: "start" },
      { account_id: 20, action: "poll" },
      { account_id: 20, action: "poll" },
    ]);
    expectNoSignInLeak();
  });

  it("sends a Claude page code once from a masked field", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Home" });
    await user.click(within(row).getByRole("button", { name: "Sign in Home" }));
    const field = await within(row).findByLabelText(
      "Code from the sign-in page",
    );
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveAttribute("autocomplete", "off");
    expect(within(row).queryByText(DEVICE_CODE)).not.toBeInTheDocument();

    await user.type(field, PAGE_CODE);
    await user.click(within(row).getByRole("button", { name: "Submit code" }));

    expect(await screen.findByText("Home is signed in.")).toBeInTheDocument();
    expect(
      within(row).queryByLabelText("Code from the sign-in page"),
    ).not.toBeInTheDocument();
    expect(signInSteps()).toEqual([
      { account_id: 4, action: "start" },
      { account_id: 4, action: "submit", code: PAGE_CODE },
    ]);
    expect(document.body).not.toHaveTextContent(PAGE_CODE);
    expectNoSignInLeak();
  });

  it("cancels a waiting sign-in", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));
    await within(row).findByRole("link", { name: "Open sign-in page" });
    await user.click(
      within(row).getByRole("button", { name: "Cancel sign-in" }),
    );

    expect(await screen.findByText("Sign-in cancelled.")).toBeInTheDocument();
    expect(within(row).queryByRole("link")).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(DEVICE_CODE);
    expect(signInSteps()).toEqual([
      { account_id: 3, action: "start" },
      { account_id: 3, action: "cancel" },
    ]);
  });

  it("refuses a sign-in link that is not plain https", async () => {
    server.url = "javascript:alert(1)";
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The engine refused this.",
    );
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
  });

  it("explains a missing sign-in tool", async () => {
    server.startError = "unavailable";
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Work" });
    await user.click(within(row).getByRole("button", { name: "Sign in Work" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The sign-in tool is not available on this engine right now.",
    );
    expect(
      within(row).queryByRole("button", { name: "Cancel sign-in" }),
    ).not.toBeInTheDocument();
  });

  it("checks an account's status", async () => {
    const user = userEvent.setup();
    render(<AiSection engineKey={KEY} bots={BOTS} revision={0n} />);

    const row = await screen.findByRole("group", { name: "Account Spare" });
    await user.click(within(row).getByRole("button", { name: "Check Spare" }));

    expect(await screen.findByText("Spare is signed out.")).toBeInTheDocument();
    expect(within(row).getByText(/Codex · Signed out/u)).toBeInTheDocument();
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
