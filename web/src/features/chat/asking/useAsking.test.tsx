import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../../generated/croffle/v1/envelope_pb";
import type { Bot, ChatEvent, ChatRoom, Engine } from "../../connection";
import type { Shot } from "../../screen/shots";
import { Conversation } from "../Conversation";
import type { AskRequest, Question } from "./types";
import { getAsking, useAsking } from "./useAsking";

const KEY = "device-key";
const FIRST = "a".repeat(32);
const SECOND = "b".repeat(32);

const scout: Bot = { id: 1, name: "Scout", sessionId: 10n };
const ops: Bot = { id: 2, name: "Ops", sessionId: 20n };
const team: ChatRoom = {
  id: 10,
  botId: 1,
  members: [1, 2],
  title: "Team",
  folderId: null,
  pinned: false,
  archived: false,
  activity: 0,
};

const fake = vi.hoisted((): { shots: readonly Shot[] } => ({ shots: [] }));

vi.mock("../../screen/shots", () => ({
  useScreenshots: () => fake.shots,
}));

const place: Question = {
  id: "place",
  type: "single_select",
  title: "Which place?",
  options: [
    { id: "busan", label: "Busan" },
    { id: "jeju", label: "Jeju" },
  ],
};

function ask(
  id: string,
  title: string,
  overrides: Partial<AskRequest> = {},
): AskRequest {
  return {
    request_id: id,
    session_id: "10",
    bot_id: "1",
    turn: "1",
    expires_at_ms: Date.now() + 15 * 60_000,
    prompt: { title, presentation: "quick_reply", questions: [place] },
    ...overrides,
  };
}

const server = {
  requests: [] as readonly AskRequest[],
  /** Those that ask for photos, which come apart. */
  photos: undefined as readonly unknown[] | undefined,
  loads: 0,
  /** Loads fail with this status until it is null. */
  down: null as number | null,
  /** The code the next answers are refused with, or null. */
  refuse: null as string | null,
  answers: [] as unknown[],
  /** The next loads wait for this once their list is read. */
  gate: Promise.resolve(),
};

function json(status: number, value: unknown): Response {
  return new Response(JSON.stringify(value), { status });
}

async function handle(path: string, init: RequestInit): Promise<Response> {
  if (path !== "/api/asking") {
    return json(503, { error: "unavailable" });
  }
  expect(new Headers(init.headers).get("Authorization")).toBe(`Bearer ${KEY}`);
  if (init.method === "GET") {
    server.loads += 1;
    const { requests, photos, down, gate } = server;
    await gate;
    return down === null
      ? json(200, { requests, photo_requests: photos })
      : json(down, { error: down === 404 ? "not_found" : "unavailable" });
  }
  if (typeof init.body !== "string") {
    return json(400, { error: "invalid" });
  }
  server.answers.push(JSON.parse(init.body));
  if (server.refuse !== null) {
    return json(409, { error: server.refuse });
  }
  return json(200, { ok: true });
}

beforeEach(() => {
  server.requests = [];
  server.photos = undefined;
  server.loads = 0;
  server.down = null;
  server.refuse = null;
  server.answers = [];
  server.gate = Promise.resolve();
  fake.shots = [];
  vi.stubGlobal("fetch", vi.fn(handle));
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function event(
  cursor: number,
  kind: string,
  text = "",
  fields: { readonly botId?: bigint; readonly sessionId?: bigint } = {},
): ChatEvent {
  return create(EventSchema, {
    cursor: BigInt(cursor),
    kind,
    text,
    botId: fields.botId ?? 1n,
    sessionId: fields.sessionId ?? 10n,
    actorId: 3n,
  });
}

const started = [event(1, "ai_started"), event(2, "ask_requested", FIRST)];

const resolved = (
  cursor: number,
  id: string,
  summary = "Which place?: Busan",
) =>
  event(
    cursor,
    "ask_resolved",
    JSON.stringify({
      request_id: id,
      status: "answered",
      title: "Where to?",
      summary,
    }),
  );

function engineWith(
  events: readonly ChatEvent[],
  status: Engine["status"] = "online",
): Engine {
  return {
    status,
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
    grant: vi.fn(() => Promise.resolve(true)),
    revoke: vi.fn(),
    createBot: vi.fn(),
    refresh: vi.fn(),
  };
}

/** A chat with the app's list of open questions, as the workspace shows it. */
function Chat({
  engine,
  bot = scout,
  room,
}: {
  readonly engine: Engine;
  readonly bot?: Bot;
  readonly room?: ChatRoom;
}) {
  const asking = useAsking(engine);
  return <Conversation engine={engine} bot={bot} room={room} asking={asking} />;
}

const card = (name: string) => screen.findByRole("article", { name });
const noCard = (name: string) =>
  waitFor(() => {
    expect(screen.queryByRole("article", { name })).not.toBeInTheDocument();
  });

describe("a bot's open questions", () => {
  it("show in their own chat under the bot that asked, and take the answer without the message field", async () => {
    const user = userEvent.setup();
    server.requests = [
      ask(FIRST, "Where to?", { bot_id: "2" }),
      // Of a hidden channel chat, which the engine does not name.
      ask(SECOND, "Elsewhere?", { session_id: "0" }),
    ];
    const engine = engineWith([
      event(1, "ai_started", "", { botId: 2n }),
      event(2, "ask_requested", FIRST, { botId: 2n }),
    ]);
    render(<Chat engine={engine} room={team} />);

    const question = await card("Where to?");
    expect(within(question).getByText("Ops asks")).toBeInTheDocument();
    expect(screen.getByText("Needs your answer")).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "Elsewhere?" }),
    ).not.toBeInTheDocument();

    const field = screen.getByRole("textbox", { name: "Message" });
    await user.type(field, "One more thing");
    await user.click(within(question).getByRole("button", { name: "Busan" }));
    await noCard("Where to?");
    expect(server.answers).toEqual([
      {
        request_id: FIRST,
        status: "answered",
        answers: { place: { state: "answered", option: "busan" } },
      },
    ]);
    expect(engine.send).not.toHaveBeenCalled();
    expect(field).toHaveValue("One more thing");
    // The keyboard stays where the card was.
    expect(screen.getByRole("log")).toHaveFocus();
  });

  it("reload on an event and on reconnecting, and fold once another device answered", async () => {
    const view = render(<Chat engine={engineWith([])} />);
    await waitFor(() => {
      expect(server.loads).toBe(1);
    });
    server.requests = [ask(FIRST, "Where to?")];
    view.rerender(<Chat engine={engineWith(started)} />);
    await card("Where to?");

    // Offline it stays, with what was entered in it.
    view.rerender(<Chat engine={engineWith(started, "offline")} />);
    expect(
      screen.getByRole("article", { name: "Where to?" }),
    ).toBeInTheDocument();
    server.requests = [
      ask(FIRST, "Where to?"),
      ask(SECOND, "Asked meanwhile?"),
    ];
    view.rerender(<Chat engine={engineWith(started)} />);
    await card("Asked meanwhile?");

    server.requests = [ask(SECOND, "Asked meanwhile?")];
    view.rerender(
      <Chat engine={engineWith([...started, resolved(3, FIRST)])} />,
    );
    expect(
      screen.queryByRole("article", { name: "Where to?" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText("Which place?", { selector: "li" }),
    ).toHaveTextContent("Which place? Busan");
    expect(screen.getByText("Answered by you")).toBeInTheDocument();
  });

  it("keep colons and literal markup in past answers and older summaries", async () => {
    const summary = [
      "어디로 갈까요？: 부산: <b>해운대</b>",
      "Time: morning?: 10:30",
      "Notes?: Skipped",
      "Route?: Left to the bot",
      "An older answer",
    ].join("\n");
    render(
      <Chat engine={engineWith([...started, resolved(3, FIRST, summary)])} />,
    );

    expect(await screen.findByText("어디로 갈까요？")).toHaveTextContent(
      "어디로 갈까요？ 부산: <b>해운대</b>",
    );
    expect(screen.getByText("Time: morning?: 10:30")).toBeInTheDocument();
    expect(screen.getByText("Notes?")).toHaveTextContent("Notes? Skipped");
    expect(screen.getByText("Route?")).toHaveTextContent(
      "Route? Left to the bot",
    );
    expect(screen.getByText("An older answer")).toBeInTheDocument();
  });

  it("go for good once answered, also when an older list arrives later", async () => {
    const user = userEvent.setup();
    server.requests = [ask(FIRST, "Where to?")];
    const view = render(<Chat engine={engineWith(started)} />);
    const question = await card("Where to?");

    let release: (() => void) | undefined;
    server.gate = new Promise((resolve) => {
      release = resolve;
    });
    view.rerender(
      <Chat
        engine={engineWith([...started, event(3, "ask_requested", SECOND)])}
      />,
    );
    await waitFor(() => {
      expect(server.loads).toBe(2);
    });
    server.requests = [];
    await user.click(within(question).getByRole("button", { name: "Jeju" }));
    await noCard("Where to?");
    await act(async () => {
      release?.();
      await server.gate;
    });
    await noCard("Where to?");
  });

  it("go when the engine closed them first, but stay after another refusal", async () => {
    const user = userEvent.setup();
    server.requests = [ask(FIRST, "Where to?")];
    render(<Chat engine={engineWith(started)} />);
    const question = await card("Where to?");
    server.refuse = "limited";
    await user.click(within(question).getByRole("button", { name: "Busan" }));
    expect(await within(question).findByRole("alert")).toHaveTextContent(
      "Too many requests",
    );

    server.refuse = "conflict";
    server.requests = [];
    await user.click(within(question).getByRole("button", { name: "Busan" }));
    await noCard("Where to?");
  });

  it("show no remaining time when nothing closes them", async () => {
    server.requests = [ask(FIRST, "Where to?", { expires_at_ms: null })];
    render(<Chat engine={engineWith(started)} />);
    const question = await card("Where to?");
    expect(within(question).queryByText(/min(ute)? left|Time is/u)).toBeNull();
  });

  it("stay to be answered once the turn that asked is over", async () => {
    const user = userEvent.setup();
    server.requests = [ask(FIRST, "Where to?", { expires_at_ms: null })];
    render(
      <Chat
        engine={engineWith([
          ...started,
          event(3, "assistant", "I'll go on once you answer."),
        ])}
      />,
    );
    const question = await card("Where to?");
    await user.click(within(question).getByRole("button", { name: "Busan" }));
    await noCard("Where to?");
    expect(server.answers).toMatchObject([
      { request_id: FIRST, status: "answered" },
    ]);
  });

  it("load with limits that are fractions", async () => {
    server.requests = [
      ask(FIRST, "How much?", {
        prompt: {
          title: "How much?",
          questions: [
            {
              id: "ratio",
              type: "number",
              title: "Ratio",
              validation: { min: 0.5, max: 1.5, step: 0.25 },
            },
          ],
        },
      }),
    ];
    render(<Chat engine={engineWith(started)} />);
    expect(await card("How much?")).toBeInTheDocument();
  });

  it("show the asking bot's newest screenshot, never another bot's", async () => {
    server.requests = [
      ask(FIRST, "Which button?", {
        prompt: {
          title: "Which button?",
          questions: [{ ...place, screen: true }],
        },
      }),
    ];
    fake.shots = [
      { cursor: 3n, title: "Computer", url: "data:image/png;base64,AAAA" },
      { cursor: 4n, title: "Computer", url: "data:image/png;base64,BBBB" },
    ];
    const events = [
      ...started,
      event(3, "ai_tool", '/computer@4 {"type":"screenshot"}'),
      event(4, "ai_tool", '/computer@5 {"type":"screenshot"}', { botId: 2n }),
    ];
    render(<Chat engine={engineWith(events)} room={team} />);
    expect(
      within(await card("Which button?")).getByRole("img", {
        name: "Latest screenshot from the bot",
      }),
    ).toHaveAttribute("src", "data:image/png;base64,AAAA");
  });
});

describe("a question about a step in the browser", () => {
  afterEach(() => {
    window.history.replaceState(null, "", "/");
  });

  it.each([
    ["the lead's", "1", "/chats/10/browser/default"],
    ["another member's", "2", "/chats/10/browser/default/bots/2"],
  ])(
    "opens %s default browser over the chat and stays open",
    async (_whose, botId, path) => {
      const user = userEvent.setup();
      server.requests = [
        ask(FIRST, "Solve the CAPTCHA", {
          bot_id: botId,
          prompt: {
            title: "Solve the CAPTCHA",
            questions: [{ ...place, take_control: true }],
          },
        }),
      ];
      window.history.replaceState(null, "", "/chats/10");
      render(<Chat engine={engineWith(started)} room={team} />);
      const question = await card("Solve the CAPTCHA");
      await user.click(
        within(question).getByRole("button", { name: "Open browser" }),
      );
      expect(window.location.pathname).toBe(path);
      expect(server.answers).toEqual([]);
      expect(question).toBeInTheDocument();
      expect(
        within(question).getByRole("button", { name: "Send answer" }),
      ).toBeEnabled();
    },
  );
});

describe("a question longer than the view", () => {
  it("is not covered by Jump to latest, which stays for who scrolled back", async () => {
    server.requests = [ask(FIRST, "Where to?")];
    render(<Chat engine={engineWith(started)} />);
    await card("Where to?");
    // The card fills the log from 1000 to its end; the view shows 400.
    const log = screen.getByRole("log");
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(2000);
    vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(400);
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const asks = this.getAttribute("data-slot") === "ask";
        return new DOMRect(0, asks ? 1000 - log.scrollTop : 0, 320, 0);
      },
    );
    const jump = () => screen.queryByRole("button", { name: "Jump to latest" });
    const scrollTo = (top: number) => {
      log.scrollTop = top;
      fireEvent.scroll(log);
    };

    // Its start low in the view, then its middle.
    scrollTo(700);
    expect(jump()).not.toBeInTheDocument();
    scrollTo(1200);
    expect(jump()).not.toBeInTheDocument();
    // Without an input to go up it would pass for the layout's doing.
    fireEvent.wheel(log, { deltaY: -1100 });
    scrollTo(100);
    expect(jump()).toBeInTheDocument();
  });
});

describe("open questions that do not load", () => {
  const RETRY = "Retry loading the question";

  it.each([404, 503])(
    "offer a retry after %i only in the chat where a bot asks",
    async (status) => {
      const user = userEvent.setup();
      server.down = status;
      const view = render(<Chat engine={engineWith(started)} />);
      await screen.findByRole("button", { name: RETRY });
      view.rerender(<Chat engine={engineWith(started)} bot={ops} />);
      expect(
        screen.queryByRole("button", { name: RETRY }),
      ).not.toBeInTheDocument();
      view.rerender(<Chat engine={engineWith(started)} />);

      server.down = null;
      server.requests = [ask(FIRST, "Where to?")];
      await user.click(screen.getByRole("button", { name: RETRY }));
      await card("Where to?");
      expect(
        screen.queryByRole("button", { name: RETRY }),
      ).not.toBeInTheDocument();
    },
  );
});

describe("the list of open questions", () => {
  const photo = (image: unknown) => ({
    ...ask(SECOND, "Show me"),
    turn: "3",
    prompt: {
      title: "Show me",
      questions: [
        { id: "p", type: "photo", title: "Show me", images: [image] },
      ],
    },
  });

  it("puts those that ask for photos among the others by their turn", async () => {
    server.requests = [
      ask(FIRST, "First"),
      ask("c".repeat(32), "Third", { turn: "12" }),
    ];
    server.photos = [photo({ image: 0, gallery: 1, image_cursor: "42" })];
    const { requests } = await getAsking(KEY);
    expect(requests.map(({ prompt }) => prompt.title)).toEqual([
      "First",
      "Show me",
      "Third",
    ]);
  });

  it.each([
    { image: 0, image_cursor: "4x" },
    { image: -1, image_cursor: "42" },
    { image: 0.5, image_cursor: "42" },
  ])("refuses a picture it could not load: %o", async (image) => {
    server.photos = [photo(image)];
    await expect(getAsking(KEY)).rejects.toThrow();
  });
});
