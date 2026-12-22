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
 * a throwaway database and an isolated HOME. With CROFFLE_E2E_PROFILE=debug
 * it runs the binaries of a plain `cargo build --workspace` in target/debug
 * instead, unchanged otherwise.
 *
 * The run starts the engine on a random loopback port without CROFFLE_AI,
 * so its bot has no AI provider, and without CROFFLE_APPROVAL_MODE, so a
 * bot without a stored approval policy follows the Auto fallback, serving
 * web/dist; checks that a node link
 * from `croffle-engine pair node` pasted into the device pairing form is
 * refused without creating anything; pairs a device through the pairing
 * form; opens Add node in Settings → Nodes, checks its install and pair
 * commands for every OS (accessible, no link, token, or origin in them),
 * and copies the one-time
 * node link with the dialog's button; checks that an unpaired browser
 * refuses that link as a device link without spending it; pairs the node
 * with it through `croffle-node pair` on stdin with no state variable set,
 * so the state lands on the default path in a 0700 directory as a 0600
 * file; and grants the node in Settings → Nodes, opened straight from the
 * pending badge beside Settings, after which Screen in the chat header
 * offers its Preview and nothing to manage nodes with.
 * Before that it checks the first run (an empty chat list and the draft of
 * a new chat to the default bot, whose unused General chat shows nowhere),
 * the first-use usage report question (opted out)
 * and Settings (Appearance shown first with the theme switched from it, the
 * reports switch off, the optional OLLO login absent, the paired devices,
 * Bot settings expanding in the section list to list only the only bot; the
 * bot's page, opened from there, keeps its only model as the primary one on
 * Auto, asking for an account when there is none, with no effort, Fast
 * mode, removal, or
 * "Add model", shows its Approvals on Auto, and writes nothing; Helper
 * model on Automatic without a model to pick; Archived chats empty;
 * every section page checked with axe, and search with Ctrl/Cmd-F finding
 * "Model order" and "Approvals" on the chat's bot's page and the pages
 * "Archived chats" and "Helper model", focusing inside
 * them), and an account added in Settings while the engine's
 * PATH has no AI CLI (its sign-in reports the missing tool, and closing it
 * removes the new account and leaves no profile directory).
 * Without a provider, the first message makes the chat, named by that
 * message, but gets no reply but a "signed out" failure
 * and the chat offers no account or model, while `/run` output still comes
 * back and a risky `/run` runs at once on the Auto fallback. It then
 * checks the AI sign-in from chat with the fake CLIs of
 * web/e2e/fakes.mjs (the "Getting started" hint, the Connect AI card, no
 * AI switch in the chat header and no account or model to pick; a Codex
 * sign-in showing its device code, cancelled with its profile directory
 * gone at once and its account dropped; a Claude Code sign-in on a 390px
 * screen whose wrong code fails readably, then succeeds on retry, giving
 * the bot Claude Code as its first provider with no line in chat repeating
 * the dialog's success, the chat's account and model
 * button under the message field naming the account on Auto, its accounts
 * with Default checked and adding an account), the AI settings
 * (the signed-in account checked and renamed inline from its actions; a
 * Codex account signed in from AI Accounts once its device code is
 * approved, leaving the bot's models as they were and adding no line to
 * the chat; the bot's model order
 * saved automatically, offering exactly the models, efforts, and Fast mode
 * each fake CLI lists through its control protocol (a hidden Codex model
 * left out): every Claude Code account on Auto from the first sign-in with
 * the default model's efforts, a listed model in Fast mode on a level only
 * it offers, a refused and a saved custom model ID without efforts or Fast
 * mode surviving a reload, the model kept when the account changes within
 * its provider and back on Auto when it changes to another, the only model
 * never removable, a model added with an account and model already listed
 * held unsaved, the same account with two models, models moved up and
 * down, added and removed, three models surviving a reload, and compact
 * cards whose account choices open as a tray under the account and whose
 * effort levels float 4px over or under their button without moving
 * anything, walked and chosen from the keyboard), chat
 * answered by the fake Claude Code (one reply, no duplicate; the chat's
 * account and model button opening its accounts 4px above it, aligned with
 * it, within the message form on a wide, a 390px, and a 320px screen,
 * without moving the message field, the Codex account's models previewed
 * in the same place and left with Back to accounts, Escape, a press
 * outside, or the focus leaving, changing nothing; an effort, a listed
 * model, and Fast mode picked for this chat from the CLI's list for the
 * next messages without writing Settings, the same account keeping its
 * saved effort, a model without efforts or Fast mode running on Auto, a
 * model picked again turning Fast mode off, Auto pinning the account, then
 * Default dropping the whole pick), the bot's Approvals set to Manual in
 * Bot settings (one approval customized showing Custom, then Approval mode
 * Manual setting all seven, each saved on its own), after which a denied
 * and an approved risky action, that `/say` and
 * `/react` typed by the user are plain chat that Claude Code answers, that
 * a long `/run` output with a reply after it scrolls inside the chat only
 * (wheeling the chat to its start, back to its end, and past it moves
 * neither the app nor the page, with the headers, the message field, and
 * the app controls in view throughout), Settings on a 390px and a 320px
 * screen as a section list whose pages go back to it with focus restored,
 * the bot's page opened from the keyboard from Bot settings expanded in
 * that list and its only Back to settings restoring focus to the bot's
 * entry there, and the bot's page listing the three
 * models with its Approvals on Manual, also on the second device, the
 * Codex and then the Claude Code
 * account each removed after its inline confirmation with its profile
 * directory, taking only its own models out of the bot's page until the
 * bot is back on Auto without an account, while Bot settings lists the
 * default bot on Manual and the explorer's Scout on Auto, switched between
 * directly, with both
 * sign-ins in chat and no
 * account or model to pick, the live viewer against a loopback mock
 * VNC server (never opened by typed commands; a small view-only preview
 * from Screen in the chat header, floating over the chat without moving it,
 * pinned, dragged and moved with the arrow keys between corners, expanded
 * and minimized in one session, takeover input only while expanded, ended
 * with Shift+Escape, and Stop preview), a second device paired
 * from a `#pair=` link seeing the same conversation and the engine-wide
 * answer, told quietly that the screen is in use until the first stops,
 * then viewing it until it is revoked from the first and gone from both
 * device lists, the
 * stored key surviving a browser restart without pairing again (the
 * conversation and its replies replayed, the chat's own model forgotten,
 * the dark theme kept), the bot list beside the chat, with no column right
 * of it, resized with the keyboard and by dragging, its width kept through
 * a reload and window resizes and put back on its default
 * (web/e2e/panes.mjs), the node revoked in Settings → Nodes after its
 * confirmation, Disconnect keeping only the light theme chosen
 * after that in
 * localStorage, also through a reload, accessibility with
 * axe in both themes and on a narrow screen (Settings once its entry
 * animations ended), no horizontal page scrolling on a narrow screen or in
 * Settings, a bot's Screen on a 390px and a 320px screen opened from its
 * chat header, which has no AI switch, rather than from the chat list, its
 * preview floating over the chat and filling the phone once expanded, and
 * Back to chats closing it, keeping the draft, and returning focus to the
 * chat's row, a node pending again approved on the phone from its badge,
 * the helper model chosen in Settings naming a new chat without answering
 * it, and put back on Automatic,
 * the chat explorer while Claude Code answers (web/e2e/explorer.mjs:
 * one list of every bot's chats, each made by the first message of a draft
 * to one bot or several, the same ones again making a separate chat, and
 * named by the helper model; folders for chats of any bot, chats and
 * folders moved by mouse drags, by Ctrl+X and Ctrl+V, and by a long press
 * and drag on a touch screen, all kept through a reload, search, pinning,
 * archiving that hides a chat or folder until it is undone or restored
 * from Settings → Archived chats, Organize and its undo,
 * and a group chat answered by its lead or the participant a leading
 * @Name asks, seeing nothing of the direct chats), and that no request
 * leaves the engine origin, carries a key in its URL, or sends a usage
 * report.
 *
 * With CROFFLE_E2E_ONLY=explorer, the run pairs through the form, signs the
 * default bot in with the fake Claude Code from its Connect AI card, runs
 * only the chat explorer journey, and ends.
 *
 * Everything runs in a private temporary directory that is deleted at the
 * end, also after a failure; every child process gets an empty HOME inside
 * it and no XDG or state variables. Pairing links, tokens, and keys are never
 * printed; diagnostics are redacted. No vendor page is opened: the sign-in
 * link is checked, never followed, and the fake CLIs answer only sign-in
 * and status commands, model listings, and the fake Claude Code's
 * scripted chat turns, chat names, and folders, offline and with fabricated
 * values only. The fake
 * sign-in link, codes,
 * and credential must not appear in the engine's output, and the link and
 * codes are gone from the page once a sign-in ends. The whole run is
 * bounded by RUN_TIMEOUT_MS.
 * Set CROFFLE_E2E_SCREENSHOTS to an existing absolute directory outside the
 * repository to save screenshots there; sign-in links and codes (elements
 * marked `data-sensitive`) are masked in them. The bot's page in Bot
 * settings is saved without an
 * account (settings-bot-ai-unbound), with every Claude Code account from
 * the first sign-in (settings-bot-ai-automatic, with its effort levels open
 * in settings-bot-ai-effort), and with the three models of its model order
 * (settings-model-order, and on a 390px and a 320px screen
 * settings-model-order-narrow and settings-model-order-320, each followed
 * by the first model's effort levels open in the same name with -effort).
 * A pending node is saved as nodes-pending and nodes-pending-narrow, the
 * viewer as screen-small and takeover, and Screen on a phone as
 * screen-narrow, screen-narrow-small, and screen-narrow-large. The first
 * run is saved as first-run and the helper's page as settings-helper.
 * The chat explorer adds its own, listed in web/e2e/explorer.mjs.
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

import { checkChatExplorer, signInClaude } from "./explorer.mjs";
import {
  CLAUDE_CODE,
  CLAUDE_MODELS,
  CLAUDE_URL,
  CODEX_CODE,
  CODEX_MODELS,
  CODEX_URL,
  SIGN_IN_VALUES,
  approveCodex,
  fakeReply,
  fakeTitle,
  installFakeClis,
} from "./fakes.mjs";
import {
  PANE_WIDTHS_ENTRY,
  checkPaneResize,
  validPaneEntry,
} from "./panes.mjs";
import { FRAME_COLOR, startMockRfb } from "./rfb.mjs";

const REPO = path.resolve(import.meta.dirname, "../..");
const EXE = process.platform === "win32" ? ".exe" : "";
/** The cargo profile whose binaries run: `release`, or `debug` if asked. */
const PROFILE = process.env.CROFFLE_E2E_PROFILE || "release";
const BIN_DIR = path.join(REPO, "target", PROFILE);
const ENGINE_BIN = path.join(BIN_DIR, `croffle-engine${EXE}`);
const NODE_BIN = path.join(BIN_DIR, `croffle-node${EXE}`);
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
  check(
    ["release", "debug"].includes(PROFILE),
    "CROFFLE_E2E_PROFILE must be release or debug",
  );
  for (const binary of [ENGINE_BIN, NODE_BIN]) {
    await fs.access(binary, fs.constants.X_OK).catch(() => {
      throw new Error(
        `${path.relative(REPO, binary)} is missing; run cargo build --workspace ${PROFILE === "release" ? "--release " : ""}--locked`,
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
 * With PANE_WIDTHS_ENTRY, the only localStorage entries allowed, each
 * optional: the theme here and the bot list's width of panes.mjs.
 */
const THEME_ENTRY = "croffle.theme";

/**
 * What the page keeps in browser storage, without returning any value but
 * the saved theme and bot list width: every IndexedDB record is scanned for
 * CryptoKeys and for anything that looks like a plain 64-hex key;
 * localStorage is listed by entry name.
 */
function storageSnapshot(page) {
  const entries = [THEME_ENTRY, PANE_WIDTHS_ENTRY];
  return page.evaluate(async ([themeEntry, panesEntry]) => {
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
      localEntries: Object.keys(localStorage),
      theme: localStorage.getItem(themeEntry),
      panes: localStorage.getItem(panesEntry),
      sessionStorage: sessionStorage.length,
    };
  }, entries);
}

/**
 * Web storage holds nothing but the preferences saved on this browser: the
 * theme, as `light` or `dark`, and `theme` when given; and the bot list's
 * width alone, and none when `panes` is null.
 */
function assertOnlyPreferences(storage, stage, theme, panes) {
  check(
    storage.localEntries.every(
      (entry) => entry === THEME_ENTRY || entry === PANE_WIDTHS_ENTRY,
    ),
    `${stage}: localStorage holds more than the theme and the bot list's width`,
  );
  check(
    storage.panes === null || validPaneEntry(storage.panes),
    `${stage}: the saved pane widths hold more than the bot list's`,
  );
  check(
    panes !== null || storage.panes === null,
    `${stage}: pane widths are saved`,
  );
  check(
    storage.theme === null || ["light", "dark"].includes(storage.theme),
    `${stage}: the saved theme is neither light nor dark`,
  );
  check(
    theme === undefined || storage.theme === theme,
    `${stage}: the saved theme is not ${String(theme)}`,
  );
  check(storage.sessionStorage === 0, `${stage}: sessionStorage is not empty`);
}

/** The page shows the `theme` and its toggle offers the other one. */
async function assertTheme(page, theme, stage) {
  const other = theme === "dark" ? "light" : "dark";
  await visible(
    page.getByRole("button", { name: `Switch to ${other} theme`, exact: true }),
  );
  check(
    (await page.evaluate(() =>
      globalThis.document.documentElement.classList.contains("dark"),
    )) ===
      (theme === "dark"),
    `${stage}: the page is not in the ${theme} theme`,
  );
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
  assertOnlyPreferences(storage, stage);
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

/** The app-wide actions at the foot of the roster rail. */
function appControls(page) {
  return page.getByRole("group", { name: "App controls", exact: true });
}

/** The chat list in the roster rail: every bot's chats and folders. */
function chatList(page) {
  return page.getByRole("navigation", { name: "Chats", exact: true });
}

/** The rows of the chat list, or only those of chats titled `title`. */
function chatRows(page, title) {
  const rows = chatList(page).locator("[data-tree-row]");
  return title === undefined
    ? rows
    : rows.filter({ has: page.locator(`[title="${title}"]`) });
}

/** The chat list's New bot action, enabled only while the engine is connected. */
function newBot(page) {
  return chatList(page).getByRole("button", { name: "New bot", exact: true });
}

/** The loading strip shown while the engine connects or reconnects. */
function connecting(page) {
  return page.getByRole("progressbar", { name: /^(re)?connecting/i });
}

/**
 * Waits until the paired app is usable on a wide screen: New bot is
 * enabled, no loading strip is left, and the chat last used, with a bot,
 * and its message field are shown; with `draft`, the draft of a new chat
 * instead, as before any chat was used.
 */
async function ready(page, { draft = false } = {}) {
  await visible(newBot(page));
  await until("New bot to be enabled", () => newBot(page).isEnabled());
  await countIs("the connecting strip", connecting(page), 0);
  await visible(draft ? newChatDraft(page) : conversation(page));
  await visible(messageField(page));
}

/** The draft of a new chat, in place of a chat. */
function newChatDraft(page) {
  return page.getByRole("region", { name: "New chat", exact: true });
}

/**
 * The first run: no chat was used, so the list is empty, without the
 * untouched General chat the engine made for the default bot, and the
 * draft of a new chat to that bot is open, without a log or Screen.
 */
async function checkFirstRun(page, shots) {
  const draft = newChatDraft(page);
  await visible(
    draft.getByRole("button", { name: `To ${DEFAULT_BOT}`, exact: true }),
  );
  await visible(chatList(page).getByText("No chats yet", { exact: true }));
  await countIs("chats in the list before the first one", chatRows(page), 0);
  await countIs("a chat before the first one", conversation(page), 0);
  await countIs("Screen without a chat", screenButton(page), 0);
  await screenshot(page, shots, "first-run");
  log("the first run shows an empty list and the draft of a new chat");
}

/** Fails unless every control lies wholly inside the viewport. */
async function inView(page, stage, controls) {
  const { width, height } = page.viewportSize() ?? DESKTOP;
  for (const [name, control] of Object.entries(controls)) {
    const box = await control.boundingBox();
    check(
      box !== null &&
        box.x >= 0 &&
        box.y >= 0 &&
        box.x + box.width <= width + 0.5 &&
        box.y + box.height <= height + 0.5,
      `${stage}: ${name} is not wholly in view`,
    );
  }
}

/**
 * The chat list of a narrow screen is connected and usable: New bot is
 * enabled, and it, the open chat's row, and the app controls are in view.
 * Screen belongs to a bot's chat, so the list offers none.
 */
async function listReady(page, stage) {
  const controls = {
    "New bot": newBot(page),
    "the open chat's row": chatList(page).locator('[aria-current="true"]'),
    "the app controls": appControls(page),
  };
  for (const control of Object.values(controls)) {
    await visible(control);
  }
  await until(`${stage}: New bot to be enabled`, () =>
    newBot(page).isEnabled(),
  );
  await countIs(`${stage}: the connecting strip`, connecting(page), 0);
  await countIs(
    `${stage}: a Screen control on the chat list`,
    page.getByRole("button", { name: "Screen", exact: true }),
    0,
  );
  await inView(page, stage, controls);
}

/** The chat header's Screen button; hidden with its chat on a narrow list. */
function screenButton(page) {
  return page.getByRole("button", { name: "Screen", exact: true });
}

/** Preview in the open Screen popup `popup`. */
function previewButton(popup) {
  return popup.getByRole("button", { name: "Preview", exact: true });
}

/**
 * Opens the idle Screen popup from the chat header and returns it; the
 * button says whether it is open and pinned.
 */
async function openScreen(page, stage) {
  const opener = await visible(screenButton(page));
  check(
    (await opener.getAttribute("aria-expanded")) === "false",
    `${stage}: Screen says it is open before it was pressed`,
  );
  await opener.click();
  const popup = await visible(
    page.getByRole("dialog", { name: "Screen", exact: true }),
  );
  check(
    (await opener.getAttribute("aria-expanded")) === "true" &&
      (await opener.getAttribute("aria-pressed")) === "true",
    `${stage}: Screen does not say it is open and pinned`,
  );
  return popup;
}

/**
 * The viewer over the app: `small` while it floats, `large` once expanded,
 * holding the same `picture` either way.
 */
function screenViewer(page) {
  const button = (name) => page.getByRole("button", { name, exact: true });
  return {
    small: page.getByRole("group", { name: "Screen preview", exact: true }),
    large: page.getByRole("dialog", { name: "Screen preview", exact: true }),
    /** Every viewer in the page, also one hidden rather than closed. */
    mounted: page.getByRole("region", {
      name: /^Screen of /,
      includeHidden: true,
    }),
    picture: page.getByRole("region", { name: /^Screen of / }),
    live: page.getByRole("status").getByText("Live", { exact: true }),
    pin: button("Pin screen"),
    expand: button("Expand screen"),
    minimize: button("Minimize screen"),
    takeOver: button("Take over"),
    exitTakeover: button("Exit takeover"),
    stop: button("Stop preview"),
    reconnect: button("Reconnect"),
  };
}

/**
 * Previews the screen of the only node from the chat header: the popup gives
 * way to the small viewer, which leaves the focus on Screen. Returns the
 * viewer without waiting for it to be live.
 */
async function startPreview(page, stage) {
  const popup = await openScreen(page, stage);
  // A node that just got its grant back is offered once it is online again.
  await visible(previewButton(popup), NODE_TIMEOUT_MS);
  await previewButton(popup).click();
  await gone(popup);
  const viewer = screenViewer(page);
  await visible(viewer.small);
  await visible(viewer.picture);
  await until(`${stage}: focus on Screen after Preview`, () =>
    focused(screenButton(page)),
  );
  await countIs(`${stage}: the open viewers`, viewer.mounted, 1);
  return viewer;
}

/** No viewer is left in the page, and the node's VNC server has none. */
async function assertScreenClosed(page, rfb, stage) {
  await countIs(`${stage}: open viewers`, screenViewer(page).mounted, 0);
  await until(`${stage}: the VNC connection to close`, () =>
    Promise.resolve(rfb.stats.open === 0),
  );
}

/** The small viewer rests in `corner`, wholly inside the window. */
async function assertCorner(page, viewer, corner, stage) {
  await until(
    `${stage}: the viewer at ${corner}`,
    async () => (await viewer.small.getAttribute("data-corner")) === corner,
  );
  const box = await restingBox(viewer.small, `${stage}: the viewer`);
  check(box !== null, `${stage}: the viewer has no box`);
  await inView(page, stage, { "the viewer": viewer.small });
  const { width, height } = page.viewportSize() ?? DESKTOP;
  const x = box.x + box.width / 2 < width / 2 ? "left" : "right";
  const y = box.y + box.height / 2 < height / 2 ? "top" : "bottom";
  check(
    corner === `${y}-${x}`,
    `${stage}: the viewer is at ${y}-${x}, not ${corner}`,
  );
  return box;
}

/** The one canvas of `picture` shows the colour the mock screen paints. */
async function assertPicture(picture, stage) {
  const canvas = picture.locator("canvas");
  await countIs(`${stage}: the viewer's canvas`, canvas, 1);
  await until(`${stage}: the mock screen colour on the canvas`, async () => {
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
}

/**
 * Presses the middle of `picture` with the mouse: while view-only it is
 * inert, so whatever takes the press there gets it, not the canvas.
 */
async function pressPicture(page, picture) {
  const box = await boxOf(picture, "the viewer's picture");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/**
 * The live screen of the node beside the wide chat, through the engine and
 * node to the mock VNC server: Screen → Preview floats a small view-only
 * picture at the upper right that moves nothing in the chat and leaves its
 * message field usable; it starts pinned, which Screen and Pin screen both
 * switch, and can be dragged to another corner and moved with the arrow
 * keys. Expand screen, by key or click, shows the same
 * session large, still view-only until Take over; Escape then belongs to
 * the node, and Shift+Escape or Exit takeover ends the input. Stop preview
 * closes it, with focus back on Screen. Both sizes pass axe.
 */
async function checkScreen(page, rfb, shots) {
  const stage = "the screen viewer";
  const { stats } = rfb;
  const opened = stats.connections;
  const rest = await boxOf(messageField(page), "the message field");
  const viewer = await startPreview(page, stage);
  await visible(viewer.live);
  const { picture } = viewer;
  await assertPicture(picture, stage);
  const box = await assertCorner(page, viewer, "top-right", stage);
  check(
    box.width >= 240 && box.width <= 360,
    `${stage}: the small viewer is ${String(Math.round(box.width))}px wide`,
  );
  await assertFieldStays(page, rest, stage);
  check(
    (await viewer.takeOver.count()) === 0,
    `${stage}: the small viewer offers Take over`,
  );
  // The chat stays usable, and the viewer takes no focus from it.
  const field = messageField(page);
  await field.click();
  await page.keyboard.type("e2e beside the screen");
  check(
    (await field.inputValue()) === "e2e beside the screen" &&
      (await focused(field)),
    `${stage}: the message field cannot be used beside it`,
  );
  await field.fill("");
  await axe(page, `${stage} (small)`);
  await screenshot(page, shots, "screen-small");

  const pinned = async (on) =>
    (await viewer.pin.getAttribute("aria-pressed")) === String(on) &&
    (await screenButton(page).getAttribute("aria-pressed")) === String(on);
  check(await pinned(true), `${stage}: a preview does not start pinned`);
  await screenButton(page).click();
  await until(`${stage}: unpinned from Screen`, () => pinned(false));
  check(
    await viewer.small.isVisible(),
    `${stage}: unpinning it from Screen closed it`,
  );
  // Left pinned: unpinned, it would close by itself during what follows.
  await viewer.pin.click();
  await until(`${stage}: pinned`, () => pinned(true));

  // A drag of the picture moves it without expanding it; the arrow keys
  // move it corner by corner, keeping the focus.
  const grip = await boxOf(viewer.expand, `${stage}: Expand screen`);
  const from = { x: grip.x + grip.width / 2, y: grip.y + grip.height / 2 };
  const { width, height } = page.viewportSize() ?? DESKTOP;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(width * 0.2, height * 0.8, { steps: 12 });
  await page.mouse.up();
  await assertCorner(page, viewer, "bottom-left", `${stage}, dragged`);
  check(
    (await viewer.large.count()) === 0,
    `${stage}: dragging it expanded it`,
  );
  await viewer.expand.focus();
  for (const [key, corner] of [
    ["ArrowRight", "bottom-right"],
    ["ArrowUp", "top-right"],
  ]) {
    await page.keyboard.press(key);
    await assertCorner(page, viewer, corner, `${stage}, ${key}`);
    check(await focused(viewer.expand), `${stage}: ${key} lost the focus`);
  }

  await page.keyboard.press("Enter");
  await visible(viewer.large);
  await until(`${stage}: focus on the large viewer`, () =>
    focused(viewer.large),
  );
  await visible(viewer.live);
  await visible(viewer.takeOver);
  await assertPicture(picture, `${stage} (large)`);
  await pressPicture(page, picture);
  await sleep(1_000);
  check(
    stats.pointerEvents === 0 && stats.keyEvents === 0,
    "preview sent input to the screen",
  );
  await axe(page, `${stage} (large)`);
  await page.keyboard.press("Escape");
  await visible(viewer.small);
  await until(`${stage}: focus on Expand screen after Escape`, () =>
    focused(viewer.expand),
  );
  check(
    (await viewer.takeOver.count()) === 0,
    `${stage}: the viewer made small again offers Take over`,
  );

  await viewer.expand.click();
  await visible(viewer.large);
  await viewer.takeOver.click();
  await visible(viewer.exitTakeover);
  await pressPicture(page, picture);
  await until("takeover pointer input on the mock screen", () =>
    Promise.resolve(stats.pointerPresses > 0),
  );
  const typed = stats.keyEvents;
  await page.keyboard.press("Escape");
  await until("Escape on the mock screen during takeover", () =>
    Promise.resolve(stats.keyEvents > typed),
  );
  check(
    (await viewer.large.isVisible()) && (await viewer.exitTakeover.isVisible()),
    `${stage}: Escape during takeover left it`,
  );
  await axe(page, `${stage} (takeover)`);
  await screenshot(page, shots, "takeover");
  await page.keyboard.press("Shift+Escape");
  await until(`${stage}: focus on Take over after Shift+Escape`, () =>
    focused(viewer.takeOver),
  );
  check(
    await viewer.large.isVisible(),
    `${stage}: Shift+Escape also made the viewer small`,
  );
  // Releases of what was held may still arrive; then nothing more does.
  await sleep(500);
  const presses = stats.pointerPresses;
  await pressPicture(page, picture);
  await sleep(500);
  check(
    stats.pointerPresses === presses,
    "the viewer sent input after takeover ended",
  );
  await viewer.takeOver.click();
  await viewer.exitTakeover.click();
  await until(`${stage}: focus on Take over after Exit takeover`, () =>
    focused(viewer.takeOver),
  );
  await viewer.minimize.click();
  await visible(viewer.small);
  await until(`${stage}: focus on Expand screen after Minimize`, () =>
    focused(viewer.expand),
  );
  check(
    stats.connections === opened + 1,
    `${stage}: resizing or taking over opened another session`,
  );

  await viewer.stop.click();
  await assertScreenClosed(page, rfb, stage);
  await until(`${stage}: focus on Screen after Stop preview`, () =>
    focused(screenButton(page)),
  );
  check(
    (await screenButton(page).getAttribute("aria-expanded")) === "false" &&
      (await screenButton(page).getAttribute("aria-pressed")) === "false" &&
      (await page
        .getByRole("dialog", { name: "Screen", exact: true })
        .count()) === 0,
    `${stage}: Stop preview left Screen open or pinned`,
  );
  await assertFieldStays(page, rest, `${stage}, closed`);
  check(stats.failure === null, `mock VNC: ${String(stats.failure)}`);
  check(stats.frames > 0, "the viewer requested no framebuffer");
}

/**
 * Two devices on one screen: while the first views the node, the second is
 * told so quietly, without an alert, and does not try again by itself nor
 * disturb the first. Once the first stops, Reconnect shows the screen on
 * the second, whose viewer is left open.
 */
async function checkBusyScreen(page, secondPage, rfb) {
  const stage = "a screen in use";
  const first = await startPreview(page, `${stage} (device 1)`);
  await visible(first.live);
  const sockets = () =>
    screenSockets.filter((counts) => counts.label === "device 2").length;
  const { connections } = rfb.stats;
  const second = await startPreview(secondPage, `${stage} (device 2)`);
  await visible(
    second.small.getByText("Another device is viewing this screen."),
  );
  await visible(second.reconnect);
  check(
    (await second.small.getByRole("alert").count()) === 0,
    `${stage}: device 2 shows it as an alert`,
  );
  await axe(secondPage, `${stage} (device 2)`);
  await sleep(2_000);
  check(
    sockets() === 1 && rfb.stats.connections === connections,
    `${stage}: device 2 tried again by itself`,
  );
  check(
    (await first.live.isVisible()) && rfb.stats.open === 1,
    `${stage}: device 2 ended the viewer of device 1`,
  );
  await first.stop.click();
  await assertScreenClosed(page, rfb, `${stage} (device 1)`);
  await second.reconnect.click();
  await visible(second.live);
  await assertPicture(second.picture, `${stage} (device 2)`);
  check(
    sockets() === 2,
    `${stage}: Reconnect opened more than one connection on device 2`,
  );
}

/**
 * Screen on a narrow screen, from the chat list and back to it: the open
 * chat's row opens it with focus on Back to chats; the chat header holds
 * Screen beside Back to chats, both in view on one row, and no AI switch.
 * Screen opens its popup over the chat, which stays shown, and Close screen
 * returns the focus. Preview floats a small live picture of the node;
 * Expand screen fills the phone with it, and Minimize screen puts it back.
 * Back to chats closes the viewer and its connection and returns focus to
 * the row; the chat opened again has its draft and no viewer. With `audit`,
 * each step passes axe and is saved as `shot`, `shot`-small, and
 * `shot`-large in `shots`.
 */
async function checkScreenNav(
  page,
  stage,
  { rfb, audit = false, shots = null, shot = "" },
) {
  const looked = async (what, suffix) => {
    await assertNoHorizontalOverflow(page, `${stage} ${what}`);
    if (audit) {
      await axe(page, `${stage} ${what}`);
      await screenshot(page, shots, `${shot}${suffix}`);
    }
  };
  await countIs(`${stage}: a viewer`, screenViewer(page).mounted, 0);
  const row = chatList(page).locator('button[aria-current="true"]');
  await row.click();
  const chat = await visible(conversation(page));
  const label = (await chat.getAttribute("aria-label")) ?? "";
  const bot = label.replace(/^Conversation with /, "");
  const header = page.getByRole("region", { name: bot, exact: true });
  const toChats = header.getByRole("button", {
    name: "Back to chats",
    exact: true,
  });
  await until(`${stage}: focus on Back to chats`, () => focused(toChats));
  const opener = await visible(
    header.getByRole("button", { name: "Screen", exact: true }),
  );
  await assertNoHeaderAi(page, bot, stage);
  await inView(page, `${stage} chat`, {
    "Back to chats": toChats,
    "the Screen button": opener,
  });
  const toChatsBox = await toChats.boundingBox();
  const openerBox = await opener.boundingBox();
  check(
    toChatsBox !== null &&
      openerBox !== null &&
      Math.abs(
        toChatsBox.y +
          toChatsBox.height / 2 -
          (openerBox.y + openerBox.height / 2),
      ) <
        openerBox.height / 2,
    `${stage}: Screen is not on the header's row`,
  );
  const field = messageField(page);
  const draft = `e2e draft ${stage}`;
  await field.fill(draft);

  const popup = await openScreen(page, stage);
  await visible(previewButton(popup), NODE_TIMEOUT_MS);
  await restingBox(popup, `${stage}: the Screen popup`);
  await inView(page, stage, { "the Screen popup": popup });
  await looked("Screen", "");
  check(
    (await chat.isVisible()) &&
      (await page
        .getByRole("button", { name: "Back to chat", exact: true })
        .count()) === 0,
    `${stage}: Screen left the chat`,
  );
  await popup
    .getByRole("button", { name: "Close screen", exact: true })
    .click();
  await gone(popup);
  await until(`${stage}: focus back on Screen`, () => focused(opener));

  const viewer = await startPreview(page, stage);
  await visible(viewer.live);
  const small = await assertCorner(page, viewer, "top-right", stage);
  const { width, height } = page.viewportSize() ?? NARROW;
  check(
    small.width < Math.min(320, width),
    `${stage}: the small viewer is as wide as on a desktop`,
  );
  await looked("small viewer", "-small");
  await viewer.expand.click();
  await visible(viewer.large);
  const large = await restingBox(viewer.large, `${stage}: the large viewer`);
  check(
    large !== null &&
      Math.abs(large.width - width) <= 1 &&
      Math.abs(large.height - height) <= 1,
    `${stage}: the expanded viewer does not fill the screen`,
  );
  await inView(page, `${stage} large viewer`, {
    "Minimize screen": viewer.minimize,
    "Take over": viewer.takeOver,
    "Stop preview": viewer.stop,
  });
  await looked("large viewer", "-large");
  await viewer.minimize.click();
  await visible(viewer.small);
  await until(`${stage}: focus on Expand screen after Minimize`, () =>
    focused(viewer.expand),
  );

  await toChats.click();
  await until(`${stage}: focus back on the chat's row`, () => focused(row));
  await assertScreenClosed(page, rfb, `${stage}: leaving the chat`);

  await row.click();
  check(
    (await (await visible(conversation(page))).getAttribute("aria-label")) ===
      label && (await field.inputValue()) === draft,
    `${stage}: the chat or its draft was lost on the way to Screen and back`,
  );
  await countIs(
    `${stage}: viewers in the chat opened again`,
    viewer.mounted,
    0,
  );
  await field.fill("");
  await toChats.click();
  await until(`${stage}: focus back on the chat's row`, () => focused(row));
}

/**
 * On the chat list of a narrow screen: withdraws the scopes of the node
 * from its details in Settings → Nodes, so that it waits for approval
 * again, then opens Nodes straight from the badge beside Settings and
 * approves it.
 */
async function checkPendingNarrow(page, shots) {
  const stage = "a pending node (narrow)";
  const settings = await openSettings(page);
  const entry = nodeEntry(await settings.show("Nodes"));
  await openNodeDetails(entry, stage);
  await entry.getByRole("button", { name: "Withdraw", exact: true }).click();
  await entry
    .getByRole("button", { name: "Withdraw scopes", exact: true })
    .click();
  await visible(
    entry.getByText("Pending approval", { exact: true }),
    NODE_TIMEOUT_MS,
  );
  await settings.close();
  const { dialog, nodes, close } = await openPendingNodes(page, stage);
  await settled(dialog, stage);
  await assertNoHorizontalOverflow(page, stage);
  await assertDialogFits(dialog, stage);
  await axe(page, stage);
  await screenshot(page, shots, "nodes-pending-narrow");
  await approveNode(page, nodes);
  await close();
  // The badge that opened Settings is gone; the button beside it stays.
  await until(`${stage}: focus on Settings after closing it`, () =>
    focused(
      appControls(page).getByRole("button", { name: "Settings", exact: true }),
    ),
  );
  log("a phone opened the pending node from its badge and approved it");
}

/**
 * Revokes the node `id`, run by the service `node`, from its details in
 * Settings → Nodes: only its confirmation does it, the engine then lists
 * the node no more, and Screen has nothing left to preview.
 */
async function revokeNode(page, env, id, node, rfb) {
  const listed = async () =>
    (await devices(env)).some(
      (entry) => entry.kind === "node" && entry.id === id,
    );
  const settings = await openSettings(page);
  const entry = await visible(nodeEntry(await settings.show("Nodes")));
  await openNodeDetails(entry, "revoking the node");
  const revoke = entry.getByRole("button", { name: "Revoke", exact: true });
  const confirm = page.getByRole("dialog", { name: /^Revoke .+\?$/ });
  await revoke.click();
  await visible(confirm);
  await settled(confirm, "the node's revoke confirmation");
  await axe(page, "the node's revoke confirmation");
  await confirm.getByRole("button", { name: "Cancel", exact: true }).click();
  await gone(confirm);
  await until("focus back on Revoke after Cancel", () => focused(revoke));
  check(await listed(), "Cancel revoked the node");
  // Losing its access may end the node process.
  node.stopping = true;
  await revoke.click();
  await visible(confirm);
  await confirm.getByRole("button", { name: "Revoke", exact: true }).click();
  // While the confirmation is open, the entry under it has no role.
  await gone(confirm);
  await gone(entry, NODE_TIMEOUT_MS);
  await until(
    "the engine to list the revoked node no more",
    async () => !(await listed()),
  );
  await settings.close();
  const popup = await openScreen(page, "without a node");
  await visible(popup.getByText("No nodes yet", { exact: true }));
  check(
    (await previewButton(popup).count()) === 0,
    "Screen offers a preview without a node",
  );
  await page.keyboard.press("Escape");
  await gone(popup);
  await assertScreenClosed(page, rfb, "without a node");
  log("the node was revoked in Settings and its screen is gone");
}

function pairingField(page) {
  return page.getByRole("textbox", { name: "Pairing link or token" });
}

/** Goes back from the chat a narrow screen shows to the chat list. */
async function backToChats(page) {
  const back = page.getByRole("button", { name: "Back to chats", exact: true });
  await (await visible(back)).click();
}

/**
 * Opens the current chat from the chat list, runs `action` in it, and goes
 * back to the list.
 */
async function fromChatList(page, action) {
  await chatList(page).locator('button[aria-current="true"]').click();
  await visible(conversation(page));
  await action();
  await backToChats(page);
}

/** The chat's message field. */
function messageField(page) {
  return page.getByRole("textbox", { name: "Message", exact: true });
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

/** The Settings sections, in the order of the section list. */
const SETTINGS_SECTIONS = [
  "Appearance",
  "Privacy",
  "Bot settings",
  "AI Accounts",
  "Nodes",
  "Devices",
  "OLLO",
  "Helper model",
  "Archived chats",
];
/** Below this width Settings shows its section list and one page in turn. */
const SETTINGS_SPLIT_WIDTH = 768;

/**
 * The entry of the only node on the Nodes page `nodes`. Its name is the host
 * name of the machine once the node connected, so it is found by its place.
 */
function nodeEntry(nodes) {
  return nodes
    .getByRole("list", { name: "Nodes", exact: true })
    .getByRole("listitem");
}

/** Opens the closed details of a node's `entry`, which hold its removals. */
async function openNodeDetails(entry, stage) {
  const details = entry.getByRole("button", { name: "Details", exact: true });
  await details.click();
  await until(
    `${stage}: the node's details to open`,
    async () => (await details.getAttribute("aria-expanded")) === "true",
  );
}

/** The badge beside Settings, there only while a node waits for approval. */
function pendingBadge(page) {
  return appControls(page).getByRole("button", {
    name: /^\d+ pending nodes?$/,
  });
}

/**
 * Opens Settings from the badge of the one pending node: straight on Nodes,
 * also on a narrow screen, where Back to settings leads to the list. The
 * Settings button beside it keeps its name. Returns the dialog, its Nodes
 * page, and `close`.
 */
async function openPendingNodes(page, stage) {
  const badge = await visible(
    appControls(page).getByRole("button", {
      name: "1 pending node",
      exact: true,
    }),
    NODE_TIMEOUT_MS,
  );
  await inView(page, stage, {
    "the pending node badge": badge,
    Settings: appControls(page).getByRole("button", {
      name: "Settings",
      exact: true,
    }),
  });
  await badge.click();
  const dialog = await visible(
    page.getByRole("dialog", { name: "Settings", exact: true }),
  );
  const nodes = await visible(
    dialog.getByRole("region", { name: "Nodes", exact: true }),
  );
  const narrow =
    (page.viewportSize()?.width ?? DESKTOP.width) < SETTINGS_SPLIT_WIDTH;
  await countIs(
    `${stage}: Back to settings`,
    dialog.getByRole("button", { name: "Back to settings", exact: true }),
    narrow ? 1 : 0,
  );
  if (!narrow) {
    check(
      (await dialog
        .getByRole("navigation", { name: "Settings sections", exact: true })
        .getByRole("button", { name: /^Nodes\b/ })
        .getAttribute("aria-current")) === "page",
      `${stage}: the Settings list does not mark Nodes as shown`,
    );
  }
  return {
    dialog,
    nodes,
    async close() {
      await dialog.getByRole("button", { name: "Close", exact: true }).click();
      await gone(dialog);
    },
  };
}

/**
 * Approves the pending node on the Nodes page `nodes` with every scope
 * it starts with, and waits until it is approved, shows those scopes, and
 * the badge is gone.
 */
async function approveNode(page, nodes) {
  const entry = nodeEntry(nodes);
  await visible(entry.getByText("Pending approval", { exact: true }));
  for (const scope of ["Shell", "Files", "Screen"]) {
    check(
      await entry.getByRole("checkbox", { name: scope }).isChecked(),
      `scope ${scope} is not preselected`,
    );
  }
  await entry.getByRole("button", { name: "Approve node" }).click();
  await visible(entry.getByText("Approved", { exact: true }), NODE_TIMEOUT_MS);
  const allowed = entry.getByRole("group", {
    name: "Allowed scopes",
    exact: true,
  });
  for (const scope of ["Shell", "Files", "Screen"]) {
    await visible(allowed.getByText(scope, { exact: true }));
  }
  // Settings covers the badge, which is then hidden from the roles.
  await gone(
    page.getByRole("button", {
      name: /^\d+ pending nodes?$/,
      includeHidden: true,
    }),
  );
}

/** Whether `locator` holds the page's focus. */
function focused(locator) {
  return locator.evaluate(
    (element) => element === element.ownerDocument.activeElement,
  );
}

/** The label of the chosen option of a native select. */
function selectedLabel(select) {
  return select.evaluate((element) => element.selectedOptions[0]?.label ?? "");
}

/** The bot the engine creates, whose chat the demo mostly uses. */
const DEFAULT_BOT = "croffle";

/**
 * Opens Settings from the app controls. A wide screen shows Appearance
 * next to the section list; a narrow one shows the list alone, with no
 * section marked as shown. Bot settings in the section list is a collapsed
 * disclosure whose expanded branch lists every bot, also a single one, as
 * an indented entry named after it, and nothing else, in a list "Bots"
 * inside the same navigation; expanding or collapsing it opens no page and
 * keeps the one shown. The result shows a section page by its list entry,
 * or the page of a bot by its entry in that branch, reached with the
 * arrow keys from Bot settings and opened with Enter on a narrow screen. A
 * wide screen keeps the branch expanded next to that page, marks its entry
 * as shown, and offers no way back; a narrow screen goes back to the list
 * first with its only Back to settings, checking that focus returns to the
 * entry of the page it left with the branch still expanded.
 */
async function openSettings(page) {
  await appControls(page)
    .getByRole("button", { name: "Settings", exact: true })
    .click();
  const dialog = await visible(
    page.getByRole("dialog", { name: "Settings", exact: true }),
  );
  const narrow =
    (page.viewportSize()?.width ?? DESKTOP.width) < SETTINGS_SPLIT_WIDTH;
  const nav = dialog.getByRole("navigation", {
    name: "Settings sections",
    exact: true,
  });
  const entry = (title) =>
    nav.getByRole("button", { name: title, exact: true });
  const region = (title) =>
    dialog.getByRole("region", { name: title, exact: true });
  const disclosure = entry("Bot settings");
  const bots = nav.getByRole("list", { name: "Bots", exact: true });
  const botEntry = (name) => bots.getByRole("button", { name, exact: true });
  /** The page shown, a section or a bot, or null for the narrow list. */
  let shown = null;
  /** Whether `shown` is a bot's page. */
  let shownBot = false;
  /** The list entry of the page shown. */
  const shownEntry = () => (shownBot ? botEntry(shown) : entry(shown));
  const backs = async (stage) => {
    check(
      (await dialog
        .getByRole("button", { name: "Back to bots", exact: true })
        .count()) === 0,
      `${stage} offers Back to bots`,
    );
    await countIs(
      `${stage}: Back to settings`,
      dialog.getByRole("button", { name: "Back to settings", exact: true }),
      narrow ? 1 : 0,
    );
  };
  /** Goes back from the page shown to the narrow list. */
  const back = async () => {
    await backs(`the narrow page ${shown}`);
    await dialog
      .getByRole("button", { name: "Back to settings", exact: true })
      .click();
    await region(shown).waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
    const left = await visible(shownEntry());
    check(
      await focused(left),
      `Back to settings did not return focus to ${shown}`,
    );
    if (shownBot) {
      check(
        (await disclosure.getAttribute("aria-expanded")) === "true",
        `Back to settings from ${shown} collapsed Bot settings`,
      );
    }
    shown = null;
    shownBot = false;
  };
  /** Shows the narrow list, if a page is shown on a narrow screen. */
  const toList = async () => {
    if (narrow && shown !== null) {
      await back();
    }
  };
  /** The page shown is still shown and, on a wide screen, marked so. */
  const kept = async (stage) => {
    if (narrow) {
      check(
        (await nav.isVisible()) &&
          (await dialog
            .getByRole("button", { name: "Back to settings", exact: true })
            .count()) === 0,
        `${stage} opened a page on a narrow screen`,
      );
      return;
    }
    await visible(region(shown));
    if (!shownBot || (await bots.isVisible())) {
      check(
        (await shownEntry().getAttribute("aria-current")) === "page",
        `${stage}: the Settings list does not mark ${shown} as shown`,
      );
    }
  };
  if (narrow) {
    for (const title of SETTINGS_SECTIONS) {
      check(
        (await (await visible(entry(title))).getAttribute("aria-current")) ===
          null,
        `the narrow Settings list marks ${title} as shown`,
      );
    }
  } else {
    await visible(region("Appearance"));
    check(
      (await entry("Appearance").getAttribute("aria-current")) === "page",
      "Settings does not open at Appearance",
    );
    shown = "Appearance";
  }
  check(
    (await disclosure.getAttribute("aria-expanded")) === "false" &&
      !(await bots.isVisible()),
    "Settings opens with Bot settings expanded",
  );
  return {
    dialog,
    narrow,
    /** Shows the section page `title` and returns it. */
    async show(title) {
      if (shown === title && !shownBot) {
        return region(title);
      }
      await toList();
      await entry(title).click();
      const shownPage = await visible(region(title));
      if (!narrow) {
        check(
          (await entry(title).getAttribute("aria-current")) === "page",
          `the Settings list does not mark ${title} as shown`,
        );
      }
      shown = title;
      shownBot = false;
      return shownPage;
    },
    /**
     * Expands Bot settings, or collapses it with `open` false, from the
     * keyboard on a narrow screen, which opens no page and keeps the one
     * shown.
     */
    async expand(open = true) {
      const stage = `${open ? "expanding" : "collapsing"} Bot settings`;
      await toList();
      await visible(disclosure);
      if ((await disclosure.getAttribute("aria-expanded")) !== String(open)) {
        if (narrow) {
          await disclosure.focus();
          await page.keyboard.press("Enter");
        } else {
          await disclosure.click();
        }
      }
      await until(
        `${stage} saying so`,
        async () =>
          (await disclosure.getAttribute("aria-expanded")) === String(open),
      );
      await bots.waitFor({
        state: open ? "visible" : "hidden",
        timeout: STEP_TIMEOUT_MS,
      });
      await kept(stage);
    },
    /**
     * Shows the page of the bot `name` from its entry under Bot settings,
     * expanding it first, and returns that page.
     */
    async bot(name) {
      if (shown === name && shownBot) {
        return region(name);
      }
      const left = shownBot ? botEntry(shown) : null;
      await this.expand();
      const child = await visible(botEntry(name));
      if (narrow) {
        // The arrow keys walk from Bot settings into its bots.
        const children = bots.getByRole("button");
        const count = await children.count();
        await disclosure.focus();
        for (let moves = 0; moves < count && !(await focused(child));) {
          await page.keyboard.press("ArrowDown");
          moves += 1;
          if (moves === 1) {
            check(
              await focused(children.first()),
              "ArrowDown from Bot settings does not reach its first bot",
            );
          }
        }
        check(
          await focused(child),
          `the arrow keys do not reach ${name} under Bot settings`,
        );
        if (await focused(children.last())) {
          // The last bot ends the branch: next is the next section.
          await page.keyboard.press("ArrowDown");
          check(
            await focused(entry("AI Accounts")),
            "ArrowDown from the last bot does not leave Bot settings",
          );
          await page.keyboard.press("ArrowUp");
          check(
            await focused(child),
            "ArrowUp from AI Accounts does not return to the last bot",
          );
        }
        await page.keyboard.press("Enter");
      } else {
        await child.click();
      }
      const botPage = await visible(region(name));
      shown = name;
      shownBot = true;
      await backs(`${name}'s page`);
      check(
        (await botPage
          .getByRole("list", { name: "Bots", exact: true })
          .count()) === 0,
        `${name}'s page lists the bots`,
      );
      if (narrow) {
        await nav.waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
      } else {
        // The branch stays expanded beside the page, marking only this bot.
        check(
          (await disclosure.getAttribute("aria-expanded")) === "true" &&
            (await bots.isVisible()),
          `opening ${name} collapsed Bot settings`,
        );
        await kept(`${name}'s page`);
        if (left !== null) {
          check(
            (await left.getAttribute("aria-current")) === null,
            `the Settings list still marks the bot it left as shown`,
          );
        }
      }
      return botPage;
    },
    /**
     * Bot settings, expanded, lists exactly the bots `names`, top to
     * bottom, each indented under it.
     */
    async assertBots(names, stage) {
      await this.expand();
      const items = bots.getByRole("listitem");
      await countIs(
        `${stage}: the entries of Bot settings`,
        items,
        names.length,
      );
      const parent = await boxOf(disclosure, "Bot settings");
      let top = -Infinity;
      for (const name of names) {
        const box = await boxOf(
          await visible(botEntry(name)),
          `${name} in Bot settings`,
        );
        check(box.y > top, `${stage}: Bot settings lists ${name} out of order`);
        check(
          box.x > parent.x,
          `${stage}: ${name} is not indented under Bot settings`,
        );
        top = box.y;
      }
    },
    /**
     * After a search for a setting under Bot settings was cleared, the
     * section list shows Bot settings expanded with the entry `name`, the
     * chat's bot unless given, marked as shown on a wide screen.
     */
    async assertFound(stage, name = DEFAULT_BOT) {
      await visible(nav);
      check(
        (await disclosure.getAttribute("aria-expanded")) === "true",
        `${stage}: Bot settings is not expanded`,
      );
      const child = await visible(botEntry(name));
      if (!narrow) {
        await visible(region(name));
        check(
          (await child.getAttribute("aria-current")) === "page",
          `${stage}: the Settings list does not mark ${name} as shown`,
        );
      }
    },
    async close() {
      await dialog.getByRole("button", { name: "Close", exact: true }).click();
      await gone(dialog);
    },
  };
}

/**
 * The page of the bot `name`, opened from Bot settings, once its choices
 * are loaded: its "Model order" and "Approvals" sections are shown, with
 * no archived chats and no switch to another bot.
 */
async function botPage(settings, name = DEFAULT_BOT) {
  const bot = await settings.bot(name);
  await visible(bot.getByRole("heading", { name: "Model order", exact: true }));
  await visible(approvalsOf(bot).mode);
  check(
    (await bot
      .getByRole("region", { name: "Archived chats", exact: true })
      .count()) === 0,
    `${name}'s settings list archived chats`,
  );
  check(
    (await bot.getByRole("group", { name: "Bot", exact: true }).count()) === 0,
    `${name}'s settings offer a switch to another bot`,
  );
  return bot;
}

/** The helper's choice that follows the engine's own preference. */
const HELPER_AUTOMATIC = "Automatic";

/** The fields of the page Helper model; `model` shows with an account only. */
function helperFields(helper) {
  const field = (name) => helper.getByRole("combobox", { name, exact: true });
  return { account: field("Account"), model: field("Model") };
}

/** The approval kinds of a bot's Approvals, in order, as labelled there. */
const APPROVAL_KINDS = Object.freeze([
  "Commands and files",
  "Computer use",
  "Channel messages",
  "SOUL changes",
  "Skills",
  "Schedules",
  "Bot handoffs",
]);

/**
 * The Approvals section of a bot's page: "Approval mode" sets every kind
 * at once and shows Custom while they differ; "Customize approvals" opens
 * a select for each kind.
 */
function approvalsOf(bot) {
  const section = bot.getByRole("region", { name: "Approvals", exact: true });
  const select = (name) => section.getByRole("combobox", { name, exact: true });
  return {
    section,
    mode: select("Approval mode"),
    customize: section.getByRole("button", {
      name: "Customize approvals",
      exact: true,
    }),
    kind: select,
  };
}

/**
 * The Approvals of `bot` show `mode` (Auto, Manual, or Custom), with Custom
 * offered only then and never as a choice. With `kinds` (each kind's Auto
 * or Manual), "Customize approvals" is opened if it is not and each kind
 * shows its own mode.
 */
async function assertApprovals(bot, mode, stage, kinds = null) {
  const approvals = approvalsOf(bot);
  await until(`${stage}: Approval mode ${mode}`, async () => {
    await visible(approvals.mode);
    return (await selectedLabel(approvals.mode)) === mode;
  });
  const custom = await approvals.mode.evaluate((element) =>
    [...element.options]
      .filter((option) => option.label === "Custom")
      .map((option) => option.disabled),
  );
  check(
    mode === "Custom" ? custom.length === 1 && custom[0] : custom.length === 0,
    `${stage}: Approval mode offers Custom ${mode === "Custom" ? "as a choice" : "while every approval is the same"}`,
  );
  if (kinds === null) {
    return;
  }
  if ((await approvals.customize.getAttribute("aria-expanded")) !== "true") {
    await approvals.customize.click();
  }
  check(
    (await approvals.customize.getAttribute("aria-expanded")) === "true",
    `${stage}: Customize approvals does not say it is open`,
  );
  for (const [index, kind] of APPROVAL_KINDS.entries()) {
    const select = await visible(approvals.kind(kind));
    await assertOptions(select, ["Auto", "Manual"], `${stage}: ${kind}`);
    check(
      (await selectedLabel(select)) === kinds[index],
      `${stage}: ${kind} is not on ${kinds[index]}`,
    );
  }
}

/**
 * Runs `action` on the Approvals of `bot` and waits for the approval write
 * it starts: the engine must accept it and the section must then say
 * "Saved.", without a "Not saved" alert.
 */
async function approvalsSaved(page, bot, stage, action) {
  const { section } = approvalsOf(bot);
  const answer = page
    .waitForResponse(
      (response) =>
        response.request().method() === "POST" &&
        new URL(response.url()).pathname === "/api/ai/approvals",
      { timeout: STEP_TIMEOUT_MS },
    )
    .catch((error) => error);
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no approval write`, { cause: response });
  }
  const refused = section.getByRole("alert").filter({ hasText: /^Not saved/ });
  if (!response.ok()) {
    await visible(refused);
    throw new Error(
      `${stage}: ${String(response.status())}: ${(await refused.first().innerText()).slice(0, 120)}`,
    );
  }
  await visible(section.getByRole("status").filter({ hasText: /^Saved\.$/ }));
  check((await refused.count()) === 0, `${stage}: Approvals say Not saved`);
}

/**
 * Runs `action` on a bot's page and waits for the AI settings write it
 * starts: the engine must accept it and the page, outside its Approvals,
 * must then say "Saved."; a refused write fails with the page's "Not
 * saved" reason. The response is awaited from before the action so a quick
 * write is not missed.
 */
async function autosaved(page, bot, stage, action) {
  const answer = page
    .waitForResponse(
      (response) =>
        response.request().method() === "POST" &&
        new URL(response.url()).pathname === "/api/ai/settings",
      { timeout: STEP_TIMEOUT_MS },
    )
    .catch((error) => error);
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no AI settings write`, { cause: response });
  }
  const refused = bot.getByRole("alert").filter({ hasText: /^Not saved/ });
  if (!response.ok()) {
    await visible(refused);
    throw new Error(
      `${stage}: ${String(response.status())}: ${(await refused.first().innerText()).slice(0, 120)}`,
    );
  }
  await until(`${stage}: Saved.`, () =>
    bot
      .getByRole("status")
      .filter({ hasText: /^Saved\.$/ })
      .evaluateAll((statuses) =>
        statuses.some((status) => status.closest("#approvals") === null),
      ),
  );
  check((await refused.count()) === 0, `${stage}: the page says Not saved`);
}

/** What a bot's page says while its only model has no account. */
const UNBOUND_NOTE = "Choose an account to connect this bot.";
/** The Account choices of a bot's page for the accounts the demo signs in. */
const CLAUDE_ACCOUNT = "E2E Claude (Claude Code)";
const CODEX_ACCOUNT = "E2E Codex (Codex)";
/** The Account choices for every account of a provider, oldest first. */
const ALL_CLAUDE = "All Claude Code accounts";
const ALL_CODEX = "All Codex accounts";
/** What the Account of a model without an account yet shows. */
const CHOOSE_ACCOUNT = "Choose an account";
/** The model and effort choice of the CLI's own default. */
const AUTO = "Auto";
/** The model choice that opens the custom model ID field. */
const CUSTOM = "Custom…";

/**
 * The name the pickers give an effort level the CLI reports: its ID with
 * a capital first letter and runs of - and _ as a space.
 */
function effortName(level) {
  return `${level.charAt(0).toUpperCase()}${level.slice(1)}`.replace(
    /[-_]+/gu,
    " ",
  );
}

/**
 * The fake catalogs' models the demo picks: each CLI's default, the one
 * with Fast mode, and the Claude Code one without efforts or Fast mode.
 * The Fast models' last level is one the defaults do not offer.
 */
const CLAUDE_DEFAULT = CLAUDE_MODELS.find((entry) => entry.default);
const CLAUDE_FAST = CLAUDE_MODELS.find((entry) => entry.fast);
const CLAUDE_PLAIN = CLAUDE_MODELS.find(
  (entry) => entry.efforts.length === 0 && !entry.fast,
);
const CODEX_FAST = CODEX_MODELS.find((entry) => entry.fast);
const CLAUDE_TOP = CLAUDE_FAST?.efforts.at(-1) ?? "";
const CODEX_TOP = CODEX_FAST?.efforts.at(-1) ?? "";
check(
  CLAUDE_DEFAULT !== undefined &&
    CLAUDE_DEFAULT.efforts.includes("high") &&
    !CLAUDE_DEFAULT.efforts.includes(CLAUDE_TOP) &&
    CLAUDE_FAST?.efforts.includes("high") === true &&
    CLAUDE_PLAIN !== undefined &&
    CODEX_FAST !== undefined,
  "the fake catalogs lack the models the demo picks",
);

/**
 * The bot's only model while it has no account: Auto, with no effort or
 * Fast mode until an account is chosen.
 */
const UNBOUND = Object.freeze([
  { account: CHOOSE_ACCOUNT, model: AUTO, unbound: true },
]);

/**
 * The models the demo leaves its bot with, in order: the same Claude Code
 * account on Auto with High effort (a level of the CLI's default model) and
 * on a custom model, then the Codex account on its Fast model's last level
 * in Fast mode. Chat is answered by the first one, so it replies with
 * `--effort=high` and without a `--model`. An entry without `effort` is on
 * Auto; one without `fast` offers no Fast mode.
 */
const MODEL_ORDER = Object.freeze([
  { account: CLAUDE_ACCOUNT, model: AUTO, effort: effortName("high") },
  { account: CLAUDE_ACCOUNT, model: CUSTOM, custom: "e2e-model" },
  {
    account: CODEX_ACCOUNT,
    model: CODEX_FAST.label,
    effort: effortName(CODEX_TOP),
    fast: true,
  },
]);

/**
 * The controls of model `n` (from 1) in a bot's model order. The account
 * and the effort are buttons named after what they show ("Account 1: …",
 * "Effort 1 High effort") that open their choices as a group named
 * "Account 1" or "Effort 1", each floating at its button; only the model
 * is a select.
 */
function step(bot, n) {
  const index = String(n);
  const named = (role, name) => bot.getByRole(role, { name, exact: true });
  return {
    account: bot.getByRole("button", {
      name: new RegExp(`^Account ${index}: `, "u"),
    }),
    accountIs: (label) => named("button", `Account ${index}: ${label}`),
    accounts: named("group", `Account ${index}`),
    model: named("combobox", `Model ${index}`),
    custom: named("textbox", `Custom model ID ${index}`),
    effort: bot.getByRole("button", {
      name: new RegExp(`^Effort ${index} .* effort$`, "u"),
    }),
    effortIs: (level) => named("button", `Effort ${index} ${level} effort`),
    efforts: named("group", `Effort ${index}`),
    fast: named("button", `Fast mode ${index}`),
    up: named("button", `Move ${index} up`),
    down: named("button", `Move ${index} down`),
    remove: named("button", `Remove ${index}`),
  };
}

/**
 * Picks `name` among the choices `opener` opens as `group`, opening them
 * unless they are open already: they close and leave the focus on
 * `opener`, or on `focusAfter` when given.
 */
async function pickIn(opener, group, name, focusAfter = opener) {
  if ((await group.count()) === 0) {
    await opener.click();
  }
  await (
    await visible(group)
  )
    .getByRole("button", { name, exact: true })
    .click();
  await gone(group);
  await until(`focus after choosing ${name}`, () => focused(focusAfter));
}

/** The names of the choices in an open `group`, in order. */
function choiceNames(group) {
  return group
    .getByRole("button")
    .evaluateAll((buttons) =>
      buttons.map(
        (button) =>
          button.getAttribute("aria-label") ?? button.textContent?.trim() ?? "",
      ),
    );
}

/** The labels of the enabled options of a native select, in order. */
function optionLabels(select) {
  return select.evaluate((element) =>
    Array.from(element.options)
      .filter((option) => !option.disabled)
      .map((option) => option.label),
  );
}

/**
 * `read()` gives exactly the `expected` choices, in order, once the models
 * the CLI reports have loaded.
 */
async function assertChoices(read, expected, stage) {
  const want = JSON.stringify(expected);
  let seen = "";
  try {
    await until(`${stage}: the choices`, async () => {
      seen = JSON.stringify(await read());
      return seen === want;
    });
  } catch (error) {
    throw new Error(`${stage}: offers ${seen}, not ${want}`, { cause: error });
  }
}

/** The model select offers exactly `expected`, in order. */
function assertOptions(select, expected, stage) {
  return assertChoices(() => optionLabels(select), expected, stage);
}

/** The levels model `entry` of a model order offers as its effort. */
function effortsOf(entry) {
  const catalog = [CODEX_ACCOUNT, ALL_CODEX].includes(entry.account)
    ? CODEX_MODELS
    : CLAUDE_MODELS;
  const model = catalog.find((listed) =>
    entry.model === AUTO ? listed.default : listed.label === entry.model,
  );
  return [AUTO, ...(model?.efforts ?? []).map(effortName)];
}

/** Whether boxes `a` and `b` are both there and the same within 0.5px. */
function sameBox(a, b) {
  return (
    a !== null &&
    b !== null &&
    ["x", "y", "width", "height"].every(
      (key) => Math.abs(a[key] - b[key]) <= 0.5,
    )
  );
}

/** The box of the open popup `group` (`what`) once it stopped moving in. */
async function restingBox(group, what) {
  await group.evaluate((element) =>
    Promise.all(
      element
        .getAnimations({ subtree: true })
        .filter((animation) =>
          Number.isFinite(animation.effect?.getComputedTiming().endTime),
        )
        .map((animation) => animation.finished),
    ),
  );
  let area = null;
  await until(`${what} to settle`, async () => {
    const before = await group.boundingBox();
    await sleep(100);
    area = await group.boundingBox();
    return sameBox(before, area);
  });
  return area;
}

/**
 * The names of the choices of the open `group` that show in its box but
 * are not the topmost thing at their middle: clipped or covered.
 */
function coveredChoices(group) {
  return group.evaluate((element) => {
    const shown = element.getBoundingClientRect();
    return Array.from(element.querySelectorAll("button"))
      .filter((choice) => {
        const box = choice.getBoundingClientRect();
        const x = box.left + box.width / 2;
        const y = box.top + box.height / 2;
        // A choice scrolled out of a long list is not shown.
        return (
          y >= shown.top &&
          y <= shown.bottom &&
          !choice.contains(choice.ownerDocument.elementFromPoint(x, y))
        );
      })
      .map(
        (choice) =>
          choice.getAttribute("aria-label") ?? choice.textContent?.trim() ?? "",
      );
  });
}

/**
 * Where the card of `fields` and its model sit on the screen, then the
 * scroll position and range of every scroll container around the model
 * (a box whose overflow scrolls or clips, and the page).
 */
async function cardLayout(fields) {
  const card = fields.account.locator("xpath=ancestor::li[1]");
  const [frame, model, scrolls] = await Promise.all([
    boxOf(card, "the card"),
    boxOf(fields.model, "the card's model"),
    fields.model.evaluate((element) => {
      const found = [];
      const page = element.ownerDocument.scrollingElement;
      for (let box = element.parentElement; box; box = box.parentElement) {
        const { overflowY } = globalThis.getComputedStyle(box);
        if (box === page || /auto|scroll|hidden|clip/u.test(overflowY)) {
          found.push(box.scrollTop, box.scrollHeight);
        }
      }
      return found;
    }),
  ]);
  return [
    frame.x,
    frame.y,
    frame.width,
    frame.height,
    model.x - frame.x,
    model.y - frame.y,
    ...scrolls,
  ];
}

/** Whether two `cardLayout` results match within half a pixel. */
function sameLayout(a, b) {
  return (
    a.length === b.length &&
    a.every((value, index) => Math.abs(value - (b[index] ?? NaN)) <= 0.5)
  );
}

/** The gap between a model's effort button and its open levels, in px. */
const EFFORT_GAP = 4;
/**
 * How much less room a side may show than the other before the levels
 * must open there: the list is capped to the room in 2rem steps.
 */
const ROOM_STEP = 32;

/**
 * The effort of a model offers exactly `expected`, in order, with only
 * `current` pressed, as a menu its button opens while keeping the focus:
 * one level under the other, floating exactly 4px over the button where
 * the whole menu fits in what shows it (the screen cut by every box
 * around the button that clips, kept 8px from those edges), else 4px
 * under it, shown whole there or where the other side holds no more of
 * it, flush with one edge of the button. It lies wholly in Settings and
 * the screen, shows its pressed level, has no level clipped or covered,
 * and leaves the card, its model, and every scroll position as they
 * were; with `shot`, it is saved as that screenshot. The arrow keys walk
 * the levels round from the button without choosing, and Escape closes
 * them, leaving Settings open with the focus on the button; nothing is
 * written. With nothing but Auto to offer, the button may instead be
 * disabled.
 */
async function assertEfforts(
  fields,
  expected,
  stage,
  { current = AUTO, shots = null, shot = null } = {},
) {
  if (JSON.stringify(expected) === JSON.stringify([AUTO])) {
    if (await fields.effort.isDisabled()) {
      return;
    }
  } else {
    // Its levels arrive with the models the CLI reports.
    await until(`${stage}: an effort to choose`, () =>
      fields.effort.isEnabled(),
    );
  }
  const page = fields.effort.page();
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  await fields.effort.scrollIntoViewIfNeeded();
  const before = await cardLayout(fields);
  await noSettingsWrite(page, stage, async () => {
    await fields.effort.click();
    const group = await visible(fields.efforts);
    check(
      await focused(fields.effort),
      `${stage}: opening the levels took the focus from the effort`,
    );
    await assertChoices(() => choiceNames(group), expected, stage);
    const marked = group.getByRole("button", { pressed: true });
    const onlyCurrent = async () =>
      (await marked.count()) === 1 &&
      (await pressed(
        group.getByRole("button", { name: current, exact: true }),
      ));
    check(
      await onlyCurrent(),
      `${stage}: the levels do not mark only ${current}`,
    );
    const area = await restingBox(group, `${stage}: the levels`);
    const [button, panel, choices, clip, full, mark] = await Promise.all([
      boxOf(fields.effort, `${stage}: the effort`),
      boxOf(dialog, `${stage}: Settings`),
      Promise.all(
        (await group.getByRole("button").all()).map((choice) =>
          boxOf(choice, `${stage}: a level`),
        ),
      ),
      fields.effort.evaluate((element) => {
        let top = 0;
        let bottom = globalThis.innerHeight;
        for (let box = element.parentElement; box; box = box.parentElement) {
          const { overflowY } = globalThis.getComputedStyle(box);
          if (/auto|scroll|hidden|clip/u.test(overflowY)) {
            const inner = box.getBoundingClientRect().top + box.clientTop;
            top = Math.max(top, inner);
            bottom = Math.min(bottom, inner + box.clientHeight);
          }
        }
        return { top, bottom };
      }),
      group.evaluate(
        (element) => element.scrollHeight <= element.clientHeight + 1,
      ),
      boxOf(marked, `${stage}: the pressed level`),
    ]);
    const { width, height } = page.viewportSize() ?? DESKTOP;
    const inside = (inner, outer) =>
      inner.x >= outer.x - 0.5 &&
      inner.y >= outer.y - 0.5 &&
      inner.x + inner.width <= outer.x + outer.width + 0.5 &&
      inner.y + inner.height <= outer.y + outer.height + 0.5;
    check(
      inside(area, { x: 0, y: 0, width, height }) &&
        inside(area, panel) &&
        area.y >= clip.top - 0.5 &&
        area.y + area.height <= clip.bottom + 0.5,
      `${stage}: the levels do not fit in Settings and the screen`,
    );
    const under = button.y + button.height;
    const room = { above: button.y - clip.top, below: clip.bottom - under };
    const shownHeight = full ? area.height : area.height + ROOM_STEP;
    const gapAbove = button.y - (area.y + area.height);
    const gapBelow = area.y - under;
    const above = Math.abs(gapAbove - EFFORT_GAP) <= 0.5;
    const below = Math.abs(gapBelow - EFFORT_GAP) <= 0.5;
    check(
      above || below,
      `${stage}: the levels float ${gapAbove.toFixed(1)}px over or ${gapBelow.toFixed(1)}px under their button, not ${String(EFFORT_GAP)}px`,
    );
    const edges = EFFORT_GAP + 8;
    check(
      above
        ? full || room.below - edges <= shownHeight
        : room.above - edges < shownHeight,
      `${stage}: the levels open ${above ? "over" : "under"} their button (${String(Math.round(room.above))}px over it, ${String(Math.round(room.below))}px under it, ${String(Math.round(area.height))}px high${full ? "" : ", scrolling"})`,
    );
    check(
      (Math.abs(area.x - button.x) <= 0.5 ||
        Math.abs(area.x + area.width - (button.x + button.width)) <= 0.5) &&
        choices.every(
          (choice, index) =>
            Math.abs(choice.x - (choices[0]?.x ?? 0)) <= 0.5 &&
            (index === 0 ||
              choice.y >=
                (choices[index - 1]?.y ?? 0) +
                  (choices[index - 1]?.height ?? 0) -
                  1),
        ),
      `${stage}: the levels are not one under the other at an edge of their button`,
    );
    const middle = mark.y + mark.height / 2;
    check(
      middle >= area.y && middle <= area.y + area.height,
      `${stage}: the pressed level ${current} is scrolled out of the levels`,
    );
    const covered = await coveredChoices(group);
    check(
      covered.length === 0,
      `${stage}: the levels ${covered.join(", ")} are clipped or covered`,
    );
    check(
      sameLayout(before, await cardLayout(fields)),
      `${stage}: opening the levels moved the card, its model, or a scroll position`,
    );
    if (shot !== null) {
      await screenshot(page, shots, shot);
    }
    const levels = group.getByRole("button");
    await page.keyboard.press("ArrowDown");
    check(
      await focused(levels.first()),
      `${stage}: ArrowDown from the effort does not reach the first level`,
    );
    await page.keyboard.press("ArrowUp");
    check(
      await focused(levels.last()),
      `${stage}: ArrowUp from the first level does not wrap to the last`,
    );
    check(await onlyCurrent(), `${stage}: walking the levels chose one`);
    await page.keyboard.press("Escape");
    await gone(group);
  });
  check(
    (await dialog.isVisible()) && (await focused(fields.effort)),
    `${stage}: Escape on the effort choices closed Settings or lost the focus`,
  );
  check(
    sameLayout(before, await cardLayout(fields)),
    `${stage}: the levels left the card, its model, or a scroll position moved`,
  );
}

/**
 * The account choices of a model float as a popup at its button, which
 * keeps the focus: right under it, or just above it only where the space
 * under it is too short, from its left edge unless that would cross the
 * right edge of Settings or the screen, one choice under the other. The
 * popup lies wholly inside Settings and the screen, each choice it shows
 * is the topmost thing at its middle (not clipped or covered), and the
 * card and its model sit as they do without it. The choices are `expected`
 * (in any order), with the current one pressed. Escape closes them and
 * leaves the focus on the button.
 */
async function assertAccounts(fields, expected, current, stage) {
  if ((await fields.accounts.count()) === 0) {
    await fields.account.click();
  }
  const tray = await visible(fields.accounts);
  check(
    await focused(fields.account),
    `${stage}: opening the account choices took the focus from the account`,
  );
  const named = await Promise.all(
    expected.map((name) =>
      tray.getByRole("button", { name, exact: true }).count(),
    ),
  );
  check(
    named.every((count) => count === 1) &&
      (await tray.getByRole("button").count()) === expected.length,
    `${stage}: the account choices are not exactly ${expected.join(", ")}`,
  );
  const page = fields.account.page();
  const card = fields.account.locator("xpath=ancestor::li[1]");
  const dialog = page.getByRole("dialog", { name: "Settings", exact: true });
  const area = await restingBox(tray, `${stage}: the account choices`);
  /** Where the card's model sits in the card, and the card's size. */
  const layout = async () => {
    const [frame, model] = await Promise.all([
      card.boundingBox(),
      fields.model.boundingBox(),
    ]);
    return frame === null || model === null
      ? null
      : {
          x: model.x - frame.x,
          y: model.y - frame.y,
          width: frame.width,
          height: frame.height,
        };
  };
  const [button, panel, open, ...choices] = await Promise.all([
    fields.account.boundingBox(),
    dialog.boundingBox(),
    layout(),
    ...(await tray.getByRole("button").all()).map((choice) =>
      choice.boundingBox(),
    ),
  ]);
  const { width, height } = page.viewportSize() ?? DESKTOP;
  const screen = { x: 0, y: 0, width, height };
  const inside = (inner, outer) =>
    inner.x >= outer.x - 0.5 &&
    inner.y >= outer.y - 0.5 &&
    inner.x + inner.width <= outer.x + outer.width + 0.5 &&
    inner.y + inner.height <= outer.y + outer.height + 0.5;
  check(
    button !== null &&
      area !== null &&
      panel !== null &&
      inside(area, screen) &&
      inside(area, panel),
    `${stage}: the account choices do not fit in Settings and the screen`,
  );
  // The lowest the popup may reach: the screen's bottom edge, or that of
  // a box around the button that clips what overflows it.
  const floor = await fields.account.evaluate((element) => {
    let bottom = globalThis.innerHeight;
    for (let box = element.parentElement; box; box = box.parentElement) {
      const { overflowY } = globalThis.getComputedStyle(box);
      if (/auto|scroll|hidden|clip/u.test(overflowY)) {
        bottom = Math.min(bottom, box.getBoundingClientRect().bottom);
      }
    }
    return bottom;
  });
  const under = button.y + button.height;
  const below = area.y >= under - 1 && area.y - under <= 16;
  const above =
    area.y + area.height <= button.y + 1 &&
    button.y - (area.y + area.height) <= 16 &&
    floor - under < area.height + 16;
  const right = Math.min(panel.x + panel.width, width);
  check(
    (below || above) &&
      area.x <= button.x + button.width &&
      area.x + area.width >= button.x &&
      (Math.abs(area.x - button.x) <= 16 ||
        area.x + area.width >= right - 16) &&
      choices.every(
        (choice, index) =>
          choice !== null &&
          (index === 0 ||
            choice.y >= (choices[index - 1]?.y ?? 0) + choice.height - 1),
      ),
    `${stage}: the account choices are not rows floating at the account`,
  );
  const covered = await coveredChoices(tray);
  check(
    covered.length === 0,
    `${stage}: the account choices ${covered.join(", ")} are clipped or covered`,
  );
  if (current !== null) {
    check(
      await pressed(tray.getByRole("button", { name: current, exact: true })),
      `${stage}: the account choices do not mark ${current}`,
    );
  }
  await page.keyboard.press("Escape");
  await gone(tray);
  check(
    await focused(fields.account),
    `${stage}: Escape on the account choices closed Settings or lost the focus`,
  );
  check(
    sameBox(open, await layout()),
    `${stage}: the account choices moved the card or its model`,
  );
}

/** Whether `button` is a toggle that is on. */
async function pressed(button) {
  return (await button.getAttribute("aria-pressed")) === "true";
}

/** A bot's button that adds a model at the end of the order. */
function addModel(bot) {
  return bot.getByRole("button", { name: "Add model", exact: true });
}

/** What model `n` of a bot's page shows; a control that is not shown is left out. */
async function shownStep(bot, n) {
  const fields = step(bot, n);
  const shown = async (control, read) =>
    (await control.count()) === 0 ? undefined : read(control);
  const [account, model, custom, effort, fast] = await Promise.all([
    shown(fields.account, async (button) =>
      ((await button.getAttribute("aria-label")) ?? "").replace(
        /^Account \d+: /u,
        "",
      ),
    ),
    shown(fields.model, selectedLabel),
    shown(fields.custom, (field) => field.inputValue()),
    // The button shows the level followed by "effort".
    shown(fields.effort, async (button) =>
      (await button.innerText()).trim().replace(/\s+effort$/u, ""),
    ),
    shown(fields.fast, pressed),
  ]);
  return { account, model, custom, effort, fast };
}

/**
 * A bot's page lists exactly `steps`, in order, once the models the CLIs report
 * have loaded: each model's account, model choice, custom model ID (shown
 * only for a custom model), effort (Auto without `effort`; none for a
 * model without an account), and Fast mode (offered only with `fast`, on
 * or off). The only model has no Remove button, as a bot always keeps a
 * model; while it has no account, its model is Auto and cannot be
 * changed, no other model can be added, and the page asks for an account.
 */
async function assertSteps(bot, steps, stage) {
  const want = JSON.stringify(
    steps.map((entry) => ({
      account: entry.account,
      model: entry.model,
      custom: entry.custom,
      effort: entry.unbound === true ? undefined : (entry.effort ?? AUTO),
      fast: entry.fast,
    })),
  );
  let seen = "";
  try {
    await until(`${stage}: the model order`, async () => {
      seen = JSON.stringify(
        await Promise.all(steps.map((_, index) => shownStep(bot, index + 1))),
      );
      return (
        seen === want &&
        (await step(bot, steps.length + 1).account.count()) === 0
      );
    });
  } catch (error) {
    throw new Error(
      `${stage}: the bot's page shows ${seen}, not ${want}, or more models`,
      { cause: error },
    );
  }
  const first = step(bot, 1);
  check(
    steps.length > 1 || (await first.remove.count()) === 0,
    `${stage}: the only model can be removed`,
  );
  const note = bot.getByText(UNBOUND_NOTE, { exact: true });
  if (steps[0]?.unbound === true) {
    await visible(note);
    check(
      (await first.model.isDisabled()) &&
        (await first.up.count()) === 0 &&
        (await addModel(bot).count()) === 0,
      `${stage}: the model without an account can be changed, moved, or joined`,
    );
  } else {
    check(
      (await note.count()) === 0,
      `${stage}: the bot's page asks for an account`,
    );
  }
}

/** Whether two boxes overlap. */
function overlap(a, b) {
  return (
    a.x < b.x + b.width &&
    b.x < a.x + a.width &&
    a.y < b.y + b.height &&
    b.y < a.y + a.height
  );
}

/** Below this width a model card gives its account a line of its own. */
const CARD_SPLIT_WIDTH = 640;

/**
 * The `count` cards of a bot's model order are compact and tidy on the
 * current screen, with no choices open: in each, the account button sits
 * on the header line beside the card's actions without touching them, or
 * on phones on its own line under them, and the model, its effort, and its
 * Fast mode follow on one line below, from the account's left edge and
 * close together; none sticks out of the card, and on wider screens none
 * is stretched across it. The models and the Remove buttons of every card
 * line up, and a card with a fine pointer and no custom model ID or note
 * takes little height.
 */
async function assertCompactSteps(bot, count, stage) {
  const page = bot.page();
  const cards = bot
    .getByRole("list", { name: "Model order", exact: true })
    .getByRole("listitem");
  const width = (page.viewportSize() ?? DESKTOP).width;
  const narrowest = width < NARROW.width;
  const phone = width < CARD_SPLIT_WIDTH;
  const coarse = await page.evaluate(
    () => globalThis.matchMedia("(pointer: coarse)").matches,
  );
  const lefts = [];
  const rights = [];
  for (let n = 1; n <= count; n += 1) {
    const fields = step(bot, n);
    const at = `${stage}: model ${String(n)}`;
    const card = cards.nth(n - 1);
    const box = async (control) =>
      (await control.count()) === 0 ? null : control.boundingBox();
    const [frame, account, model, effort, fast, remove, up] = await Promise.all(
      [
        card,
        fields.account,
        fields.model,
        fields.effort,
        fields.fast,
        fields.remove,
        fields.up,
      ].map(box),
    );
    check(
      frame !== null && account !== null && model !== null,
      `${at}: a control is not shown`,
    );
    check(
      (await card.getByRole("group").count()) === 0,
      `${at}: the card shows its choices without being asked`,
    );
    const middle = (shape) => shape.y + shape.height / 2;
    for (const [name, shape] of Object.entries({
      account,
      model,
      effort,
      fast,
      remove,
    })) {
      check(
        shape === null ||
          (shape.x >= frame.x - 0.5 &&
            shape.x + shape.width <= frame.x + frame.width + 0.5),
        `${at}: its ${name} sticks out of the card`,
      );
    }
    const header = remove ?? up;
    check(
      account.y + account.height <= model.y + 1 &&
        (header === null ||
          (phone
            ? header.y + header.height <= account.y + 1
            : !overlap(header, account) &&
              Math.abs(middle(header) - middle(account)) <= 8)),
      `${at}: the account is not ${phone ? "under" : "beside"} the card's actions and above the model`,
    );
    check(
      Math.abs(account.x - model.x) <= 2,
      `${at}: the model does not start under the account`,
    );
    check(
      effort === null ||
        (Math.abs(middle(model) - middle(effort)) <= 4 &&
          effort.x >= model.x + model.width &&
          effort.x - (model.x + model.width) <= 16),
      `${at}: the effort does not follow the model closely on its line`,
    );
    check(
      fast === null ||
        (effort !== null &&
          ((fast.x >= effort.x + effort.width &&
            fast.x - (effort.x + effort.width) <= 16 &&
            Math.abs(middle(fast) - middle(effort)) <= 4) ||
            (narrowest && fast.y >= effort.y + effort.height))),
      `${at}: Fast mode does not follow the effort closely`,
    );
    check(
      phone ||
        (model.width <= frame.width * 0.6 &&
          (effort === null || effort.width <= frame.width * 0.5) &&
          account.width < frame.width - (remove?.width ?? 0)),
      `${at}: a control is stretched across the card (card ${String(Math.round(frame.width))}px, account ${String(Math.round(account.width))}px, model ${String(Math.round(model.width))}px, effort ${String(Math.round(effort?.width ?? 0))}px)`,
    );
    const custom = (await fields.custom.count()) > 0;
    const automatic = (
      await fields.account.getAttribute("aria-label")
    )?.includes(": All ");
    check(
      coarse || custom || automatic === true || frame.height <= 136,
      `${at}: the card is ${String(Math.round(frame.height))}px high`,
    );
    lefts.push(model.x);
    if (remove !== null) {
      rights.push(remove.x + remove.width);
    }
  }
  for (const [name, edges] of [
    ["models", lefts],
    ["Remove buttons", rights],
  ]) {
    check(
      edges.length === 0 || Math.max(...edges) - Math.min(...edges) <= 1,
      `${stage}: the ${name} of the model order do not line up (${edges.map((edge) => edge.toFixed(1)).join(", ")})`,
    );
  }
}

/**
 * Opens Settings and checks every section page: Appearance shows the
 * current theme and, with `appearance`, switches it there and back; the
 * reports switch is off; Bot settings expands to list only the only bot;
 * the bot's page, opened from it and without a switch to another bot,
 * lists the models of `steps` in order, compact, each effort opening its
 * levels as `assertEfforts` checks, shows the Approval mode `approval`, and
 * stays shown while Bot settings collapses and expands again; the AI
 * accounts page, the Nodes page (listing no node, or with `node` the
 * approved one, whose details open and close with Enter), and the
 * paired devices with this one are shown, nothing revocable until this
 * device's details are opened with Enter, showing the full dates it last
 * connected and paired and its whole address, and closed again; the OLLO login
 * is absent; Helper model is on Automatic, offering the signed-in accounts
 * of `steps` and no model; and Archived chats is empty. Each page, also
 * Devices with those details open, fits and
 * passes axe, also the section list of a narrow screen and the expanded
 * Bot settings; the bot's page is saved as the screenshot `shot`, if
 * given. With `search`, Bot settings is collapsed, Ctrl/Cmd-F focuses the
 * search, Escape clears a query without closing, and Enter opens the first
 * result for "model order": the page of the chat's bot with its first
 * account focused once it loaded, or, while that cannot be chosen, the
 * focus inside that page; the results "Archived chats" and "Helper model"
 * open their pages with the focus inside; from
 * there the result for "approval mode" opens the chat's bot's page again
 * with its Approval mode focused once loaded, and clearing that query
 * shows Bot settings expanded with that bot. Escape closes Settings, or
 * Close after a search.
 */
async function checkSettings(
  page,
  label,
  {
    appearance = false,
    search = false,
    steps = MODEL_ORDER,
    approval = "Manual",
    node = false,
    shots = null,
    shot = null,
  } = {},
) {
  const settings = await openSettings(page);
  const { dialog } = settings;
  const fits = async (stage) => {
    await settled(dialog, stage);
    await assertNoHorizontalOverflow(page, stage);
    await assertDialogFits(dialog, stage);
    await axe(page, stage);
  };
  if (settings.narrow) {
    await fits(`${label}: the section list`);
  }

  const dark = () =>
    page.evaluate(() =>
      globalThis.document.documentElement.classList.contains("dark"),
    );
  const theme = await settings.show("Appearance");
  const light = theme.getByRole("button", { name: "Light", exact: true });
  const darkButton = theme.getByRole("button", { name: "Dark", exact: true });
  const isDark = await dark();
  check(
    (await light.getAttribute("aria-pressed")) === String(!isDark) &&
      (await darkButton.getAttribute("aria-pressed")) === String(isDark),
    `${label}: Appearance does not show the current theme`,
  );
  await fits(`${label}: Appearance`);
  if (appearance) {
    await darkButton.click();
    await until("the dark theme from Appearance", dark);
    check(
      (await darkButton.getAttribute("aria-pressed")) === "true" &&
        (await light.getAttribute("aria-pressed")) === "false",
      `${label}: Appearance does not mark Dark as chosen`,
    );
    await settled(dialog, `${label}: Appearance (dark)`);
    await axe(page, `${label}: Appearance (dark)`);
    await light.click();
    await until("the light theme from Appearance", async () => !(await dark()));
  }

  const privacy = await settings.show("Privacy");
  const reports = await visible(
    privacy.getByRole("switch", {
      name: "Send usage and crash reports",
      exact: true,
    }),
  );
  check(!(await reports.isChecked()), `${label}: Settings shows reports as on`);
  await fits(`${label}: Privacy`);

  // Bot settings lists the only bot too, rather than opening its page.
  await settings.assertBots([DEFAULT_BOT], label);
  await fits(`${label}: the bots of Bot settings`);
  const bot = await botPage(settings);
  await assertSteps(bot, steps, label);
  await assertApprovals(bot, approval, label);
  await fits(`${label}: ${DEFAULT_BOT}'s settings`);
  await assertCompactSteps(bot, steps.length, `${label}: the model order`);
  if (shot !== null) {
    await screenshot(page, shots, shot);
  }
  for (const [index, entry] of steps.entries()) {
    if (entry.unbound !== true) {
      await assertEfforts(
        step(bot, index + 1),
        effortsOf(entry),
        `${label}: the effort of model ${String(index + 1)}`,
        {
          current: entry.effort ?? AUTO,
          shots,
          shot: index === 0 && shot !== null ? `${shot}-effort` : null,
        },
      );
    }
  }
  // Collapsing Bot settings keeps the bot's page, which expanding it again
  // marks as shown.
  await settings.expand(false);
  await settings.expand();

  const accounts = await settings.show("AI Accounts");
  await visible(
    accounts.getByRole("button", { name: "Add account", exact: true }),
  );
  await fits(`${label}: AI Accounts`);

  const nodes = await settings.show("Nodes");
  await visible(nodes.getByRole("button", { name: "Add node", exact: true }));
  await fits(`${label}: Nodes`);
  if (!node) {
    check(
      (await nodeEntry(nodes).count()) === 0,
      `${label}: Nodes lists a node before one paired`,
    );
  } else {
    // A node's details open from the keyboard and hold its removals.
    const entry = await visible(nodeEntry(nodes));
    await visible(entry.getByText("Approved", { exact: true }));
    const details = entry.getByRole("button", { name: "Details", exact: true });
    check(
      (await details.getAttribute("aria-expanded")) === "false",
      `${label}: a node's details start open`,
    );
    const removals = entry.getByRole("button", { name: /^(Withdraw|Revoke)/ });
    check(
      (await removals.count()) === 0,
      `${label}: Nodes offers Withdraw or Revoke before the details are opened`,
    );
    await details.focus();
    await page.keyboard.press("Enter");
    await until(
      `${label}: the node's details to open`,
      async () => (await details.getAttribute("aria-expanded")) === "true",
    );
    await visible(entry.getByText("Online", { exact: true }), NODE_TIMEOUT_MS);
    await countIs(`${label}: Withdraw and Revoke in the details`, removals, 2);
    await fits(`${label}: Nodes (open)`);
    await page.keyboard.press("Enter");
    await until(
      `${label}: the node's details to close`,
      async () => (await details.getAttribute("aria-expanded")) === "false",
    );
  }

  const paired = await settings.show("Devices");
  const list = await visible(
    paired.getByRole("list", { name: "Paired devices", exact: true }),
  );
  await visible(list.getByText("This device", { exact: true }));
  const mine = list.getByRole("listitem").filter({ hasText: "This device" });
  check(
    (await list.getByRole("button", { name: /^Revoke/ }).count()) === 0,
    `${label}: Devices offers Revoke before a device is opened`,
  );
  await fits(`${label}: Devices`);
  // This device's details open from the keyboard, inside its own card.
  const header = mine.locator("button[aria-expanded]");
  check(
    (await header.getAttribute("aria-expanded")) === "false",
    `${label}: a device starts open`,
  );
  await header.focus();
  await page.keyboard.press("Enter");
  await visible(mine.getByRole("button", { name: /^Revoke/ }));
  check(
    (await header.getAttribute("aria-expanded")) === "true",
    `${label}: this device's header does not say it is open`,
  );
  // The engine recorded this browser's socket before it answered Ready, so
  // the details show the full date it last connected and the full date it
  // paired, and the opened entry shows its whole address, which the
  // collapsed row may cut short on a phone. This browser reached the engine
  // over loopback, so the engine saw the page's own host as its address.
  const details = mine.locator(
    `[id="${String(await header.getAttribute("aria-controls"))}"]`,
  );
  await visible(details.getByText("Last connected", { exact: true }));
  await visible(details.getByText("Paired", { exact: true }));
  const year = String(new Date().getFullYear());
  for (const time of await details.locator("time").all()) {
    check(
      (await time.isVisible()) && (await time.innerText()).includes(year),
      `${label}: this device's details do not show a full date`,
    );
  }
  let whole = false;
  for (const address of await mine
    .getByText(new URL(page.url()).hostname, { exact: true })
    .all()) {
    whole ||=
      (await address.isVisible()) &&
      (await address.evaluate((element) => {
        for (let node = element; node !== null; node = node.parentElement) {
          if (
            globalThis.getComputedStyle(node).overflowX !== "visible" &&
            node.clientWidth > 0 &&
            node.scrollWidth > node.clientWidth + 0.5
          ) {
            return false;
          }
          if (node.tagName === "LI") return true;
        }
        return true;
      }));
  }
  check(whole, `${label}: this device's opened entry cuts its address short`);
  await fits(`${label}: Devices (open)`);
  await page.keyboard.press("Enter");
  await gone(mine.getByRole("button", { name: /^Revoke/ }));

  const ollo = await settings.show("OLLO");
  await visible(
    ollo.getByText(
      "Not set up on this engine. croffle works fully without it.",
    ),
  );
  check(
    (await dialog.getByLabel("One-time code").count()) === 0,
    `${label}: OLLO login offered without an OLLO endpoint`,
  );
  await fits(`${label}: OLLO`);

  const helper = await settings.show("Helper model");
  const labels = [
    ...new Set(
      steps
        .filter((entry) => entry.unbound !== true)
        .map((entry) => entry.account),
    ),
  ].sort();
  await until(`${label}: the helper's accounts`, async () => {
    const offered = await optionLabels(helperFields(helper).account);
    return (
      offered[0] === HELPER_AUTOMATIC &&
      offered.slice(1).sort().join("|") === labels.join("|")
    );
  });
  check(
    (await selectedLabel(helperFields(helper).account)) === HELPER_AUTOMATIC &&
      (await helperFields(helper).model.count()) === 0,
    `${label}: Helper model is not on Automatic alone`,
  );
  await fits(`${label}: Helper model`);

  const archived = await settings.show("Archived chats");
  await visible(archived.getByText("No archived chats.", { exact: true }));
  await fits(`${label}: Archived chats`);

  if (search) {
    // Search, not the section list, expands Bot settings for its result.
    await settings.expand(false);
    const field = dialog.getByRole("searchbox", {
      name: "Search settings",
      exact: true,
    });
    const sections = dialog.getByRole("navigation", {
      name: "Settings sections",
      exact: true,
    });
    await page.keyboard.press("ControlOrMeta+f");
    await until("Ctrl/Cmd-F focusing the search", () => focused(field));
    // Results replace the section list while a query is typed.
    await field.fill("ollo");
    await sections.waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
    await page.keyboard.press("Escape");
    await visible(sections);
    check(
      (await field.inputValue()) === "",
      `${label}: Escape in search did not clear the query`,
    );
    // A result is named by the setting's title followed by its page.
    await field.fill("model order");
    await visible(
      dialog
        .getByRole("list", { name: "Search results", exact: true })
        .getByRole("button", { name: /^Model order\b/ }),
    );
    await fits(`${label}: search results`);
    await field.press("Enter");
    // Search opens the page of the chat's bot.
    const found = await visible(
      dialog.getByRole("region", { name: DEFAULT_BOT, exact: true }),
    );
    /** Focus is in or on `scope`, the bot's page unless given. */
    const within = (scope = found) =>
      scope.evaluate(
        (element) =>
          element.contains(element.ownerDocument.activeElement) ||
          element === element.ownerDocument.activeElement,
      );
    const account = step(found, 1).account;
    await until("focus on the model order found by search", async () =>
      (await account.isEnabled()) ? focused(account) : within(),
    );
    const results = dialog.getByRole("list", {
      name: "Search results",
      exact: true,
    });
    for (const title of ["Archived chats", "Helper model"]) {
      await page.keyboard.press("ControlOrMeta+f");
      await until(`Ctrl/Cmd-F focusing the search for ${title}`, () =>
        focused(field),
      );
      await field.fill(title.toLowerCase());
      await (
        await visible(
          results.getByRole("button", { name: new RegExp(`^${title}\\b`) }),
        )
      ).click();
      const opened = await visible(
        dialog.getByRole("region", { name: title, exact: true }).first(),
      );
      await until(`focus on ${title} found by search`, () => within(opened));
    }
    // The AI settings found by search are the chat's bot's.
    await page.keyboard.press("ControlOrMeta+f");
    await until("Ctrl/Cmd-F focusing the search again", () => focused(field));
    await field.fill("approval mode");
    await (
      await visible(
        dialog
          .getByRole("list", { name: "Search results", exact: true })
          .getByRole("button", { name: /^Approvals\b/ }),
      )
    ).click();
    await visible(found);
    const mode = approvalsOf(found).mode;
    await until("focus on the approvals found by search", async () =>
      (await mode.isVisible()) ? focused(mode) : within(),
    );
    await page.keyboard.press("ControlOrMeta+f");
    await until("Ctrl/Cmd-F focusing the search once more", () =>
      focused(field),
    );
    await page.keyboard.press("Escape");
    await settings.assertFound(`${label}: the cleared search`);
    await settings.close();
  } else {
    await page.keyboard.press("Escape");
    await gone(dialog);
  }
}

/**
 * The page of a bot without an account on an engine without accounts: its
 * only model is the primary one on Auto, asking for an account, with no
 * effort, Fast mode, move, Remove, or "Add model". Its account can only
 * choose every account of a provider, none of them chosen yet; showing
 * and closing the choices writes nothing.
 */
async function checkUnbound(page, shots) {
  const settings = await openSettings(page);
  await noSettingsWrite(page, "Bot settings without an account", async () => {
    const bot = await botPage(settings);
    await assertSteps(bot, UNBOUND, "Bot settings without an account");
    await visible(bot.getByText(/^No accounts yet\./).first());
    const only = step(bot, 1);
    check(
      (await only.down.count()) === 0 && (await only.remove.count()) === 0,
      "Bot settings without accounts offers a move or a removal",
    );
    await assertAccounts(
      only,
      [ALL_CLAUDE, ALL_CODEX],
      null,
      "a model without accounts",
    );
    check(
      (await only.accounts.count()) === 0 &&
        (await only.accountIs(CHOOSE_ACCOUNT).count()) === 1,
      "closing the account choices chose an account",
    );
    await settled(settings.dialog, "Bot settings without an account");
    await assertDialogFits(settings.dialog, "Bot settings without an account");
    await assertCompactSteps(bot, 1, "Bot settings without an account");
    await axe(page, "Bot settings without an account");
    await screenshot(page, shots, "settings-bot-ai-unbound");
  });
  await settings.close();
  log("the bot's settings kept its only model on Auto, waiting for an account");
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

/** The sign-in dialog of `provider` ("Claude" or "ChatGPT (Codex)"). */
function signInDialog(page, provider) {
  return page.getByRole("dialog", {
    name: `Sign in with ${provider}`,
    exact: true,
  });
}

/**
 * An account added in Settings while the engine has no AI CLI: the empty
 * AI Accounts page offers a one-tap sign-in per provider and the named
 * add form; the named account's sign-in dialog reports the missing tool
 * without a link or code, and closing it removes the never signed-in
 * account with no profile directory left.
 */
async function checkMissingTool(page, aiHome, shots) {
  const settings = await openSettings(page);
  const ai = await settings.show("AI Accounts");
  const empty = ai.getByText("No accounts yet.", { exact: true });
  await visible(empty);
  for (const provider of ["Claude", "ChatGPT (Codex)"]) {
    await visible(
      ai.getByRole("button", { name: `Sign in with ${provider}`, exact: true }),
    );
  }
  await settled(settings.dialog, "AI settings");
  await screenshot(page, shots, "settings-ai");

  await ai.getByRole("button", { name: "Add account", exact: true }).click();
  await ai
    .getByRole("combobox", { name: "Provider", exact: true })
    .selectOption({ label: "Claude Code" });
  await ai
    .getByRole("textbox", { name: "Account name", exact: true })
    .fill("E2E account");
  await settled(settings.dialog, "the add account form");
  await axe(page, "the add account form");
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
  await settings.close();
  log("a sign-in without a CLI reported the missing tool; its account is gone");
}

/** The chat's title of `bot`, in its header. */
function chatTitle(page, bot) {
  return page
    .getByRole("region", { name: bot, exact: true })
    .getByRole("heading", { level: 2, name: bot, exact: true });
}

/**
 * The chat header of `bot` (the `header` holding its title, not the
 * conversation or the Connect AI card under it) neither switches nor names
 * the bot's AI.
 */
async function assertNoHeaderAi(page, bot, stage) {
  check(bot !== "", `${stage}: no bot to check the chat header of`);
  const header = page
    .getByRole("region", { name: bot, exact: true })
    .locator("header")
    .filter({
      has: page.getByRole("heading", { level: 2, name: bot, exact: true }),
    });
  await countIs(`${stage}: the chat header`, header, 1);
  check(
    (await header.getByRole("button", { name: /^AI for / }).count()) === 0 &&
      (await header
        .getByText(/\b(?:Claude Code|Codex|Not connected|Not signed in)\b/u)
        .count()) === 0,
    `${stage}: the chat header still switches or names the bot's AI`,
  );
}

/**
 * No line in the page repeats a finished sign-in: its dialog's success
 * step already said so, and the chat's account and model button shows
 * what the chat answers with. Checked once that button is ready, which a
 * sign-in from chat reaches only after it would have added such a line.
 */
async function assertNoSignInNotice(page, stage) {
  check(
    (await page
      .getByText(
        /\b(?:Claude|ChatGPT) is connected\b|\bnow answers with\b|\bkeeps its saved AI\b/u,
      )
      .count()) === 0 &&
      (await page
        .getByRole("button", { name: "Dismiss", exact: true })
        .count()) === 0,
    `${stage}: the page repeats the finished sign-in`,
  );
}

/** What the chat's account and model button is named before what it shows. */
const CHAT_PICKER = "Account and model for this chat: ";
/** The chat's account choices for the accounts the demo signs in. */
const CHAT_CLAUDE = "E2E Claude · Claude Code";
const CHAT_CODEX = "E2E Codex · Codex";

/**
 * The chat's one button for its account and model under the message
 * field; with `shown` ("Claude 1 · Auto"), only while it shows that.
 */
function chatPicker(page, shown) {
  return page.getByRole(
    "button",
    shown === undefined
      ? { name: new RegExp(`^${CHAT_PICKER}`, "u") }
      : { name: `${CHAT_PICKER}${shown}`, exact: true },
  );
}

/** The chat's account choices, open above its button. */
function chatAccounts(page) {
  return page.getByRole("group", {
    name: "Accounts for this chat",
    exact: true,
  });
}

/** The chat's models of the account `label`, open in the accounts' place. */
function chatModels(page, label) {
  return page.getByRole("group", { name: `Models for ${label}`, exact: true });
}

/** Whether the chat's button says its account and model are this chat's own. */
async function chatOnly(page) {
  return ((await chatPicker(page).getAttribute("title")) ?? "").includes(
    "This chat only",
  );
}

/** The box of `locator`, which must have one. */
async function boxOf(locator, what) {
  const box = await locator.boundingBox();
  check(box !== null, `${what} has no box`);
  return box;
}

/** Fails unless the message field still has the box `rest`. */
async function assertFieldStays(page, rest, stage) {
  const box = await boxOf(messageField(page), `${stage}: the message field`);
  check(
    Math.abs(box.y - rest.y) <= 0.5 &&
      Math.abs(box.height - rest.height) <= 0.5,
    `${stage}: the message field moved or resized`,
  );
}

/**
 * The open `menu` floats 4px above its `trigger` under the message field,
 * within the message form and the screen: from the trigger's left edge
 * with `left` (unless the form's right edge holds it), else over the
 * trigger's middle. Returns the menu's box.
 */
async function assertFloats(page, menu, trigger, { left = false, stage }) {
  const form = messageField(page).locator("xpath=ancestor::form[1]");
  const [box, anchor, frame] = await Promise.all([
    boxOf(menu, `${stage}: the menu`),
    boxOf(trigger, `${stage}: its button`),
    boxOf(form, `${stage}: the message form`),
  ]);
  const viewport = page.viewportSize() ?? DESKTOP;
  const gap = anchor.y - (box.y + box.height);
  check(
    Math.abs(gap - 4) <= 1.5,
    `${stage}: the menu floats ${gap.toFixed(1)}px above its button, not 4px`,
  );
  const right = box.x + box.width;
  const formRight = frame.x + frame.width;
  check(
    box.x >= frame.x - 0.5 &&
      right <= formRight + 0.5 &&
      box.y >= -0.5 &&
      right <= viewport.width + 0.5,
    `${stage}: the menu leaves the message form or the screen`,
  );
  const middle = anchor.x + anchor.width / 2;
  check(
    left
      ? Math.abs(box.x - anchor.x) <= 1 ||
          (box.x < anchor.x && Math.abs(right - formRight) <= 1)
      : box.x <= middle && middle <= right,
    `${stage}: the menu is not ${left ? "aligned with" : "over"} its button`,
  );
  return box;
}

/**
 * The open `group` holds exactly the buttons `expected`, by accessible
 * name, top to bottom, once the models the CLI reports have loaded.
 */
async function assertButtons(group, expected, stage) {
  const named = (name) => group.getByRole("button", { name, exact: true });
  let seen = "";
  try {
    await until(`${stage}: the choices`, async () => {
      seen = JSON.stringify(await choiceNames(group));
      const counts = await Promise.all(
        expected.map((name) => named(name).count()),
      );
      return (
        counts.every((count) => count === 1) &&
        (await group.getByRole("button").count()) === expected.length
      );
    });
  } catch (error) {
    throw new Error(
      `${stage}: offers ${seen}, not exactly ${JSON.stringify(expected)}`,
      { cause: error },
    );
  }
  const tops = await Promise.all(
    expected.map(async (name) => (await boxOf(named(name), name)).y),
  );
  check(
    tops.every(
      (top, index) => index === 0 || top >= (tops[index - 1] ?? 0) - 0.5,
    ),
    `${stage}: the choices are not in the order ${expected.join(", ")}`,
  );
}

/**
 * Picks `model` among the models of the account listed as `choice`
 * (labelled `label`) for the chat: the menu closes with the focus back on
 * the chat's button.
 */
async function pickChatModel(page, choice, label, model) {
  await chatPicker(page).click();
  await (
    await visible(chatAccounts(page))
  )
    .getByRole("button", { name: choice, exact: true })
    .click();
  const models = await visible(chatModels(page, label));
  await models.getByRole("button", { name: model, exact: true }).click();
  await gone(models);
  await until(`focus back after choosing ${model} for the chat`, () =>
    focused(chatPicker(page)),
  );
}

/**
 * The chat's account and model menu with nothing picked for the chat: its
 * button shows E2E Claude on Auto from Settings and opens the accounts 4px
 * above it, aligned with it, within the form and the screen, with Default
 * checked first and each signed-in account named with its provider. The
 * Codex account previews its models in the same place, none checked and
 * the hidden one left out; Back to accounts returns with the focus on it,
 * and Escape from either list, a press outside, or the focus leaving close
 * the menu. Nothing changes: the button shows the same, the message field
 * never moves, and nothing is written to Settings. With `audit`, both
 * lists pass axe and the models are saved as the screenshot
 * chat-models-preview in `shots`.
 */
async function checkChatMenus(
  page,
  stage,
  { audit = false, shots = null } = {},
) {
  await noSettingsWrite(page, stage, async () => {
    const trigger = await visible(chatPicker(page, `E2E Claude · ${AUTO}`));
    check(
      !(await chatOnly(page)),
      `${stage}: the chat has its own account or model before any pick`,
    );
    const rest = await boxOf(messageField(page), `${stage}: the message field`);
    const accounts = chatAccounts(page);
    const account = (name) =>
      accounts.getByRole("button", { name, exact: true });
    const codex = chatModels(page, "E2E Codex");

    await trigger.click();
    await visible(accounts);
    await visible(accounts.getByText("Account", { exact: true }));
    await assertButtons(
      accounts,
      ["Default", CHAT_CLAUDE, CHAT_CODEX, "Add account"],
      `${stage}: the chat's accounts`,
    );
    check(
      (await pressed(account("Default"))) &&
        !(await pressed(account(CHAT_CLAUDE))) &&
        !(await pressed(account(CHAT_CODEX))),
      `${stage}: the chat's accounts do not check Default alone`,
    );
    const listed = await assertFloats(page, accounts, trigger, {
      left: true,
      stage: `${stage}: the chat's accounts`,
    });
    await assertFieldStays(page, rest, `${stage}: the chat's accounts open`);
    await assertNoHorizontalOverflow(page, `${stage}: the chat's accounts`);
    if (audit) await axe(page, `${stage}: the chat's accounts`);

    // Another provider's account: its models in the same place, only shown.
    await account(CHAT_CODEX).click();
    await visible(codex);
    await gone(accounts);
    await assertButtons(
      codex,
      ["Back to accounts", AUTO, ...CODEX_MODELS.map((entry) => entry.label)],
      `${stage}: the Codex account's models for the chat`,
    );
    check(
      (await codex.locator('[aria-pressed="true"]').count()) === 0,
      `${stage}: a Codex model is checked before one is picked`,
    );
    const models = await assertFloats(page, codex, trigger, {
      left: true,
      stage: `${stage}: the Codex account's models`,
    });
    check(
      Math.abs(models.x - listed.x) <= 1 &&
        Math.abs(models.y + models.height - (listed.y + listed.height)) <= 1,
      `${stage}: the models do not open where the accounts were`,
    );
    await assertFieldStays(page, rest, `${stage}: the Codex models open`);
    await assertNoHorizontalOverflow(page, `${stage}: the Codex models`);
    if (audit) {
      await axe(page, `${stage}: the Codex account's models`);
      await screenshot(page, shots, "chat-models-preview");
    }
    check(
      (await chatPicker(page, `E2E Claude · ${AUTO}`).count()) === 1 &&
        !(await chatOnly(page)),
      `${stage}: previewing the Codex models changed the chat's account`,
    );

    await codex
      .getByRole("button", { name: "Back to accounts", exact: true })
      .click();
    await visible(accounts);
    await gone(codex);
    await until(`${stage}: focus back on the Codex account`, () =>
      focused(account(CHAT_CODEX)),
    );
    await page.keyboard.press("Escape");
    await gone(accounts);
    await until(`${stage}: focus back on the chat's button`, () =>
      focused(trigger),
    );

    // Escape from the models closes the menu too.
    await trigger.click();
    await (await visible(account(CHAT_CODEX))).click();
    await visible(codex);
    await page.keyboard.press("Escape");
    await gone(codex);
    check(
      (await accounts.count()) === 0,
      `${stage}: Escape on the models left the accounts open`,
    );
    await until(`${stage}: focus back on the chat's button after Escape`, () =>
      focused(trigger),
    );

    // A press outside (on the chat's title), or the focus leaving, closes
    // it where it is.
    const bot = (
      (await conversation(page).getAttribute("aria-label")) ?? ""
    ).replace(/^Conversation with /, "");
    await trigger.click();
    await visible(accounts);
    await chatTitle(page, bot).click();
    await gone(accounts);
    await trigger.click();
    await visible(accounts);
    await messageField(page).focus();
    await gone(accounts);

    check(
      (await chatPicker(page, `E2E Claude · ${AUTO}`).count()) === 1 &&
        !(await chatOnly(page)),
      `${stage}: closing the chat's menu changed its account or model`,
    );
    await assertFieldStays(page, rest, `${stage}: the chat's menu closed`);
  });
  log(
    `${stage}: the chat's accounts and the Codex models float above their button, changing nothing`,
  );
}

/**
 * Signs in from chat with the fake CLIs: the "Getting started" hint, the
 * Connect AI card, no AI switch in the chat header and no account or model
 * to pick; a Codex sign-in that shows its device page and code and is
 * cancelled (its new profile directory is gone when the dialog says so,
 * and closing drops its account); then, on a phone-sized screen, a Claude
 * Code sign-in whose wrong code fails readably and whose retry succeeds.
 * This first sign-in gives the bot without a provider Claude Code: nothing
 * in chat repeats the dialog's success, and the chat's account and model
 * button names the account on Auto, its accounts checking Default and
 * offering to add a Claude or a Codex account. The sign-in link is
 * checked, never opened.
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
  await visible(
    card.getByText(`Sign in so ${bot} can answer.`, { exact: true }),
  );
  await assertNoHeaderAi(page, bot, "before any sign-in");
  check(
    (await chatPicker(page).count()) === 0,
    "the chat offers an account and model before any sign-in",
  );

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

  // Claude Code on a phone, which shows the open chat: from the list, the
  // hint opens the chat with the card.
  await page.setViewportSize(NARROW);
  await backToChats(page);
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

  // The chat's button names the account that now answers, and nothing in
  // chat repeats the dialog's success.
  await page.setViewportSize(DESKTOP);
  const claudeChoice = await visible(chatPicker(page, `Claude 1 · ${AUTO}`));
  check(
    !(await chatOnly(page)),
    "the chat has its own account right after the first sign-in",
  );
  await assertNoSignInNotice(page, "after the Claude Code sign-in");
  await assertNoHeaderAi(page, bot, "after the Claude Code sign-in");
  await gone(card);
  await gone(hint);
  await assertNoSignInValues(page, "after the Claude Code sign-in");
  await axe(page, "the chat with Claude Code connected");
  await screenshot(page, shots, "connected");
  log("Claude Code signed in from chat and became the default");

  // The chat's accounts follow Settings (Default) and offer adding one.
  await noSettingsWrite(page, "the chat's accounts after sign-in", async () => {
    await claudeChoice.click();
    const accounts = await visible(chatAccounts(page));
    await assertButtons(
      accounts,
      ["Default", "Claude 1 · Claude Code", "Add account"],
      "the chat's accounts after sign-in",
    );
    check(
      (await pressed(
        accounts.getByRole("button", { name: "Default", exact: true }),
      )) &&
        !(await pressed(
          accounts.getByRole("button", {
            name: "Claude 1 · Claude Code",
            exact: true,
          }),
        )),
      "the chat's accounts do not check Default alone",
    );
    await assertFloats(page, accounts, claudeChoice, {
      left: true,
      stage: "the chat's accounts after sign-in",
    });
    const addAccount = accounts.getByRole("button", {
      name: "Add account",
      exact: true,
    });
    check(
      (await addAccount.getAttribute("aria-expanded")) === "false",
      "the chat's accounts do not start with adding an account collapsed",
    );
    await addAccount.click();
    await assertButtons(
      accounts,
      [
        "Default",
        "Claude 1 · Claude Code",
        "Add account",
        "Add Claude account",
        "Add ChatGPT (Codex) account",
      ],
      "the chat's accounts adding an account",
    );
    await axe(page, "the chat's accounts adding an account");
    await page.keyboard.press("Escape");
    await gone(accounts);
    await until("focus back on the chat's account and model", () =>
      focused(claudeChoice),
    );
  });
  log("the chat's button names the signed-in account, following Settings");
}

/** The row of the AI account `label` on AI Accounts. */
function row(ai, label) {
  return ai.getByRole("group", { name: `Account ${label}`, exact: true });
}

/** Runs the action `name` of the account `label` from its disclosure. */
async function act(ai, label, name) {
  const actions = row(ai, label).getByRole("button", {
    name: `Actions for ${label}`,
    exact: true,
  });
  if ((await actions.getAttribute("aria-expanded")) !== "true") {
    await actions.click();
  }
  check(
    (await actions.getAttribute("aria-expanded")) === "true",
    `the actions of ${label} do not open`,
  );
  await row(ai, label)
    .getByRole("button", { name: `${name} ${label}`, exact: true })
    .click();
}

/**
 * Sends no AI settings or approval write while `action` runs and for a
 * moment after it, which a request at any time in between would break.
 */
async function noSettingsWrite(page, stage, action) {
  let writes = 0;
  const count = (request) => {
    if (
      request.method() === "POST" &&
      ["/api/ai/settings", "/api/ai/approvals"].includes(
        new URL(request.url()).pathname,
      )
    ) {
      writes += 1;
    }
  };
  page.on("request", count);
  try {
    await action();
    await sleep(1_000);
  } finally {
    page.off("request", count);
  }
  check(writes === 0, `${stage}: the AI settings were written`);
}

/**
 * A Codex account added and signed in from AI Accounts: its sign-in shows
 * the device code until the fake Codex is approved, then says it is
 * connected without the code, and the account is listed under Codex with
 * its own profile directory; the chat behind Settings gets no line about
 * it.
 */
async function addCodexAccount(page, tools, aiHome) {
  const settings = await openSettings(page);
  const ai = await settings.show("AI Accounts");
  await ai.getByRole("button", { name: "Add account", exact: true }).click();
  await ai
    .getByRole("combobox", { name: "Provider", exact: true })
    .selectOption({ label: "Codex" });
  await ai
    .getByRole("textbox", { name: "Account name", exact: true })
    .fill("E2E Codex");
  await ai
    .getByRole("button", { name: "Add and sign in", exact: true })
    .click();
  const codex = await visible(signInDialog(page, "ChatGPT (Codex)"));
  await visible(codex.getByText(CODEX_CODE, { exact: true }));
  await approveCodex(tools);
  await visible(codex.getByText(/ChatGPT is connected/).first());
  check(
    (await codex.locator("[data-sensitive]").count()) === 0,
    "a finished Codex sign-in still shows its link or code",
  );
  await codex.getByRole("button", { name: "Done", exact: true }).click();
  await gone(codex);
  await visible(
    ai
      .getByRole("region", { name: "Codex", exact: true })
      .getByRole("group", { name: "Account E2E Codex", exact: true }),
  );
  check(
    (await profileDirs(aiHome)).length === 2,
    "the Codex account did not get its own profile directory",
  );
  await assertNoSignInValues(page, "after the Codex sign-in");
  await settings.close();
  await visible(chatPicker(page));
  await assertNoSignInNotice(page, "after the Codex sign-in");
  log("a Codex account signed in from AI Accounts");
}

/**
 * Runs `action`, which must leave a model of a bot's page unsaved with the
 * alert `reason`, and writes nothing.
 */
async function heldUnsaved(page, bot, stage, reason, action) {
  await noSettingsWrite(page, stage, async () => {
    await action();
    await visible(bot.getByRole("alert").filter({ hasText: reason }).first());
  });
}

/**
 * AI settings after the chat sign-in. AI Accounts lists only the signed-in
 * account (the cancelled one was dropped) under its provider; from its
 * actions it is checked, a rename is cancelled with Escape, and it is
 * renamed inline with Enter. The bot's page answers with every Claude Code
 * account on Auto, as the first sign-in chose, offering exactly the models
 * the fake Claude Code lists and, on Auto, its default model's efforts; a
 * listed model saves on its own with its own efforts and Fast mode,
 * "Custom…" opens the custom model field, which refuses an invalid ID
 * without saving and saves a valid one on Enter, dropping the effort and
 * Fast mode the CLI does not report for it. A Codex account signed in
 * meanwhile leaves the bot as it was, with the custom model surviving
 * reopening. Choosing the Claude Code account keeps the model, choosing
 * the Codex one resets it to Auto and offers the Codex models but its
 * hidden one, and the Claude Code account on Auto stays first. A model
 * added with the same account and Auto is held unsaved until it gets
 * another account or model; the bot ends with `MODEL_ORDER`, also after
 * models are moved up and down, added and removed, and a reload.
 */
async function checkAiSettings(page, tools, aiHome, shots) {
  let settings = await openSettings(page);
  const ai = await settings.show("AI Accounts");
  const signedIn = await visible(
    ai
      .getByRole("region", { name: "Claude Code", exact: true })
      .getByRole("group", { name: "Account Claude 1", exact: true }),
  );
  await visible(signedIn.getByText(/^Signed in/));
  check(
    (await ai.getByRole("group", { name: /^Account / }).count()) === 1,
    "Settings lists more than the signed-in account",
  );
  await act(ai, "Claude 1", "Check");
  await visible(ai.getByText("Claude 1 is signed in.", { exact: true }));

  const newName = ai.getByRole("textbox", { name: "New name", exact: true });
  await act(ai, "Claude 1", "Rename");
  await newName.fill("E2E discarded");
  await newName.press("Escape");
  await gone(newName);
  await visible(row(ai, "Claude 1"));
  check(
    await settings.dialog.isVisible(),
    "Escape in a rename closed Settings",
  );
  await act(ai, "Claude 1", "Rename");
  await newName.fill("E2E Claude");
  await newName.press("Enter");
  await visible(ai.getByText("Renamed to E2E Claude.", { exact: true }));
  await visible(row(ai, "E2E Claude"));
  await gone(row(ai, "Claude 1"));
  await settled(settings.dialog, "AI settings with an account");
  await assertDialogFits(settings.dialog, "AI settings with an account");
  await axe(page, "AI settings with an account");
  log("the signed-in account was checked and renamed inline");

  // The first sign-in chose every Claude Code account on the CLI's own
  // default model; alone, a model can also choose every Codex account.
  // The models and efforts are the ones the fake Claude Code lists.
  let bot = await botPage(settings);
  let first = step(bot, 1);
  await assertSteps(
    bot,
    [{ account: ALL_CLAUDE, model: AUTO }],
    "Bot settings after the first sign-in",
  );
  await assertAccounts(
    first,
    [ALL_CLAUDE, CLAUDE_ACCOUNT, ALL_CODEX],
    ALL_CLAUDE,
    "a lone model",
  );
  await assertOptions(
    first.model,
    [AUTO, ...CLAUDE_MODELS.map((entry) => entry.label), CUSTOM],
    "the model of a Claude Code account",
  );
  await assertEfforts(
    first,
    [AUTO, ...CLAUDE_DEFAULT.efforts.map(effortName)],
    "the effort of Claude Code's Auto model",
    { shots, shot: "settings-bot-ai-effort" },
  );
  await settled(settings.dialog, "Bot settings with Claude Code");
  await assertDialogFits(settings.dialog, "Bot settings with Claude Code");
  await assertCompactSteps(bot, 1, "Bot settings with Claude Code");
  await axe(page, "Bot settings with Claude Code");
  await screenshot(page, shots, "settings-bot-ai-automatic");
  await autosaved(page, bot, "a listed model with Fast mode", () =>
    first.model.selectOption({ label: CLAUDE_FAST.label }),
  );
  await assertSteps(
    bot,
    [{ account: ALL_CLAUDE, model: CLAUDE_FAST.label, fast: false }],
    "Bot settings with a listed model",
  );
  // That model runs in Fast mode, on a level only it offers.
  await assertEfforts(
    first,
    [AUTO, ...CLAUDE_FAST.efforts.map(effortName)],
    "the effort of a listed model",
  );
  await autosaved(page, bot, "Fast mode", () => first.fast.click());
  // Chosen from the keyboard: Enter opens the levels, End reaches the last.
  await autosaved(
    page,
    bot,
    `the ${effortName(CLAUDE_TOP)} effort`,
    async () => {
      await first.effort.focus();
      await page.keyboard.press("Enter");
      const top = (await visible(first.efforts)).getByRole("button", {
        name: effortName(CLAUDE_TOP),
        exact: true,
      });
      await page.keyboard.press("End");
      check(await focused(top), "End does not reach the last effort");
      await page.keyboard.press("Enter");
      await gone(first.efforts);
      await until("focus back on the effort", () => focused(first.effort));
    },
  );
  await assertSteps(
    bot,
    [
      {
        account: ALL_CLAUDE,
        model: CLAUDE_FAST.label,
        effort: effortName(CLAUDE_TOP),
        fast: true,
      },
    ],
    "Bot settings with a listed model in Fast mode",
  );
  // Custom… opens the field with the current model; an invalid ID is
  // refused when the field is left and nothing is written.
  await noSettingsWrite(page, "an invalid custom model", async () => {
    await first.model.selectOption({ label: CUSTOM });
    const field = await visible(first.custom);
    await until("focus on the custom model field", () => focused(field));
    check(
      (await field.inputValue()) === CLAUDE_FAST.id,
      "the custom model field does not start from the saved model",
    );
    await field.fill("e2e model!");
    // Shown at the field, and possibly also for the order as a whole.
    await visible(
      bot
        .getByRole("alert")
        .filter({
          hasText:
            "Up to 96 letters, digits, . : - and _, starting with a letter or digit.",
        })
        .first(),
    );
    await field.blur();
  });
  await autosaved(page, bot, "the custom model", async () => {
    await first.custom.fill("e2e-model");
    await first.custom.press("Enter");
  });
  // The CLI reports no efforts or Fast mode for an ID it does not list.
  const customOnly = {
    account: ALL_CLAUDE,
    model: CUSTOM,
    custom: "e2e-model",
  };
  await assertSteps(bot, [customOnly], "Bot settings with a custom model");
  await assertEfforts(first, [AUTO], "the effort of a custom model");
  await settled(settings.dialog, "Bot settings with a custom model");
  await axe(page, "Bot settings with a custom model");
  await settings.close();

  // A new account answers the bot only once it is chosen there.
  await addCodexAccount(page, tools, aiHome);
  settings = await openSettings(page);
  bot = await botPage(settings);
  first = step(bot, 1);
  await assertSteps(
    bot,
    [customOnly],
    "the saved custom model after reopening Settings",
  );
  // Another account of the same provider keeps the model; another
  // provider starts on its Auto, with its own models.
  await autosaved(page, bot, "choosing the Claude Code account", () =>
    pickIn(first.account, first.accounts, CLAUDE_ACCOUNT),
  );
  await assertSteps(
    bot,
    [{ ...customOnly, account: CLAUDE_ACCOUNT }],
    "the Claude Code account",
  );
  await autosaved(page, bot, "choosing the Codex account", () =>
    pickIn(first.account, first.accounts, CODEX_ACCOUNT),
  );
  await assertSteps(
    bot,
    [{ account: CODEX_ACCOUNT, model: AUTO }],
    "the Codex account",
  );
  await assertOptions(
    first.model,
    [AUTO, ...CODEX_MODELS.map((entry) => entry.label), CUSTOM],
    "the model of a Codex account",
  );
  await autosaved(page, bot, "choosing the Claude Code account again", () =>
    pickIn(first.account, first.accounts, CLAUDE_ACCOUNT),
  );
  await assertSteps(
    bot,
    [{ account: CLAUDE_ACCOUNT, model: AUTO }],
    "the Claude Code account again",
  );
  await autosaved(page, bot, "the High effort for model 1", () =>
    pickIn(first.effort, first.efforts, MODEL_ORDER[0].effort),
  );
  await assertSteps(bot, [MODEL_ORDER[0]], "model 1 on High");
  log(
    "a model kept its ID within its provider and reset to Auto across them, offering each CLI's own models and efforts",
  );

  // A new model starts without an account, effort, or Fast mode, then on
  // Auto; the account and model of model 1 again is held unsaved. The
  // first model stays the only saved one, which cannot be removed.
  const second = step(bot, 2);
  await heldUnsaved(
    page,
    bot,
    "a second model repeating the first",
    "Model 1 already uses this account and model. Choose another model.",
    async () => {
      await addModel(bot).click();
      await until("focus on the second model's account", () =>
        focused(second.account),
      );
      check(
        (await second.accountIs(CHOOSE_ACCOUNT).count()) === 1 &&
          (await second.model.isDisabled()) &&
          (await second.effort.count()) === 0 &&
          (await second.fast.count()) === 0,
        "a second model does not start without an account",
      );
      check(
        (await first.remove.count()) === 0,
        "the only saved model can be removed while another is added",
      );
      // Its choices start open: every account, but no provider's whole set.
      await assertAccounts(
        second,
        [CLAUDE_ACCOUNT, CODEX_ACCOUNT],
        null,
        "a second model",
      );
      await pickIn(second.account, second.accounts, CLAUDE_ACCOUNT);
    },
  );
  await autosaved(page, bot, "the Codex account as the second model", () =>
    pickIn(second.account, second.accounts, CODEX_ACCOUNT, second.model),
  );
  await autosaved(page, bot, "a listed Codex model", () =>
    second.model.selectOption({ label: CODEX_FAST.label }),
  );
  await autosaved(page, bot, "Fast mode on the Codex model", () =>
    second.fast.click(),
  );
  await autosaved(page, bot, "the last effort for model 2", () =>
    pickIn(second.effort, second.efforts, MODEL_ORDER[2].effort),
  );
  await assertSteps(
    bot,
    [MODEL_ORDER[0], MODEL_ORDER[2]],
    "model 2 in Fast mode",
  );
  check(
    (await bot
      .getByRole("alert")
      .filter({ hasText: /already uses this account and model/ })
      .count()) === 0,
    "a saved model still says it repeats another",
  );
  // The same account again, with another model.
  const third = step(bot, 3);
  await heldUnsaved(
    page,
    bot,
    "a third model repeating the first",
    "Model 1 already uses this account and model. Choose another model.",
    async () => {
      await addModel(bot).click();
      await until("focus on the third model's account", () =>
        focused(third.account),
      );
      await pickIn(third.account, third.accounts, CLAUDE_ACCOUNT);
    },
  );
  await third.model.selectOption({ label: CUSTOM });
  await until("focus on the third custom model field", () =>
    focused(third.custom),
  );
  await autosaved(
    page,
    bot,
    "the same account with a custom model",
    async () => {
      await third.custom.fill("e2e-model");
      await third.custom.press("Enter");
    },
  );
  await assertSteps(
    bot,
    [MODEL_ORDER[0], MODEL_ORDER[2], MODEL_ORDER[1]],
    "three models",
  );

  // Moving a model up or down saves the new order.
  await autosaved(page, bot, "moving model 3 up", () => third.up.click());
  await assertSteps(bot, MODEL_ORDER, "model 3 moved up");
  await autosaved(page, bot, "moving model 1 down", () => first.down.click());
  await assertSteps(
    bot,
    [MODEL_ORDER[1], MODEL_ORDER[0], MODEL_ORDER[2]],
    "model 1 moved down",
  );
  await autosaved(page, bot, "moving model 2 up", () => second.up.click());
  await assertSteps(bot, MODEL_ORDER, "model 2 moved up");
  // A saved model is added and removed again.
  const fourth = step(bot, 4);
  await autosaved(page, bot, "a fourth model", async () => {
    await addModel(bot).click();
    await until("focus on the fourth model's account", () =>
      focused(fourth.account),
    );
    await pickIn(fourth.account, fourth.accounts, CODEX_ACCOUNT, fourth.model);
  });
  await assertSteps(
    bot,
    [...MODEL_ORDER, { account: CODEX_ACCOUNT, model: AUTO }],
    "four models",
  );
  await autosaved(page, bot, "removing model 4", () => fourth.remove.click());
  await assertSteps(bot, MODEL_ORDER, "model 4 removed");
  await settings.close();

  // A reload loads the order, efforts, and Fast mode from the engine.
  await page.reload();
  await ready(page);
  settings = await openSettings(page);
  bot = await botPage(settings);
  await assertSteps(bot, MODEL_ORDER, "the model order after a reload");
  await settled(settings.dialog, "Bot settings with three models");
  await assertNoHorizontalOverflow(page, "Bot settings with three models");
  await assertDialogFits(settings.dialog, "Bot settings with three models");
  await assertCompactSteps(
    bot,
    MODEL_ORDER.length,
    "Bot settings with three models",
  );
  await axe(page, "Bot settings with three models");
  await screenshot(page, shots, "settings-model-order");
  await settings.close();
  log(
    "the bot's model order (listed models, custom IDs, one account twice, two providers, efforts, Fast mode) saved on its own and survived a reload",
  );
}

/**
 * Runs `action` on the page Helper model `helper` and waits until its
 * change was saved on its own.
 */
async function helperSaved(page, helper, stage, action) {
  const answer = page
    .waitForResponse(
      (response) =>
        response.request().method() === "POST" &&
        new URL(response.url()).pathname === "/api/ai/helper",
      { timeout: STEP_TIMEOUT_MS },
    )
    .catch((error) => error);
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no helper write`, { cause: response });
  }
  check(
    response.ok(),
    `${stage}: the engine refused it with ${String(response.status())}`,
  );
  await visible(
    helper
      .getByRole("status")
      .filter({ hasText: /^Saved\.$/ })
      .first(),
  );
}

/**
 * The helper model on a wide screen with both accounts signed in: Settings
 * offers each account's own models once it is chosen; a model chosen there
 * names the next new chat but does not answer it, which the bot's own model
 * does; it is still shown when Settings is opened again and is put back on
 * Automatic, which names a chat with the CLI's own default model. Leaves
 * the second of those chats open.
 */
async function checkHelperModel(page, tag, shots) {
  let settings = await openSettings(page);
  let helper = await settings.show("Helper model");
  let { account, model } = helperFields(helper);
  await helperSaved(page, helper, "the helper on Codex", () =>
    account.selectOption({ label: CODEX_ACCOUNT }),
  );
  await assertOptions(
    model,
    ["Default model", ...CODEX_MODELS.map((entry) => entry.label)],
    "the helper's Codex models",
  );
  await helperSaved(page, helper, "the helper on Claude Code", () =>
    account.selectOption({ label: CLAUDE_ACCOUNT }),
  );
  await assertOptions(
    model,
    ["Default model", ...CLAUDE_MODELS.map((entry) => entry.label)],
    "the helper's Claude Code models",
  );
  check(
    (await selectedLabel(model)) === "Default model",
    "the helper kept a model of another account",
  );
  await helperSaved(page, helper, "a helper model", () =>
    model.selectOption({ label: CLAUDE_PLAIN.label }),
  );
  await settled(settings.dialog, "Helper model with an account");
  await assertDialogFits(settings.dialog, "Helper model with an account");
  await axe(page, "Helper model with an account");
  await screenshot(page, shots, "settings-helper");
  await settings.close();

  /** Opens a new chat with `text`, answered by the bot, named by `named`. */
  const opens = async (text, named) => {
    await chatList(page)
      .getByRole("button", { name: "New chat", exact: true })
      .click();
    await visible(newChatDraft(page));
    await send(page, text);
    await visible(
      conversation(page).getByText(fakeReply(text, { effort: "high" }), {
        exact: true,
      }),
    );
    await visible(chatRows(page, named));
  };
  const onModel = `e2e helper ${tag}`;
  await opens(onModel, fakeTitle(onModel, CLAUDE_PLAIN.id));

  settings = await openSettings(page);
  helper = await settings.show("Helper model");
  ({ account, model } = helperFields(helper));
  await until(
    "the saved helper after reopening Settings",
    async () =>
      (await selectedLabel(account)) === CLAUDE_ACCOUNT &&
      (await model.count()) === 1 &&
      (await selectedLabel(model)) === CLAUDE_PLAIN.label,
  );
  await helperSaved(page, helper, "the helper on Automatic", () =>
    account.selectOption({ label: HELPER_AUTOMATIC }),
  );
  await gone(model);
  await settings.close();
  const automatic = `e2e automatic ${tag}`;
  await opens(automatic, fakeTitle(automatic));
  log("the helper model names new chats and leaves their replies alone");
}

/**
 * The account `label` is kept once from its inline confirmation, then
 * removed together with its profile directory, leaving `profiles`
 * directories. Bot settings then lists the bots of `approvals`, in order,
 * each with its Approval mode on its page, switched to straight from the
 * page of the one before on a wide screen; the first one's page lists only
 * `steps`, the models of the other accounts, or the bot's only model on
 * Auto without an account.
 */
async function removeAccount(
  page,
  aiHome,
  label,
  { profiles, steps, approvals },
) {
  const settings = await openSettings(page);
  const ai = await settings.show("AI Accounts");
  const account = row(ai, label);
  const confirm = account.getByRole("button", {
    name: "Remove account",
    exact: true,
  });
  await act(ai, label, "Remove");
  await account.getByRole("button", { name: "Keep", exact: true }).click();
  await gone(confirm);
  await visible(account);
  await act(ai, label, "Remove");
  await confirm.click();
  await gone(account);
  await visible(ai.getByText(`${label} was removed.`, { exact: true }));
  check(
    (await profileDirs(aiHome)).length === profiles,
    "a removed AI account left a profile directory",
  );
  const stage = `Bot settings after removing ${label}`;
  const bots = Object.keys(approvals);
  await settings.assertBots(bots, stage);
  for (const [index, name] of bots.entries()) {
    const bot = await botPage(settings, name);
    await assertApprovals(bot, approvals[name], `${stage}: ${name}`);
    if (index === 0) {
      await assertSteps(bot, steps, stage);
      await settled(settings.dialog, stage);
      await axe(page, stage);
    }
  }
  await settings.close();
  log(`${label} was removed with its profile directory and its models`);
}

/**
 * The default bot, which has no stored approval policy and so follows the
 * engine's Auto fallback, set to Manual in Bot settings: its Approvals
 * show Auto, opening "Customize approvals" writes nothing, one kind on
 * Manual makes the mode Custom, and Approval mode Manual then sets every
 * kind at once, each change saved on its own and still shown when
 * Settings is opened again.
 */
async function setManualApprovals(page) {
  let settings = await openSettings(page);
  let bot = await botPage(settings);
  const auto = APPROVAL_KINDS.map(() => "Auto");
  const manual = APPROVAL_KINDS.map(() => "Manual");
  await noSettingsWrite(page, "opening the approvals", () =>
    assertApprovals(bot, "Auto", "approvals on the Auto fallback", auto),
  );
  const approvals = approvalsOf(bot);
  await approvalsSaved(page, bot, "Channel messages on Manual", () =>
    approvals.kind("Channel messages").selectOption({ label: "Manual" }),
  );
  await assertApprovals(
    bot,
    "Custom",
    "one approval on Manual",
    APPROVAL_KINDS.map((kind) =>
      kind === "Channel messages" ? "Manual" : "Auto",
    ),
  );
  await approvalsSaved(page, bot, "Approval mode Manual", () =>
    approvals.mode.selectOption({ label: "Manual" }),
  );
  await assertApprovals(bot, "Manual", "every approval on Manual", manual);
  await settled(settings.dialog, "approvals on Manual");
  await assertDialogFits(settings.dialog, "approvals on Manual");
  await axe(page, "approvals on Manual");
  await settings.close();

  settings = await openSettings(page);
  bot = await botPage(settings);
  await assertApprovals(bot, "Manual", "approvals reopened", manual);
  await settings.close();
  log(`${DEFAULT_BOT}'s approvals were set to Manual in Bot settings`);
}

async function send(page, text) {
  await page.getByRole("textbox", { name: "Message" }).fill(text);
  await page.getByRole("button", { name: "Send message" }).click();
}

/**
 * How far the ancestors of the chat log, up to the document, are scrolled
 * and could scroll vertically; either moves the whole app off the screen.
 */
function shellScroll(chat) {
  return chat.evaluate((log) => {
    let scrolled = Math.abs(globalThis.scrollY);
    let room = 0;
    for (let at = log.parentElement; at !== null; at = at.parentElement) {
      scrolled = Math.max(scrolled, Math.abs(at.scrollTop));
      room = Math.max(room, at.scrollHeight - at.clientHeight);
    }
    return { scrolled, room };
  });
}

/** The app stays put: only the chat scrolls, and its frame is in view. */
async function assertShellInPlace(page, chat, bot, stage) {
  const { scrolled, room } = await shellScroll(chat);
  check(
    scrolled === 0,
    `${stage}: the app is scrolled by ${String(scrolled)}px`,
  );
  check(room <= 1, `${stage}: the app can scroll by ${String(room)}px`);
  await inView(page, stage, {
    "the chat list's heading": chatList(page).getByRole("heading", {
      name: "Chats",
      exact: true,
    }),
    "the chat header": page.getByRole("heading", {
      level: 2,
      name: bot,
      exact: true,
    }),
    "the message field": page.getByRole("textbox", { name: "Message" }),
    "the app controls": appControls(page),
  });
}

/**
 * A multi-line `/run` output taller than the chat, then a message and its
 * reply (each opening a group named for screen readers only): the mouse
 * wheel scrolls the chat to its start and back to its end, and wheeling
 * past either end scrolls neither the app nor the page.
 */
async function checkChatScroll(page, chat, tag) {
  const bot = (await chat.getAttribute("aria-label"))?.replace(
    /^Conversation with /,
    "",
  );
  check(bot !== undefined && bot !== "", "the conversation names no bot");
  const lines = `scroll-${tag}`;
  await send(page, `/run seq -f ${lines}-%g 1 120`);
  const output = await visible(chat.getByText(`${lines}-120`));
  check(
    (await output.textContent())?.includes("[exit status 0]") === true,
    "the long /run output has no exit status",
  );
  const after = `e2e after the output ${tag}`;
  await send(page, after);
  // The bot's first model answers on its saved effort.
  for (const text of [after, fakeReply(after, { effort: "high" })]) {
    await countIs(
      "the message after the output and its reply",
      chat.getByText(text, { exact: true }),
      1,
    );
  }

  const position = () =>
    chat.evaluate((log) => ({
      top: log.scrollTop,
      below: log.scrollHeight - log.clientHeight - log.scrollTop,
      room: log.scrollHeight - log.clientHeight,
      height: log.clientHeight,
    }));
  const end = await until("the chat to follow the latest reply", async () => {
    const now = await position();
    return now.below <= 1 && now;
  });
  check(end.room > end.height, "the long output does not overflow the chat");
  await assertShellInPlace(page, chat, bot, "the chat at its end");

  const box = await chat.boundingBox();
  check(box !== null, "the chat has no box");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  // Wheeling goes on past the start until the chat has arrived there.
  await until("the chat to scroll to its start", async () => {
    await page.mouse.wheel(0, -2_000);
    return (await position()).top <= 0;
  });
  await assertShellInPlace(page, chat, bot, "the chat at its start");
  await until("the chat to scroll back to its end", async () => {
    await page.mouse.wheel(0, 2_000);
    return (await position()).below <= 1;
  });
  for (let turn = 0; turn < 5; turn += 1) {
    await page.mouse.wheel(0, 2_000);
  }
  // Lets a smooth scroll that the extra wheeling started come to rest.
  await sleep(500);
  check((await position()).below <= 1, "wheeling past its end moved the chat");
  await assertShellInPlace(page, chat, bot, "wheeled past the chat's end");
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
 * Opens Add node on `nodes`, the Nodes page of the open Settings of the
 * paired `page`, checks the install and pair commands for every OS and both
 * ways to read the link, and the Mac bundle's own commands, and copies the
 * one-time node link with the dialog's own button. Returns the open dialog
 * and the link; the link is never shown in the page, logged, or saved in a
 * screenshot.
 */
async function addNodeLink(page, nodes, context, origin, shots) {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], {
    origin,
  });
  const issued = page.waitForResponse(
    (response) =>
      response.request().method() === "POST" &&
      new URL(response.url()).pathname === "/api/nodes/pair",
  );
  await nodes.getByRole("button", { name: "Add node", exact: true }).click();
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
  await choose(system, "macOS");
  const ai = dialog.getByRole("group", {
    name: "AI screen control",
    exact: true,
  });
  await choose(ai, "Let AI see and control this Mac");
  for (const [way, expected] of [
    ["Clipboard", "pbpaste | ./croffle-node pair"],
    ["Terminal prompt", "./croffle-node pair"],
  ]) {
    await choose(method, way);
    check(
      (await commandText(dialog, "Pair (first time only)")) === expected,
      `Add node (Mac bundle, ${way}): the command does not pair the bundled node`,
    );
  }
  check(
    (
      await commandText(dialog, "Start the node with AI screen control")
    ).endsWith(" ./croffle-node run --computer-use"),
    "Add node (Mac bundle): the start command does not run the bundled node",
  );
  await countIs(
    "no install command for the Mac bundle",
    dialog.getByRole("group", { name: "Install and pair", exact: true }),
    0,
  );
  await choose(ai, "Off");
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

/** What the chat explorer journey (web/e2e/explorer.mjs) borrows. */
function explorerKit(shots, tag) {
  return {
    tag,
    shots,
    log,
    axe,
    screenshot,
    settled,
    assertNoHorizontalOverflow,
  };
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
    // No CROFFLE_AI: the bot starts without a provider. No
    // CROFFLE_APPROVAL_MODE: bots without a stored policy follow its Auto
    // fallback until the demo sets the default bot to Manual in Bot
    // settings.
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
  await ready(page, { draft: true });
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
  await checkFirstRun(page, shots);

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
  if (process.env.CROFFLE_E2E_ONLY === "explorer") {
    await installFakeClis(tools);
    await signInClaude(page);
    await checkChatExplorer(page, explorerKit(shots, tag));
    assertNoProblems("after the chat explorer");
    return;
  }
  await checkSettings(page, "settings", {
    appearance: true,
    search: true,
    steps: UNBOUND,
    approval: "Auto",
  });
  log(
    "usage reports opted out; Settings shows no OLLO login and the bot without an account",
  );
  await checkUnbound(page, shots);
  await checkMissingTool(page, aiHome, shots);

  // Node: the app issues a one-time link in Add node on Settings → Nodes,
  // an unpaired browser refuses it as a device link without spending it,
  // and `croffle-node pair` redeems it on stdin with only HOME set, onto
  // the default state path. The badge beside Settings then opens Nodes,
  // where the node is granted.
  await countIs("pending nodes before one paired", pendingBadge(page), 0);
  const nodeSettings = await openSettings(page);
  const { dialog: addNode, link: nodeLink } = await addNodeLink(
    page,
    await nodeSettings.show("Nodes"),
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
    addNode.getByText(/node is paired and waits for approval/i),
    NODE_TIMEOUT_MS,
  );
  await addNode.getByRole("button", { name: "Done", exact: true }).click();
  await gone(addNode);
  await nodeSettings.close();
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

  const pendingNodes = await openPendingNodes(page, "the paired app");
  await settled(pendingNodes.dialog, "Settings from the badge");
  await axe(page, "Settings > Nodes with a pending node");
  await screenshot(page, shots, "nodes-pending");
  await approveNode(page, pendingNodes.nodes);
  await pendingNodes.close();

  // The bot has no provider yet: the first message, sent from the draft of
  // a new chat, creates that chat; the message is kept and its reply fails
  // as signed out, with no answer, and no account or model can be picked.
  // Without an AI to name it, the chat goes by its message.
  const chat = conversation(page);
  const unanswered = `e2e unanswered ${tag}`;
  check(
    (await chatPicker(page).count()) === 0,
    "a bot without a provider offers an account and model for the chat",
  );
  await send(page, unanswered);
  await visible(chat);
  await gone(newChatDraft(page));
  await visible(
    chat
      .getByText(
        "No AI account could answer. Choose an account or sign in under Connect AI.",
      )
      .first(),
  );
  await sleep(1_000);
  await countIs(
    "the unanswered message alone",
    chat.getByText(unanswered, { exact: true }),
    1,
  );
  await countIs("the one chat", chatRows(page), 1);
  await visible(chatRows(page, unanswered));
  check(
    (await chatPicker(page).count()) === 0,
    "a chat without a provider offers an account and model",
  );
  await screenshot(page, shots, "not-connected");
  log("the first message made a chat and failed as signed out");

  // Only a connected node with the Screen scope offers its preview. The
  // chat's popup has nothing to manage nodes with, stays while the chat is
  // used, and closes with Escape on its button.
  const idle = await openScreen(page, "the approved node");
  await visible(previewButton(idle), NODE_TIMEOUT_MS);
  check(
    await previewButton(idle).isEnabled(),
    "Preview of the online node is disabled",
  );
  check(
    (await idle
      .getByRole("button", { name: /add node|approve|scopes|withdraw|revoke/i })
      .count()) === 0,
    "Screen in the chat manages nodes",
  );
  await messageField(page).click();
  check(await idle.isVisible(), "a press on the chat closed Screen");
  await screenButton(page).focus();
  await page.keyboard.press("Escape");
  await gone(idle);
  await until("focus back on Screen after Escape", () =>
    focused(screenButton(page)),
  );
  log(`node ${String(nodeId)} approved in Settings and online`);

  // An ordinary command runs on the node without approval, and without an
  // AI.
  const marker = `croffle-e2e-${tag}`;
  await send(page, `/run printf croffle-%s e2e-${tag}`);
  const output = await visible(chat.getByText(marker));
  check(
    (await output.textContent())?.includes("[exit status 0]") === true,
    "/run output has no exit status",
  );
  log("/run returned the node's output without an AI");

  // Without a stored policy the bot follows the engine's Auto fallback: a
  // risky command runs at once, without asking.
  const autoRemoved = path.join(nodeRoot, "e2e-auto.txt");
  await fs.writeFile(autoRemoved, "removed without approval\n");
  await send(page, "/run rm -f e2e-auto.txt");
  await until("the removal on the Auto fallback on the node", () =>
    fs.access(autoRemoved).then(
      () => false,
      () => true,
    ),
  );
  check(
    (await chat
      .getByRole("article", { name: "Approval needed", exact: true })
      .count()) === 0,
    "a risky command on the Auto fallback asked for approval",
  );
  log("a risky command ran without approval on the Auto fallback");

  await installFakeClis(tools);
  await connectAi(page, context, origin, aiHome, shots);
  await checkAiSettings(page, tools, aiHome, shots);

  // Chat with the fake Claude Code: one user event and one reply, no
  // duplicate. The bot's first model runs on its saved High effort.
  const echo = `e2e echo ${tag}`;
  await send(page, echo);
  const echoReply = chat.getByText(fakeReply(echo, { effort: "high" }), {
    exact: true,
  });
  await countIs("the Claude Code reply on High effort", echoReply, 1);
  await sleep(1_000);
  check(
    (await echoReply.count()) === 1 &&
      (await chat.getByText(echo, { exact: true }).count()) === 1,
    "the Claude Code reply was duplicated",
  );
  log("Claude Code replied with the saved effort");

  // An account and model, effort, or Fast mode picked for this chat apply
  // to its next messages only, until Default; none writes Settings. The
  // chat offers its signed-in accounts and the models and efforts each CLI
  // lists, and never answers with the Codex account it only previews.
  await checkChatMenus(page, "the chat", { audit: true, shots });
  const chatEffort = (level) =>
    page.getByRole("button", {
      name: `Effort for this chat ${level} effort`,
      exact: true,
    });
  const chatEfforts = page.getByRole("group", {
    name: "Effort for this chat",
    exact: true,
  });
  const chatFast = page.getByRole("button", {
    name: "Fast mode for this chat",
    exact: true,
  });
  const reply = async (text, passed) => {
    await send(page, text);
    await visible(chat.getByText(fakeReply(text, passed), { exact: true }));
  };
  /** The chat's button while it shows E2E Claude on `model`. */
  const shows = (model) => chatPicker(page, `E2E Claude · ${model}`);
  const picked = `e2e picked ${tag}`;
  await noSettingsWrite(page, "picking a model for the chat", async () => {
    const trigger = await visible(shows(AUTO));
    const savedEffort = await visible(chatEffort(MODEL_ORDER[0].effort));
    check(
      (await chatFast.count()) === 0,
      "the chat offers Fast mode on the bot's Auto model",
    );
    // The message field keeps its place and height while the choices open
    // over the chat and close on a pick.
    const rest = await boxOf(messageField(page), "the message field");
    // Only the effort: the bot's own model on another level of the CLI's
    // default model.
    await savedEffort.click();
    await assertChoices(
      () => choiceNames(chatEfforts),
      ["Default", AUTO, ...CLAUDE_DEFAULT.efforts.map(effortName)],
      "the chat's effort on the bot's Auto model",
    );
    await assertFieldStays(page, rest, "the chat's effort choices open");
    // The open choices float 4px above their own button, over its middle.
    await assertFloats(page, chatEfforts, savedEffort, {
      stage: "the chat's effort choices",
    });
    await pickIn(savedEffort, chatEfforts, "Low", chatEffort("Low"));
    await assertFieldStays(page, rest, "Low effort picked for the chat");
    check(
      (await shows(AUTO).count()) === 1 && !(await chatOnly(page)),
      "an effort alone gave the chat its own account or model",
    );
    await reply(`e2e low ${tag}`, { effort: "low" });
    await pickIn(chatEffort("Low"), chatEfforts, "Default", savedEffort);

    // The bot's own account lists its models with the saved Auto checked;
    // a listed model keeps the saved effort it lists, with Fast mode off.
    await trigger.click();
    await (
      await visible(chatAccounts(page))
    )
      .getByRole("button", { name: CHAT_CLAUDE, exact: true })
      .click();
    const claudeModels = await visible(chatModels(page, "E2E Claude"));
    await assertButtons(
      claudeModels,
      ["Back to accounts", AUTO, ...CLAUDE_MODELS.map((entry) => entry.label)],
      "the chat's models of E2E Claude",
    );
    const claudeModel = (name) =>
      claudeModels.getByRole("button", { name, exact: true });
    await until("focus on the saved Auto", () => focused(claudeModel(AUTO)));
    check(
      (await pressed(claudeModel(AUTO))) &&
        (await claudeModels.locator('[aria-pressed="true"]').count()) === 1,
      "the chat's models do not check the saved Auto alone",
    );
    await assertFloats(page, claudeModels, trigger, {
      left: true,
      stage: "the chat's models of E2E Claude",
    });
    await claudeModel(CLAUDE_FAST.label).click();
    await gone(claudeModels);
    const fastModel = shows(CLAUDE_FAST.label);
    await until("focus back on the chat's account and model", () =>
      focused(fastModel),
    );
    check(
      await chatOnly(page),
      "the chat's own model does not say it is for this chat only",
    );
    await assertFieldStays(page, rest, "a model picked for the chat");
    await reply(picked, { model: CLAUDE_FAST.id, effort: "high" });
    check(
      (await fastModel.count()) === 1 &&
        (await chatEffort(effortName("high")).count()) === 1 &&
        !(await pressed(await visible(chatFast))),
      "the chat's model did not stay after sending, left the saved effort, or Fast mode is on",
    );
    // Picked, the account and the model are checked as the chat's own.
    await fastModel.click();
    const accounts = await visible(chatAccounts(page));
    check(
      (await pressed(
        accounts.getByRole("button", { name: CHAT_CLAUDE, exact: true }),
      )) &&
        !(await pressed(
          accounts.getByRole("button", { name: "Default", exact: true }),
        )),
      "the chat's accounts do not check its own account",
    );
    await accounts
      .getByRole("button", { name: CHAT_CLAUDE, exact: true })
      .click();
    await visible(claudeModels);
    check(
      await pressed(claudeModel(CLAUDE_FAST.label)),
      "the chat's models do not check its own model",
    );
    await page.keyboard.press("Escape");
    await gone(claudeModels);
    await until("focus back on the chat's own model", () => focused(fastModel));
    await chatFast.click();
    await until("Fast mode for this chat", () => pressed(chatFast));
    await reply(`e2e fast ${tag}`, {
      model: CLAUDE_FAST.id,
      effort: "high",
      fast: true,
    });
    await axe(page, "the chat with its own model");
    await screenshot(page, shots, "chat-model-picked");
    // A model without efforts or Fast mode runs on Auto at normal speed.
    await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", CLAUDE_PLAIN.label);
    await visible(shows(CLAUDE_PLAIN.label));
    await gone(chatFast);
    await reply(`e2e plain ${tag}`, { model: CLAUDE_PLAIN.id });
    // A model picked again starts with Fast mode off.
    await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", CLAUDE_FAST.label);
    check(
      (await fastModel.count()) === 1 &&
        !(await pressed(await visible(chatFast))),
      "Fast mode picked for the chat came back with its model",
    );
    // Auto picked for the chat pins the account, on its saved effort.
    await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", AUTO);
    await visible(shows(AUTO));
    check(
      (await chatOnly(page)) && (await chatFast.count()) === 0,
      "Auto picked for the chat is not its own, or offers Fast mode",
    );
    await reply(`e2e auto ${tag}`, { effort: "high" });
    // Default drops the whole pick, its effort with it.
    await pickIn(
      chatEffort(effortName("high")),
      chatEfforts,
      "Low",
      chatEffort("Low"),
    );
    await shows(AUTO).click();
    await (
      await visible(chatAccounts(page))
    )
      .getByRole("button", { name: "Default", exact: true })
      .click();
    await gone(chatAccounts(page));
    await until("focus back on the chat's account and model", () =>
      focused(shows(AUTO)),
    );
    await until(
      "the chat following the bot",
      async () => !(await chatOnly(page)),
    );
    await visible(chatEffort(MODEL_ORDER[0].effort));
    check(
      (await chatFast.count()) === 0,
      "the chat offers Fast mode on the bot's Auto model again",
    );
    await assertFieldStays(page, rest, "the chat back on Default");
    await reply(`e2e default ${tag}`, { effort: "high" });
  });
  log(
    "an account and model, effort, and Fast mode picked for the chat from the CLI's own list applied to it until Default was chosen",
  );

  // Manual in Bot settings applies to the bot's next action: a risky action
  // is denied first, then approved; only the approved one reaches the node.
  await setManualApprovals(page);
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
  // malformed, are plain chat that Claude Code answers, with no channel
  // action, approval, or error.
  for (const text of [
    `/say slack e2e ${tag}`,
    `/react slack 1 thumbsup ${tag}`,
    `/say ${tag}`,
  ]) {
    await send(page, text);
    for (const shown of [text, fakeReply(text, { effort: "high" })]) {
      await countIs(
        "the message and its Claude Code reply",
        chat.getByText(shown, { exact: true }),
        1,
      );
    }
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

  await checkChatScroll(page, chat, tag);
  log("long output scrolls inside the chat; the app stays in place");

  // Neither typed commands nor an AI without Computer Use show a screen.
  await assertScreenClosed(page, rfb, "before Preview");
  await checkScreen(page, rfb, shots);
  await assertKeyStored(page, "after the screen viewer");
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
  await ready(secondPage);
  check(
    (await secondPage.evaluate(() => globalThis.location.hash)) === "",
    "the #pair= fragment was not removed",
  );
  await assertNoKeyInDom(secondPage, "device 2");
  for (const text of [echo, fakeReply(echo, { effort: "high" })]) {
    await countIs(
      "the shared conversation on device 2",
      conversation(secondPage).getByText(text, { exact: true }),
      1,
    );
  }
  // Settings shows the loaded engine-wide answer; no question is left.
  await checkSettings(secondPage, "settings (device 2)", { node: true });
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

  // One device views a screen at a time; device 2 is left viewing it, so
  // that revoking it also ends its screen.
  await checkBusyScreen(page, secondPage, rfb);
  log("a second device waited for the screen and then viewed it");

  // The rail foot has no Devices shortcut; Settings holds the list.
  check(
    (await appControls(page)
      .getByRole("button", { name: "Devices", exact: true })
      .count()) === 0,
    "the app controls still have a Devices shortcut",
  );
  const deviceSettings = await openSettings(page);
  const devicesPage = await deviceSettings.show("Devices");
  const deviceList = devicesPage.getByRole("list", {
    name: "Paired devices",
    exact: true,
  });
  // Only two browsers are paired; the node shows no browser.
  const secondEntry = deviceList
    .getByRole("listitem")
    .filter({ hasText: "Chrome on ", hasNotText: "This device" });
  const secondHeader = secondEntry.locator("button[aria-expanded]");
  await secondHeader.click();
  check(
    (await secondHeader.getAttribute("aria-expanded")) === "true",
    "device 2 did not open in Settings > Devices",
  );
  await secondEntry.getByRole("button", { name: /^Revoke/ }).click();
  // The confirmation names the device with its whole address.
  const confirmRevoke = page.getByRole("dialog", { name: /^Revoke .+\?$/ });
  await visible(
    confirmRevoke.getByText(new URL(origin).hostname, { exact: true }),
  );
  await confirmRevoke
    .getByRole("button", { name: "Revoke", exact: true })
    .click();
  await visible(pairingField(secondPage));
  await assertScreenClosed(secondPage, rfb, "device 2 after its revocation");
  // A revoked device is deleted: the engine lists only active ones.
  const remaining = await devices(engineEnv);
  check(
    remaining.every((entry) => entry.state === "active") &&
      !remaining.some((entry) => entry.id === secondId),
    "device 2 is still listed after revoking it",
  );
  // Its row leaves the app's list too, and no revoked history is shown.
  await gone(secondEntry);
  check(
    (await devicesPage.getByText(/\brevoked\b/i).count()) === 0,
    "Settings > Devices shows revoked devices",
  );
  // Focus stays in the list the revoked row left.
  await until("focus in the device list after revoking", () =>
    focused(deviceList),
  );
  await deviceSettings.close();
  await second.close();
  log("device 2 was revoked from the app and lost access");

  // Browser restart: the same profile is online again without pairing. A
  // model picked for the chat is left in place, as only this page keeps it;
  // the dark theme chosen before it is kept on this browser.
  await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", CLAUDE_PLAIN.label);
  await page
    .getByRole("button", { name: "Switch to dark theme", exact: true })
    .click();
  await assertTheme(page, "dark", "before restart");
  await until("the chat's own model before restart", () => chatOnly(page));
  assertNoProblems("before restart");
  await context.close();
  context = await launchPersistent(profile, origin);
  page = context.pages()[0] ?? (await context.newPage());
  await page.goto(origin);
  await ready(page);
  check((await pairingField(page).count()) === 0, "restart asked to pair");
  await assertTheme(page, "dark", "after restart");
  await assertKeyStored(page, "after restart");
  await page
    .getByRole("button", { name: "Switch to light theme", exact: true })
    .click();
  await assertTheme(page, "light", "after restart");
  for (const text of [echo, fakeReply(echo, { effort: "high" })]) {
    await countIs(
      "the replayed conversation",
      conversation(page).getByText(text, { exact: true }),
      1,
    );
  }
  await visible(
    conversation(page).getByText(
      fakeReply(picked, { model: CLAUDE_FAST.id, effort: "high" }),
      { exact: true },
    ),
  );
  await countIs(
    "the replayed unanswered message",
    conversation(page).getByText(`e2e unanswered ${tag}`, { exact: true }),
    1,
  );
  // The chat's own model lived in the page's memory only.
  await visible(chatPicker(page, `E2E Claude · ${AUTO}`));
  check(
    !(await chatOnly(page)),
    "the chat's own model survived a browser restart",
  );
  log("device key and theme survived a browser restart; the chat replayed");

  // The bot list is resized and put back on its default, so the checks and
  // screenshots after this see the default layout.
  await checkPaneResize(page, {
    stage: "the paired app",
    ready: () => ready(page),
    log,
  });
  await assertKeyStored(page, "after resizing the bot list");
  assertNoProblems("after resizing the bot list");

  // A narrow window shows the open chat; the list is behind it.
  await page.setViewportSize(NARROW);
  await backToChats(page);
  await listReady(page, "the paired app (narrow)");
  await assertNoHorizontalOverflow(page, "the paired app (narrow)");
  await axe(page, "the paired app (narrow)");
  await screenshot(page, shots, "narrow");
  await checkScreenNav(page, "the paired app (narrow)", {
    rfb,
    audit: true,
    shots,
    shot: "screen-narrow",
  });
  await fromChatList(page, () =>
    checkChatMenus(page, "the chat (narrow)", { audit: true }),
  );
  await checkPendingNarrow(page, shots);
  await checkSettings(page, "settings (narrow)", {
    node: true,
    shots,
    shot: "settings-model-order-narrow",
  });
  // The smallest supported phone width: Settings stays reachable and fits.
  await page.setViewportSize(SMALLEST);
  await listReady(page, "the paired app (320px)");
  await assertNoHorizontalOverflow(page, "the paired app (320px)");
  await checkScreenNav(page, "the paired app (320px)", { rfb });
  await fromChatList(page, () => checkChatMenus(page, "the chat (320px)"));
  await checkSettings(page, "settings (320px)", {
    node: true,
    shots,
    shot: "settings-model-order-320",
  });
  await page.setViewportSize(DESKTOP);
  await checkHelperModel(page, tag, shots);
  // The chat explorer while Claude Code answers; it adds the bot Scout and
  // ends on a chat of croffle.
  await checkChatExplorer(page, explorerKit(shots, tag));
  assertNoProblems("after the chat explorer");
  // Removing an account takes only its own models out of the order.
  // Only the default bot was set to Manual; Scout, added by the chat
  // explorer, stays on the Auto fallback.
  const approvals = { [DEFAULT_BOT]: "Manual", Scout: "Auto" };
  await removeAccount(page, aiHome, "E2E Codex", {
    profiles: 1,
    steps: MODEL_ORDER.filter((entry) => entry.account !== CODEX_ACCOUNT),
    approvals,
  });
  await removeAccount(page, aiHome, "E2E Claude", {
    profiles: 0,
    steps: UNBOUND,
    approvals,
  });
  // Without accounts, chat offers both sign-ins, with no account or model
  // to pick and nothing about the AI in its header.
  const botName = (
    await conversation(page).getAttribute("aria-label")
  )?.replace(/^Conversation with /, "");
  const reconnect = await visible(
    page.getByRole("region", { name: "Connect AI", exact: true }),
  );
  for (const provider of ["Claude", "ChatGPT (Codex)"]) {
    await visible(
      reconnect.getByRole("button", {
        name: `Sign in with ${provider}`,
        exact: true,
      }),
    );
  }
  await gone(chatPicker(page));
  await assertNoHeaderAi(page, botName ?? "", "without accounts");
  log("without accounts the chat offers both sign-ins and no account to pick");
  await revokeNode(page, engineEnv, nodeId, node, rfb);

  // Disconnect forgets the key on this browser but keeps its theme, also
  // through a reload.
  await appControls(page)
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
  assertOnlyPreferences(cleared, "after disconnect", "light", null);
  await page.reload();
  await visible(pairingField(page));
  await assertTheme(page, "light", "after disconnect and reload");
  log("disconnect removed the stored key and kept the theme");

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
