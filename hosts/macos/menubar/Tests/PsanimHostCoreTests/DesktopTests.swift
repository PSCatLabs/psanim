// Desktop widgets (issue #203): the config, the remembered places, and
// the geometry the window uses.
import CoreGraphics
import Foundation
import Testing
@testable import PsanimHostCore

private func parse(_ widget: String) throws -> WidgetConfig {
    try HostConfig.parse(Data(#"{"widgets": [\#(widget)]}"#.utf8), baseDirectory: URL(fileURLWithPath: "/")).widgets[0]
}

private func fails(_ widget: String) -> Bool { (try? parse(widget)) == nil }

// MARK: config

@Test func placeDefaultsToTheMenuBar() throws {
    let w = try parse(#"{"name": "a", "entry": "x"}"#)
    #expect(w.place == [.menubar])
    #expect(w.windowPlace == nil)
    #expect(w.desktop == DesktopConfig())
    #expect(w.desktop.resize == .aspect)
    #expect(w.desktop.spaces == .all)
    #expect(!w.desktop.shadow)
    #expect(!w.desktop.clickThrough)
}

@Test func placeIsOneOrAList() throws {
    #expect(try parse(#"{"name": "a", "entry": "x", "place": "desktop"}"#).place == [.desktop])
    #expect(try parse(#"{"name": "a", "entry": "x", "place": "floating"}"#).windowPlace == .floating)
    let both = try parse(#"{"name": "a", "entry": "x", "place": ["menubar", "desktop"]}"#)
    #expect(both.place == [.menubar, .desktop])
    #expect(both.windowPlace == .desktop)
}

@Test func placeMistakes() {
    #expect(fails(#"{"name": "a", "entry": "x", "place": "dock"}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "place": []}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "place": ["desktop", "desktop"]}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "place": ["desktop", "floating"]}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "place": 3}"#))
}

@Test func theDesktopBlock() throws {
    let w = try parse(#"""
        {"name": "a", "entry": "x", "place": ["menubar", "floating"],
         "params": {"A": 1, "B": 1},
         "panel": {"height": 90, "params": {"B": 2, "C": 2}},
         "desktop": {"size": [200, 80], "params": {"C": 3}, "shadow": true, "spaces": "current",
                     "click_through": true, "resize": "free", "position": [40, 60]}}
        """#)
    let d = w.desktop
    #expect(d.size == CGSize(width: 200, height: 80))
    #expect(d.shadow && d.clickThrough)
    #expect(d.spaces == .current)
    #expect(d.resize == .free)
    #expect(d.position == CGPoint(x: 40, y: 60))
    // The widget's, then the panel's, then the desktop block's.
    #expect(w.desktopParams == ["A": "1", "B": "2", "C": "3"])
    #expect(w.desktopBox(aspect: 3) == CGSize(width: 200, height: 80))
}

@Test func theDesktopBoxFollowsThePanelHeight() throws {
    let w = try parse(#"{"name": "a", "entry": "x", "place": "desktop", "panel": {"height": 90}}"#)
    #expect(w.desktopBox(aspect: 3) == CGSize(width: 270, height: 90))
    #expect(w.desktopBox(aspect: nil) == CGSize(width: 90, height: 90))
    let h = try parse(#"{"name": "a", "entry": "x", "place": "desktop", "desktop": {"height": 50}}"#)
    #expect(h.desktopBox(aspect: 2) == CGSize(width: 100, height: 50))
    #expect(try parse(#"{"name": "a", "entry": "x", "place": "desktop"}"#).desktopBox(aspect: 1).height == 120)
}

@Test func desktopMistakes() {
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"size": [100]}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"size": [100, 0]}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"size": [100, 50], "height": 50}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"height": -1}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"spaces": "some"}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"resize": "stretch"}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"position": [1, 2, 3]}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "desktop": {"shadow": "yes"}}"#))
}

@Test func theExampleConfigsParse() throws {
    let examples = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("examples")
    let c = try HostConfig.load(examples.appendingPathComponent("widgets.json"))
    #expect(c.widgets.contains { $0.windowPlace != nil })
    _ = try HostConfig.load(examples.appendingPathComponent("selftest.json"))
    let desk = try HostConfig.load(examples.appendingPathComponent("desktop.json"))
    #expect(desk.widgets.map(\.windowPlace) == [.floating, .desktop])
    #expect(desk.widgets.allSatisfy { !$0.place.contains(.menubar) })
    // The two pachinko games: Starfall also in the menu bar, Abyss only floating (#391).
    let starfall = try HostConfig.load(examples.appendingPathComponent("pachinko.json"))
    #expect(starfall.widgets.map(\.windowPlace) == [.floating])
    let abyss = try HostConfig.load(examples.appendingPathComponent("abyss.json"))
    #expect(abyss.widgets.map(\.windowPlace) == [.floating])
    #expect(abyss.widgets.allSatisfy { !$0.place.contains(.menubar) && $0.time == .run })
    #expect(abyss.widgets[0].source?.hasSuffix("widgets/abyss.ps") == true)
}

// MARK: remembered places

private func scratchURL() -> URL {
    FileManager.default.temporaryDirectory
        .appendingPathComponent("psanim-positions-\(UUID().uuidString)/sub/desktop-widgets.json")
}

@Test func positionsRoundTrip() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    var s = PositionStore.load(url).store
    #expect(s.places.isEmpty)
    s["clock"] = SavedPlace(x: 100.5, top: 800, width: 270, height: 90, locked: true)
    s["monitor"] = SavedPlace(x: -1200, top: 400)   // on a display left of the main one
    try s.save()   // makes the directories
    let (back, problem) = PositionStore.load(url)
    #expect(problem == nil)
    #expect(back == s)
    #expect(back["clock"]?.frame == CGRect(x: 100.5, y: 710, width: 270, height: 90))
    #expect(back["monitor"]?.frame == nil)
    #expect(back["monitor"]?.locked == false)
    s["clock"] = nil
    try s.save()
    #expect(PositionStore.load(url).store["clock"] == nil)
}

@Test func anUnreadablePositionsFileStartsEmpty() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    #expect(PositionStore.load(url).problem == nil)   // missing: no complaint
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("{not json".utf8).write(to: url)
    let (s, problem) = PositionStore.load(url)
    #expect(s.places.isEmpty)
    #expect(problem != nil)
    // A file from an older or newer host with extra fields still reads.
    try Data(#"{"version": 2, "widgets": {"a": {"x": 1, "top": 2, "z": 3}}}"#.utf8).write(to: url)
    #expect(PositionStore.load(url).store["a"] == SavedPlace(x: 1, top: 2))
}

@Test func theDefaultPositionsFile() {
    #expect(PositionStore.defaultURL.path.hasSuffix("Library/Application Support/psanim/desktop-widgets.json"))
}

// MARK: geometry

@Test func fittingTheMovieInABox() {
    let r = DesktopGeometry.fit(3, in: CGRect(x: 0, y: 0, width: 300, height: 300))
    #expect(r == CGRect(x: 0, y: 100, width: 300, height: 100))
    let t = DesktopGeometry.fit(0.5, in: CGRect(x: 10, y: 0, width: 300, height: 100))
    #expect(t == CGRect(x: 135, y: 0, width: 50, height: 100))
}

@Test func renderSizes() {
    // Unknown shape: by the height.
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 50, height: 90), aspect: nil, scale: 2) == (nil, 180))
    // A box the shape of the movie, or wider: by the height.
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 270, height: 90), aspect: 3, scale: 2) == (nil, 180))
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 400, height: 90), aspect: 3, scale: 1) == (nil, 90))
    // Narrower than the movie: by the width.
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 150, height: 90), aspect: 3, scale: 2) == (300, 100))
    // Never above the library's 4096 pixels.
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 9000, height: 3000), aspect: 3, scale: 2).height == 4096)
    #expect(DesktopGeometry.renderSize(box: CGSize(width: 3000, height: 3000), aspect: 3, scale: 2).width == 4096)
}

@Test func sizeLimits() {
    let screen = CGSize(width: 1440, height: 875)
    // Free: 16 points a side at least, the screen at most.
    #expect(DesktopGeometry.clamp(CGSize(width: 2, height: 5000), aspect: 3, mode: .free, screen: screen, scale: 1)
        == CGSize(width: 16, height: 875))
    // The shape kept: the short side at least 16, the whole within the screen.
    #expect(DesktopGeometry.clamp(CGSize(width: 3, height: 1), aspect: 3, mode: .aspect, screen: screen, scale: 1)
        == CGSize(width: 48, height: 16))
    #expect(DesktopGeometry.clamp(CGSize(width: 3000, height: 1000), aspect: 3, mode: .aspect, screen: screen, scale: 1)
        == CGSize(width: 1440, height: 480))
    // A remembered box of another shape becomes the movie's shape inside it.
    #expect(DesktopGeometry.clamp(CGSize(width: 300, height: 300), aspect: 3, mode: .aspect, screen: screen, scale: 2)
        == CGSize(width: 300, height: 100))
    // At 2x the library's 4096 pixels are 2048 points.
    let big = CGSize(width: 5000, height: 3000)
    #expect(DesktopGeometry.limits(aspect: nil, mode: .free, screen: big, scale: 2).max == CGSize(width: 2048, height: 2048))
}

@Test func resizingFromAnEdgeOrCorner() {
    let start = CGRect(x: 100, y: 100, width: 300, height: 100)
    let screen = CGSize(width: 1440, height: 875)
    // The bottom-right corner, dragged right and down, shape kept: the
    // top-left corner stays put.
    let f = DesktopGeometry.resized(start, edges: [.right, .bottom], delta: CGSize(width: 150, height: -10),
                                    aspect: 3, mode: .aspect, screen: screen, scale: 2)
    #expect(f.size == CGSize(width: 450, height: 150))
    #expect(f.minX == 100 && f.maxY == 200)
    // The left edge, free: only the width, the right edge stays.
    let g = DesktopGeometry.resized(start, edges: [.left], delta: CGSize(width: 100, height: 40),
                                    aspect: 3, mode: .free, screen: screen, scale: 2)
    #expect(g == CGRect(x: 200, y: 100, width: 200, height: 100))
    // The top edge with the shape kept: the width follows the height.
    let h = DesktopGeometry.resized(start, edges: [.top], delta: CGSize(width: 0, height: 50),
                                    aspect: 3, mode: .aspect, screen: screen, scale: 2)
    #expect(h.size == CGSize(width: 450, height: 150))
    #expect(h.minY == 100)
    // Too small: held at the minimum, the anchored corner still put.
    let s = DesktopGeometry.resized(start, edges: [.left, .bottom], delta: CGSize(width: 1000, height: 1000),
                                    aspect: 3, mode: .aspect, screen: screen, scale: 2)
    #expect(s.size == CGSize(width: 48, height: 16))
    #expect(s.maxX == 400 && s.maxY == 200)
}

@Test func whichEdgesAPressGrabs() {
    let size = CGSize(width: 300, height: 100)
    #expect(ResizeEdges.at(CGPoint(x: 150, y: 50), size: size, band: 6) == [])
    #expect(ResizeEdges.at(CGPoint(x: 2, y: 50), size: size, band: 6) == [.left])
    #expect(ResizeEdges.at(CGPoint(x: 298, y: 50), size: size, band: 6) == [.right])
    #expect(ResizeEdges.at(CGPoint(x: 150, y: 99), size: size, band: 6) == [.top])
    #expect(ResizeEdges.at(CGPoint(x: 150, y: 1), size: size, band: 6) == [.bottom])
    // Corners take twice the band along the edge.
    #expect(ResizeEdges.at(CGPoint(x: 290, y: 2), size: size, band: 6) == [.right, .bottom])
    #expect(ResizeEdges.at(CGPoint(x: 2, y: 91), size: size, band: 6) == [.left, .top])
    // A view thinner than two bands is not grabbed at both sides.
    #expect(ResizeEdges.at(CGPoint(x: 5, y: 50), size: CGSize(width: 8, height: 100), band: 6) == [.right])
}

@Test func keepingAWindowOnScreen() {
    let main = CGRect(x: 0, y: 0, width: 1440, height: 875)
    let left = CGRect(x: -1920, y: 0, width: 1920, height: 1055)
    // On a screen: left alone.
    let f = CGRect(x: 100, y: 100, width: 200, height: 80)
    #expect(DesktopGeometry.keepOnScreen(f, screens: [main, left]) == f)
    // On the left display: left alone while it is there...
    let g = CGRect(x: -1000, y: 500, width: 200, height: 80)
    #expect(DesktopGeometry.keepOnScreen(g, screens: [main, left]) == g)
    // ...and on the main display, at its nearest edge, once it is gone.
    #expect(DesktopGeometry.keepOnScreen(g, screens: [main]) == CGRect(x: 0, y: 500, width: 200, height: 80))
    // Half off the right edge: moved in.
    let h = CGRect(x: 1400, y: 860, width: 200, height: 80)
    #expect(DesktopGeometry.keepOnScreen(h, screens: [main]) == CGRect(x: 1240, y: 795, width: 200, height: 80))
    // Larger than the screen: shrunk to it.
    #expect(DesktopGeometry.keepOnScreen(CGRect(x: 0, y: 0, width: 3000, height: 80), screens: [main]).width == 1440)
    // No screens (none attached yet): unchanged.
    #expect(DesktopGeometry.keepOnScreen(g, screens: []) == g)
}

@Test func firstPlaces() {
    let screen = CGRect(x: 0, y: 0, width: 1440, height: 875)
    let a = DesktopGeometry.defaultFrame(index: 0, size: CGSize(width: 270, height: 90), screen: screen)
    #expect(a == CGRect(x: 1150, y: 765, width: 270, height: 90))
    // From a config's `position`: top-left, y down from the main display's top.
    let p = DesktopGeometry.frame(position: CGPoint(x: 40, y: 60), size: CGSize(width: 100, height: 50), main: screen)
    #expect(p == CGRect(x: 40, y: 765, width: 100, height: 50))
}

@Test func whereThePictureIsDrawn() {
    let px = CGSize(width: 360, height: 120)
    // The size the window fits: 1:1, centred on the grid.
    #expect(DesktopGeometry.imageRect(pixels: px, scale: 2, bounds: CGRect(x: 0, y: 0, width: 180, height: 60))
        == CGRect(x: 0, y: 0, width: 180, height: 60))
    // A free box with room around: 1:1 in the middle.
    #expect(DesktopGeometry.imageRect(pixels: px, scale: 2, bounds: CGRect(x: 0, y: 0, width: 180, height: 100))
        == CGRect(x: 0, y: 20, width: 180, height: 60))
    // Growing, before the new size is drawn: scaled up to fit, not left small.
    #expect(DesktopGeometry.imageRect(pixels: px, scale: 2, bounds: CGRect(x: 0, y: 0, width: 360, height: 120))
        == CGRect(x: 0, y: 0, width: 360, height: 120))
    // Shrinking: scaled down.
    #expect(DesktopGeometry.imageRect(pixels: px, scale: 1, bounds: CGRect(x: 0, y: 0, width: 180, height: 60))
        == CGRect(x: 0, y: 0, width: 180, height: 60))
    // Pixels rounded down by one: still 1:1, on the grid.
    #expect(DesktopGeometry.imageRect(pixels: CGSize(width: 359, height: 120), scale: 2,
                                      bounds: CGRect(x: 0, y: 0, width: 180, height: 60))
        == CGRect(x: 0.5, y: 0, width: 179.5, height: 60))
}

@Test func aBoxOfTheMoviesShapeLoadsByHeight() {
    let a: CGFloat = 960.0 / 320.0
    let h: CGFloat = 61.7
    #expect(DesktopGeometry.renderSize(box: CGSize(width: h * a, height: h), aspect: a, scale: 2).width == nil)
}

@Test func snappingToPixels() {
    #expect(DesktopGeometry.snap(CGPoint(x: 10.3, y: 7.8), scale: 1) == CGPoint(x: 10, y: 8))
    #expect(DesktopGeometry.snap(CGPoint(x: 10.3, y: 7.8), scale: 2) == CGPoint(x: 10.5, y: 8))
}

@Test func thePointerInMovieUnits() {
    let image = CGRect(x: 10, y: 0, width: 270, height: 90)
    let units = CGSize(width: 960, height: 320)
    #expect(DesktopGeometry.pointer(CGPoint(x: 10, y: 0), image: image, units: units) == .zero)
    #expect(DesktopGeometry.pointer(CGPoint(x: 145, y: 45), image: image, units: units) == CGPoint(x: 480, y: 160))
    #expect(DesktopGeometry.pointer(CGPoint(x: 500, y: -5), image: image, units: units) == CGPoint(x: 960, y: 0))
}

// MARK: events and loops

@Test func eventRounds() {
    let loop = FramePacer(timing: MovieTiming(duration: 4, fps: 30, loop: true, pure: true), mode: nil, fps: nil)
    #expect(loop.round(3.9) == 0)
    #expect(loop.round(4.1) == 1)
    #expect(loop.round(13) == 3)
    let run = FramePacer(timing: MovieTiming(duration: 4, fps: 30, loop: true, pure: true), mode: .run, fps: nil)
    #expect(run.round(13) == 0)
}

// MARK: review fixes (PR #206)

@Test func clickThroughNeedsAMenuBarItem() throws {
    // Nothing could move it, open its menu or quit the app.
    #expect(fails(#"{"name": "a", "entry": "x", "place": "desktop", "desktop": {"click_through": true}}"#))
    #expect(fails(#"{"name": "a", "entry": "x", "place": ["floating"], "desktop": {"click_through": true}}"#))
    let ok = try parse(#"{"name": "a", "entry": "x", "place": ["menubar", "desktop"], "desktop": {"click_through": true}}"#)
    #expect(ok.desktop.clickThrough)
    // Without a window place the block is unused.
    _ = try parse(#"{"name": "a", "entry": "x", "desktop": {"click_through": true}}"#)
}

@Test func twoHostsKeepEachOthersWidgets() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    // Both read the file before either writes.
    var a = PositionStore.load(url).store
    var b = PositionStore.load(url).store
    try a.set("clock", SavedPlace(x: 1, top: 2))
    try b.set("monitor", SavedPlace(x: 3, top: 4))
    try a.set("clock", SavedPlace(x: 5, top: 6, locked: true))   // a has not seen b's monitor
    let back = PositionStore.load(url).store
    #expect(back["clock"] == SavedPlace(x: 5, top: 6, locked: true))
    #expect(back["monitor"] == SavedPlace(x: 3, top: 4))
    #expect(!FileManager.default.fileExists(atPath: a.backupURL.path))
}

@Test func writersAtTheSameMomentKeepEveryChange() throws {
    // Issue #232: each thread opens the lock file itself, so they contend as
    // two hosts would. A key per write: a lost write is never healed later.
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    let writers = 4, each = 50
    DispatchQueue.concurrentPerform(iterations: writers) { w in
        var s = PositionStore(url: url)
        for i in 0..<each { try! s.set("w\(w)-\(i)", SavedPlace(x: Double(i), top: Double(w))) }
    }
    let back = PositionStore.load(url)
    #expect(back.problem == nil)
    #expect(back.store.places.count == writers * each)
}

@Test func aWriteWaitsForTheLock() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    let s = PositionStore(url: url)
    let done = DispatchSemaphore(value: 0)
    let finished = NSLock()
    nonisolated(unsafe) var wrote = false
    try PositionStore.withLock(s.lockURL) {
        // Another host is between its read and its write.
        Thread.detachNewThread {
            var t = PositionStore(url: url)
            try! t.set("clock", SavedPlace(x: 1, top: 2))
            finished.withLock { wrote = true }
            done.signal()
        }
        Thread.sleep(forTimeInterval: 0.3)
        #expect(finished.withLock { !wrote })
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(#"{"version": 1, "widgets": {"monitor": {"x": 3, "top": 4}}}"#.utf8).write(to: url, options: .atomic)
    }
    #expect(done.wait(timeout: .now() + 10) == .success)
    #expect(PositionStore.load(url).store.places == ["clock": SavedPlace(x: 1, top: 2), "monitor": SavedPlace(x: 3, top: 4)])
}

@Test func aBadEntryIsSkippedAndTheFileKept() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    let text = #"{"version": 1, "widgets": {"good": {"x": 1, "top": 2}, "bad": {"x": "left"}}}"#
    try Data(text.utf8).write(to: url)
    var (s, problem) = PositionStore.load(url)
    #expect(s["good"] == SavedPlace(x: 1, top: 2))
    #expect(s["bad"] == nil)
    #expect(problem?.contains("bad") == true)
    // The next write keeps the good entry and the original file as .bak.
    #expect(try s.set("new", SavedPlace(x: 7, top: 8)) != nil)
    #expect(try String(contentsOf: s.backupURL, encoding: .utf8) == text)
    let back = PositionStore.load(url)
    #expect(back.problem == nil)
    #expect(back.store.places.keys.sorted() == ["good", "new"])
}

@Test func anUnreadableFileIsBackedUpBeforeItIsOverwritten() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data("{not json".utf8).write(to: url)
    var s = PositionStore.load(url).store
    try s.set("clock", SavedPlace(x: 1, top: 2))
    #expect(try String(contentsOf: s.backupURL, encoding: .utf8) == "{not json")
    #expect(PositionStore.load(url).store.places == ["clock": SavedPlace(x: 1, top: 2)])
}

private let primary = CGRect(x: 0, y: 0, width: 1440, height: 900)
private let mainVisible = CGRect(x: 0, y: 0, width: 1440, height: 875)
private let external = CGRect(x: -1920, y: 0, width: 1920, height: 1055)
private func defaultAt(_ s: CGSize) -> CGRect { DesktopGeometry.defaultFrame(index: 0, size: s, screen: mainVisible) }

@Test func theIntendedPlaceIsSavedNotTheClampedOne() {
    // Left on the external display, which is now unplugged.
    var p = DeskPlacement(saved: SavedPlace(x: -1000, top: 600, width: 300, height: 100), box: CGSize(width: 180, height: 60),
                          resize: .aspect, position: nil, primary: primary, defaultFrame: defaultAt)
    #expect(p.home == CGRect(x: -1000, y: 500, width: 300, height: 100))
    #expect(p.onScreen([mainVisible], aspect: 3) == CGRect(x: 0, y: 500, width: 300, height: 100))
    // Locking it meanwhile saves the external place, not the shown one...
    p.locked = true
    #expect(p.saved == SavedPlace(x: -1000, top: 600, width: 300, height: 100, locked: true))
    // ...and it is shown there again when the display returns.
    #expect(p.onScreen([mainVisible, external], aspect: 3) == p.home)
}

@Test func aSmallScreenShrinksTheShownSizeOnlyKeepingTheShape() {
    let p = DeskPlacement(saved: SavedPlace(x: 0, top: 1000, width: 3000, height: 1000), box: .zero,
                          resize: .aspect, position: nil, primary: primary, defaultFrame: defaultAt)
    let f = p.onScreen([mainVisible], aspect: 3)
    #expect(f.size == CGSize(width: 1440, height: 480))
    #expect(f.minX == 0 && f.maxY <= mainVisible.maxY)
    // The intended size is untouched, and saved.
    #expect(p.saved.width == 3000 && p.saved.height == 1000)
    // `free`: each side alone.
    #expect(DesktopGeometry.keepOnScreen(CGRect(x: 0, y: 0, width: 3000, height: 100), screens: [mainVisible]).size
        == CGSize(width: 1440, height: 100))
}

@Test func aMoveBeforeTheFirstLoadIsKept() {
    var p = DeskPlacement(saved: nil, box: CGSize(width: 60, height: 60), resize: .aspect, position: nil,
                          primary: primary, defaultFrame: defaultAt)
    #expect(p.isDefault)
    p.moved(to: CGRect(x: 100, y: 100, width: 60, height: 60))
    #expect(!p.isDefault)
    // The movie loads and its default place is worked out: ignored.
    p.setSize(CGSize(width: 180, height: 60))
    p.placeByDefault(defaultAt(CGSize(width: 180, height: 60)))
    #expect(p.home == CGRect(x: 100, y: 100, width: 180, height: 60))
    // A move saves the place but not the size (the config's stays in charge).
    #expect(p.saved == SavedPlace(x: 100, top: 160))
    p.resized(to: CGRect(x: 100, y: 100, width: 240, height: 80))
    #expect(p.saved == SavedPlace(x: 100, top: 180, width: 240, height: 80))
}

@Test func placementSources() {
    let box = CGSize(width: 180, height: 60)
    // `fixed` ignores a remembered size, keeps the place and the lock.
    let f = DeskPlacement(saved: SavedPlace(x: 5, top: 500, width: 999, height: 333, locked: true), box: box,
                          resize: .fixed, position: nil, primary: primary, defaultFrame: defaultAt)
    #expect(f.home == CGRect(x: 5, y: 440, width: 180, height: 60))
    #expect(f.locked && !f.sizeChosen && !f.isDefault)
    // `position`, measured from the primary display's top-left.
    let p = DeskPlacement(saved: nil, box: box, resize: .aspect, position: CGPoint(x: 40, y: 60),
                          primary: primary, defaultFrame: defaultAt)
    #expect(p.home == CGRect(x: 40, y: 780, width: 180, height: 60))
    #expect(!p.isDefault)
    let d = DeskPlacement(saved: nil, box: box, resize: .aspect, position: nil, primary: primary, defaultFrame: defaultAt)
    #expect(d.isDefault && d.home == defaultAt(box))
}

@Test func defaultPlacesStackByRealHeights() {
    #expect(DesktopGeometry.stackOffset(index: 0, heights: [0: 60, 1: 226]) == 0)
    #expect(DesktopGeometry.stackOffset(index: 1, heights: [0: 60, 1: 226]) == 80)
    #expect(DesktopGeometry.stackOffset(index: 2, heights: [0: 60, 1: 226]) == 326)
    // One before it not loaded yet (or placed elsewhere) takes no room.
    #expect(DesktopGeometry.stackOffset(index: 2, heights: [1: 226]) == 246)
    let screen = mainVisible
    let second = DesktopGeometry.defaultFrame(index: 1, size: CGSize(width: 360, height: 226), screen: screen,
                                              above: DesktopGeometry.stackOffset(index: 1, heights: [0: 60]))
    // Below the first (whose bottom is 875 - 20 - 60 = 795), a margin apart.
    #expect(second.maxY == 795 - DesktopGeometry.margin)
}

// MARK: hide, keep in front, edges, plain drag (the owner's review of #206)

@Test func hiddenAndFrontAreRemembered() throws {
    let url = scratchURL()
    defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent().deletingLastPathComponent()) }
    var s = PositionStore.load(url).store
    try s.set("clock", SavedPlace(x: 1, top: 2, hidden: true, front: true))
    try s.set("meter", SavedPlace(x: 3, top: 4, front: false))
    try s.set("plain", SavedPlace(x: 5, top: 6))
    let back = PositionStore.load(url).store
    #expect(back["clock"] == SavedPlace(x: 1, top: 2, hidden: true, front: true))
    #expect(back["meter"]?.front == false)
    #expect(back["meter"]?.hidden == false)
    #expect(back["plain"]?.front == nil)
    // Unset fields are not written; an older file reads as shown, as configured.
    let text = try String(contentsOf: url, encoding: .utf8)
    #expect(text.components(separatedBy: "\"hidden\"").count == 2)
    #expect(text.components(separatedBy: "\"front\"").count == 3)
    let old = #"{"version": 1, "widgets": {"a": {"x": 1, "top": 2, "locked": true}}}"#
    try Data(old.utf8).write(to: url)
    #expect(PositionStore.load(url).store["a"] == SavedPlace(x: 1, top: 2, locked: true, hidden: false, front: nil))
}

@Test func placementCarriesHiddenAndFront() {
    let primary = CGRect(x: 0, y: 0, width: 1440, height: 900)
    var p = DeskPlacement(saved: SavedPlace(x: 10, top: 500, hidden: true, front: false), box: CGSize(width: 60, height: 60),
                          resize: .aspect, position: nil, primary: primary, defaultFrame: { CGRect(origin: .zero, size: $0) })
    #expect(p.hidden)
    #expect(!p.floats(configured: .floating), "the user's choice wins")
    p.hidden = false
    p.front = true
    #expect(p.floats(configured: .desktop))
    #expect(p.saved == SavedPlace(x: 10, top: 500, hidden: false, front: true))
    let fresh = DeskPlacement(saved: nil, box: CGSize(width: 60, height: 60), resize: .aspect, position: nil,
                              primary: primary, defaultFrame: { CGRect(origin: .zero, size: $0) })
    #expect(!fresh.hidden)
    #expect(fresh.floats(configured: .floating))
    #expect(!fresh.floats(configured: .desktop))
}

@Test func theEdgeBandIsWideButLeavesTheMiddle() {
    #expect(DesktopGeometry.edgeBand(CGSize(width: 300, height: 100)) == 11)
    #expect(DesktopGeometry.edgeBand(CGSize(width: 300, height: 30)) == 5)   // a sixth of 30
    #expect(DesktopGeometry.edgeBand(.zero) == 0)
    let size = CGSize(width: 300, height: 100)
    let band = DesktopGeometry.edgeBand(size)
    #expect(ResizeEdges.at(CGPoint(x: 9, y: 50), size: size, band: band) == [.left])
    #expect(ResizeEdges.at(CGPoint(x: 12, y: 50), size: size, band: band) == [])
    #expect(ResizeEdges.at(CGPoint(x: 280, y: 5), size: size, band: band) == [.right, .bottom])
    #expect(DesktopGeometry.commandCorner(size) == 20)
    #expect(DesktopGeometry.commandCorner(CGSize(width: 30, height: 30)) == 10)
}

@Test func frameReadsParse() {
    let r = FrameReadSummary(json: #"{"time":true,"signals":["build","hover"],"events":["click"],"complete":true}"#)
    #expect(r == FrameReadSummary(time: true, signals: ["build", "hover"], events: ["click"], complete: true))
    #expect(FrameReadSummary(json: "") == nil)
    #expect(FrameReadSummary(json: "{}") == nil)
}

@Test func aPlainDragMovesOnlyAMovieThatIgnoresThePointer() {
    var u = PointerUse()
    #expect(!u.plainDragMoves, "unknown until a frame is seen")
    u.note(nil)
    #expect(!u.plainDragMoves)
    u.note(FrameReadSummary(time: true, signals: ["cpu"], events: []))
    #expect(u.plainDragMoves)
    #expect(u.watching)
    // One frame that reads the pointer is enough, for good.
    u.note(FrameReadSummary(signals: ["cpu", "mousex"]))
    #expect(!u.plainDragMoves)
    #expect(!u.watching)
    u.note(FrameReadSummary(signals: ["cpu"]))
    #expect(!u.plainDragMoves)
    for reads in [FrameReadSummary(signals: ["hover"]), FrameReadSummary(signals: ["mousedown"]),
                  FrameReadSummary(events: ["click"]), FrameReadSummary(events: ["hit.deploy"]),
                  FrameReadSummary(complete: false)] {
        var v = PointerUse()
        v.note(reads)
        #expect(!v.plainDragMoves, "\(reads)")
    }
}

@Test func aPressOnARegionIsToldOnItsOwnTrack() {
    // #655: psanim_hits's answer, topmost first, and the track it adds to.
    #expect(HitEvent.names(json: #"["ok","panel"]"#) == ["ok", "panel"])
    #expect(HitEvent.names(json: #"["a \"quoted\" name","\u00e9t\u00e9"]"#) == [#"a "quoted" name"#, "été"])
    #expect(HitEvent.names(json: "[]").isEmpty)
    #expect(HitEvent.names(json: "").isEmpty)
    #expect(HitEvent.names(json: "{}").isEmpty)
    #expect(HitEvent.track("deploy") == "hit.deploy")
    // A movie that reads only its regions' tracks uses the pointer; one
    // that reads another dotted track does not.
    #expect(PointerUse.isPointerEvent("hit.deploy"))
    #expect(PointerUse.isPointerEvent("click"))
    #expect(!PointerUse.isPointerEvent("audio.onset"))
    #expect(!PointerUse.isPointerEvent("hit"))
}

@Test func whatAPressDoes() {
    let edge: ResizeEdges = [.right]
    #expect(PressAction.of(edges: edge, command: false, locked: false, plainMoves: false) == .resize(edge))
    #expect(PressAction.of(edges: [], command: true, locked: false, plainMoves: false) == .move)
    #expect(PressAction.of(edges: [], command: false, locked: false, plainMoves: false) == .movie)
    #expect(PressAction.of(edges: [], command: false, locked: false, plainMoves: true) == .move)
    // Locked widgets never move or resize.
    #expect(PressAction.of(edges: edge, command: false, locked: true, plainMoves: true) == .movie)
    #expect(PressAction.of(edges: [], command: true, locked: true, plainMoves: true) == .none)
    #expect(PressAction.of(edges: [], command: false, locked: true, plainMoves: true) == .movie)
}

// MARK: the pointer anywhere (#215)

@Test func thePointerAnywhereIsInTheMovieUnitsFromThePicturesCorner() {
    // A 240x120 movie shown at 120x60 points, its picture's corner at (1000, 500) on screen.
    let picture = CGRect(x: 1000, y: 500, width: 120, height: 60)
    let units = CGSize(width: 240, height: 120)
    func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint? {
        DesktopGeometry.pointerAnywhere(CGPoint(x: x, y: y), picture: picture, units: units)
    }
    #expect(at(1000, 500) == .zero)
    #expect(at(1060, 530) == CGPoint(x: 120, y: 60))          // the middle
    #expect(at(1120, 560) == CGPoint(x: 240, y: 120))         // the far corner
    // Outside, not clamped: left and below are negative, right and above past the size.
    #expect(at(900, 470) == CGPoint(x: -200, y: -60))
    #expect(at(1300, 800) == CGPoint(x: 600, y: 600))
    // On another screen to the left (negative screen coordinates).
    #expect(at(-500, 530) == CGPoint(x: -3000, y: 60))
    #expect(DesktopGeometry.pointerAnywhere(.zero, picture: .zero, units: units) == nil)
    #expect(DesktopGeometry.pointerAnywhere(.zero, picture: picture, units: .zero) == nil)
}

@Test func aMenuBarPictureIsCentredInItsButton() {
    let r = DesktopGeometry.centred(CGSize(width: 40, height: 20), in: CGRect(x: 100, y: 870, width: 52, height: 24))
    #expect(r == CGRect(x: 106, y: 872, width: 40, height: 20))
}

@Test func thePointerIsRecordedWhenItMovesWithTheOldPlaceBeforeIt() {
    var r = PointerRecorder()
    func names(_ x: [(String, Double, Double)]) -> [String] { x.map { "\($0.0) \($0.1) \($0.2)" } }
    #expect(names(r.readings(at: 1, CGPoint(x: 10, y: 20))) == ["pointerx 1.0 10.0", "pointery 1.0 20.0"])
    #expect(r.readings(at: 1.5, CGPoint(x: 10, y: 20)).isEmpty)          // still: nothing new
    #expect(names(r.readings(at: 2, CGPoint(x: 30, y: 20))) ==
        ["pointerx 1.5 10.0", "pointery 1.5 20.0", "pointerx 2.0 30.0", "pointery 2.0 20.0"])
    // Moving again on the next frame: no extra reading for the place it just left.
    #expect(names(r.readings(at: 2.1, CGPoint(x: 31, y: 20))) == ["pointerx 2.1 31.0", "pointery 2.1 20.0"])
    // A loop's new round goes back in time: start the track again, even when still.
    #expect(names(r.readings(at: 0.1, CGPoint(x: 31, y: 20))) == ["pointerx 0.1 31.0", "pointery 0.1 20.0"])
    // A new round after a long rest: earlier than the last frame, though later than the last reading.
    var q = PointerRecorder()
    _ = q.readings(at: 0, CGPoint(x: 5, y: 5))
    _ = q.readings(at: 0.02, CGPoint(x: 6, y: 5))
    #expect(q.readings(at: 59.99, CGPoint(x: 6, y: 5)).isEmpty)
    // A reading before every recorded one restarts the track, then where it is.
    #expect(names(q.readings(at: 0.03, CGPoint(x: 6, y: 5))) ==
        ["pointerx -0.98 6.0", "pointery -0.98 5.0", "pointerx 0.03 6.0", "pointery 0.03 5.0"])
}

// MARK: a free window's shape (#388)

@Test func onlyAFreeWindowPassesItsShape() {
    let wide = CGSize(width: 640, height: 270)
    // The shape, to six places, as the full-screen window passes the screen's.
    #expect(DesktopGeometry.shapeParam(box: wide, mode: .free, own: nil, given: true) == "2.370370")
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 320, height: 568), mode: .free, own: 2, given: false) == "0.563380")
    // An `aspect` window keeps the movie's shape and a `fixed` one never
    // changes: nothing is passed, at any box, so what they load is unchanged.
    for box in [wide, CGSize(width: 360, height: 180), CGSize(width: 16, height: 900), CGSize(width: 1, height: 1)] {
        for own in [nil, 2.0] as [CGFloat?] {
            for given in [true, false] {
                #expect(DesktopGeometry.shapeParam(box: box, mode: .aspect, own: own, given: given) == nil)
                #expect(DesktopGeometry.shapeParam(box: box, mode: .fixed, own: own, given: given) == nil)
            }
        }
    }
    // No box yet.
    #expect(DesktopGeometry.shapeParam(box: .zero, mode: .free, own: nil, given: true) == nil)
}

@Test func aFreeWindowOfTheMoviesOwnShapeLoadsAsBefore() {
    // The first load has no shape to pass yet when the size is not chosen.
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 360, height: 180), mode: .free, own: nil, given: false) == nil)
    // Once the movie's own shape is known, a window of it (to 1%) passes none:
    // no load again for nothing, and the default picture is the one it was.
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 360, height: 180), mode: .free, own: 2, given: false) == nil)
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 720, height: 359), mode: .free, own: 2, given: false) == nil)
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 720, height: 340), mode: .free, own: 2, given: false) == "2.117647")
    // A window of a chosen size passes it even when it is 2:1.
    #expect(DesktopGeometry.shapeParam(box: CGSize(width: 360, height: 180), mode: .free, own: nil, given: true) == "2.000000")
}

@Test func aFreeWindowStaysWithinTheShapesAVisualizerTakes() {
    // A sliver of a window: the shape is passed as it is. A visualizer holds
    // it to 0.2 to 5 (`vizsize`), so its picture is not that shape and is
    // fitted, not stretched.
    let sliver = CGSize(width: 16, height: 900)
    #expect(DesktopGeometry.shapeParam(box: sliver, mode: .free, own: 2, given: false) == "0.017778")
    let picture = CGSize(width: 36, height: 180)   // 0.2: a canvas of 36 by 180 units
    let r = DesktopGeometry.imageRect(pixels: picture, scale: 1, bounds: CGRect(origin: .zero, size: sliver), mode: .free)
    #expect(r.size.width == 16 && abs(r.size.height - 80) < 0.001)
}

/// What the library makes of `wanted` for a movie of shape `m`: the width
/// given, or the height, and the other from the shape.
private func loaded(_ wanted: (width: Int?, height: Int), shape m: CGFloat) -> CGSize {
    if let w = wanted.width { return CGSize(width: CGFloat(w), height: (CGFloat(w) / m).rounded()) }
    return CGSize(width: (CGFloat(wanted.height) * m).rounded(), height: CGFloat(wanted.height))
}

@Test func aVisualizerLaidOutToAFreeWindowFillsIt() {
    // A visualizer takes /Aspect and makes a canvas 180 units on the short
    // side and the long side rounded to whole units (`vizsize`): the shape
    // is a hair off the window's. The window shows it over the whole of it.
    for (w, h, scale) in [(640.0, 270.0, 2.0), (800, 450, 2), (900, 380, 1), (320, 568, 2), (500, 500, 2), (1200, 300, 1),
                          (333, 777, 2), (700, 291, 2)] as [(CGFloat, CGFloat, CGFloat)]
    {
        let box = CGSize(width: w, height: h)
        let a = w / h
        #expect(DesktopGeometry.shapeParam(box: box, mode: .free, own: 2, given: false) != nil)
        let canvas = a >= 1 ? CGSize(width: (180 * a).rounded(), height: 180) : CGSize(width: 180, height: (180 / a).rounded())
        let m = canvas.width / canvas.height
        let wanted = DesktopGeometry.renderSize(box: box, aspect: m, scale: scale)
        let px = loaded(wanted, shape: m)
        #expect(DesktopGeometry.isLoadedAt(wanted, pixelWidth: Int(px.width), pixelHeight: Int(px.height)))
        let r = DesktopGeometry.imageRect(pixels: px, scale: scale, bounds: CGRect(origin: .zero, size: box), mode: .free)
        // Within a point of the window all round, or stretched to all of it.
        #expect(r.width >= w - 1 && r.height >= h - 1, "\(box) at \(scale): \(r)")
        // Crisp: never more than a pixel or so from 1:1.
        #expect(abs(px.width / scale - w) <= w * 0.011 && abs(px.height / scale - h) <= h * 0.011)
    }
    // The same window of a movie that ignores the shape: fitted, not stretched.
    let box = CGSize(width: 640, height: 270)
    let wanted = DesktopGeometry.renderSize(box: box, aspect: 2, scale: 2)
    let px = loaded(wanted, shape: 2)
    let fitted = DesktopGeometry.imageRect(pixels: px, scale: 2, bounds: CGRect(origin: .zero, size: box), mode: .free)
    #expect(fitted.size == CGSize(width: 540, height: 270))
    // An `aspect` window never stretches.
    let almost = CGSize(width: 840, height: 360)   // 420x180 units at 2x
    let off = DesktopGeometry.imageRect(pixels: almost, scale: 2, bounds: CGRect(x: 0, y: 0, width: 424, height: 180), mode: .aspect)
    #expect(off != CGRect(x: 0, y: 0, width: 424, height: 180))
    #expect(DesktopGeometry.imageRect(pixels: almost, scale: 2, bounds: CGRect(x: 0, y: 0, width: 424, height: 180), mode: .free)
        == CGRect(x: 0, y: 0, width: 424, height: 180))
}

@Test func aMovieOfAnotherShapeIsOpenedAgainAtTheSizeThatFills() {
    // Loaded by height before its shape is known (a box of 500 by 200 at 2x):
    // 400 pixels high.
    let box = CGSize(width: 500, height: 200)
    let first = DesktopGeometry.renderSize(box: box, aspect: nil, scale: 2)
    #expect(first.width == nil && first.height == 400)
    // The movie is 3:1 (laid out to a shape, or its own): by height it is
    // 1200 wide, past the window, so it is loaded again by the width.
    let wide = DesktopGeometry.renderSize(box: box, aspect: 3, scale: 2)
    #expect(wide.width == 1000 && !DesktopGeometry.isLoadedAt(wide, pixelWidth: 1200, pixelHeight: 400))
    // 5:2, the window's own: the size it was loaded at.
    #expect(DesktopGeometry.isLoadedAt(DesktopGeometry.renderSize(box: box, aspect: 2.5, scale: 2),
                                       pixelWidth: 1000, pixelHeight: 400))
    // Within a pixel is the size.
    #expect(DesktopGeometry.isLoadedAt((width: 800, height: 400), pixelWidth: 801, pixelHeight: 1))
    #expect(!DesktopGeometry.isLoadedAt((width: nil, height: 400), pixelWidth: 1000, pixelHeight: 398))
}
