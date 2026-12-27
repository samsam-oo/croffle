// Static Tauri feed for the final signed x64 NSIS installer. Use the same
// endpoint as the build so a repository or host cannot drift between steps.
import { readFileSync, statSync } from "node:fs";
import { basename } from "node:path";

const [version, installer] = process.argv.slice(2);
if (process.argv.length !== 4 || !/^(0|[1-9]\d{0,4})(\.(0|[1-9]\d{0,4})){2}$/.test(version) ||
    version.split(".").some((n) => Number(n) > 65535) ||
    basename(installer) !== `croffle_${version}_x64-setup.exe`) {
  throw new Error("Expected X.Y.Z and a matching croffle_X.Y.Z_x64-setup.exe");
}
const size = statSync(installer).size;
if (!size || size > 512 * 1024 * 1024) throw new Error("Invalid setup size (maximum 512 MiB)");

function assetUrl(endpoint, name) {
  const feed = URL.parse(endpoint);
  if (!feed || feed.protocol !== "https:" || feed.username || feed.password ||
      feed.href !== endpoint || !endpoint.endsWith("/windows.json") || /[?#]/.test(endpoint) ||
      feed.hostname === "release-assets.githubusercontent.com") {
    throw new Error("Expected a dedicated HTTPS CROFFLE_UPDATER_ENDPOINT ending in /windows.json");
  }
  if (feed.hostname !== "github.com") return new URL(name, feed).href;
  const match = /^\/([a-z0-9][a-z0-9-]{0,38})\/([a-z0-9_.-]{1,100})\/releases\/latest\/download\/windows\.json$/i.exec(feed.pathname);
  if (feed.port || !match || !feed.pathname.endsWith("/releases/latest/download/windows.json")) {
    throw new Error("Expected a GitHub Releases latest download URL for windows.json");
  }
  return `https://github.com/${match[1]}/${match[2]}/releases/download/v${version}/${name}`;
}

function decode(text) {
  const bytes = Buffer.from(text ?? "", "base64");
  if (!bytes.length || bytes.toString("base64") !== text) throw new Error("Invalid Tauri base64");
  return bytes;
}

const name = basename(installer);
const url = assetUrl(process.env.CROFFLE_UPDATER_ENDPOINT, name);
const path = `${installer}.sig`;
if (statSync(path).size > 128 * 1024) throw new Error("Signature exceeds feed size limit");
const signature = readFileSync(path, "utf8").trim();
// Catch a wrong signing key or CLI invocation before emitting a feed. The
// installed app verifies the signature itself, not just the minisign key ID.
const pubkey = decode(process.env.CROFFLE_UPDATER_PUBKEY?.trim()).toString().split(/\r?\n/);
const lines = decode(signature).toString().split(/\r?\n/);
const key = decode(pubkey[1]);
const sig = decode(lines[1]);
if (key.length !== 42 || key.toString("ascii", 0, 2) !== "Ed" ||
    sig.length !== 74 || sig.toString("ascii", 0, 2) !== "ED" || decode(lines[3]).length !== 64 ||
    !key.subarray(2, 10).equals(sig.subarray(2, 10)) ||
    !lines[2].startsWith("trusted comment: timestamp:") ||
    lines[2].slice(lines[2].indexOf("\t")) !== `\tfile:${name}\tversion:${version}`) {
  throw new Error("Expected a matching Tauri key ID, setup name and signed app version");
}
const platforms = { "windows-x86_64-nsis": { url, signature } };
const feed = JSON.stringify({ version, platforms }, null, 2) + "\n";
if (Buffer.byteLength(feed) > 128 * 1024) throw new Error("Feed exceeds 128 KiB");
process.stdout.write(feed);
