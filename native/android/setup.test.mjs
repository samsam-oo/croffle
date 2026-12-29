import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";

// A reduced Tauri CLI 2.13.1 project. Copy only the script, never the real
// generated tree, local Firebase file, credentials or signing configuration.
function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "croffle-android-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const project = join(dir, "gen/android");
  const root = join(project, "build.gradle.kts");
  const app = join(project, "app/build.gradle.kts");
  const manifest = join(project, "app/src/main/AndroidManifest.xml");
  mkdirSync(join(project, "app/src/main"), { recursive: true });
  mkdirSync(join(dir, "android"));
  copyFileSync(new URL("setup.mjs", import.meta.url), join(dir, "android/setup.mjs"));
  writeFileSync(root, `buildscript {
    repositories { google(); mavenCentral() }
    dependencies {
        classpath("com.android.tools.build:gradle:9.5.2")
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.2.10")
    }
}
`);
  writeFileSync(app, `plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}
android {
    namespace = "app.croffle.client"
    defaultConfig {
        applicationId = "app.croffle.client"
        minSdk = 21
        targetSdk = 37
    }
    buildTypes {
        getByName("debug") { isDebuggable = true }
        getByName("release") { optimization { enable = true } }
    }
}
rust { rootDirRel = "../../../" }
dependencies { testImplementation("junit:junit:4.13.2") }
apply(from = file("tauri.build.gradle.kts"))
`);
  writeFileSync(manifest, `<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <application android:icon="@mipmap/ic_launcher">
        <activity android:launchMode="singleTask" android:name=".MainActivity" android:exported="true">
            <intent-filter><action android:name="android.intent.action.MAIN" /></intent-filter>
        </activity>
        <provider android:name="androidx.core.content.FileProvider" android:exported="false" />
    </application>
</manifest>
`);
  const run = () =>
    spawnSync(process.execPath, ["android/setup.mjs"], {
      cwd: dir,
      encoding: "utf8",
      env: {},
    });
  const files = () => [root, app, manifest].map((p) => readFileSync(p, "utf8"));
  return { dir, app, manifest, run, files };
}

test("setup is repeatable before and after Firebase provisioning", (t) => {
  const { dir, files, run } = fixture(t);
  const result = run();
  assert.equal(result.status, 0, result.stderr);
  const installed = files();
  const [root, app, manifest] = installed;
  assert.match(root, /classpath\("com\.google\.gms:google-services:/);
  assert.match(app, /minSdk = 24\b/);
  assert.match(app, /rust \{ rootDirRel = "\.\.\/\.\.\/\.\.\/" \}/);
  assert.match(app, /apply\(from = file\("tauri\.build\.gradle\.kts"\)\)/);
  const declarations = manifest.slice(0, manifest.indexOf("<application"));
  assert.match(declarations, /POST_NOTIFICATIONS" \/>/);
  assert.match(declarations, /<uses-permission android:name="android\.permission\.CAMERA" \/>/);
  assert.doesNotMatch(manifest, /RECORD_AUDIO|MODIFY_AUDIO_SETTINGS/);
  for (const feature of ["android.hardware.camera", "android.hardware.camera.autofocus"]) {
    assert.ok(declarations.includes(`<uses-feature android:name="${feature}" android:required="false" />`));
  }
  assert.match(declarations, /<queries>[^]*android\.media\.action\.IMAGE_CAPTURE[^]*<\/queries>/);
  assert.match(manifest, /android\.intent\.action\.MAIN/);
  assert.match(manifest, /androidx\.core\.content\.FileProvider/);
  assert.match(
    manifest,
    /<service android:name="\.CroffleMessagingService" android:exported="false">[^]*com\.google\.firebase\.MESSAGING_EVENT[^]*<\/service>/,
  );
  assert.match(manifest, /firebase_messaging_auto_init_enabled" android:value="false"/);
  assert.match(manifest, /firebase_analytics_collection_enabled" android:value="false"/);

  // Deliberately not JSON: only the Google plugin at build time parses it.
  writeFileSync(join(dir, "android/google-services.json"), "not a Firebase project");
  const again = run();
  assert.equal(again.status, 0, again.stderr);
  assert.deepEqual(files(), installed);
  assert.equal(existsSync(join(dir, "gen/android/app/google-services.json")), false);
});

test("release signing reads the upload key in place and copies no secret", (t) => {
  const { dir, app, files, run } = fixture(t);
  assert.equal(run().status, 0);
  const installed = files();
  const properties = join(dir, "android/keystore.properties");
  const [, path] = installed[1].match(/file\("([^"]*keystore\.properties)"\)/);
  assert.equal(join(dirname(app), path), properties);

  const secrets = ["upload.jks", "store-secret", "upload-alias", "key-secret"];
  const [storeFile, storePassword, keyAlias, keyPassword] = secrets;
  writeFileSync(
    properties,
    Object.entries({ storeFile, storePassword, keyAlias, keyPassword })
      .map(([key, value]) => `${key}=${value}\n`)
      .join(""),
  );
  const again = run();
  assert.equal(again.status, 0, again.stderr);
  assert.deepEqual(files(), installed);
  const generated = readdirSync(join(dir, "gen"), { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => readFileSync(join(entry.parentPath, entry.name), "utf8"));
  for (const text of [...generated, again.stdout, again.stderr]) {
    for (const secret of secrets) assert.ok(!text.includes(secret));
  }
});

test("rejects a different app ID and an unsupported manifest without partial edits", (t) => {
  const { app, manifest, run, files } = fixture(t);
  const [, original, xml] = files();
  writeFileSync(
    app,
    original.replace('applicationId = "app.croffle.client"', 'applicationId = "com.example.other"'),
  );
  const wrongId = files();
  assert.match(run().stderr, /applicationId app\.croffle\.client/);
  assert.deepEqual(files(), wrongId);

  writeFileSync(app, original);
  writeFileSync(manifest, xml.replace("singleTask", "standard"));
  const wrongActivity = files();
  assert.match(run().stderr, /singleTask MainActivity/);
  assert.deepEqual(files(), wrongActivity);
});
