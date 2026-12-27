// Run only on the disposable Windows runner, never in an operator profile.
// The app uses the real Windows user profile and Credential Manager. WebView2
// gets a fresh data directory and an ephemeral loopback CDP port per launch;
// neither setting goes into the package or the user's environment.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
} from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { startEngine } from "./smoke-engine.mjs";

if (
  process.platform !== "win32" ||
  process.env.GITHUB_ACTIONS !== "true" ||
  process.env.CROFFLE_SMOKE_RUNNER !== "github-hosted"
) {
  throw new Error("Requires a disposable GitHub-hosted Windows runner");
}
// Neither Playwright's API calls nor its errors are safe to log: they can
// contain the link filled into the input, URLs or other page contents.
delete process.env.DEBUG;
delete process.env.PWDEBUG;
const web = createRequire(new URL("../../web/package.json", import.meta.url));
const { chromium } = web("playwright");
const { encode } = web("uqr");
const config = join(process.env.APPDATA, "dev.croffle.client");
const saved = join(config, "server");
const timeout = 30_000;
let stage = "isolating the runner profile";
function requireState(ok) {
  if (!ok) throw new Error(stage);
}
async function until(test) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    const result = test();
    if (result) return result;
    await delay(100);
  }
  throw new Error(stage);
}

function credentials() {
  return execFileSync("cmdkey.exe", ["/list"], { encoding: "utf8" });
}
const target = (engine) => `${engine.origin}.croffle device key`;

async function withApp(check) {
  stage = "starting the installed app and attaching to WebView2";
  const folder = mkdtempSync(join(process.env.RUNNER_TEMP, "webview-"));
  // In particular, no CI credentials, app overrides, or user browser flags.
  const env = {};
  for (const name of [
    "APPDATA",
    "LOCALAPPDATA",
    "USERPROFILE",
    "USERNAME",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "SystemRoot",
    "SystemDrive",
    "WINDIR",
    "ComSpec",
    "PATH",
    "TEMP",
    "TMP",
  ])
    env[name] = process.env[name];
  env.WEBVIEW2_USER_DATA_FOLDER = folder;
  env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS =
    "--remote-debugging-port=0 --remote-debugging-address=127.0.0.1";
  const child = spawn(process.argv[2], [], { stdio: "ignore", env });
  try {
    await once(child, "spawn");
    const endpoint = await until(() => {
      requireState(child.exitCode === null);
      for (const dir of [join(folder, "EBWebView"), folder]) {
        const file = join(dir, "DevToolsActivePort");
        if (!existsSync(file)) continue;
        const [port, path] = readFileSync(file, "utf8").trim().split(/\r?\n/);
        if (
          /^\d+$/.test(port) &&
          /^\/devtools\/browser\/[a-f0-9-]+$/i.test(path)
        ) {
          return `ws://127.0.0.1:${port}${path}`;
        }
      }
    });
    const browser = await chromium.connectOverCDP(endpoint, {
      timeout,
      noDefaults: true,
    });
    const page = await until(
      () => browser.contexts().flatMap((context) => context.pages())[0],
    );
    page.setDefaultTimeout(timeout);
    await check(page);
    await browser.close();
  } finally {
    // Closing the window would hide it in the tray. End only this process
    // tree, so the next launch cannot reuse its webview or an in-memory key.
    if (child.pid && child.exitCode === null) {
      const exit = once(child, "exit");
      execFileSync("taskkill.exe", ["/PID", String(child.pid), "/T", "/F"], {
        stdio: "ignore",
      });
      await exit;
    }
    rmSync(folder, { recursive: true, force: true, maxRetries: 5 });
  }
}

const button = (page, name) => page.getByRole("button", { name, exact: true });
const settings = (page) =>
  button(
    page
      .getByRole("group", { name: "App controls", exact: true })
      .or(page.getByRole("navigation", { name: "Main", exact: true })),
    "Settings",
  );
async function setup(page, address) {
  await page
    .locator('html[data-croffle-windows="true"] #setup:not([hidden])')
    .waitFor();
  requireState((await page.locator("#address").inputValue()) === address);
}
async function connect(page, text) {
  await page.locator("#address").fill(text);
  await page.locator("#connect").click();
}
async function scan(page, engine) {
  // No live camera on the runner. Feed the photo picker an in-memory PNG,
  // never writing the link or its image to the runner's filesystem.
  const live = await page.evaluate(
    () => !!navigator.mediaDevices?.getUserMedia,
  );
  if (live) {
    await page.context().grantPermissions([]);
    await button(page, "Scan QR code").click();
    await page
      .locator("#scan-status")
      .filter({ hasText: /denied|unavailable/i })
      .waitFor();
  }
  const png = await page.evaluate(
    (rows) => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = rows.length * 6;
      const ctx = canvas.getContext("2d");
      rows.forEach((row, y) =>
        row.forEach((black, x) => {
          ctx.fillStyle = black ? "black" : "white";
          ctx.fillRect(x * 6, y * 6, 6, 6);
        }),
      );
      return canvas.toDataURL().split(",")[1];
    },
    encode(engine.link, { border: 4 }).data,
  );
  const [picker] = await Promise.all([
    page.waitForEvent("filechooser"),
    button(page, live ? "Use a photo" : "Scan QR code").click(),
  ]);
  await picker.setFiles({
    name: "device.png",
    mimeType: "image/png",
    buffer: Buffer.from(png, "base64"),
  });
  await setup(page, engine.origin);
  requireState(
    (await page.locator("#hint").innerText()).includes(engine.origin),
  );
  requireState(!engine.pairs && !engine.sessions && !engine.failed);
}
async function changeServer(page, engine) {
  stage = "returning through Settings to the local server chooser";
  await settings(page).click();
  await button(
    page.getByRole("navigation", { name: "Settings sections" }),
    "Server",
  ).click();
  await button(
    page.getByRole("region", { name: "Server", exact: true }),
    "Change server…",
  ).click();
  await setup(page, engine.origin);
}
async function paired(page, engine, previous = 0) {
  await until(() => engine.loaded > previous);
  await settings(page).waitFor();
  requireState(!engine.failed && engine.pairs === 1);
  requireState(new URL(page.url()).origin === engine.origin);
  await until(
    () => existsSync(saved) && readFileSync(saved, "utf8") === engine.origin,
  );
  requireState(credentials().includes(target(engine)));
  // Inspect only our clean app profile. Do not return any page data to logs.
  for (const file of readdirSync(config, {
    recursive: true,
    withFileTypes: true,
  })) {
    if (file.isFile()) {
      const text = readFileSync(join(file.parentPath, file.name), "utf8");
      requireState(!/pair=|[a-f0-9]{64}/i.test(text));
    }
  }
  requireState(
    await page.evaluate(
      async () =>
        document.documentElement.dataset.croffleWindows === "true" &&
        !location.hash &&
        !location.search &&
        !/pair=|[a-f0-9]{64}/i.test(
          JSON.stringify([localStorage, sessionStorage, document.cookie]),
        ) &&
        (await indexedDB.databases()).length === 0,
    ),
  );
}

async function smoke() {
  requireState(
    !existsSync(config) && !/croffle (device|node) key/i.test(credentials()),
  );
  const engines = [];
  try {
    engines.push(await startEngine());
    engines.push(await startEngine());
    const [first, second] = engines;
    await withApp(async (page) => {
      stage = "pairing the first origin through setup";
      await setup(page, "");
      await connect(page, first.link);
      await paired(page, first);
      await changeServer(page, first);
      stage = "discarding a scanned credential on edit";
      await scan(page, second);
      requireState(second.probes === 0);
      await page.locator("#address").clear();
      stage = "refusing the second origin without its own key";
      await connect(page, second.origin);
      await page
        .locator("#error")
        .filter({ hasText: /full pairing link/i })
        .waitFor();
      requireState(
        second.sessions === 0 &&
          !second.pairs &&
          !second.failed &&
          second.probes > 0,
      );
      requireState(readFileSync(saved, "utf8") === first.origin);
      stage = "pairing the second origin after reviewing the QR code";
      await scan(page, second);
      await button(page, "Connect").click();
      await paired(page, second);
    });
    const { sessions, probes } = second;
    await withApp(async (page) => {
      stage = "reopening the last server with its saved credential";
      await paired(page, second, sessions);
      requireState(second.probes === probes);
      await changeServer(page, second);
      stage = "returning to the first origin with its original key";
      const before = first.sessions;
      await connect(page, first.origin);
      await paired(page, first, before);
      requireState(!second.failed && second.pairs === 1);
    });
  } finally {
    await Promise.all(engines.map((engine) => engine.close()));
    for (const engine of engines) {
      if (credentials().includes(target(engine))) {
        execFileSync("cmdkey.exe", [`/delete:${target(engine)}`], {
          stdio: "ignore",
        });
      }
    }
    rmSync(config, { recursive: true, force: true });
  }
}

try {
  await smoke();
  console.log("Installed WebView2 app paired and restored both origins.");
} catch {
  console.error(`Windows smoke failed while ${stage}.`);
  process.exitCode = 1;
}
