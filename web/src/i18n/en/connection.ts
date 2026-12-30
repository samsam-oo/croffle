import type { Area } from "../messages";

export default {
  "connection.takenBack":
    "Messages in this chat were taken back before the engine confirmed it.",
} as const satisfies Area<"connection">;
