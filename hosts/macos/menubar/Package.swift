// swift-tools-version:6.0
// The macOS menu-bar widget host (issue #161): AppKit in code, built with
// SwiftPM alone (no Xcode project). It links the static library that
// `cargo build --release -p psanim-ffi` writes to the repository's
// target/release; `build.sh` does both.
import Foundation
import PackageDescription

// The repository root, three levels up from this file, so a plain
// `swift build` finds the library wherever the checkout is.
let root = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().path
let staticLib = "\(root)/target/release/libpsanim_ffi.a"
// Embedded in the binary (no bundle): the microphone usage string (#176)
// and the system audio recording one (#199).
let infoPlist = "\(root)/hosts/macos/menubar/Info.plist"

let package = Package(
    name: "psanim-menubar",
    platforms: [.macOS(.v14)],
    targets: [
        // The C header, crates/psanim-ffi/include/psanim.h, through a shim.
        .systemLibrary(name: "CPsanim", path: "Sources/CPsanim"),
        // Config, feeds and frame pacing: no AppKit and no library, so
        // `swift test` runs without the Rust build.
        // IOKit for the system feed's battery (power sources).
        // Accelerate and AVFoundation for the audio feed's analysis and files.
        .target(name: "PsanimHostCore", linkerSettings: [.linkedFramework("IOKit")]),
        .executableTarget(
            name: "psanim-menubar",
            dependencies: ["CPsanim", "PsanimHostCore"],
            // Swift 5 mode: AppKit callbacks and the library's blocking
            // calls are kept on the main thread and on serial queues by
            // hand, which Swift 6's checker cannot see.
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [
                // By path, so no other libpsanim_ffi is picked up. The
                // system libraries are the ones rustc prints with
                // --print native-static-libs (scripts/ffi_smoke.sh).
                // SwiftPM does not track this file: after a new cargo
                // build, `swift build` alone may not relink (build.sh
                // touches a source when the library is newer).
                .unsafeFlags([staticLib, "-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist",
                              "-Xlinker", infoPlist]),
                .linkedLibrary("iconv"),
                .linkedLibrary("m"),
            ]
        ),
        .testTarget(name: "PsanimHostCoreTests", dependencies: ["PsanimHostCore"]),
    ]
)
