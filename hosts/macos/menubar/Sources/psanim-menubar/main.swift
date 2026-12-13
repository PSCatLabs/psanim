// psanim-menubar: psanim widgets in the macOS menu bar.
//
//   psanim-menubar [CONFIG] [--stats] [--timer] [--open-panel NAME] [--positions FILE]
//                  [--full-screen NAME [--screen N]]
//   psanim-menubar [CONFIG] --render-once DIR [--at SECONDS] [--gap A-B] [--desktop-box WxH]...
//
// CONFIG defaults to ~/.config/psanim/widgets.json; without it the clock
// alone runs. hosts/macos/README.md has the format.
import AppKit
import PsanimHostCore

let usage = """
    usage: psanim-menubar [CONFIG] [--stats] [--timer] [--open-panel NAME] [--positions FILE]
                          [--full-screen NAME [--screen N]]
           psanim-menubar [CONFIG] --render-once DIR [--at SECONDS] [--gap A-B] [--desktop-box WxH]...

    CONFIG     the widgets file (default ~/.config/psanim/widgets.json)
    --stats    print frames drawn and skipped per widget every second
    --timer    diagnostics: pace frames with a 30 Hz timer instead of the
               display link (which stops while the screen is locked), and
               ignore lock and sleep (a full-screen window draws even when
               macOS counts it as covered, as under a locked screen)
    --open-panel NAME
               diagnostics: open that widget's panel at launch, as a click would
    --full-screen NAME
               open that widget full screen at launch (Escape closes it)
    --screen N with --full-screen: on the Nth display (1, the default, is
               the one with the menu bar)
    --full-screen-native
               diagnostics: render full screen at the window's whole pixel
               size, never lowered for slow frames
    --positions FILE
               where desktop widgets' positions and sizes are kept (default
               ~/Library/Application Support/psanim/desktop-widgets.json);
               the widgets muted from their menus are kept beside it, in
               sound-muted.json
    --render-once DIR
               no UI: poll each feed once (a system feed every `every` seconds
               until --at, in real time), render each widget's menu-bar and
               panel views to PNG files in DIR, and exit (1 if a widget failed
               that was not marked "expect_error")
    --at S     with --render-once: seconds since the widget opened (default 1)
    --gap A-B  with --render-once: the system feeds stop from A to B seconds,
               as under a screen lock (a gap in the recorded readings)
    --desktop-box WxH
               with --render-once: also draw each desktop widget that has
               "resize": "free" as its window shows it in a box of W by H
               points (repeat for several), as NAME-desktop-WxH.png
    """

var args = Array(CommandLine.arguments.dropFirst())
var configPath: String?
var renderOnce: String?
var at = 1.0
var gap: ClosedRange<Double>?
var desktopBoxes: [CGSize] = []
var stats = false
var timerPacing = false
var openPanel: String?
var positionsPath: String?
var fullScreenName: String?
var fullScreenScreen: Int?
var fullScreenNative = false
while !args.isEmpty {
    let a = args.removeFirst()
    switch a {
    case "--render-once":
        guard !args.isEmpty else { log(usage); exit(2) }
        renderOnce = args.removeFirst()
    case "--at":
        guard let v = args.first.flatMap(Double.init) else { log(usage); exit(2) }
        args.removeFirst()
        at = v
    case "--gap":
        let parts = args.first?.split(separator: "-", omittingEmptySubsequences: false).map { Double($0) } ?? []
        guard parts.count == 2, let a = parts[0], let b = parts[1], a >= 0, b > a else { log(usage); exit(2) }
        args.removeFirst()
        gap = a...b
    case "--desktop-box":
        let parts = args.first?.split(separator: "x", omittingEmptySubsequences: false).map { Double($0) } ?? []
        guard parts.count == 2, let w = parts[0], let h = parts[1], [w, h].allSatisfy({ $0 >= 1 && $0 <= 20_000 }) else {
            log(usage)
            exit(2)
        }
        args.removeFirst()
        desktopBoxes.append(CGSize(width: w, height: h))
    case "--stats": stats = true
    case "--timer": timerPacing = true
    case "--open-panel":
        guard !args.isEmpty else { log(usage); exit(2) }
        openPanel = args.removeFirst()
    case "--full-screen":
        guard !args.isEmpty else { log(usage); exit(2) }
        fullScreenName = args.removeFirst()
    case "--screen":
        guard let v = args.first.flatMap(Int.init) else { log(usage); exit(2) }
        args.removeFirst()
        fullScreenScreen = v
    case "--full-screen-native": fullScreenNative = true
    case "--positions":
        guard !args.isEmpty else { log(usage); exit(2) }
        positionsPath = args.removeFirst()
    case "-h", "--help":
        print(usage)
        exit(0)
    default:
        if a.hasPrefix("-") || configPath != nil { log(usage); exit(2) }
        configPath = a
    }
}

if !desktopBoxes.isEmpty && renderOnce == nil {
    log("psanim-menubar: --desktop-box goes with --render-once DIR")
    exit(2)
}

if gap != nil && renderOnce == nil {
    log("psanim-menubar: --gap goes with --render-once DIR")
    exit(2)
}

if (fullScreenScreen != nil || fullScreenNative) && fullScreenName == nil {
    log("psanim-menubar: --screen and --full-screen-native go with --full-screen NAME")
    exit(2)
}

let config: HostConfig
do {
    if let p = configPath {
        config = try HostConfig.load(URL(fileURLWithPath: (p as NSString).expandingTildeInPath))
    } else if FileManager.default.fileExists(atPath: HostConfig.defaultPath.path) {
        config = try HostConfig.load(HostConfig.defaultPath)
    } else {
        log("psanim-menubar: no \(HostConfig.defaultPath.path); showing the clock alone (see hosts/macos/README.md)")
        config = try HostConfig.parse(Data(HostConfig.fallbackJSON.utf8), baseDirectory: HostConfig.defaultPath.deletingLastPathComponent())
    }
} catch {
    log("psanim-menubar: the config: \(error)")
    exit(2)
}

if let dir = renderOnce {
    exit(RenderOnce.run(config, out: URL(fileURLWithPath: dir), at: at, gap: gap, desktopBoxes: desktopBoxes))
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)   // menu bar only: no Dock icon, no main menu
let positionsURL = positionsPath.map { URL(fileURLWithPath: ($0 as NSString).expandingTildeInPath) } ?? PositionStore.defaultURL
let delegate = AppDelegate(
    config: config, stats: stats, timerPacing: timerPacing, openPanel: openPanel, positionsURL: positionsURL,
    fullScreen: fullScreenName.map { (name: $0, screen: fullScreenScreen) }, fullScreenNative: fullScreenNative)
app.delegate = delegate
app.run()
