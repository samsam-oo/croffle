import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("github-feed.mjs", import.meta.url));
const signature = Buffer.from("example signature").toString("base64");

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "croffle-feed-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const archive = join(dir, "Croffle.app.tar.gz");
  writeFileSync(archive, "example archive");
  return ({ repo = "example-org/my.fork", version = "0.2.10", archs = "arm64", sig = signature }) => {
    writeFileSync(`${archive}.sig`, `${sig}\n`);
    return spawnSync(process.execPath, [script, repo, version, archs, archive], { encoding: "utf8" });
  };
}

test("only advertise slices in the signed archive, sharing one versioned URL", (t) => {
  const run = fixture(t);
  const asset = {
    url: "https://github.com/example-org/my.fork/releases/download/v0.2.10/Croffle.app.tar.gz",
    signature,
  };
  for (const [archs, platforms] of [
    ["arm64", { "darwin-aarch64": asset }],
    ["x86_64", { "darwin-x86_64": asset }],
    ["x86_64  arm64", { "darwin-x86_64": asset, "darwin-aarch64": asset }],
  ]) {
    const result = run({ archs });
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(JSON.parse(result.stdout), { version: "0.2.10", platforms });
  }
});

test("invalid inputs never produce a publishable feed", (t) => {
  const run = fixture(t);
  for (const input of [
    { repo: "example/.." },
    { repo: "example/fork?other" },
    { repo: "example/fork/extra" },
    { version: "1.0.0-rc.1" },
    { version: "01.2.3" },
    { version: "18446744073709551616.0.0" },
    { archs: "" },
    { archs: "arm64 i386" },
    { sig: "" },
    { sig: "Croffle.app.tar.gz.sig" },
  ]) {
    const result = run(input);
    assert.equal(result.status, 1, JSON.stringify(input));
    assert.equal(result.stdout, "");
  }
});
