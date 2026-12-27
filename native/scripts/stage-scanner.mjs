// Build just the shared camera reader. The launcher has no engine origin
// yet, so even the web client's lazy jsQR import must be available offline.
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const native = join(import.meta.dirname, "..");
const web = join(native, "../web");
const require = createRequire(join(web, "package.json"));
const { build } = require("vite");
const license = readFileSync(require.resolve("jsqr/LICENSE"), "utf8");

const result = await build({
  root: web,
  configFile: false,
  envFile: false,
  publicDir: false,
  logLevel: "warn",
  build: {
    write: false,
    target: "safari15",
    lib: { entry: join(web, "src/features/pairing/scan.ts"), formats: ["es"] },
    rolldownOptions: { output: { codeSplitting: false } },
  },
});
const { output } = Array.isArray(result) ? result[0] : result;
const [chunk] = output;
if (
  output.length !== 1 ||
  chunk.type !== "chunk" ||
  chunk.imports.length ||
  chunk.dynamicImports.length
) {
  throw new Error("Expected one self-contained scanner module");
}

// Tauri watches launcher/. Don't touch identical output, or expose a
// partial file to another architecture building alongside this one.
const destination = join(native, "launcher/scan.js");
const source = `/*! Includes jsQR\n${license}\n*/\n${chunk.code}`;
if (!existsSync(destination) || readFileSync(destination, "utf8") !== source) {
  const temporary = join(native, `.scan-${process.pid}.tmp`);
  try {
    writeFileSync(temporary, source);
    renameSync(temporary, destination);
  } finally {
    rmSync(temporary, { force: true });
  }
}
