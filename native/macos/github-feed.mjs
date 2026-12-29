// Emit a static Tauri feed for the archive just signed by package-update.sh.
import { readFileSync, statSync } from "node:fs";
import { basename } from "node:path";

const [repo, version, archs, archive] = process.argv.slice(2);
if (process.argv.length !== 6 || basename(archive) !== "Croffle.app.tar.gz") {
  throw new Error("Expected OWNER/REPO VERSION 'lipo architectures' path/to/Croffle.app.tar.gz");
}
const [owner, name, extra] = repo.split("/");
if (extra !== undefined || !/^[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/i.test(owner) ||
    !name || !/^[a-z0-9_.-]{1,100}$/i.test(name) || name === "." || name === "..") {
  throw new Error("Expected a GitHub OWNER/REPO, not a URL or path");
}
const parts = version.split(".");
// Rust semver components are canonical unsigned 64-bit integers.
function validPart(part) {
  return /^(0|[1-9]\d{0,19})$/.test(part) && BigInt(part) <= 0xffffffffffffffffn;
}
if (parts.length !== 3 || !parts.every(validPart)) {
  throw new Error("Expected a stable X.Y.Z app version");
}
const size = statSync(archive).size;
if (!size || size > 512 * 1024 * 1024) throw new Error("Invalid archive size (maximum 512 MiB)");
const signature = readFileSync(`${archive}.sig`, "utf8").trim();
if (!signature || Buffer.from(signature, "base64").toString("base64") !== signature) {
  throw new Error("Expected a base64 Tauri signature");
}
const url = `https://github.com/${repo}/releases/download/v${version}/${basename(archive)}`;
const platforms = {};
for (const arch of archs.trim().split(/\s+/)) {
  if (arch !== "arm64" && arch !== "x86_64") throw new Error(`Unsupported Mac architecture: ${arch}`);
  platforms[arch === "arm64" ? "darwin-aarch64" : "darwin-x86_64"] = { url, signature };
}
const feed = JSON.stringify({ version, platforms }, null, 2) + "\n";
if (Buffer.byteLength(feed) > 128 * 1024) throw new Error("Feed exceeds 128 KiB");
process.stdout.write(feed);
