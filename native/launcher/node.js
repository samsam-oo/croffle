// One local window, one question from the app. Even the names in its
// checked summary are text only, never markup, links or button labels.
import { setLanguage, t } from "./text.js";

const byId = (id) => document.getElementById(id);
const cancel = byId("cancel");
const accept = byId("accept");

function fail(title) {
  document.body.classList.add("notice");
  byId("actions").hidden = true;
  byId("review").hidden = true;
  byId("title").textContent = t(title);
  byId("error").textContent = t("Close this window and try again.");
}

function append(parent, tag, text) {
  const element = document.createElement(tag);
  element.textContent = text;
  parent.append(element);
}

async function start() {
  const request = window.__TAURI_INTERNALS__.invoke("node_prompt");

  // Escape can arrive before the question. Send at most one answer and
  // leave closing the window to the app, including on a cancellation.
  async function answer(accepted) {
    if (cancel.disabled) return;
    cancel.disabled = true;
    accept.disabled = true;
    try {
      const { id } = await request;
      await window.__TAURI_INTERNALS__.invoke("node_answer", { id, accepted });
    } catch {
      fail("Couldn’t send your answer");
    }
  }

  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    void answer(false);
  });

  const prompt = await request;
  if (cancel.disabled) return;
  // The window is in one language, that of the question.
  setLanguage(prompt.language);
  byId("title").textContent = prompt.title;
  const details = byId("details");
  for (const { label, value } of prompt.details) {
    append(details, "dt", label);
    append(details, "dd", value);
  }
  const paragraphs = byId("paragraphs");
  for (const text of prompt.paragraphs) append(paragraphs, "p", text);

  if (prompt.accept === null) {
    document.body.classList.add("notice");
    cancel.textContent = t("Close");
  } else {
    cancel.textContent = t("Cancel");
    accept.textContent = prompt.accept;
    accept.addEventListener("click", (event) => {
      if (event.isTrusted) void answer(true);
    });
    accept.hidden = false;
  }
  cancel.addEventListener("click", () => void answer(false));
  byId("actions").hidden = false;
  cancel.focus();
}

// A dropped URL must never replace the review.
document.addEventListener("dragover", (event) => event.preventDefault());
document.addEventListener("drop", (event) => event.preventDefault());

// No menu of the webview's own, such as Reload; there is no text to edit.
document.addEventListener("contextmenu", (event) => event.preventDefault());

start().catch(() => fail("Couldn’t open this request"));
