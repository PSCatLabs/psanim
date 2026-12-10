// The `file` feed's agents format (#177): a JSON-lines file that
// hosts/agents/hook.zsh appends to from Claude Code's hooks, tailed and
// turned into which agents are running, which just started and which just
// finished. hosts/macos/README.md, "The agent visualizer", is the guide.
import Foundation

/// One line of the agents file, as the hook writes it.
public struct AgentLine: Equatable, Sendable {
    public enum Kind: String, Sendable {
        /// An Agent tool call about to launch a subagent (its description).
        case launch = "PreToolUse"
        case start = "SubagentStart"
        case stop = "SubagentStop"
        case sessionEnd = "SessionEnd"
    }

    /// Wall-clock seconds (since 1970) when the hook ran.
    public var t: Double
    public var kind: Kind
    public var session: String
    /// The subagent's id (`agent_id`); empty for a launch or a session's end.
    public var agent: String
    /// The agent's type (`agent_type`, or the launch's `subagent_type`).
    public var type: String
    /// The launch's short description.
    public var desc: String

    public init(t: Double, kind: Kind, session: String, agent: String = "", type: String = "", desc: String = "") {
        self.t = t
        self.kind = kind
        self.session = session
        self.agent = agent
        self.type = type
        self.desc = desc
    }

    /// A line of the file, or nil for one that is not an agent event (a
    /// blank line, a line cut short, an event this format does not use).
    public static func parse(_ line: String) -> AgentLine? {
        guard let data = line.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let t = (obj["t"] as? NSNumber)?.doubleValue, t.isFinite,
              let kind = (obj["event"] as? String).flatMap(Kind.init(rawValue:))
        else { return nil }
        let s = { (k: String) in obj[k] as? String ?? "" }
        let l = AgentLine(t: t, kind: kind, session: s("session"), agent: s("agent"), type: s("type"), desc: s("desc"))
        if (kind == .start || kind == .stop) && l.agent.isEmpty { return nil }
        return l
    }
}

/// Where a tail of a file has read to: the file (by inode), the offset of
/// the next byte, and a last line not yet ended by a newline.
public struct TailPosition: Equatable, Sendable {
    public var inode: UInt64
    public var offset: UInt64
    public var partial: Data

    public init(inode: UInt64 = 0, offset: UInt64 = 0, partial: Data = Data()) {
        self.inode = inode
        self.offset = offset
        self.partial = partial
    }
}

/// Reading the new lines of a file that is only appended to (and now and
/// then replaced: the hook renames it past 4 MB). Blocking: call it off
/// the main thread. Pure in its position: the caller keeps the position
/// and passes it back, so a read whose lines are dropped (a feed stopped
/// while it ran) is simply read again.
public enum LineTail {
    /// The most read in one call; the rest waits for the next.
    public static let maxBytes = 1 << 20
    /// A line longer than this is not an event: it is dropped.
    public static let maxLine = 64 * 1024

    /// The complete lines after `position` and the position after them.
    /// `position` nil starts at the last `initialBytes` of the file, from
    /// a line's start (the whole file when it is smaller). A missing file
    /// has no lines. Another file at the path (a new inode) is read from
    /// its start, once the old one, renamed to `path.1` by the hook's
    /// rotation, has been read to its end; a file shorter than the offset
    /// is read from its start.
    public static func read(_ path: String, after position: TailPosition?, initialBytes: UInt64 = 1 << 20)
        -> Result<(lines: [String], next: TailPosition), FeedError>
    {
        var st = stat()
        if stat(path, &st) != 0 {
            if errno == ENOENT { return .success(([], TailPosition())) }
            return .failure(FeedError("cannot read \(path): \(String(cString: strerror(errno)))"))
        }
        let inode = UInt64(st.st_ino)
        let size = UInt64(max(0, st.st_size))
        if let p = position, p.inode == inode, p.offset <= size {
            return chunk(path, from: p, size: size, skipFirst: false)
        }
        // Rotated: the lines written to the old file after the last read
        // come first, from where it is now.
        if let p = position, p.inode != 0 {
            var old = stat()
            let rotated = path + ".1"
            if stat(rotated, &old) == 0, UInt64(old.st_ino) == p.inode, p.offset < UInt64(max(0, old.st_size)) {
                return chunk(rotated, from: p, size: UInt64(max(0, old.st_size)), skipFirst: false)
            }
        }
        if position == nil && size > initialBytes {
            // Most likely the middle of a line: from the next one.
            return chunk(path, from: TailPosition(inode: inode, offset: size - initialBytes), size: size, skipFirst: true)
        }
        return chunk(path, from: TailPosition(inode: inode), size: size, skipFirst: false)
    }

    /// The lines of `path` from `pos` (at most `maxBytes`), and where they end.
    private static func chunk(_ path: String, from start: TailPosition, size: UInt64, skipFirst: Bool)
        -> Result<(lines: [String], next: TailPosition), FeedError>
    {
        var pos = start
        if pos.offset >= size { return .success(([], pos)) }
        guard let h = FileHandle(forReadingAtPath: path) else {
            return .failure(FeedError("cannot open \(path)"))
        }
        defer { try? h.close() }
        let data: Data
        do {
            try h.seek(toOffset: pos.offset)
            data = try h.read(upToCount: Int(min(UInt64(maxBytes), size - pos.offset))) ?? Data()
        } catch {
            return .failure(FeedError("cannot read \(path): \(error.localizedDescription)"))
        }
        pos.offset += UInt64(data.count)
        var buf = pos.partial + data
        if skipFirst {
            if let nl = buf.firstIndex(of: 0x0A) { buf = buf[(nl + 1)...] } else { buf = Data() }
        }
        var lines: [String] = []
        var at = buf.startIndex
        while let nl = buf[at...].firstIndex(of: 0x0A) {
            let bytes = buf[at..<nl]
            if bytes.count <= maxLine { lines.append(String(decoding: bytes, as: UTF8.self)) }
            at = nl + 1
        }
        let rest = buf[at...]
        // A last line too long to be an event is dropped up to its end.
        pos.partial = rest.count <= maxLine ? Data(rest) : Data()
        return .success((lines, pos))
    }

    /// The most of a recording a replay reads.
    public static let maxReplayBytes: UInt64 = 16 << 20

    /// Every line of a file, from its start (at most `maxReplayBytes`), for a replay.
    public static func readAll(_ path: String) -> Result<[String], FeedError> {
        var st = stat()
        guard stat(path, &st) == 0 else { return .failure(FeedError("no file \(path)")) }
        let size = min(UInt64(max(0, st.st_size)), maxReplayBytes)
        var pos = TailPosition(inode: UInt64(st.st_ino))
        var lines: [String] = []
        while pos.offset < size {
            switch chunk(path, from: pos, size: size, skipFirst: false) {
            case .success(let r):
                if r.next.offset == pos.offset { return .success(lines) }   // the file shrank
                lines += r.lines
                pos = r.next
            case .failure(let e):
                return .failure(e)
            }
        }
        // A last line with no newline is a line too, in a recording.
        let last = String(decoding: pos.partial, as: UTF8.self)
        return .success(lines + (last.isEmpty ? [] : [last]))
    }
}

/// Which agents are running, from the agents file's lines, on the
/// widget's clock (seconds since it opened). Each running agent holds one
/// of a fixed number of slots, for the widget to draw as a lane or a
/// token; a finished agent's slot keeps its finish time until another
/// agent needs the slot, so the widget can draw it leaving.
///
/// A SubagentStop can come more than once for one agent: when a Stop
/// hook keeps the subagent going, it works on and stops again (#427;
/// seen 2.8 s apart). With `settle` above 0 a stop is held: the agent
/// still runs until `settle` seconds pass with no other stop or start
/// for it, and then it finishes, at that moment, having run until its
/// last stop. A start while a stop is held means it went on working.
///
/// Each agent has a label, for the widget to show by its lane (#427): the
/// short description of the launch that started it, else its type. A
/// launch (PreToolUse) comes before its agent exists, and a start
/// (SubagentStart) has no description, so a start takes the oldest
/// launch of its session and type not yet taken, from the last `pairing`
/// seconds (first in, first out). That is right for agents launched one
/// after another; two launched at once with the same type may swap
/// labels. A launch that names no type pairs with a start of any type
/// that finds none of its own.
public struct AgentTracker: Sendable {
    public enum SlotState: Double, Sendable {
        case empty = 0, running = 1, finished = 2
    }

    public struct Slot: Equatable, Sendable {
        public var state: SlotState = .empty
        /// When its agent started, and when it was shown finished (0
        /// while running): its last stop plus the tracker's `settle`, or
        /// its session's end.
        public var since: Double = 0
        public var until: Double = 0
        /// How long its agent ran, start to last stop: 0 while it runs,
        /// and already set while its stop is held (still running), so the
        /// widget can stop its clock at the stop.
        public var ran: Double = 0
        /// Its agent's label: its launch's description, else its type.
        public var label = ""
        var key = ""
    }

    struct Running: Sendable {
        var since: Double
        var slot: Int?
        var session: String
        /// A stop held for `settle` seconds: when it came, and whether
        /// its finish is an event (the stop came while the widget was open).
        var stopAt: Double?
        var stopLive = false
        var label = ""
    }

    struct Launch: Sendable {
        var t: Double
        var desc: String
    }

    public let window: Double
    /// An agent running for longer than this is forgotten (most likely its
    /// session died without its SubagentStop or SessionEnd).
    public let stale: Double
    /// Seconds a finished agent keeps its slot before a waiting one takes it.
    public let linger: Double
    /// Seconds a stop is held before its agent counts as finished (0: at once).
    public let settle: Double
    /// Seconds a launch waits for its start: past them it labels no agent.
    public let pairing: Double
    public private(set) var slots: [Slot]
    private var running: [String: Running] = [:]
    /// Running agents with no slot (more than the slots), oldest first.
    private var waiting: [String] = []
    private var starts: [Double] = []
    private var finishes: [Double] = []
    /// Launches not yet paired with a start, oldest first, by session and type.
    private var launches: [LaunchKey: [Launch]] = [:]
    /// The labels of agents that finished, so a resumed agent (a start for
    /// one that finished, with no launch of its own) keeps its label.
    private var labels: [String: String] = [:]
    private var labelOrder: [String] = []

    struct LaunchKey: Hashable, Sendable {
        var session: String
        var type: String
    }

    /// The most launches kept waiting per session and type.
    public static let maxLaunches = 16
    /// The most finished agents' labels kept.
    public static let maxLabels = 256

    public init(slots: Int = 8, window: Double = 10, stale: Double = 7200, linger: Double = 2, settle: Double = 0,
                pairing: Double = 60)
    {
        self.slots = Array(repeating: Slot(), count: max(1, slots))
        self.window = window
        self.stale = stale
        self.linger = linger
        self.settle = max(0, settle)
        self.pairing = max(0, pairing)
    }

    public var runningCount: Int { running.count }

    /// Apply one line at widget time `t`. With `events` (a line that came
    /// while the widget was open, not one read back from before) it
    /// answers the events to give the movie: `start` and `finish`, each
    /// at its time. A repeated SubagentStart for a running agent (Claude
    /// Code sends one when a subagent resumes, and for each message an
    /// agent-team teammate handles) and a SubagentStop for an agent not
    /// running (a second stop, or one of Claude Code's internal agents,
    /// which have no start) change nothing. With `settle`, a stop answers
    /// no event: `advance` gives the finish once the stop has settled.
    public mutating func apply(_ line: AgentLine, at t: Double, events: Bool) -> [(name: String, t: Double)] {
        let key = line.session + "/" + line.agent
        switch line.kind {
        case .launch:
            // Launches no start took within `pairing` are let go, for every
            // session and type, so a session that never ends keeps none.
            pruneLaunches(at: line.t)
            let k = LaunchKey(session: line.session, type: line.type)
            var q = launches[k, default: []]
            // Past the cap the newest is not kept: dropping the oldest would
            // hand every later start the launch after its own.
            if q.count < Self.maxLaunches { q.append(Launch(t: line.t, desc: Self.clean(line.desc))) }
            launches[k] = q
            return []
        case .start:
            if let r = running[key] {
                if r.stopAt != nil {
                    // A start while its stop is held: it went on working.
                    running[key]?.stopAt = nil
                    if let s = r.slot { slots[s].ran = 0 }
                }
                return []
            }
            let label = labels[key] ?? pair(line)
            running[key] = Running(since: t, slot: nil, session: line.session, label: label)
            starts.append(t)
            if let s = freeSlot(now: t, force: true) {
                place(key, in: s)
            } else {
                waiting.append(key)
            }
            return events ? [("start", t)] : []
        case .stop:
            guard running[key] != nil else { return [] }
            if settle > 0 {
                running[key]?.stopAt = t
                running[key]?.stopLive = events
                if let r = running[key], let s = r.slot { slots[s].ran = max(0, t - r.since) }
                return []
            }
            finish(key, at: t, lastStop: t)
            return events ? [("finish", t)] : []
        case .sessionEnd:
            // Nothing goes on after its session: held stops finish now too.
            let keys = running.filter { $0.value.session == line.session }.map(\.key).sorted()
            for k in keys { finish(k, at: t, lastStop: running[k]?.stopAt ?? t) }
            launches = launches.filter { $0.key.session != line.session }
            return events ? keys.map { _ in ("finish", t) } : []
        }
    }

    /// Time passes: finish the agents whose stop has settled, forget stale
    /// agents, give a waiting agent a slot whose agent finished more than
    /// `linger` ago, and drop counts older than the window. Answers the
    /// settled finishes that are events, each at the moment it settled.
    @discardableResult
    public mutating func advance(now: Double) -> [(name: String, t: Double)] {
        var out: [(name: String, t: Double)] = []
        let due = running.compactMap { k, r in r.stopAt.map { (key: k, stop: $0, at: $0 + settle, live: r.stopLive) } }
            .filter { $0.at <= now }
            .sorted { ($0.at, $0.key) < ($1.at, $1.key) }
        for d in due {
            // Time passes up to each finish, as for lines.
            pass(now: d.at)
            // A stop read back from before the widget opened is no event:
            // its agent finished then, at that stop, so nothing animates.
            if finish(d.key, at: d.live ? d.at : d.stop, lastStop: d.stop) && d.live { out.append(("finish", d.at)) }
        }
        pass(now: now)
        return out
    }

    private mutating func pass(now: Double) {
        // A held stop settles within `settle`: its agent is not stale.
        for (k, r) in running where r.stopAt == nil && now - r.since > stale {
            running[k] = nil
            waiting.removeAll { $0 == k }
            if let s = r.slot { slots[s] = Slot() }
        }
        while let k = waiting.first, let s = freeSlot(now: now, force: false) {
            waiting.removeFirst()
            place(k, in: s)
        }
        starts.removeAll { $0 < now - window }
        finishes.removeAll { $0 < now - window }
    }

    /// The signals at widget time `now`, under `prefix`: `running`,
    /// `started` and `finished` (in the last `window` seconds), `slots`,
    /// and per slot K `slot.K` (0 empty, 1 running, 2 finished),
    /// `since.K`, `until.K` and `ran.K`.
    public func signals(prefix p: String, now: Double) -> [(String, Double)] {
        var out: [(String, Double)] = [
            ("\(p).running", Double(running.count)),
            ("\(p).started", Double(starts.filter { $0 >= now - window && $0 <= now }.count)),
            ("\(p).finished", Double(finishes.filter { $0 >= now - window && $0 <= now }.count)),
            ("\(p).slots", Double(slots.count)),
        ]
        for (i, s) in slots.enumerated() {
            out.append(("\(p).slot.\(i)", s.state.rawValue))
            out.append(("\(p).since.\(i)", s.since))
            out.append(("\(p).until.\(i)", s.until))
            out.append(("\(p).ran.\(i)", s.ran))
        }
        return out
    }

    /// The text signals under `prefix`: per slot K `label.K`, its agent's
    /// label (empty for an empty slot).
    public func texts(prefix p: String) -> [(String, String)] {
        slots.enumerated().map { i, s in ("\(p).label.\(i)", s.state == .empty ? "" : s.label) }
    }

    /// Forget the launches older than `pairing` seconds before line time `t`.
    private mutating func pruneLaunches(at t: Double) {
        for (k, q) in launches {
            let kept = q.filter { t - $0.t <= pairing }
            launches[k] = kept.isEmpty ? nil : kept
        }
    }

    /// How many launches are waiting for their start, in all.
    public var waitingLaunches: Int { launches.values.reduce(0) { $0 + $1.count } }

    /// The label for a new start: the oldest launch of its session and
    /// type from the last `pairing` seconds (else one that named no type),
    /// taken; with none, the type.
    private mutating func pair(_ line: AgentLine) -> String {
        for type in line.type.isEmpty ? [""] : [line.type, ""] {
            let k = LaunchKey(session: line.session, type: type)
            guard var q = launches[k] else { continue }
            q.removeAll { line.t - $0.t > pairing }
            let taken = q.isEmpty ? nil : q.removeFirst()
            launches[k] = q.isEmpty ? nil : q
            if let taken { return taken.desc.isEmpty ? Self.clean(line.type) : taken.desc }
        }
        return Self.clean(line.type)
    }

    /// Text for a label: control characters (a newline, a tab) as spaces,
    /// trimmed.
    static func clean(_ s: String) -> String {
        String(String.UnicodeScalarView(s.unicodeScalars.map {
            $0.properties.generalCategory == .control ? " " : $0
        })).trimmingCharacters(in: .whitespaces)
    }

    /// Answers whether `key` was running.
    @discardableResult
    private mutating func finish(_ key: String, at t: Double, lastStop: Double) -> Bool {
        guard let r = running.removeValue(forKey: key) else { return false }
        if labels[key] == nil { labelOrder.append(key) }
        labels[key] = r.label
        if labelOrder.count > Self.maxLabels { labels[labelOrder.removeFirst()] = nil }
        finishes.append(t)
        waiting.removeAll { $0 == key }
        if let s = r.slot {
            slots[s].state = .finished
            slots[s].until = max(t, slots[s].since)
            slots[s].ran = max(0, min(lastStop, t) - slots[s].since)
        }
        return true
    }

    private mutating func place(_ key: String, in s: Int) {
        guard let since = running[key]?.since else { return }
        let held = running[key]?.stopAt.map { max(0, $0 - since) } ?? 0
        slots[s] = Slot(state: .running, since: since, until: 0, ran: held, label: running[key]?.label ?? "", key: key)
        running[key]?.slot = s
    }

    /// An empty slot, else (with `force`, or once its agent finished
    /// `linger` ago) the one whose agent finished first.
    private func freeSlot(now: Double, force: Bool) -> Int? {
        if let i = slots.firstIndex(where: { $0.state == .empty }) { return i }
        let done = slots.indices.filter { slots[$0].state == .finished && (force || now - slots[$0].until >= linger) }
        return done.min { slots[$0].until < slots[$1].until }
    }
}

/// Events for the movies, each with its time on the widget's clock and a
/// sequence number, so each movie handle is given each event once.
public struct EventLog: Sendable {
    public struct Event: Equatable, Sendable {
        public var seq: Int
        public var name: String
        public var t: Double
    }

    public let keep: Int
    public private(set) var events: [Event] = []
    public private(set) var lastSeq = 0

    public init(keep: Int = 64) { self.keep = max(1, keep) }

    public mutating func append(_ name: String, t: Double) {
        lastSeq += 1
        events.append(Event(seq: lastSeq, name: name, t: t))
        if events.count >= 2 * keep { events.removeFirst(events.count - keep) }
    }

    public var isEmpty: Bool { events.isEmpty }
}

/// Which events one movie handle has been given; a new handle is given
/// every event the log keeps.
public struct EventCursor: Equatable, Sendable {
    public private(set) var through = 0
    public init() {}

    public mutating func take(from log: EventLog) -> [EventLog.Event] {
        let after = through
        through = log.lastSeq
        return log.events.filter { $0.seq > after }
    }
}

/// A file feed's lines on the widget's clock. Live, a line's wall-clock
/// time is mapped through the moment of the read (`wallNow` and the
/// widget time `now` then), never later than `now`. A replay maps the
/// recording's first line to the widget's time 0.
public struct AgentClock: Sendable {
    public var replay: Bool
    public private(set) var replayBase: Double?

    public init(replay: Bool) { self.replay = replay }

    public mutating func widgetTime(_ line: AgentLine, wallNow: Double, now: Double) -> Double {
        if replay {
            let base = replayBase ?? line.t
            replayBase = base
            return line.t - base
        }
        return min(now, now - (wallNow - line.t))
    }
}
