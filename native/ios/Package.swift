// swift-tools-version:5.5

import PackageDescription

// The package, its product, and its target share the name the Rust build links.
let package = Package(
  name: "croffle-ios",
  platforms: [.iOS(.v15)],
  products: [
    .library(name: "croffle-ios", type: .static, targets: ["croffle-ios"])
  ],
  dependencies: [
    // Tauri's own Swift API, copied here from the `tauri` crate by the Rust build.
    .package(name: "Tauri", path: "../.tauri/tauri-api")
  ],
  targets: [
    .target(
      name: "croffle-ios",
      dependencies: [.byName(name: "Tauri")],
      path: "Sources")
  ]
)
