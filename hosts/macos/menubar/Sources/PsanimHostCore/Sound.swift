// Sound out (#476): a widget plays the sounds its movie makes (`sound` in a
// simulation's step, #473) through the built-in voices (#474) or the
// config's own files. The design is docs/audio.md, "Sound out (design
// notes)"; hosts/macos/README.md, "Sound out", says what the host does.
//
// The parts here need no library and no device, so `swift test` runs
// them: the config, the sounds a frame made, when each plays
// (`SoundTiming`), the mixer the audio thread runs (`SoundMixer`) and the
// engine around it (`SoundOut`, which a test drives in AVAudioEngine's
// offline manual rendering mode, so no test plays a sound).
import AVFoundation
import Foundation
import os

// MARK: config

/// One name of a widget's sound map: a file and the gain to play it at
/// (#194). In JSON a file's path, or `{"file": path, "gain": 0.8}`, the
/// shape `psanim render --sounds` and the page's `sounds` take.
public struct SoundFile: Decodable, Equatable, Sendable, ExpressibleByStringLiteral {
    /// The path, relative to the config file.
    public var file: String
    /// 0 to 1, times the sound's own `/Gain` (default 1).
    public var gain: Double

    public init(file: String, gain: Double = 1) {
        self.file = file
        self.gain = gain
    }

    public init(stringLiteral file: String) {
        self.init(file: file)
    }

    enum CodingKeys: String, CodingKey { case file, gain }

    public init(from decoder: Decoder) throws {
        if let file = try? decoder.singleValueContainer().decode(String.self) {
            self.init(file: file)
            return
        }
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let all = try decoder.container(keyedBy: AnyKey.self)
        if let k = all.allKeys.first(where: { CodingKeys(rawValue: $0.stringValue) == nil }) {
            throw DecodingError.dataCorruptedError(
                forKey: k, in: all, debugDescription: "a sound has `file` and, if you like, `gain`; not `\(k.stringValue)`")
        }
        let file = try c.decode(String.self, forKey: .file)
        let gain = try c.decodeIfPresent(Double.self, forKey: .gain) ?? 1
        if !(gain >= 0 && gain <= 1) {
            throw DecodingError.dataCorruptedError(forKey: .gain, in: c, debugDescription: "a sound's `gain` is 0 to 1")
        }
        self.init(file: file, gain: gain)
    }

    private struct AnyKey: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init?(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { nil }
    }
}

/// A widget's `"sound"` block: off unless `on`.
public struct SoundConfig: Decodable, Equatable, Sendable {
    /// Play the movie's sounds (default false: a widget that makes noise
    /// unasked is a bad surprise).
    public var on: Bool
    /// The whole mix's gain, 0 to 1 (default 0.6).
    public var volume: Double
    /// A sound's name to a sound file (relative to the config file) and its
    /// gain, used instead of the built-in voice of that name, or as a new
    /// name.
    public var sounds: [String: SoundFile]
    /// Also send every sound as OSC to this `host:port` (#478, `Osc.swift`),
    /// whether or not `on` plays it here. Nil (the default): no OSC.
    public var osc: OscEndpoint?

    public init(on: Bool = false, volume: Double = 0.6, sounds: [String: SoundFile] = [:], osc: OscEndpoint? = nil) {
        self.on = on
        self.volume = volume
        self.sounds = sounds
        self.osc = osc
    }

    enum CodingKeys: String, CodingKey { case on, volume, sounds, osc }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        on = try c.decodeIfPresent(Bool.self, forKey: .on) ?? false
        volume = try c.decodeIfPresent(Double.self, forKey: .volume) ?? 0.6
        sounds = try c.decodeIfPresent([String: SoundFile].self, forKey: .sounds) ?? [:]
        if let o = try c.decodeIfPresent(String.self, forKey: .osc) {
            guard let e = OscEndpoint(o) else {
                throw DecodingError.dataCorruptedError(
                    forKey: .osc, in: c, debugDescription: "`osc` is `host:port`, such as \"127.0.0.1:57120\"")
            }
            osc = e
        } else {
            osc = nil
        }
        if !(volume >= 0 && volume <= 1) {
            throw DecodingError.dataCorruptedError(forKey: .volume, in: c, debugDescription: "`volume` is 0 to 1")
        }
        for (name, s) in sounds where name.isEmpty || s.file.isEmpty {
            throw DecodingError.dataCorruptedError(
                forKey: .sounds, in: c, debugDescription: "`sounds` maps a sound's name to a file's path, neither empty")
        }
    }
}

// MARK: the sounds a frame made

/// One sound from `psanim_sounds`: the movie time of the tick that made
/// it, the name, the options given and whether the tick ran only to catch
/// up (a replay, which is not played).
public struct SoundEvent: Equatable, Sendable {
    public var t: Double
    public var name: String
    public var opts: [String: Double]
    public var catchup: Bool

    public init(t: Double, name: String, opts: [String: Double] = [:], catchup: Bool = false) {
        self.t = t
        self.name = name
        self.opts = opts
        self.catchup = catchup
    }

    /// The JSON array `psanim_sounds` gives; anything unreadable is left out.
    public static func parse(_ json: String) -> [SoundEvent] {
        guard json.count > 2, let data = json.data(using: .utf8),
              let list = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else { return [] }
        return parse(list: list)
    }

    /// A list of `{t, name, opts, catchup}` already read from JSON: the
    /// outbox's, or the meta's `"cues"` (#194, which have no `catchup`).
    public static func parse(list: [[String: Any]]) -> [SoundEvent] {
        list.compactMap { d in
            guard let t = (d["t"] as? NSNumber)?.doubleValue, let name = d["name"] as? String, !name.isEmpty
            else { return nil }
            var opts: [String: Double] = [:]
            for (k, v) in d["opts"] as? [String: Any] ?? [:] {
                if let n = v as? NSNumber { opts[k] = n.doubleValue }
            }
            return SoundEvent(t: t, name: name, opts: opts, catchup: (d["catchup"] as? Bool) ?? false)
        }
    }

    /// The options for the voice, as `psanim_voice` takes them: keys in
    /// order, without `Pan` (where a sound sits is the mix's, so one
    /// buffer serves every pan).
    public var voiceOptionsJSON: String {
        let parts = opts.filter { $0.key != "Pan" }.sorted { $0.key < $1.key }
            .map { "\"\($0.key)\":\(Self.number($0.value))" }
        return "{" + parts.joined(separator: ",") + "}"
    }

    /// -1 (left) to 1 (right); 0 when not given.
    public var pan: Double { min(1, max(-1, opts["Pan"] ?? 0)) }

    /// The gain a sound file is played at (a built-in voice applies its own).
    public var gain: Double { min(1, max(0, opts["Gain"] ?? 1)) }

    private static func number(_ d: Double) -> String {
        d.isFinite ? formatNumber(d) : "0"
    }
}

// MARK: when a sound plays

/// When a frame's sounds play, on CACurrentMediaTime's clock
/// (docs/audio.md, "Live: how the host hears and when it plays").
public enum SoundTiming {
    /// A sound this much older than its frame is dropped (a frame drawn on
    /// waking from sleep, after a stall or a reload, runs many ticks).
    public static let staleAfter = 0.25

    /// The time a sound made by the tick at movie time `t` plays, for a
    /// frame of movie time `frameTime` shown at `shown`, a surface drawing
    /// a frame every `interval` seconds: the rule `render` follows (#475,
    /// `docs/cli.md`, "Sounds a movie makes"), one frame interval after
    /// the tick and never before the frame that shows it, put on this
    /// frame's clock: `shown + max(0, lag - (frameTime - t))`, where `lag`
    /// is the interval, less one tick (`tickInterval`) for a persistent
    /// movie, whose tick paints the frame at its own time (so a tick on
    /// its frame plays with it). Anchored to this frame, never the last, so
    /// a frame drawn on waking does not wait out the gap. Never after
    /// `shown + interval`. Nil when the sound is stale: older than the
    /// frame by more than 0.25 s, or than one interval when that is longer
    /// (a widget drawing twice a second still sounds).
    public static func playTime(t: Double, frameTime: Double, shown: Double, interval: Double,
                                tickInterval: Double = 0) -> Double?
    {
        let d = max(0, interval)
        let age = frameTime - t
        if age > max(staleAfter, d) { return nil }
        let lag = max(0, d - max(0, tickInterval))
        return min(shown + d, shown + max(0, lag - age))
    }

    /// The sounds of one frame to play, with their times: catch-up sounds
    /// and stale ones left out (counted in `dropped`).
    public static func schedule(_ sounds: [SoundEvent], frameTime: Double, shown: Double, interval: Double,
                                tickInterval: Double = 0) -> (play: [(SoundEvent, Double)], dropped: Int)
    {
        var play: [(SoundEvent, Double)] = []
        var dropped = 0
        for s in sounds where !s.catchup {
            if let at = playTime(t: s.t, frameTime: frameTime, shown: shown, interval: interval,
                                 tickInterval: tickInterval)
            {
                play.append((s, at))
            } else {
                dropped += 1
            }
        }
        return (play, dropped)
    }
}

// MARK: cues

/// Which of a movie's cues (`/Cues`, #194: the meta's `"cues"`) each frame
/// plays, and when, on the movie's unwrapped clock: a frame's place `u` is
/// its movie time plus the rounds a loop has made times the duration, so
/// a looping movie's cues come again each round. A frame takes the cues
/// from where the last one's reach ended up to one interval past its own
/// place, so each cue is taken once, by the frame before it (or the frame
/// on it), and plays at `playTime`. A frame at the same place as the last
/// (drawn again) takes none, and so does one a little behind it (less than
/// an interval: another surface's frame), except for cues past the last
/// one's reach. Taken afresh, from the frame's own place on (a cue there
/// included), at the first frame, after a step back of an interval or more
/// (a new time mode, a reload) and after a step forward of more than one interval
/// and 0.25 s (a frame over 0.25 s late: a surface waking, a stall; a
/// frame only a little late takes the cues it passed, so a slow movie's
/// ordinary jitter loses none): cues already past are not
/// played late, as a catch-up sound is not. A cue at or after the duration
/// is never heard, as in `psanim render`. The page's `CueSchedule`
/// (web/sound-out.js) is the same rule, tested on the same table
/// (web/test/cue-cases.json). Where the taking has got to is a
/// `CueCursor`: a schedule keeps its own, or a widget's surfaces share one
/// (`take(position:interval:loop:cursor:)`), so a surface taking over
/// sounding goes on from the last one's reach (#684).
public struct CueSchedule: Sendable {
    /// At most this many cues are taken a frame (`sound`'s limit a tick).
    public static let maxPerFrame = 64

    /// The cues that can be heard, in order of time.
    public let cues: [SoundEvent]
    public let duration: Double
    private var cursor = CueCursor()

    public init(cues: [SoundEvent] = [], duration: Double = 0) {
        self.duration = duration
        self.cues = cues.enumerated()
            .filter { $0.element.t.isFinite && $0.element.t >= 0 && $0.element.t < duration && !$0.element.name.isEmpty }
            .sorted { ($0.element.t, $0.offset) < ($1.element.t, $1.offset) }
            .map { SoundEvent(t: $0.element.t, name: $0.element.name, opts: $0.element.opts) }
    }

    public var isEmpty: Bool { cues.isEmpty }

    /// Forget where the last frame was: the next takes afresh.
    public mutating func reset() {
        cursor.reset()
    }

    /// The cues for a frame at unwrapped place `u`, frames coming every
    /// `interval` seconds, `loop` for a movie whose time wraps: each with
    /// its own place on the unwrapped clock.
    public mutating func take(position u: Double, interval: Double, loop: Bool) -> [(SoundEvent, Double)] {
        var c = cursor
        defer { cursor = c }
        return take(position: u, interval: interval, loop: loop, cursor: &c)
    }

    /// `take(position:interval:loop:)` from `cursor`, which it moves on,
    /// not this schedule's own: one cursor for all of a widget's surfaces.
    public func take(position u: Double, interval: Double, loop: Bool,
                     cursor: inout CueCursor) -> [(SoundEvent, Double)]
    {
        let d = max(0, interval.isFinite ? interval : 0)
        guard u.isFinite, !cues.isEmpty else { return [] }
        var from = cursor.upTo ?? u
        var closed = false
        if let l = cursor.last, u > l - d || u == l, u - l <= d + SoundTiming.staleAfter {
            if u == l { return [] }
        } else {
            from = u
            closed = true
            cursor.upTo = u
        }
        let to = u + d
        cursor.last = u
        cursor.upTo = max(cursor.upTo ?? to, to)
        var out: [(SoundEvent, Double)] = []
        let L = duration
        let looping = loop && L > 0
        let k0 = looping ? max(0, Int((from / L).rounded(.down))) : 0
        let k1 = looping ? Int((to / L).rounded(.down)) : 0
        var k = k0
        while k <= k1, out.count < Self.maxPerFrame {
            let base = looping ? Double(k) * L : 0
            var i = first(from - base)
            while i < cues.count, out.count < Self.maxPerFrame {
                let at = base + cues[i].t
                if at > to { break }
                if at > from || (at == from && closed) { out.append((cues[i], at)) }
                i += 1
            }
            k += 1
        }
        return out
    }

    /// The host time a cue at unwrapped place `at` plays, for a frame at
    /// place `u` put up at `shown`: `shown + (at - u)`, never before
    /// `shown` (a cue the frame is already past plays with it).
    public static func playTime(at: Double, position u: Double, shown: Double) -> Double {
        shown + max(0, at - u)
    }

    /// The first cue at or after movie time `t`.
    private func first(_ t: Double) -> Int {
        var lo = 0, hi = cues.count
        while lo < hi {
            let mid = (lo + hi) / 2
            if cues[mid].t < t { lo = mid + 1 } else { hi = mid }
        }
        return lo
    }
}

/// Where taking a movie's cues has got to (`CueSchedule`): the last
/// frame's place and how far its reach went. A widget keeps one for all
/// its surfaces (#684), so the surface that takes over sounding (the
/// panel opened, full screen) goes on from where the last one's reach
/// ended, and a cue that surface took is not taken again.
public struct CueCursor: Sendable, Equatable {
    var upTo: Double?
    var last: Double?

    public init() {}

    /// Forget where the last frame was: the next takes afresh.
    public mutating func reset() {
        upTo = nil
        last = nil
    }
}

/// What `--stats` says of a widget's sounds each second: how many played
/// and were dropped, how long after its picture each plays, and how much
/// the sounding surface's frames wander against the movie's clock when
/// they are put up (the error in the spacing of two sounds from different
/// frames).
public struct SoundStats: Sendable {
    public var played = 0
    public var dropped = 0
    /// The frame sounds among `played`, which `lateSum` is over (a cue
    /// plays at its own time, not after a picture).
    public var timed = 0
    public var lateSum = 0.0
    public var lateMax = 0.0
    /// |(shown − shown′) − (tF − tF′)| between frames in a row.
    public var jitterSum = 0.0
    public var jitterMax = 0.0
    public var jitterCount = 0
    private var last: (shown: Double, frameTime: Double)?

    public init() {}

    public mutating func frame(shown: Double, frameTime: Double, plays: [Double], dropped: Int) {
        self.dropped += dropped
        for at in plays {
            played += 1
            timed += 1
            lateSum += at - shown
            lateMax = max(lateMax, at - shown)
        }
        if let l = last, frameTime > l.frameTime, frameTime - l.frameTime < 1 {
            let j = abs((shown - l.shown) - (frameTime - l.frameTime))
            jitterSum += j
            jitterMax = max(jitterMax, j)
            jitterCount += 1
        }
        last = (shown, frameTime)
    }

    /// Cues played (`CueSchedule`): counted, not timed against a frame.
    public mutating func cues(played n: Int) {
        played += n
    }

    /// One line, and counters back to zero (the last frame is kept).
    public mutating func take() -> String {
        defer {
            played = 0; dropped = 0; timed = 0; lateSum = 0; lateMax = 0
            jitterSum = 0; jitterMax = 0; jitterCount = 0
        }
        let ms = { (s: Double) in String(format: "%.1f", s * 1000) }
        var out = "sound played \(played) dropped \(dropped)"
        if timed > 0 { out += " after picture mean \(ms(lateSum / Double(timed))) max \(ms(lateMax)) ms" }
        if jitterCount > 0 { out += " frame jitter mean \(ms(jitterSum / Double(jitterCount))) max \(ms(jitterMax)) ms" }
        return out
    }
}

// MARK: the mixer

/// Samples the audio thread reads. The mixer holds a reference to each
/// buffer it was handed from `schedule` until the audio thread says the
/// voice is over (`SoundMixer.collect` lets it go, off the audio thread).
public final class VoiceBuffer: @unchecked Sendable {
    public let count: Int
    let base: UnsafeMutablePointer<Float>

    public init(_ samples: [Float]) {
        count = samples.count
        base = .allocate(capacity: max(1, samples.count))
        samples.withUnsafeBufferPointer { p in
            if let b = p.baseAddress { base.initialize(from: b, count: samples.count) }
        }
    }

    deinit { base.deallocate() }

    public subscript(i: Int) -> Float { base[i] }
}

/// Mixes voices at sample offsets into a stereo output, on the audio
/// thread. Other threads hand it voices through `schedule`, under a short
/// lock the audio thread only tries (it never waits: a voice handed over
/// while it holds the lock is taken at the next buffer). Nothing on the
/// audio thread allocates or frees: each voice's buffer is retained when
/// it is scheduled, and the audio thread hands a voice that is over (or
/// gave way) back under the same lock, to be released by `collect`.
/// Nothing it plays stops on a step (#637): a voice that gives way fades
/// out, and a mute glides the whole mix to silence, each over
/// `volumeRamp` on a smootherstep.
public final class SoundMixer: @unchecked Sendable {
    /// At most this many voices sound at once; a new one takes the place
    /// of the voice that started first, which fades out over `volumeRamp`
    /// (one that has not sounded yet is dropped).
    public static let maxVoices = 32
    /// Voices that gave way and are still fading, beyond the 32; one more
    /// is cut at once (it takes 32 voices giving way within 10 ms).
    public static let maxFading = 32
    /// Voices handed over and not yet taken; more are dropped.
    public static let maxPending = 256
    /// Voices over and not yet handed back; more are kept (leaked) rather
    /// than released on the audio thread.
    static let maxDone = 1024

    struct Voice {
        var owner: Unmanaged<VoiceBuffer>
        var base: UnsafePointer<Float>
        var count: Int
        /// The host time (seconds) its first sample plays at.
        var at: Double
        var left: Float
        var right: Float
    }

    struct Playing {
        var owner: Unmanaged<VoiceBuffer>
        var base: UnsafePointer<Float>
        var count: Int
        /// The sample to play next; negative: samples until it starts.
        var pos: Int
        var left: Float
        var right: Float
        /// Samples left of its fade out once it gave way; 0: not fading.
        var fade = 0
    }

    private struct Shared {
        var pending: [Voice] = []
        var volume: Float = 1
        var muted = false
        /// The host time the mix has been exact silence from (the gain at
        /// 0 and its glide over); nil while it may sound.
        var silentFrom: Double?
        var dropped = 0
        var timing = MixTiming()
        /// The newest render's frames and how far ahead of now it was heard.
        var lastFrames = 0
        var lastAhead: Double?
        /// Buffers of voices that are over, to release (`collect`).
        var finished: [Unmanaged<VoiceBuffer>] = []
        var leaked = 0
    }

    /// How the audio thread met its voices, since the last `takeTiming`.
    public struct MixTiming: Equatable, Sendable {
        /// Voices whose time had passed when their buffer was rendered:
        /// they started at its first sample, late by up to `lateMax` s.
        public var late = 0
        public var lateMax = 0.0
        /// Voices that started on their own sample.
        public var onTime = 0
        /// Renders whose time stamp carried a host time, and those that did not.
        public var hostTimed = 0
        public var guessed = 0
        /// How far ahead of the clock's now the rendered buffer is heard (s): sum and count.
        public var aheadSum = 0.0
        public var aheadCount = 0

        mutating func add(_ o: MixTiming) {
            late += o.late; lateMax = max(lateMax, o.lateMax); onTime += o.onTime
            hostTimed += o.hostTimed; guessed += o.guessed
            aheadSum += o.aheadSum; aheadCount += o.aheadCount
        }
    }

    public let rate: Double
    private let shared: OSAllocatedUnfairLock<Shared>
    // The audio thread's own, made here so it never allocates.
    private let taken: UnsafeMutablePointer<Voice>
    private let playing: UnsafeMutablePointer<Playing>
    private var playingCount = 0
    /// The mix's gain now, on the audio thread, and the ramp to the last
    /// volume set (#628): a change glides over `rampLength` samples on a
    /// smootherstep, from wherever the gain is, so it never steps.
    private var volume: Float = 1
    private var rampFrom: Float = 1
    private var rampTo: Float = 1
    private var rampPos = 0
    private let rampLength: Int
    private var silentAt: Double?
    /// The audio thread's own, handed over when it next gets the lock.
    private var timing = MixTiming()
    private let done: UnsafeMutablePointer<Unmanaged<VoiceBuffer>>
    private var doneCount = 0
    private var leaked = 0

    public init(rate: Double, volume: Double = 1) {
        self.rate = rate
        var s = Shared()
        s.pending.reserveCapacity(Self.maxPending)
        s.finished.reserveCapacity(Self.maxDone)
        s.volume = Float(volume)
        shared = OSAllocatedUnfairLock(uncheckedState: s)
        self.volume = Float(volume)
        rampFrom = Float(volume)
        rampTo = Float(volume)
        rampLength = max(1, Int((rate * Self.volumeRamp).rounded()))
        rampPos = rampLength
        taken = .allocate(capacity: Self.maxPending)
        playing = .allocate(capacity: Self.maxVoices + Self.maxFading)
        done = .allocate(capacity: Self.maxDone)
    }

    /// Only once the audio thread can no longer call `render` (its engine
    /// and node are gone): every buffer still held is let go.
    deinit {
        reset()
        collect()
        taken.deallocate()
        playing.deallocate()
        done.deallocate()
    }

    /// Play `buffer` from host time `at`, `gain` times, at `pan` (-1 left
    /// to 1 right, an equal-power law: centre is −3 dB a side). Any thread
    /// but the audio thread. The mixer keeps `buffer` alive until it has
    /// played (or was dropped).
    public func schedule(_ buffer: VoiceBuffer, at: Double, gain: Double = 1, pan: Double = 0) {
        guard buffer.count > 0 else { return }
        let a = (min(1, max(-1, pan)) + 1) * Double.pi / 4
        let g = max(0, gain)
        let owner = Unmanaged.passRetained(buffer)
        let v = Voice(owner: owner, base: UnsafePointer(buffer.base), count: buffer.count, at: at,
                      left: Float(cos(a) * g), right: Float(sin(a) * g))
        let taken = shared.withLockUnchecked { s -> Bool in
            if s.pending.count < Self.maxPending { s.pending.append(v); return true }
            s.dropped += 1
            return false
        }
        if !taken { owner.release() }
    }

    /// Release the buffers of voices that are over. Any thread but the
    /// audio thread (`SoundOut` calls it on its queue with each `play`).
    public func collect() {
        let list = shared.withLockUnchecked { s -> [Unmanaged<VoiceBuffer>] in
            defer { s.finished.removeAll(keepingCapacity: true) }
            return s.finished
        }
        for o in list { o.release() }
    }

    /// Buffers kept for ever because the audio thread had nowhere to hand
    /// them back (it never got the lock for 1024 voices): normally 0.
    public var leakedBuffers: Int { shared.withLockUnchecked { $0.leaked } }

    /// On the audio thread: a voice is over; its buffer goes back at the
    /// next lock.
    private func finish(_ o: Unmanaged<VoiceBuffer>) {
        if doneCount < Self.maxDone {
            done[doneCount] = o
            doneCount += 1
        } else {
            leaked += 1
        }
    }

    /// How long a change of volume, a mute and a voice that gives way
    /// take to fade, in seconds: as the web host's fade (#579).
    public static let volumeRamp = 0.01

    /// The mix's gain, 0 to 1. Any thread. It glides there over
    /// `volumeRamp` from the next buffer; the volume given to `init` holds
    /// from the first sample.
    public func setVolume(_ v: Double) {
        shared.withLockUnchecked { $0.volume = Float(min(1, max(0, v))) }
    }

    /// Muted, the mix glides to exact silence over `volumeRamp` from the
    /// next buffer (`SoundOut.stop` waits for it); unmuted, back to the
    /// volume. Voices play on meanwhile, unheard. Any thread.
    public func mute(_ on: Bool) {
        // What the audio thread said of silence predates this: forgotten
        // until its next buffer says again, so `stop` never halts on a
        // silence from before an unmute.
        shared.withLockUnchecked { $0.muted = on; $0.silentFrom = nil }
    }

    /// The host time from which the mix is exact silence (the gain is 0
    /// and its glide there is over), as the audio thread said at its last
    /// buffer; nil while it may sound.
    public var silentFrom: Double? { shared.withLockUnchecked { $0.silentFrom } }

    /// Voices dropped since the last call because too many were pending.
    public func takeDropped() -> Int {
        shared.withLockUnchecked { s in defer { s.dropped = 0 }; return s.dropped }
    }

    /// How far ahead of now a sound must be handed over to start on its own
    /// sample: the render runs `ahead` of the time it is heard, and the next
    /// one may be a whole buffer away, plus 2 ms. At most 60 ms; 25 ms
    /// before the first render says.
    public var lead: Double {
        shared.withLockUnchecked { s in
            guard let a = s.lastAhead, s.lastFrames > 0 else { return 0.025 }
            return min(0.06, max(0, a + Double(s.lastFrames) / rate + 0.002))
        }
    }

    /// What the audio thread has said of its timing since the last call.
    public func takeTiming() -> MixTiming {
        shared.withLockUnchecked { s in defer { s.timing = MixTiming() }; return s.timing }
    }

    /// Voices sounding or waiting to (audio thread, or while it is stopped).
    public var voicesPlaying: Int { playingCount }

    /// On the audio thread: `frames` samples of the mix into `left` and
    /// `right` (overwritten), the first of them heard at host time `time`.
    /// `hostTimed`: `time` came from the render's time stamp (else it is a
    /// guess); `ahead`: how far `time` is ahead of now, for the stats.
    public func render(left: UnsafeMutablePointer<Float>, right: UnsafeMutablePointer<Float>, frames: Int, time: Double,
                       hostTimed: Bool = true, ahead: Double? = nil)
    {
        if hostTimed { timing.hostTimed += 1 } else { timing.guessed += 1 }
        if let ahead { timing.aheadSum += ahead; timing.aheadCount += 1 }
        left.update(repeating: 0, count: frames)
        right.update(repeating: 0, count: frames)
        var n = 0
        let taken = self.taken
        let said = timing
        if let (k, vol) = shared.withLockIfAvailableUnchecked({ s -> (Int, Float) in
            s.lastFrames = frames
            if let ahead { s.lastAhead = ahead }
            let k = s.pending.count
            for i in 0..<k { taken[i] = s.pending[i] }
            s.pending.removeAll(keepingCapacity: true)
            s.timing.add(said)
            // The voices that are over, as many as fit without allocating.
            let room = min(doneCount, Self.maxDone - s.finished.count)
            for i in 0..<room { s.finished.append(done[i]) }
            for i in room..<doneCount { done[i - room] = done[i] }
            doneCount -= room
            s.leaked += leaked
            leaked = 0
            s.silentFrom = silentAt
            return (k, s.muted ? 0 : s.volume)
        }) {
            n = k
            if vol != rampTo {
                rampFrom = volume
                rampTo = vol
                rampPos = 0
            }
            timing = MixTiming()
        }
        for i in 0..<n {
            let v = taken[i]
            // A voice due before this buffer (handed over late) starts now,
            // whole, rather than losing its attack.
            let raw = Int(((v.at - time) * rate).rounded())
            if raw < 0 {
                timing.late += 1
                timing.lateMax = max(timing.lateMax, time - v.at)
            } else {
                timing.onTime += 1
            }
            let offset = max(0, raw)
            let p = Playing(owner: v.owner, base: v.base, count: v.count, pos: -offset, left: v.left, right: v.right)
            var sounding = 0
            var oldest = -1
            for j in 0..<playingCount where playing[j].fade == 0 {
                sounding += 1
                if oldest < 0 || playing[j].pos > playing[oldest].pos { oldest = j }
            }
            if sounding < Self.maxVoices {
                playing[playingCount] = p
                playingCount += 1
            } else if playing[oldest].pos > 0 && playingCount < Self.maxVoices + Self.maxFading {
                // The voice furthest through (the first to start) gives
                // way: it fades out from this buffer's first sample (#637:
                // cut, it clicked), beside the new one.
                playing[oldest].fade = rampLength
                playing[playingCount] = p
                playingCount += 1
            } else {
                // Not sounded yet (nothing to cut), or no room to fade.
                finish(playing[oldest].owner)
                playing[oldest] = p
            }
        }
        var j = 0
        while j < playingCount {
            var p = playing[j]
            let start = max(0, -p.pos)
            var faded = false
            if start < frames {
                let from = p.pos + start
                var m = min(frames - start, p.count - from)
                let gl = p.left, gr = p.right
                if p.fade > 0 {
                    // Fading (it has sounded, so `start` is 0): the gain
                    // falls on a smootherstep to exactly 0 at the fade's
                    // last sample.
                    m = min(m, p.fade)
                    let len = Double(rampLength)
                    for i in 0..<m {
                        let g = Float(Self.smoother(Double(p.fade - 1 - i) / len))
                        let s = p.base[from + i] * g
                        left[start + i] += s * gl
                        right[start + i] += s * gr
                    }
                    p.fade -= m
                    faded = p.fade == 0
                } else {
                    for i in 0..<m {
                        let s = p.base[from + i]
                        left[start + i] += s * gl
                        right[start + i] += s * gr
                    }
                }
            }
            p.pos += frames
            if p.pos >= p.count || faded {
                finish(p.owner)
                playingCount -= 1
                playing[j] = playing[playingCount]
            } else {
                playing[j] = p
                j += 1
            }
        }
        // The volume, then the clip. While a ramp runs the gain moves each
        // sample; once it is over it is the volume itself, so 0 is exact
        // silence.
        var i = 0
        while i < frames && rampPos < rampLength {
            rampPos += 1
            // In Double: in Float the polynomial near 1 is off by more
            // than its last steps, and the glide would not be monotonic.
            let u = Double(rampPos) / Double(rampLength)
            volume = rampPos == rampLength
                ? rampTo : Float(Double(rampFrom) + (Double(rampTo) - Double(rampFrom)) * Self.smoother(u))
            left[i] = min(1, max(-1, left[i] * volume))
            right[i] = min(1, max(-1, right[i] * volume))
            i += 1
        }
        // Silent from the first sample at a gain of exactly 0, for
        // `SoundOut.stop`: heard at `time` plus that many samples.
        if volume == 0 {
            if silentAt == nil { silentAt = time + Double(i) / rate }
        } else {
            silentAt = nil
        }
        let vol = volume
        while i < frames {
            left[i] = min(1, max(-1, left[i] * vol))
            right[i] = min(1, max(-1, right[i] * vol))
            i += 1
        }
    }

    /// Perlin's smootherstep, 0 to 1 as `u` goes 0 to 1: no corner at
    /// either end (the voices' ramps, `crate::voice` in the engine).
    static func smoother(_ u: Double) -> Double {
        u * u * u * (10 + u * (6 * u - 15))
    }

    /// Forget every voice (only while the audio thread is not running);
    /// their buffers are let go.
    public func reset() {
        for i in 0..<playingCount { playing[i].owner.release() }
        playingCount = 0
        for i in 0..<doneCount { done[i].release() }
        doneCount = 0
        let pending = shared.withLockUnchecked { s -> [Voice] in
            defer { s.pending.removeAll(keepingCapacity: true) }
            return s.pending
        }
        for v in pending { v.owner.release() }
    }
}

/// `n` samples at `from` Hz to `to` Hz, by straight lines between them
/// (a sound file at another rate than the output's).
public func resample(_ x: [Float], from: Double, to: Double) -> [Float] {
    guard from > 0, to > 0, from != to, x.count > 1 else { return x }
    let n = Int((Double(x.count) * to / from).rounded(.down))
    let step = from / to
    var out = [Float](repeating: 0, count: max(0, n))
    for i in 0..<out.count {
        let p = Double(i) * step
        let k = Int(p)
        let f = Float(p - Double(k))
        let a = x[min(k, x.count - 1)], b = x[min(k + 1, x.count - 1)]
        out[i] = a + (b - a) * f
    }
    return out
}

// MARK: idle

/// When a sound out's engine pauses (#580): `after` seconds once the last
/// voice handed to it is over. A running output keeps `coreaudiod`'s
/// `PreventUserIdleSystemSleep` assertion, which a paused engine lets go;
/// the price is the engine's start-up on the next sound (measured on its
/// own: `start()` 26 ms, its first render 36 ms after).
public struct SoundIdle: Equatable, Sendable {
    /// Seconds with no voice sounding before the engine pauses.
    public static let after: Double = 30

    /// The host time the last voice handed over is over (its time, the
    /// lead and its length), or when the engine last started.
    public private(set) var busyUntil: Double

    public init(now: Double) { busyUntil = now }

    /// A voice sounds until `t`: never moves the time back.
    public mutating func busy(until t: Double) {
        if t.isFinite { busyUntil = max(busyUntil, t) }
    }

    /// The engine started again at `now`: busy from then.
    public mutating func started(at now: Double) { busyUntil = now }

    /// Whether the engine may pause at `now`.
    public func idle(at now: Double, after: Double = Self.after) -> Bool { now >= busyUntil + after }

    /// When to look again, from `now`: at least half a second away.
    public func nextCheck(from now: Double, after: Double = Self.after) -> Double { max(0.5, busyUntil + after - now) }
}

// MARK: the engine

/// One widget's sound out: its own AVAudioEngine (not the audio feed's,
/// which may be input-only or stopped) with one AVAudioSourceNode that
/// runs a `SoundMixer`, on CACurrentMediaTime's clock. Voices are made on
/// a serial queue of its own, from the built-in voices (`voice`, the
/// library's `psanim_voice`) or the config's files, and kept by name,
/// options and rate. `start`, `stop` and `play` are called on the main thread.
/// With no voice sounding for `SoundIdle.after` seconds the engine pauses
/// (`idle`), and the next `play` starts it again (#580).
public final class SoundOut: @unchecked Sendable {
    /// The samples of a built-in voice: name, options as JSON, rate; nil
    /// (and why) when it cannot be made.
    public typealias VoiceMaker = @Sendable (String, String, Double) -> Result<[Float], SoundError>
    /// The host time (seconds) of the first sample of a render, and
    /// whether it came from the time stamp (else it is a guess).
    public typealias Clock = @Sendable (UnsafePointer<AudioTimeStamp>) -> (time: Double, hostTimed: Bool)

    /// Seconds on CACurrentMediaTime's clock (mach absolute time).
    public static func hostNow() -> Double { Double(mach_absolute_time()) * ticksToSeconds }

    private static let ticksToSeconds: Double = {
        var tb = mach_timebase_info_data_t()
        mach_timebase_info(&tb)
        return Double(tb.numer) / Double(tb.denom) / 1e9
    }()

    /// The render's host time stamp when valid, else now.
    public static let hostClock: Clock = { ts in
        let s = ts.pointee
        if s.mFlags.contains(.hostTimeValid) { return (Double(s.mHostTime) * ticksToSeconds, true) }
        return (hostNow(), false)
    }

    public struct SoundError: Error, Equatable, Sendable {
        public var message: String
        public init(_ message: String) { self.message = message }
    }

    /// The most voice buffers kept, and the most samples among them.
    public static let cacheEntries = 128
    public static let cacheSamples = 8_000_000

    public let config: SoundConfig
    private let files: [String: URL]
    private let voice: VoiceMaker
    private let clock: Clock
    private let queue: DispatchQueue
    /// Makes the engine `start` runs (a test's is in offline manual rendering mode).
    var makeEngine: () -> AVAudioEngine = { AVAudioEngine() }
    /// Said once each on stderr (a name with no voice, an unreadable file).
    public var warn: @Sendable (String) -> Void = { _ in }

    // The main thread's.
    private var engine: AVAudioEngine?
    private var observer: NSObjectProtocol?
    private var wanted = false
    /// The engine is paused for want of sounds (it still counts as running).
    public private(set) var idle = false
    /// Bumped to cancel the idle check that is waiting.
    private var idleCheck = 0
    /// `stop` waits for the mix to glide to silence before it halts the
    /// engine; bumped to cancel that wait (`start`, `halt`).
    private var stopping = false
    private var stopCheck = 0
    private let idleAfter: Double
    /// Main thread and queue: when the last voice is over.
    private let busy = OSAllocatedUnfairLock(initialState: SoundIdle(now: 0))
    // The queue's.
    private var mixer: SoundMixer?
    private var cache: [String: (buffer: VoiceBuffer, used: Int)] = [:]
    private var cachedSamples = 0
    private var useCount = 0
    private var warned = Set<String>()
    private var fileSamples: [String: (samples: [Float], rate: Double)] = [:]
    /// Added to every sound's time: the mixer's measured `lead`, or this.
    private let fixedLead: Double?
    /// The lead added to the newest sounds (the queue's; `--stats`).
    private var leadUsed: Double?

    /// `lead`: a fixed time added to every sound's (a test's 0); nil, the
    /// mixer's measured `SoundMixer.lead`, so a sound handed over at once
    /// still starts on its own sample and every sound keeps its spacing.
    /// `idleAfter`: seconds with no voice sounding before the engine pauses.
    public init(config: SoundConfig, files: [String: URL], label: String, voice: @escaping VoiceMaker,
                clock: @escaping Clock, lead: Double? = nil, idleAfter: Double = SoundIdle.after)
    {
        self.fixedLead = lead
        self.idleAfter = idleAfter
        self.config = config
        self.files = files
        self.voice = voice
        self.clock = clock
        queue = DispatchQueue(label: "psanim.sound.\(label)", qos: .userInteractive)
    }

    /// Started and not stopped, paused for idleness or not.
    public var running: Bool { engine != nil && !stopping }

    /// Start on the default output; nil once it runs, else why not.
    /// Started again while `stop` waits, the mix glides back up.
    @discardableResult
    public func start() -> String? {
        wanted = true
        if stopping {
            stopping = false
            stopCheck += 1
            queue.sync { self.mixer }?.mute(false)
            // An idle check that came meanwhile gave up: look again.
            if engine != nil, !idle { scheduleIdleCheck() }
        }
        guard engine == nil else { return nil }
        let why = startOnce()
        lastWhy = why
        if why != nil { retryLater() }
        return why
    }

    private var retryPending = false
    private var lastWhy: String?

    /// No output yet (none, or one going away): try again every 3 s while
    /// wanted, saying a new reason once.
    private func retryLater() {
        guard !retryPending else { return }
        retryPending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            guard let self else { return }
            self.retryPending = false
            guard self.wanted, self.engine == nil else { return }
            let why = self.startOnce()
            if let why, why != self.lastWhy { self.warn(why) }
            self.lastWhy = why
            if why != nil { self.retryLater() }
        }
    }

    private func startOnce() -> String? {
        let engine = makeEngine()
        let rate = engine.outputNode.outputFormat(forBus: 0).sampleRate
        guard rate > 0 else { return "no audio output device" }
        if let why = attach(to: engine, rate: rate) { return why }
        engine.prepare()
        do {
            try engine.start()
        } catch {
            detach()
            return "the sound engine did not start: \(error.localizedDescription)"
        }
        self.engine = engine
        idle = false
        let now = Self.hostNow()
        busy.withLock { $0.started(at: now) }
        scheduleIdleCheck()
        // Another output chosen, headphones in: start again on it (at its rate).
        observer = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            guard let self, self.wanted else { return }
            self.halt()
            if let why = self.start() { self.warn("restarting on the new output: \(why)") }
        }
        return nil
    }

    /// A source node mixing at `rate` on `engine`, into its main mixer.
    /// Public for the offline test, which builds the engine itself.
    public func attach(to engine: AVAudioEngine, rate: Double) -> String? {
        guard let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2) else {
            return "no audio format at \(formatNumber(rate)) Hz"
        }
        let mixer = SoundMixer(rate: rate, volume: config.volume)
        let clock = self.clock
        let source = AVAudioSourceNode(format: format) { _, ts, frames, list -> OSStatus in
            let abl = UnsafeMutableAudioBufferListPointer(list)
            guard let outL = abl.first?.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
            let outR = abl.count > 1 ? abl[1].mData?.assumingMemoryBound(to: Float.self) ?? outL : outL
            // One buffer (not expected for this format): both sides into it.
            let (t, timed) = clock(ts)
            mixer.render(left: outL, right: outR, frames: Int(frames), time: t, hostTimed: timed,
                         ahead: t - SoundOut.hostNow())
            return noErr
        }
        engine.attach(source)
        engine.connect(source, to: engine.mainMixerNode, format: format)
        queue.sync {
            self.mixer = mixer
            // Voices are made at the output's rate: another rate starts afresh.
            self.cache = [:]
            self.cachedSamples = 0
        }
        return nil
    }

    private func detach() {
        queue.sync { self.mixer = nil }
    }

    /// Look again once the last voice has been over `idleAfter` seconds:
    /// pause the engine then, unless a voice came meanwhile.
    private func scheduleIdleCheck() {
        idleCheck += 1
        let mine = idleCheck
        let wait = busy.withLock { $0.nextCheck(from: Self.hostNow(), after: idleAfter) }
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self, mine == self.idleCheck, let engine = self.engine, !self.idle, !self.stopping else { return }
            let after = self.idleAfter
            if self.busy.withLock({ $0.idle(at: Self.hostNow(), after: after) }) {
                engine.pause()
                self.idle = true
            } else {
                self.scheduleIdleCheck()
            }
        }
    }

    /// Start a paused engine again; one that will not (its output went
    /// away meanwhile) is made afresh.
    private func wake() {
        guard idle, let engine else { return }
        idle = false
        do {
            try engine.start()
            let now = Self.hostNow()
            busy.withLock { $0.started(at: now) }
            scheduleIdleCheck()
        } catch {
            warn("the sound engine did not start again: \(error.localizedDescription); starting afresh")
            halt()
            if let why = start() { warn(why) }
        }
    }

    private func halt() {
        idleCheck += 1
        stopCheck += 1
        stopping = false
        idle = false
        if let o = observer { NotificationCenter.default.removeObserver(o) }
        observer = nil
        engine?.stop()
        engine = nil
        detach()
    }

    /// The longest `stop` waits for the mix to be heard fading out.
    public static let stopWait = 0.3

    /// Stop (mute, sleep, quit); voices waiting are dropped. The voices
    /// sounding are not cut (#637: that clicked): the mix glides to exact
    /// silence over `SoundMixer.volumeRamp`, and the engine stops once
    /// that has been heard (the render runs ahead of the ear), at most
    /// `stopWait` later. `running` is false at once; a paused engine
    /// stops at once.
    public func stop() {
        wanted = false
        guard engine != nil, !idle, !stopping, let mixer = queue.sync(execute: { self.mixer }) else {
            if !stopping { halt() }
            return
        }
        mixer.mute(true)
        stopping = true
        stopCheck += 1
        // The render's time stamp is when the output takes a sample; the
        // device's own latency comes on top, and a little more.
        let margin = max(0, engine?.outputNode.presentationLatency ?? 0) + 0.02
        haltWhenSilent(mixer, check: stopCheck, margin: margin, until: Self.hostNow() + Self.stopWait)
    }

    /// Halt once the mix has been heard reaching silence (`margin` after
    /// the render's time for it), or at `until`. Holds the sound out until
    /// then, so a widget that lets it go at once still fades.
    private func haltWhenSilent(_ mixer: SoundMixer, check: Int, margin: Double, until: Double) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.01) { [self] in
            guard check == stopCheck else { return }
            let now = Self.hostNow()
            if let s = mixer.silentFrom, now >= s + margin { halt(); return }
            if now >= until { halt(); return }
            haltWhenSilent(mixer, check: check, margin: margin, until: until)
        }
    }

    /// Play each sound at its host time. Its voice is made (or found) on
    /// the queue; a voice not ready by its time starts as soon as it is.
    /// None while `stop` fades out.
    public func play(_ sounds: [(SoundEvent, Double)]) {
        guard !sounds.isEmpty, !stopping else { return }
        // Started before the voices are handed over, so none waits in a
        // paused mixer; busy until the last starts, until the queue knows
        // how long each lasts.
        if idle { wake() }
        if let last = sounds.map(\.1).max() { busy.withLock { $0.busy(until: last) } }
        queue.async { [self] in
            guard let mixer else { return }
            mixer.collect()
            let lead = fixedLead ?? mixer.lead
            leadUsed = lead
            var over = -Double.infinity
            for (s, at) in sounds {
                guard let (buffer, gain) = buffer(for: s, rate: mixer.rate) else { continue }
                mixer.schedule(buffer, at: at + lead, gain: gain, pan: s.pan)
                over = max(over, at + lead + Double(buffer.count) / mixer.rate)
            }
            let end = over
            busy.withLock { $0.busy(until: end) }
        }
    }

    /// Wait for the queue (tests: after `play`, before rendering).
    public func flush() { queue.sync {} }

    /// On the queue: the samples for a sound and the gain to play them at
    /// (a file's is the sound's `/Gain` times the config's `gain` for it; a
    /// voice has applied its own).
    private func buffer(for s: SoundEvent, rate: Double) -> (VoiceBuffer, Double)? {
        let file = files[s.name]
        let key = file != nil ? "file \(s.name) \(formatNumber(rate))" : "\(s.name) \(s.voiceOptionsJSON) \(formatNumber(rate))"
        useCount += 1
        if let c = cache[key] {
            cache[key]?.used = useCount
            return (c.buffer, file != nil ? s.gain * fileGain(s.name) : 1)
        }
        let samples: [Float]
        if let file {
            guard let f = readFile(s.name, file), !f.samples.isEmpty else {
                once("sound \(s.name): no samples in \(file.path); not played")
                return nil
            }
            samples = resample(f.samples, from: f.rate, to: rate)
        } else {
            switch voice(s.name, s.voiceOptionsJSON, rate) {
            case .success(let x) where !x.isEmpty: samples = x
            case .success:
                once("sound \(s.name): the voice gave no samples; not played")
                return nil
            case .failure(let e):
                once("sound \(s.name): \(e.message); not played")
                return nil
            }
        }
        let b = VoiceBuffer(samples)
        cache[key] = (b, useCount)
        cachedSamples += b.count
        // The least recently used go first; one still playing is kept alive by the mixer.
        while cache.count > Self.cacheEntries || cachedSamples > Self.cacheSamples,
              let (k, v) = cache.min(by: { $0.value.used < $1.value.used }), k != key
        {
            cache[k] = nil
            cachedSamples -= v.buffer.count
        }
        return (b, file != nil ? s.gain * fileGain(s.name) : 1)
    }

    /// The gain the config gives a name's file (`{"file", "gain"}`; 1 for a path alone).
    private func fileGain(_ name: String) -> Double {
        config.sounds[name]?.gain ?? 1
    }

    private func readFile(_ name: String, _ url: URL) -> (samples: [Float], rate: Double)? {
        if let f = fileSamples[name] { return f }
        do {
            // A sound effect: its first 10 s, the channels' mean.
            let (x, rate) = try AudioFile.read(url, maxSeconds: 10)
            fileSamples[name] = (x, rate)
            return (x, rate)
        } catch {
            once("sound \(name): cannot read \(url.path): \(error.localizedDescription); not played")
            return nil
        }
    }

    private func once(_ message: String) {
        if warned.insert(message).inserted { warn(message) }
    }

    /// What the mixer said of its timing since the last call (`--stats`).
    public func takeTiming() -> (mix: SoundMixer.MixTiming, lead: Double?)? {
        queue.sync { mixer.map { ($0, leadUsed) } }.map { ($0.0.takeTiming(), $0.1) }
    }

    /// The voices the cache holds (tests).
    public var cachedVoices: Int { queue.sync { cache.count } }
}
