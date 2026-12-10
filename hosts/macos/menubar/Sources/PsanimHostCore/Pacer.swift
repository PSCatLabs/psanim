// When to draw: the rules of <psanim-widget> (web/widget.js, `#step`),
// without the browser. Called on every display-link tick of a visible
// surface; it answers the movie time to render, or nil to skip.

/// What the pacer needs from the movie's metadata (`psanim_meta`).
public struct MovieTiming: Equatable {
    public var duration: Double
    public var fps: Double
    public var loop: Bool
    /// "pure" renders at any time; a stateful movie only at its own ticks.
    public var pure: Bool
    /// A persistent movie (`/Persist true`): each tick paints its own frame.
    public var persistent: Bool
    /// The step's ticks a second (`tick_rate`; the movie's fps when not given).
    public var tickRate: Double

    public init(duration: Double, fps: Double, loop: Bool, pure: Bool, persistent: Bool = false, tickRate: Double = 0) {
        self.persistent = persistent
        self.tickRate = tickRate > 0 ? tickRate : fps
        self.duration = duration
        self.fps = fps
        self.loop = loop
        self.pure = pure
    }
}

public struct FramePacer {
    public let timing: MovieTiming
    public let mode: TimeMode
    /// Frames a second at most: the config's, never above the movie's /FPS.
    public let fps: Double
    /// An input changed since the last frame (a feed's signal, a reload).
    /// The clock signal does not count: it changes on every tick.
    public private(set) var dirty = true
    public private(set) var lastFrame: Int?
    public private(set) var lastRound: Int?
    public private(set) var framesDrawn = 0
    public private(set) var frameSkips = 0

    public init(timing: MovieTiming, mode: TimeMode?, fps: Double?) {
        self.timing = timing
        self.mode = mode ?? (timing.loop ? .loop : .hold)
        let movieFps = timing.fps > 0 ? timing.fps : 30
        self.fps = min(fps.flatMap { $0 > 0 ? $0 : nil } ?? movieFps, movieFps)
    }

    /// Movie time for `elapsed` seconds since the widget opened.
    public func movieTime(_ elapsed: Double) -> Double {
        let d = timing.duration
        switch mode {
        case .loop: return d > 0 ? elapsed.truncatingRemainder(dividingBy: d) : elapsed
        case .run: return elapsed
        case .hold: return min(elapsed, max(0, d - 1e-6))
        }
    }

    public mutating func markDirty() { dirty = true }

    /// Which round of a loop `elapsed` falls in (0 when not looping).
    /// Events from an earlier round are in this one's future, so a host
    /// clears them when the round changes (`web/widget.js`, `#rollover`).
    public func round(_ elapsed: Double) -> Int {
        mode == .loop && timing.duration > 0 ? Int((elapsed / timing.duration).rounded(.down)) : 0
    }

    /// The time to render at `elapsed`, or nil when the frame number at
    /// `fps` has not changed and no input has. `busy` (a frame
    /// still being drawn) skips without using up the change.
    public mutating func next(elapsed: Double, busy: Bool = false) -> Double? {
        if busy { return nil }
        let t = movieTime(elapsed)
        // A new round of a loop is a new picture even when the frame
        // number is the same (a one-frame loop).
        let r = round(elapsed)
        if let last = lastRound, last != r { dirty = true }
        lastRound = r
        // The frame number at `fps`: on the movie's clock for a loop (whose
        // rounds wrap it), on the widget's own otherwise, so a held movie
        // past its end is still asked at its fps: its time stops there but
        // the clock signal does not (#230). One that reads no clock, and no
        // input that changed, sleeps in the engine (`Movie.unchanged`).
        let index = Int(((mode == .loop ? t : elapsed) * fps + 1e-9).rounded(.down))
        if index == lastFrame && !dirty {
            frameSkips += 1
            return nil
        }
        lastFrame = index
        dirty = false
        framesDrawn += 1
        if timing.pure { return t }
        let tick = timing.fps > 0 ? timing.fps : 30
        return (t * tick + 1e-9).rounded(.down) / tick
    }
}
