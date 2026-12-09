// Recorded signals: each reading kept with its time, so a movie can read
// the recent past (`signalago`, `signalseries`, `signalbetween`) and a
// movie loaded later (the panel, a reload) is given it too.

/// The readings of a widget's recorded signals, on the widget's clock
/// (seconds since it opened), the newest `perSignal` of each.
public struct SignalLog {
    public struct Reading: Equatable, Sendable {
        /// Increases by one per reading, so a movie knows which it has.
        public var seq: Int
        public var name: String
        public var t: Double
        public var value: Double
    }

    public let perSignal: Int
    public private(set) var readings: [Reading] = []
    public private(set) var lastSeq = 0
    /// The time of the newest reading, for the `sampletime` signal.
    public private(set) var latestTime: Double?
    /// Where the readings after the last gap (`markGap`) start, for the
    /// `samplestart` signal: the latest of each signal's first reading
    /// after it, among the signals that have read since, so no signal that
    /// has resumed is joined across the gap. nil until a gap has been
    /// marked and a reading has come.
    public private(set) var continuousSince: Double?
    private var gapAt: Double?
    /// Each signal's first reading after the gap at `gapAt`.
    private var resumed: [String: Double] = [:]
    private var counts: [String: Int] = [:]

    public init(perSignal: Int = 300) { self.perSignal = max(1, perSignal) }

    /// How many readings it keeps at most.
    public var capacity: Int { perSignal * max(1, counts.count) }

    public mutating func append(_ name: String, t: Double, value: Double) {
        lastSeq += 1
        readings.append(Reading(seq: lastSeq, name: name, t: t, value: value))
        counts[name, default: 0] += 1
        latestTime = max(latestTime ?? t, t)
        if let g = gapAt, t >= g, resumed[name] == nil {
            resumed[name] = t
            continuousSince = resumed.values.max()
        }
        // Dropped in batches, so an append is cheap on average.
        if readings.count >= 2 * capacity { compact() }
    }

    /// The feeds stopped at `t` (sleep, a screen lock): each signal's next
    /// reading at or after `t` starts its continuous run, and a movie
    /// should not draw a line from the readings before it. A reading
    /// stamped before `t` (sampled before the stop, delivered after) does
    /// not end the gap. A second stop before any reading keeps the first.
    public mutating func markGap(at t: Double) {
        if gapAt == nil || !resumed.isEmpty {
            gapAt = t
            resumed = [:]
        }
    }

    /// Where the readings a movie may join start: the first reading after
    /// the last gap, or 0 (the widget's start) when there has been none.
    public var samplesStart: Double { continuousSince ?? 0 }

    /// Keep the newest `perSignal` readings of each signal.
    private mutating func compact() {
        var left = counts.mapValues { min($0, perSignal) }
        var keep: [Reading] = []
        keep.reserveCapacity(capacity)
        for r in readings.reversed() where left[r.name, default: 0] > 0 {
            left[r.name]! -= 1
            keep.append(r)
        }
        readings = keep.reversed()
        counts = counts.mapValues { min($0, perSignal) }
    }

    /// The readings it keeps, oldest first: each signal's newest `perSignal`.
    public var window: [Reading] {
        var copy = self
        copy.compact()
        return copy.readings
    }

    /// The readings after `seq` (all of them for nil), oldest first.
    public func readings(after seq: Int?) -> [Reading] {
        guard let seq else { return window }
        // Sequence numbers increase along the array: search for the first newer one.
        var lo = 0, hi = readings.count
        while lo < hi {
            let mid = (lo + hi) / 2
            if readings[mid].seq <= seq { lo = mid + 1 } else { hi = mid }
        }
        return Array(readings[lo...])
    }
}

/// Which readings one movie handle has been given. A new handle (a load,
/// a reload) starts with a fresh cursor and is given the whole window.
public struct RecordCursor: Equatable {
    public private(set) var through: Int?
    /// Readings given since the movie's tracks were last seeded.
    public private(set) var sinceSeed = 0

    public init() {}

    /// The readings to record in the movie now. Usually those newer than
    /// the last given. The engine keeps up to 100,000 readings a signal, so
    /// once `reseedFactor` times the log's capacity have been given since
    /// the last seeding, the whole window is given again: a reading earlier
    /// than a track's newest starts that track afresh (`Signals::record`),
    /// so the movie's tracks shrink back to the log's window.
    public mutating func take(from log: SignalLog, reseedFactor: Int = 10) -> [SignalLog.Reading] {
        let seed = through == nil || sinceSeed >= reseedFactor * log.capacity
        let out = seed ? log.window : log.readings(after: through)
        if seed { sinceSeed = out.count } else { sinceSeed += out.count }
        if !out.isEmpty || seed { through = log.lastSeq }
        return out
    }
}
