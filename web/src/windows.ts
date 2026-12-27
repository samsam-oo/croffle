/** WebView2 marks the root before the page's modules run. */
export function inWindowsApp(): boolean {
  return document.documentElement.dataset["croffleWindows"] === "true";
}
