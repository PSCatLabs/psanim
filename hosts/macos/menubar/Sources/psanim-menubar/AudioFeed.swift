// The `audio` feed (#176): sound from the default input (the microphone),
// from what the Mac plays (`"source": "output"`, #199, SystemOutput.swift)
// or from a file played through the default output, analyzed into the
// audio contract's signals (docs/audio.md) by PsanimHostCore's
// AudioAnalyzer.
//
// Threads: the audio device's thread copies samples into a SampleQueue
// and returns; a serial queue drains it every 10 ms, analyzes, and hands
// the rows and onsets to the main thread, timed on CACurrentMediaTime's
// clock. The engine is started and stopped on the main thread. The
// waveform banks (#289) are made on the main thread when a frame wants
// them, from the newest stereo frames the SampleQueue keeps.
import AVFoundation
import Darwin
import Foundation
import os
import PsanimHostCore
import QuartzCore

/// Samples from the audio thread to the analysis queue. The audio thread
/// only appends under a short lock; the analysis queue takes everything.
final class SampleQueue: Sendable {
    private struct State {
        var pending: [Float] = []
        /// The stream index of the next sample written.
        var written = 0
        /// The host time (seconds) of the first buffer written since the
        /// last drain, and its stream index.
        var stamp: (index: Int, time: Double)?
        /// The newest stereo frames, for the waveform banks (made by
        /// `reset`, on the main thread, so the audio thread never allocates).
        var tail: WaveTail?
    }

    private let state: OSAllocatedUnfairLock<State>

    init() {
        var s = State()
        s.pending.reserveCapacity(1 << 17)
        state = OSAllocatedUnfairLock(initialState: s)
    }

    /// On the audio thread: `frames` samples of each of the list's buffers,
    /// every channel averaged for the analyzer (an interleaved buffer's
    /// too), and the first two channels kept as they are for the waveform
    /// banks (a mono buffer is both).
    func write(_ list: UnsafeMutableAudioBufferListPointer, frames: Int, time: Double) {
        // The first two channels, each a base pointer and a stride (no
        // array: the audio thread does not allocate).
        var left: (UnsafePointer<Float>, Int)?
        var right: (UnsafePointer<Float>, Int)?
        var n = frames
        for buf in list where right == nil {
            guard let data = buf.mData?.assumingMemoryBound(to: Float.self) else { continue }
            let stride = max(1, Int(buf.mNumberChannels))
            n = min(n, Int(buf.mDataByteSize) / (4 * stride))
            if left == nil {
                left = (UnsafePointer(data), stride)
                if stride > 1 { right = (UnsafePointer(data + 1), stride) }
            } else {
                right = (UnsafePointer(data), stride)
            }
        }
        state.withLockUnchecked { s in
            if s.stamp == nil { s.stamp = (s.written, time) }
            let start = s.pending.count
            s.pending.append(contentsOf: repeatElement(0, count: frames))
            var channels = 0
            for buf in list {
                guard let data = buf.mData?.assumingMemoryBound(to: Float.self) else { continue }
                let stride = max(1, Int(buf.mNumberChannels))
                let m = min(frames, Int(buf.mDataByteSize) / (4 * stride))
                for c in 0..<stride {
                    for i in 0..<m { s.pending[start + i] += data[i * stride + c] }
                }
                channels += stride
            }
            if channels > 1 {
                let k = 1 / Float(channels)
                for i in start..<(start + frames) { s.pending[i] *= k }
            }
            if let (l, ls) = left {
                let (r, rs) = right ?? (l, ls)
                s.tail?.append(l: l, lStride: ls, r: r, rStride: rs, count: n)
            }
            s.written += frames
        }
    }

    /// On the main thread: the newest stereo frames, oldest first, once
    /// any have come since the last reset.
    func waveHistory() -> (left: [Float], right: [Float])? {
        state.withLockUnchecked { s in
            guard let t = s.tail, t.written > 0 else { return nil }
            return t.history()
        }
    }

    /// On the analysis queue: the samples since the last drain, and the
    /// stamp of the first buffer among them.
    func drain() -> (samples: [Float], stamp: (index: Int, time: Double)?) {
        state.withLockUnchecked { s in
            let out = (s.pending, s.stamp)
            s.pending.removeAll(keepingCapacity: true)
            s.stamp = nil
            return out
        }
    }

    /// A new stream: indices start at 0 again, and the waveform history
    /// is `waveFrames` long and empty.
    func reset(waveFrames: Int) {
        let tail = WaveTail(frames: waveFrames)
        state.withLockUnchecked { s in
            s.pending.removeAll(keepingCapacity: true)
            s.written = 0
            s.stamp = nil
            s.tail = tail
        }
    }
}

/// A file's samples, left and right (a mono file's are one array), and
/// where playback is, touched by the audio thread while the engine runs
/// and by the main thread only while it is stopped.
final class FilePlayer: @unchecked Sendable {
    let left: [Float]
    let right: [Float]
    let loop: Bool
    var position = 0

    init(left: [Float], right: [Float], loop: Bool) {
        self.left = left
        self.right = right.count == left.count ? right : left
        self.loop = loop
    }

    var count: Int { left.count }

    /// Fill `outL` and `outR` with the next `frames` frames: the file,
    /// round again when it loops, else silence after its end.
    func fill(_ outL: UnsafeMutablePointer<Float>, _ outR: UnsafeMutablePointer<Float>, frames: Int) {
        var i = 0
        while i < frames {
            if position >= count {
                if loop && count > 0 {
                    position = 0
                } else {
                    outL.advanced(by: i).update(repeating: 0, count: frames - i)
                    outR.advanced(by: i).update(repeating: 0, count: frames - i)
                    return
                }
            }
            let n = min(frames - i, count - position)
            left.withUnsafeBufferPointer { src in
                outL.advanced(by: i).update(from: src.baseAddress!.advanced(by: position), count: n)
            }
            right.withUnsafeBufferPointer { src in
                outR.advanced(by: i).update(from: src.baseAddress!.advanced(by: position), count: n)
            }
            position += n
            i += n
        }
    }
}

/// Host time (mach ticks) to seconds, on CACurrentMediaTime's clock.
private let ticksToSeconds: Double = {
    var tb = mach_timebase_info_data_t()
    mach_timebase_info(&tb)
    return Double(tb.numer) / Double(tb.denom) / 1e9
}()

func seconds(_ ts: UnsafePointer<AudioTimeStamp>) -> Double {
    let s = ts.pointee
    if s.mFlags.contains(.hostTimeValid) { return Double(s.mHostTime) * ticksToSeconds }
    return CACurrentMediaTime()
}

final class AudioFeed {
    /// The prefix: the feed's name in the config (`audio`).
    let name: String
    let config: FeedConfig
    let fileURL: URL?
    /// On the main thread: rows (time on CACurrentMediaTime's clock, level,
    /// bands) and onset times.
    var onReadings: (([(t: Double, level: Double, bands: [Double])], [Double]) -> Void)?
    /// On the main thread: why the feed is not running (no permission, no
    /// device, an unreadable file), or nil once it runs.
    var onStatus: ((String?) -> Void)?

    private let queue: DispatchQueue
    private let samples = SampleQueue()
    private var engine: AVAudioEngine?
    /// The system output's tap (a SystemOutputTap, macOS 14.2 and later).
    private var outputTap: AnyObject?
    private var timer: DispatchSourceTimer?
    private var player: FilePlayer?
    private var running = false
    private var wanted = false
    private var observer: NSObjectProtocol?
    // On the queue only.
    private var analyzer: AudioAnalyzer?
    private var clock: AudioClock?
    private var lastRowTime: Double?
    /// The system output's no-permission hint (#677): exact zeros since
    /// the tap started (SilenceWatch). On the queue only; nil for the
    /// microphone and a file (a file that ended is exact zeros too).
    private var silence: SilenceWatch?
    /// The stream a hint belongs to: one made by an earlier stream (a
    /// device change restarted the tap) is dropped. `streamID` on the main
    /// thread, `queueStreamID` on the queue.
    private var streamID = 0
    private var queueStreamID = 0
    /// On the main thread: the system output has been exactly silent since
    /// it started, and the hint is shown (for `--stats`).
    private(set) var silentHint = false

    /// The system output's tap leaves this process out (a widget here plays sounds).
    private let excludeSelf: Bool

    init(name: String, config: FeedConfig, fileURL: URL?, widget: String, excludeSelf: Bool = false) {
        self.excludeSelf = excludeSelf
        self.name = name
        self.config = config
        self.fileURL = fileURL
        queue = DispatchQueue(label: "psanim.audio.\(widget).\(name)", qos: .userInitiated)
    }

    /// Start (or resume, after sleep): a file is read once, the microphone
    /// asks for permission the first time.
    func start() {
        wanted = true
        guard !running else { return }
        if let url = fileURL {
            if player != nil { startEngine(); return }
            guard !loading else { return }
            loading = true
            let loop = config.loop
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                let r = Result { try AudioFile.readChannels(url) }
                DispatchQueue.main.async {
                    guard let self else { return }
                    self.loading = false
                    switch r {
                    case .success(let (l, r, rate)):
                        self.fileRate = rate
                        self.player = FilePlayer(left: l, right: r, loop: loop)
                        if self.wanted { self.startEngine() }
                    case .failure(let e):
                        self.onStatus?("cannot read \(url.path): \(e.localizedDescription)")
                    }
                }
            }
            return
        }
        // System output: there is no public call to ask or check first;
        // without permission the tap gives exact zeros (SystemOutput.swift).
        if config.source == .output { startEngine(); return }
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized:
            startEngine()
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
                DispatchQueue.main.async {
                    guard let self else { return }
                    if granted { if self.wanted { self.startEngine() } } else { self.onStatus?(Self.denied) }
                }
            }
        default:
            onStatus?(Self.denied)
        }
    }

    static let denied = "microphone access is off: System Settings > Privacy & Security > Microphone, for the app that started psanim-menubar"

    /// The system output tap without permission gives exact zeros and no
    /// error (#466); an allowed tap with nothing playing is expected to as
    /// well (not seen). The setting first: the panel wraps it.
    static let silentOutput = "system output exactly silent since it started: allow System Audio Recording (System Settings > Privacy & Security > Screen & System Audio Recording > System Audio Recording Only) for psanim-menubar.app or the app that started psanim-menubar, then reopen it; or nothing is playing"

    private var fileRate = 48_000.0
    /// The running stream's rate, for the waveform banks.
    private var waveRate = 48_000.0

    /// On the main thread: the waveform banks of the newest sound, or nil
    /// before any has come. Cheap enough for every frame (docs/audio.md;
    /// hosts/macos/README.md, "Measured cost").
    func wave() -> AudioWaveBanks? {
        guard let h = samples.waveHistory() else { return nil }
        return AudioWave.banks(left: h.left[...], right: h.right[...], rate: waveRate)
    }
    private var loading = false
    private var retryPending = false

    /// Start the engine; if it cannot start (no device, a device going
    /// away), say why and try again every 3 s while the feed is wanted.
    private func startEngine() {
        guard wanted, !running else { return }
        guard let why = startEngineOnce() else { return }
        onStatus?(why)
        guard !retryPending else { return }
        retryPending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            guard let self else { return }
            self.retryPending = false
            self.startEngine()
        }
    }

    /// Nil once the engine runs, else why it does not.
    private func startEngineOnce() -> String? {
        if fileURL == nil && config.source == .output { return startOutputTap() }
        let engine = AVAudioEngine()
        let sink = samples
        let rate: Double
        if let player {
            rate = fileRate
            // Stereo, deinterleaved: one buffer a channel.
            guard let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2) else {
                return "no audio format at \(formatNumber(rate)) Hz"
            }
            let source = AVAudioSourceNode(format: format) { _, ts, frames, list -> OSStatus in
                let abl = UnsafeMutableAudioBufferListPointer(list)
                guard let outL = abl.first?.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
                let outR = abl.count > 1 ? abl[1].mData?.assumingMemoryBound(to: Float.self) ?? outL : outL
                player.fill(outL, outR, frames: Int(frames))
                sink.write(abl, frames: Int(frames), time: seconds(ts))
                return noErr
            }
            engine.attach(source)
            engine.connect(source, to: engine.mainMixerNode, format: format)
            engine.mainMixerNode.outputVolume = config.play ? 1 : 0
        } else {
            let input = engine.inputNode
            rate = input.outputFormat(forBus: 0).sampleRate
            guard rate > 0 else { return "no audio input device" }
            let node = AVAudioSinkNode { ts, frames, list -> OSStatus in
                sink.write(UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: list)),
                           frames: Int(frames), time: seconds(ts))
                return noErr
            }
            engine.attach(node)
            engine.connect(input, to: node, format: nil)
        }
        prepareStream(rate: rate)
        engine.prepare()
        do {
            try engine.start()
        } catch {
            return "the audio engine did not start: \(error.localizedDescription)"
        }
        self.engine = engine
        running = true
        onStatus?(nil)
        // A device change (another input chosen, headphones in) stops the
        // engine: start again on the new device.
        observer = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main
        ) { [weak self] _ in
            guard let self, self.wanted else { return }
            self.halt()
            self.startEngine()
        }
        startAnalysis()
        return nil
    }

    /// A new stream at `rate`: empty sample history, a new analyzer, and a
    /// clock that carries on after the last row.
    private func prepareStream(rate: Double) {
        samples.reset(waveFrames: AudioWave.historyFrames(rate: rate))
        waveRate = rate
        let bands = config.bands
        streamID += 1
        silentHint = false
        let id = streamID
        let watch = fileURL == nil && config.source == .output
        queue.async { [weak self] in
            guard let self else { return }
            self.queueStreamID = id
            // A sound heard in an earlier stream stays heard: the
            // permission does not change with the device.
            if watch {
                if self.silence == nil { self.silence = SilenceWatch(rate: rate) } else { self.silence!.reset(rate: rate) }
            }
            self.analyzer = AudioAnalyzer(rate: rate, bands: bands)
            var c = AudioClock(rate: rate)
            if let last = self.lastRowTime { c.continueAfter(last) }
            self.clock = c
        }
    }

    /// The system output, through a process tap; nil once it runs.
    private func startOutputTap() -> String? {
        guard #available(macOS 14.2, *) else {
            return "system output needs macOS 14.2 or later; a loopback device as the input is the alternative (hosts/macos/README.md)"
        }
        let tap = SystemOutputTap(excludeSelf: excludeSelf)
        let why = tap.start(sink: samples, prepare: { [weak self] rate in self?.prepareStream(rate: rate) },
                            onDeviceChange: { [weak self] in
                                // Another output chosen, headphones in: the
                                // aggregate is clocked by the old one. After
                                // the listener returns, since halt removes it.
                                DispatchQueue.main.async {
                                    guard let self, self.wanted else { return }
                                    self.halt()
                                    self.startEngine()
                                }
                            })
        if let why { return why }
        outputTap = tap
        running = true
        onStatus?(nil)
        startAnalysis()
        return nil
    }

    /// Analyze every 10 ms on the queue while the stream runs.
    private func startAnalysis() {
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now() + .milliseconds(10), repeating: .milliseconds(10), leeway: .milliseconds(2))
        t.setEventHandler { [weak self] in self?.analyze() }
        timer = t
        t.resume()
    }

    /// On the queue: analyze what came, and hand it to the main thread.
    private func analyze() {
        guard analyzer != nil, clock != nil else { return }
        let d = samples.drain()
        guard !d.samples.isEmpty else { return }
        if silence != nil, let change = silence!.push(d.samples) {
            let id = queueStreamID
            DispatchQueue.main.async { [weak self] in
                guard let self, self.running, self.streamID == id else { return }
                self.silentHint = change == .silent
                self.onStatus?(change == .silent ? Self.silentOutput : nil)
            }
        }
        if let s = d.stamp { clock!.buffer(at: s.index, time: s.time) }
        // In place: a copy of the analyzer would copy its buffer each time.
        let out = analyzer!.push(d.samples)
        let rows = out.rows.map { (t: clock!.rowTime(of: $0.centre), level: $0.level, bands: $0.bands) }
        let onsets = out.onsets.map { clock!.time(of: $0) }
        if let last = rows.last?.t { lastRowTime = last }
        guard !rows.isEmpty || !onsets.isEmpty else { return }
        DispatchQueue.main.async { [weak self] in self?.onReadings?(rows, onsets) }
    }

    private func halt() {
        if let o = observer { NotificationCenter.default.removeObserver(o) }
        observer = nil
        engine?.stop()
        engine = nil
        if #available(macOS 14.2, *) { (outputTap as? SystemOutputTap)?.stop() }
        outputTap = nil
        timer?.cancel()
        timer = nil
        running = false
        silentHint = false
    }

    /// Stop (sleep, screen lock, quit). A file resumes where it stopped.
    func stop() {
        wanted = false
        halt()
    }
}
