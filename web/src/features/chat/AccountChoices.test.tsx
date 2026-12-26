import { create } from "@bufbuild/protobuf";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { stubScreenshots } from "../../test/socket";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../connection";
import { Conversation } from "./Conversation";

const KEY = "device-key";
const ROUTE = "/api/integrations/choices";
const WORK = `app_${"a".repeat(32)}`;
const PERSONAL = `app_${"b".repeat(32)}`;
const NEWS = `app_${"c".repeat(32)}`;

const scout: Bot = { id: 1, name: "Scout", sessionId: 10n };
const ops: Bot = { id: 2, name: "Ops", sessionId: 20n };
const group: ChatRoom = {
  id: 10,
  botId: 1,
  members: [1, 2],
  title: "General",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
};

interface FakeChoice {
  id: string;
  session_id: number;
  bot_id: number;
  turn: number;
  app: string;
  suggested: string;
  multiple: boolean;
  selected: string[];
  denied: boolean;
  accounts: {
    id: string;
    label: string;
    identity: string | null;
    profile: string;
    provider: string;
  }[];
}

/** An unanswered Gmail choice of Scout's turn 1, with two accounts. */
function gmail(overrides: Partial<FakeChoice> = {}): FakeChoice {
  return {
    id: "choice-1",
    session_id: 10,
    bot_id: 1,
    turn: 1,
    app: "gmail",
    suggested: WORK,
    multiple: false,
    selected: [],
    denied: false,
    accounts: [
      {
        id: WORK,
        label: "Work",
        identity: "dana@work.example",
        profile: "Acme",
        provider: "composio",
      },
      {
        id: PERSONAL,
        label: "Personal",
        identity: "dana@home.example",
        profile: "Home",
        provider: "composio_personal",
      },
    ],
    ...overrides,
  };
}

const server = {
  choices: [] as FakeChoice[],
  loads: 0,
  /** Loads fail with this status until it is null. */
  down: null as number | null,
  answers: [] as { id: string; selected: string[] }[],
  /** Refuses the next answer after changing the choices as given. */
  refuse: null as { code: string; choices: FakeChoice[] } | null,
  /** Answers wait for this. */
  gate: Promise.resolve(),
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (
    path !== ROUTE ||
    new Headers(init.headers).get("Authorization") !== `Bearer ${KEY}`
  ) {
    return json(503, { error: "unavailable" });
  }
  if (init.method === "GET") {
    server.loads += 1;
    return server.down === null
      ? json(200, { choices: server.choices })
      : json(server.down, { error: "unavailable" });
  }
  if (typeof init.body !== "string") {
    return json(400, { error: "invalid" });
  }
  const answer = JSON.parse(init.body) as { id: string; selected: string[] };
  server.answers.push(answer);
  await server.gate;
  if (server.refuse !== null) {
    const { code, choices } = server.refuse;
    server.refuse = null;
    server.choices = choices;
    return json(code === "conflict" ? 409 : 503, { error: code });
  }
  server.choices = server.choices.map((choice) =>
    choice.id === answer.id
      ? {
          ...choice,
          selected: answer.selected,
          denied: answer.selected.length === 0,
        }
      : choice,
  );
  return json(200, { ok: true });
}

beforeEach(() => {
  stubScreenshots();
  server.choices = [gmail()];
  server.loads = 0;
  server.down = null;
  server.answers = [];
  server.refuse = null;
  server.gate = Promise.resolve();
  vi.stubGlobal("fetch", vi.fn(handle));
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function event(
  cursor: number,
  kind: string,
  fields: { text?: string; botId?: bigint; sessionId?: bigint } = {},
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    botId: fields.botId ?? 1n,
    sessionId: fields.sessionId ?? 10n,
    text: fields.text ?? "",
    actorId: 3n,
  });
}

/** The engine's notice that choices were asked, answered, or ended. */
function changed(cursor: number): ChatEvent {
  return event(cursor, "settings_changed", {
    text: "integration_choices",
    botId: 0n,
    sessionId: 0n,
  });
}

function engineWith(
  events: readonly ChatEvent[],
  overrides: Partial<Engine> = {},
): Engine {
  return {
    status: "online",
    error: null,
    deviceId: 3n,
    key: KEY,
    bots: [scout, ops],
    nodes: [],
    defaultBrowser: false,
    devices: [],
    events,
    pair: vi.fn(),
    disconnect: vi.fn(),
    send: vi.fn(() => true),
    decide: vi.fn(),
    cancel: vi.fn(() => Promise.resolve(true)),
    grant: vi.fn(),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
    ...overrides,
  };
}

const QUESTION = "Which Gmail account should Scout use for this request?";

function card(name: string | RegExp = QUESTION) {
  return screen.findByRole("article", { name });
}

describe("account choices", () => {
  it("asks only once the engine reports a choice, and goes with its turn", async () => {
    server.choices = [];
    const view = render(<Conversation engine={engineWith([])} bot={scout} />);
    const started = [event(1, "ai_started")];
    view.rerender(<Conversation engine={engineWith(started)} bot={scout} />);
    // A turn that never asks costs no request.
    expect(server.loads).toBe(0);

    server.choices = [gmail()];
    const asked = [...started, changed(2)];
    view.rerender(<Conversation engine={engineWith(asked)} bot={scout} />);
    const question = await card();
    expect(
      within(question).getByRole("button", {
        name: /Work.*dana@work\.example.*Composio “Acme”.*Suggested by Scout/u,
      }),
    ).toBeEnabled();
    expect(
      within(question).getByRole("button", {
        name: /Personal.*dana@home\.example.*Composio For You “Home”/u,
      }),
    ).toBeEnabled();
    expect(screen.getByText("Needs an account")).toBeVisible();
    // Several accounts are never offered for a call that may write.
    expect(screen.queryByRole("button", { name: /Use all/u })).toBeNull();

    // The turn ends before any new load: its card may not be answered.
    view.rerender(
      <Conversation
        engine={engineWith([...asked, event(3, "ai_cancelled")])}
        bot={scout}
      />,
    );
    expect(screen.queryByRole("article")).toBeNull();
    expect(screen.queryByText("Needs an account")).toBeNull();
  });

  it("answers with one tap, then changes the answer for later calls", async () => {
    const user = userEvent.setup();
    const engine = engineWith([event(1, "ai_started")]);
    // A turn already running when the chat opens may be held.
    render(<Conversation engine={engine} bot={scout} />);
    const question = await card();
    await user.click(
      within(question).getByRole("button", { name: /Personal/u }),
    );
    const answered = await card("Scout uses Gmail · Personal for this request");
    expect(server.answers).toEqual([{ id: "choice-1", selected: [PERSONAL] }]);
    expect(
      within(answered).queryByRole("button", { name: /Work/u }),
    ).toBeNull();

    await user.click(
      within(answered).getByRole("button", { name: "Change Gmail choice" }),
    );
    expect(
      within(answered).getByText("A change applies to later calls only."),
    ).toBeVisible();
    await user.click(within(answered).getByRole("button", { name: /Work/u }));
    await card("Scout uses Gmail · Work for this request");
    expect(server.answers.at(-1)).toEqual({ id: "choice-1", selected: [WORK] });
  });

  it("sends one answer while the first is on its way", async () => {
    const user = userEvent.setup();
    let release: () => void = () => undefined;
    server.gate = new Promise((resolve) => {
      release = resolve;
    });
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    const question = await card();
    await user.click(within(question).getByRole("button", { name: /Work/u }));
    for (const button of within(question).getAllByRole("button")) {
      expect(button).toBeDisabled();
    }
    release();
    await card("Scout uses Gmail · Work for this request");
    expect(server.answers).toHaveLength(1);
  });

  it("denies the app, and still lets the user pick an account", async () => {
    const user = userEvent.setup();
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    await user.click(
      within(await card()).getByRole("button", { name: "Don't use Gmail" }),
    );
    const denied = await card("Scout may not use Gmail for this request");
    expect(server.answers).toEqual([{ id: "choice-1", selected: [] }]);
    await user.click(
      within(denied).getByRole("button", { name: "Change Gmail choice" }),
    );
    await user.click(within(denied).getByRole("button", { name: /Work/u }));
    await card("Scout uses Gmail · Work for this request");
  });

  it("offers every account for a call that only reads", async () => {
    const user = userEvent.setup();
    server.choices = [gmail({ multiple: true })];
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    await user.click(
      within(await card()).getByRole("button", { name: "Use all 2 accounts" }),
    );
    await card("Scout uses Gmail · Work, Personal for this request");
    expect(server.answers).toEqual([
      { id: "choice-1", selected: [WORK, PERSONAL] },
    ]);
  });

  it("takes some of three accounts, and changes which ones", async () => {
    const user = userEvent.setup();
    const { accounts } = gmail();
    const news = {
      id: NEWS,
      label: "Newsletters",
      identity: null,
      profile: "Home",
      provider: "composio",
    };
    server.choices = [gmail({ multiple: true, accounts: [...accounts, news] })];
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    const question = await card();
    await user.click(
      within(question).getByRole("button", { name: "Choose several" }),
    );
    // Nothing is ticked for the user, and no tick can deny by accident.
    for (const box of within(question).getAllByRole("checkbox")) {
      expect(box).not.toBeChecked();
    }
    expect(
      within(question).getByRole("button", { name: /Use selected/u }),
    ).toBeDisabled();
    await user.click(
      within(question).getByRole("checkbox", { name: "Newsletters" }),
    );
    await user.click(within(question).getByRole("checkbox", { name: "Work" }));
    expect(server.answers).toEqual([]);
    await user.click(
      within(question).getByRole("button", { name: "Use selected (2)" }),
    );
    const answered = await card(
      "Scout uses Gmail · Work, Newsletters for this request",
    );
    expect(server.answers).toEqual([
      { id: "choice-1", selected: [WORK, NEWS] },
    ]);

    // Changing starts from the current answer.
    await user.click(
      within(answered).getByRole("button", { name: "Change Gmail choice" }),
    );
    await user.click(
      within(answered).getByRole("button", { name: "Choose several" }),
    );
    expect(
      within(answered).getByRole("checkbox", { name: "Work" }),
    ).toBeChecked();
    expect(
      within(answered).getByRole("checkbox", { name: "Personal" }),
    ).not.toBeChecked();
    await user.click(within(answered).getByRole("checkbox", { name: "Work" }));
    await user.click(
      within(answered).getByRole("button", { name: "Use selected (1)" }),
    );
    await card("Scout uses Gmail · Newsletters for this request");
    expect(server.answers.at(-1)).toEqual({ id: "choice-1", selected: [NEWS] });
  });

  it("names the group's bot that asks and leaves out other chats and turns", async () => {
    server.choices = [
      gmail({ id: "other-chat", session_id: 20 }),
      gmail({ id: "past-turn", turn: 99 }),
      gmail({ id: "ops", bot_id: 2, turn: 2 }),
    ];
    render(
      <Conversation
        engine={engineWith([
          event(1, "ai_started"),
          event(2, "ai_started", { botId: 2n }),
        ])}
        bot={scout}
        room={group}
      />,
    );
    await card("Which Gmail account should Ops use for this request?");
    expect(screen.getAllByRole("article")).toHaveLength(1);
  });

  it("replaces a choice that is gone with the one the engine asks now", async () => {
    const user = userEvent.setup();
    server.choices = [gmail({ multiple: true })];
    server.refuse = { code: "conflict", choices: [gmail({ id: "choice-2" })] };
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    await user.click(
      within(await card()).getByRole("button", { name: "Use all 2 accounts" }),
    );
    await waitFor(() => {
      expect(screen.queryByRole("button", { name: /Use all/u })).toBeNull();
    });
    await user.click(
      within(await card()).getByRole("button", { name: /Work/u }),
    );
    await card("Scout uses Gmail · Work for this request");
    expect(server.answers.at(-1)).toEqual({ id: "choice-2", selected: [WORK] });
  });

  it("keeps the question open when an answer does not arrive", async () => {
    const user = userEvent.setup();
    server.refuse = { code: "unavailable", choices: server.choices };
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    const question = await card();
    await user.click(within(question).getByRole("button", { name: /Work/u }));
    expect(await within(question).findByRole("alert")).toHaveTextContent(
      "Could not send your choice. Try again.",
    );
    await user.click(within(question).getByRole("button", { name: /Work/u }));
    await card("Scout uses Gmail · Work for this request");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says when choices cannot be loaded, and loads them again", async () => {
    const user = userEvent.setup();
    server.down = 503;
    render(
      <Conversation
        engine={engineWith([event(1, "ai_started")])}
        bot={scout}
      />,
    );
    const retry = await screen.findByRole("button", {
      name: "Retry checking account choices",
    });
    server.down = null;
    await user.click(retry);
    await card();
    expect(
      screen.queryByText("Could not check whether a bot needs an account."),
    ).toBeNull();
  });

  it("takes no answer while offline and looks again once back", async () => {
    const events = [event(1, "ai_started")];
    const view = render(
      <Conversation engine={engineWith(events)} bot={scout} />,
    );
    const question = await card();
    view.rerender(
      <Conversation
        engine={engineWith(events, { status: "offline" })}
        bot={scout}
      />,
    );
    expect(
      within(question).getByRole("button", { name: /Work/u }),
    ).toBeDisabled();
    // Answered on another device meanwhile.
    server.choices = [gmail({ selected: [PERSONAL] })];
    view.rerender(<Conversation engine={engineWith(events)} bot={scout} />);
    await card("Scout uses Gmail · Personal for this request");
  });
});
