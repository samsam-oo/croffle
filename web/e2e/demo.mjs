/**
 * End-to-end demo of the M4 app against the real release binaries.
 *
 *   CROFFLE_E2E_PART=<part> DATABASE_URL=postgres://... node web/e2e/demo.mjs
 *   node web/e2e/demo.mjs --parts
 *
 * The demo runs in independent parts (`PARTS`; `--parts` lists them): each
 * run has one, with an engine, a database, ports, and a directory of its
 * own, so the parts can run at the same time, as `pnpm quality` runs them.
 * `setup` is the first run up to a working node, `ai` the AI accounts and
 * the bot's settings up to the browser restart and the bot list's width,
 * `desk` approvals, the screen viewer and a second device, `phone` the
 * narrow screens, and `chats` the helper model, the chat explorer, and the
 * way back to a disconnected browser. All but `setup` start from an account
 * made over the engine's RPC (web/e2e/seed.mjs). What follows describes all
 * parts together.
 *
 * Needs: `cargo build --workspace --release` (target/release/croffle-engine
 * and croffle), `pnpm --dir web run build` (web/dist), an empty
 * PostgreSQL database in DATABASE_URL that this run may migrate, and the
 * Playwright Chromium headless shell (`pnpm --dir web exec playwright
 * install --only-shell chromium`). `pnpm quality` provides all of this with
 * a throwaway database and an isolated HOME. With CROFFLE_E2E_PROFILE=debug
 * it runs the binaries of a plain `cargo build --workspace` in target/debug
 * instead, unchanged otherwise.
 *
 * The run starts the engine serving web/dist on a random loopback port
 * without CROFFLE_AI, so the first bot we create has no AI provider;
 * checks that a node link
 * from `croffle-engine pair node` pasted into the device pairing form is
 * refused without creating anything; signs up the owner and pairs the first
 * device through the form; opens Add node in Settings → Nodes, checks its
 * install and pair commands for every OS (accessible, no link, token, or
 * origin in them), and copies the one-time
 * node link with the dialog's button; checks that an unpaired browser
 * refuses that link as a device link without spending it; pairs the node
 * with it through `croffle pair --no-daemon` on stdin with no state variable
 * set, so the state lands on the default path in a 0700 directory as a 0600
 * file and no service is installed on this computer; and grants the node
 * from its review in Settings → Nodes, opened straight from the pending
 * badge beside Settings, after which Screen in the chat header offers its
 * Preview and nothing to manage nodes with. New bot finds and previews a
 * Hermes profile in the node's isolated home folder.
 * Before that it checks the first run (no bots, chats, or draft on the
 * new account), creates croffle without a model, and checks the new draft
 * addressed to it (its unused General chat shows nowhere),
 * offering AI sign-in in Settings where its model will be,
 * the first-use usage report question (opted out)
 * and Settings (General shown first with the theme switched from it, the
 * reports switch off, tab notifications off, the paired devices, Members,
 * Integrations and the only bot listed in Bot settings; the
 * bot's page, opened from there, keeps its only model as the primary one on
 * Auto, asking for an account when there is none, with no effort, Fast
 * mode, removal, or
 * "Add model", shows its Approvals as Auto on its tab Access, walks its
 * tabs General, Access, Channels, and Apps with the arrow keys, and writes
 * nothing; Helper
 * model on Automatic without a model to pick; Archived chats empty;
 * every section page checked with axe, and search with Ctrl/Cmd-F finding
 * "Model order" and "Approvals" on the chat's bot's page as well as
 * "Archived chats" and "Helper model", focusing inside
 * them), and an account added in Settings while the engine's
 * PATH has no AI CLI (its sign-in reports the missing tool, and closing it
 * removes the new account and leaves no profile directory).
 * Without a provider, the first message makes the chat, named by that
 * message, but gets no reply but a "signed out" failure
 * and the chat offers no account or model, while `/run` output still comes
 * back and a risky `/run` runs at once by default. It then
 * checks the first AI sign-in with the fake CLIs of
 * web/e2e/fakes.mjs (one button "Sign in to AI in Settings" where the
 * chat's account and model button will be, no sign-in in the chat itself,
 * no AI switch in the chat header and no account or model to pick; the
 * button opening Settings on AI Accounts; there a Codex
 * sign-in showing its device code, cancelled with its profile directory
 * gone at once and its account dropped; a Claude Code sign-in on a 390px
 * screen whose wrong code fails readably, then succeeds on retry, giving
 * the bot Claude Code as its first provider with no line in chat repeating
 * the dialog's success, the chat's account and model
 * button, in the header of a wide chat and under the message field on a
 * phone, naming the account on Auto, its accounts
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
 * account and model button opening its accounts, on a wide screen 6px under
 * the pill it stands in in the chat header, on a 390px and a 320px screen
 * 4px above it, aligned with it, within the message form,
 * without moving the message field, the Codex account's models previewed
 * in the same place and left with Back to accounts, Escape, a press
 * outside, or the focus leaving, changing nothing; an effort, a listed
 * model, and Fast mode picked for this chat from the CLI's list for the
 * next messages without writing Settings, the same account keeping its
 * saved effort, a model without efforts or Fast mode running on Auto, a
 * model picked again turning Fast mode off, Auto pinning the account, then
 * Default dropping the whole pick), the bot's Approvals set to Manual in
 * Bot settings (Auto for every kind, one approval customized showing Custom,
 * then Manual for every kind, each saved on its own), its Automatic learning
 * on by default, changed and kept when Settings opens again, after which a
 * denied and an approved risky action, that `/say` and `/react` typed by the
 * user are plain chat that Claude Code answers, that
 * a long `/run` output with a reply after it scrolls inside the chat only
 * (wheeling the chat to its start, back to its end, and past it moves
 * neither the app nor the page, with the headers, the message field, and
 * the app controls in view throughout), Settings on a 390px and a 320px
 * screen as a tab whose pages return to the list with focus restored,
 * the bot's page opened with the keyboard from the list in Bot settings
 * and its All bots restoring focus to the bot in that
 * list, and the bot's page listing the three
 * models with its Approvals on Manual, also on the second device, the
 * Claude Code and then the Codex
 * account each removed after its inline confirmation with its profile
 * directory, taking only its own models out of the bot's page until the
 * bot is back on Auto without an account, while Bot settings lists the
 * first bot on Manual and the explorer's Scout on Auto; between
 * the two the first bot answers with its Codex model,
 * and a draft to Scout, left without a model, offers "Select model", whose
 * dialog opens over the draft on a 320px and a 390px screen with the models
 * of the signed-in Codex account in one list and nothing chosen, writes
 * nothing when a model is picked and the dialog cancelled, and after a
 * failed try, which it does not repeat by itself, saves a Codex model in
 * place of the accountless model set on Scout's own page, which then shows
 * it alone; after both,
 * the chat offers the sign-in in Settings again and no
 * account or model to pick, the live viewer against a loopback mock
 * VNC server (never opened by typed commands; Screen in the chat header
 * floating a window that is moved and resized before anything connects, and
 * whose Open shows the screen, view only, in that same window and place
 * over the chat without moving it, pinned, dragged to anywhere in the window
 * down to its lower edge and moved to its edges with the arrow keys, resized
 * by mouse and keyboard within its bounds, expanded and minimized in one
 * session and in place, takeover input only after Take over, which only the
 * large view has, ended with Shift+Escape or its button, Stop preview going
 * back to the idle window in place, and Close screen, without an option to
 * turn on or a picture of it in the chat), a second device paired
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
 * chat header, which has no AI switch, rather than from the chat list,
 * floating nearly as wide as the phone over the chat before and after
 * Open, moved by a finger, also down to the lower edge, within the
 * screen also on its side, and filling the phone once expanded, and
 * Back to chats closing it, keeping the draft, and returning focus to the
 * chat's row, a node pending again approved on the phone from its badge,
 * the helper model chosen in Settings naming a new chat without answering
 * it, and put back on Automatic,
 * a color and a hat chosen for the bot in its profile (web/e2e/look.mjs),
 * shown in the chat's header once saved and taken off again,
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
 * CROFFLE_E2E_ONLY chooses a short run instead of a part. All short runs pair
 * through the form and create the first bot.
 * With CROFFLE_E2E_ONLY=explorer, the run signs in to the fake Claude Code
 * in Settings, opened from the first draft, runs only the chat explorer
 * journey, and ends. With CROFFLE_E2E_ONLY=learning, it runs only the
 * Automatic learning check in Bot settings. With CROFFLE_E2E_ONLY=keyboard,
 * it sends a first message and checks phone search with the on-screen
 * keyboard. The latter two runs need no croffle binary.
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
 * the first sign-in (settings-bot-ai-automatic, with its models open in
 * settings-bot-ai-model and its effort levels in
 * settings-bot-ai-effort), with its Automatic learning
 * (settings-learning, and on a 390px and a 320px screen
 * settings-learning-390 and settings-learning-320; settings-dream-empty,
 * -off, -paused, and in the learning-only run -hour, -error, -loading,
 * -ideas and -ideas-320), and with the three
 * models of its model order
 * (settings-model-order, and on a 390px and a 320px screen
 * settings-model-order-narrow and settings-model-order-320, each followed
 * by the first model's effort levels open in the same name with -effort).
 * A pending node is saved as nodes-pending and nodes-pending-narrow, its
 * review as node-review and node-review-narrow, a Hermes preview as
 * node-import, Screen before Open as screen-standby, the viewer as screen-small,
 * screen-bottom, and takeover, and Screen on a phone as
 * screen-narrow, screen-narrow-small, and screen-narrow-large. The first
 * run is saved as first-run and first-run-narrow, and the helper's page
 * as settings-helper. The chat offering its sign-in in Settings is saved
 * as not-connected and
 * ai-sign-in-narrow, the draft offering "Select model" as ai-set-default,
 * and its dialog as ai-select-model-narrow.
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
import { isDeepStrictEqual } from "node:util";

import { AxeBuilder } from "@axe-core/playwright";
import { chromium } from "playwright";

import { LEAD, checkChatExplorer, signInClaude } from "./explorer.mjs";
import { checkBotLook } from "./look.mjs";
import { checkTabBackSwipes } from "./gestures.mjs";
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
import {
  RpcMethod,
  decodeFrame,
  decodeMedia,
  fixtureRpc,
  observeRpc,
  waitForRpc,
  watchRpc,
} from "./rpc.mjs";
import { seedAi, seedBot, seedGrant, seedOwner } from "./seed.mjs";
import { checkMarkdownTables } from "./tables.mjs";
import {
  closeOptions,
  openOptions,
  optionLabels,
  pickOption,
  readOptions,
  selectedLabel,
} from "./select.mjs";

const REPO = path.resolve(import.meta.dirname, "../..");
const EXE = process.platform === "win32" ? ".exe" : "";
/** The cargo profile whose binaries run: `release`, or `debug` if asked. */
const PROFILE = process.env.CROFFLE_E2E_PROFILE || "release";
const BIN_DIR = path.join(REPO, "target", PROFILE);
const ENGINE_BIN = path.join(BIN_DIR, `croffle-engine${EXE}`);
const NODE_BIN = path.join(BIN_DIR, `croffle${EXE}`);
const WEB_ROOT = path.join(REPO, "web/dist");
/** The part of the demo to run; the short runs all belong to the first. */
const PART =
  process.env.CROFFLE_E2E_PART || (process.env.CROFFLE_E2E_ONLY ? "setup" : "");

/**
 * Upper bound for the whole run, including startup and cleanup: a complete run
 * takes about 8 minutes on 4 busy cores (2026-12-31), so this only ends a hung
 * one. Each wait has its own, much shorter bound below.
 */
const RUN_TIMEOUT_MS = 15 * 60_000;
/** Upper bound for one wait on the app or a process. */
const STEP_TIMEOUT_MS = 30_000;
/** Node presence arrives over the live RPC subscription. */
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
/** Counters per socket opened by a page for the AI's live screenshots. */
const screenshotSockets = [];
/** @type {Set<{ name: string, child: import("node:child_process").ChildProcess, lines: string[], stopping: boolean }>} */
const services = new Set();
/** Closers run in reverse order during cleanup. */
const cleanups = [];
const fatal = Promise.withResolvers();
let finished = false;
/** The isolated HOME of every child process, inside the run's directory. */
let childHome = "";
const runStarted = performance.now();
let axeElapsed = 0;

/** Removes anything that looks like a token, key, or pairing fragment. */
function redact(text) {
  return String(text)
    .replace(/[0-9a-f]{64}/gi, "<redacted>")
    .replace(/pair=[^\s"'&]*/gi, "pair=<redacted>");
}

function log(message) {
  process.stdout.write(
    `e2e: [${((performance.now() - runStarted) / 1000).toFixed(1)}s] ${redact(message)}\n`,
  );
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
    await sleep(50);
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
      ? {
          USERPROFILE: childHome,
          LOCALAPPDATA: path.join(childHome, "AppData", "Local"),
        }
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
  check(
    Object.hasOwn(PARTS, PART),
    `CROFFLE_E2E_PART must be one of ${Object.keys(PARTS).join(", ")}`,
  );
  const binaries = ["learning", "keyboard", "gestures"].includes(
    process.env.CROFFLE_E2E_ONLY,
  )
    ? [ENGINE_BIN]
    : [ENGINE_BIN, NODE_BIN];
  for (const binary of binaries) {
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
async function guard(context, origin, label) {
  await observeRpc(context);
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
    if (
      target.pathname === "/ws" ||
      (target.pathname.startsWith("/api/") &&
        ![
          "/api/pair",
          "/api/app-versions",
          "/api/people/exchange",
          "/api/federation/exchange",
          "/api/federation/link",
          "/api/mcp/oauth/callback",
        ].includes(target.pathname))
    ) {
      problems.push(`${label}: retired paired HTTP transport used`);
    }
  };
  const watch = (page) => {
    page.on("request", (request) => inspect("request", request.url()));
    watchRpc(page, ({ method }) => {
      if (method === RpcMethod.TELEMETRY_REPORT) {
        problems.push(`${label}: usage report sent`);
      }
    });
    page.on("websocket", (socket) => {
      inspect("websocket", socket.url());
      const { pathname } = new URL(socket.url());
      if (pathname === "/rpc") {
        socket.on("framesent", ({ payload }) => {
          const frame = decodeFrame(payload);
          if (
            frame.payload.case === "invoke" &&
            frame.payload.value.method === RpcMethod.TELEMETRY_REPORT
          ) {
            problems.push(`${label}: usage report sent`);
          }
        });
      } else if (pathname === "/rpc/media") {
        socket.once("framesent", ({ payload }) => {
          const opening = decodeMedia(payload);
          if (opening.stream.case === "screen") {
            countSocket(socket, label, screenSockets, payload);
          } else if (opening.stream.case === "screenshots") {
            countSocket(socket, label, screenshotSockets, payload);
          }
        });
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

/**
 * Counts frames and bytes of a socket that starts with `ready` in `sockets`,
 * never their content.
 */
function countSocket(socket, label, sockets, opening) {
  const counts = {
    label,
    sent: 1,
    sentBytes: opening.length,
    received: 0,
    receivedBytes: 0,
    ready: false,
    closed: false,
    error: false,
  };
  sockets.push(counts);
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

/**
 * Waits until no finite animation or transition runs in the element `scope`
 * (`what`). Endless ones, such as a spinner, are not awaited. It polls rather
 * than awaiting `finished`, which rejects when an animation is canceled, such
 * as by its element going away.
 */
async function animationsEnded(scope, what) {
  await until(`the animations on ${what} to end`, () =>
    scope.evaluate((element) =>
      element
        .getAnimations({ subtree: true })
        .every(
          (animation) =>
            animation.playState !== "running" ||
            !Number.isFinite(animation.effect?.getComputedTiming().endTime),
        ),
    ),
  );
}

async function axe(page, label) {
  // Half-faded text would fail the contrast rules.
  await animationsEnded(page.locator("html"), label);
  const started = performance.now();
  // This app permits no off-origin content. Enforce that for frames too,
  // so axe.run can audit every frame without a new report page per audit.
  const origin = new URL(page.url()).origin;
  check(
    page.frames().every((frame) => new URL(frame.url()).origin === origin),
    `${label}: a frame requires cross-origin accessibility auditing`,
  );
  // All rules still run. Only violations need their full node reports;
  // serializing passing nodes for every repeated audit is unnecessary.
  const result = await new AxeBuilder({ page })
    .options({ resultTypes: ["violations"] })
    .withTags(AXE_TAGS)
    .setLegacyMode()
    .analyze();
  const elapsed = performance.now() - started;
  axeElapsed += elapsed;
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
  log(
    `axe: no violations on ${label} (${(elapsed / 1000).toFixed(2)}s; ${(axeElapsed / 1000).toFixed(1)}s total)`,
  );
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
 * optional: the theme and Compact Mode here and the bot list's width of
 * panes.mjs.
 */
const THEME_ENTRY = "croffle.theme";
const COMPACT_CHATS_ENTRY = "croffle.compact-chats";

/**
 * What the page keeps in browser storage, without returning any value but
 * the saved theme, bot list width, and Compact Mode: every IndexedDB record
 * is scanned for CryptoKeys and for anything that looks like a plain 64-hex
 * key; localStorage is listed by entry name.
 */
function storageSnapshot(page) {
  const entries = [THEME_ENTRY, PANE_WIDTHS_ENTRY, COMPACT_CHATS_ENTRY];
  return page.evaluate(async ([themeEntry, panesEntry, compactEntry]) => {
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
      compact: localStorage.getItem(compactEntry),
      sessionStorage: sessionStorage.length,
    };
  }, entries);
}

/**
 * Web storage holds nothing but the preferences saved on this browser: the
 * theme, one of its three choices, and `theme` when given; the bot list's width
 * alone, and none when `panes` is null; and Compact Mode as a boolean.
 */
function assertOnlyPreferences(storage, stage, theme, panes) {
  check(
    storage.localEntries.every((entry) =>
      [THEME_ENTRY, PANE_WIDTHS_ENTRY, COMPACT_CHATS_ENTRY].includes(entry),
    ),
    `${stage}: localStorage holds more than the theme, the bot list's width, and Compact Mode`,
  );
  check(
    storage.compact === null || ["true", "false"].includes(storage.compact),
    `${stage}: the saved Compact Mode is neither true nor false`,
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
    storage.theme === null ||
      ["light", "dark", "system"].includes(storage.theme),
    `${stage}: the saved theme is not light, dark, or system`,
  );
  check(
    theme === undefined || storage.theme === theme,
    `${stage}: the saved theme is not ${String(theme)}`,
  );
  check(storage.sessionStorage === 0, `${stage}: sessionStorage is not empty`);
}

/** Goes on with the theme toggle until `name` is chosen: Light, Dark, System. */
async function chooseTheme(page, name) {
  const chosen = page.getByRole("button", { name: `Theme: ${name}.` });
  while ((await chosen.count()) === 0) {
    await page.getByRole("button", { name: /^Theme: / }).click();
  }
}

/** The page shows the `theme`, chosen as such. */
async function assertTheme(page, theme, stage) {
  const name = theme === "dark" ? "Dark" : "Light";
  await visible(page.getByRole("button", { name: `Theme: ${name}.` }));
  await until(
    `${stage}: the page in the ${theme} theme`,
    async () =>
      (await page.evaluate(() =>
        globalThis.document.documentElement.classList.contains("dark"),
      )) ===
      (theme === "dark"),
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

/** App-wide actions live in the rail on desktop and the bottom bar on phones. */
function appControls(page) {
  return page
    .getByRole("group", { name: "App controls", exact: true })
    .or(page.getByRole("navigation", { name: "Main", exact: true }));
}

/** The chat list in the roster rail: every bot's chats and folders. */
function chatList(page) {
  return page.getByRole("navigation", { name: "Chats", exact: true });
}

/**
 * The rows of the chat list, or only those of the chats with the first bot
 * whose title starts with `title`: the bot's name follows it.
 */
function chatRows(page, title) {
  const rows = chatList(page).locator("[data-tree-row]");
  return title === undefined
    ? rows
    : rows.filter({
        has: page.locator(`[title^="${title}"][title*=", ${LEAD}"]`),
      });
}

/** The name of a chat with `bot` alone: the bot, after a title of its own. */
function chatName(bot) {
  return new RegExp(`^(?:.+, )?${bot}$`, "u");
}

/** The row of the open chat in the chat list. */
function openChatRow(page) {
  return chatList(page).locator('button[aria-current="true"]');
}

/** The chat list's New bot action, enabled only while the engine is connected. */
function newBot(page) {
  return chatList(page).getByRole("button", { name: "New bot", exact: true });
}

/** The loading strip shown while the engine connects or reconnects. */
function connecting(page) {
  return page.getByRole("progressbar", { name: /^(re)?connecting/i });
}

/** A paired account can create a bot even when it has none. */
async function connectedList(page) {
  await visible(newBot(page));
  await until("New bot to be enabled", () => newBot(page).isEnabled());
  await countIs("the connecting strip", connecting(page), 0);
}

/** On a wide screen, the last chat or the new bot's draft is ready. */
async function ready(page, { draft = false } = {}) {
  await connectedList(page);
  await visible(draft ? newChatDraft(page) : conversation(page));
  await visible(messageField(page));
}

/** The draft of a new chat, in place of a chat; also under a dialog if asked. */
function newChatDraft(page, { includeHidden = false } = {}) {
  return page.getByRole("region", {
    name: "New chat",
    exact: true,
    includeHidden,
  });
}

/** Creation occupies the main pane, leaving workspace navigation available. */
async function botSetup(page) {
  const setup = await visible(
    page
      .getByRole("main")
      .getByRole("region", { name: "New bot", exact: true }),
  );
  await visible(
    setup.getByRole("heading", { name: "New bot", level: 1, exact: true }),
  );
  await countIs("a dialog over New bot", page.getByRole("dialog"), 0);
  const url = new URL(page.url());
  check(
    url.pathname === "/chats/new-bot" && !url.search,
    "wrong New bot address",
  );
  return setup;
}

/** Start empty, then create the first bot without choosing an AI. */
async function checkFirstRun(page, shots) {
  const empty = chatList(page).getByText("No bots yet", { exact: true });
  const create = page.getByRole("button", {
    name: "Create a bot",
    exact: true,
  });
  await visible(empty);
  await visible(create);
  await countIs("chats on a fresh account", chatRows(page), 0);
  await countIs("a draft without a recipient", newChatDraft(page), 0);
  await countIs("a message field without a bot", messageField(page), 0);
  await countIs("a conversation without a bot", conversation(page), 0);
  await countIs("Screen without a bot", screenButton(page), 0);
  await axe(page, "the first run without bots");
  await screenshot(page, shots, "first-run");

  await page.setViewportSize(NARROW);
  await connectedList(page);
  await visible(empty);
  await axe(page, "the first run without bots (narrow)");
  await assertNoHorizontalOverflow(page, "the first run (narrow)");
  await inView(page, "the first run (narrow)", { "New bot": newBot(page) });
  await screenshot(page, shots, "first-run-narrow");
  await newBot(page).click();
  const narrow = await botSetup(page);
  await assertNoHorizontalOverflow(page, "New bot (narrow)");
  await axe(page, "New bot (narrow)");
  await screenshot(page, shots, "new-bot-narrow");
  await narrow.getByRole("button", { name: /Import a bot/ }).click();
  await visible(narrow.getByRole("combobox", { name: "Source" }));
  await assertNoHorizontalOverflow(page, "Import a bot (narrow)");
  await screenshot(page, shots, "import-bot-narrow");
  await page.goBack();
  await gone(narrow);
  await visible(empty);
  await page.setViewportSize(DESKTOP);

  await create.click();
  const setup = await botSetup(page);
  await visible(chatList(page));
  await visible(setup.getByText(/No AI account is signed in yet/));
  await setup.getByRole("textbox", { name: "Bot name" }).fill(LEAD);
  const [created] = await Promise.all([
    waitForRpc(page, RpcMethod.BOT_CREATE, STEP_TIMEOUT_MS),
    setup.getByRole("button", { name: "Create bot", exact: true }).click(),
  ]);
  check(created.status === 201, "creating the first bot did not return 201");
  const session = created.body.session_id;
  check(Number.isSafeInteger(session) && session > 0, "no primary session id");
  await gone(setup);
  await ready(page, { draft: true });
  const draft = newChatDraft(page);
  await visible(draft.getByRole("button", { name: `To ${LEAD}`, exact: true }));
  await visible(chatList(page).getByText("No chats yet", { exact: true }));
  await countIs("chats in the list before the first one", chatRows(page), 0);
  await countIs("a chat before the first one", conversation(page), 0);
  await countIs("Screen without a chat", screenButton(page), 0);
  await offersAiSetup(page, SIGN_IN_AI, "the first bot's draft");
  log("the account started empty; creating the first bot opened its draft");
}

/**
 * Fails unless every control lies wholly inside the viewport, once nothing
 * moves: a phone's pages slide in and out.
 */
async function inView(page, stage, controls) {
  await animationsEnded(page.locator("html"), stage);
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
  const main = page.getByRole("navigation", { name: "Main", exact: true });
  const controls = {
    "New bot": newBot(page),
    "the open chat's row": chatList(page).locator('[aria-current="true"]'),
    Friends: main.getByRole("button", { name: "Friends", exact: true }),
    Chats: main.getByRole("button", { name: "Chats", exact: true }),
    Inbox: main.getByRole("button", { name: "Open Inbox", exact: true }),
    Settings: main.getByRole("button", { name: "Settings", exact: true }),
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

/**
 * From the first chat and back, use both phone searches. Chromium has no
 * on-screen keyboard here: shrink the layout for Chats, then just the
 * visible area for Settings, as on iOS. Neither dismissal blurs the field.
 */
async function checkPhoneSearch(page, title) {
  await page.setViewportSize(NARROW);
  await backToChats(page);
  await listReady(page, "before phone search");
  const main = page.getByRole("navigation", { name: "Main", exact: true });
  const tab = (name) => main.getByRole("button", { name, exact: true });
  const height = 500;
  const resize = (open) =>
    page.setViewportSize(open ? { width: NARROW.width, height } : NARROW);
  const overlay = (open) =>
    page.evaluate(
      (cover) => {
        const viewport = globalThis.visualViewport;
        if (cover === null) {
          Reflect.deleteProperty(viewport, "height");
        } else {
          Object.defineProperty(viewport, "height", {
            configurable: true,
            value: cover,
          });
        }
        viewport.dispatchEvent(new Event("resize"));
      },
      open ? height : null,
    );

  async function search(name, query, scroller, result, keyboard) {
    const field = page.getByRole("searchbox", { name, exact: true });
    await field.click();
    await field.fill(query);
    await visible(result);
    await animationsEnded(page.locator("body"), name);
    const rest = await boxOf(field, name);
    const bar = await boxOf(main, `${name} with focus alone`);
    const list = await boxOf(scroller, `${name} results`);
    await keyboard(true);
    await main.waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
    const open = await boxOf(scroller, `${name} above the keyboard`);
    check(
      Math.abs(open.y + open.height - height) <= 1 &&
        sameBox(rest, await field.boundingBox()) &&
        (await focused(field)) &&
        (await uncovered(result)),
      `${name}: results do not fill the space below the focused search`,
    );

    await keyboard(false);
    await visible(main);
    check(
      sameBox(bar, await main.boundingBox()) &&
        sameBox(list, await scroller.boundingBox()) &&
        (await focused(field)) &&
        (await field.inputValue()) === query &&
        (await result.isVisible()),
      `${name}: dismissing the keyboard lost the search or bottom bar layout`,
    );
  }

  await search(
    "Search chats",
    title,
    chatList(page).locator(".roster-scroll"),
    chatList(page)
      .getByRole("list", { name: "Search results", exact: true })
      .locator('button[aria-current="true"]'),
    resize,
  );
  await tab("Settings").click();
  const settings = await visibleSettings(page);
  await settingsTab(page);
  await search(
    "Search settings",
    "model order",
    settings.locator('[data-slot="settings-nav"]'),
    settings
      .getByRole("list", { name: "Search results", exact: true })
      .getByRole("button", { name: /^Model order\b/ }),
    overlay,
  );
  await tab("Chats").click();
  await visible(chatList(page));
  await chatList(page).getByRole("searchbox").fill("");
  await openChatRow(page).click();
  await visible(conversation(page));
  await page.setViewportSize(DESKTOP);
  await ready(page);
  log("phone search reclaimed the bottom bar and kept both queries");
}

/** The chat header's Screen button; hidden with its chat on a narrow list. */
function screenButton(page) {
  return page.getByRole("button", { name: "Screen", exact: true });
}

/**
 * The status in the row under the small picture or on the large one, which
 * opens the menu behind it.
 */
function screenOptions(page) {
  return page.getByRole("button", { name: /^Screen options/ });
}

/** Presses `name` in the menu behind the status. */
async function pressOption(page, name) {
  await screenOptions(page).click();
  await page
    .getByRole("group", { name: "Screen options", exact: true })
    .getByRole("button", { name, exact: true })
    .click();
}

/** Whether the menu shows the open view as pinned. */
async function pinnedInMenu(page) {
  await screenOptions(page).click();
  const pin = page.getByRole("button", { name: "Pin screen", exact: true });
  const pressed = await pin.getAttribute("aria-pressed");
  await page.keyboard.press("Escape");
  await gone(pin);
  return pressed === "true";
}

/**
 * The floating window before Open, `small` as in `screenViewer`: it shows
 * no screen, and its empty picture, the `surface`, moves it.
 */
function screenStandby(page) {
  const small = page.getByRole("group", { name: "Screen", exact: true });
  const button = (name) => small.getByRole("button", { name, exact: true });
  const preview = button("Open");
  const close = button("Close screen");
  const resize = small.getByRole("separator", {
    name: "Resize screen preview",
    exact: true,
  });
  return {
    small,
    surface: button("Move screen preview"),
    preview,
    /** The line over Open that names what it would show. */
    label: small.getByText(/^The screen of .* can be viewed$/),
    close,
    resize,
    /** What is in view and takes a press at its middle. */
    controls: {
      Open: preview,
      "the status": screenOptions(page),
      "Close screen": close,
      "Resize screen preview": resize,
    },
  };
}

/**
 * Opens the idle window from the chat header, which takes the focus, and
 * returns it; the button, which it may cover, says it is open and pinned.
 */
async function openScreen(page, stage) {
  await visible(screenButton(page));
  const opener = page.getByRole("button", {
    name: "Screen",
    exact: true,
    includeHidden: true,
  });
  check(
    (await opener.getAttribute("aria-expanded")) === "false",
    `${stage}: Screen says it is open before it was pressed`,
  );
  await opener.click();
  const standby = screenStandby(page);
  await visible(standby.small);
  check(
    (await opener.getAttribute("aria-expanded")) === "true" &&
      (await opener.getAttribute("aria-pressed")) === "true",
    `${stage}: Screen does not say it is open and pinned`,
  );
  await until(`${stage}: focus in the open Screen`, () =>
    standby.small.evaluate((element) =>
      element.contains(element.ownerDocument.activeElement),
    ),
  );
  return standby;
}

/**
 * The viewer over the app: `small` while it floats, `large` once expanded,
 * holding the same `picture` either way.
 */
function screenViewer(page) {
  const button = (name) => page.getByRole("button", { name, exact: true });
  const expand = button("Expand screen");
  const close = button("Close screen");
  const takeOver = button("Take over");
  const resize = page.getByRole("separator", {
    name: "Resize screen preview",
    exact: true,
  });
  return {
    small: page.getByRole("group", { name: "Screen preview", exact: true }),
    /** Beside the chat, or on a phone over all of it. */
    large: page
      .getByRole("region", { name: "Screen preview", exact: true })
      .or(page.getByRole("dialog", { name: "Screen preview", exact: true })),
    /** Every viewer in the page, also one hidden rather than closed. */
    mounted: page.getByRole("region", {
      name: /^Screen of /,
      includeHidden: true,
    }),
    picture: page.getByRole("region", { name: /^Screen of / }),
    live: page.getByRole("status").getByText("View only", { exact: true }),
    expand,
    /** The small picture, which moves it and expands it when pressed. */
    surface: button("Move screen preview"),
    resize,
    /** On a phone, the way from the large view back to the small one. */
    toChat: button("Chat"),
    takeOver,
    exitTakeover: button("Exit takeover"),
    close,
    reconnect: button("Reconnect"),
    /** What is in view and takes a press at its middle, small and live. */
    controls: {
      "the status": screenOptions(page),
      "Close screen": close,
      "Expand screen": expand,
      "Resize screen preview": resize,
    },
  };
}

/** Makes the large `viewer` small again. */
async function minimize(page, viewer) {
  if (await viewer.toChat.isVisible()) {
    await viewer.toChat.click();
  } else {
    await pressOption(page, "Minimize screen");
  }
  await visible(viewer.small);
}

/** Previews the screen of the only node from the chat header. */
async function startPreview(page, stage) {
  const standby = await openScreen(page, stage);
  // A node that just got its grant back is offered once it is online again.
  await visible(standby.preview, NODE_TIMEOUT_MS);
  return connectPreview(page, standby, stage);
}

/**
 * Presses Open in the idle window `standby`: the very same element
 * becomes the small viewer, its picture where and as large as it was, and
 * takes the focus. Returns the viewer without waiting for it to be live.
 */
async function connectPreview(page, standby, stage) {
  await restingBox(standby.small, `${stage}: the idle window`);
  const before = await boxOf(standby.surface, `${stage}: the idle picture`);
  const corner = await standby.small.getAttribute("data-corner");
  const frame = await standby.small.elementHandle();
  await standby.preview.click();
  await gone(standby.small);
  const viewer = screenViewer(page);
  await visible(viewer.small);
  await visible(viewer.picture);
  check(
    await viewer.small.evaluate((element, idle) => element === idle, frame),
    `${stage}: Open replaced the window`,
  );
  await frame.dispose();
  await until(`${stage}: focus on the picture after Open`, () =>
    focused(viewer.surface),
  );
  await restingBox(viewer.small, `${stage}: the viewer`);
  const after = await boxOf(viewer.surface, `${stage}: the picture`);
  check(
    sameBox(before, after) &&
      (await viewer.small.getAttribute("data-corner")) === corner,
    `${stage}: Open moved the picture from ${JSON.stringify(before)} to ${JSON.stringify(after)}`,
  );
  await countIs(`${stage}: the open viewers`, viewer.mounted, 1);
  await assertNoOptions(viewer.small, `${stage}: the small viewer`);
  await assertViewOnly(viewer.small, `${stage}: the small viewer`);
  return viewer;
}

/**
 * Presses Stop preview in the small `viewer`: its connection ends, and the
 * very same element is the idle window again, its picture where and as large
 * as it was and the focus on Open. Returns that window.
 */
async function stopPreview(page, viewer, rfb, stage) {
  await restingBox(viewer.small, `${stage}: the viewer`);
  const before = await boxOf(viewer.surface, `${stage}: the picture`);
  const corner = await viewer.small.getAttribute("data-corner");
  const frame = await viewer.small.elementHandle();
  await pressOption(page, "Stop preview");
  await assertScreenClosed(page, rfb, stage);
  const standby = screenStandby(page);
  await visible(standby.preview);
  check(
    await standby.small.evaluate((element, live) => element === live, frame),
    `${stage}: Stop preview replaced the window`,
  );
  await frame.dispose();
  await until(`${stage}: focus on Open after Stop preview`, () =>
    focused(standby.preview),
  );
  await restingBox(standby.small, `${stage}: the idle window`);
  const after = await boxOf(standby.surface, `${stage}: the idle picture`);
  check(
    sameBox(before, after) &&
      (await standby.small.getAttribute("data-corner")) === corner,
    `${stage}: Stop preview moved the picture from ${JSON.stringify(before)} to ${JSON.stringify(after)}`,
  );
  return standby;
}

/** The viewer `frame` only shows the screen: it has nothing to turn on. */
async function assertNoOptions(frame, what) {
  check(
    (await frame.getByRole("checkbox").count()) === 0,
    `${what} has a checkbox`,
  );
}

/** The small `frame` neither has control nor offers it, for any source. */
async function assertViewOnly(frame, what) {
  await countIs(
    `${what}: controls to take over`,
    frame.getByRole("button", {
      name: /^(take (over|control)|exit takeover|return control|cancel takeover)$/i,
    }),
    0,
  );
}

/**
 * The open chat of device `label` waits for the AI's live screenshots but
 * was sent none and shows none: the fake CLIs take none, and what the user
 * previews is never one.
 */
async function assertNoScreenshots(page, label, stage) {
  const sockets = () =>
    screenshotSockets.filter((counts) => counts.label === label);
  await until(`${stage}: the chat to be ready for screenshots`, () =>
    Promise.resolve(sockets().at(-1)?.ready === true),
  );
  check(
    sockets().every(({ received }) => received <= 1),
    `${stage}: the engine sent a screenshot the AI never got`,
  );
  await countIs(
    `${stage}: pictures in the chat`,
    // Only an avatar's picture is directly in something hidden.
    conversation(page).locator(':not([aria-hidden="true"]) > img'),
    0,
  );
}

/** No viewer is left in the page, and the node's VNC server has none. */
async function assertScreenClosed(page, rfb, stage) {
  await countIs(`${stage}: open viewers`, screenViewer(page).mounted, 0);
  await until(`${stage}: the VNC connection to close`, () =>
    Promise.resolve(rfb.stats.open === 0),
  );
}

/** How wide the small viewer starts on a wide window. */
const CARD_WIDTH = 312;

/** How close the small viewer goes to the window's upper and lower edge. */
const EDGE_GAP = 8;

/** How close it goes to either side of the window, in CSS px. */
function sideGap(page) {
  return (page.viewportSize() ?? DESKTOP).width < 640 ? 12 : 16;
}

/** How far a viewer in `corner` is from the two edges there. */
function cornerGaps(page, corner) {
  const [row, side] = corner.split("-");
  return { [row]: EDGE_GAP, [side]: sideGap(page) };
}

/** Where it starts on a wide window: at the right, below the chat's header. */
function startGaps(page) {
  return { top: EDGE_GAP + 48, right: sideGap(page) };
}

/**
 * The small viewer rests wholly inside the window, as many px from its
 * edges as `gaps` gives for `top`, `bottom`, `left`, or `right`. Returns its
 * box.
 */
async function assertRests(page, viewer, gaps, stage) {
  const box = await restingBox(viewer.small, `${stage}: the viewer`);
  await inView(page, stage, { "the viewer": viewer.small });
  const { width, height } = page.viewportSize() ?? DESKTOP;
  const actual = {
    top: box.y,
    bottom: height - box.y - box.height,
    left: box.x,
    right: width - box.x - box.width,
  };
  for (const [edge, gap] of Object.entries(gaps)) {
    check(
      Math.abs(actual[edge] - gap) <= 1,
      `${stage}: the viewer is ${String(actual[edge])}px from the ${edge}, not ${String(gap)}px`,
    );
  }
  return box;
}

/** The small viewer rests in the very corner `corner` of the window. */
function assertCorner(page, viewer, corner, stage) {
  return assertRests(page, viewer, cornerGaps(page, corner), stage);
}

/** Whether a press at the middle of `control` reaches it. */
function uncovered(control) {
  return control.evaluate((element) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    return element.contains(
      globalThis.document.elementFromPoint(left + width / 2, top + height / 2),
    );
  });
}

/**
 * The small viewer, or the idle window before it, rests where `gaps` say, as
 * in `assertRests`, its controls in view, each reachable by a press at its
 * middle, its picture 16:9, and nothing scrolls sideways. With `width`, it
 * is that many px wide; in a short window the room decides. Returns its box.
 */
async function assertPreviewFits(
  page,
  viewer,
  { width = null, ...gaps },
  stage,
) {
  const box = await assertRests(page, viewer, gaps, stage);
  check(
    width === null || Math.abs(box.width - width) <= 1,
    `${stage}: the small viewer is ${String(box.width)}px wide, not ${String(width)}px`,
  );
  await inView(page, stage, viewer.controls);
  for (const [name, control] of Object.entries(viewer.controls)) {
    check(await uncovered(control), `${stage}: ${name} is covered`);
  }
  const picture = await boxOf(viewer.surface, `${stage}: the picture`);
  check(
    Math.abs((picture.width * 9) / 16 - picture.height) <= 1,
    `${stage}: the picture is ${String(picture.width)}x${String(picture.height)}px, not 16:9`,
  );
  await assertNoHorizontalOverflow(page, stage);
  return box;
}

/** The small viewer, as in `assertPreviewFits`, at the window's lower edge. */
function assertAtBottom(page, viewer, place, stage) {
  return assertPreviewFits(page, viewer, { ...place, bottom: EDGE_GAP }, stage);
}

/** The middle of `locator`. */
async function middleOf(locator, what) {
  const { x, y, width, height } = await boxOf(locator, what);
  return { x: x + width / 2, y: y + height / 2 };
}

/**
 * Drags the picture of the small viewer to `x`, `y`: by its middle, or by
 * the point `from`, as before Open, whose button is in the middle.
 */
async function dragPreview(page, viewer, { x, y }, stage, from = null) {
  const grip =
    from ?? (await middleOf(viewer.surface, `${stage}: the picture`));
  await page.mouse.move(grip.x, grip.y);
  await page.mouse.down();
  await page.mouse.move(x, y, { steps: 12 });
  await page.mouse.up();
  check(
    (await viewer.small.count()) === 1 &&
      (await screenViewer(page).large.count()) === 0,
    `${stage}: dragging it expanded, opened, or closed it`,
  );
}

/**
 * Drags the small viewer as `dragPreview` does. It rests exactly where it is
 * let go, only kept clear of the window's edges. Returns its box.
 */
async function dropPreview(page, viewer, to, stage, from = null) {
  const before = await restingBox(viewer.small, `${stage}: the viewer`);
  const grip =
    from ?? (await middleOf(viewer.surface, `${stage}: the picture`));
  await dragPreview(page, viewer, to, stage, grip);
  const after = await restingBox(viewer.small, `${stage}: the dropped viewer`);
  const { width, height } = page.viewportSize() ?? DESKTOP;
  const side = sideGap(page);
  const kept = (value, low, high) => Math.max(low, Math.min(high, value));
  const x = kept(before.x + to.x - grip.x, side, width - side - before.width);
  const y = kept(
    before.y + to.y - grip.y,
    EDGE_GAP,
    height - EDGE_GAP - before.height,
  );
  check(
    Math.abs(after.x - x) <= 1 && Math.abs(after.y - y) <= 1,
    `${stage}: let go at ${String(x)}, ${String(y)}, it rests at ${String(after.x)}, ${String(after.y)}`,
  );
  return after;
}

/** Drags the small viewer on a phone by its middle, `dy` px down. */
async function nudgePreview(page, viewer, dy, stage) {
  const { x, y } = await middleOf(viewer.surface, `${stage}: the picture`);
  // Off the middle, so a phone's width leaves it no doubt about the side.
  return dropPreview(page, viewer, { x: x + 10, y: y + dy }, stage);
}

/** Expanded and minimized again, the small viewer is right where it was. */
async function assertZoomKeepsPlace(page, viewer, stage) {
  const before = await restingBox(viewer.small, `${stage}: the viewer`);
  await viewer.expand.click();
  await visible(viewer.large);
  await minimize(page, viewer);
  const after = await restingBox(
    viewer.small,
    `${stage}: the minimized viewer`,
  );
  check(
    sameBox(before, after),
    `${stage}: minimizing moved the viewer from ${JSON.stringify(before)} to ${JSON.stringify(after)}`,
  );
}

/**
 * Drags the small viewer with a finger, through Chrome's own touch input, by
 * the middle of `locator`, until its upper edge is at `top` or the finger at
 * the end of the screen; the page must neither scroll nor cancel it. It rests
 * exactly where it is let go, only kept clear of the screen's edges.
 *
 * Touch also brings the taller touch layout, and a viewer held from the lower
 * edge then starts higher, so it is measured only while touch is on.
 */
async function fingerDrag(page, viewer, locator, top, stage) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setTouchEmulationEnabled", {
    enabled: true,
    maxTouchPoints: 1,
  });
  try {
    const before = await restingBox(viewer.small, `${stage}: the viewer`);
    const { x, y } = await middleOf(locator, `${stage}: what is dragged`);
    const { width, height } = page.viewportSize() ?? NARROW;
    const kept = (value, low, high) => Math.max(low, Math.min(high, value));
    const dy = kept(y + top - before.y, 1, height - 1) - y;
    const send = (type, touchPoints) =>
      cdp.send("Input.dispatchTouchEvent", { type, touchPoints });
    await send("touchStart", [{ x, y }]);
    const steps = 8;
    for (let step = 1; step <= steps; step += 1) {
      await send("touchMove", [
        { x: x + (10 * step) / steps, y: y + (dy * step) / steps },
      ]);
      await sleep(16);
    }
    await send("touchEnd", []);
    const after = await restingBox(
      viewer.small,
      `${stage}: the dropped viewer`,
    );
    const side = sideGap(page);
    const left = kept(before.x + 10, side, width - side - before.width);
    const down = kept(
      before.y + dy,
      EDGE_GAP,
      height - EDGE_GAP - before.height,
    );
    check(
      Math.abs(after.x - left) <= 1 && Math.abs(after.y - down) <= 1,
      `${stage}: let go at ${String(left)}, ${String(down)}, it rests at ${String(after.x)}, ${String(after.y)}`,
    );
  } finally {
    await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: false });
    await cdp.detach();
  }
}

/** A point of the idle picture above Open, beside every control. */
async function emptySpot(standby, stage) {
  const box = await boxOf(standby.surface, `${stage}: the idle picture`);
  return { x: box.x + box.width * 0.4, y: box.y + box.height * 0.12 };
}

/** Open and the line over it lie wholly on the idle picture. */
async function assertStandbyFits(standby, stage) {
  const picture = await boxOf(standby.surface, `${stage}: the idle picture`);
  for (const [name, part] of Object.entries({
    Open: standby.preview,
    "the line over Open": standby.label,
  })) {
    const box = await boxOf(part, `${stage}: ${name}`);
    check(
      box.x >= picture.x &&
        box.y >= picture.y &&
        box.x + box.width <= picture.x + picture.width &&
        box.y + box.height <= picture.y + picture.height,
      `${stage}: ${name} is not wholly on the picture`,
    );
  }
}

/** Runs `use` on the idle window, during which nothing may connect. */
async function withoutConnecting(page, rfb, stage, use) {
  const sockets = screenSockets.length;
  const { connections } = rfb.stats;
  const result = await use();
  await sleep(500);
  check(
    screenSockets.length === sockets && rfb.stats.connections === connections,
    `${stage}: it connected before Open was pressed`,
  );
  await countIs(`${stage}: viewers`, screenViewer(page).mounted, 0);
  return result;
}

/**
 * The idle window on the wide screen, opened with the focus on Open at
 * the right below the chat's header, which stays free: a press beside
 * Open does nothing, a drag by the empty picture or the line over
 * Open puts it anywhere, the arrow keys take it to the window's edges,
 * its free edge resizes it, and the other source, which has nothing to show,
 * keeps the window. Nothing connects meanwhile. Leaves it open inside the
 * window, off every edge, and returns it with its width and that `spot`.
 */
async function checkStandby(page, shots, stage) {
  const standby = await openScreen(page, stage);
  await until(`${stage}: focus on Open`, () => focused(standby.preview));
  const rests = (width, what, corner = "top-left") =>
    assertPreviewFits(
      page,
      standby,
      { width, ...cornerGaps(page, corner) },
      `${stage}, ${what}`,
    );
  const starts = (what) =>
    assertPreviewFits(
      page,
      standby,
      { width: CARD_WIDTH, ...startGaps(page) },
      `${stage}, ${what}`,
    );
  await starts("opened");
  await assertStandbyFits(standby, stage);
  check(await uncovered(screenButton(page)), `${stage}: Screen is covered`);
  await axe(page, stage);
  await screenshot(page, shots, "screen-standby");
  const frame = await standby.small.elementHandle();

  for (const { x, y } of [
    await emptySpot(standby, stage),
    await middleOf(standby.label, `${stage}: the line over Open`),
  ]) {
    await page.mouse.click(x, y);
    await starts("pressed beside Open");
  }
  const { width, height } = page.viewportSize() ?? DESKTOP;
  // Anywhere inside, and Screen stays in reach wherever it is not covered.
  const inside = async (what, to, from) => {
    const box = await dropPreview(page, standby, to, `${stage}, ${what}`, from);
    const place = { width: box.width, left: box.x, top: box.y };
    await assertPreviewFits(page, standby, place, `${stage}, ${what}`);
    check(
      await uncovered(screenButton(page)),
      `${stage}, ${what}: Screen is covered`,
    );
    return { box, place };
  };
  await inside(
    "dragged by the line over Open",
    { x: width * 0.2, y: height * 0.6 },
    await middleOf(standby.label, `${stage}: the line over Open`),
  );
  const { place } = await inside(
    "dragged by the empty picture",
    { x: width * 0.65, y: height * 0.3 },
    await emptySpot(standby, stage),
  );

  await standby.surface.focus();
  for (const key of ["Enter", "Space"]) {
    await page.keyboard.press(key);
    await assertPreviewFits(
      page,
      standby,
      place,
      `${stage}, ${key} on the empty picture`,
    );
  }
  // An arrow key takes it to the edge on that side and keeps the rest.
  await page.keyboard.press("ArrowUp");
  await assertPreviewFits(
    page,
    standby,
    { ...place, top: EDGE_GAP },
    `${stage}, ArrowUp`,
  );
  check(
    await uncovered(screenButton(page)),
    `${stage}: Screen beside it is covered`,
  );
  await page.keyboard.press("ArrowRight");
  await rests(CARD_WIDTH, "ArrowRight", "top-right");
  await countIs(`${stage}: Screen under it`, screenButton(page), 0);
  await page.keyboard.press("ArrowLeft");
  await rests(CARD_WIDTH, "ArrowLeft");
  check(
    await focused(standby.surface),
    `${stage}: the arrow keys lost the focus`,
  );

  // Docked left, its free edge is the right one.
  await standby.resize.focus();
  await page.keyboard.press("ArrowRight");
  await rests(CARD_WIDTH + 16, "ArrowRight on its edge");
  const { min, max } = await previewBounds(standby, stage);
  await page.keyboard.press("End");
  await rests(max, "End");
  await page.keyboard.press("Home");
  await rests(min, "Home");
  await assertStandbyFits(standby, `${stage}, narrowest`);
  check(await focused(standby.resize), `${stage}: resizing it lost the focus`);
  await pullPreview(page, standby, 80, stage);
  await page.mouse.up();
  await rests(min + 80, "resized by the mouse");
  // Escape belongs to the drag, and only then to the window.
  await pullPreview(page, standby, 40, stage);
  await rests(min + 120, "while resized");
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await rests(min + 80, "a cancelled resize");

  await pressOption(page, "Browser");
  await gone(standby.preview);
  await countIs(`${stage}: Open without a browser`, standby.preview, 0);
  await assertViewOnly(standby.small, `${stage} without a browser`);
  await standby.surface.focus();
  for (const [key, corner] of [
    ["ArrowDown", "bottom-left"],
    ["ArrowUp", "top-left"],
  ]) {
    await page.keyboard.press(key);
    const box = await assertCorner(
      page,
      standby,
      corner,
      `${stage} without a browser, ${key}`,
    );
    check(
      Math.abs(box.width - min - 80) <= 1,
      `${stage}: it changed its width without a browser`,
    );
  }
  await pressOption(page, "Computer");
  await visible(standby.preview);
  await rests(min + 80, "back on Computer");
  await assertViewOnly(standby.small, stage);
  const { box: spot } = await inside(
    "left inside the window",
    { x: width * 0.35, y: height * 0.55 },
    await emptySpot(standby, stage),
  );
  check(
    await standby.small.evaluate((element, first) => element === first, frame),
    `${stage}: moving, resizing, or switching replaced the window`,
  );
  await frame.dispose();
  return { standby, width: min + 80, spot };
}

/**
 * Under a resting mouse the small picture shows neither an expand icon nor
 * a tooltip, the browser's own (a `title` on it or around it) included.
 */
async function assertPlainPicture(page, viewer, stage) {
  await viewer.surface.hover();
  await sleep(1_000);
  check(
    await viewer.surface.evaluate(
      (element) =>
        element.closest("[title]") === null &&
        element.querySelector("svg, [title]") === null,
    ),
    `${stage}: the picture has a title or an icon`,
  );
  await countIs(
    `${stage}: tooltips over the picture`,
    page.getByRole("tooltip"),
    0,
  );
}

/** Presses the resize control and moves the mouse by `dx`, still held. */
async function pullPreview(page, viewer, dx, stage) {
  const grip = await boxOf(viewer.resize, `${stage}: the resize control`);
  const x = grip.x + grip.width / 2;
  const y = grip.y + grip.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + dx, y, { steps: 6 });
}

/** The smallest and largest width the resize control says it allows. */
async function previewBounds(viewer, stage) {
  const [min, max] = await Promise.all(
    ["aria-valuemin", "aria-valuemax"].map(async (name) =>
      Number(await viewer.resize.getAttribute(name)),
    ),
  );
  check(min > 0 && max > min, `${stage}: the resize control has no bounds`);
  return { min, max };
}

/**
 * Resizes the small viewer, live at the upper right of the wide window and
 * `initial` px wide: its free edge follows the mouse and the arrow keys on
 * either side of the window, Escape during a drag and a double click undo,
 * Home and End stop at its bounds, and the width outlasts the large view.
 * None of it expands the viewer or moves the edges it rests at. Leaves it as
 * it was.
 */
async function checkPreviewResize(page, viewer, initial, stage) {
  const rests = (width, what, corner = "top-right") =>
    assertPreviewFits(
      page,
      viewer,
      { width, ...cornerGaps(page, corner) },
      `${stage}, ${what}`,
    );
  const before = await rests(initial, "before resizing");
  await viewer.resize.focus();
  await page.keyboard.press("ArrowLeft");
  const wider = await rests(initial + 16, "ArrowLeft");
  check(
    Math.abs(wider.x + wider.width - before.x - before.width) <= 1,
    `${stage}: resizing moved the edge it rests on`,
  );
  await page.keyboard.press("ArrowRight");
  await rests(initial, "ArrowRight");
  const { min, max } = await previewBounds(viewer, stage);
  await page.keyboard.press("End");
  await rests(max, "End");
  await page.keyboard.press("Home");
  await rests(min, "Home");
  check(await focused(viewer.resize), `${stage}: resizing lost the focus`);

  await pullPreview(page, viewer, -80, stage);
  await page.mouse.up();
  await rests(min + 80, "dragged");
  await pullPreview(page, viewer, -40, stage);
  await rests(min + 120, "while dragged");
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await rests(min + 80, "a cancelled drag");
  await pullPreview(page, viewer, 200, stage);
  await page.mouse.up();
  await rests(min, "dragged past its bounds");
  await pullPreview(page, viewer, -80, stage);
  await page.mouse.up();
  await rests(min + 80, "dragged back");

  await viewer.expand.click();
  await visible(viewer.large);
  await countIs(`${stage}: resizing the large viewer`, viewer.resize, 0);
  await minimize(page, viewer);
  await rests(min + 80, "minimized");

  // On the other side its free edge, and so the direction, is the other one.
  await viewer.surface.focus();
  await page.keyboard.press("ArrowLeft");
  await rests(min + 80, "at the left", "top-left");
  await viewer.resize.focus();
  await page.keyboard.press("ArrowRight");
  await rests(min + 96, "ArrowRight at the left", "top-left");
  await pullPreview(page, viewer, 40, stage);
  await page.mouse.up();
  await rests(min + 136, "dragged at the left", "top-left");
  await viewer.surface.focus();
  await page.keyboard.press("ArrowRight");
  await rests(min + 136, "back at the right");
  await viewer.resize.dblclick();
  await rests(initial, "reset");
}

/**
 * The small viewer on a phone, below the chat's header: nearly as wide as the
 * screen, 12px clear on each side, and clear of that header, so Back to chats
 * stays usable; made smaller by hand, which leaves it room to go sideways,
 * and put back; within the screen also on its side, whatever was chosen, and
 * back in its place upright. Leaves it as it was.
 */
async function checkPhonePreview(page, viewer, stage) {
  const portrait = page.viewportSize() ?? NARROW;
  // The second is short and still under the 640px where phone widths end.
  const landscapes = [
    { width: portrait.height, height: portrait.width },
    { width: 568, height: 320 },
  ];
  const full = portrait.width - 24;
  const toChats = page.getByRole("button", {
    name: "Back to chats",
    exact: true,
  });
  const { y: top } = await restingBox(viewer.small, `${stage}: the viewer`);
  const rests = async (width, what) => {
    const box = await assertPreviewFits(
      page,
      viewer,
      { width, top },
      `${stage}, ${what}`,
    );
    check(
      (await uncovered(toChats)) && (await uncovered(screenButton(page))),
      `${stage}, ${what}: the small viewer covers the chat's header`,
    );
    return box;
  };
  const box = await rests(full, "by default");
  check(
    Math.abs(box.x - 12) <= 1,
    `${stage}: the small viewer is not 12px from the edge`,
  );
  const lies = async (what) => {
    for (const landscape of landscapes) {
      await page.setViewportSize(landscape);
      await assertPreviewFits(
        page,
        viewer,
        {},
        `${stage}, ${what} (${String(landscape.width)}px)`,
      );
    }
    await page.setViewportSize(portrait);
  };
  await lies("on its side");
  // A large phone or a small window is filled as well.
  await page.setViewportSize({ width: 600, height: portrait.height });
  await rests(576, "in a 600px wide window");
  await page.setViewportSize(portrait);
  await rests(full, "upright again");
  const { min } = await previewBounds(viewer, stage);
  await pullPreview(page, viewer, 60, stage);
  await page.mouse.up();
  await rests(full - 60, "dragged");
  await viewer.resize.press("Home");
  await rests(min, "Home");
  await lies("narrowest and on its side");
  await rests(min, "narrowest and upright again");
  // In the left half, its free edge is the right one.
  const home = await middleOf(viewer.surface, `${stage}: the picture`);
  const inside = `${stage}, narrowest and dropped inside`;
  const { x: left, y: down } = await dropPreview(
    page,
    viewer,
    { x: portrait.width * 0.35, y: portrait.height * 0.45 },
    inside,
  );
  await assertPreviewFits(
    page,
    viewer,
    { width: min, left, top: down },
    inside,
  );
  await viewer.resize.press("ArrowRight");
  await assertPreviewFits(
    page,
    viewer,
    { width: min + 16, left, top: down },
    `${inside}, ArrowRight`,
  );
  await viewer.resize.press("Home");
  await dropPreview(page, viewer, home, `${stage}, dragged back`);
  await rests(min, "dragged back");
  await viewer.resize.press("End");
  await rests(full, "End");
  await lies("widest and on its side");
  await rests(full, "widest and upright again");
  await viewer.resize.dblclick();
  await rests(full, "reset");
}

/**
 * The idle window on a phone, opened with the focus on Open: as wide and
 * as clear of the chat's header as the viewer will be, moved over the header
 * and off it again by a finger, and down to the lower edge of the screen,
 * resized, and within the screen also on its side. Leaves it as it was and
 * returns its box.
 */
async function checkPhoneStandby(page, standby, stage) {
  await until(`${stage}: focus on Open`, () => focused(standby.preview));
  const portrait = page.viewportSize() ?? NARROW;
  const full = portrait.width - 24;
  const toChats = page.getByRole("button", {
    name: "Back to chats",
    exact: true,
  });
  const rests = (what, place = {}) =>
    assertPreviewFits(
      page,
      standby,
      { width: full, ...place },
      `${stage}, ${what}`,
    );
  const clear = async (what) => {
    check(
      (await uncovered(toChats)) && (await uncovered(screenButton(page))),
      `${stage}, ${what}: it covers the chat's header`,
    );
  };
  const below = await rests("opened");
  check(
    Math.abs(below.x - 12) <= 1 && below.y > EDGE_GAP + 1,
    `${stage}: it is not 12px from the edge and below the header`,
  );
  await clear("opened");
  await assertStandbyFits(standby, stage);

  const finger = (top, what) =>
    fingerDrag(page, standby, standby.label, top, `${stage}, ${what}`);
  await finger(below.y - 60, "a finger up");
  await rests("moved up by a finger", { top: below.y - 60 });
  await countIs(`${stage}: Screen under it`, screenButton(page), 0);
  await finger(below.y, "a finger down");
  await rests("moved down by a finger", { top: below.y });
  await clear("moved down by a finger");
  await finger(portrait.height, "a finger to the lower edge");
  await assertAtBottom(
    page,
    standby,
    { width: full },
    `${stage}, moved to the lower edge by a finger`,
  );
  await clear("moved to the lower edge by a finger");
  await finger(below.y, "a finger back up");
  await rests("moved back up by a finger", { top: below.y });

  await standby.resize.press("Home");
  const { min } = await previewBounds(standby, stage);
  await rests("Home", { width: min });
  await assertStandbyFits(standby, `${stage}, narrowest`);
  await standby.resize.dblclick();
  await rests("reset", { top: below.y });

  for (const landscape of [
    { width: portrait.height, height: portrait.width },
    { width: 568, height: 320 },
  ]) {
    await page.setViewportSize(landscape);
    await rests(`on its side (${String(landscape.width)}px)`, { width: null });
  }
  await page.setViewportSize(portrait);
  await rests("upright again", { top: below.y });
  return below;
}

/**
 * On a phone the small viewer, at rest below the chat's header, stays where
 * it is dragged, over the header or further down, also through the large
 * view, and the arrow keys take it to the very top and bottom. Only over the
 * header does it cover that. Leaves it below the header.
 */
async function checkPhoneTop(page, viewer, stage) {
  const toChats = page.getByRole("button", {
    name: "Back to chats",
    exact: true,
  });
  const rests = (what, place = {}) =>
    assertPreviewFits(page, viewer, place, `${stage}, ${what}`);
  const below = await rests("before it was moved");
  check(
    below.y > EDGE_GAP + 1 && (await uncovered(toChats)),
    `${stage}: it covers the header before it was moved`,
  );
  await nudgePreview(page, viewer, -60, `${stage}, dragged up`);
  await rests("dragged up", { top: below.y - 60 });
  await countIs(`${stage}: Screen under it`, screenButton(page), 0);
  await assertZoomKeepsPlace(page, viewer, `${stage}, dragged up`);
  await nudgePreview(page, viewer, 60, `${stage}, dragged back down`);
  await rests("dragged back down", { top: below.y });
  check(
    (await uncovered(toChats)) && (await uncovered(screenButton(page))),
    `${stage}: the chat's header is covered after a drag down`,
  );
  const { height } = page.viewportSize() ?? NARROW;
  const middle = await nudgePreview(
    page,
    viewer,
    Math.round(height * 0.25),
    `${stage}, dragged to the middle`,
  );
  await rests("dragged to the middle", { top: middle.y });
  await assertZoomKeepsPlace(page, viewer, `${stage}, in the middle`);

  await viewer.surface.focus();
  await page.keyboard.press("ArrowUp");
  await rests("ArrowUp", { top: EDGE_GAP });
  await page.keyboard.press("ArrowDown");
  await assertAtBottom(page, viewer, {}, `${stage}, ArrowDown`);
  check(
    await uncovered(toChats),
    `${stage}: Back to chats is covered from the lower edge`,
  );
  await page.keyboard.press("ArrowUp");
  await rests("ArrowUp from below", { top: EDGE_GAP });
  check(await focused(viewer.surface), `${stage}: the arrow keys lost focus`);
  await nudgePreview(page, viewer, below.y - EDGE_GAP, stage);
  await rests("left below the header", { top: below.y });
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
 * Presses the middle of `picture` with the mouse, once it stopped growing:
 * while view-only it is inert, so whatever takes the press there gets it,
 * not the canvas.
 */
async function pressPicture(page, picture) {
  const box = await restingBox(picture, "the viewer's picture");
  check(box !== null, "the viewer's picture has no box");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
}

/**
 * The viewer sends the node nothing more after `how`, neither typing nor the
 * mouse moving over the picture. What was sent before that may still arrive.
 */
async function assertInputEnded(page, viewer, stats, how, stage) {
  await sleep(500);
  const ended = { pointer: stats.pointerEvents, keys: stats.keyEvents };
  await page.keyboard.press("c");
  const over = await middleOf(viewer.picture, `${stage}: the picture`);
  await page.mouse.move(over.x, over.y);
  await page.mouse.move(over.x + 20, over.y + 20, { steps: 4 });
  await sleep(500);
  check(
    stats.pointerEvents === ended.pointer && stats.keyEvents === ended.keys,
    `${stage}: the viewer sent input after ${how}`,
  );
}

/**
 * The small viewer, live on the wide window and `initial` px wide, stays
 * wherever it is let go: inside the window, through the large view, and in a
 * window that gets lower, and at the very bottom, over the message field
 * `rest`, where it is resized from the edge it rests at. The arrow keys then
 * take it back to the upper right, where it is left.
 */
async function checkFreePlace(page, viewer, initial, rest, shots, stage) {
  const { width, height } = page.viewportSize() ?? DESKTOP;
  const inside = `${stage}, dropped inside`;
  const { x: left, y: top } = await dropPreview(
    page,
    viewer,
    { x: width * 0.3, y: height * 0.42 },
    inside,
  );
  const place = { width: initial, left, top };
  await assertPreviewFits(page, viewer, place, inside);
  await assertZoomKeepsPlace(page, viewer, inside);
  await page.setViewportSize({ width, height: 420 });
  await assertPreviewFits(
    page,
    viewer,
    { left, bottom: EDGE_GAP },
    `${inside} of a lower window`,
  );
  await page.setViewportSize({ width, height });
  await assertPreviewFits(page, viewer, place, `${inside}, high again`);

  const bottom = `${stage}, dropped at the bottom`;
  const low = await dropPreview(
    page,
    viewer,
    { x: width * 0.45, y: height - 1 },
    bottom,
  );
  const lies = (what, wide = initial) =>
    assertAtBottom(page, viewer, { width: wide, left: low.x }, what);
  await lies(bottom);
  check(
    low.y + low.height > rest.y &&
      low.x < rest.x + rest.width &&
      low.x + low.width > rest.x,
    `${bottom}: it stops above the message field`,
  );
  await assertFieldStays(page, rest, bottom);
  await screenshot(page, shots, "screen-bottom");
  await assertZoomKeepsPlace(page, viewer, bottom);
  await viewer.resize.focus();
  await page.keyboard.press("ArrowRight");
  await lies(`${bottom}, ArrowRight on its edge`, initial + 16);
  await page.keyboard.press("End");
  await lies(
    `${bottom}, End on its edge`,
    (await previewBounds(viewer, bottom)).max,
  );
  await viewer.resize.dblclick();
  await lies(`${bottom}, reset`);

  // An arrow key takes it to the edge on that side and keeps the rest.
  await viewer.surface.focus();
  for (const [key, gaps] of [
    ["ArrowUp", { left: low.x, top: EDGE_GAP }],
    ["ArrowRight", cornerGaps(page, "top-right")],
    ["ArrowDown", cornerGaps(page, "bottom-right")],
    ["ArrowUp", cornerGaps(page, "top-right")],
  ]) {
    await page.keyboard.press(key);
    await assertRests(page, viewer, gaps, `${stage}, ${key}`);
    check(await focused(viewer.surface), `${stage}: ${key} lost the focus`);
  }
}

/**
 * The live screen of the node beside the wide chat, through the engine and
 * node to the mock VNC server: Screen floats an idle window, moved and
 * resized before Open connects it in place. The small view-only
 * picture, back at the very top right, moves nothing in the chat and leaves
 * its message field usable; it starts pinned, which Pin screen switches, and
 * Screen makes it large and pinned, then small again. It can be dragged
 * anywhere, moved with the arrow keys, and
 * resized. A press on the picture, by key or click, shows the same session
 * large, beside the chat. Only that offers Take over; Escape then belongs to
 * the node, and Shift+Escape or Exit takeover ends the input.
 * Stop preview goes back to the idle window in place, whose Open connects
 * again, and Close screen closes it, with focus back on Screen. Both sizes
 * pass axe, neither has an option to turn on, and nothing of the preview
 * shows in the chat.
 */
async function checkScreen(page, rfb, shots) {
  const stage = "the screen viewer";
  const { stats } = rfb;
  const opened = stats.connections;
  const rest = await boxOf(messageField(page), "the message field");
  const {
    standby,
    width: chosen,
    spot,
  } = await withoutConnecting(page, rfb, `${stage} before Open`, () =>
    checkStandby(page, shots, `${stage} before Open`),
  );
  const viewer = await connectPreview(page, standby, stage);
  await visible(viewer.live);
  await assertPreviewFits(
    page,
    viewer,
    { width: chosen, left: spot.x, top: spot.y },
    `${stage}, live where it was idle`,
  );
  // To the very corner and how wide it starts, which the rest goes on from.
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowUp");
  await assertCorner(page, viewer, "top-right", `${stage}, moved back`);
  await viewer.resize.dblclick();
  const { picture } = viewer;
  await assertPicture(picture, stage);
  const box = await assertPreviewFits(
    page,
    viewer,
    { width: CARD_WIDTH, ...cornerGaps(page, "top-right") },
    stage,
  );
  // It lies over Screen, which shows no sliver beside it and takes no focus.
  await countIs(`${stage}: Screen under it`, screenButton(page), 0);
  await assertFieldStays(page, rest, stage);
  // Live, it still has nothing to take control with.
  await assertViewOnly(viewer.small, `${stage}, live`);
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
  await assertPlainPicture(page, viewer, stage);
  await axe(page, `${stage} (small)`);
  await screenshot(page, shots, "screen-small");

  // A drag of the picture moves it without expanding it, off the header.
  const { width, height } = page.viewportSize() ?? DESKTOP;
  await dropPreview(
    page,
    viewer,
    { x: width * 0.2, y: height * 0.6 },
    `${stage}, dragged`,
  );

  const pinned = async (on) =>
    (await pinnedInMenu(page)) === on &&
    (await screenButton(page).getAttribute("aria-pressed")) === String(on);
  check(await pinned(true), `${stage}: a preview does not start pinned`);
  await pressOption(page, "Pin screen");
  await until(`${stage}: unpinned from its menu`, () => pinned(false));
  check(await viewer.small.isVisible(), `${stage}: unpinning it closed it`);
  // Screen brings it forward, large and pinned, and then makes it small.
  // Left pinned: unpinned, it would close by itself during what follows.
  const { connections } = stats;
  await screenButton(page).click();
  await visible(viewer.large);
  await screenButton(page).click();
  await visible(viewer.small);
  await until(`${stage}: pinned from Screen`, () => pinned(true));
  check(
    stats.connections === connections,
    `${stage}: Screen connected it again`,
  );

  await checkFreePlace(page, viewer, box.width, rest, shots, stage);
  await checkPreviewResize(page, viewer, box.width, `${stage} resized`);

  await viewer.surface.focus();
  await page.keyboard.press("Enter");
  await visible(viewer.large);
  await until(`${stage}: focus on the large viewer`, () =>
    focused(viewer.large),
  );
  await visible(viewer.live);
  await visible(viewer.takeOver);
  await assertNoOptions(viewer.large, `${stage} (large)`);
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
  await until(`${stage}: focus on the picture after Escape`, () =>
    focused(viewer.surface),
  );
  await assertViewOnly(viewer.small, `${stage}, made small again`);
  await assertInputEnded(page, viewer, stats, "Escape", stage);
  check(
    stats.pointerEvents === 0 && stats.keyEvents === 0,
    `${stage}: the viewer made small again is in control`,
  );

  await viewer.expand.click();
  await visible(viewer.large);
  await viewer.takeOver.click();
  await visible(viewer.exitTakeover);
  // Take over alone sends the keyboard there, before any press on it.
  const { keyEvents } = stats;
  await page.keyboard.press("a");
  await until("a key pressed and released on the mock screen", () =>
    Promise.resolve(stats.keyEvents === keyEvents + 2),
  );
  const pressed = stats.pointerPresses;
  await pressPicture(page, picture);
  await until("takeover pointer input on the mock screen", () =>
    Promise.resolve(stats.pointerPresses > pressed),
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
  await assertInputEnded(page, viewer, stats, "Exit takeover", stage);
  await minimize(page, viewer);
  await until(`${stage}: focus on the picture after Minimize`, () =>
    focused(viewer.surface),
  );
  await assertCorner(page, viewer, "top-right", `${stage}, minimized`);
  await assertViewOnly(viewer.small, `${stage}, minimized after a takeover`);
  await assertInputEnded(page, viewer, stats, "Minimize screen", stage);
  check(
    await pinnedInMenu(page),
    `${stage}: taking over or minimizing unpinned it`,
  );
  check(
    stats.connections === opened + 1,
    `${stage}: resizing or taking over opened another session`,
  );

  // Moved first, so that going back to where it starts would show, or any
  // room kept free below it.
  const low = await dropPreview(
    page,
    viewer,
    { x: width * 0.7, y: height - 1 },
    `${stage}, before stopping`,
  );
  const place = { width: low.width, left: low.x };
  const again = await withoutConnecting(page, rfb, `${stage}, stopped`, () =>
    stopPreview(page, viewer, rfb, stage),
  );
  await assertAtBottom(page, again, place, `${stage}, stopped`);
  await connectPreview(page, again, `${stage}, previewed again`);
  await visible(viewer.live);
  await assertAtBottom(page, viewer, place, `${stage}, previewed again`);
  await assertPicture(picture, `${stage}, previewed again`);
  check(
    stats.connections === opened + 2,
    `${stage}: Open after Stop preview did not open one session`,
  );
  await viewer.close.click();
  await assertScreenClosed(page, rfb, stage);
  await until(`${stage}: focus on Screen after Close screen`, () =>
    focused(screenButton(page)),
  );
  check(
    (await screenButton(page).getAttribute("aria-expanded")) === "false" &&
      (await screenButton(page).getAttribute("aria-pressed")) === "false" &&
      (await page
        .getByRole("group", { name: "Screen", exact: true })
        .count()) === 0,
    `${stage}: Close screen left Screen open or pinned`,
  );
  await assertFieldStays(page, rest, `${stage}, closed`);
  await assertNoScreenshots(page, "device 1", stage);
  check(stats.failure === null, `mock VNC: ${String(stats.failure)}`);
  check(stats.frames > 0, "the viewer requested no framebuffer");
}

/**
 * Two devices on one screen: while the first views the node, the second is
 * told so quietly, without an alert, and does not try again by itself nor
 * disturb the first. Once the first closes, Reconnect shows the screen on
 * the second, whose viewer is left open.
 */
async function checkBusyScreen(page, secondPage, rfb) {
  const stage = "a screen in use";
  const first = await startPreview(page, `${stage} (device 1)`);
  await visible(first.live);
  // Closed at the lower edge before, it opens where it starts.
  await assertRests(page, first, startGaps(page), `${stage} (device 1)`);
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
  await first.close.click();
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
 * chat's row opens it by keyboard with focus on Back to chats; the header holds
 * Screen beside Back to chats, both in view on one row, and no AI switch.
 * Screen floats its idle window over the chat, which stays shown, and Close
 * screen returns the focus. Moved up over the header before Open, it
 * stays there with a live picture of the node, nearly as
 * wide as the phone, which can be made smaller;
 * Expand screen fills the phone with it, and Chat puts it back; it can be moved up over the header, off it again, and down to the
 * lower edge.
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
  const row = openChatRow(page);
  await row.press("Enter");
  const chat = await visible(conversation(page));
  const label = (await chat.getAttribute("aria-label")) ?? "";
  const bot = label.replace(/^Conversation with /, "");
  const header = page.getByRole("region", { name: chatName(bot) });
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

  const idle = `${stage} before Open`;
  const standby = screenStandby(page);
  const below = await withoutConnecting(page, rfb, idle, async () => {
    await openScreen(page, idle);
    await visible(standby.preview, NODE_TIMEOUT_MS);
    return checkPhoneStandby(page, standby, idle);
  });
  await looked("Screen", "");
  check(
    (await chat.isVisible()) &&
      (await page
        .getByRole("button", { name: "Back to chat", exact: true })
        .count()) === 0,
    `${stage}: Screen left the chat`,
  );
  await standby.close.click();
  await gone(standby.small);
  await until(`${stage}: focus back on Screen`, () => focused(opener));

  await openScreen(page, stage);
  await visible(standby.preview);
  await standby.surface.focus();
  await page.keyboard.press("ArrowUp");
  const raised = { top: EDGE_GAP };
  await assertPreviewFits(page, standby, raised, `${idle}, ArrowUp`);
  const viewer = await connectPreview(page, standby, stage);
  await visible(viewer.live);
  await assertPreviewFits(
    page,
    viewer,
    raised,
    `${stage}, live over the header`,
  );
  await nudgePreview(page, viewer, below.y - EDGE_GAP, stage);
  await checkPhonePreview(page, viewer, `${stage} small viewer`);
  await looked("small viewer", "-small");
  const { width, height } = page.viewportSize() ?? NARROW;
  await viewer.expand.click();
  await visible(viewer.large);
  // It zooms open to a stage as large as the screen, at most 8px clear, whose
  // picture has the full width and at least the height that 16:9 needs.
  const large = await restingBox(viewer.large, `${stage}: the large viewer`);
  check(
    large.x <= 9 &&
      large.y <= 9 &&
      large.x + large.width >= width - 9 &&
      large.y + large.height >= height - 9,
    `${stage}: the expanded viewer does not fill the screen`,
  );
  const shown = await boxOf(viewer.picture, `${stage}: the large picture`);
  check(
    shown.width >= width - 17 && shown.height >= (shown.width * 9) / 16 - 1,
    `${stage}: the large picture is ${String(shown.width)}x${String(shown.height)}px`,
  );
  await assertNoOptions(viewer.large, `${stage}: the large viewer`);
  await inView(page, `${stage} large viewer`, {
    Chat: viewer.toChat,
    "Take over": viewer.takeOver,
    "the status": screenOptions(page),
  });
  await looked("large viewer", "-large");
  await minimize(page, viewer);
  await until(`${stage}: focus on the picture after Minimize`, () =>
    focused(viewer.surface),
  );
  await checkPhoneTop(page, viewer, `${stage} small viewer`);

  await toChats.click();
  await until(`${stage}: focus back on the chat's row`, () => focused(row));
  await assertScreenClosed(page, rfb, `${stage}: leaving the chat`);

  await row.click();
  check(
    (await (await visible(conversation(page))).getAttribute("aria-label")) ===
      label && (await field.inputValue()) === draft,
    `${stage}: the chat or its draft was lost on the way to Screen and back`,
  );
  await until(`${stage}: focus on the draft after a click`, () =>
    focused(field),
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
 * again, then opens Nodes from the badge in the Settings list and
 * approves it.
 */
async function checkPendingNarrow(page, shots) {
  const stage = "a pending node (narrow)";
  const settings = await openSettings(page);
  const entry = nodeEntry(await settings.show("Nodes"));
  const details = await openNodeDialog(page, entry, "Details", stage);
  const withdraw = details.dialog.getByRole("button", {
    name: "Withdraw",
    exact: true,
  });
  await withdraw.click();
  const confirm = page.getByRole("dialog", {
    name: "Withdraw every scope?",
    exact: true,
  });
  await confirm
    .getByRole("button", { name: "Withdraw scopes", exact: true })
    .click();
  // The details stay, with nothing left to withdraw.
  await gone(confirm, NODE_TIMEOUT_MS);
  await gone(withdraw);
  await visible(
    details.dialog.getByRole("button", { name: "Revoke", exact: true }),
  );
  await details.dialog
    .getByRole("button", { name: "Close", exact: true })
    .click();
  await nodeDialogClosed(details, stage);
  await visible(
    entry.getByText("Pending approval", { exact: true }),
    NODE_TIMEOUT_MS,
  );
  await settings.close();
  const button = appControls(page).getByRole("button", {
    name: "Settings",
    exact: true,
  });
  // Beside the button, whose name is Settings alone.
  const count = button.locator("..").getByText("1", { exact: true });
  await visible(count, NODE_TIMEOUT_MS);
  await button.click();
  const pending = await visible(
    settingsSurface(page).getByRole("button", {
      name: "1 pending node",
      exact: true,
    }),
  );
  await pending.click();
  const {
    dialog,
    shown: nodes,
    close,
  } = await settingsAt(page, "Nodes", stage);
  await animationsEnded(dialog, stage);
  await assertNoHorizontalOverflow(page, stage);
  await assertDialogFits(dialog, stage);
  await axe(page, stage);
  await screenshot(page, shots, "nodes-pending-narrow");
  await approveNode(page, nodes, stage, shots, "node-review-narrow");
  await close();
  // Escape restores the tab button that opened this Settings screen.
  await until(`${stage}: focus on Settings after closing its screen`, () =>
    focused(button),
  );
  await visible(openChatRow(page));
  await gone(count);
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
  const nodes = await settings.show("Nodes");
  const entry = await visible(nodeEntry(nodes));
  const details = await openNodeDialog(
    page,
    entry,
    "Details",
    "revoking the node",
  );
  const revoke = details.dialog.getByRole("button", {
    name: "Revoke",
    exact: true,
  });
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
  await gone(confirm);
  // The details leave with the node. While they are open, the list under
  // them has no role.
  await gone(details.dialog, NODE_TIMEOUT_MS);
  await visible(nodes);
  await gone(entry, NODE_TIMEOUT_MS);
  await until(
    "the engine to list the revoked node no more",
    async () => !(await listed()),
  );
  await settings.close();
  const standby = await openScreen(page, "without a node");
  await visible(standby.small.getByText("No nodes yet", { exact: true }));
  check(
    (await standby.preview.count()) === 0,
    "Screen offers a preview without a node",
  );
  await standby.surface.focus();
  await page.keyboard.press("ArrowDown");
  await assertCorner(page, standby, "bottom-right", "without a node");
  await page.keyboard.press("Escape");
  await gone(standby.small);
  await until("focus back on Screen without a node", () =>
    focused(screenButton(page)),
  );
  await assertScreenClosed(page, rfb, "without a node");
  log("the node was revoked in Settings and its screen is gone");
}

function signInPage(page) {
  return page.getByRole("heading", { name: "Sign in to Croffle", exact: true });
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
  await openChatRow(page).click();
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
  if ((await dialog.getAttribute("role")) === "region") {
    await animationsEnded(dialog, stage);
    return;
  }
  const overlay = await dialog.evaluate(
    (element) => element.closest('[data-slot="dialog-overlay"]') !== null,
  );
  check(overlay, `${stage}: the dialog has no overlay`);
  await animationsEnded(
    dialog.locator('xpath=ancestor::*[@data-slot="dialog-overlay"][1]'),
    stage,
  );
}

/**
 * Neither the dialog nor its scrolling overlay scrolls sideways. The Settings
 * tab cannot scroll at all, and a phone keeps its page moved off to the side
 * while the list shows: there each pane has to fit, wherever it is moved to.
 */
async function assertDialogFits(dialog, stage) {
  const overflow = await dialog.evaluate((element) => {
    const scrim = element.closest('[data-slot="dialog-overlay"]');
    const clips =
      globalThis.getComputedStyle(element).overflowX === "clip" &&
      element.children.length > 0;
    const width = clips
      ? Math.max(
          ...Array.from(
            element.children,
            (pane) => pane.offsetLeft + pane.scrollWidth,
          ),
        )
      : element.scrollWidth;
    return Math.max(
      width - element.clientWidth,
      scrim === null ? 0 : scrim.scrollWidth - scrim.clientWidth,
    );
  });
  check(
    overflow <= 0,
    `${stage}: the dialog scrolls sideways by ${String(overflow)}px`,
  );
}

/** The Settings entries other than the individual bots. */
const SETTINGS_SECTIONS = [
  "General",
  "Notifications",
  "Shortcuts",
  "Archived chats",
  "Hidden chats",
  "Bot settings",
  "Skill management",
  "AI Accounts",
  "Usage",
  "Schedules",
  "Integrations",
  "Nodes",
  "Devices",
  "Issued links",
  "Channels",
  "Vault",
  "Members",
  "Federation",
];
/** Below this width Settings shows its section list and one page in turn. */
const SETTINGS_SPLIT_WIDTH = 768;

/** Settings is a non-modal region at every viewport size. */
function settingsSurface(page) {
  return page.getByRole("region", { name: "Settings", exact: true });
}

async function visibleSettings(page) {
  const surface = await visible(settingsSurface(page));
  const mobile = (page.viewportSize() ?? DESKTOP).width < 1024;
  await countIs(
    "Settings dialogs",
    page.getByRole("dialog", { name: "Settings", exact: true }),
    0,
  );
  if (mobile) {
    await countIs(
      "Close on the Settings tab",
      surface.getByRole("button", { name: "Close", exact: true }),
      0,
    );
  }
  return surface;
}

async function settingsTab(page) {
  const main = await visible(
    page.getByRole("navigation", { name: "Main", exact: true }),
  );
  const current = await visible(main.locator('[aria-current="page"]'));
  check(
    (await current.getAttribute("aria-label")) === "Settings",
    "Settings is not the current tab",
  );
  await inView(page, "Settings", { "the bottom bar": main });
  return main;
}

/**
 * The entry of the only node on the Nodes page `nodes`. Its name is the host
 * name of the machine once the node connected, so it is found by its place.
 */
function nodeEntry(nodes) {
  return nodes
    .getByRole("list", {
      name: /^(?:Pending approval|Connected computers)$/u,
    })
    .first()
    .getByRole("listitem");
}

/** The title of the dialog each button of a node's entry opens. */
const NODE_DIALOGS = {
  Details: "Details",
  "Edit access": "Edit access",
  Review: "Review access",
};

/**
 * Opens a dialog of the node in `entry` with its `button`, from the keyboard
 * with `keyboard`. Returns the `dialog`, a sheet on a narrow screen, and its
 * `opener`.
 */
async function openNodeDialog(
  page,
  entry,
  button,
  stage,
  { keyboard = false } = {},
) {
  const disclosure = entry.getByRole("button", { expanded: false });
  if ((await disclosure.count()) > 0) await disclosure.click();
  const opener = await visible(
    entry.getByRole("button", { name: button, exact: true }),
  );
  if (keyboard) {
    await opener.focus();
    await page.keyboard.press("Enter");
  } else {
    await opener.click();
  }
  const dialog = await visible(
    page.getByRole("dialog", {
      name: new RegExp(`^${NODE_DIALOGS[button]} · `, "u"),
    }),
  );
  await settled(dialog, `${stage}: ${button}`);
  return { dialog, opener };
}

/** A node's dialog closed alone, leaving Settings with its button focused. */
async function nodeDialogClosed({ dialog, opener }, stage) {
  await gone(dialog);
  await until(`${stage}: focus back on the node's button`, () =>
    focused(opener),
  );
}

/** The badge beside Settings, there only while a node waits for approval. */
function pendingBadge(page) {
  return appControls(page).getByRole("button", {
    name: /^\d+ pending nodes?$/,
  });
}

/**
 * Settings opened straight on the page `title`, a section or a bot, from
 * elsewhere in the app: a wide screen marks its entry in the section list,
 * a narrow one shows the page alone, where Back to settings leads to the
 * list. Returns the dialog, that page as `shown`, and `close`.
 */
async function settingsAt(page, title, stage) {
  const dialog = await visibleSettings(page);
  const shown = await visible(
    dialog.getByRole("region", { name: title, exact: true }),
  );
  const narrow =
    (page.viewportSize()?.width ?? DESKTOP.width) < SETTINGS_SPLIT_WIDTH;
  await countIs(
    `${stage}: Back to settings`,
    dialog.getByRole("button", { name: "Back to settings", exact: true }),
    narrow ? 1 : 0,
  );
  if (narrow) {
    await countIs(
      `${stage}: bottom bar on a detail page`,
      appControls(page),
      0,
    );
  } else {
    check(
      (await dialog
        .getByRole("navigation", { name: "Settings sections", exact: true })
        .getByRole("button", { name: new RegExp(`^${title}\\b`, "u") })
        .getAttribute("aria-current")) === "page",
      `${stage}: the Settings list does not mark ${title} as shown`,
    );
  }
  return {
    dialog,
    shown,
    async close() {
      if (narrow) {
        await dialog
          .getByRole("button", { name: "Back to settings", exact: true })
          .click();
        await settingsTab(page);
        await page.keyboard.press("Escape");
      } else {
        await dialog
          .getByRole("button", { name: "Close", exact: true })
          .click();
      }
      await gone(dialog);
    },
  };
}

/**
 * Opens Settings from the desktop badge of the one pending node: straight
 * on Nodes. The Settings button beside it keeps its name.
 * Returns the dialog, its Nodes page, and `close`.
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
  const { dialog, shown, close } = await settingsAt(page, "Nodes", stage);
  return { dialog, nodes: shown, close };
}

/**
 * Approves the pending node on the Nodes page `nodes` from its review, saved
 * as the screenshot `shot`, with what it starts with, every scope and every
 * bot, and waits until it is approved, shows just that, and the badge is
 * gone. Its entry offers the review but no approval.
 */
async function approveNode(page, nodes, stage, shots, shot) {
  const entry = nodeEntry(nodes);
  await visible(entry.getByText("Pending approval", { exact: true }));
  await visible(
    entry.getByRole("button", {
      name: /Pending approval/u,
    }),
  );
  check(
    (await entry.getByRole("button", { name: "Approve node" }).count()) === 0,
    `${stage}: the node list approves without a review`,
  );
  const { dialog } = await openNodeDialog(page, entry, "Review", stage);
  await assertNoHorizontalOverflow(page, `${stage}: the review`);
  await assertDialogFits(dialog, `${stage}: the review`);
  await axe(page, `${stage}: the review`);
  await screenshot(page, shots, shot);
  const scopes = ["Shell", "Files", "Screen", "Browser", "MCP"];
  for (const scope of scopes) {
    check(
      await dialog.getByRole("checkbox", { name: scope }).isChecked(),
      `scope ${scope} is not preselected`,
    );
  }
  check(
    await dialog
      .getByRole("group", { name: "Bot access", exact: true })
      .getByRole("checkbox", { name: "All", exact: true })
      .isChecked(),
    "a new node does not start with every bot",
  );
  await dialog.getByRole("button", { name: "Approve node" }).click();
  // Only the engine's own report of the grant closes the review.
  await gone(dialog, NODE_TIMEOUT_MS);
  await visible(entry.getByText("Approved", { exact: true }));
  await axe(page, `${stage}: the approved node`);
  await until(`${stage}: focus on Edit access after approving`, () =>
    focused(entry.getByRole("button", { name: "Edit access", exact: true })),
  );
  const allowed = entry.getByRole("group", {
    name: "Allowed scopes",
    exact: true,
  });
  for (const scope of scopes) {
    await visible(allowed.getByText(scope, { exact: true }));
  }
  await visible(
    entry
      .getByRole("group", { name: "Allowed bots", exact: true })
      .getByText("All bots, including new ones", { exact: true }),
  );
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

/**
 * Opens Settings from the app controls. A wide screen shows General
 * next to the section list; a narrow one shows the list alone, with no
 * entry marked as shown. A bot opens from the list on the Bot settings page,
 * with the keyboard on a narrow screen. Going back from any page must restore
 * focus to its entry, and from a bot's page to the bot in that list.
 */
async function openSettings(page) {
  await appControls(page)
    .getByRole("button", { name: "Settings", exact: true })
    .click();
  const dialog = await visibleSettings(page);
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
  const BOTS = "Bot settings";
  const bots = region(BOTS).getByRole("list", { name: "Bots", exact: true });
  const botEntry = (name) => bots.getByRole("button", { name, exact: true });
  const allBots = dialog.getByRole("button", { name: "All bots", exact: true });
  /** The page shown, a section or a bot, or null for the narrow list. */
  let shown = null;
  /** Whether `shown` is a bot's page. */
  let shownBot = false;
  /** A bot's page leads to the list of bots, that and others to Settings. */
  const backs = async (stage) => {
    await countIs(`${stage}: All bots`, allBots, shownBot ? 1 : 0);
    await countIs(
      `${stage}: Back to settings`,
      dialog.getByRole("button", { name: "Back to settings", exact: true }),
      narrow && !shownBot ? 1 : 0,
    );
  };
  /** Goes back from the bot's page shown to the list of bots. */
  const toBots = async () => {
    await backs(`${shown}'s page`);
    await allBots.click();
    await gone(region(shown));
    const left = await visible(botEntry(shown));
    await until(`All bots returning focus to ${shown}`, () => focused(left));
    shown = BOTS;
    shownBot = false;
  };
  /** Goes back from the page shown to the narrow list. */
  const back = async () => {
    if (shownBot) await toBots();
    await backs(`the narrow page ${shown}`);
    await dialog
      .getByRole("button", { name: "Back to settings", exact: true })
      .click();
    await region(shown).waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
    const left = await visible(entry(shown));
    check(
      await focused(left),
      `Back to settings did not return focus to ${shown}`,
    );
    shown = null;
  };
  /** Shows the narrow list, if a page is shown on a narrow screen. */
  const toList = async () => {
    if (narrow && shown !== null) {
      await back();
    }
  };
  if (narrow) {
    await settingsTab(page);
    await countIs("chat list behind Settings", chatList(page), 0);
    await visible(
      dialog.getByRole("heading", { name: "Settings", exact: true }),
    );
    for (const title of SETTINGS_SECTIONS) {
      check(
        (await (await visible(entry(title))).getAttribute("aria-current")) ===
          null,
        `the narrow Settings list marks ${title} as shown`,
      );
    }
  } else {
    await visible(region("General"));
    check(
      (await entry("General").getAttribute("aria-current")) === "page",
      "Settings does not open at General",
    );
    shown = "General";
  }
  return {
    dialog,
    narrow,
    toList,
    /** Shows the section page `title` and returns it. */
    async show(title) {
      if (shown === title && !shownBot) {
        return region(title);
      }
      await toList();
      await entry(title).click();
      const shownPage = await visible(region(title));
      if (narrow) {
        await countIs(`bottom bar on ${title}`, appControls(page), 0);
      } else {
        check(
          (await entry(title).getAttribute("aria-current")) === "page",
          `the Settings list does not mark ${title} as shown`,
        );
      }
      shown = title;
      shownBot = false;
      return shownPage;
    },
    /** Opens a bot from the list on the Bot settings page. */
    async bot(name) {
      if (shown === name && shownBot) return region(name);
      if (shownBot) {
        await toBots();
      } else if (shown !== BOTS && !narrow) {
        await entry(BOTS).click();
      } else if (shown !== BOTS) {
        await toList();
        await entry(BOTS).focus();
        await page.keyboard.press("ArrowDown");
        check(
          await focused(entry("Skill management")),
          "ArrowDown from Bot settings does not reach Skill management",
        );
        await page.keyboard.press("ArrowUp");
        await page.keyboard.press("Enter");
      }
      const listed = await visible(botEntry(name));
      if (narrow) {
        await listed.focus();
        await page.keyboard.press("Enter");
      } else {
        await listed.click();
      }
      const botPage = await visible(region(name));
      shown = name;
      shownBot = true;
      await backs(`${name}'s page`);
      if (narrow) {
        await nav.waitFor({ state: "hidden", timeout: STEP_TIMEOUT_MS });
      } else {
        check(
          (await entry(BOTS).getAttribute("aria-current")) === "page",
          "Settings does not mark Bot settings as shown",
        );
      }
      return botPage;
    },
    /** The Bot settings page lists exactly the bots `names`. */
    async assertBots(names, stage) {
      await this.show(BOTS);
      for (const name of names) await visible(botEntry(name));
      await countIs(
        `${stage}: the bots listed`,
        bots.getByRole("listitem"),
        names.length,
      );
    },
    /** Clearing search keeps the found bot's page, marked on desktop. */
    async assertFound(stage, name = LEAD) {
      await visible(region(name));
      await visible(allBots);
      if (!narrow) {
        check(
          (await entry(BOTS).getAttribute("aria-current")) === "page",
          `${stage}: Bot settings is not marked as shown`,
        );
      }
    },
    async close() {
      if (narrow) {
        await toList();
        const main = await settingsTab(page);
        await main.getByRole("button", { name: "Chats", exact: true }).click();
      } else {
        await dialog
          .getByRole("button", { name: "Close", exact: true })
          .click();
      }
      await gone(dialog);
    },
  };
}

/**
 * The tabs of a bot's page, in order, each with a section it always shows
 * and no other tab does.
 */
const BOT_TABS = Object.freeze([
  { name: "General", section: "Model order" },
  { name: "Access", section: "Approvals" },
  { name: "Channels", section: "Channel permissions" },
  { name: "Apps", section: "Connected apps" },
]);

/** The tab `name` of a bot's page. */
function botTab(bot, name) {
  return bot
    .getByRole("tablist", { name: "Bot settings", exact: true })
    .getByRole("tab", { name, exact: true });
}

/** Of the tabs of a bot's page, only `name` is chosen and shows its part. */
async function assertBotTab(bot, name, stage) {
  await until(
    `${stage}: the tab ${name}`,
    async () =>
      (await botTab(bot, name).getAttribute("aria-selected")) === "true",
  );
  for (const tab of BOT_TABS) {
    const section = bot.getByRole("region", { name: tab.section, exact: true });
    if (tab.name === name) {
      await visible(section);
    } else {
      check(
        (await botTab(bot, tab.name).getAttribute("aria-selected")) ===
          "false" && (await section.count()) === 0,
        `${stage}: the tab ${tab.name} shows besides ${name}`,
      );
    }
  }
}

/** Shows the tab `name` of a bot's page, unless it is shown already. */
async function showBotTab(bot, name, stage) {
  const tab = await visible(botTab(bot, name));
  if ((await tab.getAttribute("aria-selected")) !== "true") {
    await tab.click();
  }
  await assertBotTab(bot, name, stage);
}

/**
 * The page of the bot `name`, opened from Bot settings on its tab General,
 * once its choices are loaded: "Model order" and "Automatic learning" are
 * shown, with no archived chats and no switch to another bot.
 */
async function botPage(settings, name = LEAD) {
  const bot = await settings.bot(name);
  await countIs(
    `the tabs of ${name}'s page`,
    bot
      .getByRole("tablist", { name: "Bot settings", exact: true })
      .getByRole("tab"),
    BOT_TABS.length,
  );
  await assertBotTab(bot, "General", `${name}'s page`);
  await visible(bot.getByRole("heading", { name: "Model order", exact: true }));
  await visible(learningOf(bot).memories);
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

/** The fields of Helper model; `model` shows with an account only. */
function helperFields(helper) {
  const field = (name) => helper.getByRole("combobox", { name, exact: true });
  return { account: field("Account"), model: field("Model") };
}

/** The approval kinds of a bot's Approvals, in order, as labelled there. */
const APPROVAL_KINDS = Object.freeze([
  "Commands and files",
  "MCP tools",
  "MCP setup",
  "Computer use",
  "Channel messages",
  "SOUL changes",
  "Skills",
  "Schedules",
  "Bot handoffs",
  "Croffle settings",
]);

/**
 * The Approvals section on the tab Access of a bot's page: "Approval mode"
 * sets every kind at once and shows Custom while they differ. A select
 * for each kind is under it.
 */
function approvalsOf(bot) {
  const section = bot.getByRole("region", { name: "Approvals", exact: true });
  const select = (name) => section.getByRole("combobox", { name, exact: true });
  return {
    section,
    mode: select("Approval mode"),
    kind: select,
  };
}

/**
 * The Approvals of `bot`, on its tab Access, which stays shown, show `mode`
 * (Auto, Manual, or Custom), with Custom offered only then and never as a
 * choice. The mixed policies here have one kind on Manual, all others Auto.
 */
async function assertApprovals(bot, mode, stage, manualKind) {
  await showBotTab(bot, "Access", stage);
  const approvals = approvalsOf(bot);
  await until(`${stage}: Approval mode ${mode}`, async () => {
    await visible(approvals.mode);
    return (await selectedLabel(approvals.mode)) === mode;
  });
  const custom = (await readOptions(approvals.mode)).filter(
    (option) => option.label === "Custom",
  );
  check(
    mode === "Custom"
      ? custom.length === 1 && custom[0].disabled
      : custom.length === 0,
    `${stage}: Approval mode offers Custom ${mode === "Custom" ? "as a choice" : "while every approval is the same"}`,
  );
  for (const kind of APPROVAL_KINDS) {
    const select = await visible(approvals.kind(kind));
    await assertOptions(select, ["Auto", "Manual"], `${stage}: ${kind}`);
    let expected = mode;
    if (mode === "Custom") {
      expected = kind === manualKind ? "Manual" : "Auto";
    }
    check(
      (await selectedLabel(select)) === expected,
      `${stage}: ${kind} is not on ${expected}`,
    );
  }
}

/**
 * The Automatic learning section of a bot's page; `steps` and `enable` show
 * only while "Learn skills" is on.
 */
function learningOf(bot) {
  const section = bot.getByRole("region", {
    name: "Automatic learning",
    exact: true,
  });
  const toggle = (name) => section.getByRole("switch", { name, exact: true });
  return {
    section,
    memories: toggle("Learn memories"),
    dream: toggle("Dream"),
    hour: section.getByRole("combobox", {
      name: "Dream hour",
      exact: true,
    }),
    zone: section.getByRole("combobox", {
      name: "Dream time zone",
      exact: true,
    }),
    local: section.getByRole("button", { name: "Use my local time" }),
    ideas: section.getByText("Ideas", { exact: true }),
    skills: toggle("Learn skills"),
    steps: section.getByRole("textbox", {
      name: "Tool steps before a skill review",
      exact: true,
    }),
    enable: toggle("Turn on new skills"),
  };
}

/**
 * Runs `action` on the `section` of a bot's page and waits for the write to
 * typed `method` it starts: the engine must accept it and the section must then say
 * "Saved.", without a "Not saved" alert.
 */
async function sectionSaved(page, section, method, stage, action) {
  const answer = waitForRpc(page, method, STEP_TIMEOUT_MS).catch(
    (error) => error,
  );
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no write for RPC method ${method}`, {
      cause: response,
    });
  }
  const refused = section.getByRole("alert").filter({ hasText: /^Not saved/ });
  if (response.status < 200 || response.status >= 300) {
    await visible(refused);
    throw new Error(
      `${stage}: ${String(response.status)}: ${(await refused.first().innerText()).slice(0, 120)}`,
    );
  }
  await visible(section.getByRole("status").filter({ hasText: /^Saved\.$/ }));
  check((await refused.count()) === 0, `${stage}: the section says Not saved`);
}

/**
 * Runs `action` on a bot's page and waits for the AI settings write it
 * starts: the engine must accept it and the page, outside its Approvals,
 * Permissions, How often it asks back, and Automatic learning, must then say
 * "Saved."; a refused write fails with the page's "Not saved" reason. The
 * response is awaited from before the action so a quick write is not missed.
 */
async function autosaved(page, bot, stage, action) {
  const answer = waitForRpc(
    page,
    RpcMethod.AI_SETTINGS_SET,
    STEP_TIMEOUT_MS,
  ).catch((error) => error);
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no AI settings write`, { cause: response });
  }
  const refused = bot.getByRole("alert").filter({ hasText: /^Not saved/ });
  if (response.status < 200 || response.status >= 300) {
    await visible(refused);
    throw new Error(
      `${stage}: ${String(response.status)}: ${(await refused.first().innerText()).slice(0, 120)}`,
    );
  }
  await until(`${stage}: Saved.`, () =>
    bot
      .getByRole("status")
      .filter({ hasText: /^Saved\.$/ })
      .evaluateAll((statuses) =>
        statuses.some(
          (status) =>
            status.closest("#approvals, #permissions, #asking, #learning") ===
            null,
        ),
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
const CODEX_DEFAULT = CODEX_MODELS.find((entry) => entry.default);
const CODEX_FAST = CODEX_MODELS.find((entry) => entry.fast);
const CLAUDE_TOP = CLAUDE_FAST?.efforts.at(-1) ?? "";
const CODEX_TOP = CODEX_FAST?.efforts.at(-1) ?? "";
check(
  CLAUDE_DEFAULT !== undefined &&
    CLAUDE_DEFAULT.efforts.includes("high") &&
    !CLAUDE_DEFAULT.efforts.includes(CLAUDE_TOP) &&
    CLAUDE_FAST?.efforts.includes("high") === true &&
    CLAUDE_PLAIN !== undefined &&
    CODEX_DEFAULT?.fast === false &&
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
  await animationsEnded(group, what);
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
  const dialog = settingsSurface(page);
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
  const dialog = settingsSurface(page);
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

/**
 * Measure the rendered lines, not just the button: an ellipsized span can
 * have the right accessible name and a perfectly visible parent. Choices
 * may scroll vertically, but no line should need horizontal scrolling.
 */
async function assertModelLabel(container, label, stage) {
  const text = container.getByText(label, { exact: true });
  const fits = await text.evaluate((element) => {
    const range = globalThis.document.createRange();
    range.selectNodeContents(element);
    const lines = [...range.getClientRects()];
    let left = 0;
    let right = globalThis.innerWidth;
    for (let box = element; box !== null; box = box.parentElement) {
      const style = globalThis.getComputedStyle(box);
      if (style.visibility !== "visible" || style.opacity === "0") return false;
      if (box === element || style.overflowX !== "visible") {
        const bounds = box.getBoundingClientRect();
        left = Math.max(left, bounds.left);
        right = Math.min(right, bounds.right);
      }
    }
    return (
      lines.length > 0 &&
      lines.every(
        (line) =>
          line.width > 0 &&
          line.height > 0 &&
          line.left >= left - 1 &&
          line.right <= right + 1,
      )
    );
  });
  check(fits, `${stage}: "${label}" is missing or clipped`);
}

/**
 * The `count` cards of a bot's model order are compact and tidy on the
 * current screen, with no choices open: in each, the account button sits
 * on the header line beside the card's actions without touching them, or
 * on phones on its own line under them. Effort and Fast mode follow the
 * model, wrapping together when needed on mobile. None sticks out of
 * the card, and on wider screens none is stretched across it.
 * The models and the Remove buttons of every card
 * line up, and a card with a fine pointer and no custom model ID or note
 * takes little height.
 */
async function assertCompactSteps(bot, count, stage) {
  const page = bot.page();
  const cards = bot
    .getByRole("list", { name: "Model order", exact: true })
    .getByRole("listitem");
  const width = (page.viewportSize() ?? DESKTOP).width;
  const phone = width < 1024;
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
    if (phone) {
      await assertModelLabel(
        fields.model,
        await selectedLabel(fields.model),
        at,
      );
    }
    const middle = (shape) => shape.y + shape.height / 2;
    for (const [name, shape] of Object.entries({
      account,
      model,
      effort,
      fast,
      remove,
      up,
      down: await box(fields.down),
    })) {
      check(
        shape === null ||
          (shape.width > 0 &&
            shape.x >= Math.max(0, frame.x) - 0.5 &&
            shape.x + shape.width <=
              Math.min(width, frame.x + frame.width) + 0.5),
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
          effort.x - (model.x + model.width) <= 16) ||
        (phone &&
          effort.y >= model.y + model.height &&
          effort.y - (model.y + model.height) <= 16),
      `${at}: the effort does not follow the model closely`,
    );
    check(
      fast === null ||
        (effort !== null &&
          fast.x >= effort.x + effort.width &&
          fast.x - (effort.x + effort.width) <= 16 &&
          Math.abs(middle(fast) - middle(effort)) <= 4),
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
      phone || coarse || custom || automatic === true || frame.height <= 136,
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
 * Opens Settings and checks its pages: General shows the current theme
 * and, with `appearance`, switches it there and back; the reports switch
 * is off; Bots lists the only bot;
 * the bot's page, opened from it and without a switch to another bot,
 * lists the models of `steps` in order, compact, each effort opening its
 * levels as `assertEfforts` checks; the arrow keys walk its tabs, whose
 * names are never cut short, Access showing the Approval mode `approval`;
 * the AI accounts page, Integrations, the Nodes page (listing no node, or with `node` the
 * approved one, whose details and access open with Enter in dialogs that
 * Escape and Cancel close into the list, which Back then leaves), and the
 * paired devices with this one are shown, nothing revocable until this
 * device's details are opened with Enter, showing the full dates it last
 * connected and paired and its whole address, and closed again; no link is
 * left to use; Members
 * offers an invitation to the owner; Notifications
 * offers alerts in this tab; Helper model is on Automatic, offering the
 * signed-in accounts of `steps` and no model; and Archived chats is empty.
 * Each page, also Devices with those details open, fits and
 * passes axe, also the section list of a narrow screen; the bot's page is
 * saved as the screenshot `shot`, if given. With `search`, Ctrl/Cmd-F focuses the
 * search, Escape clears a query without closing, and Enter opens the first
 * result for "model order": the page of the chat's bot with its first
 * account focused once it loaded, or, while that cannot be chosen, the
 * focus inside that page; the results "Archived chats" and "Helper model"
 * open with the focus inside; from
 * there the result for "approval mode" opens the chat's bot's page again
 * with its Approval mode focused once loaded, and clearing that query
 * shows that bot under Bots. Escape closes Settings, or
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
  const fits = async (stage, shown = dialog) => {
    if (settings.narrow && shown === dialog) {
      await animationsEnded(shown, stage);
    } else {
      await settled(shown, stage);
    }
    await assertNoHorizontalOverflow(page, stage);
    await assertDialogFits(shown, stage);
    await axe(page, stage);
  };
  if (settings.narrow) {
    await fits(`${label}: the section list`);
  }

  const dark = () =>
    page.evaluate(() =>
      globalThis.document.documentElement.classList.contains("dark"),
    );
  const general = await settings.show("General");
  const part = (name) => general.getByRole("region", { name, exact: true });
  const theme = part("Appearance");
  const light = theme.getByRole("button", { name: "Light", exact: true });
  const darkButton = theme.getByRole("button", { name: "Dark", exact: true });
  const pressed = theme.getByRole("button", { pressed: true });
  const chosen = (await pressed.innerText()).trim();
  check(
    chosen === "System" || chosen === ((await dark()) ? "Dark" : "Light"),
    `${label}: Appearance does not show the current theme`,
  );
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

  const privacy = part("Privacy");
  const reports = await visible(
    privacy.getByRole("switch", {
      name: "Send usage and crash reports",
      exact: true,
    }),
  );
  check(!(await reports.isChecked()), `${label}: Settings shows reports as on`);

  const helper = part("Chat organization");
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
  await fits(`${label}: General`);

  const notifications = await settings.show("Notifications");
  await visible(notifications.getByText(/while this tab is open/));
  const alerts = await visible(
    notifications.getByRole("switch", { name: "Notify this device" }),
  );
  check(
    (await alerts.isEnabled()) && !(await alerts.isChecked()),
    `${label}: tab notifications must be opt-in`,
  );
  const security = await visible(
    notifications.getByRole("switch", {
      name: "Security · key-read alerts",
      exact: true,
    }),
  );
  check(
    !(await security.isChecked()),
    `${label}: security key-read alerts must be opt-in`,
  );
  await fits(`${label}: Notifications`);

  await settings.assertBots([LEAD], label);
  const bot = await botPage(settings);
  await assertSteps(bot, steps, label);
  await fits(`${label}: ${LEAD}'s settings`);
  await assertCompactSteps(bot, steps.length, `${label}: the model order`);
  if (shot !== null) {
    await screenshot(page, shots, shot);
  }
  for (const [index, entry] of steps.entries()) {
    if (entry.unbound !== true) {
      if (settings.narrow && entry.model === CODEX_FAST.label) {
        const { model } = step(bot, index + 1);
        const list = await openOptions(model);
        await restingBox(list, `${label}: the Codex models`);
        for (const option of CODEX_MODELS) {
          await assertModelLabel(list, option.label, label);
        }
        await closeOptions(list);
        await until(`${label}: focus back on the model`, () => focused(model));
      }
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
  // The arrow keys walk the bot's tabs, each showing its own part.
  for (const [index, { name }] of BOT_TABS.entries()) {
    const stage = `${label}: ${LEAD}'s tab ${name}`;
    const tab = botTab(bot, name);
    if (index > 0) {
      await botTab(bot, BOT_TABS[index - 1].name).focus();
      await page.keyboard.press("ArrowRight");
      await until(`${stage} from the keyboard`, () => focused(tab));
      await assertBotTab(bot, name, stage);
      if (name === "Access") {
        await assertApprovals(bot, approval, stage);
      }
      await fits(stage);
    }
    check(
      await tab.evaluate(
        (element) => element.scrollWidth <= element.clientWidth,
      ),
      `${stage}: its name is cut short`,
    );
  }

  const accounts = await settings.show("AI Accounts");
  await visible(
    accounts.getByRole("button", { name: "Add account", exact: true }),
  );
  await fits(`${label}: AI Accounts`);

  const integrations = await settings.show("Integrations");
  for (const name of ["MCP servers", "Apps", "App provider"]) {
    await visible(integrations.getByRole("region", { name, exact: true }));
  }
  await fits(`${label}: Integrations`);

  const nodes = await settings.show("Nodes");
  await visible(nodes.getByRole("button", { name: "Add node", exact: true }));
  await fits(`${label}: Nodes`);
  if (!node) {
    check(
      (await nodeEntry(nodes).count()) === 0,
      `${label}: Nodes lists a node before one paired`,
    );
  } else {
    // The list holds no removal and no form: each opens from the keyboard
    // in a dialog of its own.
    const entry = await visible(nodeEntry(nodes));
    await visible(entry.getByText("Approved", { exact: true }));
    const removals = { name: /^(Withdraw|Revoke)/ };
    check(
      (await entry.getByRole("button", removals).count()) === 0 &&
        (await entry.getByRole("checkbox").count()) === 0,
      `${label}: the node list offers Withdraw, Revoke, or scopes to choose`,
    );
    const inList = () => new URL(page.url()).pathname === "/settings/nodes";
    const entries = await page.evaluate(() => globalThis.history.length);
    const details = await openNodeDialog(page, entry, "Details", label, {
      keyboard: true,
    });
    await visible(
      details.dialog.getByText("Online", { exact: true }),
      NODE_TIMEOUT_MS,
    );
    await countIs(
      `${label}: Withdraw and Revoke in the details`,
      details.dialog.getByRole("button", removals),
      2,
    );
    await fits(`${label}: a node's details`, details.dialog);
    await page.keyboard.press("Escape");
    await nodeDialogClosed(details, `${label}: Escape in a node's details`);
    check(inList(), `${label}: closed details stay in the address`);

    const access = await openNodeDialog(page, entry, "Edit access", label, {
      keyboard: true,
    });
    check(
      await access.dialog
        .getByRole("button", { name: "Save access", exact: true })
        .isDisabled(),
      `${label}: unchanged access can be saved`,
    );
    await fits(`${label}: a node's access`, access.dialog);
    // The sheet of a phone has Close alone.
    const leave = settings.narrow ? "Close" : "Cancel";
    await access.dialog
      .getByRole("button", { name: leave, exact: true })
      .click();
    await nodeDialogClosed(access, `${label}: ${leave} in a node's access`);
    check(inList(), `${label}: a canceled form stays in the address`);

    // Desktop Settings and its nested dialogs never add browser entries.
    check(
      (await page.evaluate(() => globalThis.history.length)) === entries,
      `${label}: node dialogs added browser history`,
    );
    check(inList(), `${label}: closing a node dialog left its list`);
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

  const links = await settings.show("Issued links");
  await visible(links.getByText("No usable links.", { exact: true }));
  await fits(`${label}: Issued links`);

  const members = await settings.show("Members");
  await visible(
    members.getByRole("button", { name: "Invite member", exact: true }),
  );
  await fits(`${label}: Members`);

  const federation = await settings.show("Federation");
  const federate = await visible(
    federation.getByRole("switch", {
      name: "Enable federation",
    }),
  );
  check(!(await federate.isChecked()), `${label}: federation must be opt-in`);
  await fits(`${label}: Federation`);
  await federate.click();
  await visible(federation.getByRole("textbox", { name: "Public domain" }));
  await federation.getByRole("button", { name: "Domain access" }).click();
  for (const name of ["Allowed domains", "Blocked domains"]) {
    await visible(federation.getByRole("textbox", { name, exact: true }));
  }
  await fits(`${label}: Federation (domain access)`);
  await federate.click();
  await gone(federation.getByRole("button", { name: "Apply policy" }));

  const archived = await settings.show("Archived chats");
  await visible(archived.getByText("No archived chats.", { exact: true }));
  await fits(`${label}: Archived chats`);

  if (search) {
    await settings.toList();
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
    await field.fill("push");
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
      dialog.getByRole("region", { name: LEAD, exact: true }),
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
    await assertBotTab(found, "General", `${label}: the model order found`);
    const results = dialog.getByRole("list", {
      name: "Search results",
      exact: true,
    });
    for (const [title, region] of [
      ["Archived chats", "Archived chats"],
      ["Helper model", "Chat organization"],
    ]) {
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
        dialog.getByRole("region", { name: region, exact: true }).first(),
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
    await assertBotTab(found, "Access", `${label}: the approvals found`);
    await page.keyboard.press("ControlOrMeta+f");
    await until("Ctrl/Cmd-F focusing the search once more", () =>
      focused(field),
    );
    await page.keyboard.press("Escape");
    await settings.assertFound(`${label}: the cleared search`);
    await settings.close();
  } else {
    await settings.toList();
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
  await pickOption(
    ai.getByRole("combobox", { name: "Provider", exact: true }),
    "Claude Code",
  );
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

/**
 * The chat header of `bot` (the `header` holding its title, not the
 * conversation under it) neither switches the bot's AI nor names its
 * provider: on a wide screen its pill names the model alone.
 */
async function assertNoHeaderAi(page, bot, stage) {
  check(bot !== "", `${stage}: no bot to check the chat header of`);
  const header = page
    .getByRole("region", { name: chatName(bot) })
    .locator("header")
    .filter({
      has: page.getByRole("heading", { level: 2, name: chatName(bot) }),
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
 * what the chat answers with. Checked once that button is ready, which the
 * chat reaches only after it would have added such a line.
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
 * The chat's one button for its account and model; with `shown`
 * ("Claude 1 · Auto"), only while it shows that.
 */
function chatPicker(page, shown) {
  return page.getByRole(
    "button",
    shown === undefined
      ? { name: new RegExp(`^${CHAT_PICKER}`, "u") }
      : { name: `${CHAT_PICKER}${shown}`, exact: true },
  );
}

/** What stands in for the chat's picker while no signed-in account answers. */
const SIGN_IN_AI = "Sign in to AI in Settings";
const SELECT_MODEL = "Select model";

/** The button `name` that stands in for the chat's picker. */
function aiSetupButton(page, name) {
  return page.getByRole("button", { name, exact: true });
}

/** Whether the bot list and the chat show side by side, each with its layout. */
function isWide(page) {
  return (page.viewportSize() ?? DESKTOP).width >= 1024;
}

/**
 * Where the open chat or draft has its model, or the way to set one up: a
 * pill in the header of a wide one, the message form on a phone.
 */
function modelPlace(page) {
  return isWide(page)
    ? page.locator('header [data-slot="model-pill"]')
    : page.getByRole("form", { name: /^Message / });
}

/**
 * While no signed-in account answers the open chat or draft, it offers
 * `name` alone, in `modelPlace`, wholly in view, in place of an account and
 * model to pick, and nothing outside Settings signs in to an AI. `name` is
 * SELECT_MODEL while some account is signed in, else SIGN_IN_AI.
 */
async function offersAiSetup(page, name, stage) {
  const button = await visible(
    modelPlace(page).getByRole("button", { name, exact: true }),
  );
  await countIs(
    `${stage}: buttons to set up the AI`,
    page.getByRole("button", { name: / in Settings$|^Select model$/ }),
    1,
  );
  await countIs(`${stage}: an account and model to pick`, chatPicker(page), 0);
  await countIs(
    `${stage}: sign-ins outside Settings`,
    page.getByRole("button", { name: /^Sign in with / }),
    0,
  );
  await inView(page, stage, { [name]: button });
  if (name === SELECT_MODEL) await assertModelLabel(button, name, stage);
}

/** The selected model and the actions sharing the phone composer. */
async function assertComposerModel(page, label, level, stage) {
  const picker = await visible(chatPicker(page));
  const form = page.getByRole("form", { name: /^Message / });
  const effort = await visible(
    form.getByRole("button", { name: /^Effort for this chat / }),
  );
  await assertModelLabel(picker, label, stage);
  await assertModelLabel(effort, level, stage);
  const actions = {
    picker,
    effort,
    send: form.getByRole("button", { name: "Send message", exact: true }),
  };
  for (const name of ["Attach files", "Formatting"]) {
    const button = form.getByRole("button", { name, exact: true });
    if (await button.isVisible()) actions[name] = button;
  }
  await inView(page, stage, actions);
  await assertNoHorizontalOverflow(page, stage);
}

/** The chat's account choices, open beside its button. */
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
 * The open `menu` of `trigger`, one of the chat's model choices. On a phone
 * it floats 4px above it under the message field, within the message form
 * and the screen: from the trigger's left edge with `left` (unless the
 * form's right edge holds it), else over the trigger's middle. On a wide
 * window it hangs 6px below the pill in the chat's header, from its right
 * end. Returns the menu's box.
 */
async function assertFloats(page, menu, trigger, { left = false, stage }) {
  await animationsEnded(menu, stage);
  if (isWide(page)) {
    const [hung, pill, button] = await Promise.all([
      boxOf(menu, `${stage}: the menu`),
      boxOf(modelPlace(page), `${stage}: its pill`),
      boxOf(trigger, `${stage}: its button`),
    ]);
    check(
      button.x >= pill.x - 0.5 &&
        button.x + button.width <= pill.x + pill.width + 0.5 &&
        button.y >= pill.y - 0.5 &&
        button.y + button.height <= pill.y + pill.height + 0.5,
      `${stage}: its button is not in the pill of the chat's header`,
    );
    const below = hung.y - pill.y - pill.height;
    check(
      Math.abs(below - 6) <= 1.5,
      `${stage}: the menu hangs ${below.toFixed(1)}px below its pill, not 6px`,
    );
    check(
      Math.abs(hung.x + hung.width - pill.x - pill.width) <= 1,
      `${stage}: the menu is not at the right end of its pill`,
    );
    await inView(page, stage, { "the menu": menu });
    return hung;
  }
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
 * button shows E2E Claude on Auto from Settings and opens the accounts where
 * `assertFloats` wants them, with Default checked first and each signed-in
 * account named with its provider. The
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
    // On a wide window `assertFloats` found both at the same pill.
    check(
      isWide(page) ||
        (Math.abs(models.x - listed.x) <= 1 &&
          Math.abs(models.y + models.height - (listed.y + listed.height)) <= 1),
      `${stage}: the models do not open where the accounts were`,
    );
    await assertFieldStays(page, rest, `${stage}: the Codex models open`);
    await assertNoHorizontalOverflow(page, `${stage}: the Codex models`);
    for (const option of CODEX_MODELS) {
      await assertModelLabel(codex, option.label, stage);
    }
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

    // A press outside, or the focus leaving, closes it where it is. The
    // press is beside the messages, on a wide screen clear of the divider of
    // the bot list: the chat's title would open the bot's profile.
    await trigger.click();
    await visible(accounts);
    const log = conversation(page);
    const { height } = await boxOf(log, `${stage}: the messages`);
    await log.click({ position: { x: isWide(page) ? 16 : 4, y: height / 4 } });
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
    if (!isWide(page)) {
      await assertModelLabel(trigger, AUTO, stage);
      await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", CLAUDE_FAST.label);
      const fast = await visible(
        page.getByRole("button", { name: "Fast mode for this chat" }),
      );
      await assertComposerModel(
        page,
        CLAUDE_FAST.label,
        MODEL_ORDER[0].effort,
        stage,
      );
      await inView(page, stage, { fast });
      await chatPicker(page).click();
      await account("Default").click();
      await gone(accounts);
      await visible(trigger);
      await gone(fast);
      await assertFieldStays(page, rest, `${stage}: back on Default`);
    }
  });
  log(
    `${stage}: the chat's accounts and the Codex models float by their button, changing nothing`,
  );
}

/**
 * The first sign-in with the fake CLIs, from a chat no AI answers yet: it
 * offers "Sign in to AI in Settings" alone, with no AI switch in its header
 * and no account or model to pick, which opens Settings on AI Accounts. A
 * Codex sign-in there shows its device page and code and is
 * cancelled (its new profile directory is gone when the dialog says so,
 * and closing drops its account, so the chat still offers the sign-in);
 * then, on a phone-sized screen, the same way leads to a Claude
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
  await offersAiSetup(page, SIGN_IN_AI, "before any sign-in");
  await assertNoHeaderAi(page, bot, "before any sign-in");
  await axe(page, "a chat without an AI");

  // Codex on a wide screen: the device page and code, copied with the
  // dialog's button, then cancelled.
  await aiSetupButton(page, SIGN_IN_AI).click();
  let settings = await settingsAt(page, "AI Accounts", "signing in from chat");
  await settings.shown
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
  await visible(settings.shown.getByText("No accounts yet.", { exact: true }));
  await assertNoSignInValues(page, "after the cancelled Codex sign-in");
  await settings.close();
  await offersAiSetup(page, SIGN_IN_AI, "after the cancelled sign-in");
  log("a Codex sign-in showed its code and was cancelled");

  // Claude Code on a phone, from the chat opened from the list.
  for (const [viewport, stage] of [
    [SMALLEST, "a chat without an AI (320px)"],
    [NARROW, "a chat without an AI (narrow)"],
  ]) {
    await page.setViewportSize(viewport);
    await offersAiSetup(page, SIGN_IN_AI, stage);
    await assertNoHorizontalOverflow(page, stage);
  }
  await backToChats(page);
  await openChatRow(page).click();
  await visible(conversation(page));
  await axe(page, "a chat without an AI (narrow)");
  await screenshot(page, shots, "ai-sign-in-narrow");
  await aiSetupButton(page, SIGN_IN_AI).click();
  settings = await settingsAt(
    page,
    "AI Accounts",
    "signing in from chat (narrow)",
  );
  await assertNoHorizontalOverflow(page, "AI Accounts from chat (narrow)");
  await settings.shown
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
  await visible(row(settings.shown, "Claude 1"));
  await settings.close();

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
  await gone(aiSetupButton(page, SIGN_IN_AI));
  await gone(aiSetupButton(page, SELECT_MODEL));
  await assertNoSignInValues(page, "after the Claude Code sign-in");
  await axe(page, "the chat with Claude Code connected");
  await screenshot(page, shots, "connected");
  log("Claude Code signed in from the chat's way to Settings, as the default");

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
 * Sends no AI settings, approval, permission, asking, or learning write while
 * `action` runs and for a moment after it, which a request at any time in
 * between would break.
 */
async function noSettingsWrite(page, stage, action) {
  let writes = 0;
  const stop = watchRpc(page, ({ method }) => {
    if (
      [
        RpcMethod.AI_SETTINGS_SET,
        RpcMethod.AI_APPROVALS_SET,
        RpcMethod.AI_PERMISSIONS_SET,
        RpcMethod.AI_ASKING_SET,
        RpcMethod.AI_LEARNING_SET,
      ].includes(method)
    ) {
      writes += 1;
    }
  });
  try {
    await action();
    await sleep(1_000);
  } finally {
    stop();
  }
  check(writes === 0, `${stage}: the AI settings were written`);
}

/**
 * A Codex account added and signed in from AI Accounts: its sign-in shows
 * the device code until the fake Codex is approved, then says it is
 * connected without the code, and the account is listed as Codex with
 * its own profile directory; the chat behind Settings gets no line about
 * it.
 */
async function addCodexAccount(page, tools, aiHome) {
  const settings = await openSettings(page);
  const ai = await settings.show("AI Accounts");
  await ai.getByRole("button", { name: "Add account", exact: true }).click();
  await pickOption(
    ai.getByRole("combobox", { name: "Provider", exact: true }),
    "Codex",
  );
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
  await visible(row(ai, "E2E Codex").getByText(/^Codex · Signed in/));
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
 * AI settings after the first sign-in. AI Accounts lists only the signed-in
 * account (the cancelled one was dropped), naming its provider; from its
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
  const signedIn = await visible(row(ai, "Claude 1"));
  await visible(signedIn.getByText(/^Claude Code · Signed in/));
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
  const models = await openOptions(first.model);
  await restingBox(models, "the open models");
  await axe(page, "the open models");
  await screenshot(page, shots, "settings-bot-ai-model");
  await closeOptions(models);
  check(
    (await settings.dialog.isVisible()) && (await focused(first.model)),
    "Escape on the models closed Settings or lost the focus",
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
    pickOption(first.model, CLAUDE_FAST.label),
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
    await pickOption(first.model, CUSTOM);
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
    pickOption(second.model, CODEX_FAST.label),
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
  await pickOption(third.model, CUSTOM);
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
 * Runs `action` in the Helper model section and waits until its
 * change was saved on its own.
 */
async function helperSaved(page, helper, stage, action) {
  const answer = waitForRpc(
    page,
    RpcMethod.AI_HELPER_SET,
    STEP_TIMEOUT_MS,
  ).catch((error) => error);
  await action();
  const response = await answer;
  if (response instanceof Error) {
    throw new Error(`${stage}: no helper write`, { cause: response });
  }
  check(
    response.status >= 200 && response.status < 300,
    `${stage}: the engine refused it with ${String(response.status)}`,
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
  let helper = (await settings.show("General")).getByRole("region", {
    name: "Chat organization",
    exact: true,
  });
  let { account, model } = helperFields(helper);
  await helperSaved(page, helper, "the helper on Codex", () =>
    pickOption(account, CODEX_ACCOUNT),
  );
  await assertOptions(
    model,
    ["Default model", ...CODEX_MODELS.map((entry) => entry.label)],
    "the helper's Codex models",
  );
  await helperSaved(page, helper, "the helper on Claude Code", () =>
    pickOption(account, CLAUDE_ACCOUNT),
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
    pickOption(model, CLAUDE_PLAIN.label),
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
  helper = (await settings.show("General")).getByRole("region", {
    name: "Chat organization",
    exact: true,
  });
  ({ account, model } = helperFields(helper));
  await until(
    "the saved helper after reopening Settings",
    async () =>
      (await selectedLabel(account)) === CLAUDE_ACCOUNT &&
      (await model.count()) === 1 &&
      (await selectedLabel(model)) === CLAUDE_PLAIN.label,
  );
  await helperSaved(page, helper, "the helper on Automatic", () =>
    pickOption(account, HELPER_AUTOMATIC),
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
 * directories. Bots then lists the bots of `approvals`,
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
    if (index === 0) {
      await assertSteps(bot, steps, stage);
      await settled(settings.dialog, stage);
      await axe(page, stage);
    }
    await assertApprovals(bot, approvals[name], `${stage}: ${name}`);
  }
  await settings.close();
  log(`${label} was removed with its profile directory and its models`);
}

/**
 * Opens the dialog "Select model" from the draft to the bot `name`: it opens
 * over the draft, on the same address, fits the screen with its buttons in
 * view, takes the focus, and lists the models of the one
 * signed-in account, CODEX_ACCOUNT, under its name with none chosen, so
 * nothing to save. Returns the dialog and its controls.
 */
async function openModelDialog(page, name, stage) {
  const address = page.url();
  await aiSetupButton(page, SELECT_MODEL).click();
  const dialog = await visible(
    page.getByRole("dialog", { name: SELECT_MODEL, exact: true }),
  );
  const named = (role, label) =>
    dialog.getByRole(role, { name: label, exact: true });
  const list = named("radiogroup", "Account and model");
  const account = list.getByRole("group", { name: CODEX_ACCOUNT, exact: true });
  const fields = {
    dialog,
    /** The choice `label` of the account. */
    model: (label) => account.getByRole("radio", { name: label, exact: true }),
    /** The chosen models, of any account. */
    chosen: dialog.getByRole("radio", { checked: true }),
    save: named("button", "Set default"),
    close: named("button", "Close"),
  };
  const labels = [AUTO, ...CODEX_MODELS.map((entry) => entry.label)];
  for (const label of labels) {
    await visible(fields.model(label));
  }
  await countIs(
    `${stage}: models in the dialog`,
    dialog.getByRole("radio"),
    labels.length,
  );
  await countIs(`${stage}: accounts in the dialog`, list.getByRole("group"), 1);
  // The dialog is about the bot the draft under it is to.
  await countIs(
    `${stage}: the bot under the dialog`,
    newChatDraft(page, { includeHidden: true }).getByRole("button", {
      name: `To ${name}`,
      exact: true,
      includeHidden: true,
    }),
    1,
  );
  await until(`${stage}: focus in the dialog`, () =>
    dialog.evaluate((element) =>
      element.contains(element.ownerDocument.activeElement),
    ),
  );
  check(
    (await fields.save.isDisabled()) && (await fields.chosen.count()) === 0,
    `${stage}: the dialog opens with a model chosen`,
  );
  check(page.url() === address, `${stage}: the dialog opened another page`);
  await settled(dialog, stage);
  await assertModelDialogFits(page, fields, stage);
  for (const label of labels) {
    await assertModelLabel(account, label, stage);
  }
  return fields;
}

/** The dialog "Select model" fits the screen, its buttons in view. */
async function assertModelDialogFits(page, { dialog, save, close }, stage) {
  await assertDialogFits(dialog, stage);
  await assertNoHorizontalOverflow(page, stage);
  await inView(page, stage, {
    Close: close,
    "Set default": save,
  });
}

/** `label` alone is chosen in the dialog "Select model", ready to save. */
async function assertModelChosen(fields, label, stage) {
  await until(
    `${stage}: ${label} alone to be chosen`,
    async () =>
      (await fields.model(label).isChecked()) &&
      (await fields.chosen.count()) === 1 &&
      (await fields.save.isEnabled()),
  );
}

/**
 * With only the Codex account left, which the bot `name` has no model on:
 * a draft to it offers "Select model", whose dialog changes nothing when a
 * model is picked, by a press or an arrow key, and the dialog closed. An order
 * set on the bot's own page that no account answers (every Claude Code
 * account, of which there are none) leaves the offer in place. The dialog
 * then saves a Codex model, on a second try after the first could not reach
 * the engine, which keeps the choice and is not repeated by itself, without
 * leaving the draft or its text: the draft shows that model, and the bot's
 * page has it alone, in place of the one nothing answered. The draft also
 * follows a change made there. Ends on the chat that was open before.
 */
async function checkSetDefault(page, name, shots) {
  const before = page.url();
  await chatList(page)
    .getByRole("button", { name: "New chat", exact: true })
    .click();
  const draft = await visible(newChatDraft(page));
  await draft.getByRole("button", { name: /^To / }).click();
  const choices = page.getByRole("dialog", { name: "New chat", exact: true });
  await choices
    .getByRole("checkbox", { name: LEAD, exact: true, checked: true })
    .click();
  await choices
    .getByRole("checkbox", { name, exact: true, checked: false })
    .click();
  await choices
    .getByRole("button", { name: "Write message", exact: true })
    .click();
  await gone(choices);
  await visible(draft.getByRole("button", { name: `To ${name}`, exact: true }));
  const text = "e2e kept draft";
  await messageField(page).fill(text);
  const address = page.url();
  const stage = `${name} without a model`;
  await offersAiSetup(page, SELECT_MODEL, stage);
  await axe(page, stage);
  await screenshot(page, shots, "ai-set-default");

  // Closed on the smallest phone, with a model already picked.
  await page.setViewportSize(SMALLEST);
  await offersAiSetup(page, SELECT_MODEL, `${stage} (320px)`);
  await noSettingsWrite(page, `${stage}: a cancelled choice`, async () => {
    const unsaved = await openModelDialog(page, name, `${stage} (320px)`);
    await unsaved.model(AUTO).click();
    await assertModelChosen(unsaved, AUTO, `${stage} (320px)`);
    await page.keyboard.press("ArrowDown");
    await assertModelChosen(
      unsaved,
      CODEX_MODELS[0].label,
      `${stage} (320px), by keyboard`,
    );
    await assertModelDialogFits(page, unsaved, `${stage} (320px)`);
    await axe(page, `Select model for ${name} (320px)`);
    await unsaved.close.click();
    await gone(unsaved.dialog);
    await until("focus back on Select model", () =>
      focused(aiSetupButton(page, SELECT_MODEL)),
    );
  });

  // The bot's own page still has no account; one is chosen there that
  // cannot answer yet.
  await page.setViewportSize(DESKTOP);
  let settings = await openSettings(page);
  let bot = await botPage(settings, name);
  await assertSteps(bot, UNBOUND, stage);
  const unbound = step(bot, 1);
  await autosaved(page, bot, `${name} without a Claude Code account`, () =>
    pickIn(unbound.account, unbound.accounts, ALL_CLAUDE),
  );
  await assertSteps(
    bot,
    [{ account: ALL_CLAUDE, model: AUTO }],
    `${name} without a Claude Code account`,
  );
  await settings.close();

  await page.setViewportSize(NARROW);
  const narrow = `${name} on a model nothing answers (narrow)`;
  await offersAiSetup(page, SELECT_MODEL, narrow);
  const fields = await openModelDialog(page, name, narrow);
  await fields.model(CODEX_DEFAULT.label).click();
  await assertModelChosen(fields, CODEX_DEFAULT.label, narrow);
  await screenshot(page, shots, "ai-select-model-narrow");
  fixtureRpc(
    page,
    [RpcMethod.AI_SETTINGS_SET],
    () => ({ status: 503, body: { error: "unavailable" } }),
    { once: true },
  );
  await fields.save.click();
  const failure = fields.dialog.getByRole("alert");
  await visible(failure);
  const failed = `Select model for ${name} after a failure (narrow)`;
  await noSettingsWrite(page, failed, async () => {
    await assertModelChosen(fields, CODEX_DEFAULT.label, failed);
    await assertModelDialogFits(page, fields, failed);
    await inView(page, failed, { "the failure": failure });
    await axe(page, failed);
  });
  const [saved] = await Promise.all([
    waitForRpc(page, RpcMethod.AI_SETTINGS_SET, STEP_TIMEOUT_MS),
    fields.save.click(),
  ]);
  check(
    saved.status >= 200 && saved.status < 300,
    `the engine refused ${name}'s default model with ${String(saved.status)}`,
  );
  const sent = saved.input;
  check(
    sent.default_model?.model === CODEX_DEFAULT.id &&
      Array.isArray(sent.expected_steps) &&
      !("steps" in sent),
    `${name}'s default model was not sent as one choice for the shown order`,
  );
  await gone(fields.dialog);
  await visible(chatPicker(page, `E2E Codex · ${CODEX_DEFAULT.label}`));
  await gone(aiSetupButton(page, SELECT_MODEL));
  await assertComposerModel(page, CODEX_DEFAULT.label, AUTO, narrow);
  check(
    page.url() === address && (await messageField(page).inputValue()) === text,
    `choosing ${name}'s default model left its draft or lost the text`,
  );
  check(
    !(await chatOnly(page)),
    `${name}'s default model was set for the draft only`,
  );

  await page.setViewportSize(DESKTOP);
  settings = await openSettings(page);
  bot = await botPage(settings, name);
  await assertSteps(
    bot,
    [{ account: CODEX_ACCOUNT, model: CODEX_DEFAULT.label }],
    `${name}'s default model`,
  );
  await autosaved(page, bot, `${name} back on Auto`, () =>
    pickOption(step(bot, 1).model, AUTO),
  );
  await settings.close();
  await visible(chatPicker(page, `E2E Codex · ${AUTO}`));
  await page.goto(before);
  await ready(page);
  log(`${name} got its default model from its draft, without leaving it`);
}

/**
 * Access starts with Manage Croffle on and all ten approvals on Auto.
 * Changing one kind to Manual shows Custom. Both bulk choices include MCP
 * setup, and Manual sticks across a reopen.
 */
async function setManualApprovals(page) {
  let settings = await openSettings(page);
  let bot = await botPage(settings);
  await noSettingsWrite(page, "opening the approvals", async () => {
    await assertApprovals(bot, "Auto", "default approvals");
    const manage = await visible(
      bot.getByRole("switch", { name: "Manage Croffle" }),
    );
    check(await manage.isChecked(), "Manage Croffle starts off");
  });
  const approvals = approvalsOf(bot);
  const saved = (stage, action) =>
    sectionSaved(
      page,
      approvals.section,
      RpcMethod.AI_APPROVALS_SET,
      stage,
      action,
    );
  await saved("MCP setup on Manual", () =>
    pickOption(approvals.kind("MCP setup"), "Manual"),
  );
  await assertApprovals(bot, "Custom", "manual setup", "MCP setup");
  await saved("Approval mode Auto", () => pickOption(approvals.mode, "Auto"));
  await assertApprovals(bot, "Auto", "every approval on Auto");
  await saved("Channel messages on Manual", () =>
    pickOption(approvals.kind("Channel messages"), "Manual"),
  );
  await assertApprovals(bot, "Custom", "one on Manual", "Channel messages");
  await saved("Approval mode Manual", () =>
    pickOption(approvals.mode, "Manual"),
  );
  await assertApprovals(bot, "Manual", "every approval on Manual");
  await settled(settings.dialog, "approvals on Manual");
  await assertDialogFits(settings.dialog, "approvals on Manual");
  await axe(page, "approvals on Manual");
  await settings.close();

  settings = await openSettings(page);
  bot = await botPage(settings);
  await assertApprovals(bot, "Manual", "approvals reopened");
  await settings.close();
  log(`${LEAD}'s approvals were set to Manual in Bot settings`);
}

/** Only Ideas reads and actions are staged. The policy uses the engine. */
async function checkDreamIdeas(page, shots, settings, learning) {
  const error = await visible(
    learning.section.getByText("Could not load ideas."),
  );
  await error.scrollIntoViewIfNeeded();
  await assertDialogFits(settings.dialog, "Dream ideas unavailable");
  await screenshot(page, shots, "settings-dream-error");
  const id = Number(new URL(page.url()).pathname.split("/")[3]);
  check(Number.isSafeInteger(id) && id > 0, "No bot in the settings address");
  const budget =
    "Compare the last two trip budgets before planning the next one.";
  const packing = "Keep a packing list for weekend train trips.";
  const routes = "Review the train schedule every Friday.";
  const fares = "Look for cheaper fares.";
  const expires = Date.now() + 86_400_000;
  const ready = Promise.withResolvers();
  const posted = [];
  // A second batch arrives after the first two suggestions are handled.
  const batches = [[budget, packing], [packing], [routes, fares], [fares], []];
  const fixture = async (body) => {
    if (body !== undefined) {
      posted.push(body);
      return {
        body:
          body.op === "schedule" || body.op === "skill"
            ? { ok: true, id: 21 }
            : { ok: true },
      };
    }
    await ready.promise;
    const ideas = batches[posted.length] ?? [];
    return {
      body: {
        bots:
          ideas.length === 0
            ? []
            : [{ bot_id: id, ideas, expires_at_ms: expires - posted.length }],
      },
    };
  };
  const before = page.viewportSize() ?? DESKTOP;
  const section = learning.section;
  const item = (idea) =>
    section.getByRole("listitem").filter({ hasText: idea });
  const button = (idea, name) =>
    item(idea).getByRole("button", { name, exact: true });
  const field = (name) => section.getByRole("textbox", { name, exact: true });
  const capture = async (target, name) => {
    for (const viewport of [before, SMALLEST]) {
      await page.setViewportSize(viewport);
      await target.scrollIntoViewIfNeeded();
      await assertDialogFits(settings.dialog, name);
      await screenshot(page, shots, viewport === before ? name : `${name}-320`);
    }
    await page.setViewportSize(before);
  };
  const removeFixture = fixtureRpc(
    page,
    [RpcMethod.AI_DREAMS_GET, RpcMethod.AI_DREAMS_CHANGE],
    fixture,
  );
  try {
    await section.getByRole("button", { name: "Try again" }).click();
    await visible(section.getByText("Loading ideas…"));
    await screenshot(page, shots, "settings-dream-loading");
    ready.resolve();
    await visible(item(budget));
    await capture(
      section.getByRole("list").filter({ hasText: budget }),
      "settings-dream-ideas",
    );
    await button(budget, "Later (1 hour)").click();
    await gone(item(budget));
    await button(packing, "Don’t suggest again").click();
    await button(routes, "Create automation").click();
    const text = "List morning trains to the coast.";
    const cron = "0 8 * * FRI";
    await field("Prompt").fill(text);
    await field("Cron expression").fill(cron);
    const zone = section.getByRole("combobox", {
      name: "Automation time zone",
    });
    check(
      (await selectedLabel(zone)) === "Asia/Seoul",
      "Automation did not start in the chosen zone",
    );
    await pickOption(zone, "America/New_York");
    const place = section.getByRole("combobox", { name: "Runs in" });
    check(
      (await selectedLabel(place)) === "Existing chat",
      "Automation did not start in the existing chat",
    );
    await pickOption(place, "New chat each time");
    await capture(item(routes), "settings-dream-automation");
    check(posted.length === 2, "Automation created before confirmation");
    await button(routes, "Confirm automation").click();
    await gone(item(routes));
    await button(fares, "Save skill draft").click();
    const title = "Fare comparison";
    const summary = "Compare train fares for a trip.";
    const content =
      "List the prices for each route and note any transfer fees.";
    await field("Skill title").fill(title);
    await field("Summary").fill(summary);
    await field("Instructions").fill(content);
    await capture(item(fares), "settings-dream-skill");
    check(posted.length === 3, "Draft saved before confirmation");
    await button(fares, "Save disabled draft").click();
    await visible(section.getByText("Skill draft saved and disabled."));
    await visible(section.getByText("No ideas in the last 24 hours."));
    check(
      isDeepStrictEqual(posted, [
        { bot_id: id, idea: budget, expires_at_ms: expires, op: "later" },
        {
          bot_id: id,
          idea: packing,
          expires_at_ms: expires - 1,
          op: "dismiss",
        },
        {
          bot_id: id,
          idea: routes,
          expires_at_ms: expires - 2,
          op: "schedule",
          text,
          cron,
          zone: "America/New_York",
          new_chat: true,
        },
        {
          bot_id: id,
          idea: fares,
          expires_at_ms: expires - 3,
          op: "skill",
          title,
          summary,
          content,
        },
      ]),
      "Ideas actions did not carry the chosen batch and reviewed fields",
    );
  } finally {
    ready.resolve();
    removeFixture();
    await page.setViewportSize(before);
  }
}

/**
 * The first bot, whose learning nobody changed: everything is on with 10
 * tool steps. Each change is saved on its own and still there when Settings
 * opens again;
 * turning skills off hides their two choices and keeps them. A step count out
 * of range is refused without a write. Ends with everything as it was.
 */
async function checkLearning(page, shots) {
  const stage = "automatic learning";
  let settings = await openSettings(page);
  let learning = learningOf(await botPage(settings));
  const saved = (name, action) =>
    sectionSaved(
      page,
      learning.section,
      RpcMethod.AI_LEARNING_SET,
      name,
      action,
    );
  const shows = async (name, { memories, steps, enable }) => {
    await visible(learning.steps);
    check(
      (await learning.memories.isChecked()) === memories &&
        (await learning.skills.isChecked()) &&
        (await learning.steps.inputValue()) === steps &&
        (await learning.enable.isChecked()) === enable,
      `${name}: Automatic learning shows other values`,
    );
  };

  const defaults = { memories: true, steps: "10", enable: true };
  await shows(`${stage} by default`, defaults);
  check(
    (await learning.dream.isChecked()) &&
      (await selectedLabel(learning.hour)) === "03:00" &&
      (await selectedLabel(learning.zone)) === "UTC",
    "Dream is not on at 03:00 UTC",
  );
  await visible(learning.section.getByText("No ideas in the last 24 hours."));
  await learning.section.scrollIntoViewIfNeeded();
  await settled(settings.dialog, stage);
  await assertDialogFits(settings.dialog, stage);
  await axe(page, stage);
  await screenshot(page, shots, "settings-learning");
  await learning.ideas.scrollIntoViewIfNeeded();
  await screenshot(page, shots, "settings-dream-empty");
  // On a phone the step count stays small and leaves its label the room.
  const before = page.viewportSize() ?? DESKTOP;
  for (const viewport of [NARROW, SMALLEST]) {
    const size = `${stage} (${String(viewport.width)}px)`;
    await page.setViewportSize(viewport);
    await visible(learning.steps);
    await learning.steps.scrollIntoViewIfNeeded();
    const field = await learning.steps.boundingBox();
    check(
      field !== null && field.width >= 72 && field.width <= 88,
      `${size}: the step count is ${String(field?.width)}px wide`,
    );
    await assertDialogFits(settings.dialog, size);
    await screenshot(
      page,
      shots,
      `settings-learning-${String(viewport.width)}`,
    );
  }
  await page.setViewportSize(before);
  await visible(learning.steps);

  await noSettingsWrite(page, "a refused step count", async () => {
    await learning.steps.fill("2");
    await learning.steps.press("Enter");
    await visible(
      learning.section
        .getByRole("alert")
        .filter({ hasText: "Enter a whole number from 3 to 100." }),
    );
    await learning.steps.press("Escape");
    check(
      (await learning.steps.inputValue()) === "10",
      "Escape does not restore the saved step count",
    );
  });

  const staged = process.env.CROFFLE_E2E_ONLY === "learning";
  if (staged) {
    const hours = await openOptions(learning.hour);
    await countIs("Dream hours", hours.getByRole("option"), 24);
    await screenshot(page, shots, "settings-dream-hour");
    await closeOptions(hours);
    await saved("Dream in local time", () => learning.local.click());
    check(
      (await selectedLabel(learning.zone)) === "Asia/Seoul" &&
        (await selectedLabel(learning.hour)) === "03:00",
      "Choosing the device time zone shifted the saved hour",
    );
    await learning.zone.scrollIntoViewIfNeeded();
    await screenshot(page, shots, "settings-dream-local");
    await page.setViewportSize(SMALLEST);
    await learning.zone.scrollIntoViewIfNeeded();
    await assertDialogFits(settings.dialog, "Dream in local time");
    await screenshot(page, shots, "settings-dream-local-320");
    await page.setViewportSize(before);
  }
  await saved("Dream at 23:00", () => pickOption(learning.hour, "23:00"));
  await saved("Dream off", () => learning.dream.click());
  await gone(learning.ideas);
  await settings.close();
  settings = await openSettings(page);
  learning = learningOf(await botPage(settings));
  check(
    !(await learning.dream.isChecked()) &&
      (await learning.hour.isDisabled()) &&
      (await learning.zone.isDisabled()) &&
      (await learning.local.isDisabled()) &&
      (await selectedLabel(learning.zone)) ===
        (staged ? "Asia/Seoul" : "UTC") &&
      (await selectedLabel(learning.hour)) === "23:00",
    "Dream, its hour or zone changed on reopening Settings",
  );
  await learning.hour.scrollIntoViewIfNeeded();
  await settled(settings.dialog, "Dream off");
  await screenshot(page, shots, "settings-dream-off");
  if (staged) {
    fixtureRpc(
      page,
      [RpcMethod.AI_DREAMS_GET],
      () => ({ status: 503, body: { error: "unavailable" } }),
      { once: true },
    );
  }
  await saved("Dream on", () => learning.dream.click());
  if (staged) {
    await checkDreamIdeas(page, shots, settings, learning);
    await saved("Dream back to UTC", () => pickOption(learning.zone, "UTC"));
  }
  await saved("Dream at 03:00 UTC", () => pickOption(learning.hour, "03:00"));
  await saved("Learn memories off", () => learning.memories.click());
  await gone(learning.ideas);
  check(
    (await learning.dream.isDisabled()) && (await learning.hour.isDisabled()),
    "Dream stays available with Learn memories off",
  );
  await learning.hour.scrollIntoViewIfNeeded();
  await screenshot(page, shots, "settings-dream-paused");
  await saved("25 tool steps", async () => {
    await learning.steps.fill("25");
    await learning.steps.press("Enter");
  });
  await saved("Turn on new skills off", () => learning.enable.click());
  await saved("Learn skills off", () => learning.skills.click());
  await gone(learning.steps);
  await gone(learning.enable);
  await settings.close();

  settings = await openSettings(page);
  learning = learningOf(await botPage(settings));
  check(
    !(await learning.skills.isChecked()) &&
      (await learning.steps.count()) === 0,
    `${stage}: Learn skills is on again, or shows its choices while off`,
  );
  await saved("Learn skills on again", () => learning.skills.click());
  await shows(`${stage} reopened`, {
    memories: false,
    steps: "25",
    enable: false,
  });

  await saved("Learn memories on", () => learning.memories.click());
  await saved("10 tool steps", async () => {
    await learning.steps.fill("10");
    await learning.steps.press("Enter");
  });
  await saved("Turn on new skills on", () => learning.enable.click());
  await shows(`${stage} as before`, defaults);
  await settings.close();
  log(`${LEAD}'s automatic learning was changed and kept`);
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
    "the chat list's search": chatList(page).getByRole("searchbox", {
      name: "Search chats",
      exact: true,
    }),
    "the chat header": page.getByRole("heading", {
      level: 2,
      name: chatName(bot),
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
  await page.getByRole("button", { name: "Paste a link", exact: true }).click();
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
  const issued = waitForRpc(page, RpcMethod.NODE_INVITE, STEP_TIMEOUT_MS);
  await nodes.getByRole("button", { name: "Add node", exact: true }).click();
  const dialog = await visible(page.getByRole("dialog", { name: "Add node" }));
  const response = await issued;
  check(response.status === 200, "the app could not issue a node link");
  // A reply is a private WebSocket frame, not an HTTP-cacheable resource.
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
    ["Clipboard", "pbpaste | ./croffle pair --computer-use"],
    ["Terminal prompt", "./croffle pair --computer-use"],
  ]) {
    await choose(method, way);
    check(
      (await commandText(dialog, "Pair (first time only)")) === expected,
      `Add node (Mac bundle, ${way}): the command does not pair the bundled node`,
    );
  }
  check(
    (await commandText(dialog, "Already paired (no link needed)")) ===
      "./croffle daemon install --computer-use",
    "Add node (Mac bundle): the command for a paired Mac does not install the bundled node's service",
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
          command.includes(
            name === "macOS"
              ? "CROFFLE_CUA_DRIVER= croffle pair"
              : "croffle pair",
          ),
          `${stage}: a command does not pair, or leaves AI screen control to the shell`,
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
    }
  }
  await choose(method, "Clipboard");
  await assertNoKeyInDom(page, "the Add node dialog");
  await axe(page, "the Add node dialog");
  await screenshot(page, shots, "add-node");

  // The node reads the link the way the commands do: from the clipboard
  // the dialog's button wrote, never from the page. It is cleared after.
  await copyLink.click();
  await visible(dialog.getByRole("status").filter({ hasText: "Copied." }));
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

/** Preview a hidden installation on the paired node, without creating a bot. */
async function checkNodeImport(page, shots) {
  const hermes = path.join(childHome, ".hermes");
  await fs.mkdir(hermes, { mode: 0o700 });
  const soul = "Keep replies brief.";
  await fs.writeFile(path.join(hermes, "SOUL.md"), soul);
  await newBot(page).click();
  const setup = await botSetup(page);
  await setup.getByRole("button", { name: /Import a bot/ }).click();
  await gone(setup.getByText("Finding nodes…", { exact: true }));
  const source = setup.getByRole("combobox", { name: "Source" });
  await pickOption(source, /^Node · /);
  await visible(setup.getByText("Hermes Agent", { exact: true }));
  const history = setup.getByRole("checkbox", {
    name: "Include chat history",
  });
  check(!(await history.isChecked()), "node import opted in to history");
  await setup.getByRole("button", { name: "Load from node" }).click();
  await visible(setup.getByRole("button", { name: "Add more", exact: true }));
  const profile = setup.getByRole("textbox", { name: "Personality" });
  await countIs("an expanded profile before review", profile, 0);
  await setup.getByRole("button", { name: "Review", exact: true }).click();
  await visible(profile);
  check((await profile.inputValue()) === soul, "wrong Hermes profile preview");
  await screenshot(page, shots, "node-import");
  await setup
    .getByRole("checkbox", {
      name: "I reviewed and trust the selected content",
    })
    .check();
  await setup
    .getByRole("button", { name: "Use selection", exact: true })
    .click();
  await visible(
    setup.getByRole("button", { name: "Edit import", exact: true }),
  );
  await setup.getByRole("button", { name: "Cancel", exact: true }).click();
  await gone(setup);
}

/** Where `croffle pair` keeps its state when CROFFLE_NODE_STATE is unset. */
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
    throw new Error("croffle pair wrote no state on the default path");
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
    inView,
    assertNoHorizontalOverflow,
  };
}

async function launchPersistent(profile, origin) {
  check(!finished, "browser not started: the run already ended");
  const context = await chromium.launchPersistentContext(profile, {
    headless: true,
    viewport: DESKTOP,
    locale: "en-US",
    ...(process.env.CROFFLE_E2E_ONLY === "learning"
      ? { timezoneId: "Asia/Seoul" }
      : {}),
    colorScheme: "light",
    serviceWorkers: "block",
    acceptDownloads: false,
    timeout: STEP_TIMEOUT_MS,
  });
  await guard(context, origin, "device 1");
  return context;
}

/**
 * Starts the engine, the mock VNC server, and the browser of device 1, which
 * shows the sign-in page, in the private directory `work`.
 */
async function startApp(work) {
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
    // No CROFFLE_AI: the bot starts without a provider.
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
      `mock VNC: ${JSON.stringify(rfb.stats)}; screen sockets: ${JSON.stringify(screenSockets)}; screenshot sockets: ${JSON.stringify(screenshotSockets)}`,
    ),
  );

  // A browser profile that is reopened later to prove the key survives a
  // restart.
  const profile = path.join(work, "profile");
  const context = await launchPersistent(profile, origin);
  cleanups.push(() => context.close());
  const page = context.pages()[0] ?? (await context.newPage());
  diagnostics.push(() => pageNotes(page));
  await page.goto(origin);
  await visible(signInPage(page));
  return {
    shots,
    tag,
    tools,
    aiHome,
    engineEnv,
    origin,
    rfb,
    profile,
    context,
    page,
  };
}

/** Runs the paired node, whose screen is the mock VNC server `rfb`. */
function startNode(rfb) {
  const node = service(
    "croffle run",
    NODE_BIN,
    ["run"],
    childEnv({
      CROFFLE_NODE_SCOPES: "shell,files,screen",
      CROFFLE_VNC_PORT: String(rfb.port),
    }),
  );
  cleanups.push(() => stopService(node));
  return node;
}

/** Pairs the node with the one-time `link`; returns its ID and the output. */
async function pairNode(link) {
  const paired = await run("croffle pair", NODE_BIN, ["pair", "--no-daemon"], {
    env: childEnv({}),
    input: `${link}\n`,
  });
  const nodeId = Number(/paired node (\d+) /.exec(paired)?.[1]);
  check(Number.isSafeInteger(nodeId) && nodeId > 0, "node id not reported");
  return { nodeId, paired };
}

/**
 * Pairs device 1 with an account that has the bot croffle and no chats, on
 * the light theme with usage reports off: what the setup part checks step by
 * step, made by a device that is revoked again. With `ai`, both fake accounts
 * are signed in, the bot has `MODEL_ORDER` and Manual approvals, as the AI
 * part leaves them, and the node runs with every scope.
 */
async function seedApp({ page, engineEnv, origin, tools, rfb }, { ai }) {
  const link = (kind) => pairingLink(engineEnv, origin, kind);
  const { id, key } = await seedOwner(await link("device"));
  const botId = await seedBot(origin, key);
  let node;
  if (ai) {
    await installFakeClis(tools);
    await seedAi(origin, key, botId, tools, (claude, codex) => [
      { provider: "claude", account_id: claude, model: "", effort: "high" },
      { provider: "claude", account_id: claude, model: "e2e-model" },
      {
        provider: "codex",
        account_id: codex,
        model: CODEX_FAST.id,
        effort: CODEX_TOP,
        fast: true,
      },
    ]);
    const { nodeId } = await pairNode(await link("node"));
    node = { nodeId, process: startNode(rfb) };
    await seedGrant(origin, key, nodeId);
  }
  await page.goto(await link("device"));
  await ready(page, { draft: true });
  await chooseTheme(page, "Light");
  await run("croffle-engine revoke", ENGINE_BIN, ["revoke", String(id)], {
    env: engineEnv,
  });
  log("the part starts from a seeded account");
  return node;
}

/** Sends `text` on the bot's first model and waits for the one reply. */
async function firstChat(page, text) {
  await send(page, text);
  await visible(
    conversation(page).getByText(fakeReply(text, { effort: "high" }), {
      exact: true,
    }),
  );
}

/** The first run up to a working node, before any AI account. */
async function checkSetup(app) {
  const { shots, tag, tools, aiHome, engineEnv, origin, rfb, context, page } =
    app;
  // Device 1 pairs through the form.
  check(
    (await pairingField(page).count()) === 0,
    "manual entry opened by default",
  );
  await axe(page, "the sign-in page");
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
  await axe(page, "the pairing form after a refused link");
  log("a node link was refused by the device pairing form");

  const pairButton = page.getByRole("button", {
    name: "Pair device",
    exact: true,
  });
  const deviceLink = await pairingLink(engineEnv, origin, "device");
  await pairingField(page).fill(deviceLink);
  await pairButton.click();
  await visible(page.getByRole("heading", { name: "Create your account" }));
  await page.getByRole("textbox", { name: "Display name" }).fill("River");
  await page.getByRole("textbox", { name: "Username" }).fill("river_demo");
  await page.getByRole("button", { name: "Create account" }).click();
  await connectedList(page);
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
  log("the owner signed up and paired device 1 through the form");
  await checkFirstRun(page, shots);

  await axe(page, "the paired app (light)");
  await screenshot(page, shots, "paired-light");
  await chooseTheme(page, "Dark");
  await assertTheme(page, "dark", "the paired app");
  await axe(page, "the paired app (dark)");
  await screenshot(page, shots, "paired-dark");
  await chooseTheme(page, "Light");

  // The first-use question: opt out, then confirm it in Settings.
  await question
    .getByRole("checkbox", { name: "Send usage and crash reports" })
    .click();
  await question.getByRole("button", { name: "Save choice" }).click();
  await gone(question);
  const unanswered = `e2e unanswered ${tag}`;
  if (process.env.CROFFLE_E2E_ONLY === "gestures") {
    await send(page, unanswered);
    await visible(conversation(page));
    await checkTabBackSwipes(page, { log });
    assertNoProblems("after tab and detail swipes");
    return;
  }
  if (process.env.CROFFLE_E2E_ONLY === "keyboard") {
    await send(page, unanswered);
    await visible(conversation(page));
    await visible(chatRows(page, unanswered));
    await checkPhoneSearch(page, unanswered);
    assertNoProblems("after phone search");
    return;
  }
  if (process.env.CROFFLE_E2E_ONLY === "explorer") {
    await installFakeClis(tools);
    await signInClaude(page);
    await checkChatExplorer(page, explorerKit(shots, tag));
    assertNoProblems("after the chat explorer");
    return;
  }
  if (process.env.CROFFLE_E2E_ONLY === "learning") {
    await checkLearning(page, shots);
    assertNoProblems("after automatic learning");
    return;
  }
  await checkSettings(page, "settings", {
    appearance: true,
    search: true,
    steps: UNBOUND,
    approval: "Auto",
  });
  log("usage reports opted out; Settings shows the bot without an account");
  await checkUnbound(page, shots);
  await checkMissingTool(page, aiHome, shots);

  // Node: the app issues a one-time link in Add node on Settings → Nodes,
  // an unpaired browser refuses it as a device link without spending it,
  // and `croffle pair` redeems it on stdin with only HOME set, onto the
  // default state path. Always `--no-daemon`: without it, pairing would
  // install a service for the developer's own user. The badge beside
  // Settings then opens Nodes, where the node is granted.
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
  await guard(strangerContext, origin, "unpaired browser");
  const strangerPage = await strangerContext.newPage();
  await strangerPage.goto(origin);
  await visible(signInPage(strangerPage));
  await refuseNodeLink(
    strangerPage,
    engineEnv,
    nodeLink,
    "the app's node link",
  );
  await stranger.close();
  log("an unpaired browser refused the app's node link");

  const nodeState = defaultNodeState();
  const { nodeId, paired } = await pairNode(nodeLink);
  const nodes = (await devices(engineEnv)).filter(
    (entry) => entry.kind === "node",
  );
  check(
    nodes.length === 1 && nodes[0].id === nodeId,
    "the node link refused by the device form did not pair exactly one node",
  );
  check(
    paired.includes(`state saved in ${nodeState}`),
    "croffle pair did not report the default state path",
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

  startNode(rfb);

  const pendingNodes = await openPendingNodes(page, "the paired app");
  await settled(pendingNodes.dialog, "Settings from the badge");
  await axe(page, "Settings > Nodes with a pending node");
  await screenshot(page, shots, "nodes-pending");
  await approveNode(
    page,
    pendingNodes.nodes,
    "the paired app",
    shots,
    "node-review",
  );
  await pendingNodes.close();

  // The bot has no provider yet: the first message, sent from the draft of
  // a new chat, creates that chat; the message is kept and its reply fails
  // as signed out, with no answer, and no account or model can be picked.
  // Without an AI to name it, the chat goes by its message.
  const chat = conversation(page);
  await offersAiSetup(page, SIGN_IN_AI, "a draft without a provider");
  await send(page, unanswered);
  await visible(chat);
  await gone(newChatDraft(page));
  await visible(
    chat
      .getByText("No AI account could answer. Check AI Accounts in Settings.")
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
  await offersAiSetup(page, SIGN_IN_AI, "a chat without a provider");
  await screenshot(page, shots, "not-connected");
  log("the first message made a chat and failed as signed out");
  await checkPhoneSearch(page, unanswered);
  await checkMarkdownTables(page, {
    chat,
    send,
    check,
    until,
    assertNoHorizontalOverflow,
  });

  // Only a connected node with the Screen scope offers its preview. The
  // idle window has nothing to manage nodes with, stays while the chat is
  // used, and, moved off its button, closes with Escape there.
  const idle = await openScreen(page, "the approved node");
  await visible(idle.preview, NODE_TIMEOUT_MS);
  check(await idle.preview.isEnabled(), "Open for the online node is disabled");
  check(
    (await idle.small
      .getByRole("button", { name: /add node|approve|scopes|withdraw|revoke/i })
      .count()) === 0,
    "Screen in the chat manages nodes",
  );
  await messageField(page).click();
  check(await idle.small.isVisible(), "a press on the chat closed Screen");
  await idle.surface.focus();
  await page.keyboard.press("ArrowDown");
  await assertCorner(page, idle, "bottom-right", "the approved node");
  await screenButton(page).focus();
  await page.keyboard.press("Escape");
  await gone(idle.small);
  await until("focus back on Screen after Escape", () =>
    focused(screenButton(page)),
  );
  log(`node ${String(nodeId)} approved in Settings and online`);
  await checkNodeImport(page, shots);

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

  // Without a stored policy a risky command runs at once, without asking.
  const autoRemoved = path.join(childHome, "e2e-auto.txt");
  await fs.writeFile(autoRemoved, "removed without approval\n");
  await send(page, "/run rm -f e2e-auto.txt");
  await until("the removal on the node with default approvals", () =>
    fs.access(autoRemoved).then(
      () => false,
      () => true,
    ),
  );
  check(
    (await chat
      .getByRole("article", { name: "Approval needed", exact: true })
      .count()) === 0,
    "a risky command asked for approval by default",
  );
  log("a risky command ran without approval by default");
}

/**
 * The AI accounts, the bot's models and policies, and what one chat picks of
 * them, ending with a browser restart and the resized bot list.
 */
async function checkAi(app) {
  const { shots, tag, tools, aiHome, origin, profile } = app;
  let { context, page } = app;
  await seedApp(app, { ai: false });
  const chat = conversation(page);
  await send(page, `e2e unanswered ${tag}`);
  await visible(
    chat
      .getByText("No AI account could answer. Check AI Accounts in Settings.")
      .first(),
  );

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

  await setManualApprovals(page);
  await checkLearning(page, shots);
  await checkBotLook(page, {
    name: LEAD,
    check,
    visible,
    gone,
    until,
    axe,
    screenshot: (target, name) => screenshot(target, shots, name),
  });
  log(`${LEAD}'s look was chosen, saved and taken off again`);

  // Browser restart: the same profile is online again without pairing. A
  // model picked for the chat is left in place, as only this page keeps it;
  // the dark theme chosen before it is kept on this browser.
  await pickChatModel(page, CHAT_CLAUDE, "E2E Claude", CLAUDE_PLAIN.label);
  await chooseTheme(page, "Dark");
  await assertTheme(page, "dark", "before restart");
  await until("the chat's own model before restart", () => chatOnly(page));
  assertNoProblems("before restart");
  await context.close();
  context = await launchPersistent(profile, origin);
  cleanups.push(() => context.close());
  page = context.pages()[0] ?? (await context.newPage());
  diagnostics.push(() => pageNotes(page));
  await page.goto(origin);
  await ready(page);
  check((await signInPage(page).count()) === 0, "restart asked to sign in");
  await assertTheme(page, "dark", "after restart");
  await assertKeyStored(page, "after restart");
  await chooseTheme(page, "Light");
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

  // The bot list is resized and put back on its default.
  await checkPaneResize(page, {
    stage: "the paired app",
    ready: () => ready(page),
    log,
  });
  await assertKeyStored(page, "after resizing the bot list");
  assertNoProblems("after resizing the bot list");
}

/** Actions on the node, its screen on a wide window, and a second device. */
async function checkDesk(app) {
  const { shots, tag, engineEnv, origin, rfb, page } = app;
  const chat = conversation(page);
  await seedApp(app, { ai: true });
  const firstDevices = await devices(engineEnv);
  const echo = `e2e echo ${tag}`;
  await firstChat(page, echo);

  // The bot's approvals are Manual: a risky action is denied first, then
  // approved; only the approved one reaches the node.
  const keep = path.join(childHome, "e2e-keep.txt");
  await fs.writeFile(keep, "kept until an approved removal\n");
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
  await assertScreenClosed(page, rfb, "before Open");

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
  await guard(secondContext, origin, "device 2");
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
  // These journeys use separate browsers. The viewer never changes node
  // access, and this Settings audit never opens a screen; run both in
  // parallel without omitting their checks or serializing unrelated work.
  await Promise.all([
    (async () => {
      await checkScreen(page, rfb, shots);
      await assertKeyStored(page, "after the screen viewer");
      log("viewer showed the mock screen; input only after takeover, large");
    })(),
    checkSettings(secondPage, "settings (device 2)", { node: true }),
  ]);
  // Settings shows the loaded engine-wide answer; no question is left.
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
  await visible(
    appControls(page).getByRole("button", { name: "Friends", exact: true }),
  );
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
  await visible(signInPage(secondPage));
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
}

/** The app on a 390px and a 320px screen. */
async function checkPhone(app) {
  const { shots, tag, rfb, page } = app;
  await seedApp(app, { ai: true });
  await firstChat(page, `e2e echo ${tag}`);

  // A narrow window shows the open chat; the list is behind it.
  await page.setViewportSize(NARROW);
  await backToChats(page);
  await listReady(page, "the paired app (narrow)");
  await checkTabBackSwipes(page, { log });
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
}

/**
 * Many chats with two bots, and then the way back: no AI accounts, no node,
 * and a disconnected browser.
 */
async function checkChats(app) {
  const { shots, tag, aiHome, engineEnv, rfb, page } = app;
  const { nodeId, process: node } = await seedApp(app, { ai: true });
  await firstChat(page, `e2e echo ${tag}`);
  await checkHelperModel(page, tag, shots);
  // The chat explorer while Claude Code answers; it adds the bot Scout and
  // ends on a chat of croffle.
  await checkChatExplorer(page, explorerKit(shots, tag));
  assertNoProblems("after the chat explorer");
  // Removing an account takes only its own models out of the order.
  // Only the first bot was set to Manual; Scout, added by the chat
  // explorer, keeps the default approvals.
  const approvals = { [LEAD]: "Manual", Scout: "Auto" };
  await removeAccount(page, aiHome, "E2E Claude", {
    profiles: 1,
    steps: MODEL_ORDER.filter((entry) => entry.account !== CLAUDE_ACCOUNT),
    approvals,
  });
  // The next model of the order answers, so its chat asks for nothing;
  // Scout's only model is gone, though an account is still signed in.
  await visible(chatPicker(page, `E2E Codex · ${CODEX_FAST.label}`));
  await gone(aiSetupButton(page, SELECT_MODEL));
  await checkSetDefault(page, "Scout", shots);
  await removeAccount(page, aiHome, "E2E Codex", {
    profiles: 0,
    steps: UNBOUND,
    approvals,
  });
  // Without accounts, chat leads to both sign-ins in Settings, with no
  // account or model to pick and nothing about the AI in its header.
  const botName = (
    await conversation(page).getAttribute("aria-label")
  )?.replace(/^Conversation with /, "");
  await offersAiSetup(page, SIGN_IN_AI, "without accounts");
  await assertNoHeaderAi(page, botName ?? "", "without accounts");
  await aiSetupButton(page, SIGN_IN_AI).click();
  const signIns = await settingsAt(page, "AI Accounts", "without accounts");
  for (const provider of ["Claude", "ChatGPT (Codex)"]) {
    await visible(
      signIns.shown.getByRole("button", {
        name: `Sign in with ${provider}`,
        exact: true,
      }),
    );
  }
  await signIns.close();
  log("without accounts the chat leads to both sign-ins in Settings");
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
  await visible(signInPage(page));
  // The page asks to sign in at once and clears the key store right after.
  let cleared;
  await until("the stored credentials to go after disconnect", async () => {
    cleared = await storageSnapshot(page);
    return cleared.keys.length === 0 && cleared.records === 0;
  });
  assertOnlyPreferences(cleared, "after disconnect", "light", null);
  await page.reload();
  await visible(signInPage(page));
  await assertTheme(page, "light", "after disconnect and reload");
  log("disconnect removed the stored key and kept the theme");
}

/**
 * The parts of the demo. Each has an engine, a database, ports, and a
 * directory of its own, so they can run at the same time.
 */
const PARTS = Object.freeze({
  setup: checkSetup,
  ai: checkAi,
  desk: checkDesk,
  phone: checkPhone,
  chats: checkChats,
});

async function demo(work) {
  const app = await startApp(work);
  await PARTS[PART](app);
  const { rfb } = app;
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
  if (problems.length > 0) {
    log(`problems seen: ${[...new Set(problems)].join("; ")}`);
  }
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

if (process.argv[2] === "--parts") {
  process.stdout.write(`${Object.keys(PARTS).join("\n")}\n`);
} else {
  await main();
}
