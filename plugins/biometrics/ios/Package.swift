// swift-tools-version:5.3

import PackageDescription

/// The biometrics plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeBiometrics",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeBiometrics", type: .static, targets: ["LaraNativeBiometrics"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeBiometrics", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
