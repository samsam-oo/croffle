import type { Area } from "../messages";

export default {
  "app.friend.title": "Add a friend",
  "app.friend.hint":
    "Paste this address in Friends → Add friend on your server.",
  "app.friend.copyManually": "Copy address manually",
  "app.friend.copied": "Copied",
  "app.friend.copy": "Copy address",
  "app.pairFirst": "Pair this app with your server first.",
  "app.serverSetupFailed": "Could not open the server setup. Try again.",
  "app.quickChat.title": "New chat",
  "app.quickChat.noBots": "Open croffle and add a bot to start a quick chat.",
  "app.quickChat.pairFirst":
    "Open croffle and pair this device with your server first.",
  "app.quickChat.openApp": "Open croffle",
  "app.quickChat.openFailed": "Could not open croffle. Try Open in app again.",
} as const satisfies Area<"app">;
