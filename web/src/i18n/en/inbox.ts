import type { Area } from "../messages";

export default {
  "inbox.markRead": "Mark as read",
  "inbox.markResolved": "Mark resolved",
} as const satisfies Area<"inbox">;
