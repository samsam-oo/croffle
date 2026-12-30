import type { Area } from "../messages";

export default {
  "ai.images.about":
    "Only Codex can make pictures. Prompts and reference pictures go to OpenAI and use that account's image allowance.",
  "ai.images.accounts": "Accounts for pictures",
  "ai.images.add": "Add account",
  "ai.images.allAdded": "Every Codex account is in the list.",
  "ai.images.auto": "Automatic",
  "ai.images.auto.hint":
    "This bot's own Codex accounts first, then your other Codex accounts.",
  "ai.images.chosen": "Choose accounts",
  "ai.images.full": {
    one: "Up to {count} account.",
    other: "Up to {count} accounts.",
  },
  "ai.images.missing": "This bot's image generation is not available yet.",
  "ai.images.name": "image generation",
  "ai.images.noAccounts": "No Codex account yet.",
  "ai.images.noAccounts.failed": "The accounts are not available right now.",
  "ai.images.noAccounts.hint": "Add one in AI Accounts to make pictures.",
  "ai.images.noneLeft": "No chosen account is left.",
  "ai.images.noneLeft.hint":
    "This bot cannot make pictures until you add an account or choose Automatic.",
  "ai.images.off": "Off",
  "ai.images.signedOut":
    "Signed out, so it is skipped. Sign in again in AI Accounts.",
  "ai.images.stale": "Could not refresh the image generation settings.",
  "ai.images.unavailable":
    "The image generation settings are not available right now.",
  "ai.images.unsaved": "Saved once you choose an account.",
  "ai.order.account": "Account {number}",
  "ai.order.drag": "Drag to reorder",
  "ai.order.fallback": "Fallback",
  "ai.order.moveDown": "Move down",
  "ai.order.moveDown.label": "Move {number} down",
  "ai.order.moveUp": "Move up",
  "ai.order.moveUp.label": "Move {number} up",
  "ai.order.primary": "Primary",
  "ai.order.remove": "Remove",
  "ai.order.remove.label": "Remove {number}",
  "ai.order.unchosen": "Choose an account",
  "ai.policy.limited": "Not saved: too many changes. Retry in a moment.",
  "ai.policy.refused": "Not saved: the engine refused this choice.",
  "ai.policy.replaced": "Changed on another device.",
  "ai.policy.retry": "Retry",
  "ai.policy.retryLoading": "Retry loading {name}",
  "ai.policy.retrySaving": "Retry saving {name}",
  "ai.policy.saved": "Saved.",
  "ai.policy.saving": "Saving…",
  "ai.policy.unreachable": "Not saved: the engine is unreachable.",
} as const satisfies Area<"ai">;
