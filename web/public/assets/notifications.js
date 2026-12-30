// Keep only the routing fields in notification.data, and validate them again
// at click time: the notification can outlive the worker and the pairing.
// "0" and "inbox" are fixed app destinations, not chats.
function openTarget(value) {
  const binding = value?.binding;
  const session = value?.session_id;
  if (
    typeof binding !== "string" ||
    !/^[0-9a-f]{32}$/.test(binding) ||
    typeof session !== "string" ||
    (session !== "inbox" &&
      (!/^(?:0|[1-9]\d{0,18})$/.test(session) ||
        BigInt(session) > 9223372036854775807n))
  ) {
    return null;
  }
  return { binding, session_id: session };
}

// The engine supplies the finished plain text. Count Unicode scalars, not
// UTF-16 units, and reject malformed previews as a pair rather than editing.
function previewText(value, length) {
  return (
    typeof value === "string" &&
    length.test(value) &&
    /\S/.test(value) &&
    !/[\p{Cc}\p{Cf}\p{Cs}\p{Default_Ignorable_Code_Point}]/u.test(value)
  );
}

// The engine's words for a push in the language of this device, which it
// names; English without one or with another. Not built, so not in src/i18n.
const english = {
  openChat: "Open chat",
  review: "Review",
  openInbox: "Open Inbox",
  dismiss: "Dismiss",
  replyFinished: "Reply finished.",
  answerNeeded: "Answer needed.",
  approvalNeeded: "Approval needed.",
  inbox: "New activity in your Inbox.",
};
const korean = {
  openChat: "채팅 열기",
  review: "확인",
  openInbox: "받은 알림 열기",
  dismiss: "닫기",
  replyFinished: "답장이 완료됐어요.",
  answerNeeded: "답변이 필요해요.",
  approvalNeeded: "승인이 필요해요.",
  inbox: "받은 알림에 새 소식이 있어요.",
};

globalThis.addEventListener("push", (event) => {
  let message;
  try {
    message = event.data?.json();
  } catch {
    return;
  }
  if (typeof message?.id !== "string" || !/^[\w-]{1,64}$/.test(message.id))
    return;
  const texts = message.language === "ko" ? korean : english;
  const approval =
    message.kind === "answer_needed" && message.approval === true;
  let body;
  switch (message.kind) {
    case "reply_finished":
      body = texts.replyFinished;
      break;
    case "answer_needed":
      body = approval ? texts.approvalNeeded : texts.answerNeeded;
      break;
    default:
      return;
  }
  let target = openTarget(message);
  // What a hidden chat waits for is only reviewed in the app.
  if (
    target?.session_id === "0" &&
    (message.kind !== "answer_needed" || message.question !== undefined)
  )
    target = null;
  if (target?.session_id === "inbox") {
    if (
      message.kind !== "answer_needed" ||
      message.approval !== undefined ||
      message.question !== undefined ||
      message.scheduled !== undefined
    )
      return;
    body = texts.inbox;
  }
  const options = { body, tag: message.id };
  if (target) {
    options.data = target;
    const slots = globalThis.Notification?.maxActions;
    const open =
      target.session_id === "inbox"
        ? texts.openInbox
        : approval || target.session_id === "0"
          ? texts.review
          : texts.openChat;
    // Fixed buttons, never from a push. No reply field: the worker has no
    // device key to send one with. No button decides an approval either.
    // Browsers that show fewer keep the first.
    const actions = [
      { action: "open", title: open },
      { action: "dismiss", title: texts.dismiss },
    ];
    if (slots > 0) options.actions = actions.slice(0, slots);
  }
  let title = "Croffle";
  if (
    target &&
    previewText(message.title, /^.{1,96}$/u) &&
    previewText(message.body, /^.{1,120}$/u)
  ) {
    title = message.title;
    options.body = message.body;
  }
  event.waitUntil(globalThis.registration.showNotification(title, options));
});

async function openApp(target) {
  // The app itself is outside this worker's /assets/ scope.
  const windows = await globalThis.clients.matchAll({
    type: "window",
    includeUncontrolled: true,
  });
  for (const client of windows) {
    const url = new URL(client.url);
    if (
      client.frameType === "nested" ||
      url.origin !== globalThis.location.origin ||
      !(url.pathname === "/" || /^\/(chats|settings)(\/|$)/.test(url.pathname))
    ) {
      continue;
    }
    try {
      await client.focus();
    } catch {
      // A window can close between enumeration and focus.
      continue;
    }
    // Never reload a tab with drafts. Only the page can check its current
    // pairing before opening /chats/<id>; the worker has no device key.
    if (target)
      client.postMessage({ type: "croffle-notification-open", ...target });
    return;
  }
  // A new page has no message listener yet. Bootstrap consumes this fragment
  // before rendering and checks the same binding as for a running page.
  return globalThis.clients.openWindow(
    target ? `/#notification=${target.binding}:${target.session_id}` : "/",
  );
}

globalThis.addEventListener("notificationclick", (event) => {
  event.notification.close();
  // Empty for a click on the notification itself. Dismiss, or a button this
  // worker does not know, only closes it.
  if (event.action && event.action !== "open") return;
  event.waitUntil(openApp(openTarget(event.notification.data)));
});
