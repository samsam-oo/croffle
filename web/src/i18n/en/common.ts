import type { Area } from "../messages";

export default {
  "common.cancel": "Cancel",
  "common.close": "Close",
  "common.general": "General",
  "common.loading": "Loading…",
  "common.newChat": "New chat",
  "common.tryAgain": "Try again",
} as const satisfies Area<"common">;
