import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { Conversation } from "../chat/Conversation";
import {
  primaryTree,
  type Bot,
  type ChatEvent,
  type ChatRoom,
  type Engine,
} from "../connection";
import { Workspace, useOpenChat } from "../shell/Workspace";
import {
  getAi,
  saveBotAi,
  type Account,
  type AiState,
  type AiStep,
  type BotAi,
} from "./api";
import { useAiState } from "./ChatAi";
import { useChatModels } from "./ChatAiModel";
import { answering, nextLabel, switchTo } from "./connect";
import { effortLabel } from "./models";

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
const SECOND: Bot = { id: 2, name: "Second", sessionId: 12n };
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

/**
 * A step of a bot's model order as the engine's JSON lists it; a null
 * provider is the unbound Auto step of a bot no account answers yet.
 */
interface FakeStep {
  provider: Account["provider"] | null;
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
 * labels, or levels, so whatever the chat offers came from the engine.
 */
const CATALOGS: Readonly<Record<Account["provider"], readonly FakeModel[]>> = {
  claude: [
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
    {
      id: "fake-claude-noon",
      label: "Fake Noon",
      efforts: [],
      fast: false,
      default: false,
    },
  ],
  codex: [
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
  ],
};

interface FakeBot {
  bot_id: number;
  steps: FakeStep[];
}

/** The step of a bot no account answers yet. */
function unbound(): FakeStep {
  return { provider: null, account_id: null, model: "" };
}

/** `accountId` null tries every account of `provider`, oldest first. */
function step(
  provider: Account["provider"],
  accountId: number | null,
  model = "",
  extra: { effort?: string; fast?: boolean } = {},
): FakeStep {
  return { provider, account_id: accountId, model, ...extra };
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
  /**
   * The models each account's CLI reports, by account ID; an account
   * missing here reports its provider's catalog, a null one nothing.
   */
  models: new Map<number, readonly FakeModel[] | null>(),
  /** The accounts whose models were asked for, in order. */
  catalogs: [] as number[],
  /** Accounts whose CLI never answers for its models: they keep loading. */
  pending: new Set<number>(),
  /** The answers for some accounts' models, which the test gives later. */
  held: new Map<number, Promise<Response>>(),
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function handle(path: string, init: RequestInit): Response | Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  if (method === "GET" && path === "/api/ai") {
    server.loads += 1;
    return json(200, { accounts: server.accounts, bots: server.bots });
  }
  if (method === "POST" && path === "/api/ai/models") {
    const body =
      typeof init.body === "string"
        ? (JSON.parse(init.body) as { account_id?: unknown })
        : {};
    const account = server.accounts.find(
      (entry) => entry.id === body.account_id,
    );
    if (account === undefined) {
      return json(400, { error: "invalid" });
    }
    server.catalogs.push(account.id);
    if (server.pending.has(account.id)) {
      return new Promise<Response>(() => undefined);
    }
    const held = server.held.get(account.id);
    if (held !== undefined) {
      return held;
    }
    const models = server.models.has(account.id)
      ? server.models.get(account.id)
      : CATALOGS[account.provider];
    return models === null || models === undefined
      ? json(503, { error: "unavailable" })
      : json(200, { models });
  }
  if (method === "POST" && path === "/api/ai/settings") {
    if (typeof init.body !== "string") {
      return json(400, { error: "invalid" });
    }
    const body = JSON.parse(init.body) as FakeBot;
    // The engine never stores an empty order.
    if (body.steps.length === 0) {
      return json(400, { error: "invalid" });
    }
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
  server.bots = [{ bot_id: 1, steps: [unbound()] }];
  server.loads = 0;
  server.saves = [];
  server.models.clear();
  server.catalogs = [];
  server.pending.clear();
  server.held.clear();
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

/** A message the user already sent to `bot`, so its chat is not empty. */
function said(bot: Bot, text: string): ChatEvent {
  return create(EventSchema, {
    cursor: 1n,
    kind: "user",
    botId: BigInt(bot.id),
    sessionId: bot.sessionId,
    text,
    actorId: 7n,
  });
}

function Harness({
  revision = 0n,
  bots = [HELPER],
  events = [],
  send,
}: {
  readonly revision?: bigint;
  readonly bots?: readonly Bot[];
  readonly events?: readonly ChatEvent[];
  readonly send?: Engine["send"];
}) {
  const ai = useAiState(KEY, true, revision, 0n, bots);
  const base = engine();
  // Every bot's General chat was used, so the list shows it.
  const tree = primaryTree(bots);
  const chats = tree.chats.map((chat) => ({ ...chat, activity: 1 }));
  const shown: Engine = {
    ...base,
    bots,
    events,
    send: send ?? base.send,
    tree: { ...tree, chats },
  };
  const chat = useOpenChat(shown);
  return (
    <Workspace
      engine={shown}
      offer={OFFER}
      ai={ai}
      chat={chat}
      prompt={null}
      controls={null}
    />
  );
}

function card() {
  return screen.findByRole("region", { name: "Connect AI" });
}

/** The card's one prioritized task, and its quieter alternatives. */
function parts(connect: HTMLElement) {
  return {
    next: within(connect).getByRole("group", { name: "Next step" }),
    add: within(connect).queryByRole("group", { name: "New account" }),
    others: within(connect).queryByRole("group", { name: "Other accounts" }),
    uses: within(connect).queryAllByRole("button", { name: /^Use / }),
  };
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Helper" });
}

/** Opens `bot`'s General chat from the explorer. */
async function openGeneral(user: UserEvent, bot: string) {
  const explorer = screen.getByRole("navigation", { name: "Chats" });
  await user.click(
    within(explorer).getByRole("button", {
      name: new RegExp(`^General,\\s*${bot}`),
    }),
  );
}

/** The one control under the message field that picks account and model. */
const TRIGGER = /^Account and model for this chat: /;

function trigger() {
  return screen.getByRole("button", { name: TRIGGER });
}

/** Waits until the chat's account and model read `label · model`. */
async function chosen(label: string) {
  return screen.findByRole("button", {
    name: `Account and model for this chat: ${label}`,
  });
}

/** No switch in the header: the chat's AI is picked under the message field. */
function expectNoHeaderSwitch() {
  expect(
    screen.queryByRole("button", { name: /^AI for / }),
  ).not.toBeInTheDocument();
}

/** Opens the chat's accounts, the first step of its one picker. */
async function accounts(user: UserEvent) {
  await user.click(trigger());
  return screen.getByRole("group", { name: "Accounts for this chat" });
}

/** Opens `account`'s models from the chat's accounts. */
async function modelsOf(user: UserEvent, account: string, label: string) {
  await user.click(
    within(await accounts(user)).getByRole("button", { name: account }),
  );
  return screen.getByRole("group", { name: `Models for ${label}` });
}

/**
 * The sign-in dialog's success step already said so: the chat adds no
 * message of its own after a sign-in, nothing to read or dismiss.
 */
function expectNoSignInNotice() {
  expect(within(log()).queryByRole("status")).not.toBeInTheDocument();
  expect(screen.queryByText(/ is connected\.?$/)).not.toBeInTheDocument();
  expect(
    screen.queryByText(/ now answers with |keeps its saved AI/),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Dismiss" }),
  ).not.toBeInTheDocument();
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
  it("signs in a new auto-named account with one tap and shows it under the message field", async () => {
    const user = userEvent.setup();
    render(<Harness />);

    const connect = await card();
    expect(
      within(connect).getByRole("heading", { name: "Connect AI" }),
    ).toBeInTheDocument();
    expect(connect).toHaveTextContent("Sign in so Helper can answer.");
    // Nothing is signed in: both sign-ins are the next step, nothing to use.
    const { next, uses } = parts(connect);
    expect(
      within(next).getByRole("button", {
        name: "Sign in with ChatGPT (Codex)",
      }),
    ).toBeEnabled();
    expect(uses).toEqual([]);
    expectNoHeaderSwitch();
    // Without an account there is no account or model to pick.
    expect(
      screen.queryByRole("button", { name: TRIGGER }),
    ).not.toBeInTheDocument();
    await user.click(
      within(next).getByRole("button", { name: "Sign in with Claude" }),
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

    // The engine connected the bot to its first sign-in's provider.
    server.accounts = [account(20, "Claude 1", "claude")];
    server.bots = [{ bot_id: 1, steps: [step("claude", null)] }];
    await finishSignIn();

    // The picker shows the switch; the chat repeats nothing of the sign-in.
    expect(await chosen("Claude 1 · Auto")).toBeEnabled();
    expectNoSignInNotice();
    expectNoHeaderSwitch();
    expect(
      screen.queryByRole("region", { name: "Connect AI" }),
    ).not.toBeInTheDocument();
    expect(server.saves).toEqual([]);
  });

  it("asks which ready account answers and saves the pick for that bot only", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(3, "Work", "codex"),
      account(4, "Personal", "claude"),
    ];
    server.bots = [
      { bot_id: 1, steps: [unbound()] },
      { bot_id: 2, steps: [unbound()] },
    ];
    render(
      <Harness bots={[HELPER, SECOND]} events={[said(HELPER, "earlier")]} />,
    );

    // Helper's chat has messages; the card still names itself and asks.
    const busy = await card();
    expect(
      within(busy).getByRole("heading", { name: "Connect AI" }),
    ).toBeInTheDocument();
    expect(busy).toHaveTextContent("Choose an account to answer as Helper.");
    expect(
      within(parts(busy).next).getByRole("button", {
        name: "Use Work · Codex",
      }),
    ).toBeEnabled();

    await openGeneral(user, "Second");
    const connect = await card();
    expect(
      within(connect).getByRole("heading", { name: "Connect AI" }),
    ).toBeInTheDocument();
    expect(connect).toHaveTextContent("Choose an account to answer as Second.");
    const { next, add, uses } = parts(connect);
    // Picking a ready account is the one next step; each names its provider.
    expect(
      within(next).getByRole("button", { name: "Use Work · Codex" }),
    ).toBeEnabled();
    const personal = within(next).getByRole("button", {
      name: "Use Personal · Claude Code",
    });
    expect(uses).toHaveLength(2);
    expect(
      within(next).queryByRole("button", { name: /^Sign in/ }),
    ).not.toBeInTheDocument();
    // A new account stays one tap away, apart from the picks.
    if (add === null) throw new Error("no sign-ins besides the picks");
    expect(
      within(add).getByRole("button", { name: "Sign in with Claude" }),
    ).toBeEnabled();
    expect(
      within(add).getByRole("button", { name: "Sign in with ChatGPT (Codex)" }),
    ).toBeEnabled();
    // Nothing was chosen for the user.
    expect(server.saves).toEqual([]);
    expect(
      screen.queryByRole("button", { name: TRIGGER }),
    ).not.toBeInTheDocument();

    // The card's explicit choice is the bot's: it saves.
    await user.click(personal);
    expect(await chosen("Personal · Auto")).toBeEnabled();
    expect(server.saves).toEqual([{ bot_id: 2, steps: [step("claude", 4)] }]);
    expect(
      screen.queryByRole("region", { name: "Connect AI" }),
    ).not.toBeInTheDocument();
    expect(dialog.props).toBeNull();

    // Helper still waits for its own choice.
    await openGeneral(user, "Helper");
    expect(
      within(parts(await card()).next).getByRole("button", {
        name: "Use Personal · Claude Code",
      }),
    ).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: TRIGGER }),
    ).not.toBeInTheDocument();
  });

  it("keeps an explicit choice and offers the new account in the card", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex", "signed_out")];
    server.bots = [{ bot_id: 1, steps: [step("codex", 3, "fake-model.x")] }];
    render(<Harness />);

    const { add } = parts(await card());
    if (add === null) throw new Error("no sign-in for a new account");
    await user.click(
      within(add).getByRole("button", { name: "Sign in with Claude" }),
    );
    server.accounts.push(account(21, "Claude 1", "claude"));
    await finishSignIn();

    // The card still asks for Work; it offers the new account once, itself.
    const claude = await screen.findByRole("button", {
      name: "Use Claude 1 · Claude Code",
    });
    const connect = await card();
    expect(
      within(parts(connect).next).getByRole("button", {
        name: "Sign in Work again",
      }),
    ).toBeEnabled();
    const { others } = parts(connect);
    if (others === null) throw new Error("no other accounts");
    expect(others).toContainElement(claude);
    expect(
      screen.getAllByRole("button", { name: /^Use Claude 1\b/ }),
    ).toHaveLength(1);
    expectNoSignInNotice();
    expect(server.saves).toEqual([]);
    await user.click(claude);
    // The new account answers first; Work stays its fallback.
    expect(server.saves).toEqual([
      {
        bot_id: 1,
        steps: [step("claude", 21), step("codex", 3, "fake-model.x")],
      },
    ]);
  });

  it("signs in from the picker and offers the new account for this chat only", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dusk");
    const list = await accounts(user);
    await user.click(within(list).getByRole("button", { name: "Add account" }));
    await user.click(
      within(list).getByRole("button", {
        name: "Add ChatGPT (Codex) account",
      }),
    );
    expect(dialog.props).toMatchObject({
      provider: "codex",
      label: "ChatGPT 1",
    });
    expect(dialog.props?.accountId).toBeUndefined();
    expect(
      screen.queryByRole("group", { name: "Accounts for this chat" }),
    ).not.toBeInTheDocument();
    server.accounts.push(account(8, "ChatGPT 1", "codex"));
    await finishSignIn();

    // The new account waits in the chat's picker; the default stays Home.
    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Home · Fake Dusk",
    );
    const again = await accounts(user);
    const fresh = await within(again).findByRole("button", {
      name: "ChatGPT 1 · Codex",
    });
    expect(
      within(again).getByRole("button", { name: "Default" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.queryByRole("region", { name: "Connect AI" }),
    ).not.toBeInTheDocument();
    expectNoSignInNotice();
    expect(server.saves).toEqual([]);
    await user.click(fresh);
    const models = screen.getByRole("group", { name: "Models for ChatGPT 1" });
    await user.click(
      await within(models).findByRole("button", { name: "Fake Alpha" }),
    );
    expect(await chosen("ChatGPT 1 · Fake Alpha")).toHaveFocus();
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "hello{Enter}",
    );
    expect(send.mock.lastCall).toEqual([
      11n,
      "hello",
      { provider: "codex", model: "fake-codex-alpha", accountId: 8 },
    ]);
    // Never saved: Settings still answers with Home.
    expect(server.saves).toEqual([]);
  });

  it("asks to sign the bot's own account in again when nothing is ready", async () => {
    const user = userEvent.setup();
    server.accounts = [account(4, "Home", "claude", "signed_out")];
    server.bots = [{ bot_id: 1, steps: [step("claude", null)] }];
    render(<Harness />);

    const connect = await card();
    expect(connect).toHaveTextContent(/Home is signed out/);
    const { next, add, uses } = parts(connect);
    // One next step; no account to use instead.
    expect(within(next).getByRole("button")).toHaveAccessibleName(
      "Sign in Home again",
    );
    expect(uses).toEqual([]);
    expect(
      screen.queryByRole("button", { name: "More accounts" }),
    ).not.toBeInTheDocument();
    if (add === null) throw new Error("no sign-in for a new account");
    expect(
      within(add).getByRole("button", { name: "Sign in with Claude" }),
    ).toBeEnabled();

    await user.click(within(next).getByRole("button"));
    expect(dialog.props).toMatchObject({
      provider: "claude",
      label: "Home",
      accountId: 4,
    });
    expect(server.saves).toEqual([]);

    // Signed in again, Home answers: the card goes, nothing else is said.
    server.accounts = [account(4, "Home", "claude")];
    await finishSignIn();
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(
      screen.queryByRole("region", { name: "Connect AI" }),
    ).not.toBeInTheDocument();
    expectNoSignInNotice();
    expect(server.saves).toEqual([]);
  });

  it("asks to sign in again while a fallback answers, without offering the fallback", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(5, "Spare", "claude", "signed_out"),
      account(3, "Work", "codex"),
      account(6, "Codex 2", "codex"),
      account(7, "Codex 3", "codex"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4), step("claude", 5), step("codex", 3)],
      },
    ];
    render(<Harness />);

    const connect = await card();
    // The chat's picker follows the account that answers for now.
    expect(await chosen("Work · Auto")).toBeEnabled();
    expectNoHeaderSwitch();
    expect(connect).toHaveTextContent(/Work · Codex answers for now/);
    const { next, others, uses } = parts(connect);
    expect(within(next).getByRole("button")).toHaveAccessibleName(
      "Sign in Home again",
    );
    // Work answers already: using it would change nothing.
    expect(
      within(connect).queryByRole("button", { name: /^Use Work\b/ }),
    ).not.toBeInTheDocument();
    expect(uses).toHaveLength(2);
    if (others === null) throw new Error("no other accounts");
    const codex2 = within(others).getByRole("button", {
      name: "Use Codex 2 · Codex",
    });

    // Spare waits in the full list.
    await user.click(
      within(connect).getByRole("button", { name: "More accounts" }),
    );
    const menu = screen.getByRole("dialog", { name: "AI for Helper" });
    expect(
      within(menu).getByRole("button", { name: "Spare Claude Code Sign in" }),
    ).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "AI for Helper" }),
    ).not.toBeInTheDocument();
    expect(server.saves).toEqual([]);

    await user.click(codex2);
    expect(await chosen("Codex 2 · Auto")).toBeEnabled();
    // Codex 2 goes first; every configured step stays behind it.
    expect(server.saves).toEqual([
      {
        bot_id: 1,
        steps: [
          step("codex", 6),
          step("claude", 4),
          step("claude", 5),
          step("codex", 3),
        ],
      },
    ]);
  });

  it("lists the chat's accounts, signs one in again, and adds another, saving nothing", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Claude 1", "claude"),
      account(3, "Work", "codex", "signed_out"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4, "fake-claude-dusk"), step("codex", 3)],
      },
    ];
    render(<Harness />);

    expect(await chosen("Home · Fake Dusk")).toHaveAttribute(
      "aria-expanded",
      "false",
    );
    expectNoHeaderSwitch();
    const list = await accounts(user);
    expect(trigger()).toHaveAttribute("aria-expanded", "true");
    expect(within(list).getAllByRole("button")).toHaveLength(5);
    for (const name of [
      "Default",
      "Home · Claude Code",
      "Claude 1 · Claude Code",
      "Sign in Work again",
      "Add account",
    ]) {
      expect(within(list).getByRole("button", { name })).toBeEnabled();
    }
    // Default follows Settings; it is the current choice until one is made.
    expect(
      within(list).getByRole("button", { name: "Default" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      within(list).getByRole("button", { name: "Home · Claude Code" }),
    ).not.toHaveAttribute("aria-pressed", "true");
    // Adding waits behind a collapsed toggle.
    const toggle = within(list).getByRole("button", { name: "Add account" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(
      within(list).queryByRole("button", { name: "Add Claude account" }),
    ).not.toBeInTheDocument();

    await user.click(
      within(list).getByRole("button", { name: "Sign in Work again" }),
    );
    expect(dialog.props).toMatchObject({
      provider: "codex",
      label: "Work",
      accountId: 3,
    });
    expect(
      screen.queryByRole("group", { name: "Accounts for this chat" }),
    ).not.toBeInTheDocument();
    await act(async () => {
      dialog.props?.onClose();
      await Promise.resolve();
    });

    // Every opening starts collapsed again.
    const again = await accounts(user);
    const add = within(again).getByRole("button", { name: "Add account" });
    expect(add).toHaveAttribute("aria-expanded", "false");
    await user.click(add);
    expect(add).toHaveAttribute("aria-expanded", "true");
    expect(
      within(again).getByRole("button", {
        name: "Add ChatGPT (Codex) account",
      }),
    ).toBeEnabled();
    await user.click(
      within(again).getByRole("button", { name: "Add Claude account" }),
    );
    expect(dialog.props).toMatchObject({
      provider: "claude",
      label: "Claude 2",
    });
    expect(dialog.props?.accountId).toBeUndefined();
    expect(server.saves).toEqual([]);
    expect(await chosen("Home · Fake Dusk")).toBeInTheDocument();
  });

  it("offers adding an account in the full list when none is signed in", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(5, "Spare", "claude", "signed_out"),
    ];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4), step("claude", 5)] },
    ];
    render(<Harness />);

    const connect = await card();
    expect(
      screen.queryByRole("button", { name: TRIGGER }),
    ).not.toBeInTheDocument();
    expectNoHeaderSwitch();
    await user.click(
      within(connect).getByRole("button", { name: "More accounts" }),
    );
    const menu = screen.getByRole("dialog", { name: "AI for Helper" });
    expect(
      within(menu).getByRole("group", { name: "Answer with" }),
    ).toHaveTextContent("No signed-in accounts yet.");
    expect(
      within(menu).getByRole("button", { name: "Spare Claude Code Sign in" }),
    ).toBeEnabled();
    await user.click(within(menu).getByRole("button", { name: "Add account" }));
    await user.click(
      within(menu).getByRole("button", { name: "Add Claude account" }),
    );
    expect(dialog.props).toMatchObject({
      provider: "claude",
      label: "Claude 1",
    });
    expect(server.saves).toEqual([]);
  });
});

describe("full model order", () => {
  it("says so instead of saving a switch past the engine's limit", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(3, "Work", "codex", "signed_out"),
      account(4, "Home", "claude"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: Array.from({ length: 512 }, (_, index) =>
          step("codex", 3, `m${String(index)}`),
        ),
      },
    ];
    render(<Harness />);

    const connect = await card();
    const { others } = parts(connect);
    if (others === null) throw new Error("no other accounts");
    await user.click(
      within(others).getByRole("button", { name: "Use Home · Claude Code" }),
    );
    expect(within(connect).getByRole("alert")).toHaveTextContent(
      "Helper's model order is full (512 models).",
    );
    expect(server.saves).toEqual([]);
  });
});

describe("model for one chat", () => {
  async function say(user: UserEvent, text: string) {
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      `${text}{Enter}`,
    );
  }

  /** Picks `model` among the models of `account` ("Work · Codex"). */
  async function pick(user: UserEvent, account: string, model: string) {
    const label = account.slice(0, account.lastIndexOf(" · "));
    const list = await modelsOf(user, account, label);
    await user.click(await within(list).findByRole("button", { name: model }));
  }

  /** Follows the saved choice again: the accounts' Default. */
  async function reset(user: UserEvent) {
    await user.click(
      within(await accounts(user)).getByRole("button", { name: "Default" }),
    );
  }

  /** The announcement of a choice for this chat only, if any. */
  function note() {
    return screen.queryByText("This chat only");
  }

  function effortButton() {
    return screen.getByRole("button", { name: /^Effort for this chat\b/ });
  }

  /** The chat's effort choices, opening them if needed. */
  async function efforts(user: UserEvent) {
    const open = screen.queryByRole("group", { name: "Effort for this chat" });
    if (open !== null) {
      return open;
    }
    await user.click(effortButton());
    return screen.getByRole("group", { name: "Effort for this chat" });
  }

  /** The levels the chat's effort choices offer, closing them again. */
  async function levels(user: UserEvent) {
    const shown = within(await efforts(user))
      .getAllByRole("button")
      .map((choice) => choice.textContent);
    await user.keyboard("{Escape}");
    return shown;
  }

  /** Picks `level` in the chat's effort choices. */
  async function effort(user: UserEvent, level: string) {
    await user.click(
      within(await efforts(user)).getByRole("button", { name: level }),
    );
  }

  function fast() {
    return screen.queryByRole("button", { name: "Fast mode for this chat" });
  }

  const [low = "", medium = "", deep = "", max = "", high = ""] = [
    "low",
    "medium",
    "deep-think",
    "max",
    "high",
  ].map((level) => effortLabel(level));

  it("keeps a pick per chat across sends and chats, never saving it", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4)] },
      { bot_id: 2, steps: [step("codex", 3, "fake-codex-beta")] },
    ];
    render(<Harness bots={[HELPER, SECOND]} send={send} />);

    const button = await chosen("Home · Auto");
    expect(button).toHaveAttribute("aria-expanded", "false");
    expectNoHeaderSwitch();
    expect(
      screen.queryByRole("combobox", { name: /for this chat/ }),
    ).not.toBeInTheDocument();
    expect(note()).not.toBeInTheDocument();
    await say(user, "first");
    expect(send.mock.lastCall).toEqual([11n, "first"]);

    // The account's own models, as its CLI reports them.
    const list = await modelsOf(user, "Home · Claude Code", "Home");
    await within(list).findByRole("button", { name: "Fake Dawn" });
    for (const name of [
      "Back to accounts",
      "Auto",
      "Fake Dawn",
      "Fake Dusk",
      "Fake Noon",
    ]) {
      expect(within(list).getByRole("button", { name })).toBeEnabled();
    }
    expect(within(list).getAllByRole("button")).toHaveLength(5);
    await user.click(within(list).getByRole("button", { name: "Fake Dusk" }));
    expect(
      screen.queryByRole("group", { name: "Models for Home" }),
    ).not.toBeInTheDocument();
    expect(await chosen("Home · Fake Dusk")).toHaveFocus();
    expect(note()).toBeInTheDocument();
    await say(user, "second");
    await say(user, "third");
    // A picked model pins its account: only Home may answer.
    const dusk = {
      provider: "claude",
      model: "fake-claude-dusk",
      accountId: 4,
    };
    expect(send.mock.calls.slice(1)).toEqual([
      [11n, "second", dusk],
      [11n, "third", dusk],
    ]);

    // Another chat follows its own saved choice, named by its account.
    await openGeneral(user, "Second");
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "elsewhere");
    expect(send.mock.lastCall).toEqual([12n, "elsewhere"]);

    // Back in the first chat the pick is still there, marked current.
    await openGeneral(user, "Helper");
    await chosen("Home · Fake Dusk");
    const current = await accounts(user);
    expect(
      within(current).getByRole("button", { name: "Home · Claude Code" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      within(current).getByRole("button", { name: "Default" }),
    ).not.toHaveAttribute("aria-pressed", "true");
    await user.keyboard("{Escape}");
    await say(user, "back");
    expect(send.mock.lastCall).toEqual([
      11n,
      "back",
      { provider: "claude", model: "fake-claude-dusk", accountId: 4 },
    ]);

    // Auto is an explicit pick that pins the account too.
    await pick(user, "Home · Claude Code", "Auto");
    expect(await chosen("Home · Auto")).toHaveFocus();
    expect(note()).toBeInTheDocument();
    await say(user, "auto");
    expect(send.mock.lastCall).toEqual([
      11n,
      "auto",
      { provider: "claude", model: "", accountId: 4 },
    ]);

    // Default follows the saved choice again.
    await reset(user);
    expect(await chosen("Home · Auto")).toHaveFocus();
    expect(note()).not.toBeInTheDocument();
    await say(user, "saved");
    expect(send.mock.lastCall).toEqual([11n, "saved"]);
    expect(server.saves).toEqual([]);
  });

  it("follows the bot a group draft is to, keeping a pick per bot of the group", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4)] },
      { bot_id: 2, steps: [step("codex", 3, "fake-codex-beta")] },
    ];
    const room: ChatRoom = {
      id: 50,
      botId: 1,
      members: [1, 2],
      title: "Crew",
      folderId: null,
      pinned: false,
      archived: false,
      activity: 0,
    };
    function Group() {
      const bots = [HELPER, SECOND];
      const ai = useAiState(KEY, true, 0n, 0n, bots);
      const models = useChatModels(KEY, ai.state);
      return (
        <Conversation
          engine={{ ...engine(), bots, send }}
          bot={{ ...HELPER, sessionId: 50n }}
          room={room}
          ai={ai}
          models={models}
        />
      );
    }
    render(<Group />);
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@Second ");
    await chosen("Work · Fake Beta");
    await pick(user, "Work · Codex", "Fake Alpha");
    await chosen("Work · Fake Alpha");
    await user.type(field, "go{Enter}");
    const alpha = {
      provider: "codex",
      model: "fake-codex-alpha",
      accountId: 3,
    };
    expect(send.mock.lastCall).toEqual([50n, "@Second go", alpha]);

    // The lead answers with its saved choice: the other bot's pick stays its own.
    await chosen("Home · Auto");
    expect(note()).not.toBeInTheDocument();
    await say(user, "status?");
    expect(send.mock.lastCall).toEqual([50n, "status?"]);

    await say(user, "@Second again");
    expect(send.mock.lastCall).toEqual([50n, "@Second again", alpha]);
    expect(server.saves).toEqual([]);
  });

  it("answers this chat with another provider's account, carrying no effort or Fast across", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4, "fake-claude-dawn", { effort: "low" })],
      },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dawn");
    const list = await modelsOf(user, "Work · Codex", "Work");
    expect(
      await within(list).findByRole("button", { name: "Fake Alpha" }),
    ).toBeEnabled();
    expect(
      within(list).getByRole("button", { name: "Fake Beta" }),
    ).toBeEnabled();
    expect(
      within(list).queryByRole("button", { name: "Fake Dawn" }),
    ).not.toBeInTheDocument();
    expect(server.catalogs).toContain(3);
    // Looking at Work's models changed nothing yet.
    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Home · Fake Dawn",
    );
    await user.click(within(list).getByRole("button", { name: "Fake Alpha" }));
    expect(await chosen("Work · Fake Alpha")).toHaveFocus();
    expect(note()).toBeInTheDocument();

    // Home's saved Low is not Work's, though Alpha lists Low too.
    expect(effortButton()).toHaveAccessibleName(/Auto/);
    expect(await levels(user)).toEqual(["Default", "Auto", low, high]);
    await say(user, "codex");
    expect(send.mock.lastCall).toEqual([
      11n,
      "codex",
      { provider: "codex", model: "fake-codex-alpha", accountId: 3 },
    ]);

    // Effort for the pinned account keeps the pin.
    await effort(user, high);
    await say(user, "high");
    expect(send.mock.lastCall).toEqual([
      11n,
      "high",
      {
        provider: "codex",
        model: "fake-codex-alpha",
        accountId: 3,
        effort: "high",
      },
    ]);

    // Another model of the same account drops a level it lacks; its Fast
    // mode starts off.
    await pick(user, "Work · Codex", "Fake Beta");
    expect(await chosen("Work · Fake Beta")).toHaveFocus();
    expect(effortButton()).not.toHaveAccessibleName(new RegExp(high, "u"));
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    await say(user, "beta fast");
    expect(send.mock.lastCall).toEqual([
      11n,
      "beta fast",
      {
        provider: "codex",
        model: "fake-codex-beta",
        accountId: 3,
        fast: true,
      },
    ]);

    // Home again: nothing of Work's carries back; Home's saved Low fits
    // Dusk, so it is spelled out for it.
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(await chosen("Home · Fake Dusk")).toHaveFocus();
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${low} effort`,
    );
    await say(user, "home");
    expect(send.mock.lastCall).toEqual([
      11n,
      "home",
      {
        provider: "claude",
        model: "fake-claude-dusk",
        accountId: 4,
        effort: "low",
      },
    ]);
    expect(server.saves).toEqual([]);
  });

  it("offers another account of the same provider with its own models only", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Claude 1", "claude"),
    ];
    server.models.set(6, [
      {
        id: "fake-six-only",
        label: "Six Only",
        efforts: [],
        fast: false,
        default: true,
      },
    ]);
    server.bots = [
      {
        bot_id: 1,
        steps: [
          step("claude", 4, "fake-claude-dusk", { effort: "max", fast: true }),
          step("claude", 6),
        ],
      },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dusk");
    expect(fast()).toHaveAttribute("aria-pressed", "true");
    const list = await modelsOf(user, "Claude 1 · Claude Code", "Claude 1");
    expect(
      await within(list).findByRole("button", { name: "Six Only" }),
    ).toBeEnabled();
    expect(
      within(list).queryByRole("button", { name: "Fake Dusk" }),
    ).not.toBeInTheDocument();
    expect(server.catalogs).toContain(6);
    await user.click(within(list).getByRole("button", { name: "Six Only" }));
    expect(await chosen("Claude 1 · Six Only")).toHaveFocus();
    // Neither Home's Max nor its Fast mode come along.
    expect(fast()).not.toBeInTheDocument();
    expect(await levels(user)).toEqual(["Default", "Auto"]);
    await say(user, "six");
    expect(send.mock.lastCall).toEqual([
      11n,
      "six",
      { provider: "claude", model: "fake-six-only", accountId: 6 },
    ]);
    expect(server.saves).toEqual([]);
  });

  it("changes nothing while looking: Back, Escape, and a click elsewhere", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.pending.add(3);
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dusk");
    let list = await modelsOf(user, "Work · Codex", "Work");
    // Work's CLI has not answered: Auto is still there to pick.
    expect(list).toHaveTextContent("Loading models…");
    expect(within(list).getByRole("button", { name: "Auto" })).toBeEnabled();
    await user.click(
      within(list).getByRole("button", { name: "Back to accounts" }),
    );
    const back = screen.getByRole("group", { name: "Accounts for this chat" });
    expect(
      within(back).getByRole("button", { name: "Work · Codex" }),
    ).toHaveFocus();
    expect(
      within(back).getByRole("button", { name: "Default" }),
    ).toHaveAttribute("aria-pressed", "true");
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("group", { name: "Accounts for this chat" }),
    ).not.toBeInTheDocument();
    expect(trigger()).toHaveFocus();

    list = await modelsOf(user, "Work · Codex", "Work");
    await user.keyboard("{Escape}");
    expect(list).not.toBeInTheDocument();
    expect(trigger()).toHaveFocus();
    expect(trigger()).toHaveAttribute("aria-expanded", "false");

    list = await modelsOf(user, "Work · Codex", "Work");
    const message = screen.getByRole("textbox", { name: "Message" });
    await user.click(message);
    expect(list).not.toBeInTheDocument();
    expect(message).toHaveFocus();

    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Home · Fake Dusk",
    );
    expect(note()).not.toBeInTheDocument();
    await say(user, "unchanged");
    expect(send.mock.lastCall).toEqual([11n, "unchanged"]);
    // Home's own models are still the ones the chat uses.
    expect(
      await within(
        await modelsOf(user, "Home · Claude Code", "Home"),
      ).findByRole("button", { name: "Fake Dawn" }),
    ).toBeEnabled();
    expect(server.saves).toEqual([]);
  });

  it("Default ends the whole pick, effort and Fast mode too, and none comes back", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4, "fake-claude-dawn", { effort: "low" })],
      },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dawn");
    await pick(user, "Home · Claude Code", "Fake Dusk");
    await effort(user, max);
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    await say(user, "all");
    expect(send.mock.lastCall).toEqual([
      11n,
      "all",
      {
        provider: "claude",
        model: "fake-claude-dusk",
        accountId: 4,
        effort: "max",
        fast: true,
      },
    ]);

    await reset(user);
    expect(await chosen("Home · Fake Dawn")).toHaveFocus();
    expect(note()).not.toBeInTheDocument();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${low} effort`,
    );
    expect(fast()).not.toBeInTheDocument();
    await say(user, "saved");
    expect(send.mock.lastCall).toEqual([11n, "saved"]);

    // Picking Dusk again starts over: saved Low, Fast off.
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    await say(user, "fresh");
    expect(send.mock.lastCall).toEqual([
      11n,
      "fresh",
      {
        provider: "claude",
        model: "fake-claude-dusk",
        accountId: 4,
        effort: "low",
      },
    ]);
    expect(server.saves).toEqual([]);
  });

  it("follows Settings by default, and ends a pick once another account answers", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [{ bot_id: 1, steps: [step("claude", 4)] }];
    const { rerender } = render(<Harness send={send} />);

    await chosen("Home · Auto");
    // Settings changed the saved model on another device.
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    rerender(<Harness revision={1n} send={send} />);
    expect(await chosen("Home · Fake Dawn")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();

    // A pinned pick outlives a new saved model of the same answering account.
    await pick(user, "Work · Codex", "Fake Alpha");
    await chosen("Work · Fake Alpha");
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    rerender(<Harness revision={2n} send={send} />);
    await act(() => Promise.resolve());
    await waitFor(() => {
      expect(server.loads).toBe(3);
    });
    expect(await chosen("Work · Fake Alpha")).toBeEnabled();
    await say(user, "still");
    expect(send.mock.lastCall).toEqual([
      11n,
      "still",
      { provider: "codex", model: "fake-codex-alpha", accountId: 3 },
    ]);

    // Settings moved the bot to Work: the pick ends for good.
    server.bots = [{ bot_id: 1, steps: [step("codex", 3)] }];
    rerender(<Harness revision={3n} send={send} />);
    expect(await chosen("Work · Auto")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "work");
    expect(send.mock.lastCall).toEqual([11n, "work"]);

    // Moving back does not bring it back.
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    rerender(<Harness revision={4n} send={send} />);
    expect(await chosen("Home · Fake Dusk")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "home");
    expect(send.mock.lastCall).toEqual([11n, "home"]);
    expect(server.saves).toEqual([]);
  });

  it("keeps a pinned account that signs out failing closed, and ends the pick once it is removed", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [{ bot_id: 1, steps: [step("claude", 4)] }];
    const { rerender } = render(<Harness send={send} />);

    await chosen("Home · Auto");
    await pick(user, "Work · Codex", "Fake Beta");
    await chosen("Work · Fake Beta");

    // Signed out: its messages still name Work, never another account.
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex", "signed_out"),
    ];
    rerender(<Harness revision={1n} send={send} />);
    expect(await chosen("Work · fake-codex-beta")).toBeEnabled();
    expect(note()).toBeInTheDocument();
    await say(user, "pinned");
    expect(send.mock.lastCall).toEqual([
      11n,
      "pinned",
      { provider: "codex", model: "fake-codex-beta", accountId: 3 },
    ]);

    // Removed: the chat follows Settings again.
    server.accounts = [account(4, "Home", "claude")];
    rerender(<Harness revision={2n} send={send} />);
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "gone");
    expect(send.mock.lastCall).toEqual([11n, "gone"]);

    // Adding it back does not revive the pick.
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    rerender(<Harness revision={3n} send={send} />);
    await waitFor(() => {
      expect(server.loads).toBe(4);
    });
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    expect(server.saves).toEqual([]);
  });

  it("ends a pick once the answering account signs out, and pins a fallback's effort to it", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Claude 1", "claude"),
    ];
    server.models.set(6, [
      {
        id: "fake-six-only",
        label: "Six Only",
        efforts: [],
        fast: false,
        default: true,
      },
    ]);
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4), step("claude", 6)] },
    ];
    const { rerender } = render(<Harness send={send} />);

    await chosen("Home · Auto");
    await pick(user, "Home · Claude Code", "Fake Dusk");
    await chosen("Home · Fake Dusk");

    // Home signed out; Claude 1 answers for now, from its own defaults.
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(6, "Claude 1", "claude"),
    ];
    rerender(<Harness revision={1n} send={send} />);
    expect(await chosen("Claude 1 · Auto")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "fallback");
    expect(send.mock.lastCall).toEqual([11n, "fallback"]);

    // An effort for the fallback names it: the saved step's own override
    // would reach Home's step, not Claude 1's.
    await effort(user, "Auto");
    expect(note()).toBeInTheDocument();
    await say(user, "auto");
    expect(send.mock.lastCall).toEqual([
      11n,
      "auto",
      { provider: "claude", model: "", accountId: 6 },
    ]);

    // Home is back: its default answers again, the pick is gone.
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Claude 1", "claude"),
    ];
    rerender(<Harness revision={2n} send={send} />);
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(note()).not.toBeInTheDocument();
    await say(user, "home");
    expect(send.mock.lastCall).toEqual([11n, "home"]);
    expect(server.saves).toEqual([]);
  });

  it("changes only the effort, keeping the saved model, and carries it within the account", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4, "fake-claude-dawn", { effort: "low" })],
      },
    ];
    render(<Harness send={send} />);

    expect(
      await screen.findByRole("button", { name: /^Effort for this chat\b/ }),
    ).toHaveAccessibleName(`Effort for this chat ${low} effort`);
    expect(note()).not.toBeInTheDocument();
    await chosen("Home · Fake Dawn");
    // The levels are the saved model's, as its CLI reports them.
    await waitFor(async () => {
      expect(await levels(user)).toEqual([
        "Default",
        "Auto",
        low,
        medium,
        deep,
      ]);
    });

    await effort(user, medium);
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${medium} effort`,
    );
    expect(screen.getAllByText("This chat only")).toHaveLength(1);
    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Home · Fake Dawn",
    );
    await say(user, "medium");
    expect(send.mock.lastCall).toEqual([
      11n,
      "medium",
      {
        provider: "claude",
        model: "",
        useSavedModel: true,
        effort: "medium",
      },
    ]);

    // Default in the accounts ends an effort-only change too.
    await reset(user);
    expect(await chosen("Home · Fake Dawn")).toHaveFocus();
    expect(note()).not.toBeInTheDocument();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${low} effort`,
    );
    await say(user, "reset");
    expect(send.mock.lastCall).toEqual([11n, "reset"]);

    // Auto is an explicit pick: the CLI's own default for this chat.
    await effort(user, "Auto");
    await say(user, "auto");
    expect(send.mock.lastCall).toEqual([
      11n,
      "auto",
      { provider: "claude", model: "", useSavedModel: true, effort: "" },
    ]);

    // A model of the same account keeps the chat's effort; one note
    // covers both.
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(screen.getAllByText("This chat only")).toHaveLength(1);
    expect(effortButton()).toHaveAccessibleName(/Auto/);
    await say(user, "dusk");
    expect(send.mock.lastCall).toEqual([
      11n,
      "dusk",
      { provider: "claude", model: "fake-claude-dusk", accountId: 4 },
    ]);
    // Its levels are its own.
    expect(await levels(user)).toEqual(["Default", "Auto", low, max]);

    // Default effort follows the saved one, which this model lists: it is
    // spelled out, as the pinned account runs only what is sent.
    await effort(user, "Default");
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${low} effort`,
    );
    await say(user, "saved effort");
    expect(send.mock.lastCall).toEqual([
      11n,
      "saved effort",
      {
        provider: "claude",
        model: "fake-claude-dusk",
        accountId: 4,
        effort: "low",
      },
    ]);

    // Max does not fit the saved model: picking it again names its saved Low.
    await effort(user, max);
    await pick(user, "Home · Claude Code", "Fake Dawn");
    expect(await chosen("Home · Fake Dawn")).toHaveFocus();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${low} effort`,
    );
    await say(user, "dawn");
    expect(send.mock.lastCall).toEqual([
      11n,
      "dawn",
      {
        provider: "claude",
        model: "fake-claude-dawn",
        accountId: 4,
        effort: "low",
      },
    ]);

    await reset(user);
    expect(note()).not.toBeInTheDocument();
    await say(user, "saved");
    expect(send.mock.lastCall).toEqual([11n, "saved"]);
    expect(server.saves).toEqual([]);
  });

  it("never keeps a level the picked model lacks", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(3, "Work", "codex")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("codex", 3, "fake-codex-beta", { effort: "zesty" })],
      },
    ];
    render(<Harness send={send} />);

    // Alpha has no Zesty, so the saved level cannot follow it.
    await chosen("Work · Fake Beta");
    await pick(user, "Work · Codex", "Fake Alpha");
    expect(effortButton()).toHaveAccessibleName(/Auto/);
    await say(user, "plain");
    expect(send.mock.lastCall).toEqual([
      11n,
      "plain",
      { provider: "codex", model: "fake-codex-alpha", accountId: 3 },
    ]);

    await effort(user, high);
    await say(user, "high");
    expect(send.mock.lastCall).toEqual([
      11n,
      "high",
      {
        provider: "codex",
        model: "fake-codex-alpha",
        accountId: 3,
        effort: "high",
      },
    ]);
    // Beta has no High: back to its saved level, never High.
    await pick(user, "Work · Codex", "Fake Beta");
    expect(effortButton()).not.toHaveAccessibleName(new RegExp(high, "u"));
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${effortLabel("zesty")} effort`,
    );
    await say(user, "back");
    expect(send.mock.lastCall).toEqual([
      11n,
      "back",
      {
        provider: "codex",
        model: "fake-codex-beta",
        accountId: 3,
        effort: "zesty",
      },
    ]);
  });

  it("closes the effort choices around the draft, keeping it and the pick", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("claude", 4, "fake-claude-dawn", { effort: "low" })],
      },
    ];
    render(<Harness send={send} />);

    await chosen("Home · Fake Dawn");
    const message = screen.getByRole("textbox", { name: "Message" });
    await user.type(message, "half a thought");

    // A pick closes the choices and returns to their button.
    await waitFor(async () => {
      await effort(user, medium);
    });
    expect(
      screen.queryByRole("group", { name: "Effort for this chat" }),
    ).not.toBeInTheDocument();
    expect(effortButton()).toHaveFocus();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${medium} effort`,
    );

    // A click back into the draft closes them and leaves the caret there.
    const open = await efforts(user);
    expect(effortButton()).toHaveAttribute("aria-expanded", "true");
    await user.click(message);
    expect(open).not.toBeInTheDocument();
    expect(effortButton()).toHaveAttribute("aria-expanded", "false");
    expect(message).toHaveFocus();
    await user.keyboard(" more");
    expect(message).toHaveValue("half a thought more");

    // Escape from a choice picks nothing and returns to the button.
    const choices = await efforts(user);
    act(() => {
      within(choices).getByRole("button", { name: low }).focus();
    });
    await user.keyboard("{Escape}");
    expect(choices).not.toBeInTheDocument();
    expect(effortButton()).toHaveFocus();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${medium} effort`,
    );

    // Focus moving to the draft closes them without taking it back.
    const again = await efforts(user);
    expect(within(again).getByRole("button", { name: medium })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(within(again).getByRole("button", { name: low })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    act(() => {
      message.focus();
    });
    expect(again).not.toBeInTheDocument();
    expect(message).toHaveFocus();

    // The account and model list closes around the draft the same way.
    await accounts(user);
    act(() => {
      message.focus();
    });
    expect(
      screen.queryByRole("group", { name: "Accounts for this chat" }),
    ).not.toBeInTheDocument();
    expect(message).toHaveValue("half a thought more");

    await user.keyboard("{Enter}");
    expect(send.mock.lastCall).toEqual([
      11n,
      "half a thought more",
      {
        provider: "claude",
        model: "",
        useSavedModel: true,
        effort: "medium",
      },
    ]);
    expect(message).toHaveValue("");
    expect(server.saves).toEqual([]);
  });

  it("turns Fast mode on or off for this chat only while the model has it", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(3, "Work", "codex")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("codex", 3, "fake-codex-beta", { fast: true })],
      },
    ];
    render(<Harness send={send} />);

    const toggle = await screen.findByRole("button", {
      name: "Fast mode for this chat",
    });
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    await say(user, "saved");
    expect(send.mock.lastCall).toEqual([11n, "saved"]);

    await user.click(toggle);
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    expect(screen.getAllByText("This chat only")).toHaveLength(1);
    await say(user, "off");
    expect(send.mock.lastCall).toEqual([
      11n,
      "off",
      { provider: "codex", model: "", useSavedModel: true, fast: false },
    ]);

    // Pressing it again follows the saved setting.
    await user.click(toggle);
    expect(fast()).toHaveAttribute("aria-pressed", "true");
    expect(note()).not.toBeInTheDocument();
    await say(user, "again");
    expect(send.mock.lastCall).toEqual([11n, "again"]);

    // Default in the accounts ends a Fast-only change too.
    await user.click(toggle);
    expect(note()).toBeInTheDocument();
    await reset(user);
    expect(await chosen("Work · Fake Beta")).toHaveFocus();
    expect(fast()).toHaveAttribute("aria-pressed", "true");
    expect(note()).not.toBeInTheDocument();
    await say(user, "reset");
    expect(send.mock.lastCall).toEqual([11n, "reset"]);

    // A model without Fast mode has no toggle; its account runs it off.
    await user.click(toggle);
    await pick(user, "Work · Codex", "Fake Alpha");
    expect(fast()).not.toBeInTheDocument();
    await say(user, "slow");
    expect(send.mock.lastCall).toEqual([
      11n,
      "slow",
      { provider: "codex", model: "fake-codex-alpha", accountId: 3 },
    ]);

    // The saved model on its own account brings the saved Fast mode along,
    // spelled out.
    await pick(user, "Work · Codex", "Fake Beta");
    expect(fast()).toHaveAttribute("aria-pressed", "true");
    await say(user, "beta");
    expect(send.mock.lastCall).toEqual([
      11n,
      "beta",
      {
        provider: "codex",
        model: "fake-codex-beta",
        accountId: 3,
        fast: true,
      },
    ]);
    expect(server.saves).toEqual([]);
  });

  it("never turns Fast mode on again for a model without it", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    const { rerender } = render(<Harness send={send} />);

    await chosen("Home · Fake Dawn");
    expect(fast()).not.toBeInTheDocument();
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    await say(user, "fast");
    expect(send.mock.lastCall).toEqual([
      11n,
      "fast",
      {
        provider: "claude",
        model: "fake-claude-dusk",
        accountId: 4,
        fast: true,
      },
    ]);
    await pick(user, "Home · Claude Code", "Fake Noon");
    expect(fast()).not.toBeInTheDocument();
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    await say(user, "dusk");
    expect(send.mock.lastCall).toEqual([
      11n,
      "dusk",
      { provider: "claude", model: "fake-claude-dusk", accountId: 4 },
    ]);

    // Fast for the saved model ends once Settings moves it to one without.
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    rerender(<Harness revision={1n} send={send} />);
    await waitFor(() => {
      expect(server.loads).toBe(2);
    });
    await reset(user);
    expect(await chosen("Home · Fake Dusk")).toHaveFocus();
    expect(note()).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    await say(user, "saved fast");
    expect(send.mock.lastCall).toEqual([
      11n,
      "saved fast",
      { provider: "claude", model: "", useSavedModel: true, fast: true },
    ]);
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    rerender(<Harness revision={2n} send={send} />);
    await chosen("Home · Fake Dawn");
    expect(fast()).not.toBeInTheDocument();
    expect(note()).not.toBeInTheDocument();
    await say(user, "dawn");
    expect(send.mock.lastCall).toEqual([11n, "dawn"]);
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
    ];
    rerender(<Harness revision={3n} send={send} />);
    await chosen("Home · Fake Dusk");
    expect(fast()).toHaveAttribute("aria-pressed", "false");
    await say(user, "dusk again");
    expect(send.mock.lastCall).toEqual([11n, "dusk again"]);
  });

  it("offers the saved model and Auto, and claims nothing more, while the models are unavailable", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.models.set(4, null);
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-saved-model")] },
    ];
    render(<Harness send={send} />);

    await chosen("Home · fake-saved-model");
    const list = await modelsOf(user, "Home · Claude Code", "Home");
    await waitFor(() => {
      expect(list).toHaveTextContent("Model list unavailable");
    });
    expect(within(list).getAllByRole("button")).toHaveLength(3);
    expect(
      within(list).getByRole("button", { name: "Back to accounts" }),
    ).toBeEnabled();
    expect(within(list).getByRole("button", { name: "Auto" })).toBeEnabled();
    expect(
      within(list).getByRole("button", { name: "fake-saved-model" }),
    ).toBeEnabled();
    expect(server.catalogs).toContain(4);
    await user.keyboard("{Escape}");

    // No level or Fast mode is offered for a model nothing was said about.
    expect(fast()).not.toBeInTheDocument();
    expect(
      within(await efforts(user))
        .getAllByRole("button")
        .map((choice) => choice.textContent),
    ).toEqual(["Default", "Auto"]);
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("group", { name: "Effort for this chat" }),
    ).not.toBeInTheDocument();
    expect(effortButton()).toHaveFocus();

    await say(user, "saved");
    expect(send.mock.lastCall).toEqual([11n, "saved"]);
    await pick(user, "Home · Claude Code", "Auto");
    await say(user, "auto");
    expect(send.mock.lastCall).toEqual([
      11n,
      "auto",
      { provider: "claude", model: "", accountId: 4 },
    ]);
    await pick(user, "Home · Claude Code", "fake-saved-model");
    expect(await chosen("Home · fake-saved-model")).toHaveFocus();
    await say(user, "custom");
    expect(send.mock.lastCall).toEqual([
      11n,
      "custom",
      { provider: "claude", model: "fake-saved-model", accountId: 4 },
    ]);
    expect(server.saves).toEqual([]);
  });

  /** Work, checked by a reply at `checked` while signed in as `user`. */
  function checkedWork(checked: number, user: string | null): FakeAccount {
    return {
      ...account(3, "Work", "codex"),
      last_check: checked,
      account_label: user,
    };
  }

  it("keeps the model, effort, and Fast mode in place while a reply's check asks for the models again", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [checkedWork(100, null)];
    server.bots = [{ bot_id: 1, steps: [step("codex", 3, "fake-codex-beta")] }];
    const { rerender } = render(<Harness send={send} />);
    await chosen("Work · Fake Beta");
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    const list = await modelsOf(user, "Work · Codex", "Work");
    const override = {
      provider: "codex",
      model: "",
      useSavedModel: true,
      fast: true,
    };

    // The reply also named the account's user for the first time.
    let answer: (reply: Response) => void = () => undefined;
    server.held.set(
      3,
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    server.accounts = [checkedWork(200, "me@example.com")];
    rerender(<Harness revision={1n} send={send} />);
    await waitFor(() => {
      expect(server.catalogs).toEqual([3, 3]);
    });
    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Work · Fake Beta",
    );
    expect(list).toBeInTheDocument();
    expect(list).not.toHaveTextContent("Loading models…");
    expect(
      within(list).getByRole("button", { name: "Fake Alpha" }),
    ).toBeEnabled();
    expect(fast()).toHaveAttribute("aria-pressed", "true");
    await user.keyboard("{Escape}");
    await say(user, "meanwhile");
    expect(send.mock.lastCall).toEqual([11n, "meanwhile", override]);

    // The new answer takes the place of the last one.
    answer(
      json(200, {
        models: [
          {
            id: "fake-codex-beta",
            label: "Fake Beta 2",
            efforts: [],
            fast: true,
            default: true,
          },
        ],
      }),
    );
    await chosen("Work · Fake Beta 2");
    expect(fast()).toHaveAttribute("aria-pressed", "true");

    // A check whose models cannot be read proves nothing: no Fast is sent.
    server.held.clear();
    server.models.set(3, null);
    server.accounts = [checkedWork(300, "me@example.com")];
    rerender(<Harness revision={2n} send={send} />);
    await chosen("Work · fake-codex-beta");
    expect(fast()).not.toBeInTheDocument();
    await say(user, "unavailable");
    expect(send.mock.lastCall).toEqual([11n, "unavailable"]);
  });

  it("offers nothing of the previous user's models once an account is someone else's", async () => {
    const user = userEvent.setup();
    server.accounts = [checkedWork(100, "me@example.com")];
    server.bots = [
      {
        bot_id: 1,
        steps: [step("codex", 3, "fake-codex-beta", { fast: true })],
      },
    ];
    const { rerender } = render(<Harness />);
    await chosen("Work · Fake Beta");
    expect(fast()).toBeInTheDocument();

    server.pending.add(3);
    server.accounts = [checkedWork(200, "you@example.com")];
    rerender(<Harness revision={1n} />);
    await chosen("Work · fake-codex-beta");
    expect(fast()).not.toBeInTheDocument();
    const list = await modelsOf(user, "Work · Codex", "Work");
    expect(list).toHaveTextContent("Loading models…");
    expect(
      within(list).queryByRole("button", { name: "Fake Alpha" }),
    ).not.toBeInTheDocument();
  });

  it("offers no model for a bot no account answers yet", async () => {
    server.accounts = [account(4, "Home", "claude")];
    render(<Harness />);

    await card();
    expectNoHeaderSwitch();
    expect(
      screen.queryByRole("button", { name: TRIGGER }),
    ).not.toBeInTheDocument();
    expect(fast()).not.toBeInTheDocument();
    // Nothing was routed to the signed-in account on the bot's behalf.
    expect(server.catalogs).toEqual([]);
    expect(server.saves).toEqual([]);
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
      "Bots can't answer until you connect an AI.",
    );
    await user.click(within(hint).getByRole("button", { name: "Not now" }));
    expect(
      screen.queryByRole("region", { name: "Getting started" }),
    ).not.toBeInTheDocument();
    unmount();

    server.accounts = [account(3, "Work", "codex")];
    server.bots = [{ bot_id: 1, steps: [step("codex", 3)] }];
    render(<Harness />);
    await chosen("Work · Auto");
    expect(
      screen.queryByRole("region", { name: "Getting started" }),
    ).not.toBeInTheDocument();
  });
});

describe("AI choice rules", () => {
  /** A bot's step before any account answers it. */
  const AUTO: AiStep = { provider: null, accountId: null, model: "" };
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
      make(2, "New", "claude"),
      make(1, "Old", "claude", "signed_out"),
      make(3, "Work", "codex"),
    ];
    const all: BotAi = {
      botId: 1,
      steps: [{ provider: "claude", accountId: null, model: "" }],
    };
    expect(answering(state(accounts), all)?.id).toBe(2);
    expect(
      answering(state(accounts), {
        botId: 1,
        steps: [
          { provider: "claude", accountId: 9, model: "" },
          { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
          { provider: "codex", accountId: 3, model: "" },
        ],
      })?.id,
    ).toBe(3);
    expect(answering(state(accounts), { botId: 1, steps: [AUTO] })).toBeNull();
  });

  it("keeps effort and Fast mode within their provider on a switch", () => {
    const accounts = [
      make(1, "A", "claude"),
      make(2, "B", "claude"),
      make(3, "C", "codex"),
    ];
    const [, b, c] = accounts;
    if (b === undefined || c === undefined) throw new Error("fixture");
    const all: BotAi = {
      botId: 1,
      steps: [
        {
          provider: "claude",
          accountId: null,
          model: "fake-claude-dusk",
          effort: "max",
          fast: true,
        },
      ],
    };
    // Spelled-out steps keep the whole step; Codex starts plain.
    expect(switchTo(state(accounts), all, c)).toEqual({
      botId: 1,
      steps: [
        { provider: "codex", accountId: 3, model: "" },
        {
          provider: "claude",
          accountId: 1,
          model: "fake-claude-dusk",
          effort: "max",
          fast: true,
        },
        {
          provider: "claude",
          accountId: 2,
          model: "fake-claude-dusk",
          effort: "max",
          fast: true,
        },
      ],
    });
    // A new account of the same provider copies the first step's choices.
    expect(
      switchTo(
        state(accounts),
        {
          botId: 1,
          steps: [
            {
              provider: "claude",
              accountId: 1,
              model: "fake-claude-dusk",
              effort: "low",
            },
          ],
        },
        b,
      ),
    ).toEqual({
      botId: 1,
      steps: [
        {
          provider: "claude",
          accountId: 2,
          model: "fake-claude-dusk",
          effort: "low",
        },
        {
          provider: "claude",
          accountId: 1,
          model: "fake-claude-dusk",
          effort: "low",
        },
      ],
    });
  });

  it("puts the picked account first and keeps every configured step", () => {
    const accounts = [
      make(2, "B", "claude"),
      make(1, "A", "claude"),
      make(3, "C", "codex"),
    ];
    const [b, , c] = accounts;
    if (b === undefined || c === undefined) throw new Error("fixture");
    const all: BotAi = {
      botId: 1,
      steps: [
        { provider: "claude", accountId: null, model: "fake-claude-dusk" },
      ],
    };
    // Every account of the provider is spelled out, oldest first.
    expect(switchTo(state(accounts), all, b)).toEqual({
      botId: 1,
      steps: [
        { provider: "claude", accountId: 2, model: "fake-claude-dusk" },
        { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
      ],
    });
    // Another provider starts with Auto in front of them.
    expect(switchTo(state(accounts), all, c)).toEqual({
      botId: 1,
      steps: [
        { provider: "codex", accountId: 3, model: "" },
        { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
        { provider: "claude", accountId: 2, model: "fake-claude-dusk" },
      ],
    });
    // A new account of the same provider keeps the first model.
    expect(
      switchTo(
        state(accounts),
        {
          botId: 1,
          steps: [
            { provider: "claude", accountId: 1, model: "fake-claude-noon" },
          ],
        },
        b,
      ),
    ).toEqual({
      botId: 1,
      steps: [
        { provider: "claude", accountId: 2, model: "fake-claude-noon" },
        { provider: "claude", accountId: 1, model: "fake-claude-noon" },
      ],
    });
    // An account listed twice moves its first step only, with its model.
    const mixed: BotAi = {
      botId: 1,
      steps: [
        { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
        { provider: "codex", accountId: 3, model: "fake-codex-alpha" },
        { provider: "claude", accountId: 2, model: "" },
        { provider: "codex", accountId: 3, model: "fake-codex-beta" },
      ],
    };
    expect(switchTo(state(accounts), mixed, c)).toEqual({
      botId: 1,
      steps: [
        { provider: "codex", accountId: 3, model: "fake-codex-alpha" },
        { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
        { provider: "claude", accountId: 2, model: "" },
        { provider: "codex", accountId: 3, model: "fake-codex-beta" },
      ],
    });
    // The account that answers already changes nothing.
    expect(
      switchTo(
        state(accounts),
        {
          botId: 1,
          steps: [
            { provider: "claude", accountId: 2, model: "" },
            { provider: "codex", accountId: 3, model: "" },
          ],
        },
        b,
      ),
    ).toBeNull();
    // The unbound Auto step gives way to the picked account.
    expect(switchTo(state(accounts), { botId: 1, steps: [AUTO] }, b)).toEqual({
      botId: 1,
      steps: [{ provider: "claude", accountId: 2, model: "" }],
    });
  });
});

describe("model order on the wire", () => {
  it("reads and saves the steps in order", async () => {
    server.accounts = [
      account(3, "Work", "codex"),
      account(4, "Home", "claude"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: [
          step("codex", 3, "fake-codex-alpha"),
          step("claude", 4, "fake-claude-dusk"),
          step("codex", 3, "fake-codex-beta"),
        ],
      },
      { bot_id: 2, steps: [step("claude", null, "fake-claude-noon")] },
      { bot_id: 3, steps: [unbound()] },
    ];
    const { bots } = await getAi(KEY);
    expect(bots).toEqual([
      {
        botId: 1,
        steps: [
          { provider: "codex", accountId: 3, model: "fake-codex-alpha" },
          { provider: "claude", accountId: 4, model: "fake-claude-dusk" },
          { provider: "codex", accountId: 3, model: "fake-codex-beta" },
        ],
      },
      {
        botId: 2,
        steps: [
          { provider: "claude", accountId: null, model: "fake-claude-noon" },
        ],
      },
      {
        botId: 3,
        steps: [{ provider: null, accountId: null, model: "" }],
      },
    ]);

    const [first] = bots;
    if (first === undefined) throw new Error("fixture");
    await saveBotAi(KEY, { ...first, steps: first.steps.toReversed() });
    expect(server.saves).toEqual([
      {
        bot_id: 1,
        steps: [
          step("codex", 3, "fake-codex-beta"),
          step("claude", 4, "fake-claude-dusk"),
          step("codex", 3, "fake-codex-alpha"),
        ],
      },
    ]);
  });

  it("refuses orders the engine never sends", async () => {
    for (const steps of [
      [],
      [step("codex", 3), step("codex", 3)],
      [step("codex", null), step("claude", 4)],
      [step("codex", 3, "a b")],
      [{ ...step("codex", 3), provider: "echo" }],
      // The unbound step stands alone, bare, and with no account.
      [unbound(), step("claude", 4)],
      [{ ...unbound(), account_id: 3 }],
      [{ ...unbound(), model: "fake-claude-dawn" }],
      [{ ...unbound(), effort: "low" }],
      [{ ...unbound(), fast: true }],
    ]) {
      server.bots = [{ bot_id: 1, steps: steps as FakeStep[] }];
      await expect(getAi(KEY)).rejects.toThrow();
    }
  });
});
