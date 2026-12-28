import { beforeEach, describe, expect, it, vi } from "vitest";

import type { AskRequest, Question } from "../chat/asking/types";
import type { Engine, EngineStatus } from "../connection";
import {
  loadNotificationChoices,
  sendNotificationResponse,
  type NotificationResponse,
} from "./notificationReply";

const KEY = "fake-device-key-for-tests-only";
const TARGET = { binding: "a".repeat(32), session_id: "9007199254740993" };
const OTHER_BINDING = "f".repeat(32);
const ASKED = "1".repeat(32);
const NEWER = "2".repeat(32);

const text: Question = { id: "why", type: "text", title: "Why?" };
const yesNo: Question = { id: "go", type: "boolean", title: "Go on?" };
const place: Question = {
  id: "place",
  type: "single_select",
  title: "Which place?",
  options: [
    { id: "busan", label: "Busan" },
    { id: "jeju", label: "Jeju" },
  ],
};

function ask(question: Question, change: Partial<AskRequest> = {}): AskRequest {
  return {
    request_id: ASKED,
    session_id: TARGET.session_id,
    bot_id: "1",
    turn: "1",
    expires_at_ms: 1,
    prompt: { title: "Trip", questions: [question] },
    ...change,
  };
}

const server = {
  binding: TARGET.binding,
  requests: [] as readonly AskRequest[],
  /** The code a request to a route is refused with. */
  refuse: {} as Partial<Record<"binding" | "list" | "answer", string>>,
  answers: [] as unknown[],
};

function reply(refused: string | undefined, value: unknown): Response {
  return refused === undefined
    ? Response.json(value)
    : Response.json({ error: refused }, { status: 409 });
}

const send = vi.fn<Engine["send"]>();

function engine(
  status: EngineStatus = "online",
): Pick<Engine, "key" | "send" | "status"> {
  return { key: KEY, send, status };
}

const respond = (
  response: NotificationResponse,
  current: () => boolean = () => true,
): Promise<void> =>
  sendNotificationResponse(engine(), TARGET, response, current);

const answer = (value: { text: string } | { value: boolean }) =>
  ({ type: "answer", request_id: ASKED, ...value }) as const;
const choose = (option: string) =>
  ({ type: "answer", request_id: ASKED, option }) as const;

function expectNothingSent() {
  expect(send).not.toHaveBeenCalled();
  expect(server.answers).toEqual([]);
}

beforeEach(() => {
  server.binding = TARGET.binding;
  server.requests = [];
  server.refuse = {};
  server.answers = [];
  send.mockReset().mockReturnValue(true);
  vi.stubGlobal(
    "fetch",
    vi.fn((path: string, init: RequestInit) => {
      expect(new Headers(init.headers).get("Authorization")).toBe(
        `Bearer ${KEY}`,
      );
      if (path === "/api/notifications/binding") {
        return Promise.resolve(
          reply(server.refuse.binding, { binding: server.binding }),
        );
      }
      expect(path).toBe("/api/asking");
      if (init.method === "GET") {
        return Promise.resolve(
          reply(server.refuse.list, { requests: server.requests }),
        );
      }
      server.answers.push(JSON.parse(init.body as string));
      return Promise.resolve(reply(server.refuse.answer, { ok: true }));
    }),
  );
});

it.each(["0", "inbox"])(
  "sends nothing to a non-chat destination (%s)",
  async (session_id) => {
    const target = { ...TARGET, session_id };
    for (const response of [
      { type: "reply", text: "approve" } as const,
      answer({ value: true }),
    ]) {
      await expect(
        sendNotificationResponse(engine(), target, response, () => true),
      ).rejects.toThrow("Open croffle to review this request.");
    }
    expect(fetch).not.toHaveBeenCalled();
    expectNothingSent();
  },
);

describe("replying to a notification", () => {
  it("sends the text as written to the exact chat", async () => {
    await respond({ type: "reply", text: " On my way.\n" });
    expect(send).toHaveBeenCalledExactlyOnceWith(
      9007199254740993n,
      " On my way.\n",
    );
    expect(server.answers).toEqual([]);
  });

  it("sends nothing for an earlier pairing", async () => {
    server.binding = OTHER_BINDING;
    await expect(respond({ type: "reply", text: "Hi" })).rejects.toThrow(
      /earlier connection/u,
    );
    expectNothingSent();
  });

  it("sends nothing when the pairing changes during the check", async () => {
    let paired = true;
    const sent = respond({ type: "reply", text: "Hi" }, () => paired);
    paired = false;
    await expect(sent).rejects.toThrow(/earlier connection/u);
    expectNothingSent();
  });

  it("sends nothing when the pairing cannot be checked", async () => {
    server.refuse.binding = "unavailable";
    await expect(respond({ type: "reply", text: "Hi" })).rejects.toThrow(
      /not sent/iu,
    );
    expectNothingSent();
  });

  it("asks nothing of an engine that is offline", async () => {
    await expect(
      sendNotificationResponse(
        engine("offline"),
        TARGET,
        { type: "reply", text: "Hi" },
        () => true,
      ),
    ).rejects.toThrow(/connection/u);
    expect(fetch).not.toHaveBeenCalled();
    expectNothingSent();
  });

  it("tells once, without the text, when the connection drops", async () => {
    send.mockReturnValue(false);
    const error = await respond({ type: "reply", text: "private words" }).catch(
      (reason: unknown) => reason,
    );
    expect(error).toBeInstanceOf(Error);
    expect(String(error)).toMatch(/not sent/iu);
    expect(String(error)).not.toContain("private");
    expect(send).toHaveBeenCalledOnce();
  });

  it.each([
    ["blank text", " \n"],
    ["a NUL", "a\0b"],
    ["more bytes than a message has", "가".repeat(5462)],
    ["a command", " /run ls"],
    ["a command for a node", "/read@3 /etc/hosts"],
    ["a command to a participant", "@Al Bo @#4\n/run ls"],
  ])("refuses %s", async (_name, refused) => {
    await expect(respond({ type: "reply", text: refused })).rejects.toThrow();
    expectNothingSent();
  });

  it.each(["either/or", "/shrug", "@Scout yes / no", "See /run ls"])(
    "takes %j as a message",
    async (message) => {
      await respond({ type: "reply", text: message });
      expect(send).toHaveBeenCalledOnce();
    },
  );
});

describe("answering from a notification", () => {
  it.each<[Question, NotificationResponse, object]>([
    [text, answer({ text: "Because." }), { value: "Because." }],
    [
      { ...text, type: "textarea" },
      answer({ text: "One\nTwo" }),
      { value: "One\nTwo" },
    ],
    [yesNo, answer({ value: true }), { value: true }],
    [yesNo, answer({ value: false }), { value: false }],
    [place, choose("jeju"), { option: "jeju" }],
  ])(
    "sends only the $type answer to the original request",
    async (question, response, expected) => {
      server.requests = [ask(place, { request_id: NEWER }), ask(question)];
      await respond(response);
      expect(server.answers).toEqual([
        {
          request_id: ASKED,
          status: "answered",
          answers: { [question.id]: { state: "answered", ...expected } },
        },
      ]);
      expect(send).not.toHaveBeenCalled();
    },
  );

  it.each<[string, Partial<AskRequest>]>([
    ["only a newer question of the chat is open", { request_id: NEWER }],
    ["the question is of another chat", { session_id: "7" }],
  ])("sends nothing, also not as a message, when %s", async (_name, change) => {
    server.requests = [ask(text, change)];
    await expect(respond(answer({ text: "Because." }))).rejects.toThrow(
      /already closed/u,
    );
    expectNothingSent();
  });

  it("tells when the question closed meanwhile and does not try again", async () => {
    server.requests = [ask(text)];
    server.refuse.answer = "conflict";
    await expect(respond(answer({ text: "Because." }))).rejects.toThrow(
      /already closed/u,
    );
    expect(server.answers).toHaveLength(1);
    expect(send).not.toHaveBeenCalled();
  });

  it("does not leak the answer when sending fails", async () => {
    server.requests = [ask(text)];
    server.refuse.answer = "unavailable";
    const error = await respond(answer({ text: "private words" })).catch(
      (reason: unknown) => reason,
    );
    expect(String(error)).toMatch(/could not send/iu);
    expect(String(error)).not.toContain("private");
    expect(server.answers).toHaveLength(1);
  });

  it("sends nothing for an earlier pairing or one that changes", async () => {
    server.requests = [ask(yesNo)];
    await expect(respond(answer({ value: true }), () => false)).rejects.toThrow(
      /earlier connection/u,
    );
    server.binding = OTHER_BINDING;
    await expect(respond(answer({ value: true }))).rejects.toThrow(
      /earlier connection/u,
    );
    expectNothingSent();
  });

  it.each<[string, Question, NotificationResponse]>([
    ["text for a yes or no", yesNo, answer({ text: "yes" })],
    ["yes for a choice", place, answer({ value: true })],
    ["text for a choice", place, answer({ text: "jeju" })],
    ["a choice it does not have", place, choose("seoul")],
    ["a label instead of the choice", place, choose("Jeju")],
    ["a choice about the screen", { ...place, screen: true }, choose("jeju")],
    [
      "a choice about a step in the browser",
      { ...place, take_control: true },
      choose("jeju"),
    ],
    ["another kind", { ...text, type: "date" }, answer({ text: "x" })],
  ])("leaves %s to the chat", async (_name, question, response) => {
    server.requests = [ask(question)];
    await expect(respond(response)).rejects.toThrow(/open the chat/iu);
    expectNothingSent();
  });

  it("leaves several questions to the chat", async () => {
    server.requests = [
      ask(text, { prompt: { title: "Trip", questions: [text, yesNo] } }),
    ];
    await expect(respond(answer({ text: "Because." }))).rejects.toThrow(
      /open the chat/iu,
    );
    expectNothingSent();
  });

  it.each<[string, Question, string]>([
    ["nothing, even if optional", { ...text, required: false }, "  "],
    ["two lines where one is asked for", text, "One\nTwo"],
    ["too much", { ...text, validation: { max_length: 3 } }, "four"],
    ["hidden characters", text, "safe\u202etxt"],
  ])("refuses %s", async (_name, question, written) => {
    server.requests = [ask(question)];
    await expect(respond(answer({ text: written }))).rejects.toThrow();
    expectNothingSent();
  });
});

describe("the choices of a question", () => {
  it("gives the exact options in order", async () => {
    server.requests = [ask(yesNo, { request_id: NEWER }), ask(place)];
    await expect(loadNotificationChoices(KEY, TARGET, ASKED)).resolves.toEqual([
      { id: "busan", label: "Busan" },
      { id: "jeju", label: "Jeju" },
    ]);
  });

  it.each<[string, Question]>([
    ["not a choice", yesNo],
    [
      "options that need explaining",
      {
        ...place,
        options: [
          { id: "busan", label: "Busan", description: "Costs more" },
          { id: "jeju", label: "Jeju" },
        ],
      },
    ],
    [
      "a label with hidden characters",
      { ...place, options: [{ id: "busan", label: "Bu\u202esan" }] },
    ],
  ])("leaves %s to the chat", async (_name, question) => {
    server.requests = [ask(question)];
    await expect(loadNotificationChoices(KEY, TARGET, ASKED)).rejects.toThrow(
      /open the chat/iu,
    );
  });

  it("shows none for a closed question, an earlier pairing, or a failure", async () => {
    await expect(loadNotificationChoices(KEY, TARGET, ASKED)).rejects.toThrow(
      /already closed/u,
    );
    server.requests = [ask(place)];
    server.binding = OTHER_BINDING;
    await expect(loadNotificationChoices(KEY, TARGET, ASKED)).rejects.toThrow(
      /earlier connection/u,
    );
    server.binding = TARGET.binding;
    server.refuse.list = "unavailable";
    await expect(loadNotificationChoices(KEY, TARGET, ASKED)).rejects.toThrow(
      /could not load/iu,
    );
  });
});
