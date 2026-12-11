// swift-tools-version:5.3

import PackageDescription

let package = Package(
    name: "tauri-plugin-laranative",
    platforms: [
        // Native screens need iOS 16 (SwiftUI's NavigationStack), so the app's bundle > iOS >
        // minimumSystemVersion must be 16.0 or later.
        .iOS("16.0")
    ],
    products: [
        .library(
            name: "tauri-plugin-laranative",
            type: .static,
            targets: ["tauri-plugin-laranative"])
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api"),
        // The plugin interface, which plugins' packages build against too...
        .package(name: "LaraNative", path: "../ios-api"),
    ],
    targets: [
        .target(
            name: "tauri-plugin-laranative",
            dependencies: [
                .byName(name: "Tauri"),
                .byName(name: "LaraNative"),
            ],
            path: "Sources",
            resources: [
                .process("PrivacyInfo.xcprivacy")
            ])
    ]
)
