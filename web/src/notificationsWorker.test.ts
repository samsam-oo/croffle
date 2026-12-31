// @vitest-environment node
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { expect, it, vi } from "vitest";

const script = readFileSync(
  new URL("../public/assets/notifications.js", import.meta.url),
  "utf8",
);
const origin = "https://engine.example.com";
const target = { binding: "a".repeat(32), session_id: "9223372036854775807" };
const reply = { kind: "reply_finished", id: "b".repeat(64), ...target };
const question = { kind: "answer_needed", id: "c".repeat(64), ...target };

const approval = {
  ...question,
  approval: true,
  title: "Bot · Approval needed",
  body: "Open the chat to review this request.",
};

const openChat = { action: "open", title: "Open chat" };
const review = { action: "open", title: "Review" };
const dismiss = { action: "dismiss", title: "Dismiss" };

/** Run the public asset as a classic service worker, outside the app bundle. */
function worker(Notification?: { maxActions?: number | undefined }) {
  const events = new Map<string, (event: object) => void>();
  const showNotification = vi.fn().mockResolvedValue(undefined);
  const openWindow = vi.fn().mockResolvedValue(null);
  const matchAll = vi.fn().mockResolvedValue([]);
  const close = vi.fn();
  runInNewContext(script, {
    addEventListener(type: string, handler: (event: object) => void) {
      events.set(type, handler);
    },
    location: { origin },
    Notification,
    URL,
    registration: { showNotification },
    clients: { openWindow, matchAll },
  });
  function send(type: string, data?: unknown, action = "") {
    let pending: Promise<unknown> | undefined;
    events.get(type)?.({
      action,
      notification: { close, data },
      data: { json: () => data },
      waitUntil(work: Promise<unknown>) {
        pending = work;
      },
    });
    return pending;
  }
  return { send, showNotification, matchAll, close, openWindow };
}

it("shows engine previews, keeping only the bound chat for a click", async () => {
  const { send, showNotification } = worker();
  const title = "봇".repeat(96);
  const body = "\u{20000}".repeat(120);
  await send("push", { ...reply, title, body, url: "https://example.com" });
  await send("push", {
    ...question,
    title: "Room · Question from Bot",
    body: "Tea or coffee?",
  });
  expect(showNotification.mock.calls).toEqual([
    [title, { body, tag: reply.id, data: target }],
    [
      "Room · Question from Bot",
      { body: "Tea or coffee?", tag: question.id, data: target },
    ],
  ]);
});

it("shows a test push, which has no chat, and opens the app for it", async () => {
  const { send, showNotification, openWindow } = worker({ maxActions: 2 });
  const inbox = { binding: target.binding, session_id: "inbox" };
  const body = "테스트 알림이에요. 이 기기에서 알림을 받을 수 있어요.";
  // As the engine's `trial.rs` checks that it is made.
  await send("push", {
    id: question.id,
    language: "ko",
    kind: "answer_needed",
    ...inbox,
    title: "Croffle",
    body,
  });
  expect(showNotification).toHaveBeenCalledExactlyOnceWith("Croffle", {
    body,
    tag: question.id,
    data: inbox,
    actions: [
      { action: "open", title: "받은 알림 열기" },
      { action: "dismiss", title: "닫기" },
    ],
  });
  await send("notificationclick", inbox);
  expect(openWindow).toHaveBeenCalledExactlyOnceWith(
    `/#notification=${target.binding}:inbox`,
  );
});

it("keeps older pushes without text generic without losing the bound chat", async () => {
  const { send, showNotification } = worker();
  await send("push", reply);
  await send("push", question);
  expect(showNotification.mock.calls).toEqual([
    ["Croffle", { body: "Reply finished.", tag: reply.id, data: target }],
    ["Croffle", { body: "Answer needed.", tag: question.id, data: target }],
  ]);
});

it.each([
  { title: "Bot", body: "x".repeat(121) },
  { title: "x".repeat(97), body: "Private" },
  { title: "Bot", body: ["Private"] },
  { title: "Bot", body: "Blank\nline" },
  { title: "Bot", body: "Hidden\u200btext" },
  { title: "Bot", body: "Unpaired\ud800" },
  { title: "\u202eBot", body: "Private" },
  { title: "   ", body: "Private" },
  { title: "Private" },
  { body: "Private" },
])("never displays half of an invalid preview %#", async (preview) => {
  const { send, showNotification } = worker();
  await send("push", { ...question, ...preview });
  expect(showNotification).toHaveBeenCalledWith("Croffle", {
    body: "Answer needed.",
    tag: question.id,
    data: target,
  });
});

it("keeps legacy payloads generic and drops unknown kinds or invalid tags", async () => {
  const { send, showNotification } = worker();
  await send("push", {
    kind: "reply_finished",
    id: "reply",
    title: "Bot",
    body: "not for display",
  });
  await send("push", {
    kind: "answer_needed",
    id: "question",
    title: "private",
  });
  await send("push", { kind: "other", id: "other" });
  await send("push", { kind: "answer_needed" });
  await send("push", { ...reply, id: ["reply"] });
  await send("push", { ...reply, id: "d".repeat(65) });
  await send("push", { ...reply, id: "" });
  expect(showNotification.mock.calls).toEqual([
    ["Croffle", { body: "Reply finished.", tag: "reply" }],
    ["Croffle", { body: "Answer needed.", tag: "question" }],
  ]);
});

it("asks one focused app to check the original binding and navigate without reloading drafts", async () => {
  const { send, matchAll, close, openWindow } = worker();
  const focus = vi.fn().mockResolvedValue(null);
  const postMessage = vi.fn();
  const navigate = vi.fn();
  const other = { focus: vi.fn(), postMessage: vi.fn() };
  matchAll.mockResolvedValueOnce([
    { ...other, url: "https://example.com/chats/2" },
    { ...other, url: `${origin}/api/devices` },
    { ...other, url: `${origin}/chats/2`, frameType: "nested" },
    { url: `${origin}/settings/notifications`, focus, postMessage, navigate },
    { ...other, url: `${origin}/chats/7` },
  ]);
  await send("notificationclick", {
    ...target,
    type: "other",
    url: "https://example.com",
    body: "Private",
  });
  expect(matchAll).toHaveBeenCalledWith({
    type: "window",
    includeUncontrolled: true,
  });
  expect(close).toHaveBeenCalledOnce();
  expect(focus).toHaveBeenCalledOnce();
  expect(postMessage.mock.calls).toEqual([
    [{ type: "croffle-notification-open", ...target }],
  ]);
  expect(navigate).not.toHaveBeenCalled();
  expect(other.focus).not.toHaveBeenCalled();
  expect(other.postMessage).not.toHaveBeenCalled();
  expect(openWindow).not.toHaveBeenCalled();
});

it("hands only a bound chat to cold start, never an unchecked chat path or supplied URL", async () => {
  const { send, matchAll, openWindow } = worker();
  matchAll.mockResolvedValueOnce([
    {
      url: `${origin}/chats/7`,
      focus: vi.fn().mockRejectedValue(new TypeError()),
    },
  ]);
  await send("notificationclick", { ...target, url: "/chats/1" });
  expect(openWindow.mock.calls).toEqual([
    [`/#notification=${target.binding}:${target.session_id}`],
  ]);
});

it.each([
  { session_id: 1 },
  { session_id: ["7"] },
  { session_id: "01" },
  { session_id: "00" },
  { session_id: "-1" },
  { session_id: "9223372036854775808" },
  { session_id: "2/../settings" },
  { session_id: "1#pair=secret" },
  { binding: "A".repeat(32) },
  { binding: "a".repeat(31) },
  { binding: [target.binding] },
  { binding: undefined },
])(
  "rejects invalid routing data on receipt and again at click %#",
  async (bad) => {
    const { send, showNotification, openWindow } = worker();
    const message = { ...reply, ...bad, title: "Private", body: "Private" };
    await send("push", message);
    expect(showNotification).toHaveBeenCalledWith("Croffle", {
      body: "Reply finished.",
      tag: reply.id,
    });
    await send("notificationclick", message);
    expect(openWindow.mock.calls).toEqual([["/"]]);
  },
);

it.each([
  { maxActions: 3, actions: [openChat, dismiss] },
  { maxActions: 2, actions: [openChat, dismiss] },
  { maxActions: 1, actions: [openChat] },
])(
  "offers only its own buttons, as many as fit in $maxActions",
  async ({ maxActions, actions }) => {
    const { send, showNotification } = worker({ maxActions });
    await send("push", {
      ...question,
      question: { request_id: "d".repeat(32), mode: "text" },
      actions: [{ action: "reply", type: "text", title: "Reply" }],
    });
    expect(showNotification.mock.calls).toEqual([
      [
        "Croffle",
        { body: "Answer needed.", tag: question.id, data: target, actions },
      ],
    ]);
  },
);

it.each([undefined, {}, { maxActions: 0 }])(
  "shows no buttons where the browser does not support them %#",
  async (support) => {
    const { send, showNotification } = worker(support);
    await send("push", reply);
    expect(showNotification.mock.calls).toEqual([
      ["Croffle", { body: "Reply finished.", tag: reply.id, data: target }],
    ]);
  },
);

it("does not offer Open chat without a valid chat", async () => {
  const { send, showNotification } = worker({ maxActions: 2 });
  await send("push", { ...reply, session_id: "0" });
  expect(showNotification.mock.calls).toEqual([
    ["Croffle", { body: "Reply finished.", tag: reply.id }],
  ]);
});

it("offers only to review a hidden chat's question in the app", async () => {
  const { send, showNotification } = worker({ maxActions: 2 });
  const { title, body } = {
    title: "Bot · Answer needed",
    body: "Open Croffle.",
  };
  await send("push", { ...question, session_id: "0", title, body });
  expect(showNotification).toHaveBeenCalledExactlyOnceWith(title, {
    body,
    tag: question.id,
    data: { ...target, session_id: "0" },
    actions: [review, dismiss],
  });
});

it.each([target.session_id, "0"])(
  "offers only to review an approval in the app (chat %s)",
  async (session_id) => {
    const { send, showNotification, openWindow } = worker({ maxActions: 3 });
    const data = { ...target, session_id };
    await send("push", { ...approval, session_id });
    await send("push", { ...approval, session_id, title: undefined });
    const shown = { tag: question.id, data, actions: [review, dismiss] };
    expect(showNotification.mock.calls).toEqual([
      [approval.title, { ...shown, body: approval.body }],
      ["Croffle", { ...shown, body: "Approval needed." }],
    ]);
    await send("notificationclick", data, "approve");
    expect(openWindow).not.toHaveBeenCalled();
    await send("notificationclick", data, "open");
    expect(openWindow.mock.calls).toEqual([
      [`/#notification=${target.binding}:${session_id}`],
    ]);
  },
);

it.each([
  [question, { session_id: "0", question: { mode: "text" } }, "Answer needed."],
  [reply, { session_id: "0" }, "Reply finished."],
  [reply, { session_id: "0", approval: true }, "Reply finished."],
])(
  "takes only what is reviewed in the app without a chat %#",
  async (alert, change, body) => {
    const { send, showNotification } = worker({ maxActions: 2 });
    await send("push", { ...alert, ...change });
    expect(showNotification).toHaveBeenCalledExactlyOnceWith("Croffle", {
      body,
      tag: alert.id,
    });
  },
);

it("opens the bound Inbox, never an inline action or a URL from the payload", async () => {
  const { send, showNotification, openWindow } = worker({ maxActions: 2 });
  const data = { ...target, session_id: "inbox" };
  await send("push", {
    ...question,
    ...data,
    actions: [{ action: "reply", title: "Reply" }],
    url: "https://other.example.com",
  });
  expect(showNotification).toHaveBeenCalledExactlyOnceWith("Croffle", {
    body: "New activity in your Inbox.",
    tag: question.id,
    data,
    actions: [{ action: "open", title: "Open Inbox" }, dismiss],
  });
  await send("notificationclick", data, "open");
  expect(openWindow).toHaveBeenCalledExactlyOnceWith(
    `/#notification=${target.binding}:inbox`,
  );
});

it.each([reply, approval, { ...question, question: { mode: "text" } }])(
  "refuses an Inbox destination with the wrong action %#",
  async (payload) => {
    const { send, showNotification } = worker();
    await send("push", { ...payload, session_id: "inbox" });
    expect(showNotification).not.toHaveBeenCalled();
  },
);

it("speaks Korean only where the engine names that language", async () => {
  const { send, showNotification } = worker({ maxActions: 2 });
  const inbox = { ...question, session_id: "inbox" };
  for (const alert of [reply, question, { ...approval, title: null }, inbox]) {
    await send("push", { ...alert, language: "ko" });
  }
  await send("push", { ...reply, language: "fr" });
  const shown = showNotification.mock.calls.map(([, options]) => {
    const { body, actions } = options as {
      body: string;
      actions: { title: string }[];
    };
    return [body, ...actions.map(({ title }) => title)];
  });
  expect(shown).toEqual([
    ["답장이 완료됐어요.", "채팅 열기", "닫기"],
    ["답변이 필요해요.", "채팅 열기", "닫기"],
    ["승인이 필요해요.", "확인", "닫기"],
    ["받은 알림에 새 소식이 있어요.", "받은 알림 열기", "닫기"],
    ["Reply finished.", "Open chat", "Dismiss"],
  ]);
});

it("opens the bound chat from the Open chat button", async () => {
  const { send, close, openWindow } = worker();
  await send("notificationclick", target, "open");
  expect(close).toHaveBeenCalledOnce();
  expect(openWindow.mock.calls).toEqual([
    [`/#notification=${target.binding}:${target.session_id}`],
  ]);
});

it.each(["dismiss", "reply", "https://example.com"])(
  "only closes the notification for the action %s",
  async (action) => {
    const { send, matchAll, close, openWindow } = worker();
    await send("notificationclick", target, action);
    expect(close).toHaveBeenCalledOnce();
    expect(matchAll).not.toHaveBeenCalled();
    expect(openWindow).not.toHaveBeenCalled();
  },
);

it("only focuses an app or opens home for a legacy notification", async () => {
  const { send, matchAll, openWindow } = worker();
  const focus = vi.fn().mockResolvedValue(null);
  const postMessage = vi.fn();
  matchAll.mockResolvedValueOnce([
    { url: `${origin}/chats/7`, focus, postMessage },
  ]);
  await send("notificationclick");
  expect(focus).toHaveBeenCalledOnce();
  expect(postMessage).not.toHaveBeenCalled();
  expect(openWindow).not.toHaveBeenCalled();
  await send("notificationclick");
  expect(openWindow.mock.calls).toEqual([["/"]]);
});
