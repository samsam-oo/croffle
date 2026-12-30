import type { Area } from "../messages";

export default {
  "people.message": "Message",
  "people.accept": "Accept",
  "people.decline": "Decline",
  "people.cancelRequest": "Cancel request",
  "people.removeFriend": "Remove friend",
  "people.block": "Block",
  "people.unblock": "Unblock",
  "people.blockTitle": "Block {name}?",
  "people.removeTitle": "Remove {name} as a friend?",
  "people.endingNote": "Bot sharing ends and shared chats close.",
  "people.cancel": "Cancel",
} as const satisfies Area<"people">;
