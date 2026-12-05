// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "CadenceShim",
    platforms: [.macOS(.v14)],
    products: [.library(name: "CadenceShim", type: .static, targets: ["CadenceShim"])],
    targets: [.target(name: "CadenceShim", swiftSettings: [.swiftLanguageMode(.v5)])]
)
