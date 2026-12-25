// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "EyelineBar",
    platforms: [.macOS(.v26)],
    targets: [
        .target(name: "BarCore"),
        .target(name: "Sound", dependencies: ["BarCore"]),
        .target(name: "Minds", dependencies: ["BarCore"]),
        .target(name: "Gaze"),
        .target(name: "Panel", dependencies: ["BarCore", "Gaze"]),
        .executableTarget(name: "EyelineBar", dependencies: ["BarCore", "Sound", "Minds", "Panel", "Gaze"]),
        .testTarget(name: "BarCoreTests", dependencies: ["BarCore"]),
        .testTarget(name: "SoundTests", dependencies: ["Sound"]),
        .testTarget(name: "MindsTests", dependencies: ["Minds"]),
        .testTarget(name: "PanelTests", dependencies: ["Panel", "Gaze"]),
        .testTarget(name: "GazeTests", dependencies: ["Gaze"]),
    ]
)
