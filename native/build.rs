//! Generates the Tauri context and the ACL of the shell's own commands. The
//! engine page, launcher and desktop confirmation window get them through
//! capabilities added at run time, each for its own origin only. On Apple
//! platforms also builds the Swift side of the native commands.

fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let ios = os == "ios";
    let mut commands = vec![
        "load_key",
        "save_key",
        "clear_key",
        "open_composio",
        "open_ai_sign_in",
        "mcp_sign_in",
        "cancel_mcp_sign_in",
        "load_preferences",
        "save_preferences",
    ];
    if matches!(os.as_str(), "ios" | "macos" | "windows") {
        stage_scanner();
        commands.extend([
            "server_info",
            "connect_server",
            "show_server_setup",
            "server_ready",
        ]);
    }
    if matches!(os.as_str(), "ios" | "macos" | "android") {
        commands.extend(["notification_key", "notification_open", "set_unread_count"]);
    }
    if matches!(os.as_str(), "macos" | "windows") {
        commands.extend([
            "computer_info",
            "computer_start",
            "computer_apply",
            "computer_stop",
            "computer_cancel",
            "node_prompt",
            "node_answer",
            "set_quick_chat_shortcut",
            "quick_chat_window",
        ]);
    }
    if matches!(os.as_str(), "macos" | "windows" | "linux") {
        commands.extend([
            "discover_local_bots",
            "discover_local_openmausbots",
            "load_local_bot",
            "zoom_page",
        ]);
    }
    if ios {
        commands.extend(["ios_theme", "ios_haptic", "ios_notifications"]);
    } else if os == "android" {
        commands.push("android_notifications");
    } else if os == "macos" {
        commands.extend([
            "macos_notifications",
            "macos_notify",
            "computer_screen_setup",
        ]);
    } else if os == "windows" {
        commands.extend([
            "paste_pairing_link",
            "windows_notifications",
            "windows_notify",
            "set_unread_count",
            "notification_open",
        ]);
    }
    let manifest = tauri_build::AppManifest::new().commands(commands.leak());
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
    {
        panic!("tauri-build failed: {error:#}");
    }
    if ios && let Err(error) = check_push_entitlement() {
        panic!("{error}");
    }
    #[cfg(target_os = "macos")]
    if ios && let Err(error) = link_ios_package() {
        panic!("cannot prepare the Swift package: {error}");
    }
    #[cfg(target_os = "macos")]
    if os == "macos"
        && let Err(error) = link_mac_bridge()
    {
        panic!("cannot build the Swift bridge: {error}");
    }
}

/// Stage the offline scanner before Tauri embeds the launcher, including
/// when Cargo is invoked without the Tauri CLI.
fn stage_scanner() {
    const SCRIPT: &str = "scripts/stage-scanner.mjs";
    for path in [
        SCRIPT,
        "../web/src/features/pairing/scan.ts",
        "../web/package.json",
        "../pnpm-lock.yaml",
        "launcher/scan.js",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let status = std::process::Command::new("node")
        .arg(SCRIPT)
        .status()
        .expect("cannot stage the launcher scanner: install Node.js 24 on PATH");
    assert!(
        status.success(),
        "cannot stage the launcher scanner; run pnpm install --frozen-lockfile at the repository root"
    );
}

/// Build the in-process Swift bridge for the actual target architecture,
/// including each half of a universal Tauri bundle.
#[cfg(target_os = "macos")]
fn link_mac_bridge() -> std::io::Result<()> {
    use std::path::PathBuf;
    use std::process::Command;
    use std::{env, fs, io};

    const BRIDGE: &str = "src/macos/bridge.rs";
    const SHARED: &str = "ios/Sources/PushNotifications.swift";
    const CRYPTO: &str = "ios/Sources/PreviewCrypto.swift";
    const MAC: &str = "macos/MacNotifications.swift";
    const SCREEN: &str = "macos/ScreenPermissions.swift";
    const INPUT: &str = "macos/UserInput.swift";
    for source in [BRIDGE, SHARED, CRYPTO, MAC, SCREEN, INPUT] {
        println!("cargo:rerun-if-changed={source}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    swift_bridge_build::parse_bridges([BRIDGE]).write_all_concatenated(&out, "notifications");
    let header = out.join("Bridge.h");
    fs::write(
        &header,
        "#include \"SwiftBridgeCore.h\"\n#include \"notifications/notifications.h\"\n",
    )?;
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => return Err(io::Error::other("unsupported Mac architecture")),
    };
    let mut compiler = Command::new("xcrun");
    compiler.args([
        "--sdk",
        "macosx",
        "swiftc",
        "-target",
        &format!("{arch}-apple-macosx12.0"),
        "-emit-library",
        "-static",
        "-module-name",
        "CroffleNotifications",
        "-import-objc-header",
    ]);
    compiler
        .arg(header)
        .arg(out.join("SwiftBridgeCore.swift"))
        .arg(out.join("notifications/notifications.swift"))
        .args([SHARED, CRYPTO, MAC, SCREEN, INPUT, "-o"])
        .arg(out.join("libCroffleNotifications.a"));
    if env::var("PROFILE").as_deref() == Ok("release") {
        compiler.arg("-O");
    }
    if !compiler.status()?.success() {
        return Err(io::Error::other("swiftc failed"));
    }

    // The Swift runtime is in macOS; the toolchain supplies compatibility
    // libraries that swiftc's objects can also request at link time.
    let path = Command::new("xcrun").args(["--find", "swiftc"]).output()?;
    let swiftc = PathBuf::from(String::from_utf8_lossy(&path.stdout).trim());
    let usr = swiftc
        .parent()
        .and_then(|bin| bin.parent())
        .ok_or_else(|| io::Error::other("cannot locate Swift toolchain"))?;
    println!("cargo:rustc-link-search=native={}", out.display());
    println!(
        "cargo:rustc-link-search=native={}",
        usr.join("lib/swift/macosx").display()
    );
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-lib=static=CroffleNotifications");
    Ok(())
}

/// With a notification gateway, the Xcode project that `cargo tauri ios init`
/// generated must ask for push notifications, or iOS gives the app no push
/// token. Only checked, not repaired: Xcode reads the file before it runs this
/// build, and refuses one that changes while it builds.
fn check_push_entitlement() -> Result<(), String> {
    use std::{env, fs, path::PathBuf};

    for name in [
        "CROFFLE_GATEWAY_URL",
        "TAURI_IOS_PROJECT_PATH",
        "TAURI_IOS_APP_NAME",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    // The Tauri CLI sets the last two; a plain Cargo build has no project.
    let (Some(_), Some(project), Ok(app)) = (
        env::var_os("CROFFLE_GATEWAY_URL").filter(|value| !value.is_empty()),
        env::var_os("TAURI_IOS_PROJECT_PATH"),
        env::var("TAURI_IOS_APP_NAME"),
    ) else {
        return Ok(());
    };
    let file = PathBuf::from(project).join(format!("{app}_iOS/{app}_iOS.entitlements"));
    println!("cargo:rerun-if-changed={}", file.display());
    let text = fs::read_to_string(&file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    if text.contains("<key>aps-environment</key>") {
        return Ok(());
    }
    Err(format!(
        "CROFFLE_GATEWAY_URL needs the push notification entitlement in {}. From native/ run\n  \
         APPLE_DEVELOPMENT_TEAM=<team> ruby ios/setup-push.rb development",
        file.display()
    ))
}

/// Builds and links the Swift package in `ios/`. Like the packages of
/// Tauri's own plugins, it finds Tauri's Swift API in `../.tauri/tauri-api`,
/// a copy made here from the `tauri` crate in use.
#[cfg(target_os = "macos")]
fn link_ios_package() -> std::io::Result<()> {
    use std::path::{Path, PathBuf};
    use std::{env, fs, io};

    let api = env::var_os("DEP_TAURI_IOS_LIBRARY_PATH")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("the tauri crate named no Swift API"))?;
    let copy = Path::new(".tauri/tauri-api");
    if copy.exists() {
        fs::remove_dir_all(copy)?;
    }
    copy_dir(&api.join("Sources"), &copy.join("Sources"))?;
    fs::copy(api.join("Package.swift"), copy.join("Package.swift"))?;
    tauri_utils::build::link_apple_library("croffle-ios", "ios");
    Ok(())
}

#[cfg(target_os = "macos")]
fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
