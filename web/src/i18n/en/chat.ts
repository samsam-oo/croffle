import type { Area } from "../messages";

export default {
  "chat.copy.code": "Copy code",
  "chat.copy.table": "Copy table",
  "chat.copy.done": "Copied.",
  "chat.copy.failed": "Copy failed.",
  "chat.profile.open": "Open profile",
  "chat.profile.openFor": "Open profile for",
  "chat.tools.failed": "failed",
  "chat.tools.lastFailed": "last one failed",
} as const satisfies Area<"chat">;
