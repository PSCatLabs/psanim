// The system output feed without permission (#677). Without System Audio
// Recording permission a Core Audio process tap still runs and delivers
// buffers, about 100 rows a second, but every sample is exactly zero, and
// macOS gives no error and no public call to check (#466, the owner's
// run). A tap that is allowed and hears nothing playing is expected to be
// exact zeros too (not seen: the owner saw the bars come to rest), so the
// two cannot be told apart from the samples: this only says
// "exactly silent since it started", and stops watching once the tap has
// delivered one sample that is not zero, which shows it is allowed.
//
// Counted in samples, not on a clock, so a test can feed it zeros.

public struct SilenceWatch: Sendable {
    public enum Change: Equatable, Sendable {
        /// Exactly silent for `threshold` samples since the stream started,
        /// and never a sound before.
        case silent
        /// The first sound after `silent` was reported.
        case sound
    }

    /// The samples of exact zeros before `silent`.
    public private(set) var threshold: Int
    /// The seconds of exact zeros before `silent`.
    public let seconds: Double
    /// Exact zeros in a row in this stream.
    public private(set) var zeros = 0
    /// A sample that was not zero came (in any stream): the tap is allowed,
    /// and silence from now on is only silence.
    public private(set) var heard = false
    /// `silent` was reported and no sound has come since.
    public private(set) var reported = false

    /// `seconds` of exact zeros at `rate` samples a second.
    public init(rate: Double, seconds: Double = 5) {
        self.seconds = seconds
        threshold = max(1, Int((rate * seconds).rounded()))
    }

    /// The samples that came, in order; a change to report, if any.
    public mutating func push<C: Collection>(_ samples: C) -> Change? where C.Element == Float {
        if heard { return nil }
        if samples.allSatisfy({ $0 == 0 }) {
            zeros += samples.count
            if !reported && zeros >= threshold {
                reported = true
                return .silent
            }
            return nil
        }
        heard = true
        zeros = 0
        if reported {
            reported = false
            return .sound
        }
        return nil
    }

    /// A new stream at `rate` (a device change restarts the tap, and the
    /// feed clears its status): count again. A sound heard before stays heard.
    public mutating func reset(rate: Double) {
        threshold = max(1, Int((rate * seconds).rounded()))
        zeros = 0
        reported = false
    }
}
