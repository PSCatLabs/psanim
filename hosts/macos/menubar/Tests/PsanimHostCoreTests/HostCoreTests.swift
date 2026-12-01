import Foundation
import Testing
@testable import PsanimHostCore

// MARK: feed values

@Test func numbersReadAsNumbers() {
    #expect(feedValue(" 42\n", map: [:], otherwise: nil) == .success(42))
    #expect(feedValue("-1.5", map: [:], otherwise: nil) == .success(-1.5))
    #expect(feedValue("\"3\"", map: [:], otherwise: nil) == .success(3))
}

@Test func textGoesThroughTheMap() {
    let map = ["success": 0.0, "failure": 100]
    #expect(feedValue("success\n", map: map, otherwise: nil) == .success(0))
    #expect(feedValue("\"failure\"", map: map, otherwise: nil) == .success(100))
    #expect(feedValue("FAILURE", map: map, otherwise: nil) == .success(100))   // case ignored when no exact key
    #expect(feedValue("in_progress", map: map, otherwise: 80) == .success(80))
    #expect(feedValue("true", map: [:], otherwise: nil) == .success(1))
    #expect(feedValue("false", map: [:], otherwise: nil) == .success(0))
}

@Test func theMapWinsOverANumber() {
    #expect(feedValue("1", map: ["1": 50], otherwise: nil) == .success(50))
}

@Test func unknownTextWithoutADefaultIsAnError() {
    guard case .failure(let e) = feedValue("weird", map: ["a": 1], otherwise: nil) else {
        Issue.record("expected an error")
        return
    }
    #expect(e.message.contains("weird"))
    #expect(feedValue("", map: [:], otherwise: nil).isFailure)
    #expect(feedValue("nan", map: [:], otherwise: nil).isFailure)
}

@Test func jsonKeyPaths() throws {
    let json = try JSONSerialization.jsonObject(with: Data(#"{"a": {"b": [10, {"c": "x"}]}, "n": 3}"#.utf8))
    #expect(jsonLookup(json, path: "n") as? Int == 3)
    #expect(jsonLookup(json, path: "a.b.0") as? Int == 10)
    #expect(jsonLookup(json, path: "a.b.1.c") as? String == "x")
    #expect(jsonLookup(json, path: "a.b.2") == nil)
    #expect(jsonLookup(json, path: "a.z") == nil)
    #expect(jsonLookup(json, path: nil) != nil)
}

@Test func httpBodies() {
    let body = Data(#"{"current": {"temp": 21.5, "sky": "rain", "ok": true}, "list": [{"conclusion": "failure"}]}"#.utf8)
    #expect(httpFeedValue(body, path: "current.temp", map: [:], otherwise: nil) == .success(21.5))
    #expect(httpFeedValue(body, path: "current.sky", map: ["rain": 2], otherwise: nil) == .success(2))
    #expect(httpFeedValue(body, path: "current.ok", map: [:], otherwise: nil) == .success(1))
    #expect(httpFeedValue(body, path: "list.0.conclusion", map: ["failure": 100], otherwise: nil) == .success(100))
    #expect(httpFeedValue(body, path: "current", map: [:], otherwise: nil).isFailure)
    #expect(httpFeedValue(body, path: "missing", map: [:], otherwise: nil).isFailure)
    #expect(httpFeedValue(Data("<html>".utf8), path: nil, map: [:], otherwise: nil).isFailure)
    #expect(httpFeedValue(Data("7".utf8), path: nil, map: [:], otherwise: nil) == .success(7))
}

@Test func commandFeeds() {
    #expect(FeedFetcher.runCommand("echo 12", cwd: nil, timeout: 5) == .success("12\n"))
    let fail = FeedFetcher.runCommand("echo oops >&2; exit 3", cwd: nil, timeout: 5)
    guard case .failure(let e) = fail else {
        Issue.record("expected an error")
        return
    }
    #expect(e.message.contains("exited 3"))
    #expect(e.message.contains("oops"))
}

@Test func aCommandPastItsTimeoutIsStopped() {
    let started = Date()
    let r = FeedFetcher.runCommand("sleep 10", cwd: nil, timeout: 0.5)
    #expect(r.isFailure)
    #expect(Date().timeIntervalSince(started) < 4)
}

@Test func secondsSinceMidnightIsLocal() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    let d = cal.date(from: DateComponents(year: 2026, month: 11, day: 30, hour: 12, minute: 34, second: 56))!
    #expect(secondsSinceMidnight(d, calendar: cal) == 12 * 3600 + 34 * 60 + 56)
}

// MARK: config

@Test func configParses() throws {
    let json = """
        {"widgets": [
          {"name": "clock", "entry": "clock-digital", "time": "run", "fps": 2,
           "params": {"Signal": "clock", "Seconds": 0, "Blink": true},
           "menubar": {"template": true, "params": {"Panel": 0}},
           "panel": {"height": 90, "params": {"Seconds": 1}},
           "signals": {"clock": {"feed": "clock"}}},
          {"name": "ci", "source": "w/light.ps",
           "signals": {"build": {"feed": "command", "command": "echo 1", "every": 30,
                                 "map": {"success": 0}, "default": 80}},
           "timeout_ms": 400}
        ]}
        """
    let c = try HostConfig.parse(Data(json.utf8), baseDirectory: URL(fileURLWithPath: "/tmp/cfg"))
    #expect(c.widgets.count == 2)
    let clock = c.widgets[0]
    #expect(clock.time == .run)
    #expect(clock.menubar.template)
    #expect(clock.params(for: clock.menubar) == ["Signal": "clock", "Seconds": "0", "Blink": "true", "Panel": "0"])
    #expect(clock.params(for: clock.panel)["Seconds"] == "1")
    #expect(clock.panel.height == 90)
    #expect(clock.timeoutMs == 1000)
    let ci = c.widgets[1]
    #expect(c.sourceURL(ci)?.path == "/tmp/cfg/w/light.ps")
    #expect(ci.timeoutMs == 400)
    let feed = ci.signals["build"]!
    #expect(feed.feed == .command)
    #expect(feed.every == 30)
    #expect(feed.timeout == 30)
    #expect(feed.otherwise == 80)
}

@Test func configErrors() {
    func fails(_ s: String) -> Bool {
        (try? HostConfig.parse(Data(s.utf8), baseDirectory: URL(fileURLWithPath: "/"))) == nil
    }
    #expect(fails(#"{"widgets": [{"name": "a"}]}"#))                                          // no program
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "source": "y"}]}"#))             // both
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x"}, {"name": "a", "entry": "y"}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "params": {"C": [1, 0, 0]}}]}"#)) // arrays
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "command"}}}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "http"}}}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "command", "command": "x", "every": 0.1}}}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "time": "sometimes"}]}"#))
}

@Test func theFallbackConfigParses() throws {
    let c = try HostConfig.parse(Data(HostConfig.fallbackJSON.utf8), baseDirectory: URL(fileURLWithPath: "/"))
    #expect(c.widgets.map(\.name) == ["clock"])
}

// MARK: pacing (web/widget.js, #step)

@Test func timeModes() {
    let t = MovieTiming(duration: 4, fps: 30, loop: true, pure: true)
    #expect(FramePacer(timing: t, mode: nil, fps: nil).mode == .loop)
    #expect(FramePacer(timing: MovieTiming(duration: 4, fps: 30, loop: false, pure: true), mode: nil, fps: nil).mode == .hold)
    #expect(FramePacer(timing: t, mode: .loop, fps: nil).movieTime(9) == 1)
    #expect(FramePacer(timing: t, mode: .run, fps: nil).movieTime(9) == 9)
    #expect(FramePacer(timing: t, mode: .hold, fps: nil).movieTime(9) < 4)
}

@Test func fpsIsCappedAtTheMovies() {
    let t = MovieTiming(duration: 4, fps: 30, loop: true, pure: true)
    #expect(FramePacer(timing: t, mode: nil, fps: 120).fps == 30)
    #expect(FramePacer(timing: t, mode: nil, fps: 2).fps == 2)
    #expect(FramePacer(timing: t, mode: nil, fps: 0).fps == 30)
}

@Test func sameFrameIsSkippedUntilAnInputChanges() {
    var p = FramePacer(timing: MovieTiming(duration: 86400, fps: 30, loop: false, pure: true), mode: .run, fps: 2)
    #expect(p.next(elapsed: 0.0) == 0.0)         // the first tick always draws
    #expect(p.next(elapsed: 0.1) == nil)          // same frame at 2 fps
    #expect(p.next(elapsed: 0.49) == nil)
    #expect(p.next(elapsed: 0.5) == 0.5)          // the next frame
    p.markDirty()                                  // a feed set a signal
    #expect(p.next(elapsed: 0.6) == 0.6)
    #expect(p.next(elapsed: 0.7) == nil)
    #expect(p.framesDrawn == 3)
    #expect(p.frameSkips == 3)
}

@Test func busySkipsWithoutUsingTheChange() {
    var p = FramePacer(timing: MovieTiming(duration: 10, fps: 30, loop: false, pure: true), mode: .run, fps: nil)
    _ = p.next(elapsed: 0)
    p.markDirty()
    #expect(p.next(elapsed: 0.01, busy: true) == nil)
    #expect(p.next(elapsed: 0.01) != nil)        // still dirty after the busy tick
}

@Test func aHeldMovieStopsDrawingAtItsEnd() {
    var p = FramePacer(timing: MovieTiming(duration: 1, fps: 10, loop: false, pure: true), mode: .hold, fps: nil)
    #expect(p.next(elapsed: 5) != nil)
    #expect(p.next(elapsed: 6) == nil)
    #expect(p.next(elapsed: 100) == nil)
}

@Test func aNewLoopRoundDrawsEvenOnTheSameFrame() {
    // A one-frame loop: the frame number is always 0.
    var p = FramePacer(timing: MovieTiming(duration: 1, fps: 1, loop: true, pure: true), mode: .loop, fps: nil)
    #expect(p.next(elapsed: 0.2) != nil)
    #expect(p.next(elapsed: 0.7) == nil)
    #expect(p.next(elapsed: 1.2) != nil)         // round 1
}

@Test func aStatefulMovieRendersAtItsTicks() {
    var p = FramePacer(timing: MovieTiming(duration: 10, fps: 10, loop: false, pure: false), mode: .run, fps: nil)
    #expect(p.next(elapsed: 0.37) == 0.3)
}

// MARK: recovery

@Test func recoveryByKind() {
    #expect(recovery(kind: "timeout", loaded: true, poisoned: false, failuresInARow: 1) == .reload(after: 2))
    #expect(recovery(kind: "panic", loaded: true, poisoned: true, failuresInARow: 2) == .reload(after: 4))
    #expect(recovery(kind: "busy", loaded: true, poisoned: false, failuresInARow: 9) == .retryFrame(after: 5))
    #expect(recovery(kind: "limitexceeded", loaded: true, poisoned: false, failuresInARow: 1) == .retryFrame(after: 2))
    #expect(recovery(kind: "syntaxerror", loaded: false, poisoned: false, failuresInARow: 3) == .reload(after: 8))
    #expect(backoff(20) == 60)
}

extension Result {
    var isFailure: Bool {
        if case .failure = self { return true }
        return false
    }
}
