// The `file` feed's agents format (#177): the hook's lines, the tail, the
// tracker, and the hook itself run on crafted payloads.
import Foundation
import Testing
@testable import PsanimHostCore

private let repo = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

private func tempDir() -> URL {
    let d = FileManager.default.temporaryDirectory.appendingPathComponent("psanim-agents-\(UUID().uuidString)")
    try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
    return d
}

private func start(_ a: String, _ s: String = "s1") -> AgentLine { AgentLine(t: 0, kind: .start, session: s, agent: a) }
private func stop(_ a: String, _ s: String = "s1") -> AgentLine { AgentLine(t: 0, kind: .stop, session: s, agent: a) }
private func value(_ sig: [(String, Double)], _ name: String) -> Double? { sig.first { $0.0 == name }?.1 }

@Test func agentLinesParse() {
    let l = AgentLine.parse(#"{"t":1796000000.5,"event":"SubagentStart","session":"s","agent":"a1","type":"Explore"}"#)
    #expect(l == AgentLine(t: 1796000000.5, kind: .start, session: "s", agent: "a1", type: "Explore"))
    let launch = AgentLine.parse(#"{"t":1,"event":"PreToolUse","session":"s","type":"Plan","desc":"Plan \"it\" é"}"#)
    #expect(launch?.desc == "Plan \"it\" é")
    #expect(AgentLine.parse("") == nil)
    #expect(AgentLine.parse(#"{"t":1,"event":"SubagentStart","sess"#) == nil)            // cut short
    #expect(AgentLine.parse(#"{"t":1,"event":"Stop","session":"s"}"#) == nil)            // not this format's
    #expect(AgentLine.parse(#"{"t":1,"event":"SubagentStop","session":"s"}"#) == nil)    // no agent
    #expect(AgentLine.parse(#"{"event":"SubagentStart","session":"s","agent":"a"}"#) == nil)  // no time
}

@Test func theTrackerFollowsStartsAndFinishes() {
    var tr = AgentTracker(slots: 4, window: 10)
    #expect(tr.apply(start("a"), at: 1, events: true).map(\.name) == ["start"])
    #expect(tr.apply(start("b"), at: 2, events: true).map(\.name) == ["start"])
    // A second start for a running agent (a resume, a teammate's next
    // message) and a stop for an agent never started (an internal agent)
    // change nothing.
    #expect(tr.apply(start("a"), at: 3, events: true).isEmpty)
    #expect(tr.apply(stop("zz"), at: 3, events: true).isEmpty)
    #expect(tr.runningCount == 2)
    #expect(tr.apply(stop("a"), at: 4, events: true).map(\.name) == ["finish"])
    #expect(tr.apply(stop("a"), at: 4.1, events: true).isEmpty)   // Claude Code may send a second stop
    let sig = tr.signals(prefix: "agents", now: 5)
    #expect(value(sig, "agents.running") == 1)
    #expect(value(sig, "agents.started") == 2)
    #expect(value(sig, "agents.finished") == 1)
    #expect(value(sig, "agents.slots") == 4)
    #expect(value(sig, "agents.slot.0") == 2)
    #expect(value(sig, "agents.since.0") == 1)
    #expect(value(sig, "agents.until.0") == 4)
    #expect(value(sig, "agents.ran.0") == 3)
    #expect(value(sig, "agents.ran.1") == 0)   // still running
    #expect(value(sig, "agents.slot.1") == 1)
    #expect(value(sig, "agents.since.1") == 2)
    #expect(value(sig, "agents.slot.2") == 0)
    // The counts span the window, and drop out of it with time alone.
    tr.advance(now: 13)
    let later = tr.signals(prefix: "agents", now: 13)
    #expect(value(later, "agents.started") == 0)
    #expect(value(later, "agents.finished") == 1)
    // Lines read back from before the widget opened are no events.
    #expect(tr.apply(start("c"), at: 13, events: false).isEmpty)
    #expect(tr.runningCount == 2)
}

/// With `settle`, a stop is held: a later stop for the same agent moves
/// its finish on (the last stop is the finish), and a start while it is
/// held means it went on working (#427).
@Test func aSettledStopIsTheLastStop() {
    var tr = AgentTracker(slots: 2, window: 10, settle: 5)
    #expect(tr.apply(start("a"), at: 1, events: true).map(\.name) == ["start"])
    #expect(tr.apply(stop("a"), at: 4, events: true).isEmpty)
    #expect(tr.advance(now: 6).isEmpty)
    #expect(tr.runningCount == 1 && tr.slots[0].state == .running)
    #expect(tr.slots[0].ran == 3)   // the held stop, for the widget to stop its clock at
    // A Stop hook kept it going: it stops again 2.8 s later (as recorded).
    #expect(tr.apply(stop("a"), at: 6.8, events: true).isEmpty)
    #expect(tr.advance(now: 11.7).isEmpty)
    let e = tr.advance(now: 12.5)
    #expect(e.count == 1 && e[0].name == "finish" && abs(e[0].t - 11.8) < 1e-9)
    #expect(tr.runningCount == 0)
    #expect(tr.slots[0].state == .finished && abs(tr.slots[0].until - 11.8) < 1e-9 && abs(tr.slots[0].ran - 5.8) < 1e-9)
    #expect(value(tr.signals(prefix: "agents", now: 12.5), "agents.finished") == 1)
    // A stop after the finish (a Stop hook slower than `settle`) is nothing.
    #expect(tr.apply(stop("a"), at: 20, events: true).isEmpty)
    #expect(tr.advance(now: 30).isEmpty)

    // A start while the stop is held: it went on, with no new start.
    _ = tr.apply(start("b"), at: 40, events: true)
    _ = tr.apply(stop("b"), at: 42, events: true)
    #expect(tr.apply(start("b"), at: 43, events: true).isEmpty)
    #expect(tr.slots.first { $0.key == "s1/b" }?.ran == 0)
    #expect(tr.advance(now: 60).isEmpty)
    #expect(tr.runningCount == 1)
    _ = tr.apply(stop("b"), at: 61, events: true)
    #expect(tr.advance(now: 66).map(\.t) == [66])
    let b = tr.slots.first { $0.key == "s1/b" }
    #expect(b?.since == 40 && b?.ran == 21)

    // A session's end finishes a held stop at once, having run to that stop.
    _ = tr.apply(start("c"), at: 70, events: true)
    _ = tr.apply(stop("c"), at: 72, events: true)
    #expect(tr.apply(AgentLine(t: 0, kind: .sessionEnd, session: "s1"), at: 73, events: true).map(\.t) == [73])
    #expect(tr.slots.first { $0.key == "s1/c" }?.ran == 2)
    #expect(tr.advance(now: 90).isEmpty)

    // A stop read back from before the widget opened finishes its agent
    // when it settles, at that stop, and is no event.
    _ = tr.apply(start("d"), at: 100, events: false)
    _ = tr.apply(stop("d"), at: 101, events: false)
    #expect(tr.advance(now: 107).isEmpty)
    #expect(tr.runningCount == 0)
    #expect(tr.slots.first { $0.key == "s1/d" }?.until == 101)
}

/// A held agent past `stale` still finishes when its stop settles.
@Test func aHeldStopOutlivesStale() {
    var tr = AgentTracker(slots: 1, stale: 100, settle: 5)
    _ = tr.apply(start("a"), at: 0, events: true)
    _ = tr.apply(stop("a"), at: 98, events: true)
    #expect(tr.advance(now: 104).map(\.t) == [103])
    #expect(tr.slots[0].state == .finished && tr.slots[0].ran == 98)
}

/// Two held stops settle in time order, each at its own moment, and the
/// time between them passes as it would line by line.
@Test func heldStopsSettleInOrder() {
    var tr = AgentTracker(slots: 1, window: 10, linger: 2, settle: 3)
    _ = tr.apply(start("a"), at: 0, events: true)
    _ = tr.apply(start("b"), at: 0, events: true)   // waits for the slot
    _ = tr.apply(stop("b"), at: 1, events: true)
    _ = tr.apply(stop("a"), at: 2, events: true)
    let e = tr.advance(now: 10)
    #expect(e.map(\.t) == [4, 5])
    // b, which never had the slot, finished first; a holds it, finished.
    #expect(tr.slots[0].key == "s1/a" && tr.slots[0].until == 5 && tr.slots[0].ran == 2)
}

/// A recorded headless run (Claude Code 2.1.341, two subagents, with the
/// owner's plugins' Stop hooks): one agent's SubagentStop came twice, 2.8 s
/// apart, the second with `stop_hook_active` true. Settled, it finishes once,
/// having run to its last stop.
@Test func theRecordedDoubleStopFinishesOnce() {
    let recorded = [
        #"{"t":1796882139.832,"event":"PreToolUse","session":"r","type":"general-purpose","desc":"Reply with ok"}"#,
        #"{"t":1796882140.193,"event":"PreToolUse","session":"r","type":"general-purpose","desc":"Count from 1 to 5"}"#,
        #"{"t":1796882143.567,"event":"SubagentStart","session":"r","agent":"af4a","type":"general-purpose"}"#,
        #"{"t":1796882143.567,"event":"SubagentStart","session":"r","agent":"a5ce","type":"general-purpose"}"#,
        #"{"t":1796882145.582,"event":"SubagentStop","session":"r","agent":"af4a","type":"general-purpose"}"#,
        #"{"t":1796882146.416,"event":"SubagentStop","session":"r","agent":"a5ce","type":"general-purpose"}"#,
        #"{"t":1796882148.389,"event":"SubagentStop","session":"r","agent":"af4a","type":"general-purpose"}"#,
        #"{"t":1796882149.201,"event":"SessionEnd","session":"r","reason":"other"}"#,
    ].compactMap(AgentLine.parse)
    #expect(recorded.count == 8)
    func play(settle: Double, until: Double, lines: [AgentLine]) -> (tracker: AgentTracker, finishes: [Double]) {
        var tr = AgentTracker(settle: settle)
        var clock = AgentClock(replay: true)
        var finishes: [Double] = []
        for l in lines {
            let t = clock.widgetTime(l, wallNow: 0, now: until)
            if t > until { break }
            finishes += (tr.advance(now: t) + tr.apply(l, at: t, events: true)).filter { $0.name == "finish" }.map(\.t)
        }
        finishes += tr.advance(now: until).filter { $0.name == "finish" }.map(\.t)
        return (tr, finishes)
    }
    // At once (settle 0), the first agent shows finished at its first stop,
    // 2.8 s before it really stopped.
    #expect(play(settle: 0, until: 6, lines: recorded).tracker.runningCount == 1)
    // Settled, both still run until the session ends, and each finishes once.
    #expect(play(settle: 5, until: 9, lines: recorded).tracker.runningCount == 2)
    let end = play(settle: 5, until: 20, lines: recorded)
    #expect(end.tracker.runningCount == 0 && end.finishes.count == 2)
    let af4 = end.tracker.slots.first { $0.key == "r/af4a" }
    #expect(abs((af4?.ran ?? 0) - (1796882148.389 - 1796882143.567)) < 1e-3)
    // Without the session's end (here it came before either stop settled),
    // the stops settle: each agent finishes once, 5 s after its last stop.
    let noEnd = play(settle: 5, until: 20, lines: Array(recorded.dropLast()))
    #expect(noEnd.tracker.runningCount == 0)
    let t0 = 1796882139.832
    #expect(noEnd.finishes.count == 2)
    #expect(abs(noEnd.finishes[0] - (1796882146.416 - t0 + 5)) < 1e-3)
    #expect(abs(noEnd.finishes[1] - (1796882148.389 - t0 + 5)) < 1e-3)
    let af4b = noEnd.tracker.slots.first { $0.key == "r/af4a" }
    #expect(abs((af4b?.ran ?? 0) - (1796882148.389 - 1796882143.567)) < 1e-3)
}

@Test func aSessionsEndFinishesItsAgentsOnly() {
    var tr = AgentTracker()
    _ = tr.apply(start("a", "s1"), at: 0, events: true)
    _ = tr.apply(start("b", "s1"), at: 0, events: true)
    _ = tr.apply(start("a", "s2"), at: 0, events: true)   // the same id in another session is another agent
    #expect(tr.runningCount == 3)
    let e = tr.apply(AgentLine(t: 0, kind: .sessionEnd, session: "s1"), at: 5, events: true)
    #expect(e.map(\.name) == ["finish", "finish"])
    #expect(tr.runningCount == 1)
}

@Test func moreAgentsThanSlotsWaitForOne() {
    var tr = AgentTracker(slots: 2, window: 10, linger: 2)
    for (i, a) in ["a", "b", "c"].enumerated() { _ = tr.apply(start(a), at: Double(i), events: true) }
    #expect(tr.runningCount == 3)
    #expect(tr.slots.map(\.state) == [.running, .running])
    _ = tr.apply(stop("a"), at: 10, events: true)
    tr.advance(now: 11)   // a's slot still shows it leaving
    #expect(tr.slots[0].state == .finished)
    tr.advance(now: 12)   // then c, waiting since 2, takes it
    #expect(tr.slots[0] == AgentTracker.Slot(state: .running, since: 2, until: 0, key: "s1/c"))
    // A new agent with no empty slot takes a finished agent's at once.
    _ = tr.apply(stop("b"), at: 20, events: true)
    _ = tr.apply(start("d"), at: 20.5, events: true)
    #expect(tr.slots[1].state == .running && tr.slots[1].since == 20.5)
}

@Test func staleAgentsAreForgotten() {
    var tr = AgentTracker(slots: 2, stale: 100)
    _ = tr.apply(start("a"), at: 0, events: true)
    tr.advance(now: 50)
    #expect(tr.runningCount == 1)
    tr.advance(now: 101)
    #expect(tr.runningCount == 0)
    #expect(tr.slots[0].state == .empty)
}

@Test func theClockPutsLinesOnTheWidgetsClock() {
    var live = AgentClock(replay: false)
    let l = AgentLine(t: 1000, kind: .start, session: "s", agent: "a")
    #expect(live.widgetTime(l, wallNow: 1002, now: 50) == 48)
    // A line stamped after the read (another clock's skew) is not in the future.
    #expect(live.widgetTime(l, wallNow: 999, now: 50) == 50)
    var replay = AgentClock(replay: true)
    #expect(replay.widgetTime(l, wallNow: 5000, now: 3) == 0)
    #expect(replay.widgetTime(AgentLine(t: 1012.5, kind: .stop, session: "s", agent: "a"), wallNow: 5000, now: 3) == 12.5)
}

@Test func theTailReadsWholeLinesOnce() throws {
    let d = tempDir()
    defer { try? FileManager.default.removeItem(at: d) }
    let f = d.appendingPathComponent("agents.jsonl")
    // No file yet: no lines, and once it appears it is read from its start.
    var r = try LineTail.read(f.path, after: nil).get()
    #expect(r.lines.isEmpty)
    try Data("one\ntw".utf8).write(to: f)
    r = try LineTail.read(f.path, after: r.next).get()
    #expect(r.lines == ["one"])
    #expect(r.next.partial == Data("tw".utf8))
    let h = try FileHandle(forWritingTo: f)
    try h.seekToEnd()
    try h.write(contentsOf: Data("o\nthree\n".utf8))
    try h.close()
    let before = r.next
    r = try LineTail.read(f.path, after: before).get()
    #expect(r.lines == ["two", "three"])
    // A read whose lines were dropped is made again from the same place.
    #expect(try LineTail.read(f.path, after: before).get().lines == ["two", "three"])
    #expect(try LineTail.read(f.path, after: r.next).get().lines.isEmpty)
    // Renamed and replaced (the hook's rotation): the new file from its start.
    try FileManager.default.moveItem(at: f, to: d.appendingPathComponent("agents.jsonl.1"))
    try Data("four\n".utf8).write(to: f)
    r = try LineTail.read(f.path, after: r.next).get()
    #expect(r.lines == ["four"])
    // Lines added to the old file after the last read, and then the file
    // renamed (the next hook call rotated it): those first, then the new.
    var before4 = r.next
    let h2 = try FileHandle(forWritingTo: f)
    try h2.seekToEnd()
    try h2.write(contentsOf: Data("late\n".utf8))
    try h2.close()
    try FileManager.default.removeItem(at: d.appendingPathComponent("agents.jsonl.1"))
    try FileManager.default.moveItem(at: f, to: d.appendingPathComponent("agents.jsonl.1"))
    try Data("new\n".utf8).write(to: f)
    r = try LineTail.read(f.path, after: before4).get()
    #expect(r.lines == ["late"])
    before4 = r.next
    r = try LineTail.read(f.path, after: before4).get()
    #expect(r.lines == ["new"])
    // Cut shorter than where it was read to: from its start again.
    try Data("5\n".utf8).write(to: f)
    var p = r.next
    p.offset = 100
    p.inode = r.next.inode
    let st = try FileManager.default.attributesOfItem(atPath: f.path)
    p.inode = (st[.systemFileNumber] as? NSNumber)?.uint64Value ?? p.inode
    #expect(try LineTail.read(f.path, after: p).get().lines == ["5"])
}

@Test func theFirstReadStartsAtALine() throws {
    let d = tempDir()
    defer { try? FileManager.default.removeItem(at: d) }
    let f = d.appendingPathComponent("big.jsonl")
    let lines = (0..<100).map { "line \($0) " + String(repeating: "x", count: 20) }
    try Data((lines.joined(separator: "\n") + "\n").utf8).write(to: f)
    let r = try LineTail.read(f.path, after: nil, initialBytes: 300).get()
    #expect(!r.lines.isEmpty && r.lines.count < 12)
    #expect(r.lines.last == lines.last)
    #expect(lines.contains(r.lines[0]))   // whole, not the middle of one
    #expect(try LineTail.readAll(f.path).get() == lines)
    // A replay reads past one read's worth.
    let many = (0..<60_000).map { "\($0) " + String(repeating: "y", count: 30) }
    try Data((many.joined(separator: "\n") + "\n").utf8).write(to: f)
    #expect(try LineTail.readAll(f.path).get().count == many.count)
}

/// A batch read at once (the tail read back at the start) gives the slots
/// that line-by-line playback gives, when time passes between the lines.
@Test func aBatchGivesTheSlotsPlaybackGives() {
    func run(_ steps: [(AgentLine, Double)]) -> [AgentTracker.Slot] {
        var tr = AgentTracker(slots: 1, window: 10, linger: 2)
        for (l, t) in steps {
            tr.advance(now: t)
            _ = tr.apply(l, at: t, events: false)
        }
        tr.advance(now: 11)
        return tr.slots
    }
    let s = run([(start("A"), 0), (start("B"), 1), (stop("A"), 2), (stop("B"), 10)])
    // B took the slot two seconds after A finished, and holds it, finished.
    #expect(s[0].key == "s1/B" && s[0].state == .finished && s[0].until == 10)
}

/// The recorded session (hosts/agents/sample.jsonl) replayed through the
/// tracker as the host replays it: who is running at chosen moments.
@Test func theSampleReplays() throws {
    let path = repo.appendingPathComponent("hosts/agents/sample.jsonl").path
    let lines = try LineTail.readAll(path).get().compactMap(AgentLine.parse)
    #expect(lines.count == 28)
    func at(_ now: Double) -> (running: Int, events: [String]) {
        var tr = AgentTracker()
        var clock = AgentClock(replay: true)
        var events: [String] = []
        for l in lines {
            let t = clock.widgetTime(l, wallNow: 0, now: now)
            if t > now { break }
            events += tr.apply(l, at: t, events: true).map(\.name)
        }
        return (tr.runningCount, events)
    }
    #expect(at(0.05).running == 0)
    #expect(at(1).running == 3)
    #expect(at(4).running == 2)       // one finished (and its second stop counted once)
    #expect(at(12).running == 5)
    #expect(at(29).running == 1)      // a session's agent that never stopped
    let end = at(40)
    #expect(end.running == 0)         // ... until the session ended
    #expect(end.events.filter { $0 == "start" }.count == 9)
    #expect(end.events.filter { $0 == "finish" }.count == 9)
}

@Test func eventsAreGivenOncePerHandle() {
    var log = EventLog(keep: 2)
    var c = EventCursor()
    log.append("agents.start", t: 1)
    #expect(c.take(from: log).map(\.t) == [1])
    log.append("agents.finish", t: 2)
    #expect(c.take(from: log).map(\.name) == ["agents.finish"])
    #expect(c.take(from: log).isEmpty)
    for i in 0..<10 { log.append("agents.start", t: Double(i)) }
    #expect(log.events.count < 4)
    var fresh = EventCursor()
    #expect(fresh.take(from: log).count == log.events.count)
}

@Test func fileFeedConfig() throws {
    let json = """
        {"widgets": [{"name": "agents", "source": "agents.ps", "time": "loop",
          "signals": {"agents": {"feed": "file", "file": "~/agents.jsonl", "window": 30, "slots": 4}}}]}
        """
    let c = try HostConfig.parse(Data(json.utf8), baseDirectory: URL(fileURLWithPath: "/cfg"))
    let f = c.widgets[0].signals["agents"]!
    #expect(f.feed == .file && f.format == .agents)
    #expect(f.every == 0.5 && f.window == 30 && f.slots == 4 && !f.replay && !f.record && f.settle == 5)
    #expect(c.feedFileURL(f)?.path == (("~/agents.jsonl") as NSString).expandingTildeInPath)
    #expect(c.widgets[0].time == .run)   // its events are on the widget's clock
    func fails(_ feed: String) -> Bool {
        let s = #"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": "# + feed + "}}]}"
        return (try? HostConfig.parse(Data(s.utf8), baseDirectory: URL(fileURLWithPath: "/"))) == nil
    }
    #expect(fails(#"{"feed": "file"}"#))
    #expect(fails(#"{"feed": "file", "file": ""}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "format": "csv"}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "record": true}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "initial": 1}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "slots": 0}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "slots": 33}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "window": 0}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "settle": -1}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "settle": 61}"#))
    #expect(fails(#"{"feed": "command", "command": "x", "settle": 5}"#))
    #expect(!fails(#"{"feed": "file", "file": "a", "settle": 0}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "every": 0.05}"#))
    #expect(fails(#"{"feed": "file", "file": "a", "bands": 4}"#))
    #expect(fails(#"{"feed": "command", "command": "x", "file": "a"}"#))
    #expect(fails(#"{"feed": "command", "command": "x", "slots": 4}"#))
    #expect(!fails(#"{"feed": "file", "file": "a", "replay": true, "every": 0.1}"#))
}

/// The hook on payloads shaped like Claude Code's (compact JSON, one
/// line), with prompt and answer text built to fool it: every line it
/// writes is JSON, carries only the fields it keeps, and never the text.
@Test func theHookKeepsOnlyWhatItShould() throws {
    let hook = repo.appendingPathComponent("hosts/agents/hook.zsh").path
    let d = tempDir()
    defer { try? FileManager.default.removeItem(at: d) }
    let out = d.appendingPathComponent("sub/agents.jsonl")   // its directory is made
    let long = String(repeating: "x", count: 70) + "café 😀 \"q\" \\ end" + String(repeating: "y", count: 40)
    var payloads: [[String: Any]] = [
        ["session_id": "s1", "hook_event_name": "SessionStart", "source": "startup"],
        ["session_id": "s1", "hook_event_name": "PreToolUse", "tool_name": "Agent", "agent_id": "parent1",
         "tool_input": ["prompt": "SECRET \"description\":\"SECRET\"\nline two é", "description": "Find \"API\" endpoints é",
                        "subagent_type": "Explore"]],
        ["session_id": "s1", "hook_event_name": "PreToolUse", "tool_name": "Agent",
         "tool_input": ["description": long, "prompt": "SECRET"]],
        ["session_id": "s1", "hook_event_name": "PreToolUse", "tool_name": "Bash",
         "tool_input": ["description": "SECRET", "command": "ls"]],
        ["session_id": "s1", "hook_event_name": "SubagentStart", "agent_id": "a1", "agent_type": "Explore"],
        ["session_id": "s1", "hook_event_name": "SubagentStop", "agent_id": "a1", "agent_type": "",
         "last_assistant_message": "SECRET \"agent_id\":\"evil\"", "agent_transcript_path": "/SECRET/path"],
        ["session_id": "s1", "hook_event_name": "UserPromptSubmit", "prompt": "SECRET"],
        // JSON keeps no order: a long answer before the agent's id.
        ["last_assistant_message": "SECRET " + String(repeating: "z", count: 200_000), "session_id": "s1",
         "agent_type": "Explore", "agent_id": "a2", "hook_event_name": "SubagentStop"],
        ["session_id": "s1", "hook_event_name": "SessionEnd", "reason": "other"],
    ]
    // Descriptions cut at every place among escapes and surrogate pairs.
    for i in 0..<16 {
        payloads.append(["session_id": "s1", "hook_event_name": "PreToolUse", "tool_name": "Agent",
                         "tool_input": ["description": String(repeating: "a", count: 66 + i) + String(repeating: "\\\"é😀\u{1}", count: 4), "prompt": "SECRET"]])
    }
    for p in payloads {
        let data = try JSONSerialization.data(withJSONObject: p)
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: hook)
        proc.environment = ["PSANIM_AGENTS_FILE": out.path, "HOME": d.path, "PATH": "/nonexistent"]
        let pipe = Pipe()
        proc.standardInput = pipe
        try proc.run()
        pipe.fileHandleForWriting.write(data)
        try pipe.fileHandleForWriting.close()
        proc.waitUntilExit()
        #expect(proc.terminationStatus == 0)
    }
    let text = try String(contentsOf: out, encoding: .utf8)
    #expect(!text.contains("SECRET"))
    let lines = text.split(separator: "\n").map(String.init)
    #expect(lines.count == 6 + 16)   // two launches, a start, two stops, an end, and the cuts
    for l in lines {
        let obj = try #require(try JSONSerialization.jsonObject(with: Data(l.utf8)) as? [String: Any])
        #expect(Set(obj.keys).isSubset(of: ["t", "event", "session", "agent", "type", "desc", "parent", "reason"]))
        #expect(((obj["desc"] as? String)?.count ?? 0) <= 80)
        #expect(AgentLine.parse(l) != nil)
    }
    let first = try #require(AgentLine.parse(lines[0]))
    #expect(first.kind == .launch && first.desc == "Find \"API\" endpoints é" && first.type == "Explore")
    #expect(lines[0].contains(#""parent":"parent1""#))
    #expect(AgentLine.parse(lines[2]) == AgentLine(t: AgentLine.parse(lines[2])!.t, kind: .start, session: "s1", agent: "a1", type: "Explore"))
    #expect(AgentLine.parse(lines[3])?.agent == "a1")
    #expect(AgentLine.parse(lines[4])?.kind == .stop && AgentLine.parse(lines[4])?.agent == "a2")
    // A file it cannot write: still exit 0, and nothing else happens.
    let proc = Process()
    proc.executableURL = URL(fileURLWithPath: hook)
    proc.environment = ["PSANIM_AGENTS_FILE": "/nonexistent-dir/x/agents.jsonl"]
    let pipe = Pipe()
    proc.standardInput = pipe
    try proc.run()
    pipe.fileHandleForWriting.write(Data(#"{"session_id":"s","hook_event_name":"SessionEnd","reason":"other"}"#.utf8))
    try pipe.fileHandleForWriting.close()
    proc.waitUntilExit()
    #expect(proc.terminationStatus == 0)
}

private func launch(_ type: String, _ desc: String, t: Double, _ s: String = "s1") -> AgentLine {
    AgentLine(t: t, kind: .launch, session: s, type: type, desc: desc)
}
private func started(_ a: String, _ type: String, t: Double, _ s: String = "s1") -> AgentLine {
    AgentLine(t: t, kind: .start, session: s, agent: a, type: type)
}
private func label(_ tr: AgentTracker, _ k: Int) -> String? {
    tr.texts(prefix: "agents").first { $0.0 == "agents.label.\(k)" }?.1
}

/// #427: a start takes the oldest launch of its session and type from the
/// last `pairing` seconds; with none, its label is its type.
@Test func aStartTakesItsLaunchsDescription() {
    var tr = AgentTracker(slots: 6)
    for l in [launch("Explore", "Find the feed", t: 0), launch("Explore", "Find the tests", t: 0.1),
              launch("Plan", "Plan it", t: 0.2), launch("Explore", "Elsewhere", t: 0.3, "s2")]
    {
        _ = tr.apply(l, at: l.t, events: true)
    }
    for (a, type, t) in [("a1", "Explore", 0.5), ("p1", "Plan", 0.6), ("a2", "Explore", 0.7), ("a3", "Explore", 0.8)] {
        _ = tr.apply(started(a, type, t: t), at: t, events: true)
    }
    #expect(tr.texts(prefix: "agents").map(\.1) == ["Find the feed", "Plan it", "Find the tests", "Explore", "", ""])
    // A repeated start (a resume, a teammate's message) takes no launch.
    _ = tr.apply(launch("Explore", "For the next one", t: 1), at: 1, events: true)
    _ = tr.apply(started("a1", "Explore", t: 1.1), at: 1.1, events: true)
    #expect(label(tr, 0) == "Find the feed")
    _ = tr.apply(started("a4", "Explore", t: 1.2), at: 1.2, events: true)
    #expect(label(tr, 4) == "For the next one")
    // A finished agent started again (resumed) keeps its label.
    _ = tr.apply(stop("a2"), at: 2, events: true)
    #expect(label(tr, 2) == "Find the tests")
    _ = tr.apply(launch("Explore", "Not for a2", t: 3), at: 3, events: true)
    _ = tr.apply(started("a2", "Explore", t: 3.1), at: 3.1, events: true)
    #expect(tr.slots.first { $0.key == "s1/a2" && $0.state == .running }?.label == "Find the tests")
    _ = tr.apply(started("a5", "Explore", t: 3.2), at: 3.2, events: true)
    #expect(tr.slots.first { $0.key == "s1/a5" }?.label == "Not for a2")
}

@Test func aLaunchPairsOnlyWhileItIsFresh() {
    var tr = AgentTracker(slots: 2, pairing: 60)
    _ = tr.apply(launch("Explore", "Denied, never started", t: 0), at: 0, events: true)
    _ = tr.apply(started("a1", "Explore", t: 61), at: 61, events: true)
    #expect(label(tr, 0) == "Explore")
    // A launch that names no type pairs with a start of any type with none
    // of its own; one with no description gives the type.
    _ = tr.apply(launch("", "No type given", t: 70), at: 70, events: true)
    _ = tr.apply(launch("Plan", "", t: 70.1), at: 70.1, events: true)
    _ = tr.apply(stop("a1"), at: 71, events: true)
    _ = tr.apply(started("g1", "general-purpose", t: 71), at: 71, events: true)
    _ = tr.apply(started("p1", "Plan", t: 71.5), at: 71.5, events: true)
    #expect(tr.slots.first { $0.key == "s1/g1" }?.label == "No type given")
    #expect(tr.slots.first { $0.key == "s1/p1" }?.label == "Plan")
    // A session's end drops its launches.
    _ = tr.apply(launch("Explore", "Left over", t: 80), at: 80, events: true)
    _ = tr.apply(AgentLine(t: 81, kind: .sessionEnd, session: "s1"), at: 81, events: true)
    _ = tr.apply(started("a9", "Explore", t: 82), at: 82, events: true)
    #expect(tr.slots.first { $0.key == "s1/a9" }?.label == "Explore")
}

@Test func aLabelIsTextAndWaitsWithItsAgent() {
    var tr = AgentTracker(slots: 1, linger: 2)
    _ = tr.apply(launch("Explore", "first\nline\tand 👩‍💻", t: 0), at: 0, events: true)
    _ = tr.apply(launch("Plan", "  waits  ", t: 0), at: 0, events: true)
    _ = tr.apply(started("a1", "Explore", t: 0.1), at: 0.1, events: true)
    _ = tr.apply(started("p1", "Plan", t: 0.2), at: 0.2, events: true)
    #expect(label(tr, 0) == "first line and 👩‍💻")   // the joiner kept, the controls gone
    _ = tr.apply(stop("a1"), at: 1, events: true)
    tr.advance(now: 4)
    #expect(tr.slots[0].key == "s1/p1")
    #expect(label(tr, 0) == "waits")
}

/// The sample replayed: each lane's label, as the panel shows them.
@Test func theSampleLabelsItsAgents() throws {
    let path = repo.appendingPathComponent("hosts/agents/sample.jsonl").path
    let lines = try LineTail.readAll(path).get().compactMap(AgentLine.parse)
    var tr = AgentTracker(slots: 8)
    var clock = AgentClock(replay: true)
    for l in lines {
        let t = clock.widgetTime(l, wallNow: 0, now: 25)
        if t > 25 { break }
        tr.advance(now: t)
        _ = tr.apply(l, at: t, events: false)
    }
    #expect(tr.texts(prefix: "agents").map(\.1) == [
        "Find the feed code", "general-purpose", "Read the hooks docs", "Plan the change",
        "Review the tail", "Review the tracker", "Review the widget", "Survey the repo",
    ])
    // b2 had no launch: it shows its type, in the slot of the agent that
    // finished first (a2, "Find the widget tests").
}

/// Codex round 1 on #556: launches no start takes are let go without a
/// session's end, and a full queue keeps its oldest, so starts still pair
/// in order.
@Test func waitingLaunchesAreBoundedAndKeepTheirOrder() {
    var tr = AgentTracker(slots: 2, pairing: 60)
    for i in 0..<5 { _ = tr.apply(launch("Explore", "old \(i)", t: Double(i), "gone"), at: Double(i), events: true) }
    #expect(tr.waitingLaunches == 5)
    _ = tr.apply(launch("Plan", "later", t: 100), at: 100, events: true)
    #expect(tr.waitingLaunches == 1)   // the other session's, a minute stale, let go
    var full = AgentTracker(slots: 1)
    for i in 0..<(AgentTracker.maxLaunches + 3) {
        _ = full.apply(launch("Explore", "L\(i)", t: 0), at: 0, events: true)
    }
    #expect(full.waitingLaunches == AgentTracker.maxLaunches)
    _ = full.apply(started("a0", "Explore", t: 1), at: 1, events: true)
    #expect(label(full, 0) == "L0")
}
