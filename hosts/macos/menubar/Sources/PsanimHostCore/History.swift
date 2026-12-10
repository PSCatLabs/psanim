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
    /// Each signal's newest reading before the gap at `gapAt`.
    private var stopped: [String: Double] = [:]
    /// The gaps before the one at `gapAt`, oldest first, each with the
    /// time of its stop. A signal that was silent across one and first
    /// reads after it later (after a later stop, or delivered late) still
    /// widens it (#511).
    private var earlier: [(stop: Double, gap: Gap)] = []

    /// A gap in the readings: `before` is the last reading before it and
    /// `after` the first after it, so a movie may join readings up to
    /// `before` and from `after` on, but not across.
    public struct Gap: Equatable, Sendable {
        public var before: Double
        public var after: Double
    }

    /// How many gaps `gaps` keeps: two locks a minute apart are still in a
    /// minute's window, and a 300-reading window rarely holds more.
    public static let maxGaps = 4
    private var counts: [String: Int] = [:]

    public init(perSignal: Int = 300) { self.perSignal = max(1, perSignal) }

    /// How many readings it keeps at most.
    public var capacity: Int { perSignal * max(1, counts.count) }

    public mutating func append(_ name: String, t: Double, value: Double) {
        lastSeq += 1
        readings.append(Reading(seq: lastSeq, name: name, t: t, value: value))
        counts[name, default: 0] += 1
        latestTime = max(latestTime ?? t, t)
        if let g = gapAt {
            if t < g {
                // Sampled before the stop, delivered after it.
                if let s = stopped[name], s < t { widenEarlier(silentFrom: s, until: t) }
                stopped[name] = max(stopped[name] ?? t, t)
            } else if resumed[name] == nil {
                resumed[name] = t
                continuousSince = resumed.values.max()
                if let s = stopped[name] { widenEarlier(silentFrom: s, until: t) }
            }
        }
        // Dropped in batches, so an append is cheap on average.
        if readings.count >= 2 * capacity { compact() }
    }

    /// A signal read at `s` and next at `t`: each earlier gap whose stop
    /// falls between them is one it was silent across, so the gap starts
    /// no later than `s` and ends no earlier than `t`, as `currentGap`
    /// does for the signals that have resumed (#511).
    private mutating func widenEarlier(silentFrom s: Double, until t: Double) {
        for i in earlier.indices where earlier[i].stop > s && earlier[i].stop <= t {
            earlier[i].gap.before = min(earlier[i].gap.before, s)
            earlier[i].gap.after = max(earlier[i].gap.after, t)
        }
    }

    /// The feeds stopped at `t` (sleep, a screen lock): each signal's next
    /// reading at or after `t` starts its continuous run, and a movie
    /// should not draw a line from the readings before it. A reading
    /// stamped before `t` (sampled before the stop, delivered after) does
    /// not end the gap. A second stop before any reading keeps the first.
    public mutating func markGap(at t: Double) {
        if gapAt == nil || !resumed.isEmpty {
            if let g = currentGap, let stop = gapAt {
                earlier = Array((earlier + [(stop, g)]).suffix(Self.maxGaps - 1))
            }
            gapAt = t
            resumed = [:]
            stopped = [:]
            for r in readings where r.t < t { stopped[r.name] = max(stopped[r.name] ?? r.t, r.t) }
        }
    }

    /// The last gap, once a signal has read after it. Its `before` is the
    /// earliest of the resumed signals' last readings before it, as
    /// `continuousSince` is the latest of their first after it, so no
    /// signal is joined across it; 0 when none of them read before it.
    private var currentGap: Gap? {
        guard let after = continuousSince, !resumed.isEmpty else { return nil }
        let before = resumed.keys.compactMap { stopped[$0] }.min() ?? 0
        return Gap(before: min(before, after), after: after)
    }

    /// The gaps in the readings, oldest first, the newest `maxGaps`: for
    /// the `samplegap` bank, so a movie draws the readings either side of
    /// each as their own lines.
    public var gaps: [Gap] {
        let old = earlier.map(\.gap)
        if let g = currentGap { return old + [g] }
        return old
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

/// The gaps as a movie reads them: `samplegaps`, how many, and the bank
/// `samplegap`, each gap's last reading before it and first after it,
/// oldest first (`samplegap.0` the first gap's before, `samplegap.1` its
/// after, ...), at their movie times. `samplegaps` is 0 when there has
/// been none.
public enum SampleGaps {
    public static func signals(_ log: SignalLog, _ movieTime: (Double) -> Double) -> [(String, Double)] {
        let gaps = log.gaps
        var out: [(String, Double)] = [("samplegaps", Double(gaps.count))]
        for (i, g) in gaps.enumerated() {
            out.append(("samplegap.\(2 * i)", movieTime(g.before)))
            out.append(("samplegap.\(2 * i + 1)", movieTime(g.after)))
        }
        return out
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
