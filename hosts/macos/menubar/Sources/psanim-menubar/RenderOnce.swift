// --render-once DIR: the host's own path (config, one poll of each feed,
// load, signals, render, premultiplied CGImage, PNG) for every widget and
// surface, without any UI. For checking a config, and for CI. A `system`
// feed is sampled every `every` seconds from 0 to `--at` (at least once
// past the first sample, since a rate needs two), in real time. An `audio`
// feed from a file is analyzed from its start to `--at`, at once; one from
// the microphone is not opened (no permission prompt in a headless run).
// `--desktop-box WxH` adds each free-resize desktop widget as its window
// would show it in a box of that many points (#388). `--gap A-B` stops the
// `system` feeds from A to B seconds, as a screen lock does: the gap is
// marked at A, no sample is taken in it, and the rates start afresh after
// it (#411).
import CoreGraphics
import Foundation
import PsanimHostCore

enum RenderOnce {
    /// Menu-bar height in points when the config gives none: what the app
    /// uses on a 24-point bar (its thickness less 4). The app measures the
    /// real bar; here there is none.
    static let barPoints = 20.0

    static func run(_ config: HostConfig, out: URL, at elapsed: Double, gap: ClosedRange<Double>? = nil,
                    desktopBoxes: [CGSize] = []) -> Int32 {
        try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        print("psanim-menubar --render-once: library \(Movie.version), \(config.widgets.count) widget(s), t=\(formatNumber(elapsed)) s")
        var mismatches = 0
        var unwritten = 0
        for w in config.widgets {
            var signals: [String: Double] = [:]
            var log = SignalLog()
            for (name, feed) in w.signals.sorted(by: { $0.key < $1.key }) where feed.feed != .clock && feed.feed != .audio && feed.feed != .file {
                if feed.feed == .system {
                    // Seeded as the app's Widget.init does; sampleSystem polls it.
                    if let v = feed.initial {
                        if feed.record { log.append(name, t: 0, value: v) } else { signals[name] = v }
                    }
                    continue
                }
                if let v = feed.initial { signals[name] = v }
                switch FeedFetcher.fetch(feed) {
                case .success(let v):
                    signals[name] = v
                    print("  \(w.name): feed \(name) = \(formatNumber(v))")
                case .failure(let e):
                    print("  \(w.name): feed \(name): \(e.message)\(signals[name].map { " (using \(formatNumber($0)))" } ?? "")")
                }
                if feed.record, let v = signals.removeValue(forKey: name) { log.append(name, t: 0, value: v) }
            }
            sampleSystem(w, until: elapsed, gap: gap, into: &log, held: &signals)
            var texts: [String: String] = [:]
            let fileEvents = readFiles(w, in: config, until: elapsed, held: &signals, texts: &texts)
            var audioFailed = false
            let audio = analyzeAudio(w, in: config, until: elapsed, held: &signals, failed: &audioFailed)
            let clockNames = w.signals.filter { $0.value.feed == .clock }.map(\.key)
            let frameSig = frameSignals(signals, clockNames: clockNames, declared: Array(w.signals.keys))
            var failed = audioFailed
            // The movie fed everything this widget's feeds gave by `elapsed`,
            // and drawn at that time.
            func frame(_ movie: Movie, _ meta: MovieMeta) throws -> Frame {
                var pacer = FramePacer(timing: meta.timing, mode: w.time, fps: w.fps)
                let at = pacer.next(elapsed: elapsed) ?? 0
                for r in log.window { movie.recordSignal(r.name, at: pacer.movieTime(r.t), r.value) }
                if let audio {
                    for r in audio.rows {
                        movie.recordSignalBank(audio.prefix + ".band", at: pacer.movieTime(r.t), r.bands)
                        movie.recordSignal(audio.prefix + ".level", at: pacer.movieTime(r.t), r.level)
                    }
                    for t in audio.onsets { movie.event(audio.prefix + ".onset", at: pacer.movieTime(t)) }
                    movie.setSignalBank(audio.prefix + ".wave.l", audio.wave.left)
                    movie.setSignalBank(audio.prefix + ".wave.r", audio.wave.right)
                }
                for e in fileEvents { movie.event(e.name, at: pacer.movieTime(e.t)) }
                if let latest = log.latestTime {
                    movie.setSignal("sampletime", pacer.movieTime(latest))
                    movie.setSignal("samplestart", pacer.movieTime(log.samplesStart))
                    for (k, v) in SampleGaps.signals(log, { pacer.movieTime($0) }) { movie.setSignal(k, v) }
                }
                for (k, v) in frameSig { movie.setSignal(k, v) }
                for (k, v) in texts.sorted(by: { $0.key < $1.key }) { movie.setText(k, v) }
                return try movie.render(at: at)
            }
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
                        var f = try frame(movie, meta)
                        if kind == .menubar { f.pixels = Images.barPixels(f, surface) }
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
                        do {
                            // As it would sit on a light and on a dark menu bar,
                            // or in a light and a dark popover.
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
                        // Not a widget error: a run whose images were not
                        // written fails, whatever `expect_error` says.
                        unwritten += 1
                        print("  \(base): could not write: \(error)")
                    }
                    if let e = error {
                        failed = true
                        print("  \(base): ERROR \(e.kind) after \(Int(ms)) ms: \(e.message.split(separator: "\n").first ?? "") -> \(files.joined(separator: ", "))")
                    } else {
                        print("  \(base): \(img.width)x\(img.height) in \(Int(ms)) ms -> \(files.joined(separator: ", "))")
                    }
                }
            }
            // A free-resize desktop window, as it shows the movie in each box (#388).
            if w.windowPlace != nil, w.desktop.resize == .free {
                for box in desktopBoxes {
                    switch desktop(w, in: config, box: box, scale: 2, out: out, frame: frame) {
                    case .some(true): break
                    case .some(false): failed = true
                    case .none: unwritten += 1
                    }
                }
            }
            if failed != w.expectError {
                mismatches += 1
                print("  \(w.name): \(w.expectError ? "expected an error, got none" : "unexpected error")")
            }
        }
        if mismatches > 0 { print("\(mismatches) widget(s) not as expected") }
        if unwritten > 0 { print("\(unwritten) image(s) not written to \(out.path)") }
        if mismatches == 0 && unwritten == 0 { print("ok") }
        return mismatches == 0 && unwritten == 0 ? 0 : 1
    }

    /// A free-resize desktop widget in a window of `box` points at `scale`,
    /// as `Desk` shows it: opened at the window's height, then again at the
    /// size that fills it once the movie's shape is known, given the
    /// window's shape as `Aspect` (the same `DesktopGeometry` calls), and
    /// drawn where `imageRect` puts it in a transparent window. Written as
    /// `NAME-desktop-WxH.png` and over a light and a dark desktop. True when
    /// it drew, false for a movie error, nil when a file was not written.
    static func desktop(_ w: WidgetConfig, in config: HostConfig, box: CGSize, scale: CGFloat, out: URL,
                        frame: (Movie, MovieMeta) throws -> Frame) -> Bool? {
        let base = "\(w.name)-desktop-\(Int(box.width))x\(Int(box.height))"
        var params = w.desktopParams
        let shape = DesktopGeometry.shapeParam(box: box, mode: .free, own: nil, given: true)
        if let shape { params["Aspect"] = shape }
        var image: CGImage?
        var error: MovieError?
        var loaded = ""
        do {
            let program = try Program.of(w, in: config)
            func open(_ size: (width: Int?, height: Int)) throws -> (Movie, MovieMeta) {
                let m = try Movie()
                do {
                    return (m, try m.load(entry: program.entry, source: program.source, params: params,
                                          height: size.height, width: size.width, timeoutMs: w.timeoutMs))
                } catch {
                    m.close()
                    throw error
                }
            }
            var (movie, meta) = try open(DesktopGeometry.renderSize(box: box, aspect: nil, scale: scale))
            defer { movie.close() }
            // As `Desk.loaded` does: the size that fills the window for the shape it took.
            if let a = meta.aspect {
                let wanted = DesktopGeometry.renderSize(box: box, aspect: CGFloat(a), scale: scale)
                if !DesktopGeometry.isLoadedAt(wanted, pixelWidth: meta.pixelWidth, pixelHeight: meta.pixelHeight) {
                    movie.close()
                    (movie, meta) = try open(wanted)
                }
            }
            let f = try frame(movie, meta)
            loaded = "\(f.width)x\(f.height) px, Aspect \(shape ?? "none")"
            if let pic = Images.image(f) {
                image = Images.window(pic, box: box, scale: scale, mode: .free)
            }
        } catch let e as MovieError {
            error = e
            image = Images.errorImage(height: Int(box.height * scale))
        } catch {
            image = nil
        }
        guard let img = image else {
            print("  \(base): no image")
            return false
        }
        var files = ["\(base).png"]
        do {
            try Images.writePNG(img, to: out.appendingPathComponent("\(base).png"))
            for (bgName, bg) in [("light", (0.93, 0.93, 0.93)), ("dark", (0.16, 0.16, 0.17))] {
                if let c = Images.composite(img, over: bg, template: false) {
                    let name = "\(base)-on-\(bgName).png"
                    try Images.writePNG(c, to: out.appendingPathComponent(name))
                    files.append(name)
                }
            }
        } catch {
            print("  \(base): could not write: \(error)")
            return nil
        }
        if let e = error {
            print("  \(base): ERROR \(e.kind): \(e.message.split(separator: "\n").first ?? "") -> \(files.joined(separator: ", "))")
            return false
        }
        print("  \(base): \(loaded) in a \(Int(box.width * scale))x\(Int(box.height * scale)) window -> \(files.joined(separator: ", "))")
        return true
    }

    /// The widget's file feeds as the app would have them `until` seconds
    /// after it opened: a replay's lines up to then, or a live file's
    /// whole tail with the widget opened `until` seconds ago (lines from
    /// before that set who is running but are not events). Sets the
    /// signals in `held` and any text signals in `texts`; answers the
    /// events.
    static func readFiles(_ w: WidgetConfig, in config: HostConfig, until: Double, held: inout [String: Double],
                          texts: inout [String: String])
        -> [(name: String, t: Double)]
    {
        var events: [(name: String, t: Double)] = []
        for (name, feed) in w.signals.sorted(by: { $0.key < $1.key }) where feed.feed == .file {
            let path = config.feedFileURL(feed)?.path ?? ""
            let read = feed.replay ? LineTail.readAll(path) : LineTail.read(path, after: nil).map(\.lines)
            var tracker = AgentTracker(slots: feed.slots, window: feed.window, stale: feed.stale, settle: feed.settle)
            var clock = AgentClock(replay: feed.replay)
            let wall = Date().timeIntervalSince1970
            switch read {
            case .success(let lines):
                var count = 0
                for l in lines {
                    guard let line = AgentLine.parse(l) else { continue }
                    let t = clock.widgetTime(line, wallNow: wall, now: until)
                    if t > until { break }
                    count += 1
                    for e in tracker.advance(now: t) + tracker.apply(line, at: t, events: feed.replay || t >= 0) {
                        events.append(("\(name).\(e.name)", e.t))
                    }
                }
                for e in tracker.advance(now: until) { events.append(("\(name).\(e.name)", e.t)) }
                print("  \(w.name): file \(name): \(count) lines to t=\(formatNumber(until)) s, \(tracker.runningCount) running, \(events.count) events")
            case .failure(let e):
                print("  \(w.name): file \(name): \(e.message)")
            }
            for (k, v) in tracker.signals(prefix: name, now: until) { held[k] = v }
            for (k, v) in tracker.texts(prefix: name) { texts[k] = v }
        }
        return events
    }

    /// The widget's audio feed from a file, analyzed from the file's start
    /// to `until` seconds as the app would have heard it by then (the rows
    /// whose windows are complete; a file that loops goes round), and the
    /// waveform banks of the sound just before `until`. Nil for
    /// no audio feed, a microphone or a file that cannot be read (which
    /// sets `failed`: the widget fails unless it expects an error).
    static func analyzeAudio(_ w: WidgetConfig, in config: HostConfig, until: Double, held: inout [String: Double],
                             failed: inout Bool)
        -> (prefix: String, rows: [(t: Double, level: Double, bands: [Double])], onsets: [Double], wave: AudioWaveBanks)?
    {
        guard let (name, feed) = config.audioFeed(w) else { return nil }
        held["\(name).bands"] = Double(feed.bands)
        guard let url = config.feedFileURL(feed) else {
            print("  \(w.name): audio \(name): the \(feed.source == .output ? "system output" : "microphone") is not opened by --render-once")
            return nil
        }
        let file: (left: [Float], right: [Float], rate: Double)
        do {
            file = try AudioFile.readChannels(url, maxSeconds: min(AudioFile.maxSeconds, until + 1))
        } catch {
            print("  \(w.name): audio \(name): cannot read \(url.path): \(error.localizedDescription)")
            failed = true
            return nil
        }
        let player = FilePlayer(left: file.left, right: file.right, loop: feed.loop)
        var heardL = [Float](repeating: 0, count: max(0, Int(until * file.rate)))
        var heardR = heardL
        heardL.withUnsafeMutableBufferPointer { l in
            heardR.withUnsafeMutableBufferPointer { r in
                if let pl = l.baseAddress, let pr = r.baseAddress { player.fill(pl, pr, frames: l.count) }
            }
        }
        var a = AudioAnalyzer(rate: file.rate, bands: feed.bands)
        let out = a.push(AudioFile.mono(heardL, heardR))
        let wave = AudioWave.banks(left: heardL[...], right: heardR[...], rate: file.rate)
        let rows = out.rows.map { (t: Double($0.centre) / file.rate, level: $0.level, bands: $0.bands) }
        let onsets = out.onsets.map { Double($0) / file.rate }
        let last = rows.last.map { "level \(formatNumber(($0.level * 100).rounded() / 100)) at \(formatNumber(($0.t * 100).rounded() / 100)) s" } ?? "no row yet"
        let peak = (wave.left + wave.right).map(abs).max() ?? 0
        print("  \(w.name): audio \(name): \(url.lastPathComponent), \(rows.count) rows, \(onsets.count) onsets, \(last), waveform peak \(formatNumber((peak * 100).rounded() / 100))")
        return (name, rows, onsets, wave)
    }

    /// Sample the widget's `system` feeds every `every` seconds from 0 to
    /// `until` (and at least one interval, for a first rate), recording
    /// each value at its time (or holding the last, when not recorded);
    /// print the last of each.
    static func sampleSystem(_ w: WidgetConfig, until: Double, gap: ClosedRange<Double>? = nil,
                             into log: inout SignalLog, held: inout [String: Double]) {
        let feeds = w.signals.filter { $0.value.feed == .system }.sorted { $0.key < $1.key }
        guard !feeds.isEmpty else { return }
        var groups: [Double: SystemGroup] = [:]
        for (every, list) in Dictionary(grouping: feeds, by: { $0.value.every }) {
            groups[every] = SystemGroup(signals: list.map { ($0.key, $0.value) })
        }
        let span = max(until, groups.keys.max() ?? 1)
        // Every group's sample times, in order.
        var times: [(Double, Double)] = []
        for every in groups.keys {
            var t = 0.0
            while t <= span + 1e-9 { times.append((t, every)); t += every }
        }
        times.sort { $0.0 < $1.0 }
        let start = Date()
        var last: [String: String] = [:]
        var stopped = false
        for (t, every) in times {
            if let gap, t >= gap.lowerBound {
                // Stopped, as Widget.stopFeeds does: the gap is marked where
                // it starts, and each group forgets its last sample, so a
                // rate's first value comes an interval after the gap.
                if !stopped {
                    stopped = true
                    log.markGap(at: gap.lowerBound)
                    for k in groups.keys { groups[k]!.reset() }
                }
                if t < gap.upperBound { continue }
            }
            let wait = t - Date().timeIntervalSince(start)
            if wait > 0 { Thread.sleep(forTimeInterval: wait) }
            let now = Date().timeIntervalSince(start)
            for (name, value) in groups[every]!.poll(now: ProcessInfo.processInfo.systemUptime) {
                let recorded = w.signals[name]?.record ?? true
                switch value {
                case .values(let vs):
                    for (n, v) in vs { if recorded { log.append(n, t: now, value: v) } else { held[n] = v } }
                    last[name] = vs.map { "\($0.0) = \(formatNumber(($0.1 * 100).rounded() / 100))" }.joined(separator: ", ")
                case .pending: last[name] = last[name] ?? "\(name): no value yet (a rate needs two samples)"
                case .absent(let why): last[name] = "\(name): none (\(why))"
                case .failure(let e): last[name] = "\(name): \(e.message)"
                }
            }
        }
        for (name, _) in feeds { print("  \(w.name): system \(last[name] ?? name)") }
    }
}
