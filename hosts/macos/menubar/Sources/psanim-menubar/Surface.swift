// One place a widget is drawn (the menu bar, its panel, a desktop window
// or the full-screen window): a movie
// handle on a serial queue of its own, a pacer that decides when to draw,
// and the error state. Everything here but the queue's work runs on the
// main thread.
import CoreGraphics
import Foundation
import PsanimHostCore
import QuartzCore

enum SurfaceKind: String {
    case menubar, panel, desktop, fullscreen
}

/// What the program is: a catalog entry, or a file's text.
struct Program {
    var entry: String?
    var source: String?

    static func of(_ w: WidgetConfig, in host: HostConfig) throws -> Program {
        if let e = w.entry { return Program(entry: e, source: nil) }
        guard let url = host.sourceURL(w) else { throw MovieError(kind: "config", message: "no program") }
        do {
            return Program(entry: nil, source: try String(contentsOf: url, encoding: .utf8))
        } catch {
            throw MovieError(kind: "config", message: "cannot read \(url.path): \(error.localizedDescription)")
        }
    }
}

final class Surface {
    let kind: SurfaceKind
    let widget: WidgetConfig
    let host: HostConfig
    private let queue: DispatchQueue
    private var movie: Movie?
    private(set) var meta: MovieMeta?
    private(set) var pacer: FramePacer?
    private(set) var heightPx: Int
    /// Load by this width instead of the height (a desktop window fitted
    /// to a box that is relatively narrower than the movie).
    private(set) var widthPx: Int?
    /// Event tracks used so far, and the loop round of the last event or
    /// frame: a new round clears them (`web/widget.js`, `#rollover`).
    private var eventNames = Set<String>()
    private var eventRound: Int?
    private var loading = false
    /// A load is under way (its answer is not here yet).
    var isLoading: Bool { loading }
    private var inflight = false
    /// Counts every load (and close): what a diagnostic can tell reloads by.
    private(set) var generation = 0
    private var streak = FailureStreak()
    private var retry: (at: CFTimeInterval, what: Recovery)?
    private var lastPixels: Data?
    /// Which recorded readings the current movie has been given.
    private var cursor = RecordCursor()
    /// Which audio readings, and the audio feed's prefix (`audio`), if any.
    private var audioCursor = AudioCursor()
    private let audioPrefix: String?
    /// Which of the widget's events (a file feed's) the movie has been given.
    private var eventCursor = EventCursor()
    private(set) var lastError: MovieError?
    /// Frames rendered.
    private(set) var framesDrawn = 0
    /// Frames the engine knew would repeat the last picture: not rendered.
    private(set) var framesSlept = 0
    /// Frames rendered whose pixels equalled the last ones.
    private(set) var framesUnchanged = 0
    /// Milliseconds spent on the frames drawn since the last `takeTimes`:
    /// in the movie's render, making the `CGImage` (on the queue), and on
    /// the main thread (comparing the pixels and showing the picture).
    private var times = (frames: 0, render: 0.0, image: 0.0, main: 0.0)
    /// Each frame drawn, with its render time in milliseconds.
    var onRenderTime: ((Double) -> Void)?

    /// A new picture (or the error glyph, with the error) for the main thread.
    var onImage: ((CGImage, Frame?, MovieError?) -> Void)?
    /// A load succeeded (on the main thread).
    var onLoad: ((MovieMeta) -> Void)?
    /// While set, what each frame drawn read of its inputs is passed to
    /// `onReads` (nil when it could not be read).
    var watchReads = false
    var onReads: ((FrameReadSummary?) -> Void)?
    /// The pointer and where the picture is shown, both in screen
    /// coordinates, for `pointerx` and `pointery` (the pointer anywhere,
    /// #215); nil when it cannot be told. Read for each frame drawn, so the
    /// pointer is picked up at the widget's frame rate and never wakes a
    /// frame of its own: the engine draws it only if the movie reads it.
    var pointerOnScreen: (() -> (point: CGPoint, picture: CGRect)?)?
    private var pointerRec = PointerRecorder()
    /// This is the surface of its widget that sounds (#476): each frame's
    /// sounds are read and passed to `onSounds`.
    var soundOn = false
    /// Each frame drawn while `soundOn`: its sounds (often none), its movie
    /// time, the surface's frame interval and, for a persistent movie, its
    /// tick interval (else 0), in seconds, on the main thread as its
    /// picture is put up.
    var onSounds: (([SoundEvent], Double, Double, Double) -> Void)?
    /// The movie's cues (`/Cues`, #194) due before this surface's next
    /// frame, each with its host time, on the main thread as the frame
    /// goes up (or the engine sleeps through it: its time is still shown),
    /// while `soundOn`. Not called for a movie without cues.
    var onCues: (([(SoundEvent, Double)]) -> Void)?
    /// Which of this movie's cues each frame takes (`CueSchedule`).
    private var cueSchedule = CueSchedule()
    /// Where taking them has got to: the widget's, shared by all its
    /// surfaces (#684), so the one that takes over sounding goes on from
    /// the last one's reach and no cue is taken twice. The widget resets
    /// it while none sounds.
    var cueCursor = CueCursorBox()
    /// The cues the frame being drawn took, until it goes up (or is
    /// dropped: they play then all the same, since the shared cursor has
    /// moved past them and no other surface will take them, #684).
    private var pendingCues: (id: Int, cues: [(SoundEvent, Double)], at: Double)?
    private var cueFrames = 0

    var surfaceConfig: SurfaceConfig { kind == .menubar ? widget.menubar : widget.panel }

    /// Parameters the host itself gives, over the config's: the
    /// full-screen window's shape as `Aspect` (#352), and a free-resize
    /// desktop window's (#388).
    var hostParams: [String: String] = [:]

    /// The parameters this surface loads with.
    /// The full-screen view starts as the panel's, as the desktop one does.
    var params: [String: String] {
        let base = kind == .desktop ? widget.desktopParams : widget.params(for: surfaceConfig)
        return base.merging(hostParams) { _, host in host }
    }

    init(kind: SurfaceKind, widget: WidgetConfig, host: HostConfig, heightPx: Int) {
        self.kind = kind
        self.widget = widget
        self.host = host
        self.heightPx = heightPx
        audioPrefix = host.audioFeed(widget)?.name
        queue = DispatchQueue(label: "psanim.\(widget.name).\(kind.rawValue)", qos: .userInitiated)
    }

    /// Pixels and the time a frame is drawn at don't change; an input did.
    func markDirty() { pacer?.markDirty() }

    func setHeight(_ px: Int) {
        setSize(width: nil, height: px)
    }

    /// Load at `width` pixels wide when given, else `height` high (the
    /// height is also the error glyph's). `reload`: load even at the size
    /// it has (a parameter in `hostParams` changed).
    func setSize(width: Int?, height: Int, reload: Bool = false) {
        guard (width != widthPx || height != heightPx || reload), !gaveUp else { return }
        let same = width != nil && width == widthPx
        widthPx = width
        heightPx = height
        if !same || reload { load() }
    }

    /// An event now (`elapsed` on the widget's clock), at that movie time.
    func event(_ name: String, elapsed: Double) {
        guard !loading, let movie, let p = pacer else { return }
        rollover(elapsed)
        eventNames.insert(name)
        let t = p.movieTime(elapsed)
        queue.async { movie.event(name, at: t) }
        pacer?.markDirty()
    }

    /// A press on the movie now, at (`x`, `y`) in canvas units with y up
    /// (`mousex`, `mousey`): a `click` event, and, when hit regions
    /// (`hitregion`) of the picture last drawn hold the point, an event at
    /// the same movie time on the topmost's track `hit.NAME` (#655). Asked
    /// on the queue, after the event, so no frame comes between them; a
    /// frame already in flight there answers instead of the one shown (at
    /// most a frame later), as in a Worker on the web.
    func press(x: Double, y: Double, elapsed: Double) {
        guard !loading, let movie, let p = pacer else { return }
        rollover(elapsed)
        eventNames.insert("click")
        let t = p.movieTime(elapsed)
        queue.async {
            movie.event("click", at: t)
            // A loop's new round clears it (`rollover`, on this queue).
            movie.pressHit(x: x, y: y, at: t)
        }
        pacer?.markDirty()
    }

    /// A new loop round: the events of the last are in this one's future.
    private func rollover(_ elapsed: Double) {
        guard let movie, let p = pacer else { return }
        let r = p.round(elapsed)
        if let last = eventRound, last != r, !eventNames.isEmpty {
            let names = eventNames
            queue.async {
                names.forEach { movie.clearEvents($0) }
                movie.clearHits()
            }
        }
        eventRound = r
    }

    /// (Re)load the movie on the queue. A frame or load in flight finishes
    /// first (the queue is serial); its answer is dropped by generation.
    func load() {
        generation += 1
        let gen = generation
        loading = true
        retry = nil
        // A frame in flight answers to the old generation and is dropped
        // without clearing this, so clear it here (the serial queue runs
        // that frame before the load anyway).
        inflight = false
        let w = widget, h = host, px = heightPx, wpx = widthPx, params = self.params
        queue.async { [weak self] in
            var result: Result<MovieMeta, MovieError>
            var movie: Movie?
            do {
                let program = try Program.of(w, in: h)
                let m = try Movie()
                movie = m
                result = .success(try m.load(
                    entry: program.entry, source: program.source, params: params,
                    height: px, width: wpx, timeoutMs: w.timeoutMs))
            } catch let e as MovieError {
                result = .failure(e)
            } catch {
                result = .failure(MovieError(kind: "error", message: "\(error)"))
            }
            DispatchQueue.main.async {
                guard let self, gen == self.generation else {
                    // A stale load: its handle is closed on the queue too.
                    if let m = movie, let q = self?.queue { q.async { m.close() } } else { movie?.closeInBackground() }
                    return
                }
                self.loading = false
                // The old handle is closed on the queue, after any call on it.
                let old = self.movie
                self.queue.async { old?.close() }
                switch result {
                case .success(let meta):
                    self.movie = movie
                    self.meta = meta
                    self.pacer = FramePacer(timing: meta.timing, mode: w.time, fps: w.fps)
                    self.cueSchedule = CueSchedule(cues: meta.cues, duration: meta.timing.duration)
                    self.lastPixels = nil
                    self.cursor = RecordCursor()   // a new handle: give it the whole window
                    self.audioCursor = AudioCursor()
                    self.eventCursor = EventCursor()
                    self.pointerRec = PointerRecorder()
                    self.eventNames = []
                    self.eventRound = nil
                    self.onLoad?(meta)
                case .failure(let e):
                    self.movie = nil
                    if let m = movie { self.queue.async { m.close() } }
                    self.fail(e, loaded: false, poisoned: false)
                }
            }
        }
    }

    private func fail(_ e: MovieError, loaded: Bool, poisoned: Bool) {
        lastPixels = nil
        let what = streak.failed(kind: e.kind, loaded: loaded, poisoned: poisoned, stuckThreads: Movie.stuckThreads)
        var note = ""
        switch what {
        case .reload(let a), .retryFrame(let a):
            retry = (CACurrentMediaTime() + a, what)
        case .giveUp:
            retry = nil
            gaveUp = true
            note = " (gave up after \(streak.timeouts) timeouts in a row; restart the app to try again)"
        }
        lastError = MovieError(kind: e.kind, message: e.message + note)
        FileHandle.standardError.write(Data(
            "psanim-menubar: \(widget.name) (\(kind.rawValue)): \(e.kind): \(e.message.split(separator: "\n").first ?? "")\(note)\n".utf8))
        if let img = Images.errorImage(height: heightPx) { onImage?(img, nil, lastError) }
    }

    /// Stopped for good after repeated timeouts (see `Recovery.giveUp`).
    private(set) var gaveUp = false

    /// One display-link tick while this surface is visible.
    func tick(now: CFTimeInterval, elapsed: Double, signals: [(String, Double)], log: SignalLog,
              audio: AudioLog = AudioLog(), wave: () -> AudioWaveBanks? = { nil }, events: EventLog = EventLog(),
              texts: [(String, String)] = [])
    {
        if loading || gaveUp { return }
        if let r = retry {
            guard now >= r.at else { return }
            retry = nil
            switch r.what {
            case .reload: load(); return
            case .retryFrame: pacer?.markDirty()
            case .giveUp: return
            }
        }
        guard movie != nil else { return }
        rollover(elapsed)
        guard var p = pacer else { return }
        let at = p.next(elapsed: elapsed, busy: inflight)
        pacer = p
        guard let at, let movie else { return }
        // The cues due before the next frame (#194), on the unwrapped
        // clock: a loop's rounds end to end, so each round plays them again.
        let d = p.timing.duration
        let cuePlace = p.mode == .loop && d > 0 ? Double(p.round(elapsed)) * d + at : at
        releaseCues()   // a dropped frame's, if its completion has not come
        var cueID: Int?
        if soundOn, !cueSchedule.isEmpty {
            let cues = cueSchedule.take(position: cuePlace, interval: 1 / p.fps, loop: p.mode == .loop,
                                        cursor: &cueCursor.cursor)
            if !cues.isEmpty {
                cueFrames += 1
                cueID = cueFrames
                pendingCues = (cueFrames, cues, cuePlace)
            }
        }
        // Recorded readings at their times on the movie's clock (the
        // widget's clock through the time mode: `run` keeps them in order),
        // and `sampletime`, the newest one's, for a window that moves only
        // when a reading comes (`signalbetween`), so the frame can sleep;
        // `samplestart`, the first after the last gap in them.
        var readings = cursor.take(from: log).map { ($0.name, p.movieTime($0.t), $0.value) }
        if let meta, let s = pointerOnScreen?(),
           let q = DesktopGeometry.pointerAnywhere(s.point, picture: s.picture,
                                                   units: CGSize(width: meta.unitWidth, height: meta.unitHeight))
        {
            readings += pointerRec.readings(at: at, q)
        }
        // Audio rows as one bank call each (docs/audio.md), onsets as events,
        // and the newest waveform banks, set.
        let prefix = audioPrefix
        var audioRows: [(Double, Double, [Double])] = []
        var audioOnsets: [Double] = []
        var waveBanks: AudioWaveBanks?
        if prefix != nil {
            let a = audioCursor.take(from: audio)
            audioRows = a.rows.map { (p.movieTime($0.t), $0.level, $0.bands) }
            audioOnsets = a.onsets.map { p.movieTime($0) }
            waveBanks = wave()
        }
        // A file feed's events (an agent started, one finished), each at
        // its time; a new handle is given every event the log keeps.
        let newEvents = events.isEmpty ? [] : eventCursor.take(from: events).map { ($0.name, p.movieTime($0.t)) }
        for (name, _) in newEvents { eventNames.insert(name) }
        var signals = signals
        if let latest = log.latestTime {
            signals.append(("sampletime", p.movieTime(latest)))
            // Where the readings resume after the last gap (sleep, a lock),
            // and each recent gap's last reading before it and first after.
            signals.append(("samplestart", p.movieTime(log.samplesStart)))
            signals += SampleGaps.signals(log) { p.movieTime($0) }
        }
        inflight = true
        let gen = generation
        let template = kind == .menubar && surfaceConfig.template
        // Only a rendered picture can be kept: after an error the glyph is
        // shown, and the engine's last good frame may still stand (a busy
        // worker, an image that could not be made), so render.
        let showingFrame = lastPixels != nil
        let wantReads = watchReads
        let wantSounds = soundOn
        let interval = 1 / p.fps
        let tickInterval = p.timing.persistent && p.timing.tickRate > 0 ? 1 / p.timing.tickRate : 0
        queue.async { [weak self] in
            for (k, t, v) in readings { movie.recordSignal(k, at: t, v) }
            if let prefix {
                for (t, level, bands) in audioRows {
                    movie.recordSignalBank(prefix + ".band", at: t, bands)
                    movie.recordSignal(prefix + ".level", at: t, level)
                }
                for t in audioOnsets { movie.event(prefix + ".onset", at: t) }
                if let w = waveBanks {
                    movie.setSignalBank(prefix + ".wave.l", w.left)
                    movie.setSignalBank(prefix + ".wave.r", w.right)
                }
            }
            for (name, t) in newEvents { movie.event(name, at: t) }
            for (k, v) in signals { movie.setSignal(k, v) }
            for (k, v) in texts { movie.setText(k, v) }
            // The engine knows this frame would be the picture already
            // shown (it read no clock, or the same time, and none of the
            // signals it read changed): sleep through it.
            if showingFrame && movie.unchanged(at: at) {
                DispatchQueue.main.async {
                    guard let self else { return }
                    if let cueID { self.releaseCues(cueID) }
                    guard gen == self.generation else { return }
                    self.inflight = false
                    self.framesSlept += 1
                }
                return
            }
            var result: Result<(Frame, CGImage), MovieError>
            var poisoned = false
            var reads: FrameReadSummary?
            var sounds: [SoundEvent] = []
            var renderMs = 0.0, imageMs = 0.0
            do {
                let t0 = CACurrentMediaTime()
                var f = try movie.render(at: at)
                let t1 = CACurrentMediaTime()
                renderMs = (t1 - t0) * 1000
                if wantReads { reads = FrameReadSummary(json: movie.frameReads()) }
                if wantSounds { sounds = SoundEvent.parse(movie.sounds()) }
                if template { f.pixels = Images.templatePixels(f) }
                let img = Images.image(f)
                imageMs = (CACurrentMediaTime() - t1) * 1000
                if let img {
                    result = .success((f, img))
                } else {
                    result = .failure(MovieError(kind: "image", message: "could not make an image"))
                }
            } catch let e as MovieError {
                result = .failure(e)
                poisoned = movie.poisoned
            } catch {
                result = .failure(MovieError(kind: "error", message: "\(error)"))
            }
            DispatchQueue.main.async {
                guard let self else { return }
                // The frame's cues, after its sounds when it is up; when it
                // failed or was dropped (a reload, closed), all the same.
                defer { if let cueID { self.releaseCues(cueID) } }
                guard gen == self.generation else { return }
                self.inflight = false
                switch result {
                case .success(let (frame, img)):
                    let m0 = CACurrentMediaTime()
                    self.streak.succeeded()
                    self.lastError = nil
                    self.framesDrawn += 1
                    if wantReads { self.onReads?(reads) }
                    defer {
                        self.times.frames += 1
                        self.times.render += renderMs
                        self.times.image += imageMs
                        self.times.main += (CACurrentMediaTime() - m0) * 1000
                        self.onRenderTime?(renderMs)
                    }
                    // The same picture again: leave the image alone, so
                    // nothing is redrawn and nothing can flicker.
                    if frame.pixels == self.lastPixels {
                        self.framesUnchanged += 1
                    } else {
                        self.lastPixels = frame.pixels
                        self.onImage?(img, frame, nil)
                    }
                    // Its sounds, timed from now: the picture is up (every
                    // frame, for the timing stats, with sounds or none).
                    if self.soundOn { self.onSounds?(sounds, at, interval, tickInterval) }
                case .failure(let e):
                    if e.kind == "timeout" || poisoned {
                        // Dropped, and closed on the queue, not here.
                        let m = self.movie
                        self.movie = nil
                        self.queue.async { m?.close() }
                    }
                    self.fail(e, loaded: true, poisoned: poisoned || e.kind == "timeout")
                }
            }
        }
    }

    /// The cues a frame took (frame `id`, else whichever is pending), each
    /// at its host time from now: the frame (at unwrapped place `u`) is up,
    /// or will not be. Played even if another surface has taken over
    /// sounding since the frame took them: the shared cursor has moved past
    /// them, so the new one will not (#684).
    private func releaseCues(_ id: Int? = nil) {
        guard let p = pendingCues, id == nil || p.id == id else { return }
        pendingCues = nil
        let shown = CACurrentMediaTime()
        onCues?(p.cues.map { ($0.0, CueSchedule.playTime(at: $0.1, position: p.at, shown: shown)) })
    }

    /// The mean milliseconds per frame drawn since the last call (render,
    /// image, main thread), or nil if none was drawn; for `--stats`.
    func takeTimes() -> (render: Double, image: Double, main: Double)? {
        let t = times
        times = (0, 0, 0, 0)
        guard t.frames > 0 else { return nil }
        let n = Double(t.frames)
        return (t.render / n, t.image / n, t.main / n)
    }

    func close() {
        releaseCues()
        generation += 1
        inflight = false
        let m = movie
        movie = nil
        queue.async { m?.close() }
    }
}

/// A widget's one `CueCursor`, shared by reference among its surfaces
/// (#684).
final class CueCursorBox {
    var cursor = CueCursor()
}
