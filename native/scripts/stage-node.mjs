// Builds the croffle CLI and stages it as croffle-node so it has a distinct
// name beside the desktop app. The Tauri CLI bundles it and its license
// notices from native/binaries/:
//
//   cd native && cargo tauri build --config tauri.node.conf.json
//
// That configuration runs this script first (beforeBuildCommand). Without it,
// neither Cargo nor the Tauri CLI looks for the node, so other builds of the
// app do not need it. The node has a target directory of its own: it is
// built for a later macOS than the app, and for Windows with the static C
// runtime, like the app.
//
// Cargo fetches locked dependencies that are missing. The notices of the Rust
// standard library come from the active toolchain, as in
// image/package-macos.sh.

import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";

const MIN_MACOS = "14.0";
const UNIVERSAL = "universal-apple-darwin";
const TARGETS = [
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
  "aarch64-pc-windows-msvc",
  "x86_64-pc-windows-msvc",
];
const LICENSE_FILE = /^(licen[cs]e|unlicense|copying|copyright|notice)/i;

const root = join(import.meta.dirname, "../..");
const out = join(root, "native/binaries");

function die(message) {
  console.error(`error: ${message}`);
  process.exit(1);
}

/** Runs a program in the repository and returns what it prints. */
function run(program, args, { env = {}, show = false } = {}) {
  const { error, status, stdout } = spawnSync(program, args, {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, ...env },
    maxBuffer: 256 * 1024 * 1024,
    stdio: ["ignore", show ? "inherit" : "pipe", "inherit"],
  });
  if (error) die(`cannot run ${program}: ${error.message}`);
  if (status !== 0) die(`${program} ${args[0]} failed`);
  return stdout;
}

/** The notice page of the standard library of this Rust toolchain. */
function rustNotices(release) {
  const docs = join(run("rustc", ["--print", "sysroot"]).trim(), "share/doc");
  const saved = join(
    root,
    `image/licenses/rust-${release}-COPYRIGHT-library.html`,
  );
  for (const file of [
    join(docs, "rust/COPYRIGHT-library.html"),
    join(docs, "rustc/COPYRIGHT-library.html"),
    saved,
  ]) {
    if (!existsSync(file)) continue;
    const text = readFileSync(file, "utf8");
    // Homebrew's copy leaves out the library's third-party crates.
    if (
      text.includes("Copyright notices for The Rust Standard Library") &&
      ["hashbrown", "libc", "rustc-demangle"].every((name) =>
        text.includes(`https://crates.io/crates/${name}/`),
      )
    ) {
      return file;
    }
  }
  return die(
    `the Rust ${release} toolchain has no complete COPYRIGHT-library.html, which the app must include.\n` +
      `Build with Rust from https://rustup.rs, or save the file of exactly this release as\n${saved}`,
  );
}

/** The license files of every crate linked into the node for `targets`. */
function crateNotices(targets, packages) {
  const sources = new Map(
    packages.map((entry) => [
      `${entry.name} v${entry.version}`,
      dirname(entry.manifest_path),
    ]),
  );
  const tree = run("cargo", [
    "tree",
    "--locked",
    "--package=croffle-node",
    ...targets.map((target) => `--target=${target}`),
    "--edges=normal,no-proc-macro",
    "--prefix=none",
    "--no-dedupe",
    "--format={p}|{l}",
  ]);
  const parts = ["croffle-node contains the following Rust crates.\n"];
  for (const line of [...new Set(tree.split(/\r?\n/))].filter(Boolean).sort()) {
    const [spec, license] = line.split("|");
    const crate = spec.split(" ", 2).join(" ");
    if (crate.startsWith("croffle-node ")) continue;
    const source =
      sources.get(crate) ?? die(`the source of ${crate} was not found`);
    parts.push(`\n==== ${crate} (${license})\n`);
    const files = readdirSync(source, { withFileTypes: true })
      .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
      .map((entry) => entry.name)
      .sort();
    if (files.length === 0) {
      if (license !== "Apache-2.0")
        die(`${crate} (${license}) has no license file to include`);
      // This also covers croffle-channel, which shares node/LICENSE.
      parts.push("\nThe Apache License 2.0 is in LICENSE.\n");
    }
    for (const file of files) {
      parts.push(
        `\n---- ${file}\n\n`,
        readFileSync(join(source, file), "utf8"),
        "\n",
      );
    }
  }
  return parts.join("");
}

const rust = run("rustc", ["-vV"]);
const rustField = (name) =>
  rust.match(new RegExp(`^${name}: (.+?)\\r?$`, "m"))?.[1];
// Set by the Tauri CLI. On its own, the script builds for this computer.
const wanted = process.env.TAURI_ENV_TARGET_TRIPLE || rustField("host");
const targets = wanted === UNIVERSAL ? TARGETS.slice(0, 2) : [wanted];
if (!targets.every((target) => TARGETS.includes(target))) {
  die(`the app does not bundle croffle-node for ${wanted}`);
}
const mac = wanted.endsWith("-apple-darwin");
const extension = mac ? "" : ".exe";
const stagedNode = (target) => join(out, `croffle-node-${target}${extension}`);
const crateFile = join(out, "licenses/third-party.txt");
const rustFile = join(out, "licenses/rust-standard-library.html");

// Before the build: a failure must not leave an earlier node to be bundled.
// Only the files written below; anything else there is not this script's.
for (const file of [...new Set([...targets, wanted])]
  .map(stagedNode)
  .concat(crateFile, rustFile)) {
  rmSync(file, { force: true });
}
const notices = rustNotices(rustField("release"));
const metadata = JSON.parse(
  run("cargo", [
    "metadata",
    "--locked",
    "--format-version=1",
    ...targets.map((target) => `--filter-platform=${target}`),
  ]),
);
const crates = crateNotices(targets, metadata.packages);

const targetDir = join(metadata.target_directory, "desktop-node");
const cargoHome = process.env.CARGO_HOME || join(homedir(), ".cargo");
// The remaps keep this machine's paths out of panic messages.
const flags = [
  `--remap-path-prefix=${cargoHome}=cargo`,
  `--remap-path-prefix=${root}=croffle`,
  ...(mac ? [] : ["-Ctarget-feature=+crt-static"]),
];
run(
  "cargo",
  [
    "build",
    "--release",
    "--locked",
    "--package=croffle-node",
    "--bin=croffle",
    ...targets.map((target) => `--target=${target}`),
    `--target-dir=${targetDir}`,
  ],
  {
    env: {
      CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f"),
      ...(mac && { MACOSX_DEPLOYMENT_TARGET: MIN_MACOS }),
    },
    show: true,
  },
);

mkdirSync(join(out, "licenses"), { recursive: true });
const staged = targets.map((target) => {
  const file = stagedNode(target);
  copyFileSync(join(targetDir, target, `release/croffle${extension}`), file);
  return file;
});
if (wanted === UNIVERSAL) {
  // Tauri wants each half for its own two builds, and both for the bundle.
  const file = stagedNode(UNIVERSAL);
  run("xcrun", ["lipo", "-create", "-output", file, ...staged]);
  staged.push(file);
}
if (mac) {
  // Ad hoc, for builds without a signing identity; with one, Tauri signs again.
  for (const file of staged) {
    run("/usr/bin/codesign", [
      "--force",
      "--sign",
      "-",
      "--identifier",
      "croffle-node",
      file,
    ]);
  }
}
copyFileSync(notices, rustFile);
writeFileSync(crateFile, crates);
