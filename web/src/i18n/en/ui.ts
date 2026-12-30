import type { Area } from "../messages";

export default {
  "ui.zoomIn": "Zoom in",
  "ui.zoomOut": "Zoom out",
  "ui.settings.returnToChat": "Return to chat",
  "ui.settings.previous": "Back within settings",
  "ui.settings.next": "Forward within settings",
  "ui.settings.recentBots": "Recent bots",
  "ui.settings.allBots": "All bots",
  "ui.settings.chooseBot": "Choose bot",
} as const satisfies Area<"ui">;
