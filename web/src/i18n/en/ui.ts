import type { Area } from "../messages";

export default {
  "ui.zoomIn": "Zoom in",
  "ui.zoomOut": "Zoom out",
  "ui.settings.returnToChat": "Return to chat",
  "ui.settings.previous": "Back within settings",
  "ui.settings.next": "Forward within settings",
  "ui.settings.allBots": "All bots",
} as const satisfies Area<"ui">;
