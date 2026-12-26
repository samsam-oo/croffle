// The mobile init templates ship their own launcher icons. Replace just the
// requested project's raster slots before Tauri invokes Xcode or Gradle.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const native = join(import.meta.dirname, "..");
const source = join(native, "icons/mobile.png");

function slots(platform) {
  if (platform === "ios") {
    const catalog = join(native, "gen/apple/Assets.xcassets/AppIcon.appiconset");
    const { images } = JSON.parse(readFileSync(join(catalog, "Contents.json"), "utf8"));
    return images.map(({ filename, size, scale }) => {
      // The 83.5pt iPad slot is 167px. The marketing icon's filename says
      // 512@2x but its catalog entry is 1024pt at 1x.
      const pixels = parseFloat(size) * parseFloat(scale);
      if (basename(filename) !== filename || !Number.isInteger(pixels)) {
        throw new Error(`Unexpected iOS app icon slot: ${filename}`);
      }
      return { path: join(catalog, filename), pixels };
    });
  }
  if (platform === "android") {
    // Android 7 uses a 48dp launcher bitmap. Android 8+ uses the adaptive
    // icon and the same vector silhouette as notifications instead.
    const res = join(native, "gen/android/app/src/main/res");
    const sizes = { mdpi: 48, hdpi: 72, xhdpi: 96, xxhdpi: 144, xxxhdpi: 192 };
    return Object.entries(sizes).map(([density, pixels]) => ({
      path: join(res, `mipmap-${density}/ic_launcher.png`),
      pixels,
    }));
  }
  throw new Error("Usage: node scripts/stage-mobile-icons.mjs ios|android");
}

const icons = slots(process.argv[2]);
const sizes = new Set(icons.map(({ pixels }) => pixels));
sizes.delete(1024); // Preserve the opaque App Store original without re-encoding it.
const out = mkdtempSync(join(tmpdir(), "croffle-icons-"));
try {
  // --png limits Tauri to the sizes requested; the default also writes
  // desktop bundles and can change the other mobile project's resources.
  if (sizes.size) {
    execFileSync("cargo", ["tauri", "icon", "--png", [...sizes].join(","), "-o", out, source], {
      stdio: "inherit",
    });
  }
  for (const { path, pixels } of icons) {
    copyFileSync(pixels === 1024 ? source : join(out, `${pixels}x${pixels}.png`), path);
  }
} finally {
  rmSync(out, { recursive: true, force: true });
}
