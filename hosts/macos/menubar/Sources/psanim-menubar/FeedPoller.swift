// Polls one command or HTTP feed every `every` seconds on a background
// queue, one poll at a time, and hands the value to the main thread.
// Each value carries the time it was read (CACurrentMediaTime, the
// widget's clock), not the time the main thread got it.
import Foundation
import PsanimHostCore
import QuartzCore

final class FeedPoller {
    let signal: String
    let config: FeedConfig
    private let queue: DispatchQueue
    private var timer: DispatchSourceTimer?
    /// On the main thread: the signal's new value, or the poll's error,
    /// the time the poll finished, and the run it belongs to (`run`).
    var onResult: ((String, Result<Double, FeedError>, Double, Int) -> Void)?
    /// Changes at every start and stop: a result from an earlier run (sent
    /// before a `stop`, delivered after) is known by its number and dropped.
    private(set) var run = 0

    init(signal: String, config: FeedConfig, widget: String) {
        self.signal = signal
        self.config = config
        queue = DispatchQueue(label: "psanim.feed.\(widget).\(signal)", qos: .utility)
    }

    /// Start polling now and then every `every` seconds.
    func start() {
        guard timer == nil else { return }
        run += 1
        let r = run
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: config.every, leeway: .milliseconds(Int(config.every * 100)))
        t.setEventHandler { [weak self] in self?.poll(run: r) }
        timer = t
        t.resume()
    }

    /// Stop polling (sleep, screen lock); `start` again resumes with a poll.
    func stop() {
        timer?.cancel()
        timer = nil
        run += 1
    }

    /// On the serial queue: a poll still running when the timer fires
    /// again delays that tick (the timer source coalesces), never overlaps.
    private func poll(run: Int) {
        let r = FeedFetcher.fetch(config)
        let at = CACurrentMediaTime()
        let name = signal
        DispatchQueue.main.async { [weak self] in self?.onResult?(name, r, at, run) }
    }
}

/// Samples a widget's `system` signals that share a rate: one timer and one
/// reading of the counters for all of them, then each signal's value.
/// The reading runs through a `BoundedCall`: one that takes longer than
/// `timeout` fails every signal, and none starts until it returns.
final class SystemPoller {
    let every: Double
    let timeout: Double
    private var group: SystemGroup   // touched on the queue only
    private let queue: DispatchQueue
    private let reader: BoundedCall
    private var timer: DispatchSourceTimer?
    /// On the main thread: each signal's value (or why there is none), the
    /// time the counters were read, and the run it belongs to (`run`).
    var onResult: (([(String, SystemValue)], Double, Int) -> Void)?
    /// Changes at every start and stop, as `FeedPoller.run` does.
    private(set) var run = 0

    init(signals: [(name: String, feed: FeedConfig)], every: Double, widget: String) {
        self.every = every
        // The longest any of the group's feeds allows (default: `every`, at least 1 s).
        timeout = signals.map(\.feed.timeout).max() ?? max(1, every)
        group = SystemGroup(signals: signals)
        let label = "psanim.system.\(widget).\(formatNumber(every))"
        queue = DispatchQueue(label: label, qos: .utility)
        reader = BoundedCall(label: label + ".read")
    }

    func start() {
        guard timer == nil else { return }
        run += 1
        let r = run
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: every, leeway: .milliseconds(Int(every * 100)))
        t.setEventHandler { [weak self] in self?.poll(run: r) }
        timer = t
        t.resume()
    }

    /// Stop (sleep, screen lock). The last sample is forgotten, so the
    /// first rate after `start` is over one interval, not over the pause.
    func stop() {
        timer?.cancel()
        timer = nil
        run += 1
        queue.async { [weak self] in self?.group.reset() }
    }

    private func poll(run: Int) {
        let at = CACurrentMediaTime()
        let metrics = group.metrics
        let r: [(String, SystemValue)]
        switch reader.run(timeout: timeout, { SystemReader.sample(metrics, now: at) }) {
        case .done(let sample):
            r = group.values(sample)
        case .timedOut, .stillRunning:
            r = group.failAll(FeedError("reading the system counters took over \(formatNumber(timeout)) s; waiting for it to return"))
        }
        DispatchQueue.main.async { [weak self] in self?.onResult?(r, at, run) }
    }
}
