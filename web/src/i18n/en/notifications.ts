import type { Area } from "../messages";

export default {
  "notifications.title": "Notifications",
  "notifications.device": "This device",
  "notifications.categories": "Notifications to receive",
  "notifications.categories.hint":
    "New messages in chats with friends alert you too.",
  "notifications.phone": "Notify your phone",
  "notifications.security": "Security · key-read alerts",
  "notifications.security.hint":
    "Notify you when a bot reads a key from the Vault.",
  "notifications.test": "Test notification",
  "notifications.test.hint": "Check that notifications reach this device.",
  "notifications.test.action": "Send a test notification",
  "notifications.test.body":
    "This is a test. This device can get notifications.",
  "notifications.test.sending": "Sending a test…",
  "notifications.test.leave":
    "Go to the home screen now. The test is sent in a few seconds, and an open app shows no alert.",
  "notifications.test.sent":
    "Test sent. If it does not appear soon, check this device's notification settings.",
  "notifications.test.sent.phone":
    "Test sent. It does not appear while Croffle is open. If you left the app and saw nothing, check this device's notification settings.",
  "notifications.test.generic":
    "Test sent. This device can only show it as a general “Answer needed” alert, and not while Croffle is open.",
  "notifications.test.local":
    "Test handed to this computer. If it does not appear, check the system's notification settings and focus mode.",
  "notifications.test.tab":
    "Test sent to this tab. This browser gets notices only while the tab is open.",
  "notifications.test.tooSoon": {
    one: "Not sent. Try again in {count} second.",
    other: "Not sent. Try again in {count} seconds.",
  },
  "notifications.test.denied":
    "Not sent. This device does not allow notifications from Croffle.",
  "notifications.test.notConfigured":
    "Not sent. This engine has no notification gateway.",
  "notifications.test.notConfigured.web":
    "Not sent. This engine offers Web Push only over HTTPS.",
  "notifications.test.notEnabled":
    "Not sent. Turn on “Notify this device” first.",
  "notifications.test.gone":
    "Not sent. This device's registration had expired. Croffle is renewing it. Try again in a minute.",
  "notifications.test.refused":
    "Not sent. The push service refused it. Check the engine's notification setup.",
  "notifications.test.unavailable":
    "Not sent. The push service is busy or could not be reached. Try again later.",
  "notifications.test.unsupported":
    "Not sent. This device cannot get notifications here.",
  "notifications.test.offline": "Not sent. Connect to the engine first.",
  "notifications.test.old":
    "Not sent. Update the engine to send test notifications.",
  "notifications.test.failed":
    "Could not confirm that the test was sent. If none arrived, try again.",
  "notifications.notify": "Notify this device",
  "notifications.notify.hint": "Also while the app is closed.",
  "notifications.notify.hint.windows":
    "Also while the window is closed, as long as the app is running.",
  "notifications.checking": "Checking",
  "notifications.unknown": "Not known right now.",
  "notifications.offline": "Connect to the engine to see this.",
  "notifications.turnOff": "Turn off",
  "notifications.noGateway": "This engine has no notification gateway.",
  "notifications.notSetUp": "Not set up",
  "notifications.tabOnly": "Only while this tab is open.",
  "notifications.turningOn": "Turning on…",
  "notifications.turningOff": "Turning off…",
  "notifications.offlineOn": "Connect to the engine to turn this on.",

  "notifications.check.web":
    "Could not check Web Push. Make sure the engine is reachable over HTTPS.",
  "notifications.check.app":
    "Could not check the notifications of this device.",
  "notifications.renew":
    "Notifications may not arrive: this device could not register again.",
  "notifications.delivery.windows":
    "Windows could not show an alert. Allow Croffle in Settings → System → Notifications.",
  "notifications.delivery.mac":
    "This Mac could not show an alert. Check notifications in System Settings.",
  "notifications.on.android":
    "Could not turn on notifications. Check your connection and Google Play services.",
  "notifications.on.web":
    "Could not turn on Web Push. Check site permissions. Safari also needs CROFFLE_WEB_PUSH_SUBJECT.",
  "notifications.on.app": "Could not turn on notifications.",
  "notifications.off": "Could not turn off notifications.",
  "notifications.leave":
    "Notifications are off, but the notification gateway could not be told yet.",
  "notifications.denied.windows":
    "Allow Croffle in Windows Settings → System → Notifications.",
  "notifications.denied.web":
    "Allow notifications for this site in your browser settings.",
  "notifications.denied.android":
    "Allow notifications in Android Settings → Apps → Croffle → Notifications.",
  "notifications.denied.mac":
    "Allow Croffle in System Settings → Notifications.",
  "notifications.denied.ios":
    "Allow notifications for Croffle in the Settings app.",
  "notifications.mismatch":
    "This app does not work with this engine's notification gateway.",
  "notifications.unsupported.web":
    "This browser has no Web Push. On iPhone, add Croffle to your Home Screen.",
  "notifications.unsupported.app": "This app does not support notifications.",
  "notifications.unsupported.version":
    "This version of the app cannot get notifications. Update it.",

  "notifications.kind.answer": "Answer needed",
  "notifications.kind.approval": "Approval needed",
  "notifications.kind.scheduled": "Scheduled",
  "notifications.kind.reply": "New reply",
  "notifications.kind.message": "New message",
  "notifications.kind.inbox": "Inbox",
  "notifications.openChat": "Open chat",
  "notifications.openInbox": "Open Inbox",
  "notifications.openChannelApprovals": "Open channel approvals",
  "notifications.dismiss": "Dismiss",
  "notifications.quickActions": "Quick actions",
  "notifications.reply": "Reply",
  "notifications.replyTo": "Reply to {name}",
  "notifications.answer": "Answer",
  "notifications.yourAnswer": "Your answer",
  "notifications.yes": "Yes",
  "notifications.no": "No",
  "notifications.choose": "Choose an answer",
  "notifications.choices": "Choices",
  "notifications.review": "Review",
  "notifications.openInChat": "Open in chat",
  "notifications.send": "Send",

  "notifications.failed.reply": "Reply not sent",
  "notifications.failed.answer": "Answer not sent",
  "notifications.problem.notSent":
    "Not sent. Check the connection and try again.",
  "notifications.problem.oldPairing":
    "This notification is from an earlier connection. Nothing was sent.",
  "notifications.problem.needsChat": "Open the chat to answer this question.",
  "notifications.problem.noAnswer": "Write an answer.",
  "notifications.problem.oneLine": "Write your answer on one line.",
  "notifications.problem.noMessage": "Write a message.",
  "notifications.problem.nul": "Remove the NUL character (U+0000) to send.",
  "notifications.problem.tooLong": "Too long: {size} of {max} bytes.",
  "notifications.problem.command": "Open the chat to send a command.",
  "notifications.problem.choices": "Could not load the choices. Try again.",
  "notifications.problem.review": "Open Croffle to review this request.",
  "notifications.problem.unreadable":
    "It could not be read. Open the chat and send it again.",
  "notifications.problem.openChat": "Open the chat and try again.",
  "notifications.problem.unknown": "Something went wrong. Try again.",
  "notifications.problem.replyLate":
    "Not sent. The engine did not answer in time.",
  "notifications.problem.answerLate":
    "No answer in time. Check the chat before you try again.",
} as const satisfies Area<"notifications">;
