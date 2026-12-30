#!/usr/bin/env node
/**
 * Manual smoke check of the real AI sign-in start against the pinned vendor
 * CLIs. Not part of `pnpm quality`: it needs Docker and network access
 * (the installer downloads the CLIs; Codex asks OpenAI for a device code).
 *
 *   node scripts/check-ai-login.mjs [--keep-image]
 *   node scripts/check-ai-login.mjs --image <ref>
 *
 * First install workspace dependencies and generate the shared RPC schemas:
 * `pnpm install --frozen-lockfile && pnpm --dir web run codegen`.
 * The script uses Node's WebSocket client, not a browser or an HTTP bridge.
 *
 * By default it builds deploy/engine.Dockerfile with a unique local tag
 * removed at the end unless `--keep-image` is given. Alternatively, supply
 * a local engine image. Both containers run the same inspected image.
 *
 * Everything else is throwaway and private to this run, deleted at the end
 * also after a failure or Ctrl-C:
 * - an installer container with no accounts, keys, or database access,
 *   downloading and verifying only the two AI CLIs in a fresh Docker volume. The
 *   engine mounts it read-only, first for offline version checks and
 *   then for the sign-ins;
 * - a 0700 directory in $XDG_RUNTIME_DIR (a tmpfs) or $TMPDIR for the
 *   AI home, key directory, and PostgreSQL;
 * - PostgreSQL from the host binaries (PG_BINDIR, `pg_config --bindir`,
 *   `initdb` on PATH, or the newest /usr/lib/postgresql/<n>/bin), listening
 *   only on a Unix socket in that directory (no TCP), with a non-superuser
 *   role owning the database, as in deploy/compose.yaml;
 * - one engine container named `croffle-dev-ai-login-<random>`, labelled for
 *   the croffle-dev Compose project, running as the current user (so the
 *   bind-mounted AI home, key directory, and socket need no ownership
 *   change), read-only, with every capability dropped, no-new-privileges,
 *   the /tmp tmpfs of deploy/compose.yaml, Docker's default bridge for
 *   outbound access, and its port published on 127.0.0.1 only.
 *
 * The run checks that the engine generated its encryption key as a 0600 file
 * in a 0700 directory next to the AI home. It sets up the owner, pairs two
 * devices, checks the roster is empty, creates a bot without a model and
 * one Claude Code and one Codex account, and for each: starts the sign-in
 * with typed AiLogin RPC (passing that bot), polls until the prompt is
 * complete, checks the link (https,
 * a known vendor sign-in page, no user info, port, or fragment) and, for
 * Codex, the device code shape, checks that the account's new profile
 * directory is a 0700 directory with a 32-hex name owned by the engine user,
 * that a second device can neither see nor take over the prompt, cancels,
 * and checks that the directory is cleaned before the cancel answers while
 * the account stays listed, then repeats start and cancel once to check that
 * a retry works. It then checks that the bot still has only the
 * unbound Auto step `{"provider":null,"account_id":null,"model":""}` (the
 * engine starts with an empty `CROFFLE_AI`) and that there is no
 * `settings_changed` event, and scans the database dump, the engine's
 * output, the PostgreSQL log, and the AI home for every link and code that
 * was shown, the pairing tokens, the device keys, the generated encryption
 * key, and credential-shaped text.
 *
 * Nothing is signed in: no link is opened and no code is submitted.
 * Links, codes, tokens, keys, and CLI output are kept in memory only and
 * never printed, logged, or put in a command line; findings are reported as
 * counts and labels only. The environment of every child excludes PG*,
 * DATABASE_URL, CROFFLE_RUNTIME_PASSWORD, and CROFFLE_SECRET_KEY; the engine
 * gets only the variables it needs.
 *
 * Exit status: 0 when every check passed, 1 on a failed check, 2 on a usage
 * error.
 */

import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  appendFile,
  lstat,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
} from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { callRpc, RpcMethod } from "../web/e2e/rpc.mjs";

const REPO = resolve(fileURLToPath(new URL("..", import.meta.url)));
const LABEL = "com.docker.compose.project=croffle-dev";
const PG_PORT = 5432;
const PG_SUPERUSER = "croffle";
const PG_ROLE = "croffle_engine";
const PG_DATABASE = "croffle";
/** Where the containers see their mounts. */
const CLI_ROOT = "/opt/croffle/cli";
const AI_HOME = "/var/lib/croffle/ai";
const KEY_DIR = `${AI_HOME}.secrets`;
const PG_SOCKET = "/run/croffle-pg";
const HEALTH_TIMEOUT_MS = 90_000;
const PROMPT_TIMEOUT_MS = 60_000;
const POLL_MS = 1_000;
/** Sign-in pages the engine may pass on, as host and path. */
const PAGES = {
  claude: [
    ["claude.ai", "/oauth/authorize"],
    ["claude.com", "/cai/oauth/authorize"],
    ["platform.claude.com", "/oauth/authorize"],
  ],
  codex: [["auth.openai.com", "/codex/device"]],
};
const DEVICE_CODE = /^[A-Z0-9]{4,12}(?:-[A-Z0-9]{4,12})+$/;
/** The only step of a bot without an AI account, exactly as listed. */
const UNBOUND_STEP = { provider: null, account_id: null, model: "" };
/** Credential-shaped text that must never be stored or logged. */
const CREDENTIAL_PATTERNS = [
  ["Anthropic key prefix", /sk-ant-/],
  ["OpenAI key prefix", /\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}/],
  ["JWT", /eyJ[A-Za-z0-9_-]{20,}\./],
  ["OAuth token field", /\b(?:refresh_token|access_token|id_token)\b/i],
  ["PKCE or OAuth state", /\b(?:code_challenge|code_verifier)\b|[?&]state=/],
  ["bearer credential", /\bBearer\s+[A-Za-z0-9._~+/-]{16,}/],
  [
    "vendor sign-in link",
    /https?:\/\/(?:[a-z0-9-]+\.)*(?:claude\.ai|claude\.com|openai\.com)\/(?:oauth|cai|codex)\//i,
  ],
];

const USAGE = `usage: node scripts/check-ai-login.mjs [--keep-image]
   or: node scripts/check-ai-login.mjs --image <ref>
  --keep-image    keep the locally built engine image
  --image <ref>   use an existing local engine image
Both modes download and verify both CLIs in a disposable volume.`;

class CheckFailure extends Error {}

function fail(message) {
  throw new CheckFailure(message);
}

function say(message) {
  console.log(`ai-login: ${message}`);
}

function ok(message) {
  console.log(`  ok  ${message}`);
}

function parseArgs(argv) {
  const options = { image: null, keepImage: false };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === "--image") {
      const ref = argv[(index += 1)];
      if (
        options.image ||
        !ref ||
        !/^[A-Za-z0-9][A-Za-z0-9._/:@-]{0,254}$/.test(ref)
      )
        return null;
      options.image = ref;
    } else if (arg === "--keep-image") {
      options.keepImage = true;
    } else {
      return null;
    }
  }
  if (options.image && options.keepImage) return null;
  return options;
}

/** The environment for host tools: no libpq, database, or key variables. */
function hostEnv(extra = {}) {
  const env = {};
  for (const [name, value] of Object.entries(process.env)) {
    if (
      name === "DATABASE_URL" ||
      name === "CROFFLE_RUNTIME_PASSWORD" ||
      name === "CROFFLE_SECRET_KEY" ||
      (name.startsWith("PG") && name !== "PG_BINDIR")
    ) {
      continue;
    }
    env[name] = value;
  }
  return { ...env, ...extra };
}

/**
 * Runs a command and captures its output in memory. Nothing is printed,
 * except a redacted tail of standard error when it fails and is not
 * `quiet` (commands whose output may hold CLI or database content are).
 * `inherit` streams to the terminal instead (only for the image build).
 */
function run(
  command,
  args,
  {
    env = hostEnv(),
    inherit = false,
    allowFailure = false,
    quiet = false,
  } = {},
) {
  return new Promise((done, reject) => {
    const child = spawn(command, args, {
      cwd: REPO,
      env,
      stdio: inherit
        ? ["ignore", "inherit", "inherit"]
        : ["ignore", "pipe", "pipe"],
    });
    const out = [];
    const err = [];
    child.stdout?.on("data", (chunk) => out.push(chunk));
    child.stderr?.on("data", (chunk) => err.push(chunk));
    child.on("error", (error) =>
      reject(
        new CheckFailure(
          `${command} could not start (${error.code ?? "error"})`,
        ),
      ),
    );
    child.on("close", (code) => {
      const result = {
        code,
        stdout: Buffer.concat(out).toString("utf8"),
        stderr: Buffer.concat(err).toString("utf8"),
      };
      if (code !== 0 && !allowFailure) {
        const detail = quiet
          ? ""
          : redact(result.stderr).trim().split("\n").slice(-3).join("\n    ");
        reject(
          new CheckFailure(
            `${command} ${args[0] ?? ""} exited with status ${code}${detail ? `:\n    ${detail}` : ""}`,
          ),
        );
      } else {
        done(result);
      }
    });
  });
}

/** Keeps only the shape of diagnostic text: no links, tokens, or codes. */
function redact(text) {
  return text
    .replace(/[a-z][a-z0-9+.-]*:\/\/\S+/gi, "<link>")
    .replace(/[A-Za-z0-9_+/=-]{16,}/g, "<redacted>")
    .replace(/\b[A-Z0-9]{4,}-[A-Z0-9]{4,}\b/g, "<redacted>");
}

// ---------------------------------------------------------------- PostgreSQL

async function findPgBindir() {
  const has = (dir) =>
    ["initdb", "pg_ctl", "createdb", "createuser", "pg_dump", "psql"].every(
      (tool) => existsSync(join(dir, tool)),
    );
  const candidates = [];
  if (process.env.PG_BINDIR) {
    candidates.push(process.env.PG_BINDIR);
  } else {
    const config = await run("pg_config", ["--bindir"], {
      allowFailure: true,
    }).catch(() => null);
    if (config?.code === 0) candidates.push(config.stdout.trim());
    const which = await run("sh", ["-c", "command -v initdb"], {
      allowFailure: true,
    });
    if (which.code === 0) candidates.push(resolve(which.stdout.trim(), ".."));
    if (existsSync("/usr/lib/postgresql")) {
      const versions = (await readdir("/usr/lib/postgresql"))
        .filter((name) => /^\d+$/.test(name))
        .sort((a, b) => Number(b) - Number(a));
      candidates.push(
        ...versions.map((version) => `/usr/lib/postgresql/${version}/bin`),
      );
    }
  }
  const dir = candidates.find(has);
  if (!dir) {
    fail(
      "PostgreSQL binaries not found; set PG_BINDIR to the directory with initdb, pg_ctl, createdb, createuser, pg_dump, and psql",
    );
  }
  return dir;
}

async function startPostgres(state) {
  const bin = await findPgBindir();
  state.pgBin = bin;
  const data = join(state.dir, "pg-data");
  const socket = join(state.dir, "pg");
  if (!/^[A-Za-z0-9._/-]+$/.test(socket) || socket.length + 16 > 103) {
    fail(
      "the temporary directory path is unsuitable for a Unix socket; set a shorter TMPDIR",
    );
  }
  await mkdir(socket, { mode: 0o700 });
  await run(join(bin, "initdb"), [
    `--pgdata=${data}`,
    `--username=${PG_SUPERUSER}`,
    "--auth=trust",
    "--encoding=UTF8",
    "--locale=C",
    "--no-sync",
  ]);
  // Trust is safe: no TCP listener, and the socket sits in a directory only
  // the current user (the engine container's user) can enter.
  await appendFile(
    join(data, "postgresql.conf"),
    [
      "",
      "# croffle AI login check: throwaway local cluster",
      "listen_addresses = ''",
      `port = ${PG_PORT}`,
      `unix_socket_directories = '${socket}'`,
      "unix_socket_permissions = 0700",
      "fsync = off",
      "synchronous_commit = off",
      "full_page_writes = off",
      "",
    ].join("\n"),
  );
  state.pgLog = join(state.dir, "postgres.log");
  await run(join(bin, "pg_ctl"), [
    `--pgdata=${data}`,
    `--log=${state.pgLog}`,
    "--wait",
    "--timeout=60",
    "--silent",
    "start",
  ]);
  state.pgData = data;
  const conn = [
    `--host=${socket}`,
    `--port=${PG_PORT}`,
    `--username=${PG_SUPERUSER}`,
  ];
  await run(join(bin, "createuser"), [
    ...conn,
    "--no-superuser",
    "--no-createdb",
    "--no-createrole",
    PG_ROLE,
  ]);
  await run(join(bin, "createuser"), [
    ...conn,
    "--no-superuser",
    "--no-createdb",
    "--no-createrole",
    "croffle_runtime",
  ]);
  await run(join(bin, "createdb"), [
    ...conn,
    `--owner=${PG_ROLE}`,
    PG_DATABASE,
  ]);
  await run(join(bin, "psql"), [
    ...conn,
    `--dbname=${PG_DATABASE}`,
    "--no-psqlrc",
    "--set=ON_ERROR_STOP=1",
    `--command=REVOKE ALL ON DATABASE ${PG_DATABASE} FROM PUBLIC; GRANT CONNECT ON DATABASE ${PG_DATABASE} TO croffle_runtime;`,
  ]);
  state.pgSocket = socket;
  state.pgConn = conn;
}

async function stopPostgres(state) {
  if (!state.pgData || !existsSync(join(state.pgData, "postmaster.pid")))
    return true;
  const result = await run(
    join(state.pgBin, "pg_ctl"),
    [`--pgdata=${state.pgData}`, "--mode=fast", "--wait", "--silent", "stop"],
    {
      allowFailure: true,
    },
  );
  return result.code === 0;
}

async function psql(state, sql) {
  const result = await run(
    join(state.pgBin, "psql"),
    [
      ...state.pgConn,
      `--dbname=${PG_DATABASE}`,
      "--no-psqlrc",
      "--quiet",
      "--tuples-only",
      "--no-align",
      "--set=ON_ERROR_STOP=1",
      `--command=BEGIN; SET LOCAL croffle.workspace = 'primary'; ${sql}; COMMIT`,
    ],
    { quiet: true },
  );
  return result.stdout;
}

// -------------------------------------------------------------------- Docker

function imageEnv(image, key) {
  const prefix = `${key}=`;
  return image.Config.Env?.find((v) => v.startsWith(prefix))?.slice(
    prefix.length,
  );
}

async function prepareImage(state, options) {
  let { image } = options;
  if (!image) {
    image = `croffle-engine:ai-login-${randomBytes(6).toString("hex")}`;
    say(`building ${image} from deploy/engine.Dockerfile`);
    await run(
      "docker",
      ["build", "--file", "deploy/engine.Dockerfile", "--tag", image, "."],
      { inherit: true },
    );
    if (!options.keepImage) state.builtImage = image;
  } else {
    say("using the supplied local image, not rebuilding from this checkout");
  }

  const inspect = await run("docker", ["image", "inspect", image]);
  const [engine] = JSON.parse(inspect.stdout);
  if (
    engine.Architecture !== imageEnv(engine, "TARGETARCH") ||
    engine.Config.Entrypoint?.[0] !== "/usr/local/bin/croffle-engine" ||
    !imageEnv(engine, "PATH")?.split(":").includes(`${CLI_ROOT}/bin`)
  )
    fail(
      "expected a croffle engine image with CLI support for its architecture",
    );
  const pins = {
    codex: imageEnv(engine, "CODEX_CLI_VERSION"),
    claude: imageEnv(engine, "CLAUDE_CLI_VERSION"),
  };
  for (const [cli, pin] of Object.entries(pins)) {
    if (!pin || !/^\d+\.\d+\.\d+$/.test(pin))
      fail(`engine image has no valid ${cli} version pin`);
  }
  // Use the inspected ID even if the local tag changes during the downloads.
  return { id: engine.Id, pins };
}

// Only one container runs at a time. Record it before creation so cleanup
// also covers an interrupted download or a half-failed docker run.
function containerArgs(state, installing = false) {
  state.container = `croffle-dev-ai-login-${randomBytes(6).toString("hex")}`;
  const mount = `--mount=type=volume,source=${state.volume},target=${CLI_ROOT}`;
  return [
    "run",
    "--pull=never",
    `--name=${state.container}`,
    `--label=${LABEL}`,
    "--label=org.croffle.check=ai-login",
    "--read-only",
    "--cap-drop=ALL",
    "--security-opt=no-new-privileges:true",
    ...(installing
      ? [
          "--user=65532:65532",
          "--tmpfs=/tmp:rw,nosuid,nodev,noexec,size=64m,uid=65532,gid=65532,mode=0700",
          "--env=HOME=/tmp",
          mount,
        ]
      : [
          `--user=${process.getuid()}:${process.getgid()}`,
          "--tmpfs=/tmp:rw,nosuid,nodev,noexec,size=16m,mode=1777",
          "--tmpfs=/usr/bin:ro,noexec,nosuid,nodev",
          "--tmpfs=/usr/sbin:ro,noexec,nosuid,nodev",
          `${mount},readonly,volume-nocopy`,
        ]),
  ];
}

async function installClis(state, { id, pins }) {
  say("downloading and verifying both CLIs in a throwaway volume");
  state.volume = `croffle-ai-login-${randomBytes(12).toString("hex")}`;
  await run("docker", ["volume", "create", state.volume]);
  await run(
    "docker",
    [
      ...containerArgs(state, true),
      "--rm",
      "--entrypoint=/usr/local/libexec/install-cli.sh",
      "--no-healthcheck",
      "--env=INSTALL_CODEX_CLI=1",
      "--env=INSTALL_CLAUDE_CLI=1",
      "--env=INSTALL_OP_CLI=0",
      "--env=INSTALL_DCLI_CLI=0",
      "--env=INSTALL_BWS_CLI=0",
      "--env=INSTALL_BW_CLI=0",
      id,
    ],
    { quiet: true },
  );
  state.container = null;

  // The installer deliberately succeeds on download failures so Compose
  // can start. This check needs both CLIs runnable as the engine user.
  for (const [cli, pin] of Object.entries(pins)) {
    const version = await run(
      "docker",
      [
        ...containerArgs(state),
        "--rm",
        "--network=none",
        "--env=HOME=/tmp",
        `--entrypoint=${CLI_ROOT}/bin/${cli}`,
        id,
        "--version",
      ],
      { allowFailure: true, quiet: true },
    );
    if (version.code !== 0 || !version.stdout.trim().split(/\s+/).includes(pin))
      fail(`${cli} ${pin} missing or unusable after installation`);
    state.container = null;
    ok(`${cli} ${pin} runs from the read-only volume`);
  }
}

async function startEngine(state, image) {
  const databaseUrl = `postgres://${PG_ROLE}@localhost:${PG_PORT}/${PG_DATABASE}?host=${PG_SOCKET}`;
  await run(
    "docker",
    [
      ...containerArgs(state),
      "--detach",
      `--mount=type=bind,source=${state.aiHome},target=${AI_HOME}`,
      `--mount=type=bind,source=${state.keyDir},target=${KEY_DIR}`,
      `--mount=type=bind,source=${state.pgSocket},target=${PG_SOCKET}`,
      "--publish=127.0.0.1::3000",
      "--env=DATABASE_URL",
      "--env=CROFFLE_AI=",
      image,
    ],
    { env: hostEnv({ DATABASE_URL: databaseUrl }) },
  );
  const name = state.container;
  const port = await run("docker", ["port", name, "3000/tcp"]);
  const match = /^127\.0\.0\.1:(\d+)$/m.exec(port.stdout);
  if (!match) fail("the engine port is not published on 127.0.0.1");
  state.base = `http://127.0.0.1:${match[1]}`;
  const deadline = Date.now() + HEALTH_TIMEOUT_MS;
  while (Date.now() < deadline) {
    const health = await fetch(`${state.base}/healthz`).catch(() => null);
    if (health?.status === 200) return;
    const running = await run(
      "docker",
      ["inspect", "--format", "{{.State.Running}}", name],
      { allowFailure: true },
    );
    if (running.stdout.trim() !== "true") break;
    await sleep(POLL_MS);
  }
  const logs = await run("docker", ["logs", "--tail=20", name], {
    allowFailure: true,
    quiet: true,
  });
  console.error(redact(`${logs.stdout}${logs.stderr}`));
  fail("the engine did not become healthy");
}

async function engineOutput(state) {
  const logs = await run("docker", ["logs", state.container], { quiet: true });
  return `${logs.stdout}${logs.stderr}`;
}

// ----------------------------------------------------------------------- API

/** Paired calls use real typed RPC, never an HTTP fallback. */
async function api(state, method, { key, body = undefined }) {
  return callRpc(state.base, key, method, body);
}

/** Pairing is the unauthenticated HTTP bootstrap exception. */
async function bootstrapPair(state, body) {
  const response = await fetch(`${state.base}/api/pair`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  const text = await response.text();
  let parsed = null;
  try {
    parsed = JSON.parse(text);
  } catch {
    parsed = null;
  }
  return { status: response.status, body: parsed };
}

/** The error code of a failed call, only when it is a plain code. */
function errorCode(answer) {
  const code = answer.body?.error;
  return typeof code === "string" && /^[a-z_]{1,32}$/.test(code)
    ? code
    : "no code";
}

async function expectOk(state, method, options, what) {
  const answer = await api(state, method, options);
  if (answer.status < 200 || answer.status > 299 || answer.body === null) {
    fail(`${what}: RPC status ${answer.status} (${errorCode(answer)})`);
  }
  return answer.body;
}

async function pairDevice(state, ownerProfile) {
  const pair = await run(
    "docker",
    [
      "exec",
      state.container,
      "croffle-engine",
      "pair",
      "device",
      "http://localhost:8080",
    ],
    { quiet: true },
  );
  const match = /#pair=([0-9a-f]{64})\s*$/m.exec(pair.stdout);
  if (!match) fail("`croffle-engine pair device` printed no pairing link");
  const token = match[1];
  state.secrets.push(token);
  const body = { token, kind: "device" };
  if (ownerProfile) {
    const probe = await bootstrapPair(state, body);
    if (probe.status !== 422)
      fail(`owner setup: expected HTTP 422, got HTTP ${probe.status}`);
    Object.assign(body, ownerProfile);
  }
  const answer = await bootstrapPair(state, body);
  if (answer.status !== 200 || answer.body === null)
    fail(`pairing: HTTP ${answer.status} (${errorCode(answer)})`);
  const paired = answer.body;
  if (typeof paired.key !== "string" || !/^[0-9a-f]{64}$/.test(paired.key))
    fail("pairing answered no device key");
  state.secrets.push(paired.key);
  return paired.key;
}

// ------------------------------------------------------------ Profile checks

/** The profile directory name the engine stored for `account`. */
async function profileName(state, account) {
  const name = (
    await psql(
      state,
      `SELECT dir FROM croffle.ai_accounts WHERE id = ${account}`,
    )
  ).trim();
  if (!/^[0-9a-f]{32}$/.test(name))
    fail("the account has no 32-hex profile directory name");
  return name;
}

/** Checks that `path` is a plain 0700 directory owned by the engine user. */
async function checkPrivateDir(path, what) {
  const info = await lstat(path).catch(() => fail(`${what} does not exist`));
  if (!info.isDirectory() || info.isSymbolicLink())
    fail(`${what} is not a plain directory`);
  if ((info.mode & 0o777) !== 0o700)
    fail(`${what} has mode ${(info.mode & 0o777).toString(8)}, not 700`);
  if (info.uid !== process.getuid())
    fail(`${what} is not owned by the engine user`);
}

/** Checks the key the engine generated, and has the leak scan look for it. */
async function checkGeneratedKey(state) {
  await checkPrivateDir(state.keyDir, "the key directory");
  const path = join(state.keyDir, "engine.key");
  const info = await lstat(path).catch(() =>
    fail("the engine generated no encryption key"),
  );
  if (!info.isFile()) fail("the encryption key is not a plain file");
  if ((info.mode & 0o777) !== 0o600)
    fail(
      `the encryption key has mode ${(info.mode & 0o777).toString(8)}, not 600`,
    );
  const value = await readFile(path, "utf8");
  if (!/^[0-9a-f]{64}$/i.test(value))
    fail("the encryption key is not exactly 64 hex characters");
  state.secrets.push(value);
  ok("encryption key generated next to the AI home (0600 in 0700)");
}

async function cleaned(state, name) {
  const path = join(state.aiHome, name);
  if (!existsSync(path)) return "removed";
  const entries = await readdir(path);
  return entries.length === 0 ? "emptied" : null;
}

// -------------------------------------------------------------- Sign-in flow

function checkLink(provider, link) {
  if (typeof link !== "string" || link.length > 2048)
    fail(`${provider}: no sign-in link or one that is too long`);
  let url;
  try {
    url = new URL(link);
  } catch {
    fail(`${provider}: the sign-in link does not parse`);
  }
  if (
    url.protocol !== "https:" ||
    url.username ||
    url.password ||
    url.port ||
    url.hash
  ) {
    fail(
      `${provider}: the sign-in link is not plain https without user info, port, or fragment`,
    );
  }
  if (
    !PAGES[provider].some(
      ([host, path]) => url.hostname === host && url.pathname === path,
    )
  ) {
    fail(
      `${provider}: the sign-in link is not on a known ${provider} sign-in page`,
    );
  }
  // Claude Code's short link carries one opaque token as its whole query.
  if (
    url.hostname === "claude.ai" &&
    !/^\?[A-Za-z0-9_-]{16,256}$/.test(url.search)
  ) {
    fail("claude: the claude.ai sign-in link query is not one opaque token");
  }
  return `${url.hostname}${url.pathname}${url.search ? " (query not shown)" : ""}`;
}

/** Starts or retries a sign-in and waits until its prompt is complete. */
async function startSignIn(state, key, provider, account, botId) {
  const start = await expectOk(
    state,
    RpcMethod.AI_LOGIN,
    { key, body: { account_id: account, action: "start", bot_id: botId } },
    `${provider}: start`,
  );
  let prompt = start;
  const deadline = Date.now() + PROMPT_TIMEOUT_MS;
  const complete = (answer) =>
    typeof answer.url === "string" &&
    (provider !== "codex" || typeof answer.code === "string");
  while (!complete(prompt)) {
    if (prompt.phase !== "waiting")
      fail(
        `${provider}: the sign-in ended (${String(prompt.phase).slice(0, 16)}) before showing its prompt`,
      );
    if (Date.now() > deadline)
      fail(
        `${provider}: no complete sign-in prompt within ${PROMPT_TIMEOUT_MS / 1000}s`,
      );
    await sleep(POLL_MS);
    prompt = await expectOk(
      state,
      RpcMethod.AI_LOGIN,
      { key, body: { account_id: account, action: "poll" } },
      `${provider}: poll`,
    );
  }
  if (prompt.phase !== "waiting")
    fail(`${provider}: the prompt is not in the waiting phase`);
  state.secrets.push(prompt.url);
  const query = new URL(prompt.url).search.slice(1);
  if (query.length >= 8) state.secrets.push(query);
  const page = checkLink(provider, prompt.url);
  if (provider === "codex") {
    if (!DEVICE_CODE.test(prompt.code) || prompt.code.length > 32)
      fail("codex: the device code does not have the expected shape");
    state.secrets.push(prompt.code);
  } else if (prompt.code !== null && prompt.code !== undefined) {
    fail("claude: the prompt carries a device code");
  }
  return page;
}

async function checkProvider(state, keys, provider, label, botId) {
  const [key, other] = keys;
  const created = await expectOk(
    state,
    RpcMethod.AI_ACCOUNT_CREATE,
    { key, body: { provider, label } },
    `${provider}: create account`,
  );
  const account = created.id;
  if (!Number.isSafeInteger(account) || account <= 0)
    fail(`${provider}: account creation answered no ID`);
  const dir = await profileName(state, account);
  ok(`${provider}: account ${account} created as "${label}"`);

  for (const attempt of ["first start", "retry"]) {
    const page = await startSignIn(state, key, provider, account, botId);
    ok(
      `${provider} ${attempt}: link on ${page}${provider === "codex" ? ", device code has the expected shape" : ""}`,
    );
    await checkPrivateDir(state.aiHome, "the AI home");
    await checkPrivateDir(
      join(state.aiHome, dir),
      `${provider}: the profile directory`,
    );
    ok(
      `${provider} ${attempt}: profile directory is 0700, 32-hex, owned by the engine user`,
    );

    const peek = await api(state, RpcMethod.AI_LOGIN, {
      key: other,
      body: { account_id: account, action: "poll" },
    });
    if (peek.status !== 403 || peek.body?.url || peek.body?.code)
      fail(
        `${provider}: another device's poll answered RPC status ${peek.status}, not 403`,
      );
    const steal = await api(state, RpcMethod.AI_LOGIN, {
      key: other,
      body: { account_id: account, action: "start", bot_id: botId },
    });
    if (steal.status !== 409 || steal.body?.url || steal.body?.code)
      fail(
        `${provider}: another device's start answered RPC status ${steal.status}, not 409`,
      );
    ok(
      `${provider} ${attempt}: another device sees no prompt (${errorCode(peek)}) and cannot restart it (${errorCode(steal)})`,
    );

    const cancel = await expectOk(
      state,
      RpcMethod.AI_LOGIN,
      { key, body: { account_id: account, action: "cancel" } },
      `${provider}: cancel`,
    );
    const how = await cleaned(state, dir);
    if (!how)
      fail(
        `${provider}: the profile directory still has files after the cancel answered`,
      );
    if (
      cancel.phase !== "failed" ||
      cancel.url !== null ||
      cancel.code !== null
    ) {
      fail(`${provider}: cancel did not answer a failed phase without prompt`);
    }
    ok(
      `${provider} ${attempt}: cancel answered "${String(cancel.phase).slice(0, 16)}" with the profile directory ${how}`,
    );

    const listed = await expectOk(
      state,
      RpcMethod.AI_GET,
      { key },
      "list accounts",
    );
    const row = listed.accounts?.find((entry) => entry.id === account);
    if (!row) fail(`${provider}: the account metadata is gone after cancel`);
    if (row.status === "signed_in")
      fail(`${provider}: the account is signed in`);
    ok(`${provider} ${attempt}: account still listed, status ${row.status}`);
  }
}

// ------------------------------------------------------------------ Leak scan

function scan(source, text, secrets) {
  const hits = [];
  secrets.forEach((secret, index) => {
    if (secret && text.includes(secret)) hits.push(`shown value #${index + 1}`);
  });
  for (const [label, pattern] of CREDENTIAL_PATTERNS) {
    if (pattern.test(text)) hits.push(label);
  }
  if (hits.length > 0) fail(`${source} contains ${hits.join(", ")}`);
  ok(`${source}: no shown value and nothing credential-shaped`);
}

async function treeText(path) {
  const parts = [];
  for (const entry of await readdir(path, { withFileTypes: true })) {
    const full = join(path, entry.name);
    parts.push(entry.name);
    if (entry.isDirectory()) parts.push(await treeText(full));
  }
  return parts.join("\n");
}

async function leakScan(state) {
  const dump = await run(
    join(state.pgBin, "pg_dump"),
    [...state.pgConn, `--dbname=${PG_DATABASE}`, "--no-owner"],
    { quiet: true },
  );
  scan("database dump", dump.stdout, state.secrets);
  scan("engine output", await engineOutput(state), state.secrets);
  scan("PostgreSQL log", await readFile(state.pgLog, "utf8"), state.secrets);
  scan("AI home file names", await treeText(state.aiHome), state.secrets);
}

// ----------------------------------------------------------------------- Main

async function check(state, options) {
  if (process.platform !== "linux")
    fail("this check runs on Linux only (bind mounts with the host user)");
  if (process.getuid() === 0) fail("run as an unprivileged user, not root");
  const info = await run("docker", [
    "info",
    "--format",
    "{{json .SecurityOptions}}",
  ]).catch(() => fail("docker is not available"));
  if (/rootless/.test(info.stdout))
    fail(
      "rootless Docker maps the container user away from yours; use rootful Docker",
    );

  const base =
    process.env.XDG_RUNTIME_DIR && existsSync(process.env.XDG_RUNTIME_DIR)
      ? process.env.XDG_RUNTIME_DIR
      : tmpdir();
  state.dir = await mkdtemp(join(base, "croffle-ai-login."));
  state.aiHome = join(state.dir, "ai");
  await mkdir(state.aiHome, { mode: 0o700 });
  state.keyDir = join(state.dir, "ai.secrets");
  await mkdir(state.keyDir, { mode: 0o700 });

  const image = await prepareImage(state, options);
  await installClis(state, image);
  say("starting a throwaway PostgreSQL on a private Unix socket");
  await startPostgres(state);
  say("starting the engine container");
  await startEngine(state, image.id);
  ok("engine healthy on a loopback-only port");
  await checkGeneratedKey(state);

  const key = await pairDevice(state, {
    username: "login_check",
    name: "Login Check",
  });
  const other = await pairDevice(state);
  ok("two devices paired (keys kept in memory only)");
  const initial = await expectOk(
    state,
    RpcMethod.BOTS_LIST,
    { key },
    "initial bot list",
  );
  if (!isDeepStrictEqual(initial, [])) fail("the new account has bots");
  const name = "Login check";
  const created = await api(state, RpcMethod.BOT_CREATE, {
    key,
    body: { name },
  });
  if (created.status !== 201) fail(`create bot: RPC status ${created.status}`);
  const session = created.body?.session_id;
  if (!Number.isSafeInteger(session) || session <= 0)
    fail("bot creation answered no session ID");
  const bots = await expectOk(
    state,
    RpcMethod.BOTS_LIST,
    { key: other },
    "list bots",
  );
  const botId = bots[0]?.id;
  if (
    !Number.isSafeInteger(botId) ||
    botId <= 0 ||
    !isDeepStrictEqual(bots, [{ id: botId, name, session_id: session }])
  )
    fail("the second device did not see exactly the bot just created");

  await checkProvider(state, [key, other], "claude", "Claude 1", botId);
  await checkProvider(state, [key, other], "codex", "ChatGPT 1", botId);

  const ai = await expectOk(
    state,
    RpcMethod.AI_GET,
    { key },
    "list AI settings",
  );
  const bot = ai.bots?.find((entry) => entry.bot_id === botId);
  if (!isDeepStrictEqual(bot?.steps, [UNBOUND_STEP]))
    fail(
      "the bot has an AI model order other than the unbound Auto step although nothing was signed in",
    );
  const switched = (
    await psql(
      state,
      "SELECT count(*) FROM croffle.events WHERE kind = 'settings_changed'",
    )
  ).trim();
  if (switched !== "0")
    fail(`${switched} settings_changed events although nothing was signed in`);
  const kinds = (
    await psql(
      state,
      "SELECT kind || ':' || count(*) FROM croffle.events GROUP BY kind ORDER BY kind",
    )
  )
    .trim()
    .split("\n")
    .filter(Boolean);
  ok(
    `bot still on the unbound Auto step only, no settings_changed event (events: ${kinds.join(", ") || "none"})`,
  );

  await leakScan(state);
}

async function cleanup(state) {
  let clean = true;
  if (state.container) {
    const removed = await run("docker", ["rm", "--force", state.container], {
      allowFailure: true,
    });
    if (removed.code !== 0 && !/No such container/i.test(removed.stderr)) {
      console.error(
        `ai-login: could not remove container ${state.container}; remove it with: docker rm -f ${state.container}`,
      );
      clean = false;
    }
  }
  if (state.volume) {
    const removed = await run(
      "docker",
      ["volume", "rm", "--force", state.volume],
      { allowFailure: true },
    );
    if (removed.code !== 0) {
      console.error(`ai-login: could not remove volume ${state.volume}`);
      clean = false;
    }
  }
  const tag = state.builtImage;
  if (tag) {
    const removed = await run("docker", ["image", "rm", tag], {
      allowFailure: true,
    });
    if (removed.code !== 0) {
      console.error(`ai-login: could not remove image ${tag}`);
      clean = false;
    }
  }
  if (!(await stopPostgres(state))) {
    console.error(
      `ai-login: could not stop the throwaway PostgreSQL; left ${state.dir} in place`,
    );
    return false;
  }
  if (state.dir) await rm(state.dir, { recursive: true, force: true });
  state.secrets.length = 0;
  return clean;
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  if (!options) {
    console.error(USAGE);
    return 2;
  }
  const state = { secrets: [] };
  let cleaning = null;
  const stop = (status) => {
    cleaning ??= cleanup(state).finally(() => process.exit(status));
  };
  process.on("SIGINT", () => stop(130));
  process.on("SIGTERM", () => stop(143));
  let status = 0;
  try {
    await check(state, options);
    say("all checks passed (nothing was signed in)");
  } catch (error) {
    status = 1;
    const message =
      error instanceof CheckFailure
        ? error.message
        : `unexpected ${error?.name ?? "error"}`;
    console.error(`ai-login: FAILED: ${message}`);
  }
  if (cleaning) return cleaning;
  cleaning = cleanup(state);
  if (!(await cleaning)) status = 1;
  return status;
}

process.exitCode = await main();
