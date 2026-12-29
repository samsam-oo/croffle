// Stages Cua Driver for stage-node.mjs, from the official release archive that
// matches the SHA-256 below. The app includes the executable unmodified: it
// must keep Cua AI's own signature, so never sign, strip or thin it.
//
// Set CROFFLE_CUA_DRIVER_ARCHIVE to a downloaded copy of the archive to build
// without fetching it.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { join, resolve } from "node:path";

const VERSION = "0.78.0";
// The bare cua-driver of this archive is the same file as in
// darwin-universal-binary.tar.gz, which has no license files.
const MACOS = {
  name: `cua-driver-rs-${VERSION}-darwin-universal`,
  extension: ".tar.gz",
  sha256: "546c5d851bb98229ad40180dc990d00951d51564fa1e5c45d88b89d1216a8248",
  executable: "cua-driver",
};
const WINDOWS = {
  name: `cua-driver-rs-${VERSION}-windows-x86_64`,
  extension: ".zip",
  sha256: "086c7010014e777df977ecd592b45334f8f019ac9377a445235015ef018a5d68",
  executable: "cua-driver.exe",
};
const NOTICES = ["LICENSE", "THIRD_PARTY_NOTICES.md"];
// The bare executable is signed as cua-driver, CuaDriver.app as com.trycua.driver.
const REQUIREMENT =
  'anchor apple generic and identifier "cua-driver" and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "YCK386LBJ7"';

/** Everything stageDriver can write, relative to its `out`. */
export const DRIVER_FILES = [
  MACOS.executable,
  WINDOWS.executable,
  ...NOTICES.map((name) => `licenses/cua-driver/${name}`),
];

const root = join(import.meta.dirname, "../..");
// Not from PATH: the tar of Git for Windows cannot read a zip file.
const system =
  process.platform === "win32"
    ? join(process.env.SystemRoot, "System32")
    : "/usr/bin";

function run(program, args) {
  execFileSync(program, args, { stdio: ["ignore", "inherit", "inherit"] });
}

function matches(file, sha256) {
  return (
    createHash("sha256").update(readFileSync(file)).digest("hex") === sha256
  );
}

/** The path of the archive of `release`, just checked against its SHA-256. */
function fetchArchive({ name, extension, sha256 }, cache) {
  const asset = name + extension;
  const given = process.env.CROFFLE_CUA_DRIVER_ARCHIVE;
  if (given) {
    if (!matches(given, sha256))
      throw new Error(`${given} is not ${asset} with SHA-256 ${sha256}`);
    return resolve(given);
  }
  const file = join(cache, asset);
  if (existsSync(file) && matches(file, sha256)) return file;
  const url = `https://github.com/trycua/cua/releases/download/cua-driver-rs-v${VERSION}/${asset}`;
  console.log(`Downloading ${url}`);
  mkdirSync(cache, { recursive: true });
  run(join(system, "curl"), [
    "--proto",
    "=https",
    "--proto-redir",
    "=https",
    "--tlsv1.2",
    "--fail",
    "--location",
    "--silent",
    "--show-error",
    "--retry",
    "3",
    "--output",
    file,
    url,
  ]);
  if (!matches(file, sha256)) {
    rmSync(file);
    throw new Error(`${url} does not match the pinned SHA-256 ${sha256}`);
  }
  return file;
}

/**
 * Writes the driver for macOS (universal) or Windows x64 and its notices to
 * `out`. Keeps the archive in `cache`. Throws if anything is not as expected.
 */
export function stageDriver(mac, cache, out) {
  const installer = readFileSync(join(root, "node/install-macos.sh"), "utf8");
  const other = installer.match(/^VERSION=(.*)$/m)?.[1];
  if (other !== VERSION) {
    throw new Error(
      `native/scripts/stage-driver.mjs has Cua Driver ${VERSION}, but node/install-macos.sh has ${other}. Update both, with their SHA-256 values`,
    );
  }

  const release = mac ? MACOS : WINDOWS;
  const archive = fetchArchive(release, cache);
  const unpacked = join(cache, "unpacked");
  rmSync(unpacked, { recursive: true, force: true });
  mkdirSync(unpacked, { recursive: true });
  const members = [release.executable, ...NOTICES];
  run(join(system, "tar"), [
    "-xf",
    archive,
    "-C",
    unpacked,
    ...members.map((name) => `${release.name}/${name}`),
  ]);
  mkdirSync(join(out, "licenses/cua-driver"), { recursive: true });
  for (const name of members) {
    const from = join(unpacked, release.name, name);
    const stat = lstatSync(from);
    if (!stat.isFile() || !stat.size)
      throw new Error(`${release.name} has no usable ${name}`);
    copyFileSync(
      from,
      join(out, NOTICES.includes(name) ? "licenses/cua-driver" : "", name),
    );
  }
  rmSync(unpacked, { recursive: true });

  const driver = join(out, release.executable);
  if (mac) {
    chmodSync(driver, 0o755);
    run(join(system, "codesign"), [
      "--verify",
      "--strict",
      "-R",
      `=${REQUIREMENT}`,
      driver,
    ]);
  } else {
    run("pwsh", [
      "-NoProfile",
      "-NonInteractive",
      "-File",
      join(root, "native/windows/check-driver.ps1"),
      "-Path",
      driver,
    ]);
  }
}
