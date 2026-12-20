import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import { Workspace } from "../shell/Workspace";
import type { Account, AiState, BotAi } from "./api";
import { useAiState } from "./ChatAi";
import { answering, nextLabel, switchTo } from "./connect";

/** What the chat handed to the shared login dialog, while it is open. */
interface LoginProps {
  engineKey: string;
  botId: number;
  provider: "codex" | "claude";
  label: string;
  accountId?: number;
  onConnected: () => void;
  onClose: () => void;
}

const dialog = vi.hoisted(() => ({ props: null as LoginProps | null }));

// The real dialog runs the sign-in; here only the chat side is under test.
vi.mock("./LoginDialog", async () => {
  // The factory is hoisted above the static imports, so React is loaded here.
  const { createElement, useEffect } = await import("react");
  return {
    LoginDialog: (props: LoginProps) => {
      useEffect(() => {
        dialog.props = props;
      }, [props]);
      useEffect(
        () => () => {
          dialog.props = null;
        },
        [],
      );
      return createElement("div", {
        role: "dialog",
        "aria-label": `Fake sign-in ${props.label}`,
      });
    },
  };
});

/** Not a real key; only proves which device the requests belong to. */
const KEY = "fake-device-key-for-chat-ai-tests";
const HELPER: Bot = { id: 1, name: "Helper", sessionId: 11n };
const OFFER = { needsConsent: false, accept: vi.fn(), dismiss: vi.fn() };

/** An account as the engine's JSON lists it. */
interface FakeAccount {
  id: number;
  provider: Account["provider"];
  label: string;
  status: Account["status"];
  last_check: number | null;
  account_label: string | null;
}

interface FakeBot {
  bot_id: number;
  provider: string;
  model: string;
  accounts: number[];
}

function account(
  id: number,
  label: string,
  provider: Account["provider"],
  status: Account["status"] = "signed_in",
): FakeAccount {
  return {
    id,
    provider,
    label,
    status,
    last_check: null,
    account_label: null,
  };
}

const server = {
  accounts: [] as FakeAccount[],
  bots: [] as FakeBot[],
  loads: 0,
  saves: [] as unknown[],
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function handle(path: string, init: RequestInit): Response {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  if (method === "GET" && path === "/api/ai") {
    server.loads += 1;
    return json(200, { accounts: server.accounts, bots: server.bots });
  }
  if (method === "POST" && path === "/api/ai/settings") {
    if (typeof init.body !== "string") {
      return json(400, { error: "invalid" });
    }
    const body = JSON.parse(init.body) as FakeBot;
    server.saves.push(body);
    server.bots = server.bots.map((bot) =>
      bot.bot_id === body.bot_id ? body : bot,
    );
    return json(200, { ok: true });
  }
  return json(503, { error: "unavailable" });
}

beforeEach(() => {
  server.accounts = [];
  server.bots = [{ bot_id: 1, provider: "echo", model: "", accounts: [] }];
  server.loads = 0;
  server.saves = [];
  dialog.props = null;
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) =>
      Promise.resolve(handle(path, init)),
    ),
  );
});

function engine(): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 7n,
    key: KEY,
    bots: [HELPER],
    nodes: [],
    devices: [],
    events: [],
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

function Harness({
  revision = 0n,
  bots = [HELPER],
}: {
  readonly revision?: bigint;
  readonly bots?: readonly Bot[];
}) {
  const ai = useAiState(KEY, true, revision, 0n, bots);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  return (
    <Workspace
      engine={{ ...engine(), bots }}
      offer={OFFER}
      ai={ai}
      selectedId={selectedId}
      onSelect={setSelectedId}
    />
  );
}

function card() {
  return screen.findByRole("region", { name: "Connect AI" });
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Helper" });
}

/** The finished sign-in as the dialog reports it: connected, then closed. */
async function finishSignIn() {
  const props = dialog.props;
  if (props === null) throw new Error("no sign-in dialog");
  act(() => {
    props.onConnected();
  });
  await act(async () => {
    props.onClose();
    await Promise.resolve();
  });
}

describe("connect AI in the chat", () => {
  it("signs in a new auto-named account with one tap and reports the switch", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    await user.click(
      within(await card()).getByRole("button", { name: "Sign in with Claude" }),
    );
    expect(dialog.props).toMatchObject({
      engineKey: KEY,
      botId: 1,
      provider: "claude",
      label: "Claude 1",
    });
    expect(dialog.props?.accountId).toBeUndefined();
    // The chat itself creates nothing and never changes the bot's choice.
    expect(server.saves).toEqual([]);

    // The engine switched the untouched echo default on the first sign-in.
    server.accounts = [account(20, "Claude 1", "claude")];
    server.bots = [{ bot_id: 1, provider: "claude", model: "", accounts: [] }];
    await finishSignIn();

    const status = await within(log()).findByRole("status");
    expect(status).toHaveTextContent("Claude is connected.");
    expect(
      await within(status).findByText("Helper now answers with Claude 1."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "AI for Helper: Claude Code · Claude 1",
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "Connect AI" }),
    ).not.toBeInTheDocument();
    expect(server.saves).toEqual([]);
  });

  it("keeps an explicit choice and offers the new account instead", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex", "signed_out")];
    server.bots = [
      { bot_id: 1, provider: "codex", model: "gpt-x", accounts: [3] },
    ];
    render(<Harness />);

    const connect = await card();
    expect(connect).toHaveTextContent(
      "No signed-in Codex account answers Helper yet.",
    );
    await user.click(
      within(connect).getByRole("button", { name: "Sign in with Claude" }),
    );
    server.accounts.push(account(21, "Claude 1", "claude"));
    await finishSignIn();

    const status = within(log()).getByRole("status");
    expect(
      await within(status).findByText(
        "Helper keeps its saved AI: Codex · not signed in.",
      ),
    ).toBeInTheDocument();
    await user.click(
      within(status).getByRole("button", { name: "Use Claude 1 for Helper" }),
    );
    expect(server.saves).toEqual([
      { bot_id: 1, provider: "claude", model: "", accounts: [21] },
    ]);
  });

  it("signs a signed-out account of the bot in again under its own name", async () => {
    const user = userEvent.setup();
    server.accounts = [account(4, "Home", "claude", "signed_out")];
    server.bots = [{ bot_id: 1, provider: "claude", model: "", accounts: [] }];
    render(<Harness />);

    await user.click(
      within(await card()).getByRole("button", { name: "Sign in Home again" }),
    );
    expect(dialog.props).toMatchObject({
      provider: "claude",
      label: "Home",
      accountId: 4,
    });
  });

  it("asks to connect the bot's provider while only a fallback answers", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(5, "Spare", "claude", "signed_out"),
      account(3, "Work", "codex"),
      account(6, "Codex 2", "codex"),
      account(7, "Codex 3", "codex"),
    ];
    server.bots = [
      { bot_id: 1, provider: "claude", model: "", accounts: [4, 5, 3] },
    ];
    render(<Harness />);

    const connect = await card();
    expect(connect).toHaveTextContent(
      "No signed-in Claude Code account answers Helper yet. For now Work answers as a fallback.",
    );
    expect(
      screen.getByRole("button", { name: "AI for Helper: Codex · Work" }),
    ).toBeInTheDocument();
    // A short card: one re-sign-in and two shortcuts, the rest in the menu.
    expect(
      within(connect)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual([
      "Sign in with Claude",
      "Sign in with ChatGPT (Codex)",
      "Sign in Home again",
      "Use Work",
      "Use Codex 2",
      "More accounts",
    ]);
    await user.click(
      within(connect).getByRole("button", { name: "More accounts" }),
    );
    const menu = screen.getByRole("dialog", { name: "AI for Helper" });
    expect(
      within(menu).getByRole("button", { name: "Codex 3 · Codex" }),
    ).toBeInTheDocument();
    expect(
      within(menu).getByRole("button", { name: "Sign in Spare again" }),
    ).toBeInTheDocument();
  });

  it("switches quickly and adds another account of the bot's provider", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Claude 1", "claude"),
    ];
    server.bots = [
      { bot_id: 1, provider: "claude", model: "opus", accounts: [4, 6] },
    ];
    render(<Harness />);

    await user.click(
      await screen.findByRole("button", {
        name: "AI for Helper: Claude Code · Home",
      }),
    );
    const menu = screen.getByRole("dialog", { name: "AI for Helper" });
    const options = within(menu).getByRole("group", { name: "Answer with" });
    // Picking the one that answers already changes nothing.
    await user.click(
      within(options).getByRole("button", { name: "Home · Claude Code" }),
    );
    expect(server.saves).toEqual([]);

    await user.click(
      screen.getByRole("button", { name: "AI for Helper: Claude Code · Home" }),
    );
    await user.click(
      within(screen.getByRole("dialog", { name: "AI for Helper" })).getByRole(
        "button",
        { name: "Claude 1 · Claude Code" },
      ),
    );
    expect(server.saves).toEqual([
      { bot_id: 1, provider: "claude", model: "opus", accounts: [6, 4] },
    ]);
    expect(
      await screen.findByRole("button", {
        name: "AI for Helper: Claude Code · Claude 1",
      }),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", {
        name: "AI for Helper: Claude Code · Claude 1",
      }),
    );
    const add = within(screen.getByRole("dialog", { name: "AI for Helper" }));
    expect(
      add
        .getAllByRole("button", { name: /^Add / })
        .map((button) => button.textContent),
    ).toEqual(["Add Claude account", "Add ChatGPT (Codex) account"]);
    await user.click(add.getByRole("button", { name: "Add Claude account" }));
    expect(dialog.props).toMatchObject({
      provider: "claude",
      label: "Claude 2",
    });
    expect(
      screen.queryByRole("dialog", { name: "AI for Helper" }),
    ).not.toBeInTheDocument();
  });
});

describe("AI state in the app", () => {
  it("reloads on setting changes and new bots, not on every render", async () => {
    const { rerender } = render(<Harness />);
    await card();
    expect(server.loads).toBe(1);

    rerender(<Harness bots={[{ ...HELPER }]} />);
    await act(() => Promise.resolve());
    expect(server.loads).toBe(1);

    rerender(<Harness revision={5n} bots={[{ ...HELPER }]} />);
    await waitFor(() => {
      expect(server.loads).toBe(2);
    });

    rerender(
      <Harness
        revision={5n}
        bots={[HELPER, { id: 2, name: "Second", sessionId: 12n }]}
      />,
    );
    await waitFor(() => {
      expect(server.loads).toBe(3);
    });
  });

  it("hints at Connect AI until an account is signed in", async () => {
    const user = userEvent.setup();
    const { unmount } = render(<Harness />);

    const hint = await screen.findByRole("region", { name: "Getting started" });
    expect(hint).toHaveTextContent(
      "Bots only echo your messages until you connect an AI.",
    );
    await user.click(within(hint).getByRole("button", { name: "Not now" }));
    expect(
      screen.queryByRole("region", { name: "Getting started" }),
    ).not.toBeInTheDocument();
    unmount();

    server.accounts = [account(3, "Work", "codex")];
    render(<Harness />);
    await screen.findByRole("button", { name: /^AI for Helper: / });
    expect(
      screen.queryByRole("region", { name: "Getting started" }),
    ).not.toBeInTheDocument();
  });
});

describe("AI choice rules", () => {
  const state = (accounts: Account[], bots: BotAi[] = []): AiState => ({
    accounts,
    bots,
  });
  const make = (
    id: number,
    label: string,
    provider: Account["provider"],
    status: Account["status"] = "signed_in",
  ): Account => ({
    id,
    provider,
    label,
    status,
    lastCheck: null,
    accountLabel: null,
  });

  it("names new accounts after the first free number per provider", () => {
    const accounts = [
      make(1, "Claude 1", "claude"),
      make(2, "chatgpt 1", "codex"),
    ];
    expect(nextLabel("claude", accounts)).toBe("Claude 2");
    expect(nextLabel("codex", accounts)).toBe("ChatGPT 2");
    expect(nextLabel("claude", [make(3, "Claude 2", "claude")])).toBe(
      "Claude 1",
    );
  });

  it("answers with the first signed-in account in the order", () => {
    const accounts = [
      make(1, "Old", "claude", "signed_out"),
      make(2, "New", "claude"),
      make(3, "Work", "codex"),
    ];
    const all: BotAi = {
      botId: 1,
      provider: "claude",
      model: "",
      accounts: [],
    };
    expect(answering(state(accounts), all)?.id).toBe(2);
    expect(answering(state(accounts), { ...all, accounts: [1, 3] })?.id).toBe(
      3,
    );
    expect(answering(state(accounts), { ...all, provider: "echo" })).toBeNull();
  });

  it("switches within a provider keeping the model and the fallbacks", () => {
    const accounts = [
      make(1, "A", "claude"),
      make(2, "B", "claude"),
      make(3, "C", "codex"),
    ];
    const all: BotAi = {
      botId: 1,
      provider: "claude",
      model: "m",
      accounts: [],
    };
    const b = accounts[1];
    const c = accounts[2];
    if (b === undefined || c === undefined) throw new Error("fixture");
    expect(switchTo(state(accounts), all, b)).toEqual({
      ...all,
      accounts: [2, 1],
    });
    expect(
      switchTo(state(accounts), { ...all, accounts: [2, 3] }, b),
    ).toBeNull();
    expect(switchTo(state(accounts), all, c)).toEqual({
      botId: 1,
      provider: "codex",
      model: "",
      accounts: [3],
    });
    expect(switchTo(state(accounts), all, "echo")).toEqual({
      botId: 1,
      provider: "echo",
      model: "",
      accounts: [],
    });
    expect(
      switchTo(
        state(accounts),
        { ...all, provider: "echo", model: "" },
        "echo",
      ),
    ).toBeNull();
  });
});
