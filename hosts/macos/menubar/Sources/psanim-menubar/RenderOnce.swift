// --render-once DIR: the host's own path (config, one poll of each feed,
// load, signals, render, premultiplied CGImage, PNG) for every widget and
// surface, without any UI. For checking a config, and for CI.
import CoreGraphics
import Foundation
import PsanimHostCore

enum RenderOnce {
    /// Menu-bar height in points when the config gives none: what the app
    /// uses on a 24-point bar (its thickness less 4). The app measures the
    /// real bar; here there is none.
    static let barPoints = 20.0

    static func run(_ config: HostConfig, out: URL, at elapsed: Double) -> Int32 {
        try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        print("psanim-menubar --render-once: library \(Movie.version), \(config.widgets.count) widget(s), t=\(formatNumber(elapsed)) s")
        var mismatches = 0
        for w in config.widgets {
            var signals: [String: Double] = [:]
            for (name, feed) in w.signals.sorted(by: { $0.key < $1.key }) where feed.feed != .clock {
                if let v = feed.initial { signals[name] = v }
                switch FeedFetcher.fetch(feed) {
                case .success(let v):
                    signals[name] = v
                    print("  \(w.name): feed \(name) = \(formatNumber(v))")
                case .failure(let e):
                    print("  \(w.name): feed \(name): \(e.message)\(signals[name].map { " (using \(formatNumber($0)))" } ?? "")")
                }
            }
            let clockNames = w.signals.filter { $0.value.feed == .clock }.map(\.key)
            let frameSig = frameSignals(signals, clockNames: clockNames)
            var failed = false
            let surfaces: [(SurfaceKind, SurfaceConfig, [Double])] = [
                (.menubar, w.menubar, [2, 1]),
                (.panel, w.panel, [2]),
            ]
            for (kind, surface, scales) in surfaces {
                for scale in scales {
                    let points = surface.height ?? (kind == .menubar ? barPoints : 120)
                    let px = Int((points * scale).rounded())
                    let suffix = scale == 2 ? "" : "@1x"
                    let base = "\(w.name)-\(kind.rawValue)\(suffix)"
                    let started = Date()
                    let template = kind == .menubar && surface.template
                    var image: CGImage?
                    var error: MovieError?
                    do {
                        let program = try Program.of(w, in: config)
                        let movie = try Movie()
                        defer { movie.close() }
                        let meta = try movie.load(
                            entry: program.entry, source: program.source,
                            params: w.params(for: surface), height: px, timeoutMs: w.timeoutMs)
                        var pacer = FramePacer(timing: meta.timing, mode: w.time, fps: w.fps)
                        let at = pacer.next(elapsed: elapsed) ?? 0
                        for (k, v) in frameSig { movie.setSignal(k, v) }
                        var f = try movie.render(at: at)
                        if template { f.pixels = Images.templatePixels(f) }
                        image = Images.image(f)
                    } catch let e as MovieError {
                        error = e
                        image = Images.errorImage(height: px)
                    } catch {
                        image = nil
                    }
                    let ms = Date().timeIntervalSince(started) * 1000
                    guard let img = image else {
                        print("  \(base): no image")
                        failed = true
                        continue
                    }
                    var files = ["\(base).png"]
                    do {
                        try Images.writePNG(img, to: out.appendingPathComponent("\(base).png"))
                        if kind == .menubar {
                            // As it would sit on a light and on a dark menu bar.
                            let isTemplate = template && error == nil
                            for (bgName, bg) in [("light", (0.93, 0.93, 0.93)), ("dark", (0.16, 0.16, 0.17))] {
                                if let c = Images.composite(img, over: bg, template: isTemplate) {
                                    let name = "\(base)-on-\(bgName).png"
                                    try Images.writePNG(c, to: out.appendingPathComponent(name))
                                    files.append(name)
                                }
                            }
                        }
                    } catch {
                        print("  \(base): \(error)")
                    }
                    if let e = error {
                        failed = true
                        print("  \(base): ERROR \(e.kind) after \(Int(ms)) ms: \(e.message.split(separator: "\n").first ?? "") -> \(files.joined(separator: ", "))")
                    } else {
                        print("  \(base): \(img.width)x\(img.height) in \(Int(ms)) ms -> \(files.joined(separator: ", "))")
                    }
                }
            }
            if failed != w.expectError {
                mismatches += 1
                print("  \(w.name): \(w.expectError ? "expected an error, got none" : "unexpected error")")
            }
        }
        print(mismatches == 0 ? "ok" : "\(mismatches) widget(s) not as expected")
        return mismatches == 0 ? 0 : 1
    }
}
