import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const version = "1.2.3";
const name = `croffle_${version}_x64-setup.exe`;
const github = "https://github.com/example-org/my.fork/releases/latest/download/windows.json";
const custom = "https://updates.example.com:8443/stable/windows.json";
const base64 = (data) => Buffer.from(data).toString("base64");
// Only the public metadata and sizes are exercised here, not package verification.
const publicKey = base64(`untrusted comment: test\n${base64("Ed12345678" + "k".repeat(32))}\n`);
function signature(file = name, signed = version, id = "12345678") {
  return base64([
    "untrusted comment: test",
    base64(`ED${id}` + "s".repeat(64)),
    `trusted comment: timestamp:1\tfile:${file}\tversion:${signed}`,
    base64("g".repeat(64)),
  ].join("\n"));
}

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "croffle-nsis-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return ({ endpoint = github, file = name, app = version, sig = signature(), key = publicKey }) => {
    const path = join(dir, file);
    writeFileSync(path, "setup");
    writeFileSync(`${path}.sig`, `${sig}\n`);
    return spawnSync(process.execPath, [join(import.meta.dirname, "feed.mjs"), app, path], {
      encoding: "utf8",
      env: { CROFFLE_UPDATER_ENDPOINT: endpoint, CROFFLE_UPDATER_PUBKEY: key },
    });
  };
}

test("pin GitHub setup to the exact release or keep it beside a custom HTTPS feed", (t) => {
  const run = fixture(t);
  for (const [endpoint, url] of [
    [github, `https://github.com/example-org/my.fork/releases/download/v1.2.3/${name}`],
    [custom, `https://updates.example.com:8443/stable/${name}`],
  ]) {
    const result = run({ endpoint });
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(JSON.parse(result.stdout), {
      version,
      platforms: { "windows-x86_64-nsis": { url, signature: signature() } },
    });
  }
});

test("do not emit an unusable or mismatched Windows feed", (t) => {
  const run = fixture(t);
  for (const input of [
    { endpoint: github.replace("latest", "v1.2.3") },
    { endpoint: github.replace("my.fork", "extra/path") },
    { endpoint: github.replace("github.com", "github.com:444") },
    { endpoint: "https://release-assets.githubusercontent.com/windows.json" },
    { endpoint: "https://user@updates.example.com/windows.json" },
    { endpoint: "http://updates.example.com/windows.json" },
    { endpoint: `${custom}?download` },
    { file: "croffle_1.2.3_x64.msi" },
    { file: "croffle_1.2.3_arm64-setup.exe" },
    { file: "croffle_01.2.3_x64-setup.exe", app: "01.2.3" },
    { sig: signature(name, "1.2.2") },
    { sig: signature("renamed.exe") },
    { sig: signature(name, version, "87654321") },
    { sig: "not base64" },
    { key: "" },
  ]) {
    const result = run(input);
    assert.equal(result.status, 1, JSON.stringify(input));
    assert.equal(result.stdout, "");
  }
});
