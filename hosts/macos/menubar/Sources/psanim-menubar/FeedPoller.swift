// Polls one command or HTTP feed every `every` seconds on a background
// queue, one poll at a time, and hands the value to the main thread.
import Foundation
import PsanimHostCore

final class FeedPoller {
    let signal: String
    let config: FeedConfig
    private let queue: DispatchQueue
    private var timer: DispatchSourceTimer?
    private var polling = false   // touched on `queue` only
    /// On the main thread: the signal's new value, or the poll's error.
    var onResult: ((String, Result<Double, FeedError>) -> Void)?

    init(signal: String, config: FeedConfig, widget: String) {
        self.signal = signal
        self.config = config
        queue = DispatchQueue(label: "psanim.feed.\(widget).\(signal)", qos: .utility)
    }

    /// Start polling now and then every `every` seconds.
    func start() {
        guard timer == nil else { return }
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now(), repeating: config.every, leeway: .milliseconds(Int(config.every * 100)))
        t.setEventHandler { [weak self] in self?.poll() }
        timer = t
        t.resume()
    }

    /// Stop polling (sleep, screen lock); `start` again resumes with a poll.
    func stop() {
        timer?.cancel()
        timer = nil
    }

    private func poll() {
        if polling { return }   // the last poll is still running: skip this one
        polling = true
        let r = FeedFetcher.fetch(config)
        polling = false
        let name = signal
        DispatchQueue.main.async { [weak self] in self?.onResult?(name, r) }
    }
}
