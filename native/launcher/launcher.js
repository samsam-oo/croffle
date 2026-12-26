/**
 * The app's own screen for choosing the server and pairing with it, shown on
 * first start, on "Change server", and when a server does not load or this
 * device is not paired with it. One field takes a pairing link, or the bare
 * address of a server that is already paired. The app decides what it accepts
 * and moves the window to the server itself; this page only asks and explains.
 *
 * A pairing link is a secret: it leaves the field when it is submitted, and no
 * message repeats what was typed, only the origin read from it.
 */

const PAIRED_HINT = "Already paired? The address is enough.";

const TEXT = {
  setup: {
    title: "Connect to your server",
    lead: () => "Paste the pairing link from your server.",
    hint: PAIRED_HINT,
  },
  edit: {
    title: "Change server",
    lead: () => "Paste the pairing link from the server.",
    hint: PAIRED_HINT,
  },
  failed: {
    title: "Couldn’t connect",
    lead: () => "Try again or use a different address.",
    hint: "",
  },
  pair: {
    title: "Connect to your server",
    lead: (name) => `Paste a pairing link for ${name}.`,
    hint: "",
  },
  pair_failed: {
    title: "Couldn’t pair",
    lead: (name) => `Paste a new pairing link for ${name}.`,
    hint: "",
  },
};

/** Problems of what was entered, which mark the field. */
const FIELD_ERRORS = [
  "empty",
  "invalid",
  "incomplete",
  "insecure",
  "not_engine",
  "pairing_required",
];

/** Scheme, host, port, and the fragment of a pairing link; nothing else. */
const ADDRESS =
  /^(?:(https?):\/\/)?([a-z0-9.-]+|\[[0-9a-f:.]+\])(:[0-9]{1,5})?\/?(#pair=[0-9a-f]{64})?$/i;
/** Part of a pairing link, or a token alone. */
const LINK_PART = /#|[0-9a-f]{16}/i;
/** A mistyped address that may stay in the field to be corrected. */
const CORRECTABLE = /^[a-z0-9 .,:;/[\]_-]*$/i;

const byId = (id) => document.getElementById(id);
const field = byId("address");
const connectButton = byId("connect");
const backButton = byId("back");

/** @type {"setup" | "resume" | "edit" | "failed" | "pair" | "pair_failed"} */
let mode = "setup";
/** The origin the app remembers, null before the first one. */
let saved = null;
/** Whether going back to `saved` would only ask for a pairing link again. */
let savedUnpaired = false;
/** Whether the app is connecting; the page then takes no input. */
let pending = false;

// Async, so a page without the app's interface gets a rejection as well.
async function invoke(command, args) {
  return window.__TAURI_INTERNALS__.invoke(command, args);
}

/**
 * What `text` stands for: its origin, https when it names no scheme, and
 * whether it is a pairing link. Null for anything else, also for what a URL
 * parser would quietly turn into an address. A link has to name its scheme.
 */
function parse(text) {
  const match = ADDRESS.exec(text);
  if (match === null) return null;
  const [, scheme, host, port = "", fragment] = match;
  const link = fragment !== undefined;
  if (link && scheme === undefined) return null;
  // A pairing token alone also reads as a host name.
  if (/^[0-9a-f]{16,}$/i.test(host)) return null;
  try {
    const url = new URL(`${scheme ?? "https"}://${host}${port}`);
    // Such as 127.1, which stands for another address than it shows.
    if (!host.startsWith("[") && url.hostname !== host.toLowerCase()) {
      return null;
    }
    return { origin: url.origin, link, assumed: scheme === undefined };
  } catch {
    return null;
  }
}

/** An origin as people say it: https goes without saying. */
function shortName(origin) {
  return origin.replace(/^https:\/\//, "");
}

/** The message for `code`; `entered` is what was submitted, as parsed. */
function describe(code, entered) {
  const link = entered?.link === true;
  switch (code) {
    case "empty":
      return "Paste a pairing link or enter an address.";
    case "invalid":
      return "Enter an address like https://engine.example.com.";
    case "incomplete":
      return "That pairing link isn’t complete. Copy all of it.";
    case "insecure":
      return "Use https://. Plain http:// needs localhost or a private IP.";
    case "unreachable":
      if (link) {
        return "No answer. Check your connection and paste the link again.";
      }
      // Only these may use plain http, and https is assumed when left out.
      return /^https:\/\/(?:localhost|[\d.]+|\[.*\])(?::\d+)?$/.test(
        entered?.origin,
      )
        ? "No answer. For plain HTTP, start the address with http://."
        : "No answer. Check the address and your connection.";
    case "not_engine":
      return "This address answered, but not as a croffle server.";
    case "not_loaded":
      return "croffle didn’t load. Check the connection and try again.";
    case "pairing_required":
      return "This device isn’t paired yet. Paste the full pairing link.";
    case "not_paired":
      return "Pairing didn’t finish. The link may be used or expired.";
    default:
      return link
        ? "Couldn’t connect just now. Paste the link again."
        : "Couldn’t connect just now. Try again.";
  }
}

function showError(code, entered = null) {
  byId("hint").textContent = "";
  byId("error").textContent = describe(code, entered);
  if (FIELD_ERRORS.includes(code)) {
    field.setAttribute("aria-invalid", "true");
    focusField();
  }
}

/** Follows the field: no old error, where it leads, and the way back. */
function readField() {
  const typed = field.value.trim().toLowerCase();
  const entered = parse(typed);
  let hint = TEXT[mode].hint;
  if (entered?.link) {
    hint = `Pairs with ${shortName(entered.origin)}`;
  } else if (
    entered?.assumed &&
    // Not while a scheme is still being typed.
    !"https://".startsWith(typed) &&
    !"http://".startsWith(typed)
  ) {
    hint = `Connects to ${entered.origin}`;
  }
  byId("error").textContent = "";
  field.removeAttribute("aria-invalid");
  byId("hint").textContent = hint;
  backButton.toggleAttribute(
    "data-idle",
    mode !== "edit" && entered?.origin === saved,
  );
}

/** With a mouse or trackpad only: on a phone it would call up the keyboard. */
function focusField() {
  if (window.matchMedia("(pointer: fine)").matches) field.focus();
}

/** `address` is an origin, or empty. */
function showForm(nextMode, address) {
  mode = nextMode;
  if (mode === "pair" || mode === "pair_failed") {
    savedUnpaired ||= address === saved;
  }
  field.value = address;
  byId("title").textContent = TEXT[mode].title;
  byId("lead").textContent = TEXT[mode].lead(shortName(address));
  backButton.hidden = saved === null || savedUnpaired;
  if (saved !== null) {
    byId("back-label").textContent = `Back to ${shortName(saved)}`;
  }
  byId("resume").hidden = true;
  byId("setup").hidden = false;
  readField();
}

function setPending(next, origin) {
  pending = next;
  // Not `disabled`, which would drop the focus.
  field.readOnly = next;
  for (const button of [connectButton, backButton]) {
    button.setAttribute("aria-disabled", String(next));
  }
  byId("connect-label").textContent = next ? "Connecting…" : "Connect";
  byId("status").textContent = next
    ? `Connecting to ${shortName(origin)}…`
    : "";
}

/**
 * Asks the app to open `address`, a bare address or a pairing link, which
 * `entered` describes. Once it agrees, the window leaves this page, which
 * keeps showing that it connects until then; when the server's page does not
 * start or cannot pair, the app loads this one again and says so.
 */
async function connect(address, entered = parse(address)) {
  const { origin } = entered;
  setPending(true, origin);
  try {
    await invoke("connect_server", { address });
  } catch (code) {
    setPending(false, origin);
    if (mode === "resume" || origin === saved) {
      showForm(code === "pairing_required" ? "pair" : "failed", origin);
      focusField();
    }
    showError(code, entered);
  }
}

async function start() {
  let info;
  try {
    info = await invoke("server_info");
  } catch {
    showForm("setup", "");
    showError("unavailable");
    return;
  }
  saved = info.saved;
  if (info.mode === "resume") {
    mode = "resume";
    byId("resume").hidden = false;
    byId("resume-status").textContent =
      `Connecting to ${shortName(info.address)}…`;
    await connect(info.address);
    return;
  }
  showForm(info.mode, info.address);
  if (info.mode === "failed") showError("not_loaded");
  if (info.mode === "pair_failed") showError("not_paired");
  focusField();
  if (document.activeElement === field) field.select();
}

byId("form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (pending) return;
  const typed = field.value.trim();
  if (typed === "") {
    showError("empty");
    return;
  }
  const entered = parse(typed);
  if (entered === null) {
    const linkPart = LINK_PART.test(typed);
    if (linkPart || !CORRECTABLE.test(typed)) field.value = "";
    readField();
    showError(linkPart ? "incomplete" : "invalid");
    return;
  }
  // From here on the field shows where it leads, without the token. The app
  // gets what was typed and checks it itself.
  field.value = entered.origin;
  readField();
  void connect(typed, entered);
});

backButton.addEventListener("click", () => {
  if (pending) return;
  field.value = saved;
  readField();
  void connect(saved);
});

field.addEventListener("input", readField);

// A pasted link replaces the address that is already there, wherever the
// cursor is: on a phone it is hard to select first.
field.addEventListener("paste", (event) => {
  if (pending) return;
  // Without line breaks, as the field itself would take it.
  const pasted = (event.clipboardData?.getData("text/plain") ?? "")
    .replace(/[\r\n]+/g, "")
    .trim();
  if (!parse(pasted)?.link) return;
  event.preventDefault();
  field.value = pasted;
  readField();
});

// The iOS keyboard has no Done button here: a touch beside the controls
// closes it.
byId("setup").addEventListener(
  "touchend",
  (event) => {
    if (event.target.closest("input, label, button") === null) field.blur();
  },
  { passive: true },
);

// iOS lays the keyboard over the page and may pan to the field; the form
// takes the part that stays visible. Zoomed in, that part says nothing.
const viewport = window.visualViewport;
function fitViewport() {
  if (viewport.scale > 1.01) return;
  const { style } = document.documentElement;
  style.setProperty("--visible-top", `${Math.max(0, viewport.offsetTop)}px`);
  style.setProperty("--visible-height", `${viewport.height}px`);
}
viewport.addEventListener("scroll", fitViewport);
viewport.addEventListener("resize", () => {
  fitViewport();
  if (document.activeElement === field) {
    field.scrollIntoView({ block: "nearest" });
  }
});
fitViewport();

// Back from a server's page with this one kept as it was left: ask anew.
window.addEventListener("pageshow", (event) => {
  if (event.persisted) window.location.reload();
});

void start();
