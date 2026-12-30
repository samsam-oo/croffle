/** Native capabilities, not this marker, authorize secondary-window IPC. */
export function isQuickChatWindow(): boolean {
  return document.documentElement.dataset["croffleQuickWindow"] === "true";
}
