// psanim-menubar: psanim widgets in the macOS menu bar.
//
//   psanim-menubar [CONFIG] [--stats] [--timer] [--open-panel NAME] [--positions FILE]
//   psanim-menubar [CONFIG] --render-once DIR [--at SECONDS]
//
// CONFIG defaults to ~/.config/psanim/widgets.json; without it the clock
// alone runs. hosts/macos/README.md has the format.
import AppKit
import PsanimHostCore

let usage = """
    usage: psanim-menubar [CONFIG] [--stats] [--timer] [--open-panel NAME] [--positions FILE]
           psanim-menubar [CONFIG] --render-once DIR [--at SECONDS]

    CONFIG     the widgets file (default ~/.config/psanim/widgets.json)
    --stats    print frames drawn and skipped per widget every second
    --timer    diagnostics: pace frames with a 30 Hz timer instead of the
               display link (which stops while the screen is locked), and
               ignore lock and sleep
    --open-panel NAME
               diagnostics: open that widget's panel at launch, as a click would
    --positions FILE
               where desktop widgets' positions and sizes are kept (default
               ~/Library/Application Support/psanim/desktop-widgets.json)
    --render-once DIR
               no UI: poll each feed once (a system feed every `every` seconds
               until --at, in real time), render each widget's menu-bar and
               panel views to PNG files in DIR, and exit (1 if a widget failed
               that was not marked "expect_error")
    --at S     with --render-once: seconds since the widget opened (default 1)
    """

var args = Array(CommandLine.arguments.dropFirst())
var configPath: String?
var renderOnce: String?
var at = 1.0
var stats = false
var timerPacing = false
var openPanel: String?
var positionsPath: String?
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
    case "--stats": stats = true
    case "--timer": timerPacing = true
    case "--open-panel":
        guard !args.isEmpty else { log(usage); exit(2) }
        openPanel = args.removeFirst()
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
    exit(RenderOnce.run(config, out: URL(fileURLWithPath: dir), at: at))
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)   // menu bar only: no Dock icon, no main menu
let positionsURL = positionsPath.map { URL(fileURLWithPath: ($0 as NSString).expandingTildeInPath) } ?? PositionStore.defaultURL
let delegate = AppDelegate(
    config: config, stats: stats, timerPacing: timerPacing, openPanel: openPanel, positionsURL: positionsURL)
app.delegate = delegate
app.run()
