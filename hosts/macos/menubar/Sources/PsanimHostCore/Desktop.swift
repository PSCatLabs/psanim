// Widgets on the desktop (issue #203): where a widget lives, how its
// window looks and resizes, the positions and sizes remembered across
// launches, and the geometry (fitting, keeping on screen, the pointer in
// movie units). No AppKit here, so `swift test` covers it.
import CoreGraphics
import Foundation

/// Where a widget is shown. A widget may be in the menu bar and on the
/// desktop (or floating) at once.
public enum Place: String, Decodable, CaseIterable {
    /// A status item in the menu bar, with its panel (the default).
    case menubar
    /// A window on the desktop, below other windows.
    case desktop
    /// A window above other windows.
    case floating
}

/// Which Spaces a desktop widget is on.
public enum Spaces: String, Decodable {
    case all, current
}

/// How a desktop widget may be resized.
public enum ResizeMode: String, Decodable {
    /// Keep the movie's shape (the default).
    case aspect
    /// Any box; the movie is fitted inside it, transparent around.
    case free
    /// Not resizable.
    case fixed
}

/// `place`: one place or a list of them.
struct PlaceList: Decodable {
    var places: [Place]

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let one = try? c.decode(Place.self) {
            places = [one]
            return
        }
        guard let many = try? c.decode([Place].self) else {
            throw DecodingError.dataCorruptedError(
                in: c, debugDescription: "`place` is \(Place.allCases.map(\.rawValue).joined(separator: ", ")), or a list of them")
        }
        places = many
    }
}

/// The `desktop` block: the widget's window on the desktop or floating.
public struct DesktopConfig: Decodable, Equatable {
    /// A box in points the movie is fitted into (its shape kept).
    public var size: CGSize?
    /// Height in points, when there is no `size` (default: the panel's).
    public var height: Double?
    /// Parameters over the widget's and the panel's.
    public var params: [String: ParamValue]
    /// A window shadow (default none).
    public var shadow: Bool
    public var spaces: Spaces
    /// Ignore the mouse entirely: clicks go to the window beneath.
    public var clickThrough: Bool
    public var resize: ResizeMode
    /// The first position, the top-left corner in points from the top-left
    /// of the main display, until the widget is moved (the move is remembered).
    public var position: CGPoint?

    public init(size: CGSize? = nil, height: Double? = nil, params: [String: ParamValue] = [:], shadow: Bool = false,
                spaces: Spaces = .all, clickThrough: Bool = false, resize: ResizeMode = .aspect, position: CGPoint? = nil)
    {
        self.size = size
        self.height = height
        self.params = params
        self.shadow = shadow
        self.spaces = spaces
        self.clickThrough = clickThrough
        self.resize = resize
        self.position = position
    }

    enum CodingKeys: String, CodingKey {
        case size, height, params, shadow, spaces, resize, position
        case clickThrough = "click_through"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        func pair(_ key: CodingKeys, positive: Bool) throws -> [Double]? {
            guard let v = try c.decodeIfPresent([Double].self, forKey: key) else { return nil }
            guard v.count == 2, v.allSatisfy({ $0.isFinite && (!positive || $0 > 0) }) else {
                throw DecodingError.dataCorruptedError(
                    forKey: key, in: c, debugDescription: "`\(key.rawValue)` is [width, height]\(positive ? ", both above 0" : "")")
            }
            return v
        }
        size = try pair(.size, positive: true).map { CGSize(width: $0[0], height: $0[1]) }
        position = try pair(.position, positive: false).map { CGPoint(x: $0[0], y: $0[1]) }
        height = try c.decodeIfPresent(Double.self, forKey: .height)
        params = try c.decodeIfPresent([String: ParamValue].self, forKey: .params) ?? [:]
        shadow = try c.decodeIfPresent(Bool.self, forKey: .shadow) ?? false
        spaces = try c.decodeIfPresent(Spaces.self, forKey: .spaces) ?? .all
        clickThrough = try c.decodeIfPresent(Bool.self, forKey: .clickThrough) ?? false
        resize = try c.decodeIfPresent(ResizeMode.self, forKey: .resize) ?? .aspect
        if let h = height, !(h > 0 && h.isFinite) {
            throw DecodingError.dataCorruptedError(forKey: .height, in: c, debugDescription: "`height` is above 0")
        }
        if size != nil && height != nil {
            throw DecodingError.dataCorruptedError(forKey: .height, in: c, debugDescription: "give `size` or `height`, not both")
        }
    }
}

// MARK: remembered positions

/// One widget's window as the user left it: the top-left corner and the
/// size in points (Cocoa's global coordinates: y up, from the main
/// display's bottom-left), whether it is locked, whether it is hidden, and
/// whether it is kept in front of other windows (nil: as the config's
/// `place` says).
public struct SavedPlace: Codable, Equatable {
    public var x: Double
    /// The window's top edge.
    public var top: Double
    public var width: Double?
    public var height: Double?
    public var locked: Bool
    /// Hidden from its menu ("Hide") until shown again.
    public var hidden: Bool
    /// "Keep in Front": true floating, false on the desktop; nil until the
    /// user chooses, when the config's `place` decides.
    public var front: Bool?

    public init(x: Double, top: Double, width: Double? = nil, height: Double? = nil, locked: Bool = false,
                hidden: Bool = false, front: Bool? = nil)
    {
        self.x = x
        self.top = top
        self.width = width
        self.height = height
        self.locked = locked
        self.hidden = hidden
        self.front = front
    }

    enum CodingKeys: String, CodingKey { case x, top, width, height, locked, hidden, front }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        x = try c.decode(Double.self, forKey: .x)
        top = try c.decode(Double.self, forKey: .top)
        width = try c.decodeIfPresent(Double.self, forKey: .width)
        height = try c.decodeIfPresent(Double.self, forKey: .height)
        locked = try c.decodeIfPresent(Bool.self, forKey: .locked) ?? false
        hidden = try c.decodeIfPresent(Bool.self, forKey: .hidden) ?? false
        front = try c.decodeIfPresent(Bool.self, forKey: .front)
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(x, forKey: .x)
        try c.encode(top, forKey: .top)
        try c.encodeIfPresent(width, forKey: .width)
        try c.encodeIfPresent(height, forKey: .height)
        try c.encode(locked, forKey: .locked)
        // Written only when set, so a file stays as it was for a widget
        // never hidden or switched.
        if hidden { try c.encode(true, forKey: .hidden) }
        try c.encodeIfPresent(front, forKey: .front)
    }

    /// The window frame this describes (bottom-left origin).
    public var frame: CGRect? {
        guard let w = width, let h = height, w > 0, h > 0 else { return nil }
        return CGRect(x: x, y: top - h, width: w, height: h)
    }
}

/// The positions file: one entry per widget name. A missing file is an
/// empty store; an unreadable one too, and an unreadable entry is skipped,
/// the rest kept. A change is written by reading the file again and
/// replacing only that widget's entry (`set`), so two hosts running at once
/// keep each other's widgets; a file that could not be read whole is first
/// copied to `<file>.bak`. Each write holds an exclusive `flock` on
/// `<file>.lock` from that read to the write (issue #232): without it, two
/// hosts writing at the same moment could each write a file without the
/// other's change.
public struct PositionStore: Equatable {
    public let url: URL
    public private(set) var places: [String: SavedPlace]

    public init(url: URL, places: [String: SavedPlace] = [:]) {
        self.url = url
        self.places = places
    }

    struct File: Encodable {
        var version: Int
        var widgets: [String: SavedPlace]
    }

    /// The file as read: entries that do not decode are nil.
    struct LenientFile: Decodable {
        var widgets: [String: Lenient]
    }

    struct Lenient: Decodable {
        var place: SavedPlace?
        init(from decoder: Decoder) throws { place = try? SavedPlace(from: decoder) }
    }

    /// What reading the file gave: its entries, and whether any part of an
    /// existing file could not be read (`problem`), which a write would lose.
    struct Reading {
        var places: [String: SavedPlace] = [:]
        var problem: String?
    }

    /// ~/Library/Application Support/psanim/desktop-widgets.json
    public static var defaultURL: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support")
        return base.appendingPathComponent("psanim/desktop-widgets.json")
    }

    /// Where an unreadable file is kept before it is overwritten.
    public var backupURL: URL { url.appendingPathExtension("bak") }

    static func read(_ url: URL) -> Reading {
        guard let data = try? Data(contentsOf: url) else { return Reading() }
        do {
            let f = try JSONDecoder().decode(LenientFile.self, from: data)
            var r = Reading()
            var bad: [String] = []
            for (name, e) in f.widgets {
                if let p = e.place { r.places[name] = p } else { bad.append(name) }
            }
            if !bad.isEmpty {
                r.problem = "\(url.path): skipped the unreadable entries for \(bad.sorted().joined(separator: ", "))"
            }
            return r
        } catch {
            return Reading(places: [:], problem: "cannot read \(url.path) (\(error)); starting from the default places")
        }
    }

    /// The store at `url`; `problem` says what of an existing file was not read.
    public static func load(_ url: URL) -> (store: PositionStore, problem: String?) {
        let r = read(url)
        return (PositionStore(url: url, places: r.places), r.problem)
    }

    public subscript(name: String) -> SavedPlace? {
        get { places[name] }
        set { places[name] = newValue }
    }

    /// The lock file beside the positions file. The positions file itself
    /// cannot be locked: each write replaces it with a new file.
    public var lockURL: URL { url.appendingPathExtension("lock") }

    /// Run `body` holding an exclusive lock on `lockURL`, so no other host's
    /// read-merge-write runs meanwhile. The lock file is created if needed
    /// and never removed; the lock ends when `body` returns (or the process
    /// exits), and is not passed to child processes.
    static func withLock<T>(_ lockURL: URL, _ body: () throws -> T) throws -> T {
        try FileManager.default.createDirectory(at: lockURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        let fd = open(lockURL.path, O_RDWR | O_CREAT | O_CLOEXEC, 0o644)
        guard fd >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        defer { close(fd) }
        while flock(fd, LOCK_EX) != 0 {
            guard errno == EINTR else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        }
        defer { flock(fd, LOCK_UN) }
        return try body()
    }

    /// Write every entry, replacing the file.
    public func save() throws {
        try Self.withLock(lockURL) { try write(places) }
    }

    /// Set one widget's entry (nil removes it) and write it: the file is read
    /// again and only this entry replaced, so another host's changes to other
    /// widgets stay. The read, the merge and the write are done holding the
    /// lock (`lockURL`), so a host writing at the same moment waits rather
    /// than overwriting this change. A file that could not be read whole is
    /// copied to `backupURL` first. Returns the problem reading it, if any.
    @discardableResult
    public mutating func set(_ name: String, _ place: SavedPlace?) throws -> String? {
        let mine = places
        let (merged, problem) = try Self.withLock(lockURL) { () throws -> ([String: SavedPlace], String?) in
            let r = Self.read(url)
            var merged = r.places
            if r.problem != nil {
                // Keep what could not be read, and what this host had for the
                // entries that were lost with it.
                try? FileManager.default.removeItem(at: backupURL)
                try FileManager.default.copyItem(at: url, to: backupURL)
                for (k, v) in mine where merged[k] == nil { merged[k] = v }
            }
            merged[name] = place
            try write(merged)
            return (merged, r.problem)
        }
        places = merged
        return problem
    }

    private func write(_ entries: [String: SavedPlace]) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        try enc.encode(File(version: 1, widgets: entries)).write(to: url, options: .atomic)
    }
}

// MARK: where a widget is meant to be

/// A desktop widget's place as the user (or the config, or the default)
/// means it: never the place a display change forced, which is only shown
/// (`onScreen`), never saved. So a widget whose display is unplugged goes
/// back there when it returns, even if it was locked or resized meanwhile.
public struct DeskPlacement: Equatable {
    /// The intended frame (Cocoa global points, y up).
    public private(set) var home: CGRect
    /// The user resized it (now or before): the size is saved.
    public private(set) var sizeChosen: Bool
    public var locked: Bool
    /// Hidden by the user ("Hide"), remembered until shown again.
    public var hidden: Bool
    /// The user's "Keep in Front" choice; nil: the config's `place`.
    public var front: Bool?
    /// Placed by default, not by the user, a remembered place or the
    /// config's `position`: placed again as sizes become known.
    public private(set) var isDefault: Bool

    /// From what was remembered, else the config's `position`, else the
    /// default place. `box` is the config's size; `primary` the primary
    /// display's frame (where `position` is measured from).
    public init(saved: SavedPlace?, box: CGSize, resize: ResizeMode, position: CGPoint?, primary: CGRect,
                defaultFrame: (CGSize) -> CGRect)
    {
        var size = box
        sizeChosen = false
        if resize != .fixed, let w = saved?.width, let h = saved?.height, w > 0, h > 0 {
            size = CGSize(width: w, height: h)
            sizeChosen = true
        }
        locked = saved?.locked ?? false
        hidden = saved?.hidden ?? false
        front = saved?.front
        isDefault = false
        if let s = saved {
            home = CGRect(x: s.x, y: s.top - size.height, width: size.width, height: size.height)
        } else if let p = position {
            home = DesktopGeometry.frame(position: p, size: size, main: primary)
        } else {
            home = defaultFrame(size)
            isDefault = true
        }
    }

    /// The user dragged it here.
    public mutating func moved(to f: CGRect) {
        home = f
        isDefault = false
    }

    /// The user resized it to this.
    public mutating func resized(to f: CGRect) {
        home = f
        sizeChosen = true
        isDefault = false
    }

    /// A new size not chosen by the user (the movie's shape, its exact
    /// pixels): the top-left corner kept.
    public mutating func setSize(_ s: CGSize) {
        home = CGRect(x: home.minX, y: home.maxY - s.height, width: s.width, height: s.height)
    }

    /// A default-placed widget's new default place (ignored once the user
    /// has moved it).
    public mutating func placeByDefault(_ f: CGRect) {
        if isDefault { home = f }
    }

    /// What is written to the positions file.
    public var saved: SavedPlace {
        SavedPlace(x: Double(home.minX), top: Double(home.maxY),
                   width: sizeChosen ? Double(home.width) : nil, height: sizeChosen ? Double(home.height) : nil,
                   locked: locked, hidden: hidden, front: front)
    }

    /// Whether the window floats above other windows: the user's choice,
    /// else the config's `place` (`configured`, a desktop or floating place).
    public func floats(configured: Place) -> Bool {
        front ?? (configured == .floating)
    }

    /// Where it is shown on these screens (visible frames): `home`, moved
    /// onto a screen if it is on none, shrunk only if larger than that
    /// screen, keeping `aspect` if given.
    public func onScreen(_ screens: [CGRect], aspect: CGFloat?) -> CGRect {
        DesktopGeometry.keepOnScreen(home, screens: screens, aspect: aspect)
    }
}

// MARK: geometry

public enum DesktopGeometry {
    /// The smallest side a widget window may have, in points.
    public static let minSide: CGFloat = 16
    /// The library renders at most this many pixels on a side.
    public static let maxPixels: CGFloat = 4096
    /// A widget's first place: this far in from the screen's top-right
    /// corner, each further widget below the last.
    public static let margin: CGFloat = 20

    /// The band along each edge where a press resizes: about 11 points,
    /// less on a small widget so its middle stays usable (at most a sixth
    /// of the shorter side). Corners take twice it (`ResizeEdges.at`).
    public static func edgeBand(_ size: CGSize) -> CGFloat {
        max(0, min(11, min(size.width, size.height) / 6))
    }

    /// The bottom-right square where a Command-drag resizes, and where the
    /// handle is drawn while Command is held.
    public static func commandCorner(_ size: CGSize) -> CGFloat {
        max(0, min(20, min(size.width, size.height) / 3))
    }

    /// The largest rectangle of the movie's shape (`aspect` = width /
    /// height) inside `box`, centred.
    public static func fit(_ aspect: CGFloat, in box: CGRect) -> CGRect {
        guard aspect > 0, box.width > 0, box.height > 0 else { return box }
        var w = box.width, h = box.height
        if w / h > aspect { w = h * aspect } else { h = w / aspect }
        return CGRect(x: box.midX - w / 2, y: box.midY - h / 2, width: w, height: h)
    }

    /// The pixel size to load the movie at so it fills `box` (points) at
    /// `scale`: by width when the box is relatively wider than the movie is
    /// not, else by height. One of the two is given; the library derives
    /// the other from the movie's shape.
    public static func renderSize(box: CGSize, aspect: CGFloat?, scale: CGFloat) -> (width: Int?, height: Int) {
        let h = max(1, (box.height * scale).rounded(.down))
        guard let aspect, aspect > 0, box.width > 0, box.height > 0 else { return (nil, Int(min(maxPixels, h))) }
        let fitted = fit(aspect, in: CGRect(origin: .zero, size: box))
        // A box made as height times the shape can come out a hair under
        // it; that is the shape, loaded by the height.
        if box.width / box.height < aspect * (1 - 1e-6) {
            // Width-limited: give the width.
            let w = min(maxPixels, max(1, (fitted.width * scale).rounded(.down)))
            return (Int(w), Int(max(1, (w / aspect).rounded())))
        }
        let hh = min(maxPixels, max(1, (fitted.height * scale).rounded(.down)))
        return (nil, Int(hh))
    }

    /// The size limits for a widget window in points: at least `minSide` on
    /// each side (more on the long side when the shape is kept), at most
    /// the screen's visible area and the library's pixel limit.
    public static func limits(aspect: CGFloat?, mode: ResizeMode, screen: CGSize, scale: CGFloat)
        -> (min: CGSize, max: CGSize)
    {
        let cap = maxPixels / max(scale, 1)
        var maxS = CGSize(width: min(screen.width, cap), height: min(screen.height, cap))
        var minS = CGSize(width: minSide, height: minSide)
        if mode == .aspect, let a = aspect, a > 0 {
            minS = a >= 1 ? CGSize(width: minSide * a, height: minSide) : CGSize(width: minSide, height: minSide / a)
            maxS = fit(a, in: CGRect(origin: .zero, size: maxS)).size
        }
        return (minS, maxS)
    }

    /// `size` within the limits, keeping the shape in `aspect` mode.
    public static func clamp(_ size: CGSize, aspect: CGFloat?, mode: ResizeMode, screen: CGSize, scale: CGFloat) -> CGSize {
        let (lo, hi) = limits(aspect: aspect, mode: mode, screen: screen, scale: scale)
        if mode == .aspect, let a = aspect, a > 0, size.width > 0, size.height > 0 {
            // The movie's shape inside `size`, then scaled as a whole into the limits.
            let s = fit(a, in: CGRect(origin: .zero, size: size)).size
            var k: CGFloat = 1
            if s.width * k < lo.width { k = lo.width / s.width }
            if s.height * k < lo.height { k = lo.height / s.height }
            if s.width * k > hi.width { k = hi.width / s.width }
            if s.height * k > hi.height { k = hi.height / s.height }
            return CGSize(width: s.width * k, height: s.height * k)
        }
        return CGSize(width: min(max(size.width, lo.width), hi.width), height: min(max(size.height, lo.height), hi.height))
    }

    /// A new frame for a resize: `start` with its `edges` moved by the
    /// pointer's travel `delta` (points, y up), within the limits, keeping
    /// the shape in `aspect` mode. The opposite edges stay put.
    public static func resized(_ start: CGRect, edges: ResizeEdges, delta: CGSize, aspect: CGFloat?, mode: ResizeMode,
                               screen: CGSize, scale: CGFloat) -> CGRect
    {
        var w = start.width, h = start.height
        if edges.contains(.right) { w += delta.width }
        if edges.contains(.left) { w -= delta.width }
        if edges.contains(.top) { h += delta.height }
        if edges.contains(.bottom) { h -= delta.height }
        var size = CGSize(width: w, height: h)
        if mode == .aspect, let a = aspect, a > 0 {
            // A side edge alone sets the width; a top or bottom alone the
            // height; a corner whichever moved further.
            let horizontal = !edges.isDisjoint(with: [.left, .right])
            let vertical = !edges.isDisjoint(with: [.top, .bottom])
            if horizontal && (!vertical || abs(w - start.width) / a >= abs(h - start.height)) {
                size.height = w / a
            } else {
                size.width = h * a
            }
        }
        size = clamp(size, aspect: aspect, mode: mode, screen: screen, scale: scale)
        let x = edges.contains(.left) ? start.maxX - size.width : start.minX
        let y = edges.contains(.bottom) ? start.maxY - size.height : start.minY
        return CGRect(x: x, y: y, width: size.width, height: size.height)
    }

    /// Keep `frame` on a screen: on the screen it overlaps most (the first,
    /// when it overlaps none), moved fully inside its visible area, and
    /// shrunk only if it is larger than that area.
    public static func keepOnScreen(_ frame: CGRect, screens: [CGRect], aspect: CGFloat? = nil) -> CGRect {
        guard let first = screens.first else { return frame }
        var best = first, bestArea: CGFloat = -1
        for s in screens {
            let i = s.intersection(frame)
            let area = i.isNull ? 0 : i.width * i.height
            if area > bestArea { best = s; bestArea = area }
        }
        if bestArea <= 0 { best = first }
        var f = frame
        if f.width > best.width || f.height > best.height {
            if let a = aspect, a > 0 {
                // Shrunk as a whole, keeping the movie's shape.
                let k = min(best.width / f.width, best.height / f.height)
                f.size = CGSize(width: f.width * k, height: f.height * k)
            } else {
                f.size.width = min(f.width, best.width)
                f.size.height = min(f.height, best.height)
            }
        }
        f.origin.x = min(max(f.minX, best.minX), best.maxX - f.width)
        f.origin.y = min(max(f.minY, best.minY), best.maxY - f.height)
        return f
    }

    /// How far below the top margin the `index`th default-placed widget
    /// goes: the heights of those before it that are known, each with a
    /// `margin` gap.
    public static func stackOffset(index: Int, heights: [Int: CGFloat]) -> CGFloat {
        heights.filter { $0.key < index }.values.reduce(0) { $0 + $1 + margin }
    }

    /// The `index`th widget's first place on `screen` (a visible frame):
    /// down the right-hand side from the top, `margin` apart.
    public static func defaultFrame(index: Int, size: CGSize, screen: CGRect, above: CGFloat = 0) -> CGRect {
        let x = screen.maxX - margin - size.width
        let top = screen.maxY - margin - above
        return keepOnScreen(CGRect(x: x, y: top - size.height, width: size.width, height: size.height), screens: [screen])
    }

    /// A config `position` (top-left, y down from the main display's top)
    /// as a frame in Cocoa's coordinates, where the main display is `main`.
    public static func frame(position: CGPoint, size: CGSize, main: CGRect) -> CGRect {
        CGRect(x: main.minX + position.x, y: main.maxY - position.y - size.height, width: size.width, height: size.height)
    }

    /// An origin on the pixel grid, so a frame drawn 1:1 stays crisp.
    public static func snap(_ p: CGPoint, scale: CGFloat) -> CGPoint {
        let s = max(scale, 1)
        return CGPoint(x: (p.x * s).rounded() / s, y: (p.y * s).rounded() / s)
    }

    /// Where a picture of `pixels` at `scale` is drawn in a view of
    /// `bounds`: 1:1, centred on the pixel grid, when it is the size the
    /// view fits (to a point: the pixels were rounded), so it stays crisp;
    /// else (a resize not yet drawn at the new size, growing or shrinking)
    /// scaled to fit.
    ///
    /// In a `free` window a picture of the window's shape within
    /// `FullScreenGeometry.fillTolerance` (a visualizer laid out to the
    /// window's `Aspect` is a hair off it, #388) is stretched over the
    /// whole of it, as full screen does, so no bar a pixel or two wide is
    /// left along one edge.
    public static func imageRect(pixels: CGSize, scale: CGFloat, bounds: CGRect, mode: ResizeMode = .aspect) -> CGRect {
        let s = max(scale, 1)
        let pts = CGSize(width: pixels.width / s, height: pixels.height / s)
        guard pts.width > 0, pts.height > 0 else { return bounds }
        let fitted = fit(pts.width / pts.height, in: bounds)
        let stretch = mode == .free && FullScreenGeometry.fills(aspect: pts.width / pts.height, screen: bounds.size)
        // Stretching takes the whole window; else 1:1 when it is the size of
        // what it fits to.
        if stretch { return bounds }
        let target = fitted
        if abs(pts.width - target.width) <= 1 && abs(pts.height - target.height) <= 1 {
            let o = snap(CGPoint(x: bounds.minX + (bounds.width - pts.width) / 2,
                                 y: bounds.minY + (bounds.height - pts.height) / 2), scale: s)
            return CGRect(origin: o, size: pts)
        }
        return target
    }

    // MARK: a free window's shape (#388)

    /// The `Aspect` parameter a window passes its movie, the way the
    /// full-screen window passes the screen's (#352): the window's own
    /// shape, so a visualizer that declares `/Aspect 2 param` lays itself
    /// out to fill it. Only a `free` window has a shape of its own (an
    /// `aspect` window keeps the movie's, a `fixed` one never changes), so
    /// the others get none: nothing they load changes.
    ///
    /// `own` is the shape of a load that was given no `Aspect`: when the
    /// window is within `fillTolerance` of it, none is passed either (the
    /// movie is already that shape: no reload for nothing). It is nil
    /// until such a load is known, and then `given` says whether the box
    /// is the intended one already (a configured or remembered `size`),
    /// not yet the placeholder before the movie's shape is known.
    public static func shapeParam(box: CGSize, mode: ResizeMode, own: CGFloat?, given: Bool) -> String? {
        guard mode == .free, box.width > 0, box.height > 0 else { return nil }
        if let own { return FullScreenGeometry.fills(aspect: own, screen: box) ? nil : FullScreenGeometry.aspectParam(screen: box) }
        return given ? FullScreenGeometry.aspectParam(screen: box) : nil
    }

    /// Whether a movie loaded at `pixelWidth` by `pixelHeight` is the size
    /// `renderSize` asks for (to a pixel): if not, it is opened again. A
    /// load that took the window's `Aspect` has a shape of its own, which
    /// the size asked for was not worked out from.
    public static func isLoadedAt(_ wanted: (width: Int?, height: Int), pixelWidth: Int, pixelHeight: Int) -> Bool {
        if let w = wanted.width { return abs(w - pixelWidth) <= 1 }
        return abs(wanted.height - pixelHeight) <= 1
    }

    /// The pointer at `point` (view coordinates, y up) in the movie's
    /// units (y up), where the picture is drawn in `image` and the movie
    /// is `units` wide and high. Outside the picture it is clamped to its
    /// edge.
    public static func pointer(_ point: CGPoint, image: CGRect, units: CGSize) -> CGPoint {
        guard image.width > 0, image.height > 0 else { return .zero }
        let fx = min(max((point.x - image.minX) / image.width, 0), 1)
        let fy = min(max((point.y - image.minY) / image.height, 0), 1)
        return CGPoint(x: fx * units.width, y: fy * units.height)
    }
}

/// The edges a resize drag moves.
public struct ResizeEdges: OptionSet, Equatable, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }
    public static let left = ResizeEdges(rawValue: 1)
    public static let right = ResizeEdges(rawValue: 2)
    public static let top = ResizeEdges(rawValue: 4)
    public static let bottom = ResizeEdges(rawValue: 8)

    /// Which edges a press at `point` (view coordinates, y up) grabs, in a
    /// view of `size`: those within `band` points of it. Corners take
    /// twice the band, so they are easy to find.
    public static func at(_ point: CGPoint, size: CGSize, band: CGFloat) -> ResizeEdges {
        var e: ResizeEdges = []
        let corner = band * 2
        let nearL = point.x <= band, nearR = point.x >= size.width - band
        let nearB = point.y <= band, nearT = point.y >= size.height - band
        let cornerL = point.x <= corner, cornerR = point.x >= size.width - corner
        let cornerB = point.y <= corner, cornerT = point.y >= size.height - corner
        if nearL || (cornerL && (nearB || nearT)) { e.insert(.left) }
        if nearR || (cornerR && (nearB || nearT)) { e.insert(.right) }
        if nearB || (cornerB && (nearL || nearR)) { e.insert(.bottom) }
        if nearT || (cornerT && (nearL || nearR)) { e.insert(.top) }
        if e.contains(.left) && e.contains(.right) { e.remove(.left) }
        if e.contains(.top) && e.contains(.bottom) { e.remove(.top) }
        return e
    }
}

// MARK: what a press does

/// What the last frame a movie drew read of its inputs, from the
/// library's `psanim_frame_reads` JSON.
public struct FrameReadSummary: Equatable {
    public var time: Bool
    public var signals: [String]
    public var events: [String]
    /// False when the frame read more than the engine keeps track of.
    public var complete: Bool

    public init(time: Bool = false, signals: [String] = [], events: [String] = [], complete: Bool = true) {
        self.time = time
        self.signals = signals
        self.events = events
        self.complete = complete
    }

    /// nil for empty text (the last render drew nothing) or text that is
    /// not the expected JSON.
    public init?(json: String) {
        guard !json.isEmpty, let data = json.data(using: .utf8),
              let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let time = o["time"] as? Bool, let signals = o["signals"] as? [String],
              let events = o["events"] as? [String], let complete = o["complete"] as? Bool
        else { return nil }
        self.init(time: time, signals: signals, events: events, complete: complete)
    }
}

/// Whether a desktop widget's movie uses the pointer: once any frame drawn
/// has read a pointer signal or the click events (or read more than the
/// engine could list), it does, for as long as the widget runs. Until a
/// frame has been seen it is assumed to.
public struct PointerUse: Equatable {
    /// The signals a desktop window sets from the pointer.
    public static let signals: Set<String> = ["mousex", "mousey", "mousedown", "hover"]
    /// The event track a press adds to.
    public static let events: Set<String> = ["click"]

    /// Whether reading the event track `name` reads the pointer: `click`,
    /// or a press on a hit region (`hit.NAME`, #655).
    public static func isPointerEvent(_ name: String) -> Bool {
        events.contains(name) || name.hasPrefix(HitEvent.prefix)
    }

    /// A frame has been seen.
    public private(set) var known = false
    /// Some frame read the pointer.
    public private(set) var used = false

    public init() {}

    /// A frame's reads (nil: none known, which changes nothing).
    public mutating func note(_ r: FrameReadSummary?) {
        guard let r else { return }
        known = true
        if !r.complete || r.signals.contains(where: Self.signals.contains) || r.events.contains(where: Self.isPointerEvent) {
            used = true
        }
    }

    /// Whether more frames need looking at: not once the pointer is used.
    public var watching: Bool { !used }

    /// A plain drag moves the window: the movie is known not to use the pointer.
    public var plainDragMoves: Bool { known && !used }
}

/// A press on a hit region, told to the movie (#655): the host asks the
/// library which regions (`hitregion`) hold the press (`psanim_hits`) and
/// adds an event on the topmost's track at the press's movie time, as
/// `<psanim-widget>` does.
public enum HitEvent {
    /// What every region's track starts with.
    public static let prefix = "hit."

    /// The event track a press on the region `name` adds to: `hit.NAME`,
    /// which the movie reads with `/hit.NAME sinceevent`.
    public static func track(_ name: String) -> String { prefix + name }

    /// The names in `psanim_hits`'s answer, a JSON array of strings, in its
    /// order (topmost first); none for anything else.
    public static func names(json: String) -> [String] {
        guard let data = json.data(using: .utf8),
              let a = try? JSONSerialization.jsonObject(with: data) as? [Any]
        else { return [] }
        return a.compactMap { $0 as? String }
    }
}

/// What a press on a desktop widget starts.
public enum PressAction: Equatable {
    /// Resize by these edges.
    case resize(ResizeEdges)
    /// Move the window.
    case move
    /// Give it to the movie (a click, the pointer down).
    case movie
    /// Nothing (a Command-press on a locked widget).
    case none

    /// `edges`: what the press grabs (empty when locked or not
    /// resizable); `command`: Command is held; `plainMoves`: a plain drag
    /// moves this widget (its movie does not use the pointer).
    public static func of(edges: ResizeEdges, command: Bool, locked: Bool, plainMoves: Bool) -> PressAction {
        if !edges.isEmpty && !locked { return .resize(edges) }
        if command { return locked ? .none : .move }
        if plainMoves && !locked { return .move }
        return .movie
    }
}

// MARK: the pointer anywhere (#215)

extension DesktopGeometry {
    /// The pointer at `point` (screen coordinates, y up) in the movie's
    /// units (y up) from the corner of its picture, drawn at `picture`
    /// (screen coordinates), the movie being `units` wide and high. Not
    /// clamped: below 0 or past `units` is outside the picture, as
    /// `pointerx` and `pointery` give it. nil while the picture or the movie
    /// has no size.
    public static func pointerAnywhere(_ point: CGPoint, picture: CGRect, units: CGSize) -> CGPoint? {
        guard picture.width > 0, picture.height > 0, units.width > 0, units.height > 0 else { return nil }
        return CGPoint(x: (point.x - picture.minX) / picture.width * units.width,
                       y: (point.y - picture.minY) / picture.height * units.height)
    }

    /// Where a picture of `size` points is drawn centred in `box` (both in
    /// the same coordinates): a menu-bar button's image, or the panel's.
    public static func centred(_ size: CGSize, in box: CGRect) -> CGRect {
        CGRect(x: box.midX - size.width / 2, y: box.midY - size.height / 2, width: size.width, height: size.height)
    }
}

/// What to record of the pointer anywhere (`pointerx`, `pointery`) for each
/// frame drawn: a reading when it has moved, with the old place again at
/// the last frame's time, so the movie reads it still until then and moving
/// since (`signalago` does not glide across a long rest); where it is on
/// the first frame, and again when the movie's time goes back (a loop's new
/// round, which restarts the track). The rules of `pointerReadings` in
/// `web/widget-core.js`.
public struct PointerRecorder: Equatable {
    private var last: (t: Double, x: Double, y: Double)?
    private var prevAt: Double?

    public init() {}

    public static func == (a: PointerRecorder, b: PointerRecorder) -> Bool {
        a.last?.t == b.last?.t && a.last?.x == b.last?.x && a.last?.y == b.last?.y && a.prevAt == b.prevAt
    }

    /// The readings (name, movie time, value) to record for the frame at
    /// movie time `at`, the pointer being at `p` in the movie's units.
    public mutating func readings(at: Double, _ p: CGPoint) -> [(String, Double, Double)] {
        let x = Double(p.x), y = Double(p.y)
        var out: [(String, Double, Double)] = []
        if let l = last, at >= l.t, at >= (prevAt ?? at) {
            if x != l.x || y != l.y {
                if let pa = prevAt, pa > l.t, pa < at {
                    out += [("pointerx", pa, l.x), ("pointery", pa, l.y)]
                }
                out += [("pointerx", at, x), ("pointery", at, y)]
            }
        } else {
            // A new round whose time is past the last reading would only add
            // to the old round's track: a reading earlier than every one
            // restarts it.
            if let l = last, at >= l.t {
                out += [("pointerx", l.t - 1, x), ("pointery", l.t - 1, y)]
            }
            out += [("pointerx", at, x), ("pointery", at, y)]
        }
        if !out.isEmpty { last = (at, x, y) }
        prevAt = at
        return out
    }
}
