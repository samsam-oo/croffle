import { prepareTheme } from "./features/theme/theme";

const loading = document.querySelector("#root > .boot");

// Once React replaces the strip, its wrapper has no parent. An error then
// must not replace the running app with the startup problem screen.
function showProblem(): void {
  loading?.parentElement?.replaceChildren();
}

window.addEventListener(
  "error",
  (event: Event) => {
    if (
      event instanceof ErrorEvent ||
      event.target instanceof HTMLScriptElement
    ) {
      showProblem();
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

// The app's window never shows its own menu, also on the static screens and if
// the app fails to start; once running, that opens its own first. A finger's
// long press still selects text.
if ("isTauri" in window) {
  window.addEventListener("contextmenu", (event) => {
    if (event.pointerType !== "touch") event.preventDefault();
  });
}

// Keep React and the app in a separate download even in production. The
// saved theme can then reach both static screens if that download fails.
void prepareTheme();
void import("./main")
  .then(({ started }) => started)
  .catch((error: unknown) => {
    showProblem();
    console.error(error);
  });
