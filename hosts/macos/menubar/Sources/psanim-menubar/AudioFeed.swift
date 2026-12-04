// The `audio` feed (#176): sound from the default input (the microphone)
// or from a file played through the default output, analyzed into the
// audio contract's signals (docs/audio.md) by PsanimHostCore's
// AudioAnalyzer.
//
// Threads: the audio device's thread copies samples into a SampleQueue
// and returns; a serial queue drains it every 10 ms, analyzes, and hands
// the rows and onsets to the main thread, timed on CACurrentMediaTime's
// clock. The engine is started and stopped on the main thread.
import AVFoundation
import Darwin
import Foundation
import PsanimHostCore
import QuartzCore

/// Samples from the audio thread to the analysis queue. The audio thread
/// only appends under a short lock; the analysis queue takes everything.
final class SampleQueue: @unchecked Sendable {
    private var lock = os_unfair_lock()
    private var pending: [Float] = []
    /// The stream index of the next sample written.
    private var written = 0
    /// The host time (seconds) of the first buffer written since the last
    /// drain, and its stream index.
    private var stamp: (index: Int, time: Double)?

    init() { pending.reserveCapacity(1 << 17) }

    /// On the audio thread: `frames` samples of each of the list's buffers
    /// (channels, averaged; an interleaved buffer's channels too).
    func write(_ list: UnsafeMutableAudioBufferListPointer, frames: Int, time: Double) {
        os_unfair_lock_lock(&lock)
        defer { os_unfair_lock_unlock(&lock) }
        if stamp == nil { stamp = (written, time) }
        let start = pending.count
        pending.append(contentsOf: repeatElement(0, count: frames))
        var channels = 0
        for buf in list {
            guard let data = buf.mData?.assumingMemoryBound(to: Float.self) else { continue }
            let stride = max(1, Int(buf.mNumberChannels))
            let n = min(frames, Int(buf.mDataByteSize) / (4 * stride))
            for c in 0..<stride {
                for i in 0..<n { pending[start + i] += data[i * stride + c] }
            }
            channels += stride
        }
        if channels > 1 {
            let k = 1 / Float(channels)
            for i in start..<(start + frames) { pending[i] *= k }
        }
        written += frames
    }

    /// On the analysis queue: the samples since the last drain, the stream
    /// index of the first, and the stamp of the first buffer among them.
    func drain() -> (samples: [Float], start: Int, stamp: (index: Int, time: Double)?) {
        os_unfair_lock_lock(&lock)
        defer { os_unfair_lock_unlock(&lock) }
        let out = pending
        let start = written - pending.count
        let s = stamp
        pending.removeAll(keepingCapacity: true)
        stamp = nil
        return (out, start, s)
    }

    /// A new stream: indices start at 0 again.
    func reset() {
        os_unfair_lock_lock(&lock)
        defer { os_unfair_lock_unlock(&lock) }
        pending.removeAll(keepingCapacity: true)
        written = 0
        stamp = nil
    }
}

/// A file's samples and where playback is, touched by the audio thread
/// while the engine runs and by the main thread only while it is stopped.
final class FilePlayer: @unchecked Sendable {
    let samples: [Float]
    let loop: Bool
    var position = 0

    init(samples: [Float], loop: Bool) {
        self.samples = samples
        self.loop = loop
    }

    /// Fill `out` with the next `frames` samples: the file, round again
    /// when it loops, else silence after its end.
    func fill(_ out: UnsafeMutablePointer<Float>, frames: Int) {
        var i = 0
        while i < frames {
            if position >= samples.count {
                if loop && !samples.isEmpty {
                    position = 0
                } else {
                    out.advanced(by: i).update(repeating: 0, count: frames - i)
                    return
                }
            }
            let n = min(frames - i, samples.count - position)
            samples.withUnsafeBufferPointer { src in
                out.advanced(by: i).update(from: src.baseAddress!.advanced(by: position), count: n)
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

private func seconds(_ ts: UnsafePointer<AudioTimeStamp>) -> Double {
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
    private var timer: DispatchSourceTimer?
    private var player: FilePlayer?
    private var running = false
    private var wanted = false
    private var observer: NSObjectProtocol?
    // On the queue only.
    private var analyzer: AudioAnalyzer?
    private var clock: AudioClock?
    private var lastRowTime: Double?

    init(name: String, config: FeedConfig, fileURL: URL?, widget: String) {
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
            let loop = config.loop
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                let r = Result { try AudioFile.read(url) }
                DispatchQueue.main.async {
                    guard let self else { return }
                    switch r {
                    case .success(let (s, rate)):
                        self.fileRate = rate
                        self.player = FilePlayer(samples: s, loop: loop)
                        if self.wanted { self.startEngine() }
                    case .failure(let e):
                        self.onStatus?("cannot read \(url.path): \(e.localizedDescription)")
                    }
                }
            }
            return
        }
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

    private var fileRate = 48_000.0

    private func startEngine() {
        guard wanted, !running else { return }
        let engine = AVAudioEngine()
        let sink = samples
        let rate: Double
        if let player {
            rate = fileRate
            guard let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1) else {
                onStatus?("no audio format at \(formatNumber(rate)) Hz")
                return
            }
            let source = AVAudioSourceNode(format: format) { _, ts, frames, list -> OSStatus in
                let abl = UnsafeMutableAudioBufferListPointer(list)
                guard let out = abl.first?.mData?.assumingMemoryBound(to: Float.self) else { return noErr }
                player.fill(out, frames: Int(frames))
                sink.write(abl, frames: Int(frames), time: seconds(ts))
                return noErr
            }
            engine.attach(source)
            engine.connect(source, to: engine.mainMixerNode, format: format)
            engine.mainMixerNode.outputVolume = config.play ? 1 : 0
        } else {
            let input = engine.inputNode
            rate = input.outputFormat(forBus: 0).sampleRate
            guard rate > 0 else {
                onStatus?("no audio input device")
                return
            }
            let node = AVAudioSinkNode { ts, frames, list -> OSStatus in
                sink.write(UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: list)),
                           frames: Int(frames), time: seconds(ts))
                return noErr
            }
            engine.attach(node)
            engine.connect(input, to: node, format: nil)
        }
        samples.reset()
        let bands = config.bands
        queue.async { [weak self] in
            self?.analyzer = AudioAnalyzer(rate: rate, bands: bands)
            var c = AudioClock(rate: rate)
            if let last = self?.lastRowTime { c.continueAfter(last) }
            self?.clock = c
        }
        engine.prepare()
        do {
            try engine.start()
        } catch {
            onStatus?("the audio engine did not start: \(error.localizedDescription)")
            return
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
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now() + .milliseconds(10), repeating: .milliseconds(10), leeway: .milliseconds(2))
        t.setEventHandler { [weak self] in self?.analyze() }
        timer = t
        t.resume()
    }

    /// On the queue: analyze what came, and hand it to the main thread.
    private func analyze() {
        guard var a = analyzer, var c = clock else { return }
        let d = samples.drain()
        guard !d.samples.isEmpty else { return }
        if let s = d.stamp { c.buffer(at: s.index, time: s.time) }
        let out = a.push(d.samples)
        let rows = out.rows.map { (t: c.rowTime(of: $0.centre), level: $0.level, bands: $0.bands) }
        let onsets = out.onsets.map { c.time(of: $0) }
        analyzer = a
        clock = c
        if let last = rows.last?.t { lastRowTime = last }
        guard !rows.isEmpty || !onsets.isEmpty else { return }
        DispatchQueue.main.async { [weak self] in self?.onReadings?(rows, onsets) }
    }

    private func halt() {
        if let o = observer { NotificationCenter.default.removeObserver(o) }
        observer = nil
        engine?.stop()
        engine = nil
        timer?.cancel()
        timer = nil
        running = false
    }

    /// Stop (sleep, screen lock, quit). A file resumes where it stopped.
    func stop() {
        wanted = false
        halt()
    }
}
