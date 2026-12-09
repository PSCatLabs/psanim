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

/// Tails a `file` feed's JSON-lines file every `every` seconds on a
/// background queue and hands each poll's new lines to the main thread,
/// with the wall-clock and widget-clock times of the read, so the lines'
/// wall-clock times can be put on the widget's clock. The position read
/// to moves on only when the main thread takes the lines (`commit`): lines
/// from a poll that is dropped (a stop came before they were delivered) or
/// a read that timed out are read again, never lost. No poll starts while
/// one's lines wait for the main thread, so none is read twice. A replay
/// reads the whole file once, at the first poll.
final class FilePoller {
    let signal: String
    let config: FeedConfig
    let path: String
    private let queue: DispatchQueue
    private let reader: BoundedCall
    private var timer: DispatchSourceTimer?
    private let lock = NSLock()
    // Under `lock`: where the next read starts, whether a poll's lines
    // wait for the main thread, and whether the replay has been read.
    private var position: TailPosition?
    private var waiting = false
    private var replayRead = false
    /// On the main thread: the poll's lines (or why there are none), the
    /// wall-clock time (seconds since 1970) and CACurrentMediaTime of the
    /// read, and the run it belongs to (`run`). Call `commit` to keep them.
    var onResult: ((Result<[String], FeedError>, Double, Double, Int) -> Void)?
    /// Changes at every start and stop, as `FeedPoller.run` does.
    private(set) var run = 0
    private var pendingNext: TailPosition??

    init(signal: String, config: FeedConfig, path: String, widget: String) {
        self.signal = signal
        self.config = config
        self.path = path
        let label = "psanim.file.\(widget).\(signal)"
        queue = DispatchQueue(label: label, qos: .utility)
        reader = BoundedCall(label: label + ".read")
    }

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

    func stop() {
        timer?.cancel()
        timer = nil
        run += 1
    }

    /// On the main thread, for the result just delivered: keep its lines
    /// (move the position past them) or not (read them again).
    func finish(keep: Bool) {
        lock.lock()
        if keep, let next = pendingNext {
            if config.replay { replayRead = true } else { position = next }
        }
        pendingNext = nil
        waiting = false
        lock.unlock()
    }

    private func poll(run: Int) {
        lock.lock()
        if waiting {
            lock.unlock()
            return
        }
        let from = position
        let replay = config.replay
        let done = replayRead
        lock.unlock()
        let path = self.path
        let timeout = config.timeout
        let result: Result<[String], FeedError>
        var next: TailPosition??
        if replay && done {
            result = .success([])
            next = .some(nil)
        } else {
            switch reader.run(timeout: timeout, { () -> Result<([String], TailPosition?), FeedError> in
                if replay { return LineTail.readAll(path).map { ($0, nil) } }
                return LineTail.read(path, after: from).map { ($0.lines, $0.next) }
            }) {
            case .done(.success(let r)):
                result = .success(r.0)
                next = .some(r.1)
            case .done(.failure(let e)):
                result = .failure(e)
            case .timedOut, .stillRunning:
                result = .failure(FeedError("reading \(path) took over \(formatNumber(timeout)) s; waiting for it to return"))
            }
        }
        let wall = Date().timeIntervalSince1970
        let at = CACurrentMediaTime()
        lock.lock()
        waiting = true
        pendingNext = next
        lock.unlock()
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.onResult?(result, wall, at, run)
        }
    }
}
