import type { Area } from "../messages";

export default {
  "ui.zoomIn": "Zoom in",
  "ui.zoomOut": "Zoom out",
  "ui.discard.title": "Discard your changes?",
  "ui.discard.detail": "What you did not save will be lost.",
  "ui.discard.keep": "Keep editing",
  "ui.discard.confirm": "Discard",
  "ui.copied": "Copied",
  "ui.secondPress": "Confirm",
  "ui.secondPress.of": "Confirm: {action}",
  "ui.settings.returnToChat": "Return to chat",
  "ui.settings.previous": "Back within settings",
  "ui.settings.next": "Forward within settings",
  "ui.settings.allBots": "All bots",
} as const satisfies Area<"ui">;
