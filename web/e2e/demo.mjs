/**
 * End-to-end demo of the M4 app against the real release binaries.
 *
 *   DATABASE_URL=postgres://... node web/e2e/demo.mjs
 *
 * Needs: `cargo build --workspace --release` (target/release/croffle-engine
 * and croffle-node), `pnpm --dir web run build` (web/dist), an empty
 * PostgreSQL database in DATABASE_URL that this run may migrate, and the
 * Playwright Chromium headless shell (`pnpm --dir web exec playwright
 * install --only-shell chromium`). `pnpm quality` provides all of this with
 * a throwaway database and an isolated HOME.
 *
 * The run starts the engine on a random loopback port with the Echo AI
 * adapter, serving web/dist; checks that a node link from
 * `croffle-engine pair node` pasted into the device pairing form is refused
 * without creating anything; pairs a device through the pairing form; opens
 * Add node in the app, checks its install and pair commands for every OS
 * (accessible, no link, token, or origin in them), and copies the one-time
 * node link with the dialog's button; checks that an unpaired browser
 * refuses that link as a device link without spending it; pairs the node
 * with it through `croffle-node pair` on stdin with no state variable set,
 * so the state lands on the default path in a 0700 directory as a 0600
 * file; and grants the node in the app.
 * It then checks Echo chat, `/run` output, a denied and an approved risky
 * action, that `/say` and `/react` typed by the user are plain chat that
 * Echo repeats, the first-use usage report question (opted out) and Settings with
 * the optional OLLO login absent, an account added in Settings while the
 * engine's PATH has no AI CLI (its sign-in reports the missing tool, and
 * closing it removes the new account and leaves no profile directory), the
 * AI sign-in from chat with the fake CLIs of web/e2e/fakes.mjs (the
 * "Getting started" hint and the Connect AI card; a Codex sign-in showing
 * its device code, cancelled with its profile directory gone at once and
 * its account dropped; a Claude Code sign-in on a 390px screen whose wrong
 * code fails readably, then succeeds on retry, switching the untouched
 * Echo default to Claude Code with the confirmation in chat and the header
 * naming the account; the quick switch back to Echo), the AI settings
 * (the signed-in account renamed, a bot's provider and model saved,
 * reloaded, and set back to Echo, the account removed with no profile
 * directory left; Settings also fits a 320px screen), the live viewer
 * against a loopback mock
 * VNC server (view-only preview, takeover input), a second device paired
 * from a `#pair=` link seeing the same conversation and the engine-wide
 * answer, revoked from the first, the stored key
 * surviving a browser restart without pairing again, accessibility with axe
 * in both themes and on a narrow screen (Settings once its entry animations
 * ended), no horizontal page scrolling on a narrow screen or in Settings,
 * and that no request leaves the engine origin, carries a key in its URL,
 * or sends a usage report.
 *
 * Everything runs in a private temporary directory that is deleted at the
 * end, also after a failure; every child process gets an empty HOME inside
 * it and no XDG or state variables. Pairing links, tokens, and keys are never
 * printed; diagnostics are redacted. No vendor page is opened: the sign-in
 * link is checked, never followed, and the fake CLIs answer only sign-in
 * and status commands. The fake sign-in link, codes, and credential must
 * not appear in the engine's output, and the link and codes are gone from
 * the page once a sign-in ends. The whole run is bounded by RUN_TIMEOUT_MS.
 * Set CROFFLE_E2E_SCREENSHOTS to an existing absolute directory outside the
 * repository to save screenshots there; sign-in links and codes (elements
 * marked `data-sensitive`) are masked in them.
 *
 * Exit status: 0 when every check passed, 1 otherwise.
 */
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { setTimeout as sleep } from "node:timers/promises";

import { AxeBuilder } from "@axe-core/playwright";
import { chromium } from "playwright";

import {
  CLAUDE_CODE,
  CLAUDE_URL,
  CODEX_CODE,
  CODEX_URL,
  SIGN_IN_VALUES,
  installFakeClis,
} from "./fakes.mjs";
import { FRAME_COLOR, startMockRfb } from "./rfb.mjs";

const REPO = path.resolve(import.meta.dirname, "../..");
const EXE = process.platform === "win32" ? ".exe" : "";
const ENGINE_BIN = path.join(REPO, "target/release", `croffle-engine${EXE}`);
const NODE_BIN = path.join(REPO, "target/release", `croffle-node${EXE}`);
const WEB_ROOT = path.join(REPO, "web/dist");

/** Upper bound for the whole run, including startup and cleanup. */
const RUN_TIMEOUT_MS = 8 * 60_000;
/** Upper bound for one wait on the app or a process. */
const STEP_TIMEOUT_MS = 30_000;
/** Nodes are listed by polling, so a new node may take a few polls. */
const NODE_TIMEOUT_MS = 60_000;
const COMMAND_TIMEOUT_MS = 30_000;
const STOP_TIMEOUT_MS = 5_000;
const CLEANUP_TIMEOUT_MS = 45_000;
const DIAGNOSTIC_TIMEOUT_MS = 3_000;
const LOG_LINES = 60;
const DESKTOP = { width: 1280, height: 800 };
const NARROW = { width: 390, height: 844 };
const SMALLEST = { width: 320, height: 640 };
const AXE_TAGS = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"];
const HEX_KEY = /[0-9a-f]{64}/i;

/** Problems found by passive watchers; any entry fails the run. */
const problems = [];
/**
 * Probes that describe the state of the run after a failure. Each returns
 * one line of counts and fixed UI copy only, never content or keys.
 * @type {(() => Promise<string>)[]}
 */
const diagnostics = [];
/** Counters per screen relay socket opened by a page. */
const screenSockets = [];
/** @type {Set<{ name: string, child: import("node:child_process").ChildProcess, lines: string[], stopping: boolean }>} */
const services = new Set();
/** Closers run in reverse order during cleanup. */
const cleanups = [];
const fatal = Promise.withResolvers();
let finished = false;
/** The isolated HOME of every child process, inside the run's directory. */
let childHome = "";

/** Removes anything that looks like a token, key, or pairing fragment. */
function redact(text) {
  return String(text)
    .replace(/[0-9a-f]{64}/gi, "<redacted>")
    .replace(/pair=[^\s"'&]*/gi, "pair=<redacted>");
}

function log(message) {
  process.stdout.write(`e2e: ${redact(message)}\n`);
}

/** Fails the run from a watcher or a process that died. */
function abort(message) {
  if (!finished) {
    fatal.reject(new Error(message));
  }
}

function check(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

/** Polls `probe` until it returns a truthy value or the timeout ends. */
async function until(description, probe, timeout = STEP_TIMEOUT_MS) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const value = await probe();
    if (value) {
      return value;
    }
    if (Date.now() > deadline) {
      throw new Error(`timed out waiting for ${description}`);
    }
    await sleep(200);
  }
}

async function visible(locator, timeout = STEP_TIMEOUT_MS) {
  await locator.waitFor({ state: "visible", timeout });
  return locator;
}

async function gone(locator, timeout = STEP_TIMEOUT_MS) {
  await locator.waitFor({ state: "detached", timeout });
}

async function countIs(description, locator, expected, timeout) {
  await until(
    `${description} (${String(expected)})`,
    async () => (await locator.count()) === expected,
    timeout,
  );
}

/** Keeps the last LOG_LINES lines of a stream for redacted diagnostics. */
function collect(stream, lines, onLine) {
  let partial = "";
  stream.setEncoding("utf8");
  stream.on("data", (chunk) => {
    const parts = (partial + chunk).split("\n");
    partial = parts.pop() ?? "";
    for (const line of parts) {
      lines.push(line);
      if (lines.length > LOG_LINES) {
        lines.shift();
      }
      onLine?.(line);
    }
  });
}

function childEnv(extra) {
  check(childHome !== "", "the isolated HOME is not set up");
  return {
    PATH: process.env.PATH ?? "/usr/bin:/bin",
    HOME: childHome,
    ...(process.platform === "win32"
      ? { LOCALAPPDATA: path.join(childHome, "AppData", "Local") }
      : {}),
    TMPDIR: os.tmpdir(),
    LANG: "C.UTF-8",
    ...extra,
  };
}

/** Runs a short command to completion; resolves to its stdout. */
function run(name, file, args, { env, input = "" }) {
  return new Promise((resolve, reject) => {
    const child = spawn(file, args, { env, stdio: ["pipe", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    const timer = setTimeout(() => child.kill("SIGKILL"), COMMAND_TIMEOUT_MS);
    child.on("error", (error) => {
      clearTimeout(timer);
      reject(new Error(`${name} could not start: ${error.message}`));
    });
    child.stdin.on("error", () => {
      reject(new Error(`${name} did not read its input`));
    });
    child.on("close", (code, signal) => {
      clearTimeout(timer);
      if (code === 0) {
        resolve(stdout);
      } else {
        const reason = signal === null ? `status ${String(code)}` : signal;
        reject(new Error(`${name} failed (${reason}): ${stderr.trim()}`));
      }
    });
    child.stdin.end(input);
  });
}

/** Starts a long-running process; it failing early aborts the run. */
function service(name, file, args, env, onLine) {
  check(!finished, `${name} not started: the run already ended`);
  const child = spawn(file, args, { env, stdio: ["ignore", "pipe", "pipe"] });
  const entry = { name, child, lines: [], stopping: false };
  services.add(entry);
  collect(child.stdout, entry.lines, onLine);
  collect(child.stderr, entry.lines);
  child.on("error", (error) => {
    abort(`${name} could not start: ${error.message}`);
  });
  child.on("exit", (code, signal) => {
    if (!entry.stopping) {
      abort(`${name} exited unexpectedly (${String(signal ?? code)})`);
    }
  });
  return entry;
}

async function stopService(entry) {
  entry.stopping = true;
  const { child } = entry;
  if (child.exitCode !== null || child.signalCode !== null) {
    return;
  }
  const exited = new Promise((resolve) => child.once("exit", resolve));
  child.kill("SIGTERM");
  const timer = setTimeout(() => child.kill("SIGKILL"), STOP_TIMEOUT_MS);
  await exited;
  clearTimeout(timer);
}

async function startEngine(env) {
  const listening = Promise.withResolvers();
  const engine = service("croffle-engine", ENGINE_BIN, [], env, (line) => {
    if (SIGN_IN_VALUES.some((value) => line.includes(value))) {
      problems.push("croffle-engine: a sign-in value in the engine output");
    }
    const address = listeningAddress(line);
    if (address !== null) {
      listening.resolve(address);
    }
  });
  const timer = setTimeout(
    () => listening.reject(new Error("engine did not report its address")),
    STEP_TIMEOUT_MS,
  );
  const address = await Promise.race([listening.promise, fatal.promise]);
  clearTimeout(timer);
  check(/^127\.0\.0\.1:\d+$/.test(address), "engine is not on IPv4 loopback");
  return { engine, origin: `http://${address}` };
}

/** The address of the engine's JSON `listening` log line, if `line` is one. */
function listeningAddress(line) {
  if (!line.startsWith("{")) {
    return null;
  }
  try {
    const record = JSON.parse(line);
    const fields = record.fields ?? record;
    return fields.message === "listening" && typeof fields.addr === "string"
      ? fields.addr
      : null;
  } catch {
    return null;
  }
}

async function preflight() {
  check(
    process.getuid?.() !== 0,
    "run the demo as an unprivileged user, not root",
  );
  check(
    typeof process.env.DATABASE_URL === "string" &&
      process.env.DATABASE_URL !== "",
    "DATABASE_URL must name an empty throwaway PostgreSQL database",
  );
  for (const binary of [ENGINE_BIN, NODE_BIN]) {
    await fs.access(binary, fs.constants.X_OK).catch(() => {
      throw new Error(
        `${path.relative(REPO, binary)} is missing; run cargo build --workspace --release --locked`,
      );
    });
  }
  await fs.access(path.join(WEB_ROOT, "index.html")).catch(() => {
    throw new Error("web/dist is missing; run pnpm --dir web run build");
  });
}

/** Validated screenshot directory from CROFFLE_E2E_SCREENSHOTS, or null. */
async function screenshotDir() {
  const dir = process.env.CROFFLE_E2E_SCREENSHOTS;
  if (dir === undefined || dir === "") {
    return null;
  }
  check(path.isAbsolute(dir), "CROFFLE_E2E_SCREENSHOTS must be absolute");
  const real = await fs.realpath(dir);
  const relative = path.relative(REPO, real);
  check(
    relative.startsWith("..") || path.isAbsolute(relative),
    "CROFFLE_E2E_SCREENSHOTS must be outside the repository",
  );
  check((await fs.stat(real)).isDirectory(), "screenshot path is no directory");
  return real;
}

/** Fails the run on any request off the engine origin or with a key in it. */
function guard(context, origin, label) {
  const inspect = (kind, url) => {
    if (url.startsWith("data:") || url.startsWith("blob:")) {
      return;
    }
    // A same-origin socket is ws: for an http: page and wss: for https:.
    const target = new URL(url);
    if (target.protocol === "ws:" || target.protocol === "wss:") {
      target.protocol = target.protocol === "wss:" ? "https:" : "http:";
    }
    if (target.origin !== origin) {
      problems.push(`${label}: ${kind} to another origin`);
    }
    if (HEX_KEY.test(url) || /pair/i.test(new URL(url).search)) {
      problems.push(`${label}: ${kind} URL carries a credential`);
    }
    // The run opts out and the engine has no report endpoint.
    if (target.pathname === "/api/telemetry/report") {
      problems.push(`${label}: usage report sent`);
    }
  };
  const watch = (page) => {
    page.on("request", (request) => inspect("request", request.url()));
    page.on("websocket", (socket) => {
      inspect("websocket", socket.url());
      if (/^\/api\/nodes\/\d+\/screen$/.test(new URL(socket.url()).pathname)) {
        countScreenSocket(socket, label);
      }
    });
    page.on("pageerror", (error) =>
      problems.push(`${label}: uncaught page error: ${error.name}`),
    );
    page.on("console", (message) => {
      if (
        message.type() === "error" &&
        /content security policy/i.test(message.text())
      ) {
        problems.push(`${label}: Content Security Policy violation`);
      }
    });
  };
  context.pages().forEach(watch);
  context.on("page", watch);
}

/** Counts frames and bytes of a screen relay socket, never their content. */
function countScreenSocket(socket, label) {
  const counts = {
    label,
    sent: 0,
    sentBytes: 0,
    received: 0,
    receivedBytes: 0,
    ready: false,
    closed: false,
    error: false,
  };
  screenSockets.push(counts);
  const size = (payload) =>
    typeof payload === "string" ? Buffer.byteLength(payload) : payload.length;
  socket.on("framesent", ({ payload }) => {
    counts.sent += 1;
    counts.sentBytes += size(payload);
  });
  socket.on("framereceived", ({ payload }) => {
    counts.received += 1;
    counts.receivedBytes += size(payload);
    if (counts.received === 1) {
      counts.ready =
        typeof payload !== "string" && payload.toString("latin1") === "ready";
    }
  });
  socket.on("socketerror", () => {
    counts.error = true;
  });
  socket.on("close", () => {
    counts.closed = true;
  });
}

/** Visible status and alert texts of `page`, shortened. */
async function pageNotes(page) {
  const texts = async (role) =>
    (await page.getByRole(role).allInnerTexts())
      .slice(0, 8)
      .map((text) => text.replace(/\s+/g, " ").trim().slice(0, 120));
  return `page status: ${JSON.stringify(await texts("status"))}; alerts: ${JSON.stringify(await texts("alert"))}`;
}

function assertNoProblems(stage) {
  check(problems.length === 0, `${stage}: ${problems.join("; ")}`);
}

async function axe(page, label) {
  const result = await new AxeBuilder({ page }).withTags(AXE_TAGS).analyze();
  if (result.violations.length > 0) {
    const report = result.violations
      .map(
        (violation) =>
          `${violation.id} (${String(violation.impact)}, ${String(violation.nodes.length)}x: ${violation.nodes
            .slice(0, 3)
            .map((node) => node.target.join(" "))
            .join(", ")})`,
      )
      .join("; ");
    throw new Error(`axe found violations on ${label}: ${report}`);
  }
  log(`axe: no violations on ${label}`);
}

/** Saves a screenshot with sign-in links and codes masked. */
async function screenshot(page, dir, name) {
  if (dir !== null) {
    await page.screenshot({
      path: path.join(dir, `${name}.png`),
      mask: [page.locator("[data-sensitive]")],
    });
  }
}

/**
 * What the page keeps in browser storage, without returning any value:
 * every IndexedDB record is scanned for CryptoKeys and for anything that
 * looks like a plain 64-hex key.
 */
function storageSnapshot(page) {
  return page.evaluate(async () => {
    const { indexedDB, localStorage, sessionStorage, CryptoKey } = globalThis;
    const hex = /[0-9a-f]{64}/i;
    const latin1 = new TextDecoder("latin1");
    const done = (request) =>
      new Promise((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () =>
          reject(request.error ?? new Error("IndexedDB request failed"));
      });
    const keys = [];
    let records = 0;
    let plain = 0;
    const visit = (value, depth) => {
      if (value === null || value === undefined || depth > 4) {
        return;
      }
      if (value instanceof CryptoKey) {
        keys.push({
          extractable: value.extractable,
          algorithm: value.algorithm.name,
        });
      } else if (typeof value === "string") {
        plain += hex.test(value) ? 1 : 0;
      } else if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) {
        const bytes =
          value instanceof ArrayBuffer
            ? new Uint8Array(value)
            : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
        plain += hex.test(latin1.decode(bytes)) ? 1 : 0;
      } else if (typeof value === "object") {
        for (const item of Object.values(value)) {
          visit(item, depth + 1);
        }
      }
    };
    for (const { name } of await indexedDB.databases()) {
      if (name === undefined) {
        continue;
      }
      const db = await done(indexedDB.open(name));
      try {
        for (const store of db.objectStoreNames) {
          const values = await done(
            db.transaction(store, "readonly").objectStore(store).getAll(),
          );
          records += values.length;
          values.forEach((value) => visit(value, 0));
        }
      } finally {
        db.close();
      }
    }
    return {
      keys,
      records,
      plain,
      localStorage: localStorage.length,
      sessionStorage: sessionStorage.length,
    };
  });
}

async function assertKeyStored(page, stage) {
  const storage = await storageSnapshot(page);
  check(
    storage.keys.some((key) => !key.extractable && key.algorithm === "AES-GCM"),
    `${stage}: no non-extractable AES-GCM key in IndexedDB`,
  );
  check(
    storage.keys.every((key) => !key.extractable),
    `${stage}: an extractable key is stored`,
  );
  check(storage.plain === 0, `${stage}: a plain key is stored in IndexedDB`);
  check(storage.localStorage === 0, `${stage}: localStorage is not empty`);
  check(storage.sessionStorage === 0, `${stage}: sessionStorage is not empty`);
}

/** The page shows no 64-hex string anywhere, including form values. */
async function assertNoKeyInDom(page, stage) {
  const leaked = await page.evaluate(() => {
    const { document } = globalThis;
    const hex = /[0-9a-f]{64}/i;
    const values = [...document.querySelectorAll("input, textarea")].map(
      (field) => field.value,
    );
    return (
      hex.test(document.documentElement.outerHTML) ||
      values.some((value) => hex.test(value)) ||
      hex.test(globalThis.location.href)
    );
  });
  check(!leaked, `${stage}: a key or token is visible in the page or URL`);
}

/**
 * Neither the page, its form values, nor its web storage holds the fake
 * sign-in link or a fake code once the sign-in ended.
 */
async function assertNoSignInValues(page, stage) {
  const leaked = await page.evaluate(
    (needles) => {
      const { document, localStorage, sessionStorage } = globalThis;
      const stored = [localStorage, sessionStorage].flatMap((storage) =>
        Object.keys(storage).map((key) => `${key}=${storage.getItem(key)}`),
      );
      const texts = [
        document.documentElement.outerHTML,
        globalThis.location.href,
        ...[...document.querySelectorAll("input, textarea")].map(
          (field) => field.value,
        ),
        ...stored,
      ];
      return texts.some((text) =>
        needles.some((needle) => text.includes(needle)),
      );
    },
    [CODEX_URL, CODEX_CODE, CLAUDE_URL, CLAUDE_CODE, ...SIGN_IN_VALUES],
  );
  check(!leaked, `${stage}: a sign-in link or code is left in the page`);
}

function connection(page) {
  return page.getByRole("banner").getByRole("status", { name: "Connection" });
}

async function online(page) {
  await visible(connection(page).filter({ hasText: /^Online$/ }));
}

function pairingField(page) {
  return page.getByRole("textbox", { name: "Pairing link or token" });
}

function conversation(page) {
  return page.getByRole("log", { name: /^Conversation with / });
}

function usageQuestion(page) {
  return page.getByRole("region", { name: "Share usage and crash reports?" });
}

/** The page itself does not scroll sideways. */
async function assertNoHorizontalOverflow(page, stage) {
  const overflow = await page.evaluate(() => {
    const { document } = globalThis;
    const root = document.documentElement;
    return (
      Math.max(root.scrollWidth, document.body.scrollWidth) - root.clientWidth
    );
  });
  check(
    overflow <= 0,
    `${stage}: the page scrolls sideways by ${String(overflow)}px`,
  );
}

/**
 * Waits until the finite animations of `dialog` and its overlay, such as
 * the entry fade and slide, have ended; endless ones are not awaited.
 */
async function settled(dialog, stage) {
  const overlay = await dialog.evaluate(async (element) => {
    const scrim = element.closest('[data-slot="dialog-overlay"]');
    if (scrim === null) {
      return false;
    }
    await Promise.all(
      scrim
        .getAnimations({ subtree: true })
        .filter((animation) =>
          Number.isFinite(animation.effect?.getComputedTiming().endTime),
        )
        .map((animation) => animation.finished),
    );
    return true;
  });
  check(overlay, `${stage}: the dialog has no overlay`);
}

/** Neither the dialog nor its scrolling overlay scrolls sideways. */
async function assertDialogFits(dialog, stage) {
  const overflow = await dialog.evaluate((element) => {
    const scrim = element.closest('[data-slot="dialog-overlay"]');
    return Math.max(
      element.scrollWidth - element.clientWidth,
      scrim === null ? 0 : scrim.scrollWidth - scrim.clientWidth,
    );
  });
  check(
    overflow <= 0,
    `${stage}: the dialog scrolls sideways by ${String(overflow)}px`,
  );
}

/** The AI part of Settings, once its choices are loaded. */
async function aiSettings(dialog) {
  const ai = dialog.getByRole("region", { name: "AI engines", exact: true });
  await visible(ai.getByRole("group", { name: "Bot", exact: true }));
  return ai;
}

/**
 * Opens Settings and checks the stored choice, the absent OLLO login, and
 * that the loaded AI settings show the default Echo provider.
 */
async function checkSettings(page, label) {
  await page
    .getByRole("banner")
    .getByRole("button", { name: "Settings", exact: true })
    .click();
  const dialog = await visible(page.getByRole("dialog", { name: "Settings" }));
  const toggle = dialog.getByRole("checkbox", {
    name: "Send usage and crash reports",
  });
  await visible(toggle);
  check(!(await toggle.isChecked()), "Settings shows reports as on");
  await visible(
    dialog.getByText(
      "Not set up on this engine. croffle works fully without it.",
    ),
  );
  check(
    (await dialog.getByLabel("One-time code").count()) === 0,
    "OLLO login offered without an OLLO endpoint",
  );
  const ai = await aiSettings(dialog);
  check(
    (await ai
      .getByRole("group", { name: "Provider", exact: true })
      .getByRole("button", { name: "Echo (test)", exact: true })
      .getAttribute("aria-pressed")) === "true",
    `${label}: the bot does not use Echo`,
  );
  await settled(dialog, label);
  await assertNoHorizontalOverflow(page, label);
  await assertDialogFits(dialog, label);
  await axe(page, label);
  await page.keyboard.press("Escape");
  await gone(dialog);
}

/** Profile directories under the AI home, at any depth. */
async function profileDirs(aiHome) {
  const entries = await fs.readdir(aiHome, {
    recursive: true,
    withFileTypes: true,
  });
  return entries
    .filter((entry) => entry.isDirectory() && /^[0-9a-f]{32}$/.test(entry.name))
    .map((entry) => path.join(entry.parentPath, entry.name));
}

/** Opens Settings at its loaded AI part. */
async function openAiSettings(page) {
  await page
    .getByRole("banner")
    .getByRole("button", { name: "Settings", exact: true })
    .click();
  const dialog = await visible(page.getByRole("dialog", { name: "Settings" }));
  return { dialog, ai: await aiSettings(dialog) };
}

async function closeDialog(page, dialog) {
  await page.keyboard.press("Escape");
  await gone(dialog);
}

/** The sign-in dialog of `provider` ("Claude" or "ChatGPT (Codex)"). */
function signInDialog(page, provider) {
  return page.getByRole("dialog", {
    name: `Sign in with ${provider}`,
    exact: true,
  });
}

/**
 * An account added in Settings while the engine has no AI CLI: its sign-in
 * dialog reports the missing tool without a link or code, and closing it
 * removes the never signed-in account with no profile directory left.
 */
async function checkMissingTool(page, aiHome, shots) {
  const { dialog, ai } = await openAiSettings(page);
  const empty = ai.getByText("No accounts yet.", { exact: true });
  await visible(empty);
  await settled(dialog, "AI settings");
  await ai.scrollIntoViewIfNeeded();
  await screenshot(page, shots, "settings-ai");

  await ai
    .getByRole("group", { name: "Provider of the new account", exact: true })
    .getByRole("button", { name: "Claude Code", exact: true })
    .click();
  await ai.getByLabel("Account name", { exact: true }).fill("E2E account");
  await ai
    .getByRole("button", { name: "Add and sign in", exact: true })
    .click();
  const signIn = await visible(signInDialog(page, "Claude"));
  await visible(
    signIn.getByRole("alert").filter({
      hasText: "The sign-in tool is not available on this engine right now.",
    }),
  );
  check(
    (await signIn.getByRole("link").count()) === 0 &&
      (await signIn.locator("[data-sensitive]").count()) === 0,
    "a sign-in without a CLI shows a link or code",
  );
  await settled(signIn, "a sign-in without a CLI");
  await assertDialogFits(signIn, "a sign-in without a CLI");
  await axe(page, "a sign-in without a CLI");
  await signIn.getByRole("button", { name: "Close", exact: true }).click();
  await gone(signIn);
  await gone(ai.getByRole("group", { name: "Account E2E account" }));
  await visible(empty);
  check(
    (await profileDirs(aiHome)).length === 0,
    "an abandoned account without a CLI left a profile directory",
  );
  await closeDialog(page, dialog);
  log("a sign-in without a CLI reported the missing tool; its account is gone");
}

/** The header button naming which AI answers `bot`, and its quick switch. */
function aiStatus(page, bot, answer) {
  return page
    .getByRole("region", { name: bot, exact: true })
    .getByRole("button", { name: `AI for ${bot}: ${answer}`, exact: true });
}

/**
 * Signs in from chat with the fake CLIs: the "Getting started" hint and the
 * Connect AI card; a Codex sign-in that shows its device page and code and
 * is cancelled (its new profile directory is gone when the dialog says so,
 * and closing drops its account); then, on a phone-sized screen, a Claude
 * Code sign-in whose wrong code fails readably and whose retry succeeds.
 * The untouched Echo default switches to Claude Code: chat confirms it and
 * the header names the account. The quick switch then sets the bot back to
 * Echo for the chat checks. The sign-in link is checked, never opened.
 */
async function connectAi(page, context, origin, aiHome, shots) {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], {
    origin,
  });
  const label = await conversation(page).getAttribute("aria-label");
  const bot = label?.replace(/^Conversation with /, "") ?? "";
  check(bot !== "", "the conversation names no bot");
  const hint = page.getByRole("region", {
    name: "Getting started",
    exact: true,
  });
  const card = page.getByRole("region", { name: "Connect AI", exact: true });
  await visible(hint);
  await visible(card);
  await visible(aiStatus(page, bot, "Echo (test)"));

  // Codex on a wide screen: the device page and code, copied with the
  // dialog's button, then cancelled.
  await card
    .getByRole("button", { name: "Sign in with ChatGPT (Codex)", exact: true })
    .click();
  const codex = await visible(signInDialog(page, "ChatGPT (Codex)"));
  await visible(codex.getByText(CODEX_CODE, { exact: true }));
  check(
    (await codex.locator("[data-sensitive]", { hasText: CODEX_CODE }).count()) >
      0 &&
      (await codex
        .getByRole("link", { name: "Open sign-in page", exact: true })
        .getAttribute("href")) === CODEX_URL &&
      (await codex
        .getByRole("textbox", { name: "Sign-in link", exact: true })
        .inputValue()) === CODEX_URL,
    "the Codex sign-in does not show its device page and code",
  );
  check(
    (await profileDirs(aiHome)).length === 1,
    "a Codex sign-in did not get exactly one profile directory",
  );
  await codex.getByRole("button", { name: "Copy code", exact: true }).click();
  await visible(codex.getByText("Copied.", { exact: true }));
  check(
    (await page.evaluate(() => globalThis.navigator.clipboard.readText())) ===
      CODEX_CODE,
    "Copy code did not copy the device code",
  );
  await page.evaluate(() => globalThis.navigator.clipboard.writeText(""));
  await settled(codex, "the Codex sign-in");
  await assertDialogFits(codex, "the Codex sign-in");
  await axe(page, "the Codex sign-in");
  await screenshot(page, shots, "sign-in-codex");
  await codex
    .getByRole("button", { name: "Cancel sign-in", exact: true })
    .click();
  await visible(codex.getByText("Sign-in cancelled.", { exact: true }));
  // The engine removes a new profile before it answers the cancel.
  check(
    (await profileDirs(aiHome)).length === 0,
    "a cancelled new sign-in left its profile directory",
  );
  check(
    (await codex.locator("[data-sensitive]").count()) === 0,
    "a cancelled sign-in still shows its link or code",
  );
  await codex.getByRole("button", { name: "Close", exact: true }).click();
  await gone(codex);
  await visible(card);
  await assertNoSignInValues(page, "after the cancelled Codex sign-in");
  log("a Codex sign-in from chat showed its code and was cancelled");

  // Claude Code on a phone: the hint opens the chat with the card.
  await page.setViewportSize(NARROW);
  await hint
    .getByRole("button", { name: "Show Connect AI", exact: true })
    .click();
  await visible(card);
  await assertNoHorizontalOverflow(page, "the Connect AI card (narrow)");
  await axe(page, "the Connect AI card (narrow)");
  await screenshot(page, shots, "connect-card-narrow");
  await card
    .getByRole("button", { name: "Sign in with Claude", exact: true })
    .click();
  const claude = await visible(signInDialog(page, "Claude"));
  check(
    (await claude
      .getByRole("link", { name: "Open sign-in page", exact: true })
      .getAttribute("href")) === CLAUDE_URL &&
      (await claude
        .getByRole("textbox", { name: "Sign-in link", exact: true })
        .inputValue()) === CLAUDE_URL,
    "the Claude Code sign-in does not show its sign-in page",
  );
  const field = claude.getByLabel("Code from the sign-in page", {
    exact: true,
  });
  const submit = claude.getByRole("button", {
    name: "Submit code",
    exact: true,
  });
  await field.fill("e2eWrongCode#e2eFakeState");
  await submit.click();
  const failed = claude
    .getByRole("alert")
    .filter({ hasText: "Sign-in failed. Try again." });
  await visible(failed);
  await settled(claude, "a failed Claude Code sign-in");
  await assertDialogFits(claude, "a failed Claude Code sign-in (narrow)");
  await axe(page, "a failed Claude Code sign-in (narrow)");
  await claude.getByRole("button", { name: "Try again", exact: true }).click();
  await gone(failed);
  await visible(field);
  await field.fill(CLAUDE_CODE);
  await assertNoHorizontalOverflow(page, "the Claude Code sign-in (narrow)");
  await assertDialogFits(claude, "the Claude Code sign-in (narrow)");
  await screenshot(page, shots, "sign-in-claude-narrow");
  await submit.click();
  await visible(claude.getByText(/Claude is connected/).first());
  check(
    (await claude.locator("[data-sensitive]").count()) === 0,
    "a finished sign-in still shows its link or code",
  );
  await axe(page, "a finished Claude Code sign-in (narrow)");
  await screenshot(page, shots, "sign-in-claude-done-narrow");
  await claude.getByRole("button", { name: "Done", exact: true }).click();
  await gone(claude);

  // The profile is private and holds the fake CLI's credential file.
  const profiles = await profileDirs(aiHome);
  check(profiles.length === 1, "a signed-in account has no single profile");
  const credential = await fs.lstat(
    path.join(profiles[0] ?? "", ".credentials.json"),
  );
  if (process.platform !== "win32") {
    const profile = await fs.lstat(profiles[0] ?? "");
    check(
      (profile.mode & 0o777) === 0o700 && (credential.mode & 0o777) === 0o600,
      "the signed-in profile is not private to the engine's user",
    );
  }

  // Chat confirms the switch and the header names the account.
  await page.setViewportSize(DESKTOP);
  const confirmation = await visible(
    conversation(page)
      .getByRole("status")
      .filter({ hasText: /^Claude is connected\./ }),
  );
  check(
    (await confirmation.innerText()).includes(
      `${bot} now answers with Claude 1.`,
    ),
    "chat does not say that Claude Code now answers the bot",
  );
  const claudeStatus = await visible(
    aiStatus(page, bot, "Claude Code · Claude 1"),
  );
  await gone(card);
  await gone(hint);
  await assertNoSignInValues(page, "after the Claude Code sign-in");
  await axe(page, "the chat with Claude Code connected");
  await screenshot(page, shots, "connected");
  log("Claude Code signed in from chat and became the default");

  // The quick switch lists the account and sets the bot back to Echo.
  await claudeStatus.click();
  const quick = await visible(
    page.getByRole("dialog", { name: `AI for ${bot}`, exact: true }),
  );
  check(
    (await quick
      .getByRole("button", { name: "Claude 1 · Claude Code", exact: true })
      .getAttribute("aria-pressed")) === "true",
    "the quick switch does not show the signed-in account as chosen",
  );
  await visible(
    quick.getByRole("button", { name: "Add Claude account", exact: true }),
  );
  await visible(
    quick.getByRole("button", {
      name: "Add ChatGPT (Codex) account",
      exact: true,
    }),
  );
  await settled(quick, "the quick AI switch");
  await axe(page, "the quick AI switch");
  await quick.getByRole("button", { name: "Echo (test)", exact: true }).click();
  await gone(quick);
  await visible(aiStatus(page, bot, "Echo (test)"));
  log("the quick switch set the bot back to Echo");
}

/**
 * AI settings after the chat sign-in: only the signed-in account is listed
 * (the cancelled one was dropped) and it is renamed; a bot's provider and
 * model are saved and survive reopening, then go back to Echo for the chat
 * checks; the account is removed after confirmation together with its
 * profile directory.
 */
async function checkAiSettings(page, aiHome) {
  const provider = (ai, name) =>
    ai
      .getByRole("group", { name: "Provider", exact: true })
      .getByRole("button", { name, exact: true });
  const save = async (ai) => {
    await ai
      .getByRole("button", { name: "Save AI choice", exact: true })
      .click();
    await visible(ai.getByText("Saved.", { exact: true }));
  };

  let { dialog, ai } = await openAiSettings(page);
  const signedIn = await visible(
    ai.getByRole("group", { name: "Account Claude 1", exact: true }),
  );
  await visible(signedIn.getByText(/^Claude Code · Signed in/));
  check(
    (await ai.getByRole("group", { name: /^Account / }).count()) === 1,
    "Settings lists more than the signed-in account",
  );
  await signedIn
    .getByRole("button", { name: "Rename Claude 1", exact: true })
    .click();
  await signedIn
    .getByRole("textbox", { name: "New name", exact: true })
    .fill("E2E Claude");
  await signedIn
    .getByRole("button", { name: "Save name", exact: true })
    .click();
  await visible(ai.getByText("Renamed to E2E Claude.", { exact: true }));
  await visible(
    ai.getByRole("group", { name: "Account E2E Claude", exact: true }),
  );
  await settled(dialog, "AI settings with an account");
  await assertDialogFits(dialog, "AI settings with an account");
  await axe(page, "AI settings with an account");
  log("the signed-in account was renamed");

  await provider(ai, "Codex").click();
  await ai.getByLabel("Model (optional)", { exact: true }).fill("e2e-model");
  await save(ai);
  await closeDialog(page, dialog);
  ({ dialog, ai } = await openAiSettings(page));
  check(
    (await provider(ai, "Codex").getAttribute("aria-pressed")) === "true" &&
      (await ai
        .getByLabel("Model (optional)", { exact: true })
        .inputValue()) === "e2e-model",
    "the saved AI choice did not survive reopening Settings",
  );
  await provider(ai, "Echo (test)").click();
  await save(ai);
  log("a bot's AI provider and model were saved, reloaded, and reset to Echo");

  const account = ai.getByRole("group", {
    name: "Account E2E Claude",
    exact: true,
  });
  await account
    .getByRole("button", { name: "Remove E2E Claude", exact: true })
    .click();
  await account
    .getByRole("button", { name: "Remove account", exact: true })
    .click();
  await gone(account);
  await visible(ai.getByText("E2E Claude was removed.", { exact: true }));
  check(
    (await profileDirs(aiHome)).length === 0,
    "a removed AI account left a profile directory",
  );
  await closeDialog(page, dialog);
  log("the signed-in account was removed with its profile directory");
}

async function send(page, text) {
  await page.getByRole("textbox", { name: "Message" }).fill(text);
  await page.getByRole("button", { name: "Send message" }).click();
}

async function devices(env) {
  const output = await run("croffle-engine devices", ENGINE_BIN, ["devices"], {
    env,
  });
  return output
    .trim()
    .split("\n")
    .filter((line) => line !== "")
    .map((line) => {
      const [id, kind, state] = line.split(" ");
      return { id: Number(id), kind, state };
    });
}

async function pairingLink(env, origin, kind) {
  const link = (
    await run(
      `croffle-engine pair ${kind}`,
      ENGINE_BIN,
      ["pair", kind, origin],
      {
        env,
      },
    )
  ).trim();
  check(
    link.startsWith(`${origin}/#pair=`) &&
      /^[0-9a-f]{64}$/.test(link.slice(origin.length + 7)),
    `croffle-engine pair ${kind} printed no pairing link`,
  );
  return link;
}

/**
 * Pastes a node link into the device pairing form of an unpaired `page`:
 * it is refused like an invalid token, and nothing is created or stored.
 */
async function refuseNodeLink(page, env, link, stage) {
  const before = (await devices(env)).length;
  const pairButton = page.getByRole("button", {
    name: "Pair device",
    exact: true,
  });
  await pairingField(page).fill(link);
  await pairButton.click();
  await visible(page.getByRole("main").getByRole("alert"));
  await until(
    "the pairing form to accept input again",
    async () =>
      (await pairingField(page).isEnabled()) && (await pairButton.isEnabled()),
  );
  check(
    (await pairingField(page).getAttribute("aria-invalid")) === "true",
    `${stage}: the refused node link is not reported on the pairing field`,
  );
  check(
    (await devices(env)).length === before,
    `${stage}: a node link in the device form created a device or node`,
  );
  const refused = await storageSnapshot(page);
  check(
    refused.keys.length === 0 && refused.records === 0,
    `${stage}: a refused node link left stored credentials`,
  );
  await assertNoKeyInDom(page, `${stage}, after the refusal`);
}

/** The text of the command in the Add node group named `name`. */
async function commandText(dialog, name) {
  const code = dialog.getByRole("group", { name, exact: true }).locator("code");
  await countIs(`one command in "${name}"`, code, 1);
  return (await code.textContent()) ?? "";
}

/** Presses the toggle button `name` in `group` and waits until it is on. */
async function choose(group, name) {
  const toggle = group.getByRole("button", { name, exact: true });
  await toggle.click();
  await until(
    `${name} to be chosen`,
    async () => (await toggle.getAttribute("aria-pressed")) === "true",
  );
}

/** Each OS, with the clipboard reader its clipboard commands must use. */
const NODE_SYSTEMS = [
  ["Linux", "wl-paste"],
  ["macOS", "pbpaste"],
  ["Windows", "Get-Clipboard"],
];

/**
 * Opens Add node on the paired `page`, checks the install and pair commands
 * for every OS and both ways to read the link, and copies the one-time node
 * link with the dialog's own button. Returns the open dialog and the link;
 * the link is never shown in the page, logged, or saved in a screenshot.
 */
async function addNodeLink(page, context, origin, shots) {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], {
    origin,
  });
  const issued = page.waitForResponse(
    (response) =>
      response.request().method() === "POST" &&
      new URL(response.url()).pathname === "/api/nodes/pair",
  );
  await page.getByRole("button", { name: "Add node", exact: true }).click();
  const dialog = await visible(page.getByRole("dialog", { name: "Add node" }));
  const response = await issued;
  check(response.status() === 200, "the app could not issue a node link");
  check(
    /\bno-store\b/.test(response.headers()["cache-control"] ?? ""),
    "the issued node link may be cached",
  );
  const copyLink = dialog.getByRole("button", {
    name: "Copy link",
    exact: true,
  });
  await until("Add node to be ready", () => copyLink.isEnabled());
  await settled(dialog, "the Add node dialog");

  const system = dialog.getByRole("group", {
    name: "Operating system",
    exact: true,
  });
  const method = dialog.getByRole("group", {
    name: "How the node reads the link",
    exact: true,
  });
  for (const [name, reader] of NODE_SYSTEMS) {
    await choose(system, name);
    for (const way of ["Clipboard", "Terminal prompt"]) {
      await choose(method, way);
      const install = await commandText(dialog, "Install and pair");
      const pairOnly = await commandText(
        dialog,
        "Pair only (already installed)",
      );
      const stage = `Add node (${name}, ${way})`;
      check(
        install.includes("cargo install --locked --path node"),
        `${stage}: the install command does not build from a checkout`,
      );
      for (const command of [install, pairOnly]) {
        check(
          command.includes("croffle-node pair"),
          `${stage}: a command does not pair`,
        );
        check(
          !HEX_KEY.test(command) &&
            !/pair=/i.test(command) &&
            !command.includes(origin),
          `${stage}: a command holds the link, token, or origin`,
        );
        check(
          command.includes(reader) === (way === "Clipboard"),
          `${stage}: a command does not read the link the chosen way`,
        );
      }
      const start = await commandText(dialog, "Start the node");
      check(
        start.includes("croffle-node run") &&
          !HEX_KEY.test(start) &&
          !/pair=/i.test(start),
        `${stage}: the start command does not just run the node`,
      );
    }
  }
  await choose(method, "Clipboard");
  await assertNoKeyInDom(page, "the Add node dialog");
  await axe(page, "the Add node dialog");
  await screenshot(page, shots, "add-node");

  // The node reads the link the way the commands do: from the clipboard
  // the dialog's button wrote, never from the page. It is cleared after.
  await copyLink.click();
  await visible(dialog.getByRole("status").filter({ hasText: "Link copied" }));
  const link = await page.evaluate(() =>
    globalThis.navigator.clipboard.readText(),
  );
  await page.evaluate(() => globalThis.navigator.clipboard.writeText(""));
  check(
    link.startsWith(`${origin}/#pair=`) &&
      /^[0-9a-f]{64}$/.test(link.slice(origin.length + 7)),
    "Copy link did not copy a pairing link for this engine",
  );
  await assertNoKeyInDom(page, "the Add node dialog after Copy link");
  return { dialog, link };
}

/** Where `croffle-node` keeps its state when CROFFLE_NODE_STATE is unset. */
function defaultNodeState() {
  switch (process.platform) {
    case "darwin":
      return path.join(
        childHome,
        "Library",
        "Application Support",
        "croffle",
        "node.state",
      );
    case "win32":
      return path.join(childHome, "AppData", "Local", "croffle", "node.state");
    default:
      return path.join(childHome, ".config", "croffle", "node.state");
  }
}

/** The node state is a regular file only its owner can use (on Unix). */
async function assertPrivateState(file) {
  const state = await fs.lstat(file).catch(() => {
    throw new Error("croffle-node pair wrote no state on the default path");
  });
  check(state.isFile(), "the node state is no regular file");
  if (process.platform === "win32") {
    return;
  }
  const dir = await fs.lstat(path.dirname(file));
  const uid = process.getuid?.();
  check(
    dir.isDirectory() && (dir.mode & 0o777) === 0o700 && dir.uid === uid,
    "the node state directory is not private to this user (0700)",
  );
  check(
    (state.mode & 0o777) === 0o600 && state.uid === uid,
    "the node state file is not private to this user (0600)",
  );
}

async function launchPersistent(profile, origin) {
  check(!finished, "browser not started: the run already ended");
  const context = await chromium.launchPersistentContext(profile, {
    headless: true,
    viewport: DESKTOP,
    locale: "en-US",
    colorScheme: "light",
    serviceWorkers: "block",
    acceptDownloads: false,
    timeout: STEP_TIMEOUT_MS,
  });
  guard(context, origin, "device 1");
  return context;
}

async function demo(work) {
  const shots = await screenshotDir();
  childHome = path.join(work, "home");
  await fs.mkdir(childHome, { mode: 0o700 });
  const tag = randomBytes(4).toString("hex");
  // The engine's PATH is a private directory that stays empty until the
  // missing-tool check has run and then gets the fake CLIs; AI profiles
  // live in a private directory that is checked after each sign-in step.
  const tools = path.join(work, "tools");
  const aiHome = path.join(work, "ai");
  await fs.mkdir(tools, { mode: 0o700 });
  await fs.mkdir(aiHome, { mode: 0o700 });
  const engineEnv = childEnv({
    DATABASE_URL: process.env.DATABASE_URL ?? "",
    BIND_ADDR: "127.0.0.1:0",
    CROFFLE_WEB_ROOT: WEB_ROOT,
    CROFFLE_AI: "echo",
    // The demo denies and approves risky actions, so they must ask.
    CROFFLE_APPROVAL_MODE: "manual",
    CROFFLE_AI_HOME: aiHome,
    PATH: tools,
  });

  log("starting the engine on a random loopback port");
  const { engine, origin } = await startEngine(engineEnv);
  cleanups.push(() => stopService(engine));

  const rfb = await startMockRfb();
  cleanups.push(() => rfb.close());
  diagnostics.push(() =>
    Promise.resolve(
      `mock VNC: ${JSON.stringify(rfb.stats)}; screen sockets: ${JSON.stringify(screenSockets)}`,
    ),
  );

  // Device 1 pairs through the form, in a browser profile that is reopened
  // later to prove the key survives a restart.
  const profile = path.join(work, "profile");
  let context = await launchPersistent(profile, origin);
  cleanups.push(() => context.close());
  let page = context.pages()[0] ?? (await context.newPage());
  diagnostics.push(() => pageNotes(page));
  await page.goto(origin);
  await visible(pairingField(page));
  await axe(page, "the pairing page");
  await screenshot(page, shots, "unpaired");

  // A node link from the operator CLI pasted into the device form is
  // refused like an invalid token: nothing is created. The app's node link
  // gets the same check below, and the node pairs with it after that. No
  // screenshot is taken while a link is entered.
  await refuseNodeLink(
    page,
    engineEnv,
    await pairingLink(engineEnv, origin, "node"),
    "the operator's node link",
  );
  log("a node link was refused by the device pairing form");

  const pairButton = page.getByRole("button", {
    name: "Pair device",
    exact: true,
  });
  const deviceLink = await pairingLink(engineEnv, origin, "device");
  await pairingField(page).fill(deviceLink);
  await pairButton.click();
  await online(page);
  await gone(pairingField(page));
  await assertNoKeyInDom(page, "after pairing");
  await assertKeyStored(page, "after pairing");
  const question = await visible(usageQuestion(page));
  check(
    await question
      .getByRole("checkbox", { name: "Send usage and crash reports" })
      .isChecked(),
    "the usage report question does not start checked",
  );
  const firstDevices = await devices(engineEnv);
  check(
    firstDevices.length === 1 && firstDevices[0].kind === "device",
    "pairing did not create exactly one device",
  );
  log("device 1 paired through the form");

  await axe(page, "the paired app (light)");
  await screenshot(page, shots, "paired-light");
  await page.getByRole("button", { name: "Switch to dark theme" }).click();
  await visible(page.getByRole("button", { name: "Switch to light theme" }));
  await axe(page, "the paired app (dark)");
  await screenshot(page, shots, "paired-dark");
  await page.getByRole("button", { name: "Switch to light theme" }).click();

  // The first-use question: opt out, then confirm it in Settings.
  await question
    .getByRole("checkbox", { name: "Send usage and crash reports" })
    .click();
  await question.getByRole("button", { name: "Save choice" }).click();
  await gone(question);
  await checkSettings(page, "settings");
  log("usage reports opted out; Settings shows no OLLO login");
  await checkMissingTool(page, aiHome, shots);
  await installFakeClis(tools);
  await connectAi(page, context, origin, aiHome, shots);
  await checkAiSettings(page, aiHome);

  // Node: the app issues a one-time link in Add node, an unpaired browser
  // refuses it as a device link without spending it, and `croffle-node
  // pair` redeems it on stdin with only HOME set, onto the default state
  // path. The node is then granted in the app.
  const { dialog: addNode, link: nodeLink } = await addNodeLink(
    page,
    context,
    origin,
    shots,
  );
  log("Add node issued a link and shows commands without it");
  check(!finished, "browser not started: the run already ended");
  const stranger = await chromium.launch({ headless: true });
  cleanups.push(() => stranger.close());
  const strangerContext = await stranger.newContext({
    viewport: DESKTOP,
    locale: "en-US",
    serviceWorkers: "block",
  });
  guard(strangerContext, origin, "unpaired browser");
  const strangerPage = await strangerContext.newPage();
  await strangerPage.goto(origin);
  await visible(pairingField(strangerPage));
  await refuseNodeLink(
    strangerPage,
    engineEnv,
    nodeLink,
    "the app's node link",
  );
  await stranger.close();
  log("an unpaired browser refused the app's node link");

  const nodeState = defaultNodeState();
  const paired = await run("croffle-node pair", NODE_BIN, ["pair"], {
    env: childEnv({}),
    input: `${nodeLink}\n`,
  });
  const nodeId = Number(/paired node (\d+) /.exec(paired)?.[1]);
  check(Number.isSafeInteger(nodeId) && nodeId > 0, "node id not reported");
  const nodes = (await devices(engineEnv)).filter(
    (entry) => entry.kind === "node",
  );
  check(
    nodes.length === 1 && nodes[0].id === nodeId,
    "the node link refused by the device form did not pair exactly one node",
  );
  check(
    paired.includes(`state saved in ${nodeState}`),
    "croffle-node pair did not report the default state path",
  );
  await assertPrivateState(nodeState);
  log("the node paired with the app's link; its state is private");
  await visible(
    addNode.getByText(
      `Node ${String(nodeId)} is paired and waits for approval`,
    ),
    NODE_TIMEOUT_MS,
  );
  await addNode.getByRole("button", { name: "Done", exact: true }).click();
  await gone(addNode);
  await assertNoKeyInDom(page, "after Add node closed");

  const nodeRoot = path.join(work, "node-root");
  await fs.mkdir(nodeRoot, { mode: 0o700 });
  const keep = path.join(nodeRoot, "e2e-keep.txt");
  await fs.writeFile(keep, "kept until an approved removal\n");
  const node = service(
    "croffle-node",
    NODE_BIN,
    ["run"],
    childEnv({
      CROFFLE_NODE_ROOT: nodeRoot,
      CROFFLE_NODE_SCOPES: "shell,files,screen",
      CROFFLE_VNC_PORT: String(rfb.port),
    }),
  );
  cleanups.push(() => stopService(node));

  const nodeRow = page.getByRole("group", {
    name: `Node ${String(nodeId)}`,
    exact: true,
  });
  await visible(nodeRow.getByText("Pending approval"), NODE_TIMEOUT_MS);
  for (const scope of ["Shell", "Files", "Screen"]) {
    check(
      await nodeRow.getByRole("checkbox", { name: scope }).isChecked(),
      `scope ${scope} is not preselected`,
    );
  }
  await nodeRow.getByRole("button", { name: "Approve node" }).click();
  await visible(
    nodeRow.getByText("Approved", { exact: true }),
    NODE_TIMEOUT_MS,
  );
  await visible(nodeRow.getByText("Online", { exact: true }), NODE_TIMEOUT_MS);
  log(`node ${String(nodeId)} approved in the app and online`);

  // Chat with the Echo adapter: one user event and one reply, no duplicate.
  const chat = conversation(page);
  const echo = `e2e echo ${tag}`;
  await send(page, echo);
  const echoes = chat.getByText(echo, { exact: true });
  await countIs("the message and its Echo reply", echoes, 2);
  await sleep(1_000);
  check((await echoes.count()) === 2, "Echo reply was duplicated");
  log("Echo replied");

  // An ordinary command runs on the node without approval.
  const marker = `croffle-e2e-${tag}`;
  await send(page, `/run printf croffle-%s e2e-${tag}`);
  const output = await visible(chat.getByText(marker));
  check(
    (await output.textContent())?.includes("[exit status 0]") === true,
    "/run output has no exit status",
  );
  log("/run returned the node's output");

  // A risky action is denied first, then approved; only the approved one
  // reaches the node.
  const removal = "/run rm -f e2e-keep.txt";
  const pending = chat.getByRole("article", {
    name: "Approval needed",
    exact: true,
  });
  await send(page, removal);
  await visible(pending);
  await pending.getByRole("button", { name: "Deny", exact: true }).click();
  await visible(chat.getByRole("article", { name: "Denied", exact: true }));
  await gone(pending);
  await sleep(1_000);
  await fs.access(keep).catch(() => {
    throw new Error("a denied action reached the node");
  });
  log("denied action was not run");

  await send(page, removal);
  await visible(pending);
  await pending.getByRole("button", { name: "Approve", exact: true }).click();
  await visible(chat.getByRole("article", { name: "Approved", exact: true }));
  await until("the approved removal on the node", () =>
    fs.access(keep).then(
      () => false,
      () => true,
    ),
  );
  log("approved action ran on the node");

  // Channel actions belong to the agent: the user's /say and /react, also
  // malformed, are plain chat that Echo repeats, with no channel action,
  // approval, or error.
  for (const text of [
    `/say slack e2e ${tag}`,
    `/react slack 1 thumbsup ${tag}`,
    `/say ${tag}`,
  ]) {
    await send(page, text);
    await countIs(
      "the message and its Echo reply",
      chat.getByText(text, { exact: true }),
      2,
    );
  }
  await sleep(1_000);
  check(
    (await page
      .getByRole("alert")
      .filter({ hasText: "The engine could not finish this request." })
      .count()) === 0 && (await pending.count()) === 0,
    "a user /say or /react was handled as a channel action",
  );
  log("/say and /react from the user are plain chat");

  // Live screen: noVNC through the engine and node to the mock VNC server.
  await page.getByRole("button", { name: "Preview", exact: true }).click();
  const viewer = await visible(
    page.getByRole("region", { name: `Screen of node ${String(nodeId)}` }),
  );
  // The viewer status holds a badge ("Live") and the control mode.
  await visible(page.getByRole("status").getByText("Live", { exact: true }));
  const canvas = viewer.locator("canvas");
  await countIs("one viewer canvas", canvas, 1);
  await until("the mock screen colour on the canvas", async () => {
    const [red, green, blue] = await canvas.evaluate((element) => {
      const pixel = element
        .getContext("2d")
        .getImageData(
          Math.floor(element.width / 2),
          Math.floor(element.height / 2),
          1,
          1,
        ).data;
      return [pixel[0], pixel[1], pixel[2]];
    });
    return (
      red === FRAME_COLOR.red &&
      green === FRAME_COLOR.green &&
      blue === FRAME_COLOR.blue
    );
  });
  await canvas.click();
  await sleep(1_000);
  check(
    rfb.stats.pointerEvents === 0 && rfb.stats.keyEvents === 0,
    "preview sent input to the screen",
  );
  await page.getByRole("button", { name: "Take over", exact: true }).click();
  await visible(
    page.getByRole("button", { name: "Exit takeover", exact: true }),
  );
  await canvas.click();
  await until("takeover input on the mock screen", () =>
    Promise.resolve(rfb.stats.pointerPresses > 0),
  );
  await screenshot(page, shots, "takeover");
  await page
    .getByRole("button", { name: "Exit takeover", exact: true })
    .click();
  await page.getByRole("button", { name: "Stop preview", exact: true }).click();
  await visible(page.getByRole("button", { name: "Preview", exact: true }));
  check(rfb.stats.failure === null, `mock VNC: ${String(rfb.stats.failure)}`);
  check(rfb.stats.frames > 0, "the viewer requested no framebuffer");
  log("viewer showed the mock screen; input only after takeover");

  // Device 2 pairs from a #pair= link, sees the shared conversation, and is
  // revoked from device 1.
  check(!finished, "browser not started: the run already ended");
  const second = await chromium.launch({ headless: true });
  cleanups.push(() => second.close());
  const secondContext = await second.newContext({
    viewport: DESKTOP,
    locale: "en-US",
    serviceWorkers: "block",
  });
  guard(secondContext, origin, "device 2");
  const secondPage = await secondContext.newPage();
  const secondLink = await pairingLink(engineEnv, origin, "device");
  await secondPage.goto(secondLink);
  await online(secondPage);
  check(
    (await secondPage.evaluate(() => globalThis.location.hash)) === "",
    "the #pair= fragment was not removed",
  );
  await assertNoKeyInDom(secondPage, "device 2");
  await countIs(
    "the shared conversation on device 2",
    conversation(secondPage).getByText(echo, { exact: true }),
    2,
  );
  // Settings shows the loaded engine-wide answer; no question is left.
  await checkSettings(secondPage, "settings (device 2)");
  check(
    (await usageQuestion(secondPage).count()) === 0,
    "device 2 was asked again after the engine-wide answer",
  );
  const known = new Set(firstDevices.map((entry) => entry.id));
  const secondId = (await devices(engineEnv)).find(
    (entry) => entry.kind === "device" && !known.has(entry.id),
  )?.id;
  check(secondId !== undefined, "device 2 is not listed");
  log("device 2 paired from a link and sees the shared conversation");

  await page.getByRole("button", { name: "Devices", exact: true }).click();
  const deviceDialog = await visible(
    page.getByRole("dialog", { name: "Devices" }),
  );
  await deviceDialog
    .getByRole("button", {
      name: `Revoke device ${String(secondId)}`,
      exact: true,
    })
    .click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Revoke", exact: true })
    .click();
  await visible(pairingField(secondPage));
  check(
    (await devices(engineEnv)).some(
      (entry) => entry.id === secondId && entry.state === "revoked",
    ),
    "device 2 is not revoked",
  );
  await page.keyboard.press("Escape");
  await gone(deviceDialog);
  await second.close();
  log("device 2 was revoked from the app and lost access");

  // Browser restart: the same profile is online again without pairing.
  assertNoProblems("before restart");
  await context.close();
  context = await launchPersistent(profile, origin);
  page = context.pages()[0] ?? (await context.newPage());
  await page.goto(origin);
  await online(page);
  check((await pairingField(page).count()) === 0, "restart asked to pair");
  await assertKeyStored(page, "after restart");
  await countIs(
    "the replayed conversation",
    conversation(page).getByText(echo, { exact: true }),
    2,
  );
  log("device key survived a browser restart");

  await page.setViewportSize(NARROW);
  await visible(connection(page));
  await assertNoHorizontalOverflow(page, "the paired app (narrow)");
  await axe(page, "the paired app (narrow)");
  await screenshot(page, shots, "narrow");
  await checkSettings(page, "settings (narrow)");
  // The smallest supported phone width: Settings stays reachable and fits.
  await page.setViewportSize(SMALLEST);
  await visible(connection(page));
  await assertNoHorizontalOverflow(page, "the paired app (320px)");
  await checkSettings(page, "settings (320px)");
  await page.setViewportSize(DESKTOP);

  // Disconnect forgets the key on this browser.
  await page
    .getByRole("banner")
    .getByRole("button", { name: "Disconnect", exact: true })
    .click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Disconnect", exact: true })
    .click();
  await visible(pairingField(page));
  const cleared = await storageSnapshot(page);
  check(
    cleared.keys.length === 0 && cleared.records === 0,
    "disconnect left stored credentials",
  );
  check(cleared.localStorage === 0, "disconnect left localStorage entries");
  log("disconnect removed the stored key");

  check(rfb.stats.failure === null, `mock VNC: ${String(rfb.stats.failure)}`);
  assertNoProblems("end of run");
}

async function cleanup() {
  for (const close of cleanups.splice(0).reverse()) {
    try {
      await close();
    } catch (error) {
      log(
        `cleanup step failed: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
  for (const entry of services) {
    await stopService(entry);
  }
}

async function report(error) {
  log(`FAILED: ${error instanceof Error ? error.message : String(error)}`);
  for (const probe of diagnostics) {
    const note = await Promise.race([
      probe().catch(
        (failure) =>
          `diagnostic unavailable: ${failure instanceof Error ? failure.name : "error"}`,
      ),
      sleep(DIAGNOSTIC_TIMEOUT_MS, "diagnostic timed out"),
    ]);
    log(note);
  }
  for (const { name, lines } of services) {
    if (lines.length > 0) {
      process.stderr.write(`--- last ${name} output (redacted) ---\n`);
      process.stderr.write(`${redact(lines.join("\n"))}\n`);
    }
  }
}

async function main() {
  let status = 0;
  const work = await fs.mkdtemp(path.join(os.tmpdir(), "croffle-e2e-"));
  const watchdog = setTimeout(
    () => abort(`run exceeded ${String(RUN_TIMEOUT_MS / 1000)}s`),
    RUN_TIMEOUT_MS,
  );
  const stop = (signal) => abort(`interrupted by ${signal}`);
  process.once("SIGINT", stop);
  process.once("SIGTERM", stop);
  const flow = (async () => {
    await preflight();
    await demo(work);
  })();
  // After an abort the flow keeps waiting until cleanup closes the browser
  // and stops the processes; its later failure follows from the abort that
  // was already reported, so it is awaited only to let it end.
  const flowEnded = Promise.allSettled([flow]);
  try {
    await Promise.race([flow, fatal.promise]);
    log("all end-to-end checks passed");
  } catch (error) {
    status = 1;
    await report(error);
  } finally {
    finished = true;
    clearTimeout(watchdog);
    const deadline = setTimeout(() => {
      log("cleanup did not finish in time");
      process.exit(1);
    }, CLEANUP_TIMEOUT_MS);
    await cleanup();
    await flowEnded;
    // Anything the flow opened while the first cleanup ran.
    await cleanup();
    await fs.rm(work, { recursive: true, force: true });
    clearTimeout(deadline);
  }
  process.exit(status);
}

await main();
