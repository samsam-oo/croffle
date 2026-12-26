/**
 * Runs before main.tsx for the static screens of index.html (boot.css). It
 * imports nothing, so in development it does not wait for React; the
 * production build puts it at the start of the app's bundle.
 */

const loading = document.querySelector("#root > .boot");

// On a script failure before the first render, empty #root to show the
// problem screen. Once React replaces the strip, its wrapper has no parent.
window.addEventListener(
  "error",
  (event: Event) => {
    if (
      event instanceof ErrorEvent ||
      event.target instanceof HTMLScriptElement
    ) {
      loading?.parentElement?.replaceChildren();
    }
  },
  true,
);

// The links alone would drop the fragment, and with it a pairing link that
// was not read yet.
for (const link of document.querySelectorAll(".boot a")) {
  link.addEventListener("click", (event) => {
    event.preventDefault();
    window.location.reload();
  });
}
