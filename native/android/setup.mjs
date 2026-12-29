// Run after `cargo tauri android init`. Keep Tauri's generated Rust build,
// activity and plugins; edit only gen/android/. Release signing and Firebase
// read their ignored files in native/android/ during the build, never here.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const project = join(import.meta.dirname, "../gen/android");
const rootPath = join(project, "build.gradle.kts");
const appPath = join(project, "app/build.gradle.kts");
const manifestPath = join(project, "app/src/main/AndroidManifest.xml");

function fail(reason) {
  throw new Error(`${reason}. Run cargo tauri android init in native/ first.`);
}

// Replace just our block on upgrades. Refuse unfamiliar templates rather
// than silently leaving a build without the service or consent defaults.
function insertBefore(text, anchor, block, xml = "") {
  const start = xml ? `<!-- ${xml} begin -->` : "// croffle begin";
  const end = xml ? `<!-- ${xml} end -->` : "// croffle end";
  const first = text.indexOf(start);
  const last = text.indexOf(end);
  if (first !== -1 || last !== -1) {
    if (first === -1 || last < first) fail("Incomplete Croffle setup block");
    text = text.slice(0, first) + text.slice(last + end.length).replace(/^\r?\n/, "");
  }
  const at = text.indexOf(anchor);
  if (at === -1 || at !== text.lastIndexOf(anchor)) fail(`Expected one ${anchor.trim()}`);
  return `${text.slice(0, at)}${start}\n${block}\n${end}\n${text.slice(at)}`;
}

if (![rootPath, appPath, manifestPath].every(existsSync)) fail("Missing Android project");
const root = readFileSync(rootPath, "utf8");
const app = readFileSync(appPath, "utf8");
const manifest = readFileSync(manifestPath, "utf8");
if (
  !/^\s*namespace\s*=\s*"app\.croffle\.client"\s*$/m.test(app) ||
  !/^\s*applicationId\s*=\s*"app\.croffle\.client"\s*$/m.test(app) ||
  /\bapplicationIdSuffix\s*=/.test(app)
) {
  fail("Expected Android namespace and applicationId app.croffle.client without a suffix");
}
if (!/^\s*minSdk\s*=\s*\d+\s*$/m.test(app)) fail("Expected a numeric minSdk");
if (
  !/<application\b/.test(manifest) ||
  !/<activity\b(?=[^>]*android:name="\.MainActivity")[^>]*android:launchMode="singleTask"/.test(manifest)
) {
  fail("Expected Tauri's singleTask MainActivity");
}

const rootBuild = insertBefore(
  root,
  '        classpath("com.android.tools.build:gradle:',
  '        classpath("com.google.gms:google-services:4.5.0")',
);
const appBuild = insertBefore(
  app.replace(/\bminSdk\s*=\s*(\d+)/, (_, sdk) => `minSdk = ${Math.max(24, Number(sdk))}`),
  'apply(from = file("tauri.build.gradle.kts"))',
  `android {
    sourceSets.getByName("main").java.srcDir("../../../android/src/main/java")
    sourceSets.getByName("main").res.srcDir("../../../android/src/main/res")
    sourceSets.getByName("test").java.srcDir("../../../android/src/test/java")
    buildTypes.getByName("release").proguardFile("../../../android/croffle.pro")
}

dependencies {
    implementation("com.google.firebase:firebase-messaging:25.0.2")
    implementation("com.google.android.gms:play-services-tasks:18.4.0")
    implementation("com.google.android.play:app-update:2.1.0")
    testImplementation("org.json:json:20250517")
}

tasks.withType<Test>().configureEach {
    inputs.file(file("../../../../engine/tests/notification_v1.txt"))
}

// Without keystore.properties, release builds stay unsigned. Read the ignored
// file in place, and complain only when a release task will run, so that debug
// builds never need it. Name missing keys, but never print a value.
val uploadFile = file("../../../android/keystore.properties")
if (uploadFile.isFile) {
    val upload = Properties().apply { uploadFile.reader().use { load(it) } }
    val missing = listOf("storeFile", "storePassword", "keyAlias", "keyPassword")
        .filter { upload.getProperty(it).isNullOrBlank() }
    val store = uploadFile.resolveSibling(upload.getProperty("storeFile").orEmpty())
    if (missing.isEmpty() && store.isFile) {
        android {
            buildTypes.getByName("release").signingConfig = signingConfigs.create("upload") {
                storeFile = store
                storePassword = upload.getProperty("storePassword")
                keyAlias = upload.getProperty("keyAlias")
                keyPassword = upload.getProperty("keyPassword")
            }
        }
    } else {
        gradle.taskGraph.whenReady {
            if (allTasks.any { it.project == project && "Release" in it.name }) {
                check(missing.isEmpty()) {
                    "native/android/keystore.properties lacks \${missing.joinToString()}"
                }
                error("storeFile in native/android/keystore.properties names no file")
            }
        }
    }
}

// Pairing-only builds need no Firebase project. For push, let Google's
// plugin validate the actual variant's application ID and generate resources
// directly from the ignored file, without copying it into the project.
if (!providers.environmentVariable("CROFFLE_GATEWAY_URL").orNull.isNullOrEmpty()) {
    val config = file("../../../android/google-services.json")
    check(config.isFile) { "Push requires native/android/google-services.json" }
    apply(plugin = "com.google.gms.google-services")
    androidComponents.onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        tasks.named<com.google.gms.googleservices.GoogleServicesTask>("process\${name}GoogleServices") {
            googleServicesJsonFiles.set(listOf(config))
        }
    }
}`,
);

const permission = '<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />';
const withPermission = /<uses-permission\b[^>]*android:name="android\.permission\.POST_NOTIFICATIONS"/.test(manifest)
  ? manifest
  : manifest.replace(/<application\b/, `${permission}\n    <application`);
// CAMERA implies a rear camera and autofocus unless both are optional.
// Wry resolves the still-camera intent before offering photo capture.
const withCamera = insertBefore(
  withPermission,
  "    <application",
  `    <uses-permission android:name="android.permission.CAMERA" />
    <uses-feature android:name="android.hardware.camera" android:required="false" />
    <uses-feature android:name="android.hardware.camera.autofocus" android:required="false" />
    <queries>
        <intent><action android:name="android.media.action.IMAGE_CAPTURE" /></intent>
    </queries>`,
  "croffle camera",
);
const appManifest = insertBefore(
  withCamera,
  "    </application>",
  `        <meta-data android:name="firebase_messaging_auto_init_enabled" android:value="false" />
        <meta-data android:name="firebase_analytics_collection_enabled" android:value="false" />
        <meta-data android:name="firebase_data_collection_default_enabled" android:value="false" />
        <meta-data android:name="firebase_messaging_notification_delegation_enabled" android:value="false" />
        <service android:name=".CroffleMessagingService" android:exported="false">
            <intent-filter>
                <action android:name="com.google.firebase.MESSAGING_EVENT" />
            </intent-filter>
        </service>`,
  "croffle",
);

// Validate all three files before changing any of them.
if (root !== rootBuild) writeFileSync(rootPath, rootBuild);
if (app !== appBuild) writeFileSync(appPath, appBuild);
if (manifest !== appManifest) writeFileSync(manifestPath, appManifest);
