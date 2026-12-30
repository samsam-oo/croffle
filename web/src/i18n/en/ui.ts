import type { Area } from "../messages";

export default {
  "ui.zoomIn": "Zoom in",
  "ui.zoomOut": "Zoom out",
} as const satisfies Area<"ui">;
