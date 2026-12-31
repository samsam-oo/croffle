import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Conversation } from "../chat/Conversation";
import { applyLocal } from "../chat/manageLocal";
import {
  primaryTree,
  type Bot,
  type ChatRoom,
  type Engine,
} from "../connection";
import type { Telemetry } from "../settings/useTelemetry";
import { Controls } from "../shell/Controls";
import { Workspace, useOpenChat } from "../shell/Workspace";
import { NO_NOTIFICATIONS } from "../../test/notifications";
import { clickInWebKit } from "../../test/select";
import { stubScreenshots } from "../../test/socket";
import { Button } from "../../ui";
import {
  MAX_STEPS,
  getAi,
  saveBotAi,
  type Account,
  type AiState,
  type AiStep,
  type BotAi,
} from "./api";
import { useAiState } from "./ChatAi";
import { chatBase, useChatModels } from "./ChatAiModel";
import { nextLabel } from "./connect";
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
const TELEMETRY: Telemetry = {
  state: null,
  saving: false,
  failed: false,
  choose: vi.fn(),
  answer: vi.fn(),
  refresh: vi.fn(),
};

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

/** The first default of a bot nothing answers, on the order the app shows. */
interface FakeSetup {
  bot_id: number;
  expected_steps: FakeStep[];
  default_model: { account_id: number; model: string };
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
  /** Loading the AI state fails. */
  unreadable: false,
  /** The answer to a load of the AI state, which the test gives later. */
  heldLoad: null as Promise<Response> | null,
  /** The changes of a bot's order that were stored, as they were sent. */
  saves: [] as unknown[],
  /** Every request to change a bot's order, also those not stored. */
  attempts: 0,
  /** Saving a bot's order fails, storing nothing. */
  refuse: false,
  /** Setting a first default gets no answer, stored or not. */
  silent: null as "lost" | "stored" | null,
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

/** No answer until the request's own time limit ends it. */
function unanswered(init: RequestInit): Promise<Response> {
  return new Promise((_resolve, reject) => {
    init.signal?.addEventListener("abort", () => {
      reject(new DOMException("timed out", "TimeoutError"));
    });
  });
}

/**
 * Sets a first default as the engine does, except that it does not spell out
 * a step for every account of a provider: how it merges is tested there.
 */
function setUp(
  body: FakeSetup,
  init: RequestInit,
): Response | Promise<Response> {
  if (server.silent === "lost") {
    return unanswered(init);
  }
  const { account_id: accountId, model } = body.default_model;
  const picked = server.accounts.find((entry) => entry.id === accountId);
  const saved = server.bots.find((entry) => entry.bot_id === body.bot_id);
  if (picked === undefined || saved === undefined) {
    return json(400, { error: "invalid" });
  }
  const answered = saved.steps.some((entry) =>
    server.accounts.some(
      (candidate) =>
        candidate.status === "signed_in" &&
        candidate.provider === entry.provider &&
        (entry.account_id === null || candidate.id === entry.account_id),
    ),
  );
  if (
    picked.status !== "signed_in" ||
    answered ||
    JSON.stringify(saved.steps) !== JSON.stringify(body.expected_steps)
  ) {
    return json(409, { error: "conflict" });
  }
  const steps = [
    step(picked.provider, accountId, model),
    ...saved.steps.filter((entry) => entry.account_id !== null),
  ];
  server.saves.push(body);
  server.bots = server.bots.map((entry) =>
    entry === saved ? { ...entry, steps } : entry,
  );
  return server.silent === "stored"
    ? unanswered(init)
    : json(200, { ok: true, steps });
}

function handle(path: string, init: RequestInit): Response | Promise<Response> {
  if (new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`) {
    return json(401, { error: "unauthorized" });
  }
  const method = init.method ?? "GET";
  if (method === "GET" && path === "/api/chat/auto-organize") {
    return json(200, { enabled: true });
  }
  if (method === "GET" && path === "/api/ai") {
    server.loads += 1;
    if (server.unreadable) {
      return json(503, { error: "unavailable" });
    }
    return (
      server.heldLoad ??
      json(200, { accounts: server.accounts, bots: server.bots })
    );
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
    server.attempts += 1;
    if (server.refuse) {
      return json(503, { error: "unavailable" });
    }
    const body = JSON.parse(init.body) as FakeBot | FakeSetup;
    if ("default_model" in body) {
      return setUp(body, init);
    }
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
  stubScreenshots();
  server.accounts = [];
  server.bots = [{ bot_id: 1, steps: [unbound()] }];
  server.loads = 0;
  server.unreadable = false;
  server.heldLoad = null;
  server.saves = [];
  server.attempts = 0;
  server.refuse = false;
  server.silent = null;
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
    defaultBrowser: false,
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

/** The workspace with the real Settings behind its controls. */
function Harness({
  revision = 0n,
  bots = [HELPER],
  send,
  changeTree,
}: {
  readonly revision?: bigint;
  readonly bots?: readonly Bot[];
  readonly send?: Engine["send"];
  /** With it a new chat can be started. */
  readonly changeTree?: NonNullable<Engine["changeTree"]>;
}) {
  const ai = useAiState(KEY, true, revision, 0n, bots);
  const base = engine();
  // Every bot's General chat was used, so the list shows it.
  const tree = primaryTree(bots);
  const chats = tree.chats.map((chat) => ({ ...chat, activity: 1 }));
  const shown: Engine = {
    ...base,
    bots,
    send: send ?? base.send,
    tree: { ...tree, chats },
    ...(changeTree === undefined ? {} : { changeTree }),
  };
  const chat = useOpenChat(shown);
  return (
    <Workspace
      engine={shown}
      offer={OFFER}
      ai={ai}
      chat={chat}
      prompt={null}
      controls={(botId) => (
        <Controls
          engine={shown}
          telemetry={TELEMETRY}
          notifications={NO_NOTIFICATIONS}
          aiRevision={revision}
          approvalsRevision={0n}
          askingRevision={0n}
          learningRevision={0n}
          imagesRevision={0n}
          permissionsRevision={0n}
          mcpRevision={0n}
          integrationsRevision={0n}
          channelsRevision={0n}
          botId={botId}
          onAccountsChanged={() => {
            void ai.reload();
          }}
          theme={{
            theme: "light",
            choice: "light",
            toggleTheme: vi.fn(),
            chooseTheme: vi.fn(),
          }}
        />
      )}
    />
  );
}

/** In the picker's place while no signed-in account answers the bot. */
const SELECT_MODEL = "Select model";
const SIGN_IN = "Sign in to AI in Settings";

/** Opens the dialog that sets the bot's default. */
async function openSelectModel(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: SELECT_MODEL }));
  const opened = await screen.findByRole("dialog", { name: SELECT_MODEL });
  expect(opened.contains(document.activeElement)).toBe(true);
  return opened;
}

/** The radio for `model` among those of `account` ("Work (Codex)"). */
function modelRadio(opened: HTMLElement, account: string, model: string) {
  return within(
    within(opened).getByRole("group", { name: account }),
  ).findByRole("radio", { name: model });
}

/** Chooses `model` of `account`, once its CLI reported it; saves nothing. */
async function chooseModel(
  user: UserEvent,
  opened: HTMLElement,
  account: string,
  model: string,
) {
  const radio = await modelRadio(opened, account, model);
  await user.click(radio);
  expect(radio).toBeChecked();
}

function setDefault(opened: HTMLElement) {
  return within(opened).getByRole("button", { name: "Set default" });
}

/**
 * Requests with a time limit reach it when the returned function is called,
 * not by the clock.
 */
function holdTimeLimits() {
  const limits: AbortController[] = [];
  vi.spyOn(AbortSignal, "timeout").mockImplementation(() => {
    const limit = new AbortController();
    limits.push(limit);
    return limit.signal;
  });
  return () => {
    act(() => {
      for (const limit of limits) limit.abort();
    });
  };
}

async function selectModelClosed() {
  await waitFor(() => {
    expect(
      screen.queryByRole("dialog", { name: SELECT_MODEL }),
    ).not.toBeInTheDocument();
  });
}

/** The page `name` of the open Settings. */
async function settingsPage(name: string) {
  const settings = await screen.findByRole("region", { name: "Settings" });
  return within(settings).findByRole("region", { name });
}

async function closeSettings(user: UserEvent) {
  const settings = screen.getByRole("region", { name: "Settings" });
  await user.click(within(settings).getByRole("button", { name: "Close" }));
}

function log() {
  return screen.getByRole("log", { name: "Conversation with Helper" });
}

/** Opens `bot`'s own chat from the explorer, which goes by its name. */
async function openGeneral(user: UserEvent, bot: string) {
  const explorer = screen.getByRole("navigation", { name: "Chats" });
  await user.click(
    within(explorer).getByRole("button", {
      name: new RegExp(`^${bot}(?:,|$)`),
    }),
  );
}

/** The one control of the chat that picks account and model. */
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

describe("the shortcut to choose a model", () => {
  const press = (user: UserEvent) =>
    user.keyboard("{Control>}{Shift>}M{/Shift}{/Control}");

  it("opens and closes the choices as their button does", async () => {
    const user = userEvent.setup();
    server.accounts = [account(5, "Work", "codex")];
    server.bots = [{ bot_id: 1, steps: [step("codex", 5)] }];
    render(<Harness />);
    await waitFor(() => {
      expect(trigger()).toBeEnabled();
    });
    await user.click(screen.getByRole("textbox", { name: "Message" }));
    await press(user);
    expect(
      screen.getByRole("group", { name: "Accounts for this chat" }),
    ).toBeVisible();
    expect(trigger()).toHaveFocus();
    await press(user);
    expect(
      screen.queryByRole("group", { name: "Accounts for this chat" }),
    ).toBeNull();
  });

  it("opens Select model where that is shown", async () => {
    const user = userEvent.setup();
    server.accounts = [account(5, "Work", "codex")];
    render(<Harness />);
    const button = await screen.findByRole("button", { name: SELECT_MODEL });
    await user.click(screen.getByRole("textbox", { name: "Message" }));
    await press(user);
    expect(
      await screen.findByRole("dialog", { name: SELECT_MODEL }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    await selectModelClosed();
    expect(button).toHaveFocus();
  });
});

describe("without a model that answers", () => {
  /** Starts a new chat to Second, while Helper's chat was open. */
  async function draftToSecond(user: UserEvent, text: string) {
    const explorer = screen.getByRole("navigation", { name: "Chats" });
    await user.click(
      within(explorer).getByRole("button", { name: "New chat" }),
    );
    await user.type(screen.getByRole("textbox", { name: "Message" }), text);
    await user.click(screen.getByRole("button", { name: "To Helper" }));
    const picker = within(screen.getByRole("dialog", { name: "New chat" }));
    await user.click(
      picker.getByRole("checkbox", { name: "Helper", checked: true }),
    );
    await user.click(
      picker.getByRole("checkbox", { name: "Second", checked: false }),
    );
    await user.click(picker.getByRole("button", { name: "Write message" }));
  }

  it("sets the default model of the chat's own bot without leaving the chat", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(5, "Spare", "codex"),
      account(4, "Home", "claude"),
      account(6, "Left", "claude", "signed_out"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      { bot_id: 1, steps: [unbound()] },
      { bot_id: 2, steps: [unbound()] },
    ];
    render(<Harness bots={[HELPER, SECOND]} />);
    await openGeneral(user, "Second");
    const page = window.location.pathname;

    const opened = await openSelectModel(user);
    // Every signed-in account, oldest first, each with its own CLI's models.
    const groups = within(opened).getAllByRole("group");
    const expected = [
      ["Work (Codex)", ["Auto", "Fake Alpha", "Fake Beta"]],
      ["Home (Claude Code)", ["Auto", "Fake Dawn", "Fake Dusk", "Fake Noon"]],
      ["Spare (Codex)", ["Auto", "Fake Alpha", "Fake Beta"]],
    ] as const;
    expect(groups).toHaveLength(expected.length);
    for (const [index, [name, models]] of expected.entries()) {
      const group = within(opened).getByRole("group", { name });
      expect(group).toBe(groups[index]);
      await within(group).findByRole("radio", { name: models[1] });
      const radios = within(group).getAllByRole("radio");
      expect(radios).toHaveLength(models.length);
      for (const [place, model] of models.entries()) {
        expect(radios[place]).toHaveAccessibleName(model);
        // Nothing is chosen on the user's behalf.
        expect(radios[place]).not.toBeChecked();
      }
    }
    expect(setDefault(opened)).toBeDisabled();

    // One choice in all: of two accounts with the same model, the one meant.
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");
    await chooseModel(user, opened, "Spare (Codex)", "Fake Beta");
    expect(within(opened).getByRole("radio", { checked: true })).toBe(
      await modelRadio(opened, "Spare (Codex)", "Fake Beta"),
    );
    expect(server.attempts).toBe(0);
    await user.click(setDefault(opened));

    await selectModelClosed();
    expect(await chosen("Spare · Fake Beta")).toBeEnabled();
    expect(server.saves).toEqual([
      {
        bot_id: 2,
        expected_steps: [unbound()],
        default_model: { account_id: 5, model: "fake-codex-beta" },
      },
    ]);
    expect(window.location.pathname).toBe(page);
    // The other bot was left alone.
    await openGeneral(user, "Helper");
    expect(screen.getByRole("button", { name: SELECT_MODEL })).toBeEnabled();
  });

  it("saves nothing when cancelled, and starts over when opened again", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    render(<Harness />);
    await user.type(
      await screen.findByRole("textbox", { name: "Message" }),
      "hello",
    );

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Auto");
    await user.click(within(opened).getByRole("button", { name: "Cancel" }));
    await selectModelClosed();
    expect(screen.getByRole("button", { name: SELECT_MODEL })).toHaveFocus();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "hello",
    );
    const again = await openSelectModel(user);
    expect(setDefault(again)).toBeDisabled();
    expect(
      within(again).queryByRole("radio", { checked: true }),
    ).not.toBeInTheDocument();
    expect(server.attempts).toBe(0);
  });

  it("keeps the choice after a failed save, to try again with the same button", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    server.refuse = true;
    render(<Harness />);

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");
    await user.click(setDefault(opened));
    expect(await within(opened).findByRole("alert")).toBeVisible();
    expect(await modelRadio(opened, "Work (Codex)", "Fake Beta")).toBeChecked();
    expect(server.saves).toEqual([]);

    server.refuse = false;
    await user.click(setDefault(opened));
    await selectModelClosed();
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(server.attempts).toBe(2);
  });

  it("asks again only when told to after a save that got no answer", async () => {
    const user = userEvent.setup();
    const endWait = holdTimeLimits();
    server.accounts = [account(3, "Work", "codex")];
    server.silent = "lost";
    render(<Harness />);

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");
    await user.click(setDefault(opened));
    await waitFor(() => {
      expect(server.attempts).toBe(1);
    });
    // Nothing closes it while it waits for the answer.
    await user.keyboard("{Escape}");
    expect(opened).toHaveAttribute("data-state", "open");
    expect(
      within(opened).getByRole("button", { name: "Close" }),
    ).toBeDisabled();
    // One save at a time.
    await user.click(setDefault(opened));
    expect(server.attempts).toBe(1);
    expect(within(opened).queryByRole("alert")).not.toBeInTheDocument();

    const { loads } = server;
    endWait();
    // Whether it was stored is not known, and not claimed either way.
    expect(await within(opened).findByRole("alert")).toHaveTextContent(
      "did not confirm",
    );
    expect(await modelRadio(opened, "Work (Codex)", "Fake Beta")).toBeChecked();
    await waitFor(() => {
      expect(server.loads).toBeGreaterThan(loads);
    });
    expect(server.attempts).toBe(1);

    server.silent = null;
    await user.click(setDefault(opened));
    await selectModelClosed();
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(server.attempts).toBe(2);
  });

  it("finds a default that was saved although its answer was lost", async () => {
    const user = userEvent.setup();
    const endWait = holdTimeLimits();
    server.accounts = [account(3, "Work", "codex")];
    server.silent = "stored";
    render(<Harness />);

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");
    await user.click(setDefault(opened));
    await waitFor(() => {
      expect(server.saves).toHaveLength(1);
    });
    endWait();
    await selectModelClosed();
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(server.attempts).toBe(1);
  });

  it("shows the saved default although the AI state cannot be loaded again", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    render(<Harness />);

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");
    server.unreadable = true;
    const { loads } = server;
    await user.click(setDefault(opened));
    await selectModelClosed();
    await waitFor(() => {
      expect(server.loads).toBeGreaterThan(loads);
    });
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
  });

  it("keeps the saved default when an older AI state arrives after it", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    const { rerender } = render(<Harness />);
    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");

    // Read before the save, answered after it.
    const old = json(200, { accounts: server.accounts, bots: server.bots });
    const body = old.body;
    if (body === null) throw new Error("Missing stale AI fixture body");
    const getReader = body.getReader.bind(body);
    const consumed = Promise.withResolvers<undefined>();
    const read = vi.spyOn(body, "getReader").mockImplementation(() => {
      const reader = getReader();
      // Capture before the fixture releases the reader's lock.
      void reader.closed.then(() => {
        consumed.resolve(undefined);
      }, consumed.reject);
      return reader;
    });
    const { promise, resolve: answer } = Promise.withResolvers<Response>();
    server.heldLoad = promise;
    const { loads } = server;
    // The pushed settings revision starts the read; no polling timer does.
    rerender(<Harness revision={1n} />);
    await waitFor(() => {
      expect(server.loads).toBe(loads + 1);
    });

    // No newer load covers for it.
    server.heldLoad = null;
    server.unreadable = true;
    await user.click(setDefault(opened));
    await selectModelClosed();
    await chosen("Work · Fake Beta");
    answer(old);
    await waitFor(() => {
      expect(read).toHaveBeenCalled();
    });
    await act(async () => {
      await consumed.promise;
    });
    expect(trigger()).toHaveAccessibleName(
      "Account and model for this chat: Work · Fake Beta",
    );
  });

  it("never saves an account that signed out while it was chosen", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(3, "Work", "codex"),
      account(4, "Home", "claude"),
    ];
    render(<Harness />);
    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Auto");

    // Accounts sign out without an event: the refused save finds out.
    server.accounts = [
      account(3, "Work", "codex", "signed_out"),
      account(4, "Home", "claude"),
    ];
    await user.click(setDefault(opened));
    await waitFor(() => {
      expect(within(opened).getByRole("alert")).toHaveTextContent(
        "Work (Codex) is no longer signed in.",
      );
    });
    await user.click(setDefault(opened));
    expect(server.attempts).toBe(1);

    await chooseModel(user, opened, "Home (Claude Code)", "Auto");
    expect(within(opened).queryByRole("alert")).not.toBeInTheDocument();
    await user.click(setDefault(opened));
    await selectModelClosed();
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(server.saves).toEqual([
      {
        bot_id: 1,
        expected_steps: [unbound()],
        default_model: { account_id: 4, model: "" },
      },
    ]);
  });

  it("saves on the order another device left, once it is shown and asked again", async () => {
    const user = userEvent.setup();
    const old = [
      step("claude", 4, "fake-claude-dusk", { effort: "max", fast: true }),
    ];
    const changed = [...old, step("claude", 4)];
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(3, "Work", "codex"),
    ];
    server.bots = [{ bot_id: 1, steps: old }];
    render(<Harness />);
    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Beta");

    server.bots = [{ bot_id: 1, steps: changed }];
    server.accounts = [...server.accounts, account(8, "Spare", "codex")];
    await user.click(setDefault(opened));
    expect(await within(opened).findByRole("alert")).toHaveTextContent(
      "changed meanwhile",
    );
    // The new account shows that the changed state arrived.
    await within(opened).findByRole("group", { name: "Spare (Codex)" });
    expect(await modelRadio(opened, "Work (Codex)", "Fake Beta")).toBeChecked();
    expect(server.saves).toEqual([]);
    expect(server.attempts).toBe(1);

    await user.click(setDefault(opened));
    await selectModelClosed();
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(server.saves).toEqual([
      {
        bot_id: 1,
        expected_steps: changed,
        default_model: { account_id: 3, model: "fake-codex-beta" },
      },
    ]);
  });

  it("does not overwrite a working model saved elsewhere during setup", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    render(<Harness />);
    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Auto");
    server.bots = [{ bot_id: 1, steps: [step("codex", 3, "fake-codex-beta")] }];
    await user.click(setDefault(opened));
    await waitFor(() => {
      expect(within(opened).getByRole("alert")).toHaveTextContent(
        "Helper already has a working model.",
      );
    });
    // Trying again does not replace it either.
    await user.click(setDefault(opened));
    expect(server.attempts).toBe(1);
    await user.click(within(opened).getByRole("button", { name: "Cancel" }));
    await selectModelClosed();
    expect(await chosen("Work · Fake Beta")).toBeEnabled();
    expect(server.saves).toEqual([]);
  });

  it("says so instead of dropping a step when the order is full", async () => {
    const user = userEvent.setup();
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      {
        bot_id: 1,
        steps: Array.from({ length: MAX_STEPS }, (_, index) =>
          step("claude", 4, `fake-model-${String(index)}`),
        ),
      },
    ];
    render(<Harness />);

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Auto");
    await user.click(setDefault(opened));
    expect(await within(opened).findByRole("alert")).toHaveTextContent(
      String(MAX_STEPS),
    );
    expect(server.attempts).toBe(0);
  });

  it("opens AI Accounts when the bot's only account is signed out", async () => {
    const user = userEvent.setup();
    server.accounts = [account(4, "Home", "claude", "signed_out")];
    server.bots = [{ bot_id: 1, steps: [step("claude", 4)] }];
    render(<Harness />);

    await user.click(await screen.findByRole("button", { name: SIGN_IN }));
    expect(await settingsPage("AI Accounts")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/ai-accounts");
    await user.click(
      await screen.findByRole("button", { name: "Sign in Home" }),
    );
    expect(dialog.props).toMatchObject({ botId: 1, accountId: 4 });

    server.accounts = [account(4, "Home", "claude")];
    await finishSignIn();
    await closeSettings(user);
    expect(await chosen("Home · Auto")).toBeEnabled();
    expect(server.saves).toEqual([]);
  });

  it("signs in a first account for the bot a new chat is to, keeping its text", async () => {
    const user = userEvent.setup();
    server.bots = [
      { bot_id: 1, steps: [unbound()] },
      { bot_id: 2, steps: [unbound()] },
    ];
    render(<Harness bots={[HELPER, SECOND]} changeTree={vi.fn()} />);
    await draftToSecond(user, "hello");

    await user.click(await screen.findByRole("button", { name: SIGN_IN }));
    expect(await settingsPage("AI Accounts")).toBeVisible();
    expect(window.location.pathname).toBe("/settings/ai-accounts");
    await user.click(
      await screen.findByRole("button", { name: "Sign in with Claude" }),
    );
    // The engine connects the bot a first sign-in is for: not Helper.
    expect(dialog.props).toMatchObject({
      botId: 2,
      provider: "claude",
      label: "Claude 1",
    });

    server.accounts = [account(20, "Claude 1", "claude")];
    server.bots = [
      { bot_id: 1, steps: [unbound()] },
      { bot_id: 2, steps: [step("claude", null)] },
    ];
    await finishSignIn();
    await closeSettings(user);
    expect(await chosen("Claude 1 · Auto")).toBeEnabled();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "hello",
    );
  });

  it("sets the default of the bot a new chat is to, keeping its text", async () => {
    const user = userEvent.setup();
    server.accounts = [account(3, "Work", "codex")];
    server.bots = [
      { bot_id: 1, steps: [step("codex", 3)] },
      { bot_id: 2, steps: [unbound()] },
    ];
    render(<Harness bots={[HELPER, SECOND]} changeTree={vi.fn()} />);
    await draftToSecond(user, "hello");

    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Work (Codex)", "Fake Alpha");
    await user.click(setDefault(opened));
    expect(await chosen("Work · Fake Alpha")).toBeEnabled();
    expect(server.saves).toEqual([
      {
        bot_id: 2,
        expected_steps: [unbound()],
        default_model: { account_id: 3, model: "fake-codex-alpha" },
      },
    ]);
    expect(window.location.pathname).toBe("/chats/new");
    expect(window.location.search).toBe("?bots=2");
    expect(screen.getByRole("button", { name: "To Second" })).toBeEnabled();
    expect(screen.getByRole("textbox", { name: "Message" })).toHaveValue(
      "hello",
    );
  });
});

describe("accounts of the chat", () => {
  it("answers with a signed-in fallback instead of asking for a model", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude", "signed_out"),
      account(3, "Work", "codex"),
    ];
    server.bots = [{ bot_id: 1, steps: [step("claude", 4), step("codex", 3)] }];
    render(<Harness send={send} />);

    expect(await chosen("Work · Auto")).toBeEnabled();
    for (const name of [SELECT_MODEL, SIGN_IN]) {
      expect(screen.queryByRole("button", { name })).not.toBeInTheDocument();
    }
    // The signed-out account stays one step away, in the picker.
    expect(
      within(await accounts(user)).getByRole("button", {
        name: "Sign in Home again",
      }),
    ).toBeEnabled();
    await user.keyboard("{Escape}");
    await user.type(
      screen.getByRole("textbox", { name: "Message" }),
      "hello{Enter}",
    );
    expect(send.mock.lastCall).toEqual([11n, "hello"]);
    expect(server.saves).toEqual([]);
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

  it("vibrates for a new account pin or reset, not browsing or repeating the choice", async () => {
    const user = userEvent.setup();
    const vibrate = vi.fn();
    vi.stubGlobal("navigator", { maxTouchPoints: 1, vibrate });
    server.accounts = [
      account(4, "Home", "claude"),
      account(6, "Work", "claude"),
    ];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    render(<Harness />);

    await chosen("Home · Fake Dawn");
    await modelsOf(user, "Work · Claude Code", "Work");
    await user.keyboard("{Escape}");
    await reset(user);
    expect(vibrate).not.toHaveBeenCalled();

    // Pinning even the saved account and model changes how this chat answers.
    await pick(user, "Home · Claude Code", "Fake Dawn");
    expect(vibrate).toHaveBeenCalledOnce();
    await pick(user, "Home · Claude Code", "Fake Dawn");
    expect(vibrate).toHaveBeenCalledOnce();
    await pick(user, "Work · Claude Code", "Fake Dawn");
    expect(vibrate).toHaveBeenCalledTimes(2);
    await reset(user);
    expect(vibrate).toHaveBeenCalledTimes(3);
  });

  it("vibrates once per model, effort or Fast change in the chat", async () => {
    const user = userEvent.setup();
    const vibrate = vi.fn();
    vi.stubGlobal("navigator", { maxTouchPoints: 1, vibrate });
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    render(<Harness />);

    await chosen("Home · Fake Dawn");
    await pick(user, "Home · Claude Code", "Fake Dusk");
    expect(vibrate).toHaveBeenCalledOnce();
    await effort(user, max);
    expect(vibrate).toHaveBeenCalledTimes(2);
    await effort(user, max);
    expect(vibrate).toHaveBeenCalledTimes(2);
    await user.click(
      screen.getByRole("button", { name: "Fast mode for this chat" }),
    );
    expect(vibrate).toHaveBeenCalledTimes(3);
  });

  it("takes the model a bot was allowed to choose for one chat", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
      account(5, "Left", "codex", "signed_out"),
    ];
    server.bots = [{ bot_id: 1, steps: [step("claude", 4)] }];
    render(<Harness send={send} />);
    await chosen("Home · Auto");

    const choose = (body: object) =>
      act(async () => {
        await applyLocal({ op: "chat_model", chat_id: 11, ...body });
      });
    for (const [body, problem] of [
      [{ account_id: 5, model: "fake-codex-beta" }, "not signed in"],
      [{ account_id: 3, model: "fake-claude-dusk" }, "not offer this model"],
      [{ effort: "zesty" }, "not offer this effort"],
      [{ model: "fake-claude-dawn", fast: true }, "no Fast mode"],
    ] as const) {
      await expect(choose(body)).rejects.toThrow(problem);
    }
    server.models.set(3, null);
    await expect(
      choose({ account_id: 3, model: "fake-codex-beta" }),
    ).rejects.toThrow("unavailable");
    server.models.delete(3);
    await chosen("Home · Auto");
    await choose({ account_id: 3, model: "fake-codex-beta", effort: "zesty" });
    await chosen("Work · Fake Beta");
    await say(user, "one");
    expect(send).toHaveBeenLastCalledWith(11n, "one", {
      provider: "codex",
      model: "fake-codex-beta",
      accountId: 3,
      effort: "zesty",
    });

    // Nothing asked for is the saved choice again.
    await choose({});
    await chosen("Home · Auto");
    await say(user, "two");
    expect(send).toHaveBeenLastCalledWith(11n, "two");
    expect(server.saves).toEqual([]);
  });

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

  /** No account, model, effort, or Fast mode to choose anywhere. */
  function expectNoChoices() {
    expect(
      screen.queryByRole("button", { name: /for this chat/ }),
    ).not.toBeInTheDocument();
    expect(note()).not.toBeInTheDocument();
  }

  const crew: ChatRoom = {
    id: 50,
    botId: 1,
    members: [1, 2],
    title: "Crew",
    folderId: null,
    pinned: false,
    archived: false,
    activity: 0,
  };

  /** The chat of session 50: the group Crew, or a direct one with Helper. */
  function Chat({
    group,
    send,
  }: {
    readonly group: boolean;
    readonly send: Engine["send"];
  }) {
    const bots = [HELPER, SECOND];
    const ai = useAiState(KEY, true, 0n, 0n, bots);
    const models = useChatModels(KEY, ai.state);
    return (
      <>
        <Conversation
          engine={{ ...engine(), bots, send }}
          bot={{ ...HELPER, sessionId: 50n }}
          room={group ? crew : { ...crew, members: [] }}
          ai={ai}
          models={models}
        />
        <Button
          onClick={() => {
            models.set(
              { ...SECOND, sessionId: 50n },
              {
                provider: "codex",
                accountId: 3,
                baseAccountId: 3,
                savedModel: "fake-codex-beta",
                model: "fake-codex-alpha",
              },
            );
          }}
        >
          Keep a pick for Second
        </Button>
      </>
    );
  }

  it("offers and sends no choice in a group, whoever it is to, also with picks kept for it", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [
      account(4, "Home", "claude"),
      account(3, "Work", "codex"),
    ];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dusk")] },
      { bot_id: 2, steps: [step("codex", 3, "fake-codex-beta")] },
    ];
    const { rerender } = render(<Chat group={false} send={send} />);

    // The session holds a pick for each bot: the direct chat sends its own.
    await chosen("Home · Fake Dusk");
    await pick(user, "Home · Claude Code", "Fake Dawn");
    await user.click(
      screen.getByRole("button", { name: "Keep a pick for Second" }),
    );
    await say(user, "direct");
    expect(send.mock.lastCall).toEqual([
      50n,
      "direct",
      { provider: "claude", model: "fake-claude-dawn", accountId: 4 },
    ]);

    rerender(<Chat group send={send} />);
    const field = screen.getByRole("textbox", { name: "Message" });
    for (const text of [
      "status?",
      "@Helper go",
      "@Second go",
      "@Helper @Second go",
      "안녕@Second, @Helper compare",
      "@all go",
      "compare @all now",
    ]) {
      expectNoChoices();
      await user.type(field, text);
      expectNoChoices();
      await user.keyboard("{Enter}");
      expect(send.mock.lastCall).toEqual([50n, text]);
    }
    expect(server.saves).toEqual([]);

    // The direct chat still has its controls.
    rerender(<Chat group={false} send={send} />);
    expect(await chosen("Home · Fake Dawn")).toBeEnabled();
    expect(effortButton()).toBeEnabled();
  });

  it("offers a group a default model only for the one bot asked that no account answers", async () => {
    const user = userEvent.setup();
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4)] },
      { bot_id: 2, steps: [unbound()] },
    ];
    render(<Chat group send={vi.fn(() => true)} />);
    const field = screen.getByRole("textbox", { name: "Message" });

    await user.type(field, "@Second ");
    expect(
      await screen.findByRole("button", { name: SELECT_MODEL }),
    ).toBeEnabled();
    await user.clear(field);
    expect(
      screen.queryByRole("button", { name: SELECT_MODEL }),
    ).not.toBeInTheDocument();
    await user.type(field, "@Second @Helper ");
    expect(
      screen.queryByRole("button", { name: SELECT_MODEL }),
    ).not.toBeInTheDocument();
    expectNoChoices();
    // Nothing to choose, so no CLI is asked for its models.
    expect(server.catalogs).toEqual([]);

    await user.clear(field);
    await user.type(field, "@Second go");
    const opened = await openSelectModel(user);
    await chooseModel(user, opened, "Home (Claude Code)", "Fake Dusk");
    await user.click(setDefault(opened));
    await selectModelClosed();
    // It is Second's default everywhere, not a choice for this group.
    expect(server.saves).toEqual([
      {
        bot_id: 2,
        expected_steps: [unbound()],
        default_model: { account_id: 4, model: "fake-claude-dusk" },
      },
    ]);
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: SELECT_MODEL }),
      ).not.toBeInTheDocument();
    });
    expectNoChoices();
    expect(field).toHaveValue("@Second go");
  });

  it("drops a new chat's choice once it is to several bots", async () => {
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
    render(
      <Harness
        bots={[HELPER, SECOND]}
        send={send}
        changeTree={vi.fn(() => Promise.resolve(40))}
      />,
    );
    await user.click(
      within(screen.getByRole("navigation", { name: "Chats" })).getByRole(
        "button",
        { name: "New chat" },
      ),
    );
    await chosen("Home · Auto");
    await pick(user, "Home · Claude Code", "Fake Dusk");
    await chosen("Home · Fake Dusk");

    async function toggleSecond() {
      await user.click(screen.getByRole("button", { name: /^To Helper/ }));
      const picker = within(screen.getByRole("dialog", { name: "New chat" }));
      await user.click(picker.getByRole("checkbox", { name: "Second" }));
    }

    await toggleSecond();
    await user.keyboard("{Escape}");
    await chosen("Home · Fake Dusk");

    await toggleSecond();
    await user.click(screen.getByRole("button", { name: "Write message" }));
    expectNoChoices();
    // Back to one bot, which answers with its saved choice again.
    await toggleSecond();
    await user.click(screen.getByRole("button", { name: "Write message" }));
    await chosen("Home · Auto");
    expect(note()).not.toBeInTheDocument();

    await toggleSecond();
    await user.click(screen.getByRole("button", { name: "Write message" }));
    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "@Second hello");
    expectNoChoices();
    await user.keyboard("{Enter}");
    await waitFor(() => {
      expect(send).toHaveBeenCalledExactlyOnceWith(40n, "@Second hello");
    });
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

  it("closes or picks in one click when WebKit would blur the picker", async () => {
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    render(<Harness />);

    const button = await chosen("Home · Fake Dawn");
    clickInWebKit(button);
    const panel = screen.getByRole("group", { name: "Accounts for this chat" });
    clickInWebKit(within(panel).getByText("Home"));
    const models = screen.getByRole("group", { name: "Models for Home" });
    clickInWebKit(button);
    expect(models).not.toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "false");
    expect(button).toHaveFocus();

    clickInWebKit(effortButton());
    const choices = screen.getByRole("group", { name: "Effort for this chat" });
    clickInWebKit(within(choices).getByText(medium));
    expect(choices).not.toBeInTheDocument();
    expect(effortButton()).toHaveAccessibleName(
      `Effort for this chat ${medium} effort`,
    );
    expect(effortButton()).toHaveFocus();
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

  it("keeps the choice in the wide header when a direct draft references several bots", async () => {
    const user = userEvent.setup();
    const send = vi.fn<Engine["send"]>(() => true);
    server.accounts = [account(4, "Home", "claude")];
    server.bots = [
      { bot_id: 1, steps: [step("claude", 4, "fake-claude-dawn")] },
      { bot_id: 2, steps: [step("claude", 4, "fake-claude-dawn")] },
    ];
    render(<Harness bots={[HELPER, SECOND]} send={send} />);

    await chosen("Home · Fake Dawn");
    await pick(user, "Home · Claude Code", "Fake Dusk");
    const field = screen.getByRole("textbox", { name: "Message" });
    const form = screen.getByRole("form", { name: "Message Helper" });
    // References never invite Second or replace Helper's chosen model.
    for (const text of [
      "@Second @Helper compare",
      "비교해줘@Second, 그리고 @Helper 의견은?",
    ]) {
      await user.type(field, text);
      expect(await chosen("Home · Fake Dusk")).toBeEnabled();
      expect(within(form).queryByRole("button", { name: TRIGGER })).toBeNull();
      await user.keyboard("{Enter}");
      expect(send.mock.lastCall).toEqual([
        11n,
        text,
        { provider: "claude", model: "fake-claude-dusk", accountId: 4 },
      ]);
      expect(field).toHaveValue("");
      expect(await chosen("Home · Fake Dusk")).toBeEnabled();
    }
    expect(server.saves).toEqual([]);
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
});

describe("AI state in the app", () => {
  it("reloads on setting changes and new bots, not on every render", async () => {
    const { rerender } = render(<Harness />);
    await screen.findByRole("button", { name: SIGN_IN });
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
    expect(chatBase(state(accounts), all)?.account.id).toBe(2);
    expect(
      chatBase(state(accounts), {
        botId: 1,
        steps: [
          { provider: "claude", accountId: 9, model: "" },
          { provider: "claude", accountId: 1, model: "fake-claude-dusk" },
          { provider: "codex", accountId: 3, model: "" },
        ],
      })?.account.id,
    ).toBe(3);
    expect(chatBase(state(accounts), { botId: 1, steps: [AUTO] })).toBeNull();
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
