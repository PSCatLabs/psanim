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

/// Processes whose command line contains `marker`.
private func processes(matching marker: String) -> String {
    switch FeedFetcher.runCommand("ps -axo pid=,command= | grep -F -- '\(marker)' | grep -v grep || true", cwd: nil, timeout: 5) {
    case .success(let s): return s.trimmingCharacters(in: .whitespacesAndNewlines)
    case .failure(let e): return "ps failed: \(e)"
    }
}

@Test func aTimedOutPipelineIsKilledWhole() {
    // Every process of the pipeline holds the pipes; killing only the
    // shell would leave the reads waiting. Each must be gone.
    let marker = "31.4159\(Int.random(in: 1000...9999))"
    let started = Date()
    let r = FeedFetcher.runCommand("sleep \(marker) | cat | cat; echo never", cwd: nil, timeout: 0.5)
    let took = Date().timeIntervalSince(started)
    #expect(r.isFailure)
    #expect(took < 2.5)
    usleep(200_000)
    #expect(processes(matching: "sleep \(marker)") == "")
}

@Test func manyTimedOutPipelinesLeaveNothingBehind() {
    let marker = "27.1828\(Int.random(in: 1000...9999))"
    for _ in 0..<8 {
        #expect(FeedFetcher.runCommand("sleep \(marker) | cat", cwd: nil, timeout: 0.2).isFailure)
    }
    usleep(200_000)
    #expect(processes(matching: "sleep \(marker)") == "")
    // And a command still works after them.
    #expect(FeedFetcher.runCommand("echo 5", cwd: nil, timeout: 5) == .success("5\n"))
}

@Test func commandOutputIsCapped() {
    guard case .success(let out) = FeedFetcher.runCommand("head -c 1000000 /dev/zero | tr '\\0' x", cwd: nil, timeout: 10) else {
        Issue.record("expected output")
        return
    }
    #expect(out.utf8.count == FeedFetcher.outputCap)
}

@Test func aCommandRunsInItsDirectory() {
    #expect(FeedFetcher.runCommand("pwd", cwd: "/usr", timeout: 5) == .success("/usr\n"))
}

@Test func onlyHttpUrls() {
    #expect(FeedFetcher.get("file:///etc/hosts", timeout: 1).isFailure)
    #expect(FeedFetcher.get("not a url", timeout: 1).isFailure)
}

@Test func secondsSinceMidnightIsLocal() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    let d = cal.date(from: DateComponents(year: 2026, month: 11, day: 30, hour: 12, minute: 34, second: 56))!
    #expect(secondsSinceMidnight(d, calendar: cal) == 12 * 3600 + 34 * 60 + 56)
}

@Test func secondsSinceMidnightIsWallClockOnDaylightSavingDays() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "America/Los_Angeles")!
    // 2026-03-08 springs forward (02:00 -> 03:00), 2026-11-01 falls back
    // (02:00 -> 01:00): each day is 23 or 25 hours long, noon is still noon.
    for day in [(3, 8), (11, 1)] {
        let noon = cal.date(from: DateComponents(year: 2026, month: day.0, day: day.1, hour: 12))!
        #expect(secondsSinceMidnight(noon, calendar: cal) == 12 * 3600)
    }
    let afterJump = cal.date(from: DateComponents(year: 2026, month: 3, day: 8, hour: 3, minute: 30))!
    #expect(secondsSinceMidnight(afterJump, calendar: cal) == 3 * 3600 + 30 * 60)
    let fraction = cal.date(from: DateComponents(year: 2026, month: 11, day: 1, hour: 23, minute: 59, second: 59))!
        .addingTimeInterval(0.5)
    #expect(abs(secondsSinceMidnight(fraction, calendar: cal) - 86_399.5) < 1e-3)
}

@Test func secondsSinceMondayCountsFromMondayMidnight() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    // 2026-12-07 is a Monday, 2026-12-13 a Sunday.
    let mon = cal.date(from: DateComponents(year: 2026, month: 12, day: 7))!.addingTimeInterval(1.5)
    #expect(abs(secondsSinceMonday(mon, calendar: cal) - 1.5) < 1e-6)
    let wed = cal.date(from: DateComponents(year: 2026, month: 12, day: 9, hour: 9, minute: 41, second: 50))!
    let wedWeek: Double = 2 * 86400 + 9 * 3600 + 41 * 60 + 50
    #expect(secondsSinceMonday(wed, calendar: cal) == wedWeek)
    let sun = cal.date(from: DateComponents(year: 2026, month: 12, day: 13, hour: 23, minute: 59, second: 59))!
    let sunWeek: Double = 7 * 86400 - 1
    #expect(secondsSinceMonday(sun, calendar: cal) == sunWeek)
    // Monday is day 0 whatever the calendar's first weekday.
    for first in 1...7 {
        var c = cal
        c.firstWeekday = first
        #expect(secondsSinceMonday(wed, calendar: c) == wedWeek)
    }
}

@Test func secondsSinceMondayIsWallClockOnDaylightSavingDays() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "America/Los_Angeles")!
    // Both 2026 changes fall on a Sunday, day 6.
    for day in [(3, 8), (11, 1)] {
        let noon = cal.date(from: DateComponents(year: 2026, month: day.0, day: day.1, hour: 12))!
        let week: Double = 6 * 86400 + 12 * 3600
        #expect(secondsSinceMonday(noon, calendar: cal) == week)
    }
}

@Test func frameSignalsSetClockAndWeektimeFromOneDate() {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(identifier: "UTC")!
    let wed = cal.date(from: DateComponents(year: 2026, month: 12, day: 9, hour: 9, minute: 41, second: 50))!
    let clock: Double = 9 * 3600 + 41 * 60 + 50
    let week: Double = 2 * 86400 + clock
    func dict(_ s: [(String, Double)]) -> [String: Double] {
        s.reduce(into: [:]) { $0[$1.0] = $1.1 }   // a later value wins, as in the engine
    }
    let plain = dict(frameSignals(["cpu": 0.5], clockNames: [], date: wed, calendar: cal))
    #expect(plain == ["cpu": 0.5, "clock": clock, "weektime": week])
    // A clock feed under another name gets the time of day too.
    let named = dict(frameSignals([:], clockNames: ["t"], date: wed, calendar: cal))
    #expect(named == ["clock": clock, "weektime": week, "t": clock])
    // A feed named weektime wins, as a page's own signal does on the web.
    let fed = dict(frameSignals(["weektime": 3600], clockNames: [], declared: ["weektime"], date: wed, calendar: cal))
    #expect(fed["weektime"] == 3600)
    // Declared but with no value yet (a first poll not back, or failed), or
    // recorded (its readings go to the movie's track, not into `feeds`):
    // the wall clock does not set it either.
    let waiting = dict(frameSignals(["cpu": 0.5], clockNames: [], declared: ["cpu", "weektime"], date: wed, calendar: cal))
    #expect(waiting["weektime"] == nil)
    #expect(waiting["clock"] == clock)
}

// MARK: template images

/// Premultiplied white pixels at these opacities.
private func whites(_ opacities: [UInt8]) -> Data { Data(opacities.flatMap { [$0, $0, $0, $0] }) }

/// The opacities of a template image; its colour must be black.
private func opacities(_ template: Data) -> [UInt8] {
    let b = [UInt8](template)
    #expect(stride(from: 0, to: b.count, by: 4).allSatisfy { b[$0] == 0 && b[$0 + 1] == 0 && b[$0 + 2] == 0 })
    return stride(from: 3, to: b.count, by: 4).map { b[$0] }
}

/// Against its own brightest pixel, a frame drawn at half the brightness
/// is the same picture; as drawn, it is half as opaque (#607).
@Test func drawnBrightnessKeepsAFramesLoudness() {
    let loud = whites([255, 128, 0]), soft = whites([128, 64, 0])
    #expect(opacities(Template.pixels(loud, .normalized)) == [255, 64, 0])
    #expect(opacities(Template.pixels(soft, .normalized)) == [255, 64, 0])
    #expect(opacities(Template.pixels(loud, .drawn)) == [255, 128, 0])
    #expect(opacities(Template.pixels(soft, .drawn)) == [128, 64, 0])
}

/// As drawn, a pixel does not change because another one flashes.
@Test func drawnBrightnessTakesEachPixelAlone() {
    let quiet = whites([100, 40]), flash = whites([100, 255])
    #expect(opacities(Template.pixels(quiet, .normalized))[0] == 255)
    #expect(opacities(Template.pixels(flash, .normalized))[0] == 39)
    #expect(opacities(Template.pixels(quiet, .drawn))[0] == 100)
    #expect(opacities(Template.pixels(flash, .drawn))[0] == 100)
}

@Test func drawnBrightnessIsExactForEveryWhite() {
    let all = (0...255).map { UInt8($0) }
    #expect(opacities(Template.pixels(whites(all), .drawn)) == all)
}

/// The default keeps a coloured ink at full strength (a clock's amber),
/// and an empty frame empty.
@Test func normalizedBrightnessFillsTheInkOfAColouredWidget() {
    #expect(opacities(Template.pixels(Data([200, 90, 0, 255, 0, 0, 0, 0]), .normalized)) == [255, 0])
    #expect(opacities(Template.pixels(Data([200, 90, 0, 255]), .drawn)) == [107])
    #expect(opacities(Template.pixels(Data(count: 8), .normalized)) == [0, 0])
    #expect(Template.pixels(Data(), .normalized).isEmpty)
}

@Test func brightnessIsReadFromTheMenuBarsBlock() throws {
    func bar(_ block: String) throws -> SurfaceConfig {
        let json = #"{"widgets": [{"name": "v", "entry": "e", "menubar": \#(block)}]}"#
        return try HostConfig.parse(Data(json.utf8), baseDirectory: URL(fileURLWithPath: "/tmp")).widgets[0].menubar
    }
    #expect(try bar(#"{"template": true}"#).brightness == .normalized)
    #expect(try bar(#"{"template": true, "brightness": "normalized"}"#).brightness == .normalized)
    #expect(try bar(#"{"template": true, "brightness": "drawn"}"#).brightness == .drawn)
    #expect(throws: DecodingError.self) { try bar(#"{"template": true, "brightness": "bright"}"#) }
    #expect(throws: DecodingError.self) { try bar(#"{"brightness": "drawn"}"#) }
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
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "command", "command": "x", "timeout": 0}}}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "command", "command": "x", "every": 1e9}}}]}"#))
    #expect(fails(#"{"widgets": [{"name": "a", "entry": "x", "signals": {"s": {"feed": "http", "url": "file:///etc/hosts"}}}]}"#))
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

@Test func aHeldMovieKeepsAskingAtItsFpsForTheClock() {
    // Issue #230: a held movie's time stops at its end, but the clock
    // signal does not, so a clock past its duration must still be asked
    // for frames (at the held time); the engine sleeps it if it reads no
    // clock. At most one frame per frame of the fps.
    var p = FramePacer(timing: MovieTiming(duration: 1, fps: 10, loop: false, pure: true), mode: .hold, fps: 2)
    let held = p.movieTime(5)
    #expect(p.next(elapsed: 5) == held)
    #expect(p.next(elapsed: 5.2) == nil)          // same frame at 2 fps
    #expect(p.next(elapsed: 5.5) == held)         // the next one, held time
    #expect(p.next(elapsed: 5.9) == nil)
    #expect(p.next(elapsed: 100) == held)
    p.markDirty()                                  // a feed changed, mid-frame
    #expect(p.next(elapsed: 100.1) == held)
    #expect(p.framesDrawn == 4)
    #expect(p.frameSkips == 2)
    // Before its end a held movie paces as it always did.
    var q = FramePacer(timing: MovieTiming(duration: 1, fps: 10, loop: false, pure: true), mode: .hold, fps: nil)
    #expect(q.next(elapsed: 0.25) == 0.25)
    #expect(q.next(elapsed: 0.27) == nil)
    #expect(q.next(elapsed: 0.31) == 0.31)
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
    // Repeated timeouts give up: each leaves an abandoned thread behind.
    #expect(recovery(kind: "timeout", loaded: true, poisoned: false, failuresInARow: 3, timeoutsInARow: 3) == .giveUp)
    #expect(recovery(kind: "timeout", loaded: false, poisoned: false, failuresInARow: 2, timeoutsInARow: 2) == .reload(after: 4))
    // Many stuck threads in the process: reload at the longest delay.
    #expect(recovery(kind: "panic", loaded: true, poisoned: true, failuresInARow: 1, stuckThreads: 20) == .reload(after: 60))
}

extension Result {
    var isFailure: Bool {
        if case .failure = self { return true }
        return false
    }
}

@Test func aFastProducerStillTimesOut() {
    // `yes` refills the pipe faster than one read drains it; the deadline
    // must still be checked and the group killed. Bounded by `head`, so a
    // regression ends on its own (after a few seconds) instead of spinning.
    let marker = "psanim-\(Int.random(in: 100000...999999))"
    let started = Date()
    let r = FeedFetcher.runCommand("yes \(marker) | head -c 4000000000", cwd: nil, timeout: 0.5)
    let took = Date().timeIntervalSince(started)
    #expect(r.isFailure)
    #expect(took < 2)
    usleep(200_000)
    #expect(processes(matching: "yes \(marker)") == "")
}

@Test func timeoutsCountOnlyInARow() {
    // A widget that times out now and then, with frames drawn between,
    // never gives up.
    var s = FailureStreak()
    for _ in 0..<10 {
        #expect(s.failed(kind: "timeout", loaded: true, poisoned: false) != .giveUp)
        s.succeeded()
    }
    // Three in a row do.
    #expect(s.failed(kind: "timeout", loaded: true, poisoned: false) != .giveUp)
    #expect(s.failed(kind: "timeout", loaded: false, poisoned: false) != .giveUp)
    #expect(s.failed(kind: "timeout", loaded: false, poisoned: false) == .giveUp)
}

@Test func busyDoesNotResetTheTimeoutCount() {
    var s = FailureStreak()
    _ = s.failed(kind: "timeout", loaded: true, poisoned: false)
    _ = s.failed(kind: "timeout", loaded: false, poisoned: false)
    _ = s.failed(kind: "busy", loaded: true, poisoned: false)
    #expect(s.timeouts == 2)
    #expect(s.failed(kind: "timeout", loaded: false, poisoned: false) == .giveUp)
    // Another kind of failure does reset it.
    var t = FailureStreak()
    _ = t.failed(kind: "timeout", loaded: true, poisoned: false)
    _ = t.failed(kind: "limitexceeded", loaded: true, poisoned: false)
    #expect(t.timeouts == 0)
}
