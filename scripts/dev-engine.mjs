// Entry point of the `engine` service in deploy/compose.dev.yaml, run inside
// that container (never on the host) from /src, where the workspace sources
// are mounted read-only and Cargo builds into /cache.
//
// No arguments: builds the debug engine and runs it, then rebuilds and
// restarts it whenever its Rust, migration, protobuf, or Cargo sources, or
// the Markdown guides compiled into it, change. A failed build keeps the
// last good engine running. A successful build never cuts a reply short:
// the running engine gets SIGUSR1, keeps serving (follow-ups and approvals
// included), starts no automatic turn, lets every reply finish (no time
// limit beyond the engine's own turn limit), and exits once nothing is left;
// only then does the new build start. Changes saved meanwhile are built
// while it drains, and the newest successful build is the one started.
// SIGINT or SIGTERM (Ctrl-C or `docker compose stop`) stops the build and
// the engine at once.
//
// `pair [ORIGIN]`: builds once and prints a one-time device pairing link for
// the development engine, on ORIGIN (default http://127.0.0.1:5173).
//
// Cargo and build scripts never get DATABASE_URL, CROFFLE_RUNTIME_PASSWORD or
// CROFFLE_SECRET_KEY in their environment; only the engine does.

import { spawn } from 'node:child_process';
import { watch } from 'node:fs';
import { join } from 'node:path';

const PAIR_ORIGIN = 'http://127.0.0.1:5173';
const DEBOUNCE_MS = 300;
// Below Docker's default 10 s stop timeout, so this process always finishes
// its own shutdown before Docker kills the container.
const STOP_TIMEOUT_MS = 8_000;
const ENGINE = join(process.env.CARGO_TARGET_DIR, 'debug', 'croffle-engine');

// Sources whose change needs a new engine binary, relative to /src:
// directories watched recursively, and files watched through their directory
// so that editors that save by renaming a new file into place are still seen.
const SOURCE_DIRS = [
  'engine/crates',
  'engine/src',
  'engine/migrations',
  'node/channel/src',
  'node/provider/src',
  'proto/croffle',
  'proto/src',
];
const SOURCE_FILE = /\.(rs|sql|proto|md)$/;
const MANIFESTS = {
  '.': ['Cargo.toml', 'Cargo.lock'],
  engine: ['Cargo.toml'],
  'engine/crates/ai': ['Cargo.toml'],
  'engine/crates/channels': ['Cargo.toml'],
  'engine/crates/core': ['Cargo.toml', 'build.rs'],
  'engine/crates/records': ['Cargo.toml'],
  'engine/crates/services': ['Cargo.toml'],
  'engine/crates/tools': ['Cargo.toml'],
  proto: ['Cargo.toml', 'build.rs'],
  native: ['Cargo.toml'],
  node: ['Cargo.toml'],
  'node/channel': ['Cargo.toml'],
  'node/provider': ['Cargo.toml'],
};

const buildEnv = { ...process.env };
delete buildEnv.DATABASE_URL;
delete buildEnv.CROFFLE_RUNTIME_PASSWORD;
delete buildEnv.CROFFLE_SECRET_KEY;

const children = new Set();
const watchers = [];
let stopping = false;
let engine = null;
let dirty = true;
let wake = null;
let debounce = null;

const log = (message) => console.error(`[dev-engine] ${message}`);

// Starts a child in its own process group, so stopping it also stops what
// it started (rustc, build scripts, CLIs).
function spawnGroup(command, args, options) {
  const child = spawn(command, args, { detached: true, ...options });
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

async function stop(child) {
  if (!children.has(child)) return;
  signalGroup(child, 'SIGTERM');
  const timer = setTimeout(() => signalGroup(child, 'SIGKILL'), STOP_TIMEOUT_MS);
  await child.exited;
  clearTimeout(timer);
}

// Last resort on any exit: nothing started here outlives this process.
process.on('exit', () => {
  for (const child of children) signalGroup(child, 'SIGKILL');
});

async function shutdown(code) {
  if (stopping) process.exit(code);
  stopping = true;
  if (engine || children.size > 0) log('stopping');
  clearTimeout(debounce);
  for (const watcher of watchers) watcher.close();
  wake?.();
  await Promise.all([...children].map(stop));
  process.exit(code);
}

process.on('SIGINT', () => shutdown(130));
process.on('SIGTERM', () => shutdown(143));

// Builds the engine and its `croffle-channel` helper incrementally; resolves
// to whether the build succeeded.
async function build() {
  const child = spawnGroup('cargo', ['build', '--locked', '-p', 'croffle-engine', '--bins'], {
    env: buildEnv,
    stdio: ['ignore', 'inherit', 'inherit'],
  });
  return (await child.exited) === 0;
}

function startEngine() {
  const child = spawnGroup(ENGINE, [], { stdio: ['ignore', 'inherit', 'inherit'] });
  engine = child;
  child.exited.then((result) => {
    // Whatever the engine leaves behind (an AI CLI of a crashed engine)
    // goes with it, before another process can reuse its group ID.
    signalGroup(child, 'SIGKILL');
    if (engine !== child) return;
    engine = null;
    if (stopping) return;
    // An engine built without the drain handler dies of SIGUSR1 at once.
    if (result === 'SIGUSR1') log('engine exited on SIGUSR1 without draining (built without drain support)');
    else if (child.draining) log(`engine exited (${result}) after draining`);
    else log(`engine exited (${result}); save a source file to rebuild and restart it`);
    wake?.();
  });
}

// Asks the engine, and only the engine (its AI CLIs keep running), to
// finish the replies it accepted and exit.
function drain(child) {
  if (child.draining) return;
  child.draining = true;
  log('waiting for running replies to finish before restarting the engine');
  try {
    process.kill(child.pid, 'SIGUSR1');
  } catch (error) {
    if (error.code !== 'ESRCH') throw error;
  }
}

function changed() {
  clearTimeout(debounce);
  debounce = setTimeout(() => {
    dirty = true;
    wake?.();
  }, DEBOUNCE_MS);
}

function watchSources() {
  const add = (dir, options, relevant) => {
    const watcher = watch(dir, options, (_event, name) => {
      if (name === null || relevant(name)) changed();
    });
    watcher.on('error', (error) => log(`watching ${dir}: ${error.message}`));
    watchers.push(watcher);
  };
  for (const dir of SOURCE_DIRS) add(dir, { recursive: true }, (name) => SOURCE_FILE.test(name));
  for (const [dir, names] of Object.entries(MANIFESTS)) add(dir, {}, (name) => names.includes(name));
}

// One build at a time. A successful build replaces the engine once the
// running one has drained; changes made during a build or a drain trigger
// another build right away, and a failed one leaves the last successful
// build (still on disk, as Cargo replaces the binary only on success)
// waiting to start.
async function supervise() {
  let ready = false;
  while (!stopping) {
    if (!dirty && !(ready && !engine)) await new Promise((resolve) => (wake = resolve));
    wake = null;
    if (stopping) return;
    if (dirty) {
      dirty = false;
      log('building the engine');
      const built = await build();
      if (stopping) return;
      if (built) ready = true;
      else if (ready) log('build failed; the last successful build starts once the engine has drained');
      else log(engine ? 'build failed; the previous engine keeps running' : 'build failed; fix it and save to retry');
    }
    if (!ready) continue;
    if (engine) {
      drain(engine);
      continue;
    }
    ready = false;
    log(`starting the engine on ${process.env.BIND_ADDR}`);
    startEngine();
    if (dirty) log('sources changed during the build; rebuilding');
  }
}

async function dev() {
  watchSources();
  await supervise();
}

async function pair(origin = PAIR_ORIGIN) {
  log('building the engine');
  if (!(await build())) throw new Error('engine build failed');
  const child = spawnGroup(ENGINE, ['pair', 'device', origin], { stdio: ['ignore', 'inherit', 'inherit'] });
  const result = await child.exited;
  await shutdown(typeof result === 'number' ? result : 1);
}

const args = process.argv.slice(2);
let main;
if (args.length === 0) main = dev;
else if (args[0] === 'pair' && args.length <= 2) main = () => pair(args[1]);
else {
  console.error('usage: node /dev-engine.mjs [pair [ORIGIN]]');
  process.exit(2);
}
main().catch((error) => {
  log(error.message);
  return shutdown(1);
});
