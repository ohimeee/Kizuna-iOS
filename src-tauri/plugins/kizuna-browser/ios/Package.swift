// swift-tools-version:5.3

import PackageDescription

let package = Package(
  name: "tauri-plugin-kizuna-browser",
  platforms: [
    .iOS(.v14),
  ],
  products: [
    .library(
      name: "tauri-plugin-kizuna-browser",
      type: .static,
      targets: ["tauri-plugin-kizuna-browser"])
  ],
  dependencies: [
    .package(name: "Tauri", path: "../.tauri/tauri-api")
  ],
  targets: [
    .target(
      name: "tauri-plugin-kizuna-browser",
      dependencies: [
        .byName(name: "Tauri")
      ],
      path: "Sources")
  ]
)
