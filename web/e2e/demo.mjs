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
 * adapter, serving web/dist; checks that a node link pasted into the device
 * pairing form is refused without creating anything; pairs a device through
 * the pairing form, the node with that same link through `croffle-node pair`
 * on stdin, and grants the node in the app.
 * It then checks Echo chat, `/run` output, a denied and an approved risky
 * action, that `/say` to an unlinked platform is refused without being
 * stored, the first-use usage report question (opted out) and Settings with
 * the optional OLLO login absent, the live viewer against a loopback mock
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
 * end, also after a failure. Pairing links, tokens, and keys are never
 * printed; diagnostics are redacted. The whole run is bounded by
 * RUN_TIMEOUT_MS. Set CROFFLE_E2E_SCREENSHOTS to an existing absolute
 * directory outside the repository to save screenshots there.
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

import { FRAME_COLOR, startMockRfb } from "./rfb.mjs";

const REPO = path.resolve(import.meta.dirname, "../..");
const EXE = process.platform === "win32" ? ".exe" : "";
const ENGINE_BIN = path.join(REPO, "target/release", `croffle-engine${EXE}`);
const NODE_BIN = path.join(REPO, "target/release", `croffle-node${EXE}`);
const WEB_ROOT = path.join(REPO, "web/dist");

/** Upper bound for the whole run, including startup and cleanup. */
const RUN_TIMEOUT_MS = 6 * 60_000;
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
  return {
    PATH: process.env.PATH ?? "/usr/bin:/bin",
    HOME: process.env.HOME ?? os.tmpdir(),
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

async function screenshot(page, dir, name) {
  if (dir !== null) {
    await page.screenshot({ path: path.join(dir, `${name}.png`) });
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

/** Opens Settings and checks the stored choice and the absent OLLO login. */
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
  await settled(dialog, label);
  await assertNoHorizontalOverflow(page, label);
  await axe(page, label);
  await page.keyboard.press("Escape");
  await gone(dialog);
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
  const tag = randomBytes(4).toString("hex");
  const engineEnv = childEnv({
    DATABASE_URL: process.env.DATABASE_URL ?? "",
    BIND_ADDR: "127.0.0.1:0",
    CROFFLE_WEB_ROOT: WEB_ROOT,
    CROFFLE_AI: "echo",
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

  // A node link pasted into the device form is refused like an invalid
  // token and stays unspent: nothing is created, and the node pairs with
  // the same link below. No screenshot is taken while a link is entered.
  const nodeLink = await pairingLink(engineEnv, origin, "node");
  const pairButton = page.getByRole("button", {
    name: "Pair device",
    exact: true,
  });
  await pairingField(page).fill(nodeLink);
  await pairButton.click();
  await visible(page.getByRole("main").getByRole("alert"));
  await until(
    "the pairing form to accept input again",
    async () =>
      (await pairingField(page).isEnabled()) && (await pairButton.isEnabled()),
  );
  check(
    (await pairingField(page).getAttribute("aria-invalid")) === "true",
    "the refused node link is not reported on the pairing field",
  );
  check(
    (await devices(engineEnv)).length === 0,
    "a node link in the device form created a device or node",
  );
  const refused = await storageSnapshot(page);
  check(
    refused.keys.length === 0 && refused.records === 0,
    "a refused node link left stored credentials",
  );
  await assertNoKeyInDom(page, "after a refused node link");
  log("a node link was refused by the device pairing form");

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

  // Node: paired through the operator CLI on stdin, granted in the app.
  const nodeState = path.join(work, "node-state");
  const nodeRoot = path.join(work, "node-root");
  await fs.mkdir(nodeState, { mode: 0o700 });
  await fs.mkdir(nodeRoot, { mode: 0o700 });
  const keep = path.join(nodeRoot, "e2e-keep.txt");
  await fs.writeFile(keep, "kept until an approved removal\n");
  const nodeEnv = childEnv({
    CROFFLE_NODE_STATE: path.join(nodeState, "node.json"),
    CROFFLE_NODE_ROOT: nodeRoot,
    CROFFLE_NODE_SCOPES: "shell,files,screen",
    CROFFLE_VNC_PORT: String(rfb.port),
  });
  const paired = await run("croffle-node pair", NODE_BIN, ["pair"], {
    env: nodeEnv,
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
  log("the node paired with the link the device form refused");
  const node = service("croffle-node", NODE_BIN, ["run"], nodeEnv);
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

  // No room is linked for any platform: /say is refused and never stored.
  const say = `/say slack e2e ${tag}`;
  await send(page, say);
  await visible(
    page.getByRole("alert").filter({
      hasText: "The engine could not finish this request.",
    }),
  );
  await sleep(1_000);
  check(
    (await chat.getByText(say, { exact: true }).count()) === 0,
    "a refused /say was stored",
  );
  log("/say to an unlinked platform was refused");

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
