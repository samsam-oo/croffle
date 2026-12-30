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
} as const satisfies Area<"app">;
