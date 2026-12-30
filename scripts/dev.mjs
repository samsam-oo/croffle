// `pnpm dev`: the Vite dev server (web/dev.mjs) on the host, and the
// development database and a debug engine in Docker (deploy/compose.dev.yaml,
// Compose project croffle-hot). The engine container watches its sources,
// rebuilds, and restarts the engine itself (scripts/dev-engine.mjs); a failed
// build keeps the last good engine running. It is published only on
// 127.0.0.1:3000. The container of the bots' default browser is built and
// started in the background; without it everything else still works. Ctrl-C
// (or SIGTERM, or a fatal error) stops the web server and the engine and
// browser containers; the database keeps running.
//
// `pnpm dev:pair [ORIGIN]`: prints a one-time device pairing link for the
// development engine, on ORIGIN (default http://127.0.0.1:5173). With
// `pnpm dev` running it runs the engine's CLI in that container; otherwise it
// starts the database and builds and runs the CLI in a one-off container.
// Either way it never retries, so each run creates at most one link, and
// never runs the CLI installer or builds or starts the browser.
//
// Compose settings of the shell never apply: the project, env file, and
// compose file are always passed explicitly, and COMPOSE_* variables and the
// database passwords are removed from the environment Compose sees. The
// passwords live only in .env.hot in the repository root (git-ignored, mode
// 0600), generated on first use and never read or printed here, so they
// never reach the web server. Optional CROFFLE_SECRET_KEY and
// CROFFLE_RUNTIME_PASSWORD from the shell are passed to docker only.
//
// Private state lives outside the repository in CROFFLE_DEV_HOME,
// croffle-hot/ under $XDG_DATA_HOME (when absolute and existing) or
// ~/.local/share, mode 0700: ai/ (the engine's AI accounts), ai.secrets/
// (its generated encryption key, never read here), cache/ (Cargo home and
// target directory, and in croffle-browser/ the socket between the engine
// and the default browser), workspace/ (copies of the root Cargo.toml and
// Cargo.lock, mounted with engine/, proto/, native/, and node/ as the
// container's workspace), and dev.pid (the lock of the running `pnpm dev`).

import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { readFileSync, statSync, unlinkSync, watch } from 'node:fs';
import { chmod, mkdir, readFile, rename, stat, unlink, writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { homedir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startWeb } from '../web/dev.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const ENV_FILE = '.env.hot';
const COMPOSE = ['compose', '-p', 'croffle-hot', '--env-file', ENV_FILE, '-f', 'deploy/compose.dev.yaml'];
const SECRET_NAMES = ['POSTGRES_PASSWORD', 'CROFFLE_DB_PASSWORD'];
// Taken out of this process's environment, which the web server and its
// tools share; composeEnv() hands it to docker.
const SECRET_KEY = process.env.CROFFLE_SECRET_KEY;
const RUNTIME_PASSWORD = process.env.CROFFLE_RUNTIME_PASSWORD;
delete process.env.CROFFLE_SECRET_KEY;
delete process.env.CROFFLE_RUNTIME_PASSWORD;
const ENGINE_HOST = '127.0.0.1';
const ENGINE_PORT = 3000;
const PAIR_ORIGIN = 'http://127.0.0.1:5173';
// The engine binary inside the container (CARGO_TARGET_DIR=/cache/target),
// and where the same file is on the host.
const ENGINE_BINARY = '/cache/target/debug/croffle-engine';
const ENGINE_BINARY_HOST = ['cache', 'target', 'debug', 'croffle-engine'];
// Root manifests mirrored into workspace/, and the directories mounted over
// its empty subdirectories.
const MANIFESTS = ['Cargo.toml', 'Cargo.lock'];
const MOUNTS = ['engine', 'proto', 'native', 'node'];
const DEBOUNCE_MS = 100;
const STOP_TIMEOUT_MS = 10_000;
// Compose stops the container (stop grace period included) before this runs out.
const ENGINE_STOP_TIMEOUT_MS = 30_000;
const DEV_HOME = devHome();
const DB_STOP = `docker ${COMPOSE.join(' ')} stop`;
const ENGINE_STOP = `docker ${COMPOSE.join(' ')} stop engine`;
const BROWSER_BUILD = `docker ${COMPOSE.join(' ')} build browser`;
const BROWSER_STOP = `docker ${COMPOSE.join(' ')} stop browser`;

const children = new Set();
let stopping = false;
let forced = false;
let web = null;
let engine = null;
let browser = null;
let manifestWatcher = null;
let debounce = null;
let lockFile = null;

const log = (message) => console.error(`[dev] ${message}`);

// Starts a child in its own process group, so stopping it also stops what
// it started; `stopSignal` is the signal that asks it to stop gracefully.
function spawnGroup(command, args, options, stopSignal = 'SIGTERM') {
  const child = spawn(command, args, { cwd: root, detached: true, ...options });
  child.stopSignal = stopSignal;
  children.add(child);
  child.exited = new Promise((resolve) => {
    child.once('error', (error) => {
      log(`${command}: ${error.message}`);
      resolve(null);
    });
    child.once('exit', (code, signal) => resolve(signal ?? code));
  }).finally(() => children.delete(child));
  return child;
}

function signalGroup(child, signal) {
  if (child.pid === undefined) return;
  try {
    process.kill(-child.pid, signal);
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
}

// Resolves to whether the child stopped before the timeout; after it, the
// child's group is killed.
async function stop(child, timeout = STOP_TIMEOUT_MS) {
  if (!children.has(child)) return true;
  signalGroup(child, child.stopSignal);
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    signalGroup(child, 'SIGKILL');
  }, timeout);
  await child.exited;
  clearTimeout(timer);
  return !timedOut;
}

// Last resort on any exit: nothing started here outlives this process, and
// the lock goes with it.
process.on('exit', () => {
  for (const child of children) signalGroup(child, 'SIGKILL');
  releaseLock();
});

// Stops the engine container through its `compose up`; if that does not
// exit in time, stops the container directly. Never touches the database.
async function stopEngine() {
  if (await stop(engine, ENGINE_STOP_TIMEOUT_MS)) return;
  log('the engine did not stop in time; stopping its container');
  const result = await spawnGroup('docker', [...COMPOSE, 'stop', 'engine'], {
    env: composeEnv(),
    stdio: ['ignore', 'inherit', 'inherit'],
  }).exited;
  if (result !== 0) log(`could not stop the engine container (${result}); stop it with: ${ENGINE_STOP}`);
}

// Builds and starts the default browser's container without holding up or
// ending anything else. Quiet, because its build runs beside the engine's.
function startBrowser() {
  log("starting the bots' default browser in the background; its first image build takes several minutes");
  browser = spawnGroup(
    'docker',
    [...COMPOSE, '--progress', 'quiet', 'up', '--detach', '--build', '--no-deps', 'browser'],
    { env: composeEnv(), stdio: ['ignore', 'inherit', 'inherit'] },
    'SIGINT',
  );
  browser.exited.then((result) => {
    if (stopping) return;
    if (result === 0) log("the bots' default browser is running");
    else log(`the default browser did not start (${result}); the rest keeps running. Check its build with: ${BROWSER_BUILD}`);
  });
}

// Cancels a start still under way, then stops the container, which runs
// detached. Compose gives the browsers their stop grace period to save the
// bots' profiles.
async function stopBrowser() {
  await stop(browser);
  const result = await spawnGroup('docker', [...COMPOSE, 'stop', 'browser'], {
    env: composeEnv(),
    stdio: ['ignore', 'inherit', 'inherit'],
  }).exited;
  if (result !== 0) log(`could not stop the browser container (${result}); stop it with: ${BROWSER_STOP}`);
}

async function shutdown(code) {
  if (stopping) {
    // A second signal makes Compose kill the engine container at once; a
    // third leaves immediately.
    if (forced || !engine || !children.has(engine)) process.exit(code);
    forced = true;
    signalGroup(engine, 'SIGINT');
    return;
  }
  stopping = true;
  clearTimeout(debounce);
  manifestWatcher?.close();
  await Promise.all([
    ...[...children].filter((child) => child !== browser).map((child) => (child === engine ? stopEngine() : stop(child))),
    browser && stopBrowser(),
    web?.close().catch((error) => log(`web: ${error.message}`)),
  ]);
  process.exit(code);
}

const onTerminate = () => shutdown(143);
process.on('SIGINT', () => shutdown(130));
process.on('SIGTERM', onTerminate);

// The environment of every docker command: the shell's, without Compose
// settings and the passwords (which would override .env.hot), plus the
// engine's key and runtime password when the shell set them, where the engine
// container keeps its state, and which user it runs as.
function composeEnv() {
  const env = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (!name.startsWith('COMPOSE_') && !SECRET_NAMES.includes(name)) env[name] = value;
  }
  if (SECRET_KEY) env.CROFFLE_SECRET_KEY = SECRET_KEY;
  if (RUNTIME_PASSWORD) env.CROFFLE_RUNTIME_PASSWORD = RUNTIME_PASSWORD;
  return {
    ...env,
    CROFFLE_DEV_UID: String(process.getuid()),
    CROFFLE_DEV_GID: String(process.getgid()),
    CROFFLE_DEV_HOME: DEV_HOME,
  };
}

function devHome() {
  const data = process.env.XDG_DATA_HOME;
  const useData = data && isAbsolute(data) && statSync(data, { throwIfNoEntry: false })?.isDirectory();
  return join(useData ? data : join(homedir(), '.local', 'share'), 'croffle-hot');
}

async function run(command, args, options = {}) {
  const result = await spawnGroup(command, args, { stdio: ['ignore', 'inherit', 'inherit'], ...options }).exited;
  if (result !== 0) throw new Error(`${command} ${args.join(' ')} failed (${result})`);
}

function compose(...args) {
  return run('docker', [...COMPOSE, ...args], { env: composeEnv() });
}

// Creates the private directories (mode 0700), changing the mode only where
// it differs. Only the browser's socket directory is open to every user,
// with the sticky bit: the browser's container runs as another user than the
// engine's, and the private directories above it keep everyone else out.
async function prepareHome() {
  const home = DEV_HOME;
  const workspace = join(home, 'workspace');
  const dirs = [
    home,
    ...['ai', 'ai.secrets', 'cache'].map((dir) => join(home, dir)),
    workspace,
    ...MOUNTS.map((dir) => join(workspace, dir)),
  ].map((dir) => [dir, 0o700]);
  dirs.push([join(home, 'cache', 'croffle-browser'), 0o1777]);
  for (const [dir, mode] of dirs) {
    await mkdir(dir, { recursive: true, mode });
    if (((await stat(dir)).mode & 0o7777) !== mode) await chmod(dir, mode);
  }
  return home;
}

// Creates .env.hot with random passwords once; never reads it.
async function ensureEnvFile() {
  const generated = SECRET_NAMES.map((name) => `${name}=${randomBytes(32).toString('hex')}\n`);
  try {
    await writeFile(
      join(root, ENV_FILE),
      ['# Private passwords of the pnpm dev database; generated once, never commit.\n', ...generated].join(''),
      { flag: 'wx', mode: 0o600 },
    );
  } catch (error) {
    if (error.code !== 'EEXIST') throw error;
  }
}

// Copies the root manifests into workspace/, each replaced atomically and
// only when its content differs, so a concurrent `pnpm dev:pair` and the
// container's watcher never see a partial or needlessly rewritten file.
async function mirrorManifests(home) {
  await Promise.all(
    MANIFESTS.map(async (name) => {
      const source = await readFile(join(root, name));
      const target = join(home, 'workspace', name);
      try {
        if ((await readFile(target)).equals(source)) return;
      } catch (error) {
        if (error.code !== 'ENOENT') throw error;
      }
      // Outside workspace/, so the container never sees it.
      const temporary = join(home, `.${name}.${process.pid}.tmp`);
      await writeFile(temporary, source, { mode: 0o600 });
      await rename(temporary, target);
    }),
  );
}

// Watches the repository root itself, so that editors that save by renaming
// a new file into place are still seen.
function watchManifests(home) {
  manifestWatcher = watch(root, (_event, name) => {
    if (name !== null && !MANIFESTS.includes(name)) return;
    clearTimeout(debounce);
    debounce = setTimeout(() => {
      mirrorManifests(home).catch((error) => log(`mirroring the Cargo manifests: ${error.message}`));
    }, DEBOUNCE_MS);
  });
  manifestWatcher.on('error', (error) => log(`watching the Cargo manifests: ${error.message}`));
}

// Whether `pid` is a running launcher; where /proc exists, its command line
// must name this script, so a reused pid does not count.
function launcherRunning(pid) {
  try {
    process.kill(pid, 0);
  } catch (error) {
    if (error.code === 'ESRCH') return false;
    if (error.code !== 'EPERM') throw error;
  }
  try {
    return readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes('dev.mjs');
  } catch {
    return true;
  }
}

// One `pnpm dev` at a time: a second one would take over the engine
// container of the first.
async function acquireLock(home) {
  const file = join(home, 'dev.pid');
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      await writeFile(file, `${process.pid}\n`, { flag: 'wx', mode: 0o600 });
      lockFile = file;
      return;
    } catch (error) {
      if (error.code !== 'EEXIST') throw error;
    }
    const content = await readFile(file, 'utf8').catch(() => '');
    const pid = /^\d+\n$/.test(content) ? Number(content) : null;
    if (pid === null || launcherRunning(pid)) break;
    await unlink(file).catch((error) => {
      if (error.code !== 'ENOENT') throw error;
    });
  }
  throw new Error(`another pnpm dev is already running (lock ${file}; remove it if none is)`);
}

function releaseLock() {
  if (lockFile === null) return;
  try {
    if (readFileSync(lockFile, 'utf8') === `${process.pid}\n`) unlinkSync(lockFile);
  } catch {
    // Already gone.
  }
  lockFile = null;
}

function portFree(port, host) {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', (error) => (error.code === 'EADDRINUSE' ? resolve(false) : reject(error)));
    server.listen(port, host, () => server.close(() => resolve(true)));
  });
}

// The `docker ps` status of the running engine container of `pnpm dev`
// (never a one-off `dev:pair` container), or null.
async function engineStatus() {
  const child = spawnGroup(
    'docker',
    [
      'ps',
      '--filter',
      'label=com.docker.compose.project=croffle-hot',
      '--filter',
      'label=com.docker.compose.service=engine',
      '--filter',
      'label=com.docker.compose.oneoff=False',
      '--filter',
      'status=running',
      '--format',
      '{{.Status}}',
    ],
    { env: composeEnv(), stdio: ['ignore', 'pipe', 'inherit'] },
  );
  let output = '';
  child.stdout.setEncoding('utf8').on('data', (chunk) => (output += chunk));
  const result = await child.exited;
  if (result !== 0) throw new Error(`docker ps failed (${result})`);
  return output.trim() || null;
}

async function dev() {
  const home = await prepareHome();
  await acquireLock(home);
  if (!(await portFree(ENGINE_PORT, ENGINE_HOST))) {
    if ((await engineStatus()) === null) {
      throw new Error(`${ENGINE_HOST}:${ENGINE_PORT} is already in use; stop that process first`);
    }
    log('taking over the engine container left running by an earlier pnpm dev');
  }
  await ensureEnvFile();
  await mirrorManifests(home);
  watchManifests(home);
  await compose('up', '--detach', '--wait', 'postgres');
  if (stopping) return;
  log(`the database keeps running after Ctrl-C; stop it with: ${DB_STOP}`);
  await run('pnpm', ['--dir', 'web', 'run', 'codegen']);
  if (stopping) return;
  const sigterm = process.listeners('SIGTERM');
  const stdinEnd = process.stdin.listeners('end');
  web = await startWeb();
  // Vite exits as soon as the web server closes on SIGTERM, and on the end
  // of stdin, which would cut the engine's graceful stop short or stop
  // everything when stdin is not a terminal; this process owns the shutdown.
  for (const listener of process.listeners('SIGTERM')) {
    if (!sigterm.includes(listener)) process.off('SIGTERM', listener);
  }
  for (const listener of process.stdin.listeners('end')) {
    if (!stdinEnd.includes(listener)) process.stdin.off('end', listener);
  }
  if (stopping) return;
  startBrowser();
  // Build the shared dev image before running its one-shot installer.
  await compose('build', 'engine');
  if (stopping) return;
  await compose('run', '--rm', '-T', '--no-deps', 'cli');
  if (stopping) return;
  // Attached: SIGINT stops only the engine. --no-deps leaves the database
  // running and avoids a second installer run.
  engine = spawnGroup(
    'docker',
    [...COMPOSE, 'up', '--no-build', '--no-deps', 'engine'],
    { env: composeEnv(), stdio: ['ignore', 'inherit', 'inherit'] },
    'SIGINT',
  );
  log('set up the owner or pair another device: pnpm dev:pair http://<LAN-IP>:5173');
  const result = await engine.exited;
  if (stopping) return;
  log(`the engine container stopped (${result})`);
  await shutdown(typeof result === 'number' && result !== 0 ? result : 1);
}

async function engineReady(home) {
  const status = await engineStatus();
  if (status === null || /\((unhealthy|health: starting)\)/.test(status)) return false;
  try {
    return (await stat(join(home, ...ENGINE_BINARY_HOST))).isFile();
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
}

async function pair(origin = PAIR_ORIGIN) {
  const home = await prepareHome();
  const env = composeEnv();
  const stdio = ['ignore', 'inherit', 'inherit'];
  let child;
  if (await engineReady(home)) {
    child = spawnGroup('docker', [...COMPOSE, 'exec', '-T', 'engine', ENGINE_BINARY, 'pair', 'device', origin], {
      env,
      stdio,
    });
  } else {
    await ensureEnvFile();
    await mirrorManifests(home);
    await compose('up', '--detach', '--wait', 'postgres');
    if (stopping) return;
    child = spawnGroup('docker', [...COMPOSE, 'run', '--rm', '-T', '--no-deps', '--build', 'engine', 'pair', origin], {
      env,
      stdio,
    });
  }
  const result = await child.exited;
  if (stopping) return;
  await shutdown(typeof result === 'number' ? result : 1);
}

const args = process.argv.slice(2).filter((arg, index) => !(index === 0 && arg === '--'));
let main;
if (args.length === 0) main = dev;
else if (args[0] === 'pair' && args.length <= 2) main = () => pair(args[1]);
else {
  console.error('usage: node scripts/dev.mjs [pair [ORIGIN]]');
  process.exit(2);
}
main().catch((error) => {
  // Failures caused by a shutdown in progress are its own.
  if (stopping) return undefined;
  log(error.message);
  return shutdown(1);
});
