// The `audio` feed's analysis (#176): sound in, the audio contract's
// signals out (docs/audio.md, #190). Levels and band levels every 10 ms on
// one dB scale, and onsets. No AppKit, no audio hardware: the app's
// AudioFeed captures or plays the sound and hands the samples here, and
// the tests feed the contract's fixture files through the same code.
//
// The rules are the reference producer's (crates/psanim/tests/audio_fixture):
// a Hann window centred on each row, zeros before the sound starts, each
// FFT bin's power shared between the bands by how much of its width falls
// in each, and onsets from the spectral flux of 10 ms frames (#315). No
// smoothing over time: the contract leaves that to the movie.
import Accelerate
import AVFoundation
import Foundation

/// The contract's constants (`psanim::audio` in the engine).
public enum AudioContract {
    public static let floorDB = -60.0
    public static let bandLowHz = 40.0
    public static let bandHighHz = 16_000.0
    public static let defaultBands = 16
    public static let maxBands = 64
    public static let rowsPerSecond = 100.0
    public static let minOnsetGap = 0.05
    /// The onset rule (docs/audio.md, "Onsets"; `psanim::audio`): the
    /// bands its flux is taken over, and its adaptive threshold.
    public static let onsetBands = 24
    public static let onsetFloor = 0.012
    public static let onsetRatio = 0.7
    public static let onsetMeanFrames = 50
    public static let onsetHoldFrames = 6
    /// The widest bin a producer may use: a 4096-sample window's at 48 kHz,
    /// narrower than the lowest of 16 bands (40 to 58 Hz).
    public static let widestBinHz = 48_000.0 / 4096.0
    /// The points in each waveform bank (`audio.wave.l`, `audio.wave.r`).
    public static let wavePoints = 128
    /// A waveform window whose loudest sample is below this reads 0.
    public static let waveFloor = 0.001

    /// The samples averaged into each waveform point: the rate over 6000,
    /// rounded (8 at 48 kHz, 7 at 44.1 kHz), so a bank spans about 21 ms.
    public static func waveStep(rate: Double) -> Int {
        max(1, Int((rate / 6000).rounded()))
    }

    /// A level from an amplitude (that of a sine with the same power; 1 is
    /// full scale): 0 at the floor and below, 1 at full scale, linear in dB.
    public static func scale(_ amplitude: Double) -> Double {
        if amplitude.isNaN || amplitude <= 0 { return 0 }
        return min(1, max(0, 1 + 20 * log10(amplitude) / -floorDB))
    }

    /// The `n + 1` edges of `n` bands, evenly spaced in log frequency.
    public static func bandEdges(_ n: Int) -> [Double] {
        let n = max(1, n)
        let ratio = bandHighHz / bandLowHz
        return (0...n).map { k in
            k == 0 ? bandLowHz : k == n ? bandHighHz : bandLowHz * pow(ratio, Double(k) / Double(n))
        }
    }

    /// The band of `n` that `hz` falls in, if any.
    public static func bandOf(_ hz: Double, _ n: Int) -> Int? {
        guard hz >= bandLowHz && hz < bandHighHz else { return nil }
        let k = Int(log(hz / bandLowHz) / log(bandHighHz / bandLowHz) * Double(n))
        return min(k, n - 1)
    }

    /// The onset rule's window at `rate`: the smallest power of two at
    /// least `rate / 24` samples, about 43 ms (2048 at 44.1 and 48 kHz).
    public static func onsetWindow(rate: Double) -> Int {
        let want = max(1, Int((rate / 24).rounded(.up)))
        var n = 1
        while n < want { n *= 2 }
        return n
    }

    /// Which DFT bins each band sums, and with what share of the bin's
    /// power: bin b covers (b - 1/2) to (b + 1/2) bin widths, shared by
    /// how much of that width falls in each band.
    public static func bandBins(edges: [Double], binHz: Double, size: Int) -> [[(Int, Double)]] {
        (0..<(edges.count - 1)).map { k in
            let lo = edges[k] / binHz, hi = edges[k + 1] / binHz
            let first = max(1, Int((lo - 0.5).rounded(.down)))
            let last = min(size / 2 - 1, Int((hi + 0.5).rounded(.up)))
            guard first <= last else { return [] }
            return (first...last).compactMap { b in
                let overlap = min(Double(b) + 0.5, hi) - max(Double(b) - 0.5, lo)
                return overlap > 0 ? (b, overlap) : nil
            }
        }
    }

    /// The window a producer at `rate` uses: the smallest power of two whose
    /// bins are no wider than `widestBinHz` (4096 at 44.1 and 48 kHz, 8192
    /// at 96 kHz, 2048 at 16 or 24 kHz).
    public static func windowSize(rate: Double) -> Int {
        var n = 256
        while rate / Double(n) > widestBinHz + 1e-9 { n *= 2 }
        return n
    }
}

/// One row of the contract's signals. `centre` is the sample index (from
/// the start of the stream) the row's window is centred on: its time.
public struct AudioRow: Equatable, Sendable {
    public var centre: Int
    public var level: Double
    public var bands: [Double]
}

/// What a stretch of sound gave: rows, and onsets as the sample index
/// their 10 ms frame starts at, or the frame before when the sound started
/// there (docs/audio.md, "Onsets"). An onset is given one frame after its
/// own (the rule compares it with the next frame's flux).
public struct AudioOutput: Equatable, Sendable {
    public var rows: [AudioRow] = []
    public var onsets: [Int] = []
    public init() {}
}

/// A streaming analyzer: push samples in chunks of any size, get the rows
/// whose windows are complete and the onsets found. The same samples give
/// the same output however they are chunked.
public struct AudioAnalyzer {
    public let rate: Double
    public let bandCount: Int
    public let size: Int
    private let weights: [Double]
    private let sumW2: Double
    /// Per band: (bin, share of its power).
    private let bins: [[(Int, Double)]]
    private let dft: DFTSetup

    /// Samples kept, starting at stream index `bufferStart` (negative at
    /// first: the zeros before the sound).
    private var buffer: [Double]
    private var bufferStart: Int
    /// The next row to give.
    private var nextRow = 0
    // Onsets: 10 ms frames from stream index 0, each the flux of a Hann
    // window of `onsetSize` samples ending at the frame's end.
    private let frame: Int
    private var frameFill = 0
    private var frameIndex = 0
    private let onsetSize: Int
    private let onsetWeights: [Double]
    private let onsetSumW2: Double
    private let onsetBins: [[(Int, Double)]]
    private let onsetDFT: DFTSetup
    private var onsetBefore: [Double]
    /// The flux of the newest frames, the last of them not yet decided.
    private var fluxes: [Double] = []
    private var lastOnset: Double?
    /// The onset bands' amplitudes of the newest frames, oldest first, the
    /// first of them frame `onsetAmpsFrom`: an onset is timed from them
    /// (#682). Silence before the first frame.
    private var onsetAmps: [[Double]] = []
    private var onsetAmpsFrom = 0
    private var lastStamp: Double?
    // The onset DFT's scratch, kept between frames.
    private var fre: [Double], fim: [Double], fore: [Double], foim: [Double]
    // The DFT's scratch, kept between rows.
    private var re: [Double], im: [Double], ore: [Double], oim: [Double]

    public init(rate: Double, bands: Int = AudioContract.defaultBands) {
        self.rate = rate
        bandCount = max(1, min(AudioContract.maxBands, bands))
        size = AudioContract.windowSize(rate: rate)
        let n = size
        weights = (0..<n).map { 0.5 - 0.5 * cos(2 * Double.pi * Double($0) / Double(n)) }
        sumW2 = weights.reduce(0) { $0 + $1 * $1 }
        bins = AudioContract.bandBins(edges: AudioContract.bandEdges(bandCount), binHz: rate / Double(n), size: n)
        dft = DFTSetup(size: n)
        let m = AudioContract.onsetWindow(rate: rate)
        onsetSize = m
        onsetWeights = (0..<m).map { 0.5 - 0.5 * cos(2 * Double.pi * Double($0) / Double(m)) }
        onsetSumW2 = onsetWeights.reduce(0) { $0 + $1 * $1 }
        onsetBins = AudioContract.bandBins(edges: AudioContract.bandEdges(AudioContract.onsetBands),
                                           binHz: rate / Double(m), size: m)
        onsetDFT = DFTSetup(size: m)
        onsetBefore = [Double](repeating: 0, count: AudioContract.onsetBands)
        fre = [Double](repeating: 0, count: m)
        fim = fre
        fore = fre
        foim = fre
        re = [Double](repeating: 0, count: n)
        im = re
        ore = re
        oim = re
        buffer = [Double](repeating: 0, count: n / 2)
        bufferStart = -(n / 2)
        frame = max(1, Int(rate / AudioContract.rowsPerSecond))
    }

    /// The stream index row `r` is centred on.
    public func centre(ofRow r: Int) -> Int {
        Int((Double(r) / AudioContract.rowsPerSecond * rate).rounded())
    }

    /// Samples pushed so far.
    public var samplesIn: Int { bufferStart + buffer.count }

    /// Add samples; returns the rows and onsets they complete.
    public mutating func push<S: Sequence>(_ samples: S) -> AudioOutput where S.Element == Float {
        var out = AudioOutput()
        for s in samples {
            let x = Double(s)
            buffer.append(x)
            frameFill += 1
            if frameFill == frame { endFrame(into: &out) }
        }
        rows(into: &out)
        return out
    }

    /// The sound ended: zeros after it, until the last row (the one at or
    /// before its end) is given, as the reference does for a file.
    public mutating func finish() -> AudioOutput {
        var out = AudioOutput()
        let end = samplesIn
        let lastRow = Int((Double(end) / rate * AudioContract.rowsPerSecond).rounded(.down))
        let need = centre(ofRow: lastRow) + size / 2 - end
        if need > 0 { buffer.append(contentsOf: repeatElement(0, count: need)) }
        rows(into: &out)
        if frameFill > 0 { endFrame(into: &out) }   // the last, shorter frame
        decide(next: 0, into: &out)                 // nothing after the last
        return out
    }

    /// The sample at stream index `i`: 0 before the sound or past what
    /// the buffer holds.
    private func sample(_ i: Int) -> Double {
        let j = i - bufferStart
        return j >= 0 && j < buffer.count ? buffer[j] : 0
    }

    /// A frame ended: its flux, the mean over the onset bands of each
    /// band's rise since the frame before; then the frame before it is
    /// decided, now that the flux after it is known.
    private mutating func endFrame(into out: inout AudioOutput) {
        let m = onsetSize
        let end = (frameIndex + 1) * frame
        for j in 0..<m {
            fre[j] = sample(end - m + j) * onsetWeights[j]
            fim[j] = 0
        }
        onsetDFT.forward(&fre, &fim, &fore, &foim)
        let norm = Double(m) * onsetSumW2
        var rise = 0.0
        var amps = [Double](repeating: 0, count: AudioContract.onsetBands)
        for (k, bs) in onsetBins.enumerated() {
            var p = 0.0
            for (b, w) in bs { p += w * (fore[b] * fore[b] + foim[b] * foim[b]) }
            amps[k] = 2 * (p / norm).squareRoot()
            let v = AudioContract.scale(amps[k])
            rise += max(0, v - onsetBefore[k])
            onsetBefore[k] = v
        }
        onsetAmps.append(amps)
        if onsetAmps.count > 4 {
            onsetAmps.removeFirst()
            onsetAmpsFrom += 1
        }
        let flux = rise / Double(AudioContract.onsetBands)
        decide(next: flux, into: &out)
        fluxes.append(flux)
        let keep = AudioContract.onsetMeanFrames + 1
        if fluxes.count > 2 * keep { fluxes.removeFirst(fluxes.count - keep) }
        frameIndex += 1
        frameFill = 0
    }

    /// Decide the newest frame not yet decided (the last of `fluxes`, frame
    /// `frameIndex - 1`) given the flux of the frame after it: an onset
    /// when its flux clears the floor plus the ratio times the mean of the
    /// frames before it, is at least each of the held frames before it and
    /// more than `next`, and comes the gap after the last onset.
    private mutating func decide(next: Double, into out: inout AudioOutput) {
        guard let f = fluxes.last, frameIndex >= 1 else { return }
        let c = fluxes.count - 1
        let before = fluxes[max(0, c - AudioContract.onsetMeanFrames)..<c]
        let mean = before.reduce(0, +) / Double(AudioContract.onsetMeanFrames)
        let held = fluxes[max(0, c - AudioContract.onsetHoldFrames)..<c].allSatisfy { f >= $0 }
        let i = frameIndex - 1
        let start = i * frame
        let t = Double(start) / rate
        if f >= AudioContract.onsetFloor + AudioContract.onsetRatio * mean, held, f > next,
           lastOnset.map({ t - $0 >= AudioContract.minOnsetGap - 1e-9 }) ?? true
        {
            let stamp = onsetTime(frame: i, start: start)
            out.onsets.append(stamp)
            lastOnset = t
            lastStamp = Double(stamp) / rate
        }
    }

    /// The onset bands of frame `j` (silence before the first).
    private func amps(_ j: Int) -> [Double] {
        j < onsetAmpsFrom
            ? [Double](repeating: 0, count: AudioContract.onsetBands)
            : onsetAmps[j - onsetAmpsFrom]
    }

    /// How much frame `now` of onset bands rose since `before`: the mean
    /// over the bands of each one's rise (a fall counts 0), every
    /// amplitude divided by `by` before it is scaled.
    private static func rise(_ now: [Double], _ before: [Double], by: Double) -> Double {
        var r = 0.0
        for k in 0..<AudioContract.onsetBands {
            r += max(0, AudioContract.scale(now[k] / by) - AudioContract.scale(before[k] / by))
        }
        return r / Double(AudioContract.onsetBands)
    }

    /// When the sound of the onset at frame `i` (starting at sample
    /// `start`) started (docs/audio.md, "Onsets"; #682): the frame before
    /// when it rose more than frame `i`, both read from frame `i`'s loudest
    /// band, and it stays the gap after the onset before; else frame `i`.
    private func onsetTime(frame i: Int, start: Int) -> Int {
        let e = start - frame
        if i < 1 { return start }
        if let s = lastStamp, Double(e) / rate - s < AudioContract.minOnsetGap - 1e-9 { return start }
        let now = amps(i), before = amps(i - 1)
        let loudest = now.max() ?? 0
        guard loudest > 0 else { return start }
        return Self.rise(before, amps(i - 2), by: loudest) > Self.rise(now, before, by: loudest) ? e : start
    }

    private mutating func rows(into out: inout AudioOutput) {
        let half = size / 2
        while true {
            let c = centre(ofRow: nextRow)
            let first = c - half
            guard first + size <= samplesIn else { break }
            let off = first - bufferStart
            var sum2 = 0.0
            for i in 0..<size {
                let x = buffer[off + i]
                sum2 += x * x
                re[i] = x * weights[i]
                im[i] = 0
            }
            let level = AudioContract.scale((2 * sum2 / Double(size)).squareRoot())
            dft.forward(&re, &im, &ore, &oim)
            let norm = Double(size) * sumW2
            let bands = bins.map { bs -> Double in
                var p = 0.0
                for (b, w) in bs { p += w * (ore[b] * ore[b] + oim[b] * oim[b]) }
                return AudioContract.scale(2 * (p / norm).squareRoot())
            }
            out.rows.append(AudioRow(centre: c, level: level, bands: bands))
            nextRow += 1
        }
        // Drop what no later window reaches, in batches.
        let keepFrom = centre(ofRow: nextRow) - half
        let drop = keepFrom - bufferStart
        if drop > 4 * size {
            buffer.removeFirst(drop)
            bufferStart += drop
        }
    }
}

/// A forward DFT of one size (vDSP, double precision, unscaled).
final class DFTSetup: @unchecked Sendable {
    private let setup: vDSP_DFT_SetupD

    init(size: Int) {
        guard let s = vDSP_DFT_zop_CreateSetupD(nil, vDSP_Length(size), .FORWARD) else {
            fatalError("vDSP has no DFT of size \(size)")
        }
        setup = s
    }

    deinit { vDSP_DFT_DestroySetupD(setup) }

    func forward(_ re: inout [Double], _ im: inout [Double], _ ore: inout [Double], _ oim: inout [Double]) {
        vDSP_DFT_ExecuteD(setup, re, im, &ore, &oim)
    }
}

// MARK: waveforms

/// The two waveform banks: `values[k]` is `prefix.wave.l.k` (left) or
/// `prefix.wave.r.k` (right), -1 to 1.
public struct AudioWaveBanks: Equatable, Sendable {
    public var left: [Double]
    public var right: [Double]
}

/// The waveform banks of the newest sound (docs/audio.md, "Waveforms"),
/// the reference producer's rule (`wave_bank` in the Rust fixture).
public enum AudioWave {
    /// The history the banks are made from: two windows, in frames.
    public static func historyFrames(rate: Double) -> Int {
        2 * AudioContract.wavePoints * AudioContract.waveStep(rate: rate)
    }

    /// The banks of a history, oldest sample first: the last
    /// `historyFrames` frames of `left` and `right` (zeros before them if
    /// they are shorter). The window starts at the latest rising zero
    /// crossing of `l + r` that leaves a whole window after it, else it is
    /// the newest; each point is the mean of `waveStep` samples (vDSP); a
    /// window quieter than the floor on both channels reads 0.
    public static func banks(left: ArraySlice<Float>, right: ArraySlice<Float>, rate: Double) -> AudioWaveBanks {
        let step = AudioContract.waveStep(rate: rate)
        let n = AudioContract.wavePoints * step
        let l = padded(left, 2 * n), r = padded(right, 2 * n)
        var start = n
        var i = n
        while i >= 1 {
            if l[i - 1] + r[i - 1] < 0 && l[i] + r[i] >= 0 { start = i; break }
            i -= 1
        }
        var peakL: Float = 0, peakR: Float = 0
        l.withUnsafeBufferPointer { vDSP_maxmgv($0.baseAddress! + start, 1, &peakL, vDSP_Length(n)) }
        r.withUnsafeBufferPointer { vDSP_maxmgv($0.baseAddress! + start, 1, &peakR, vDSP_Length(n)) }
        let points = AudioContract.wavePoints
        guard Double(max(peakL, peakR)) >= AudioContract.waveFloor else {
            let zero = [Double](repeating: 0, count: points)
            return AudioWaveBanks(left: zero, right: zero)
        }
        let filter = [Float](repeating: 1 / Float(step), count: step)
        func bank(_ x: [Float]) -> [Double] {
            var out = [Float](repeating: 0, count: points)
            x.withUnsafeBufferPointer {
                vDSP_desamp($0.baseAddress! + start, vDSP_Stride(step), filter, &out,
                            vDSP_Length(points), vDSP_Length(step))
            }
            return out.map(Double.init)
        }
        return AudioWaveBanks(left: bank(l), right: bank(r))
    }

    private static func padded(_ x: ArraySlice<Float>, _ n: Int) -> [Float] {
        if x.count >= n { return Array(x.suffix(n)) }
        return [Float](repeating: 0, count: n - x.count) + x
    }
}

/// The newest frames of a stereo stream, for the waveform banks: a ring
/// allocated once, so the audio thread appends without allocating.
public struct WaveTail: Sendable {
    public let frames: Int
    private var left: [Float]
    private var right: [Float]
    /// Where the next frame goes.
    private var head = 0
    /// Frames appended since the ring was made.
    public private(set) var written = 0

    public init(frames: Int) {
        self.frames = max(1, frames)
        // Two buffers, not one shared: a shared one would be copied on the
        // audio thread at the first write.
        left = [Float](repeating: 0, count: self.frames)
        right = [Float](repeating: 0, count: self.frames)
    }

    /// Append `count` frames: sample `i` of the left is `l[i * lStride]`,
    /// of the right `r[i * rStride]`.
    public mutating func append(l: UnsafePointer<Float>, lStride: Int, r: UnsafePointer<Float>, rStride: Int,
                                count: Int)
    {
        for i in 0..<count {
            left[head] = l[i * lStride]
            right[head] = r[i * rStride]
            head += 1
            if head == frames { head = 0 }
        }
        written += count
    }

    /// The ring's frames, oldest first (zeros before the first written).
    public func history() -> (left: [Float], right: [Float]) {
        (Array(left[head...] + left[..<head]), Array(right[head...] + right[..<head]))
    }
}

// MARK: time

/// Sample indices to times on the widget's clock. Anchored once per run of
/// the feed (its first buffer's host time) and then counted in samples, so
/// times move by exactly the sound's duration; re-anchored only when the
/// host clock and the count part by more than `slack` (a dropout, a device
/// that runs fast). Row times never go back, because a reading earlier
/// than a track's newest starts the track again.
public struct AudioClock: Equatable, Sendable {
    public let rate: Double
    public let slack: Double
    private var anchorTime: Double?
    private var anchorIndex = 0
    /// The newest row time given.
    public private(set) var lastRowTime: Double?

    public init(rate: Double, slack: Double = 0.05) {
        self.rate = rate
        self.slack = slack
    }

    /// A buffer starting at stream index `index` was captured (or will be
    /// played) at `time`.
    public mutating func buffer(at index: Int, time: Double) {
        if let a = anchorTime {
            let predicted = a + Double(index - anchorIndex) / rate
            if abs(predicted - time) <= slack { return }
        }
        anchorTime = time
        anchorIndex = index
    }

    /// The time of a stream index, as anchored.
    public func time(of index: Int) -> Double {
        (anchorTime ?? 0) + Double(index - anchorIndex) / rate
    }

    /// A row's time: its centre's, but never before the last row given.
    public mutating func rowTime(of index: Int) -> Double {
        var t = time(of: index)
        if let last = lastRowTime, t <= last { t = last + 1e-6 }
        lastRowTime = t
        return t
    }

    /// A clock for a new stream (the feed restarted) whose rows must still
    /// come after `t`, the last row time of the stream before.
    public mutating func continueAfter(_ t: Double) {
        lastRowTime = max(lastRowTime ?? t, t)
    }
}

// MARK: the log of readings

/// A row on the widget's clock.
public struct AudioReading: Equatable, Sendable {
    public var seq: Int
    public var t: Double
    public var level: Double
    public var bands: [Double]
}

/// A widget's audio readings: rows and onsets, the newest `keep` rows and
/// the onsets since the oldest of them, so a movie loaded later (the panel,
/// a reload) is given the recent past too.
public struct AudioLog: Sendable {
    public let keep: Int
    public private(set) var rows: [AudioReading] = []
    public private(set) var onsets: [(seq: Int, t: Double)] = []
    public private(set) var lastSeq = 0
    /// The bank's size, once a row has come.
    public private(set) var bandCount: Int?

    public init(keep: Int = 300) { self.keep = max(1, keep) }

    /// Rows appended since the log began.
    public private(set) var rowsTotal = 0

    public mutating func append(t: Double, level: Double, bands: [Double]) {
        lastSeq += 1
        rowsTotal += 1
        rows.append(AudioReading(seq: lastSeq, t: t, level: level, bands: bands))
        bandCount = bands.count
        if rows.count >= 2 * keep {
            rows.removeFirst(rows.count - keep)
            if let oldest = rows.first?.t { onsets.removeAll { $0.t < oldest } }
        }
    }

    public mutating func onset(t: Double) {
        lastSeq += 1
        onsets.append((lastSeq, t))
    }

    public var isEmpty: Bool { rows.isEmpty && onsets.isEmpty }
}

/// Which audio readings one movie handle has been given; a new handle is
/// given everything the log keeps. The engine bounds what it keeps itself
/// (`Signals::bank_cap`, `MAX_EVENTS`), so no reseeding is needed.
public struct AudioCursor: Equatable, Sendable {
    public private(set) var through = 0
    public init() {}

    public mutating func take(from log: AudioLog) -> (rows: [AudioReading], onsets: [Double]) {
        let after = through
        through = log.lastSeq
        return (log.rows.filter { $0.seq > after }, log.onsets.filter { $0.seq > after }.map(\.t))
    }
}

// MARK: files

public enum AudioFile {
    /// The most of a file that is read: kept in memory as mono floats
    /// (6 minutes at 48 kHz is 69 MB), so a feed can play it from the
    /// audio thread without touching the disk.
    public static let maxSeconds = 360.0

    /// A sound file as mono samples (its two channels averaged) and its
    /// rate: `readChannels`, mixed.
    public static func read(_ url: URL, maxSeconds: Double = AudioFile.maxSeconds) throws -> (samples: [Float], rate: Double) {
        let f = try readChannels(url, maxSeconds: maxSeconds)
        return (mono(f.left, f.right), f.rate)
    }

    /// The mono mix the analyzer hears: the mean of the two channels.
    public static func mono(_ left: [Float], _ right: [Float]) -> [Float] {
        var out = [Float](repeating: 0, count: min(left.count, right.count))
        var half: Float = 0.5
        vDSP_vasm(left, 1, right, 1, &half, &out, 1, vDSP_Length(out.count))
        return out
    }

    /// A sound file as left and right samples and its rate, read with
    /// AVAudioFile (WAV, AIFF, CAF, MP3, AAC/M4A, FLAC...) a second at a
    /// time, up to `maxSeconds`. A mono file's right is its left (the same
    /// storage); a file of more channels gives its first two.
    public static func readChannels(_ url: URL, maxSeconds: Double = AudioFile.maxSeconds) throws
        -> (left: [Float], right: [Float], rate: Double)
    {
        let file = try AVAudioFile(forReading: url)
        let format = file.processingFormat
        let rate = format.sampleRate
        let channels = Int(format.channelCount)
        let total = Int(min(Double(file.length), maxSeconds * rate))
        guard total > 0 else { return ([], [], rate) }
        let chunk = AVAudioFrameCount(max(1, Int(rate)))
        guard let buf = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: chunk) else {
            throw FeedError("cannot make a buffer for \(url.lastPathComponent)")
        }
        let stereo = channels > 1
        var left = [Float](), right = [Float]()
        left.reserveCapacity(total)
        if stereo { right.reserveCapacity(total) }
        while left.count < total {
            try file.read(into: buf, frameCount: AVAudioFrameCount(min(Int(chunk), total - left.count)))
            let n = Int(buf.frameLength)
            if n == 0 { break }
            guard let data = buf.floatChannelData else {
                throw FeedError("\(url.lastPathComponent): not float samples")
            }
            left.append(contentsOf: UnsafeBufferPointer(start: data[0], count: n))
            if stereo { right.append(contentsOf: UnsafeBufferPointer(start: data[1], count: n)) }
        }
        return (left, stereo ? right : left, rate)
    }

    /// The whole of `samples` through a fresh analyzer, as a file: rows to
    /// the end and onsets, times in seconds from the start.
    public static func analyze(_ samples: [Float], rate: Double, bands: Int = AudioContract.defaultBands,
                               chunk: Int = 4800) -> (rows: [(t: Double, level: Double, bands: [Double])], onsets: [Double])
    {
        var a = AudioAnalyzer(rate: rate, bands: bands)
        var out = AudioOutput()
        var i = 0
        while i < samples.count {
            let j = min(samples.count, i + chunk)
            let o = a.push(samples[i..<j])
            out.rows += o.rows
            out.onsets += o.onsets
            i = j
        }
        let o = a.finish()
        out.rows += o.rows
        out.onsets += o.onsets
        return (out.rows.map { (Double($0.centre) / rate, $0.level, $0.bands) }, out.onsets.map { Double($0) / rate })
    }
}
