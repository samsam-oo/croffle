import type { Area } from "../messages";

export default {
  "roster.hidden": "Hid {title}",
  "roster.shown": "Showing {title} again",
} as const satisfies Area<"roster">;
