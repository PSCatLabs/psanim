// Sound out (#476): the config, the sounds a frame made, when each plays,
// and the mix, rendered offline and measured to the sample. Nothing here
// opens an audio device: the mixer is called directly, and the engine
// test runs AVAudioEngine in its offline manual rendering mode.
import AVFoundation
import Foundation
import os
import Testing
@testable import PsanimHostCore

private func widget(_ sound: String) throws -> WidgetConfig {
    let json = "{\"widgets\": [{\"name\": \"w\", \"entry\": \"clock-digital\"\(sound)}]}"
    return try HostConfig.parse(Data(json.utf8), baseDirectory: URL(fileURLWithPath: "/tmp/cfg")).widgets[0]
}

@Test func soundIsOffByDefault() throws {
    let w = try widget("")
    #expect(w.sound == SoundConfig())
    #expect(!w.sound.on)
    #expect(w.sound.volume == 0.6)
}

@Test func soundConfigReadsItsKeys() throws {
    let w = try widget(", \"sound\": {\"on\": true, \"volume\": 0.25, \"sounds\": {\"thud\": \"thud.wav\", \"pin\": \"/a/pin.aif\"}}")
    #expect(w.sound.on)
    #expect(w.sound.volume == 0.25)
    let host = HostConfig(widgets: [w], baseDirectory: URL(fileURLWithPath: "/tmp/cfg"))
    let urls = host.soundFileURLs(w)
    #expect(urls["thud"]?.path == "/tmp/cfg/thud.wav")
    #expect(urls["pin"]?.path == "/a/pin.aif")
    #expect(host.anySound)
    #expect(!HostConfig(widgets: [try widget("")], baseDirectory: URL(fileURLWithPath: "/")).anySound)
}

@Test func aSoundsEntryMayGiveAGain() throws {
    // `{"file", "gain"}`, the shape `psanim render --sounds` takes (#194).
    let w = try widget(", \"sound\": {\"sounds\": {\"c4\": {\"file\": \"piano/c4.wav\", \"gain\": 0.8}, \"thud\": \"thud.wav\"}}")
    #expect(w.sound.sounds["c4"] == SoundFile(file: "piano/c4.wav", gain: 0.8))
    #expect(w.sound.sounds["thud"] == SoundFile(file: "thud.wav", gain: 1))
    let host = HostConfig(widgets: [w], baseDirectory: URL(fileURLWithPath: "/tmp/cfg"))
    #expect(host.soundFileURLs(w)["c4"]?.path == "/tmp/cfg/piano/c4.wav")
    for bad in ["{\"file\": \"a.wav\", \"gain\": 1.5}", "{\"gain\": 0.5}", "{\"file\": \"a.wav\", \"Gain\": 1}", "{\"file\": \"\"}", "3"] {
        #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"sounds\": {\"a\": \(bad)}}") }
    }
}

@Test func theMetronomeExampleSounds() throws {
    let examples = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("examples")
    let c = try HostConfig.load(examples.appendingPathComponent("sound.json"))
    #expect(c.widgets.map(\.name) == ["metronome"])
    #expect(c.widgets[0].sound == SoundConfig(on: true, volume: 0.6))
    #expect(FileManager.default.fileExists(atPath: c.sourceURL(c.widgets[0])!.path))
}

@Test func thePachinkoExamplesSound() throws {
    // pkpachinko's machines sound (#479); their examples turn it on (#586).
    let examples = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("examples")
    for name in ["pachinko", "abyss"] {
        let c = try HostConfig.load(examples.appendingPathComponent("\(name).json"))
        #expect(c.widgets.map(\.name) == [name])
        #expect(c.widgets[0].sound == SoundConfig(on: true, volume: 0.6))
        #expect(c.anySound)
    }
}

@Test func theNewYearsEveExampleCountsByTheClockAndSounds() throws {
    let examples = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("examples")
    let c = try HostConfig.load(examples.appendingPathComponent("new-years-eve.json"))
    #expect(c.widgets.map(\.windowPlace) == [.floating])
    #expect(c.widgets[0].time == .run && c.anySound)
    #expect(FileManager.default.fileExists(atPath: c.sourceURL(c.widgets[0])!.path))
}

@Test func soundConfigRefusesBadValues() {
    #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"volume\": 1.5}") }
    #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"volume\": -0.1}") }
    #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"sounds\": {\"thud\": \"\"}}") }
    #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"on\": \"yes\"}") }
}

@Test func soundsParseFromTheLibrarysJSON() {
    let s = SoundEvent.parse(#"[{"catchup":false,"name":"thud","opts":{"Gain":0.5,"Pan":-0.5,"Pitch":660},"t":0.4},{"catchup":true,"name":"tick","opts":{},"t":0.45}]"#)
    #expect(s.count == 2)
    #expect(s[0] == SoundEvent(t: 0.4, name: "thud", opts: ["Gain": 0.5, "Pan": -0.5, "Pitch": 660], catchup: false))
    #expect(s[1].catchup)
    // Keys in order, no Pan: one buffer for every pan.
    #expect(s[0].voiceOptionsJSON == #"{"Gain":0.5,"Pitch":660}"#)
    #expect(s[0].pan == -0.5)
    #expect(s[1].voiceOptionsJSON == "{}")
    #expect(SoundEvent.parse("[]").isEmpty)
    #expect(SoundEvent.parse("").isEmpty)
    #expect(SoundEvent.parse("not json").isEmpty)
    #expect(SoundEvent.parse(#"[{"name":"x"},{"t":1,"name":"ok"}]"#) == [SoundEvent(t: 1, name: "ok")])
}

// MARK: timing

@Test func aSoundPlaysOneIntervalAfterItsTickFromThePicture() {
    // 30 fps: D = 1/30. A tick at the frame's own time plays one frame
    // after the picture; one a frame earlier plays with it.
    let d = 1.0 / 30
    #expect(SoundTiming.playTime(t: 2, frameTime: 2, shown: 100, interval: d) == 100 + d)
    #expect(abs(SoundTiming.playTime(t: 2 - d, frameTime: 2, shown: 100, interval: d)! - 100) < 1e-12)
    // Never before the picture, nor more than a frame after it.
    #expect(SoundTiming.playTime(t: 1.9, frameTime: 2, shown: 100, interval: d) == 100)
    #expect(SoundTiming.playTime(t: 2.5, frameTime: 2, shown: 100, interval: d) == 100 + d)
}

@Test func aPersistentMoviesTickSoundsOnTheFrameItPaints() {
    // The rule `render` follows (#475): a persistent movie's tick paints
    // the frame at its own time, so its sound plays with that frame.
    let d = 1.0 / 30
    // One tick a frame: the tick at the frame's own time plays on it.
    #expect(SoundTiming.playTime(t: 2, frameTime: 2, shown: 100, interval: d, tickInterval: d) == 100)
    // 60 ticks over 30 frames: lag is half a frame; the frame's two ticks
    // (1/60 apart) play 1/60 apart, the newer half a frame after the picture.
    let older = SoundTiming.playTime(t: 2 - 1.0 / 60, frameTime: 2, shown: 100, interval: d, tickInterval: 1.0 / 60)!
    let newer = SoundTiming.playTime(t: 2, frameTime: 2, shown: 100, interval: d, tickInterval: 1.0 / 60)!
    #expect(abs(older - 100) < 1e-12)
    #expect(abs(newer - (100 + 1.0 / 60)) < 1e-12)
    // A simulation (no tick interval) keeps the full frame's lag, as before.
    #expect(SoundTiming.playTime(t: 2, frameTime: 2, shown: 100, interval: d) == 100 + d)
}

/// The live rule on a frame's own clock is the render's rule (#475,
/// `mix::place`: max(t + lag, frame time)) shifted by shown − tF.
@Test func theLiveRuleIsTheRendersRule() {
    let fps = 24.0, tickRate = 10.0
    for persistent in [false, true] {
        let lag = 1 / fps - (persistent ? 1 / tickRate : 0)
        for k in 0..<40 {
            let t = Double(k) / tickRate
            // The first frame that shows the tick: at its time when it
            // paints its own frame, else the first frame after it.
            let f = persistent ? (t * fps - 1e-9).rounded(.up) : (t * fps + 1e-9).rounded(.down) + 1
            let tF = f / fps
            let render = max(t + lag, tF)
            let shown = 500.0
            guard let live = SoundTiming.playTime(t: t, frameTime: tF, shown: shown, interval: 1 / fps,
                                                  tickInterval: persistent ? 1 / tickRate : 0)
            else { Issue.record("dropped"); continue }
            #expect(abs((live - shown) - (render - tF)) < 1e-9, "persistent \(persistent) tick \(k)")
        }
    }
}

@Test func aFramesTicksKeepTheirSpacing() {
    // A surface drawing 15 frames a second over a movie of 60 ticks: four
    // ticks a frame, each sound 1/60 s after the last (D is the surface's
    // interval, not the tick's).
    let d = 1.0 / 15
    let tF = 1.0
    let ticks = (0..<4).map { tF - Double($0) / 60 }.reversed()
    let times = ticks.map { SoundTiming.playTime(t: $0, frameTime: tF, shown: 50, interval: d)! }
    for i in 1..<times.count { #expect(abs(times[i] - times[i - 1] - 1.0 / 60) < 1e-9) }
    #expect(times.allSatisfy { $0 >= 50 && $0 <= 50 + d })
}

@Test func staleAndCatchUpSoundsAreDropped() {
    let d = 1.0 / 30
    // Woken after 3 s asleep: the ticks of those 3 s run in one frame. Only
    // the last 0.25 s sound, and at once, not after the gap.
    let sounds = stride(from: 0.0, through: 3.0, by: 0.1).map { SoundEvent(t: 10 + $0, name: "tick") }
    let (play, dropped) = SoundTiming.schedule(sounds, frameTime: 13, shown: 500, interval: d)
    #expect(play.map(\.0.t).allSatisfy { 13 - $0 <= 0.25 })
    #expect(play.count == 3)
    #expect(dropped == sounds.count - 3)
    #expect(play.allSatisfy { $0.1 >= 500 && $0.1 <= 500 + d })
    // Catch-up sounds are replays: never played, not counted as dropped.
    let c = SoundTiming.schedule([SoundEvent(t: 13, name: "tick", catchup: true)], frameTime: 13, shown: 500, interval: d)
    #expect(c.play.isEmpty && c.dropped == 0)
    // A widget drawing twice a second still sounds its frame's ticks.
    #expect(SoundTiming.playTime(t: 12.6, frameTime: 13, shown: 500, interval: 0.5) != nil)
    #expect(SoundTiming.playTime(t: 12.4, frameTime: 13, shown: 500, interval: 0.5) == nil)
}

@Test func statsCountAndMeasure() {
    var s = SoundStats()
    s.frame(shown: 10, frameTime: 1, plays: [10.01, 10.03], dropped: 1)
    s.frame(shown: 10.035, frameTime: 1 + 1.0 / 30, plays: [], dropped: 0)
    s.frame(shown: 10.065, frameTime: 1 + 2.0 / 30, plays: [10.05 + 0.03], dropped: 0)
    let line = s.take()
    #expect(line == "sound played 3 dropped 1 after picture mean 18.3 max 30.0 ms frame jitter mean 2.5 max 3.3 ms", "\(line)")
    #expect(s.take() == "sound played 0 dropped 0")
    // Cues count as played, but plays at their own times: not in the
    // after-picture mean (#194, the #680 review).
    s.frame(shown: 20, frameTime: 2, plays: [20.02], dropped: 0)
    s.cues(played: 9)
    let mixed = s.take()
    #expect(mixed.hasPrefix("sound played 10 dropped 0 after picture mean 20.0 max 20.0 ms"), "\(mixed)")
    s.cues(played: 2)
    #expect(s.take() == "sound played 2 dropped 0")
}

// MARK: the mixer, offline

private let rate = 48_000.0

/// Render `seconds` of the mix from host time `t0` in blocks of `block`.
/// `keep`: the buffers scheduled, alive until the mix is made.
private func mix(_ m: SoundMixer, from t0: Double, seconds: Double, block: Int = 512, keep: [VoiceBuffer] = [])
    -> (l: [Float], r: [Float])
{
    defer { withExtendedLifetime(keep) {} }
    let n = Int(seconds * rate)
    var l = [Float](repeating: 0, count: n), r = l
    var i = 0
    let bl = UnsafeMutablePointer<Float>.allocate(capacity: block), br = UnsafeMutablePointer<Float>.allocate(capacity: block)
    defer { bl.deallocate(); br.deallocate() }
    while i < n {
        let k = min(block, n - i)
        m.render(left: bl, right: br, frames: k, time: t0 + Double(i) / rate)
        for j in 0..<k { l[i + j] = bl[j]; r[i + j] = br[j] }
        i += k
    }
    return (l, r)
}

private func firstSound(_ x: [Float], from: Int = 0) -> Int? {
    (from..<x.count).first { x[$0] != 0 }
}

@Test func aVoiceStartsOnItsSample() {
    let m = SoundMixer(rate: rate)
    let click = VoiceBuffer([1, 0.5, 0.25])
    m.schedule(click, at: 1000.010)       // 480 samples in, across blocks of 512
    m.schedule(click, at: 1000.0125)      // 600: in the second block
    let (l, r) = mix(m, from: 1000, seconds: 0.05, keep: [click])
    let g = Float(cos(Double.pi / 4))     // centre: −3 dB a side
    #expect(firstSound(l) == 480)
    #expect(abs(l[480] - g) < 1e-6 && abs(l[481] - 0.5 * g) < 1e-6 && abs(l[482] - 0.25 * g) < 1e-6)
    #expect(firstSound(l, from: 483) == 600)
    #expect(l == r)
    #expect(m.voicesPlaying == 0)
}

@Test func aVoiceRunsAcrossBlocksUnbroken() {
    let m = SoundMixer(rate: rate)
    let ramp = VoiceBuffer((0..<2000).map { Float($0) / 4000 })
    m.schedule(ramp, at: 7.001, pan: -1)   // 48 samples in; left only
    let (l, r) = mix(m, from: 7, seconds: 0.06, block: 256, keep: [ramp])
    for i in 0..<2000 { #expect(abs(l[48 + i] - Float(i) / 4000) < 1e-6) }
    #expect(r.allSatisfy { $0 == 0 })
    #expect(l[48 + 2000] == 0)
}

@Test func panGainAndVolume() {
    let one = VoiceBuffer([Float](repeating: 0.5, count: 100))
    let m = SoundMixer(rate: rate, volume: 0.5)
    m.schedule(one, at: 0, gain: 0.5, pan: 1)
    var (l, r) = mix(m, from: 0, seconds: 0.01, keep: [one])
    #expect(abs(r[0] - 0.125) < 1e-6)
    #expect(abs(l[0]) < 1e-6)
    // Volume 0: exact silence, once the 10 ms glide there is over.
    m.setVolume(0)
    (l, r) = mix(m, from: 0.01, seconds: 0.01, keep: [one])
    m.schedule(one, at: 0.02)
    (l, r) = mix(m, from: 0.02, seconds: 0.01, keep: [one])
    #expect(l.allSatisfy { $0 == 0 } && r.allSatisfy { $0 == 0 })
    // A volume of 0 from the start is silent from the first sample.
    let quiet = SoundMixer(rate: rate, volume: 0)
    quiet.schedule(one, at: 0)
    (l, r) = mix(quiet, from: 0, seconds: 0.01, keep: [one])
    #expect(l.allSatisfy { $0 == 0 } && r.allSatisfy { $0 == 0 })
}

@Test func aChangeOfVolumeGlidesWithNoStep() {
    // #628: a new volume used to apply as a step at the next buffer, a
    // click on anything sounding. It glides over 10 ms on a smootherstep,
    // from the gain it has, to exactly the new volume.
    let steady = VoiceBuffer([Float](repeating: 0.5, count: 9600))
    let m = SoundMixer(rate: rate, volume: 1)
    m.schedule(steady, at: 0, pan: -1)
    var (l, _) = mix(m, from: 0, seconds: 0.02, keep: [steady])
    #expect(l.allSatisfy { $0 == 0.5 })
    m.setVolume(0.2)
    (l, _) = mix(m, from: 0.02, seconds: 0.03, block: 128, keep: [steady])
    let ramp = Int((rate * SoundMixer.volumeRamp).rounded())
    // Down, never below the new volume, in steps far smaller than the change.
    for i in 1..<l.count { #expect(l[i] <= l[i - 1] && l[i] >= 0.1, "\(i): \(l[i - 1]) \(l[i])") }
    let largest = (1..<ramp).map { l[$0 - 1] - l[$0] }.max()!
    // A smootherstep is at most 1.875 times as steep as a straight ramp.
    #expect(largest < 0.4 * 2 / Float(ramp), "largest step \(largest)")
    // Smooth at both ends: the first and last steps are tiny.
    #expect(0.5 - l[0] < 1e-6 && l[ramp - 2] - l[ramp - 1] < 1e-6)
    // Then exactly the new volume.
    #expect(l[(ramp - 1)...].allSatisfy { $0 == 0.5 * 0.2 }, "\(l[ramp - 1])")
    // A change in the middle of a ramp starts from where the gain is.
    m.setVolume(1)
    (l, _) = mix(m, from: 0.05, seconds: 0.004, block: 64, keep: [steady])
    let mid = l.last!
    m.setVolume(0)
    (l, _) = mix(m, from: 0.054, seconds: 0.03, block: 64, keep: [steady])
    #expect(abs(l[0] - mid) < 0.01 && l[0] <= mid)
    for i in 1..<l.count { #expect(l[i] <= l[i - 1], "\(i): \(l[i - 1]) \(l[i])") }
    #expect(l[(ramp - 1)...].allSatisfy { $0 == 0 })
    // Down to the exact volume at every rate, with no last-bit step back
    // up (Codex, PR #633: the difference rounded in Float did, at 192 kHz).
    for r in [8000.0, 44100, 48000, 96000, 192_000] {
        let fast = SoundMixer(rate: r, volume: 1)
        let one = VoiceBuffer([Float](repeating: 1, count: Int(r * 0.05)))
        fast.schedule(one, at: 0, pan: -1)
        fast.setVolume(0.2)
        var g = [Float](repeating: 0, count: Int(r * 0.03)), gr = g
        g.withUnsafeMutableBufferPointer { lp in
            gr.withUnsafeMutableBufferPointer { rp in
                fast.render(left: lp.baseAddress!, right: rp.baseAddress!, frames: lp.count, time: 0)
            }
        }
        withExtendedLifetime(one) {}
        for i in 1..<g.count { #expect(g[i] <= g[i - 1], "\(r): \(i): \(g[i - 1]) \(g[i])") }
        #expect(g.last! == Float(0.2), "\(r)")
    }
}

@Test func aLateVoicePlaysWholeAtOnce() {
    let m = SoundMixer(rate: rate)
    let b = VoiceBuffer([1, 1, 1])        // kept alive by the caller, as `schedule` asks
    m.schedule(b, at: 4.9, pan: -1)       // 0.1 s before the buffer
    m.schedule(b, at: 5.0005, pan: -1)    // on time
    let (l, _) = mix(m, from: 5, seconds: 0.002, block: 48, keep: [b])
    #expect(Array(l[0..<4]) == [1, 1, 1, 0], "\(Array(l[0..<4]))")
    // Counted, and handed over at the next render's lock.
    let t = m.takeTiming()
    #expect(t.late == 1 && t.onTime == 1 && abs(t.lateMax - 0.1) < 1e-9)
    #expect(t.hostTimed > 0 && t.guessed == 0)
    #expect(VoiceBuffer([]).count == 0)
}

@Test func theMixerKeepsABufferUntilItsVoiceIsOver() {
    // The caller lets go at once; the mixer holds it until the audio
    // thread hands the voice back, and `collect` releases it.
    let m = SoundMixer(rate: rate)
    weak var gone: VoiceBuffer?
    do {
        let b = VoiceBuffer([Float](repeating: 0.25, count: 1000))
        gone = b
        m.schedule(b, at: -5, pan: -1)    // long overdue: plays whole, at once
    }
    #expect(gone != nil)
    let (l, _) = mix(m, from: 0, seconds: 0.03, block: 256)   // ends in the 4th block
    #expect(l[0..<1000].allSatisfy { $0 == 0.25 } && l[1000] == 0)
    #expect(gone != nil)               // over, handed back, not yet released
    m.collect()
    #expect(gone == nil)
    // A voice that gives way, and one still pending at the end, are let go too.
    weak var pending: VoiceBuffer?
    do {
        let b = VoiceBuffer([1])
        pending = b
        m.schedule(b, at: 100)
    }
    m.reset()
    #expect(pending == nil)
    #expect(m.leakedBuffers == 0)
}

@Test func theLeadIsTheRendersHeadStartAndABuffer() {
    let m = SoundMixer(rate: rate)
    #expect(m.lead == 0.025)               // before any render
    let l = UnsafeMutablePointer<Float>.allocate(capacity: 512), r = UnsafeMutablePointer<Float>.allocate(capacity: 512)
    defer { l.deallocate(); r.deallocate() }
    m.render(left: l, right: r, frames: 512, time: 1, ahead: 0.0116)
    #expect(abs(m.lead - (0.0116 + 512 / rate + 0.002)) < 1e-9)
    m.render(left: l, right: r, frames: 512, time: 1, ahead: 0.5)
    #expect(m.lead == 0.06)
}

@Test func atMostThirtyTwoVoicesAndTheMixIsClipped() {
    let m = SoundMixer(rate: rate)
    let dc = VoiceBuffer([Float](repeating: 0.01, count: 4800))
    for i in 0..<40 { m.schedule(dc, at: 2 + Double(i) / rate, pan: -1) }
    let (l, _) = mix(m, from: 2, seconds: 0.05, keep: [dc])
    // 40 starts a sample apart: never more than 32 sounding.
    #expect(l.max()! <= 0.32 + 1e-5)
    #expect(abs(l[100] - 0.32) < 1e-5)
    let loud = SoundMixer(rate: rate)
    let b = VoiceBuffer([0.9])
    for _ in 0..<4 { loud.schedule(b, at: 0, pan: -1) }
    #expect(mix(loud, from: 0, seconds: 0.001, keep: [b]).l[0] == 1)
}

@Test func aVoiceThatGivesWayFadesOut() {
    // #637: the 33rd voice used to cut the oldest mid-sample, a click. It
    // fades out over 10 ms on a smootherstep, to exactly 0, beside the new one.
    let m = SoundMixer(rate: rate)
    let dc = VoiceBuffer([Float](repeating: 0.01, count: 9600))
    for _ in 0..<SoundMixer.maxVoices { m.schedule(dc, at: 0, pan: -1) }
    var (l, r) = mix(m, from: 0, seconds: 0.02, keep: [dc])
    #expect(abs(l.last! - 0.32) < 1e-5)
    let before = l.last!
    m.schedule(dc, at: 0.02, pan: 1)       // the new one, right only
    (l, r) = mix(m, from: 0.02, seconds: 0.03, block: 128, keep: [dc])
    l.insert(before, at: 0)                // the step into the buffer counts too
    let ramp = Int((rate * SoundMixer.volumeRamp).rounded())
    let after = l[(ramp + 1)...]
    #expect(after.allSatisfy { abs($0 - after.first!) < 1e-6 } && abs(after.first! - 0.31) < 1e-5, "\(after.first!)")
    for i in 1..<l.count { #expect(l[i] <= l[i - 1] + 1e-7, "\(i): \(l[i - 1]) \(l[i])") }
    // Steps far smaller than the voice: a smootherstep is at most 1.875
    // times as steep as a straight ramp.
    let largest = (1...ramp + 1).map { l[$0 - 1] - l[$0] }.max()!
    #expect(largest < 0.01 * 2 / Float(ramp), "largest step \(largest)")
    #expect(l[0] - l[1] < 1e-6 && l[ramp - 1] - l[ramp] < 1e-6)
    #expect(r.allSatisfy { abs($0 - 0.01) < 1e-6 })
    #expect(m.voicesPlaying == SoundMixer.maxVoices)
    // One that has not sounded yet gives way at once: there is nothing to cut.
    let q = SoundMixer(rate: rate)
    for _ in 0...SoundMixer.maxVoices { q.schedule(dc, at: 1, pan: -1) }
    _ = mix(q, from: 0, seconds: 0.001, keep: [dc])
    #expect(q.voicesPlaying == SoundMixer.maxVoices)
    // More giving way in one buffer than can fade: the rest are cut, and
    // every buffer still goes back.
    let busy = SoundMixer(rate: rate)
    let block = 64.0 / rate                 // far shorter than a fade
    for k in 0..<3 {
        for _ in 0..<SoundMixer.maxVoices { busy.schedule(dc, at: 0, pan: -1) }
        _ = mix(busy, from: Double(k) * block, seconds: block, block: 64, keep: [dc])
        #expect(busy.voicesPlaying <= SoundMixer.maxVoices + SoundMixer.maxFading)
    }
    #expect(busy.voicesPlaying == SoundMixer.maxVoices + SoundMixer.maxFading)
    m.reset(); q.reset(); busy.reset()
    m.collect(); q.collect(); busy.collect()
    #expect(m.leakedBuffers == 0 && q.leakedBuffers == 0 && busy.leakedBuffers == 0)
}

@Test func aMuteGlidesToExactSilenceAndSaysWhen() {
    // #637: mute (Mute Sound, stop) glides the mix to 0 over 10 ms; the
    // mixer says from when it is silent, and unmuted it glides back.
    let steady = VoiceBuffer([Float](repeating: 0.5, count: 48000))
    let m = SoundMixer(rate: rate, volume: 0.6)
    m.schedule(steady, at: 0, pan: -1)
    var (l, _) = mix(m, from: 0, seconds: 0.01, keep: [steady])
    #expect(m.silentFrom == nil)
    m.mute(true)
    (l, _) = mix(m, from: 0.01, seconds: 0.03, block: 128, keep: [steady])
    let ramp = Int((rate * SoundMixer.volumeRamp).rounded())
    for i in 1..<l.count { #expect(l[i] <= l[i - 1], "\(i): \(l[i - 1]) \(l[i])") }
    let largest = (1..<ramp).map { l[$0 - 1] - l[$0] }.max()!
    #expect(largest < 0.3 * 2 / Float(ramp), "largest step \(largest)")
    #expect(l[(ramp - 1)...].allSatisfy { $0 == 0 })
    // Said at the next buffer: silent from the ramp's end.
    let from = m.silentFrom
    #expect(from.map { abs($0 - (0.01 + Double(ramp) / rate)) < 1e-9 } == true, "\(String(describing: from))")
    m.mute(false)
    (l, _) = mix(m, from: 0.04, seconds: 0.02, block: 128, keep: [steady])
    for i in 1..<l.count { #expect(l[i] >= l[i - 1]) }
    #expect(l.last! == Float(0.5) * Float(0.6))
    #expect(m.silentFrom == nil)
    // A volume of 0 is silent from the first sample, and says so.
    let quiet = SoundMixer(rate: rate, volume: 0)
    _ = mix(quiet, from: 3, seconds: 0.02, keep: [])
    #expect(quiet.silentFrom == 3)
}

/// Frames shown at `fps` (each `jitter(k)` late), ticks at 60 a second,
/// a sound every `every` ticks: the onsets in the mix.
private func stream(fps: Double, every: Int, jitter: (Int) -> Double) -> [Double] {
    let m = SoundMixer(rate: rate)
    let click = VoiceBuffer([1])
    let d = 1 / fps
    var tick = 0
    let start = 100.0
    for k in 1...Int(2 * fps) {
        let tF = Double(k) * d
        var sounds: [SoundEvent] = []
        while Double(tick + 1) / 60 <= tF + 1e-9 {
            tick += 1
            if tick % every == 0 { sounds.append(SoundEvent(t: Double(tick) / 60, name: "click")) }
        }
        let shown = start + tF + jitter(k)
        for (_, at) in SoundTiming.schedule(sounds, frameTime: tF, shown: shown, interval: d).play {
            m.schedule(click, at: at, pan: -1)
        }
    }
    let (l, _) = mix(m, from: start, seconds: 2.5, keep: [click])
    return l.indices.filter { l[$0] != 0 }.map { Double($0) / rate }
}

@Test func aStreamOfHitsKeepsItsRhythm() {
    // Twelve hits a second over 15 fps: some frames carry one, some two.
    let even = stream(fps: 15, every: 5, jitter: { _ in 0 })
    #expect(even.count >= 23)
    let gaps = zip(even.dropFirst(), even).map { $0 - $1 }
    // Even presentation: every gap is 1/12 s to the sample.
    #expect(gaps.allSatisfy { abs($0 - 1.0 / 12) <= 1 / rate })
    // Frames shown up to 4 ms late at random: the gaps move by the
    // jitter at most (the formula is anchored to each frame).
    var g = SystemRandomNumberGenerator()
    let late = (0...40).map { _ in Double.random(in: 0...0.004, using: &g) }
    let jittered = stream(fps: 15, every: 5, jitter: { late[$0] })
    let jg = zip(jittered.dropFirst(), jittered).map { $0 - $1 }
    #expect(jg.allSatisfy { abs($0 - 1.0 / 12) <= 0.004 + 1 / rate })
}

@Test func resampleKeepsTheLengthInTime() {
    let x = (0..<441).map { Float($0) }
    let y = resample(x, from: 44_100, to: 48_000)
    #expect(y.count == 480)
    #expect(y[0] == 0)
    #expect(abs(y[240] - 220.5) < 1e-3)
    #expect(resample(x, from: 48_000, to: 48_000) == x)
}

// MARK: the engine, offline

@Test func soundOutMixesThroughTheEngineOffline() throws {
    let engine = AVAudioEngine()
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
    // Before touching the engine's nodes: no device is opened.
    try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
    let base = 2000.0
    let made = OSAllocatedUnfairLock(initialState: [String]())
    let out = SoundOut(
        config: SoundConfig(on: true, volume: 1), files: [:], label: "test",
        voice: { name, opts, r in
            made.withLock { $0.append("\(name) \(opts) \(formatNumber(r))") }
            return name == "tick" ? .success([0.5, 0.25]) : .failure(.init("no voice \(name)"))
        },
        clock: { ts in (base + ts.pointee.mSampleTime / rate, true) }, lead: 0)
    let warned = OSAllocatedUnfairLock(initialState: [String]())
    out.warn = { m in warned.withLock { $0.append(m) } }
    #expect(out.attach(to: engine, rate: rate) == nil)
    try engine.start()
    defer { engine.stop() }
    let tick = SoundEvent(t: 0, name: "tick", opts: ["Gain": 0.5, "Pan": -1])
    out.play([(tick, base + 0.1), (SoundEvent(t: 0, name: "boing"), base + 0.1),
              (SoundEvent(t: 0, name: "tick", opts: ["Gain": 0.5, "Pan": 1]), base + 0.2)])
    out.flush()
    let buf = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!
    var l: [Float] = [], r: [Float] = []
    while l.count < Int(0.25 * rate) {
        #expect(try engine.renderOffline(512, to: buf) == .success)
        let n = Int(buf.frameLength)
        l += UnsafeBufferPointer(start: buf.floatChannelData![0], count: n)
        r += UnsafeBufferPointer(start: buf.floatChannelData![1], count: n)
    }
    #expect(firstSound(l) == 4800)
    #expect(abs(l[4800] - 0.5) < 1e-6 && abs(l[4801] - 0.25) < 1e-6)
    #expect(firstSound(r) == 9600)
    // One voice made for both pans, the unknown one said once.
    #expect(made.withLock { $0 } == ["tick {\"Gain\":0.5} 48000", "boing {} 48000"])
    #expect(out.cachedVoices == 1)
    #expect(warned.withLock { $0 } == ["sound boing: no voice boing; not played"])
}

@Test func soundOutPlaysAMappedFileResampled() throws {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("psanim-sound-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: dir) }
    let url = dir.appendingPathComponent("pin.wav")
    // 0.1 s of 0.5 at 44.1 kHz.
    let fmt = AVAudioFormat(standardFormatWithSampleRate: 44_100, channels: 1)!
    let pcm = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: 4410)!
    pcm.frameLength = 4410
    for i in 0..<4410 { pcm.floatChannelData![0][i] = 0.5 }
    do {
        let f = try AVAudioFile(forWriting: url, settings: fmt.settings)
        try f.write(from: pcm)
    }
    let engine = AVAudioEngine()
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
    try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
    // The config's gain for the file (#194) times the sound's own.
    let out = SoundOut(config: SoundConfig(on: true, volume: 1, sounds: ["pin": SoundFile(file: "pin.wav", gain: 0.5)]), files: ["pin": url],
                       label: "file", voice: { _, _, _ in .failure(.init("not a voice")) },
                       clock: { ts in (ts.pointee.mSampleTime / rate, true) }, lead: 0)
    #expect(out.attach(to: engine, rate: rate) == nil)
    try engine.start()
    defer { engine.stop() }
    out.play([(SoundEvent(t: 0, name: "pin", opts: ["Gain": 0.5, "Pan": -1]), 0.01)])
    // (0.5 in the file, at 0.5 times 0.5: 0.125.)
    out.flush()
    let buf = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!
    var l: [Float] = []
    while l.count < Int(0.2 * rate) {
        _ = try engine.renderOffline(512, to: buf)
        l += UnsafeBufferPointer(start: buf.floatChannelData![0], count: Int(buf.frameLength))
    }
    let on = l.indices.filter { l[$0] != 0 }
    #expect(on.first == 480)
    // 0.1 s at 48 kHz (resampled), at the sound's gain times the file's.
    #expect(abs(on.count - 4800) <= 1)
    #expect(abs(l[1000] - 0.125) < 1e-6)
}

// MARK: idle (#580)

@Test func theEngineIdlesOnlyOnceTheLastVoiceIsOver() {
    var idle = SoundIdle(now: 100)
    let after: Double = 30
    #expect(!idle.idle(at: 129.9, after: after))
    #expect(idle.idle(at: 130, after: after))
    // A voice handed over at 120 that lasts 2 s holds it to 152.
    idle.busy(until: 122)
    #expect(!idle.idle(at: 151.9, after: after))
    #expect(idle.idle(at: 152, after: after))
    // An earlier end, or none, never moves it back.
    idle.busy(until: 110)
    idle.busy(until: -Double.infinity)
    #expect(idle.busyUntil == 122)
    #expect(idle.nextCheck(from: 130, after: after) == 22)
    #expect(idle.nextCheck(from: 160, after: after) == 0.5)
    // Started again: busy from then.
    idle.started(at: 200)
    #expect(idle.busyUntil == 200)
    #expect(SoundIdle.after == 30)
}

@Test func aSoundOutNotStartedIsNotIdle() {
    let out = SoundOut(config: SoundConfig(on: true), files: [:], label: "idle",
                       voice: { _, _, _ in .success([0.5]) }, clock: { _ in (0, true) })
    #expect(!out.running)
    #expect(!out.idle)
}

// MARK: mute remembered (#580)

private func muteURL() -> URL {
    FileManager.default.temporaryDirectory
        .appendingPathComponent("psanim-mute-\(UUID().uuidString)/sub/sound-muted.json")
}

@Test func muteIsRememberedByName() throws {
    let url = muteURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    let (empty, none) = MuteStore.load(url)
    #expect(empty.muted.isEmpty && none == nil)   // missing: no complaint
    var a = empty
    try a.set("metronome", muted: true)   // makes the directories
    // Another host mutes another widget meanwhile: both are kept.
    var b = MuteStore(url: url)
    try b.set("pachinko", muted: true)
    #expect(b.muted == ["metronome", "pachinko"])
    try a.set("metronome", muted: false)
    let back = MuteStore.load(url).store
    #expect(back.muted == ["pachinko"])
    #expect(back.isMuted("pachinko") && !back.isMuted("metronome"))
}

@Test func anUnreadableMuteFileMutesNothingAndIsKept() throws {
    let url = muteURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("{not json".utf8).write(to: url)
    let (loaded, problem) = MuteStore.load(url)
    #expect(loaded.muted.isEmpty && problem != nil)
    var s = loaded
    #expect(try s.set("a", muted: true) != nil)
    #expect(try Data(contentsOf: s.backupURL) == Data("{not json".utf8))
    #expect(MuteStore.load(url).store.muted == ["a"])
}

@Test func theMuteFileIsBesideThePositions() {
    let p = URL(fileURLWithPath: "/x/y/desktop-widgets.json")
    #expect(MuteStore.beside(p).path == "/x/y/sound-muted.json")
    #expect(MuteStore.beside(PositionStore.defaultURL).path
        .hasSuffix("Library/Application Support/psanim/sound-muted.json"))
}

@MainActor @Test func stopFadesTheMixOutBeforeTheEngineStops() async throws {
    // #637: stop (Mute Sound, sleep) used to stop the engine at once,
    // cutting what sounded. It glides the mix to silence, then halts; a
    // start meanwhile glides it back.
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
    let out = SoundOut(config: SoundConfig(on: true, volume: 1), files: [:], label: "stop",
                       voice: { _, _, _ in .success([Float](repeating: 0.5, count: 48000)) },
                       clock: { ts in (ts.pointee.mSampleTime / rate, true) }, lead: 0)
    var made: [AVAudioEngine] = []
    out.makeEngine = {
        let e = AVAudioEngine()
        try? e.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
        made.append(e)
        return e
    }
    defer { out.stop() }
    #expect(out.start() == nil)
    let engine = try #require(made.first)
    let buf = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!
    func render(_ n: Int) throws -> [Float] {
        var l: [Float] = []
        while l.count < n {
            #expect(try engine.renderOffline(512, to: buf) == .success)
            l += UnsafeBufferPointer(start: buf.floatChannelData![0], count: Int(buf.frameLength))
        }
        return l
    }
    out.play([(SoundEvent(t: 0, name: "tone", opts: ["Pan": -1]), 0)])
    out.flush()
    var l = try render(1024)
    #expect(l.last! == 0.5)
    // Stopped: not running at once, but the engine runs on until the
    // glide to silence has been rendered.
    out.stop()
    #expect(!out.running && engine.isRunning)
    out.play([(SoundEvent(t: 0, name: "tone"), 0.03)])   // refused while it fades
    l = try render(1024)
    let ramp = Int((rate * SoundMixer.volumeRamp).rounded())
    for i in 1..<l.count { #expect(l[i] <= l[i - 1], "\(i): \(l[i - 1]) \(l[i])") }
    #expect(l[0] > 0.49 && l[(ramp - 1)...].allSatisfy { $0 == 0 })
    // Started again while it waits: running, and gliding back up.
    #expect(out.start() == nil && out.running)
    l = try render(1024)
    #expect(l.last! == 0.5 && l[0] < 0.01)
    #expect(made.count == 1)
    // Stopped for good: halted once the silence is rendered (and heard).
    out.stop()
    _ = try render(1024)
    for _ in 0..<100 where engine.isRunning { try await Task.sleep(nanoseconds: 10_000_000) }
    #expect(!engine.isRunning && !out.running)
}

@MainActor @Test func anIdleEnginePausesAndTheNextSoundWakesIt() async throws {
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
    let out = SoundOut(config: SoundConfig(on: true, volume: 1), files: [:], label: "idle",
                       voice: { _, _, _ in .success([0.5, 0.25]) },
                       clock: { ts in (ts.pointee.mSampleTime / rate, true) }, lead: 0, idleAfter: 0)
    var made: AVAudioEngine?
    out.makeEngine = {
        let e = AVAudioEngine()
        // Before touching the engine's nodes: no device is opened.
        try? e.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 512)
        made = e
        return e
    }
    defer { out.stop() }
    #expect(out.start() == nil)
    #expect(out.running && !out.idle)
    // Nothing sounds: the check (at least 0.5 s away) pauses it.
    try await Task.sleep(nanoseconds: 900_000_000)
    #expect(out.running && out.idle)
    // A sound wakes it and plays (late, whole: its time is long past).
    out.play([(SoundEvent(t: 0, name: "tick"), 0.001)])
    #expect(!out.idle)
    out.flush()
    let engine = try #require(made)
    let buf = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 512)!
    #expect(try engine.renderOffline(512, to: buf) == .success)
    let l = Array(UnsafeBufferPointer(start: buf.floatChannelData![0], count: Int(buf.frameLength)))
    #expect(l.contains { $0 != 0 })
}

// MARK: cues (#194)

/// The table the page's tests run too (web/test/cue-cases.json).
private struct CueCases: Decodable {
    struct Cue: Decodable { var t: Double; var name: String; var opts: [String: Double] }
    struct Case: Decodable { var what: String; var loop: Bool; var interval: Double; var frames: [Frame] }
    struct Frame: Decodable {
        var u: Double
        var want: [String]
        init(from decoder: Decoder) throws {
            var c = try decoder.unkeyedContainer()
            u = try c.decode(Double.self)
            want = try c.decode([String].self)
        }
    }
    var cues: [Cue]
    var duration: Double
    var cases: [Case]
}

/// A number as JavaScript prints it (`${x}`), for the table's `name@at`.
private func jsNumber(_ x: Double) -> String {
    x == x.rounded() && abs(x) < 1e15 ? String(Int(x)) : "\(x)"
}

@Test func cuesAreTakenByTheSameTableAsThePage() throws {
    let root = URL(fileURLWithPath: #filePath)
    let repo = (0..<6).reduce(root) { u, _ in u.deletingLastPathComponent() }
    let data = try Data(contentsOf: repo.appendingPathComponent("web/test/cue-cases.json"))
    let table = try JSONDecoder().decode(CueCases.self, from: data)
    let cues = table.cues.map { SoundEvent(t: $0.t, name: $0.name, opts: $0.opts) }
    #expect(table.cases.count >= 5)
    for c in table.cases {
        var s = CueSchedule(cues: cues, duration: table.duration)
        for f in c.frames {
            let got = s.take(position: f.u, interval: c.interval, loop: c.loop).map { "\($0.0.name)@\(jsNumber($0.1))" }
            #expect(got == f.want, "\(c.what): the frame at \(f.u)")
        }
    }
}

@Test func aCueAtOrAfterTheEndIsNeverTakenAndAtMost64AFrame() {
    let none = CueSchedule(cues: [SoundEvent(t: 2, name: "late"), SoundEvent(t: -1, name: "early"),
                                  SoundEvent(t: .nan, name: "nan"), SoundEvent(t: 0.5, name: "")], duration: 2)
    #expect(none.isEmpty)
    var many = CueSchedule(cues: Array(repeating: SoundEvent(t: 0.5, name: "tick"), count: 100), duration: 1)
    #expect(many.take(position: 0.5, interval: 0.1, loop: false).count == CueSchedule.maxPerFrame)
    #expect(CueSchedule.playTime(at: 1.25, position: 1, shown: 10) == 10.25)
    #expect(CueSchedule.playTime(at: 0.9, position: 1, shown: 10) == 10, "a cue the frame is past plays with it")
}

@Test func aSurfaceTakingOverSoundingDoesNotTakeACueAgain() {
    // #684: a 1 s loop with a cue at 0.25. The desktop window's frame at
    // 0.2 (10 a second) takes it; the panel opens and its first frame, at
    // 0.21, must not take it again (it would play twice, locally and over
    // OSC). The widget's surfaces share one cursor, each its own schedule.
    let cues = [SoundEvent(t: 0.25, name: "tick")]
    let desk = CueSchedule(cues: cues, duration: 1)
    let panel = CueSchedule(cues: cues, duration: 1)
    let names = { (got: [(SoundEvent, Double)]) in got.map { "\($0.0.name)@\($0.1)" } }

    // Before: each surface with its own cursor, the panel's afresh.
    var deskOwn = desk, panelOwn = panel
    #expect(names(deskOwn.take(position: 0.2, interval: 0.1, loop: true)) == ["tick@0.25"])
    #expect(names(panelOwn.take(position: 0.21, interval: 0.1, loop: true)) == ["tick@0.25"],
            "the duplicate the shared cursor removes")

    var shared = CueCursor()
    var taken: [String] = []
    for u in [0.0, 0.1, 0.2] { taken += names(desk.take(position: u, interval: 0.1, loop: true, cursor: &shared)) }
    #expect(taken == ["tick@0.25"])
    // The panel takes over: nothing at 0.21, and the next round's once.
    for u in [0.21, 0.31, 0.41, 0.91, 1.01, 1.11, 1.21] {
        taken += names(panel.take(position: u, interval: 0.1, loop: true, cursor: &shared))
    }
    #expect(taken == ["tick@0.25", "tick@1.25"])
    // Back to the desktop window (the panel closed), then a frame a little
    // behind the panel's last (a surface at a lower rate): neither retakes.
    #expect(desk.take(position: 1.3, interval: 0.1, loop: true, cursor: &shared).isEmpty)
    var behind = CueCursor()
    #expect(names(desk.take(position: 0.2, interval: 0.1, loop: true, cursor: &behind)) == ["tick@0.25"])
    #expect(panel.take(position: 0.15, interval: 0.15, loop: true, cursor: &behind).isEmpty,
            "a step back of less than an interval goes on from the last reach")
    // A schedule's own cursor and a shared one are the same rule.
    var own = CueSchedule(cues: cues, duration: 1)
    var c = CueCursor()
    for u in stride(from: 0.0, through: 2.0, by: 0.1) {
        #expect(names(own.take(position: u, interval: 0.1, loop: true))
            == names(desk.take(position: u, interval: 0.1, loop: true, cursor: &c)))
    }
    c.reset()
    #expect(c == CueCursor())
}

@Test func cuesParseFromTheMeta() throws {
    let json = #"{"cues": [{"t": 0.5, "name": "thud", "opts": {"Gain": 0.8}}, {"t": 1, "name": "", "opts": {}}, {"name": "x"}]}"#
    let m = try JSONSerialization.jsonObject(with: Data(json.utf8)) as! [String: Any]
    let cues = SoundEvent.parse(list: m["cues"] as! [[String: Any]])
    #expect(cues == [SoundEvent(t: 0.5, name: "thud", opts: ["Gain": 0.8])])
}

@Test func cuesPlayThroughTheMixAtTheirOwnTimesEachRound() throws {
    // A 1 s loop with one cue at 0.25 s, drawn at 10 frames a second from
    // host time 100: the cue plays at 100.25, 101.25 and 102.25, to the
    // sample, rendered offline (nothing is heard).
    let rate = 48000.0
    let out = SoundOut(config: SoundConfig(on: true, volume: 1), files: [:], label: "cues",
                       voice: { _, _, _ in .success([Float](repeating: 0.5, count: 48)) },
                       clock: { ts in (100 + ts.pointee.mSampleTime / rate, true) }, lead: 0)
    let engine = AVAudioEngine()
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
    // Before touching the engine's nodes: no device is opened.
    try engine.enableManualRenderingMode(.offline, format: format, maximumFrameCount: 4096)
    #expect(out.attach(to: engine, rate: rate) == nil)
    try engine.start()
    var s = CueSchedule(cues: [SoundEvent(t: 0.25, name: "tick")], duration: 1)
    var plays: [Double] = []
    for i in 0..<25 {
        let u = Double(i) / 10   // the loop's unwrapped place; shown at 100 + u
        for (cue, at) in s.take(position: u, interval: 0.1, loop: true) {
            plays.append(CueSchedule.playTime(at: at, position: u, shown: 100 + u))
            #expect(cue.name == "tick")
        }
    }
    #expect(plays.map { ($0 * 1000).rounded() } == [100_250, 101_250, 102_250])
    out.play(plays.map { (SoundEvent(t: 0, name: "tick"), $0) })
    out.flush()
    let buffer = AVAudioPCMBuffer(pcmFormat: engine.manualRenderingFormat, frameCapacity: 4096)!
    var onsets: [Int] = []
    var rendered = 0
    while rendered < Int(2.5 * rate) {
        #expect(try engine.renderOffline(4096, to: buffer) == .success)
        let l = buffer.floatChannelData![0]
        for j in 0..<Int(buffer.frameLength) where l[j] != 0 && (j == 0 ? true : l[j - 1] == 0) {
            onsets.append(rendered + j)
        }
        rendered += Int(buffer.frameLength)
    }
    engine.stop()
    #expect(onsets == [12000, 60000, 108000], "at 0.25, 1.25 and 2.25 s from the first sample")
}
