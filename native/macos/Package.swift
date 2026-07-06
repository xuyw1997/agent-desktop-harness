// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "ADHMacOS",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "ADH", targets: ["ADHApp"])
    ],
    targets: [
        .target(name: "ADHCore"),
        .target(name: "ADHMacOSBackend", dependencies: ["ADHCore"]),
        .target(name: "ADHIPC", dependencies: ["ADHCore", "ADHMacOSBackend"]),
        .executableTarget(name: "ADHApp", dependencies: ["ADHCore", "ADHIPC", "ADHMacOSBackend"])
    ]
)
