/**
 * Marks the page dark before its first paint, so that no other theme flashes
 * up. A classic script in <head> (vite.config.ts), as a module would run after
 * that: it can import nothing, and repeats what theme.ts and preferences.ts
 * go by. Those take over with the app's answer.
 */
{
  const root = document.documentElement;
  const { crofflePreferences, croffleSystemTheme, croffleWindows } =
    root.dataset;
  const kept = crofflePreferences === "true";
  // An older Mac app has marked a saved Dark itself. The others show the page
  // a saved theme as the system's.
  if (!kept || croffleSystemTheme === "true" || croffleWindows === "true") {
    let theme: string | null = null;
    try {
      if (!kept) theme = localStorage.getItem("croffle.theme");
    } catch {
      // Storage denied: as without a choice.
    }
    root.classList.toggle(
      "dark",
      theme === "dark" ||
        (theme !== "light" &&
          window.matchMedia("(prefers-color-scheme: dark)").matches),
    );
  }
}
