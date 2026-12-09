// A blocking call with a time limit. A Mach or IOKit call that hangs
// cannot be cancelled, so the call runs on a thread of its own and the
// caller stops waiting for it at the limit. Until the late call returns,
// no other starts (threads would pile up behind a wedged service), and
// its answer, when it comes, is thrown away: it is stale by then.
import Foundation

public final class BoundedCall: @unchecked Sendable {
    public enum Outcome<T> {
        /// The call returned within the limit.
        case done(T)
        /// It did not; it is still running and its answer will be dropped.
        case timedOut
        /// A call that timed out earlier has not returned yet: nothing was started.
        case stillRunning
    }

    private let worker: DispatchQueue
    private let lock = NSLock()
    private var running = false

    public init(label: String) {
        worker = DispatchQueue(label: label, qos: .utility)
    }

    /// Whether a call (one that timed out, or one being waited for) has not returned.
    public var busy: Bool {
        lock.lock()
        defer { lock.unlock() }
        return running
    }

    /// Run `work` on the worker thread and wait for it at most `timeout`
    /// seconds. Call it from one thread at a time.
    public func run<T: Sendable>(timeout: Double, _ work: @escaping @Sendable () -> T) -> Outcome<T> {
        lock.lock()
        if running {
            lock.unlock()
            return .stillRunning
        }
        running = true
        lock.unlock()
        let box = Box<T>()
        let done = DispatchSemaphore(value: 0)
        worker.async { [self] in
            let v = work()
            lock.lock()
            box.value = v
            running = false
            lock.unlock()
            done.signal()
        }
        guard done.wait(timeout: .now() + max(0, timeout)) == .success else { return .timedOut }
        lock.lock()
        defer { lock.unlock() }
        // Set before the signal, under the lock.
        return .done(box.value!)
    }

    // Written on the worker and read by the caller, each under `lock`.
    private final class Box<T>: @unchecked Sendable { var value: T? }
}
