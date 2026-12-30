import type { Area } from "../messages";

export default {
  "roster.fork.busy": "A reply is still being written. Fork once it is done.",
  "roster.fork.denied":
    "This device may not fork chats. Pair it again and retry.",
  "roster.fork.failed":
    "Could not fork the chat. Check the connection and try again.",
  "roster.fork.label": "Fork",
  "roster.fork.limited": "Too many chats or requests. Wait a moment and retry.",
  "roster.fork.refused": "This cannot be forked.",
  "roster.hidden": "Hid {title}",
  "roster.shown": "Showing {title} again",
} as const satisfies Area<"roster">;
