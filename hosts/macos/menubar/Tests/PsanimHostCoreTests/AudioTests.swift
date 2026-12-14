// The audio feed's analysis held to the audio contract's fixture
// (docs/audio.md, "The fixture"): the sweep and click files the Rust
// fixture writes, decoded with AVAudioFile as the app decodes a file, fed
// to the streaming analyzer in uneven chunks, and checked against the
// contract's tolerances and the reference producer's CSVs; and the
// waveform banks (#289) held to the reference's of a stereo file.
//
// The files come from `PSANIM_AUDIO_FIXTURE=<dir> cargo test --release -p
// psanim --test audio a_sixteen`; `hosts/macos/build.sh test` writes them
// to target/audio-fixture first. Without them these tests fail.
import Foundation
import Testing
@testable import PsanimHostCore

private let root = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

private var fixtureDir: URL {
    if let d = ProcessInfo.processInfo.environment["PSANIM_AUDIO_FIXTURE"] { return URL(fileURLWithPath: d) }
    return root.appendingPathComponent("target/audio-fixture")
}

private func fixture(_ name: String) throws -> URL {
    let url = fixtureDir.appendingPathComponent(name)
    guard FileManager.default.fileExists(atPath: url.path) else {
        throw FeedError("no \(url.path): run hosts/macos/build.sh test, or PSANIM_AUDIO_FIXTURE=\(fixtureDir.path) cargo test --release -p psanim --test audio a_sixteen")
    }
    return url
}

// The fixture's numbers (crates/psanim/tests/audio_fixture/mod.rs).
private let amplitude = 0.5
private let sweepSeconds = 16.0
private let levelTolerance = 0.03
private let bandTolerance = 0.05
private let bandSeparation = 0.2
private let dwellTolerance = 0.25
private let onsetTolerance = 0.02
private let clickTimes = (0..<16).map { 0.25 + Double($0) * 0.5 }
private let noteTimes = (0..<32).map { 0.255 + Double($0) * 0.3 }

private func sweepHz(_ t: Double) -> Double {
    AudioContract.bandLowHz * pow(AudioContract.bandHighHz / AudioContract.bandLowHz, t / sweepSeconds)
}

private func loudest(_ b: [Double]) -> Int { b.indices.max { b[$0] < b[$1] }! }

private func tone(rate: Double, hz: Double, amp: Double, seconds: Double) -> [Float] {
    (0..<Int(seconds * rate)).map { Float(amp * sin(2 * Double.pi * hz * Double($0) / rate)) }
}

/// Pushed in uneven chunks, as an audio device delivers them, then finished.
private func stream(_ samples: [Float], rate: Double) -> AudioOutput {
    var a = AudioAnalyzer(rate: rate)
    var out = AudioOutput()
    let sizes = [1, 7, 512, 480, 4096, 333, 1024, 4800, 100]
    var i = 0, k = 0
    while i < samples.count {
        let j = min(samples.count, i + sizes[k % sizes.count])
        let o = a.push(samples[i..<j])
        out.rows += o.rows
        out.onsets += o.onsets
        i = j
        k += 1
    }
    let o = a.finish()
    out.rows += o.rows
    out.onsets += o.onsets
    return out
}

// MARK: the contract's numbers

@Test func theScaleAndTheBandsAreTheContracts() {
    #expect(AudioContract.scale(1) == 1)
    #expect(AudioContract.scale(2) == 1)
    #expect(abs(AudioContract.scale(0.5) - 0.8995) < 0.001)
    #expect(AudioContract.scale(0.001) < 1e-12)
    #expect(AudioContract.scale(0) == 0)
    #expect(AudioContract.scale(.nan) == 0)
    let e = AudioContract.bandEdges(16)
    // docs/audio.md's table of the default edges.
    let from = [40, 58, 85, 123, 179, 260, 378, 550, 800, 1163, 1692, 2460, 3578, 5203, 7566, 11002]
    for k in 0..<16 { #expect(Int(e[k].rounded(.down)) == from[k] || Int(e[k].rounded()) == from[k], "band \(k): \(e[k])") }
    #expect(e[16] == 16_000)
    #expect(AudioContract.bandOf(39.9, 16) == nil)
    #expect(AudioContract.bandOf(15_999, 16) == 15)
}

@Test func theWindowsBinsAreNarrowerThanTheLowestBand() {
    #expect(AudioContract.windowSize(rate: 48_000) == 4096)
    #expect(AudioContract.windowSize(rate: 44_100) == 4096)
    #expect(AudioContract.windowSize(rate: 96_000) == 8192)
    #expect(AudioContract.windowSize(rate: 24_000) == 2048)
    #expect(AudioContract.windowSize(rate: 16_000) == 2048)
    let e = AudioContract.bandEdges(16)
    for rate in [16_000.0, 22_050, 24_000, 44_100, 48_000, 88_200, 96_000, 192_000] {
        #expect(rate / Double(AudioContract.windowSize(rate: rate)) < e[1] - e[0], "\(rate)")
    }
}

// MARK: sounds made here

@Test func silenceReadsZeroAndGivesNoOnset() {
    for rate in [44_100.0, 48_000] {
        let out = stream([Float](repeating: 0, count: Int(rate)), rate: rate)
        #expect(out.rows.count == 101)
        #expect(out.rows.allSatisfy { $0.level == 0 && $0.bands.allSatisfy { $0 == 0 } })
        #expect(out.onsets.isEmpty)
    }
}

/// A quiet room: noise 70 dB below a full-scale sine reads 0 everywhere, so
/// a movie's bars rest instead of jittering.
@Test func noiseBelowTheFloorReadsZero() {
    var g = SystemRandomNumberGenerator()
    let rms = pow(10, -70.0 / 20) / 2.0.squareRoot()
    // Uniform noise of that RMS: amplitude √3 · rms.
    let samples = (0..<48_000).map { _ in Float(Double.random(in: -1...1, using: &g) * 3.0.squareRoot() * rms) }
    let out = stream(samples, rate: 48_000)
    #expect(out.rows.allSatisfy { $0.level == 0 && $0.bands.allSatisfy { $0 == 0 } })
    #expect(out.onsets.isEmpty)
}

@Test func aSteadySineReadsItsLevelInItsBand() {
    let edges = AudioContract.bandEdges(16)
    // The common rates, and a Bluetooth headset's (16, 24 kHz) and an
    // interface's (96 kHz); bands above a rate's Nyquist frequency read 0.
    for rate in [16_000.0, 24_000, 44_100, 48_000, 96_000] {
        for k in 0..<16 where edges[k + 1] < rate / 2 * 0.95 {
            let hz = (edges[k] * edges[k + 1]).squareRoot()
            for amp in [1.0, amplitude, 0.01] {
                var a = AudioAnalyzer(rate: rate)
                let rows = a.push(tone(rate: rate, hz: hz, amp: amp, seconds: 0.5)).rows
                let r = rows[25]   // a window wholly inside the tone
                let want = AudioContract.scale(amp)
                #expect(abs(r.level - want) <= levelTolerance, "\(rate) \(hz): level \(r.level)")
                #expect(abs(r.bands[k] - want) <= bandTolerance, "\(rate): band \(k) \(r.bands[k]) for \(want)")
                #expect(loudest(r.bands) == k, "\(rate): \(r.bands)")
                for (j, b) in r.bands.enumerated() where abs(j - k) >= 2 {
                    #expect(r.bands[k] - b >= min(bandSeparation, r.bands[k]), "\(rate): band \(j) \(b) beside \(k)")
                }
            }
        }
    }
}

/// A 16-bit stereo WAV of `left` and `right`.
private func stereoWAV(_ left: [Float], _ right: [Float], rate: Int) -> Data {
    var d = Data()
    func u32(_ v: Int) { withUnsafeBytes(of: UInt32(v).littleEndian) { d.append(contentsOf: $0) } }
    func u16(_ v: Int) { withUnsafeBytes(of: UInt16(v).littleEndian) { d.append(contentsOf: $0) } }
    let bytes = left.count * 4
    d.append(contentsOf: Array("RIFF".utf8)); u32(36 + bytes)
    d.append(contentsOf: Array("WAVEfmt ".utf8)); u32(16); u16(1); u16(2); u32(rate); u32(rate * 4); u16(4); u16(16)
    d.append(contentsOf: Array("data".utf8)); u32(bytes)
    for (l, r) in zip(left, right) {
        for x in [l, r] {
            withUnsafeBytes(of: Int16((max(-1, min(1, x)) * 32767).rounded()).littleEndian) { d.append(contentsOf: $0) }
        }
    }
    return d
}

/// A stereo file is mixed to mono: a sine on one channel, silence on the
/// other, reads as the sine at half its amplitude.
@Test func aStereoFileIsMixedToMono() throws {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("psanim-audio-stereo-\(getpid()).wav")
    defer { try? FileManager.default.removeItem(at: url) }
    let left = tone(rate: 44_100, hz: 1000, amp: 0.8, seconds: 0.5)
    try stereoWAV(left, [Float](repeating: 0, count: left.count), rate: 44_100).write(to: url)
    let (samples, rate) = try AudioFile.read(url)
    #expect(rate == 44_100 && samples.count == left.count)
    var a = AudioAnalyzer(rate: rate)
    let r = a.push(samples).rows[25]
    #expect(abs(r.level - AudioContract.scale(0.4)) <= levelTolerance, "\(r.level)")
    #expect(loudest(r.bands) == AudioContract.bandOf(1000, 16))
}

@Test func howTheSamplesAreChunkedChangesNothing() {
    let s = tone(rate: 48_000, hz: 440, amp: 0.3, seconds: 0.7) + [Float](repeating: 0, count: 9000)
        + tone(rate: 48_000, hz: 2000, amp: 0.8, seconds: 0.3)
    var whole = AudioAnalyzer(rate: 48_000)
    var one = whole.push(s)
    let rest = whole.finish()
    one.rows += rest.rows
    one.onsets += rest.onsets
    #expect(stream(s, rate: 48_000) == one)
    // Each tone's start, and the click where the first is cut off.
    #expect(one.onsets.map { Double($0) / 48_000 } == [0, 0.7, 0.89])
}

// MARK: the fixture files

@Test func theSweepMovesThroughTheBandsAtAnEvenPace() throws {
    let (samples, rate) = try AudioFile.read(try fixture("sweep.wav"))
    #expect(rate == 48_000)
    let out = stream(samples, rate: rate)
    var last = 0
    var dwell = [Int](repeating: 0, count: 16)
    for r in out.rows {
        let t = Double(r.centre) / rate
        if t < 0.1 || t > sweepSeconds - 0.1 { continue }
        let k = loudest(r.bands)
        let want = AudioContract.bandOf(sweepHz(t), 16)!
        #expect(abs(k - want) <= 1, "at \(t) s band \(k), the sweep is in \(want)")
        #expect(k >= last, "the bump went back at \(t) s")
        last = k
        dwell[k] += 1
        #expect(abs(r.level - AudioContract.scale(amplitude)) <= levelTolerance)
    }
    let even = sweepSeconds / 16 * AudioContract.rowsPerSecond
    for (k, d) in dwell.enumerated() {
        let want = k == 0 || k == 15 ? even - 10 : even
        #expect(abs(Double(d) - want) <= want * dwellTolerance, "band \(k): \(d) rows, not about \(want): \(dwell)")
    }
    #expect(out.onsets.count <= 1 && out.onsets.allSatisfy { Double($0) / rate <= onsetTolerance })
}

@Test func eachClickIsOneOnset() throws {
    let (samples, rate) = try AudioFile.read(try fixture("clicks.wav"))
    let out = stream(samples, rate: rate)
    let got = out.onsets.map { Double($0) / rate }
    #expect(got.count == clickTimes.count, "\(got)")
    for (g, w) in zip(got, clickTimes) { #expect(abs(g - w) <= onsetTolerance, "onset at \(g) for the click at \(w)") }
    let between = out.rows.first { abs(Double($0.centre) / rate - 0.5) < 1e-9 }
    #expect(between?.level == 0)
}

/// Sustained notes (#315): each note over the ringing of the ones before
/// is one onset, though the level hardly moves.
@Test func eachSustainedNoteIsOneOnset() throws {
    let (samples, rate) = try AudioFile.read(try fixture("notes.wav"))
    let got = stream(samples, rate: rate).onsets.map { Double($0) / rate }
    #expect(got.count == noteTimes.count, "\(got)")
    for (g, w) in zip(got, noteTimes) { #expect(abs(g - w) <= onsetTolerance, "onset at \(g) for the note at \(w)") }
}

/// An onset is timed from the start of its sound, loud or quiet (#682):
/// kicks (a falling sine, as the fixture's) on 10 ms frames, 0 to 30 dB
/// down. On the one scale a quiet kick's first frame was cut off at the
/// floor, and its onset came a frame late.
@Test func anOnsetIsTimedFromItsSoundLoudOrQuiet() {
    let rate = 48_000.0
    for db in [0.0, -10, -20, -30] {
        var s = [Float](repeating: 0, count: Int(rate) * 3)
        for t0 in [0.5, 1.0, 1.5, 2.0] {
            let from = Int((t0 * rate).rounded())
            for j in 0..<Int(rate * 0.4) {
                let t = Double(j) / rate
                let phase = 50 * t + 90 * (1 - exp(-60 * t)) / 60
                s[from + j] += Float(0.6 * pow(10, db / 20) * exp(-t * 36) * sin(2 * Double.pi * phase))
            }
        }
        let got = stream(s, rate: rate).onsets.map { Double($0) / rate }
        #expect(got == [0.5, 1, 1.5, 2], "\(db) dB: \(got)")
    }
}

/// The reference producer's CSV (Hann 4096, the same rules): every row and
/// onset agrees. The WAV is 16-bit, the reference read the samples before
/// they were rounded, so values may differ in the last digits.
@Test func theAnalysisAgreesWithTheReferenceProducer() throws {
    for name in ["sweep", "clicks", "notes"] {
        let (samples, rate) = try AudioFile.read(try fixture("\(name).wav"))
        let out = stream(samples, rate: rate)
        let csv = try String(contentsOf: try fixture("\(name).csv"), encoding: .utf8)
        var lines = csv.split(separator: "\n").map { $0.split(separator: ",", omittingEmptySubsequences: false).map(String.init) }
        let header = lines.removeFirst()
        #expect(header.count == 20 && header[1] == "audio.level" && header[3] == "audio.band.0" && header[19] == "audio.onset!")
        #expect(lines.count == out.rows.count, "\(name): \(lines.count) reference rows, \(out.rows.count) here")
        var worst = 0.0
        var refOnsets: [Double] = []
        for (row, mine) in zip(lines, out.rows) {
            let t = Double(row[0])!
            #expect(abs(t - Double(mine.centre) / rate) < 1e-9)
            worst = max(worst, abs(Double(row[1])! - mine.level))
            for k in 0..<16 { worst = max(worst, abs(Double(row[3 + k])! - mine.bands[k])) }
            if row[19] == "x" { refOnsets.append(t) }
        }
        print("audio fixture \(name): \(out.rows.count) rows, \(out.onsets.count) onsets, largest difference from the reference \(worst)")
        #expect(worst <= 0.002, "\(name): the largest difference is \(worst)")
        // The CSV puts an onset on the row at or after it.
        let mine = out.onsets.map { (Double($0) / rate * 100 - 1e-9).rounded(.up) / 100 }
        #expect(mine == refOnsets, "\(name): \(mine) against \(refOnsets)")
    }
}

// MARK: waveforms (#289)

/// The reference producer's waveform banks of the fixture's stereo music
/// (`wave.csv`, made from the samples as `wave.wav` holds them): every row
/// agrees, so the trigger lands on the same sample.
@Test func theWaveformBanksAgreeWithTheReferenceProducer() throws {
    let (left, right, rate) = try AudioFile.readChannels(try fixture("wave.wav"))
    #expect(rate == 48_000 && left.count == right.count && left != right)
    let csv = try String(contentsOf: try fixture("wave.csv"), encoding: .utf8)
    var lines = csv.split(separator: "\n").map { $0.split(separator: ",").map(String.init) }
    let header = lines.removeFirst()
    let points = AudioContract.wavePoints
    #expect(header.count == 1 + 2 * points && header[1] == "l0" && header[1 + points] == "r0")
    #expect(lines.count == 45)
    let n = AudioWave.historyFrames(rate: rate)
    var worst = 0.0
    var loud = 0.0
    for row in lines {
        let end = Int(row[0])!
        let w = AudioWave.banks(left: left[max(0, end - n)..<end], right: right[max(0, end - n)..<end], rate: rate)
        for k in 0..<points {
            worst = max(worst, abs(Double(row[1 + k])! - w.left[k]), abs(Double(row[1 + points + k])! - w.right[k]))
            loud = max(loud, abs(w.left[k]))
        }
    }
    print("waveform fixture: \(lines.count) banks, largest difference from the reference \(worst)")
    #expect(worst <= 0.0001, "the largest difference is \(worst)")
    #expect(loud > 0.1)
}

/// A steady sine at both common rates: the bank is the sine from a rising
/// zero crossing, and stands still from one moment to the next.
@Test func aSteadySineStandsStillInTheWaveformBanks() {
    for rate in [44_100.0, 48_000] {
        let step = AudioContract.waveStep(rate: rate)
        #expect(step == (rate == 48_000 ? 8 : 7))
        let s = tone(rate: rate, hz: 220, amp: amplitude, seconds: 1)
        let n = AudioWave.historyFrames(rate: rate)
        let at = { (end: Int) in AudioWave.banks(left: s[(end - n)..<end], right: s[(end - n)..<end], rate: rate) }
        let first = at(Int(rate) / 2)
        #expect(first.left == first.right)
        for k in 0..<AudioContract.wavePoints {
            let want = (0..<step).map { j in amplitude * sin(2 * Double.pi * 220 * Double(k * step + j) / rate) }
                .reduce(0, +) / Double(step)
            #expect(abs(first.left[k] - want) < 0.03, "\(rate): point \(k) \(first.left[k]) against \(want)")
        }
        for end in [Int(rate * 0.6), Int(rate * 0.7) + 13, Int(rate) - 1] {
            let other = at(end)
            #expect(zip(first.left, other.left).allSatisfy { abs($0 - $1) < 0.03 }, "\(rate) at \(end)")
        }
    }
}

/// Silence, digital or below the floor, and a short history read 0.
@Test func silenceReadsZeroInTheWaveformBanks() {
    let zero = [Double](repeating: 0, count: AudioContract.wavePoints)
    for amp in [0.0, 0.0009] {
        let s = tone(rate: 48_000, hz: 1000, amp: amp, seconds: 0.2)
        #expect(AudioWave.banks(left: s[...], right: s[...], rate: 48_000) == AudioWaveBanks(left: zero, right: zero))
    }
    #expect(AudioWave.banks(left: [], right: [], rate: 48_000) == AudioWaveBanks(left: zero, right: zero))
}

/// The ring keeps the newest frames, oldest first, across its wrap; zeros
/// before anything was written.
@Test func theWaveTailKeepsTheNewestFrames() {
    var t = WaveTail(frames: 5)
    let l: [Float] = [1, 2, 3, 4, 5, 6, 7]
    // The right as an interleaved buffer's second channel.
    let lr: [Float] = [0, -1, 0, -2, 0, -3]
    l.withUnsafeBufferPointer { lp in
        lr.withUnsafeBufferPointer { rp in
            t.append(l: lp.baseAddress!, lStride: 1, r: rp.baseAddress! + 1, rStride: 2, count: 3)
        }
    }
    #expect(t.history().left == [0, 0, 1, 2, 3] && t.history().right == [0, 0, -1, -2, -3])
    l.withUnsafeBufferPointer { lp in t.append(l: lp.baseAddress! + 3, lStride: 1, r: lp.baseAddress! + 3, rStride: 1, count: 4) }
    #expect(t.history().left == [3, 4, 5, 6, 7] && t.history().right == [-3, 4, 5, 6, 7])
    #expect(t.written == 7)
}

// MARK: time and the log

@Test func rowTimesFollowTheSampleCountAndNeverGoBack() {
    var c = AudioClock(rate: 48_000)
    c.buffer(at: 0, time: 100)
    #expect(c.time(of: 48_000) == 101)
    // Host time a little off (jitter): the count is kept.
    c.buffer(at: 4800, time: 100.13)
    #expect(c.time(of: 4800) == 100.1)
    // A dropout of half a second: re-anchored forward.
    c.buffer(at: 9600, time: 100.7)
    #expect(abs(c.time(of: 9600) - 100.7) < 1e-9)
    #expect(abs(c.rowTime(of: 9600) - 100.7) < 1e-9)
    // Re-anchored back (a device that ran fast): rows still go forward.
    c.buffer(at: 14_400, time: 100.5)
    let t = c.rowTime(of: 14_400)
    #expect(t > 100.7)
    // A new stream after a restart starts after the old one's last row.
    var d = AudioClock(rate: 48_000)
    d.continueAfter(t)
    d.buffer(at: 0, time: 50)
    #expect(d.rowTime(of: 0) > t)
}

@Test func theLogGivesEachHandleEveryReadingOnce() {
    var log = AudioLog(keep: 3)
    var cur = AudioCursor()
    log.append(t: 1, level: 0.1, bands: [0.1])
    log.onset(t: 0.95)
    let a = cur.take(from: log)
    #expect(a.rows.map(\.t) == [1] && a.onsets == [0.95])
    #expect(cur.take(from: log).rows.isEmpty)
    for t in 2...6 { log.append(t: Double(t), level: 0, bands: [0]) }
    #expect(log.rows.count <= 5)
    #expect(log.onsets.isEmpty)   // older than every row kept
    #expect(cur.take(from: log).rows.map(\.t) == log.rows.map(\.t).filter { $0 > 1 })
    var fresh = AudioCursor()   // a new handle: the whole window
    #expect(fresh.take(from: log).rows.count == log.rows.count)
}

// MARK: config

private func widget(_ json: String) throws -> WidgetConfig {
    try JSONDecoder().decode(WidgetConfig.self, from: Data(json.utf8))
}

private func feed(_ json: String) throws -> FeedConfig {
    try JSONDecoder().decode(FeedConfig.self, from: Data(json.utf8))
}

@Test func audioFeedsParse() throws {
    let mic = try feed(#"{"feed": "audio"}"#)
    #expect(mic.feed == .audio && mic.file == nil && mic.source == .input && mic.bands == 16 && mic.play && mic.loop && mic.record)
    #expect(try feed(#"{"feed": "audio", "source": "input"}"#).source == .input)
    let out = try feed(#"{"feed": "audio", "source": "output"}"#)
    #expect(out.source == .output && out.file == nil && out.record)
    let f = try feed(#"{"feed": "audio", "file": "song.m4a", "bands": 32, "play": false, "loop": false}"#)
    #expect(f.file == "song.m4a" && f.bands == 32 && !f.play && !f.loop)
    let w = try widget(#"{"name": "v", "source": "v.ps", "time": "loop", "signals": {"audio": {"feed": "audio"}}}"#)
    #expect(w.time == .run)   // recorded, so it runs
    let host = HostConfig(widgets: [w], baseDirectory: URL(fileURLWithPath: "/cfg"))
    #expect(host.audioFeed(w)?.name == "audio")
    #expect(host.feedFileURL(f)?.path == "/cfg/song.m4a")
    #expect(host.feedFileURL(mic) == nil)
    // The example configs.
    let examples = root.appendingPathComponent("hosts/macos/examples")
    for name in ["visualizer.json", "visualizer-file.json", "visualizer-output.json"] {
        let c = try HostConfig.load(examples.appendingPathComponent(name))
        let a = try #require(c.audioFeed(c.widgets[0]))
        #expect(a.name == "audio" && c.widgets[0].time == .run)
        if let url = c.feedFileURL(a.feed) { #expect(url.path == root.appendingPathComponent("target/audio-fixture/sweep.wav").path) }
        #expect(a.feed.source == (name == "visualizer-output.json" ? .output : .input))
    }
}

@Test func audioFeedsRejectMistakes() {
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "bands": 0}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "bands": 65}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "record": false}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "file": ""}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "initial": 0}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "command", "command": "x", "file": "a.wav"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "system", "metric": "cpu", "bands": 8}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "source": "speakers"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "file": "a.wav", "source": "output"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "audio", "file": "a.wav", "source": "input"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "command", "command": "x", "source": "output"}"#) }
    #expect(throws: (any Error).self) {
        try widget(#"{"name": "v", "source": "v.ps", "signals": {"a": {"feed": "audio"}, "b": {"feed": "audio"}}}"#)
    }
}
