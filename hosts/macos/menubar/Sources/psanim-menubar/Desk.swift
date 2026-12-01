// A widget on the desktop or floating (issue #203): a borderless,
// non-activating panel showing the movie's frames, transparent around
// them. A click goes to the movie as an event and the pointer as signals;
// a Command-drag moves the window and a drag on an edge or corner (or a
// Command-drag on the bottom-right) resizes it. The movie is opened again
// at the new pixel size once a resize pauses. Position, size and the lock
// are remembered per widget name.
import AppKit
import PsanimHostCore
import QuartzCore

/// The remembered places, shared by every widget and written after each change.
final class Positions {
    private(set) var store: PositionStore

    init(url: URL) {
        let (s, problem) = PositionStore.load(url)
        store = s
        if let problem { log("psanim-menubar: \(problem)") }
    }

    subscript(name: String) -> SavedPlace? { store[name] }

    func set(_ name: String, _ place: SavedPlace) {
        guard store[name] != place else { return }
        store[name] = place
        do { try store.save() } catch { log("psanim-menubar: cannot save \(store.url.path): \(error)") }
    }
}

/// Never key or main: clicks reach the view without taking focus from
/// the app the user is in.
final class DesktopPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

/// The window's content: the frame in a sublayer, sized 1:1 to its pixels
/// when it fits (crisp), or fitted to the window while a resize waits for
/// the new size.
final class DesktopView: NSView {
    weak var desk: Desk?
    let imageLayer = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = .clear
        imageLayer.contentsGravity = .resize
        imageLayer.minificationFilter = .trilinear
        layer?.addSublayer(imageLayer)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isOpaque: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    private var area: NSTrackingArea?
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let a = NSTrackingArea(
            rect: .zero, options: [.activeAlways, .mouseEnteredAndExited, .mouseMoved, .inVisibleRect],
            owner: self, userInfo: nil)
        addTrackingArea(a)
        area = a
    }

    override func layout() {
        super.layout()
        desk?.layoutImage()
    }

    override func mouseDown(with e: NSEvent) { desk?.mouseDown(e) }
    override func mouseDragged(with e: NSEvent) { desk?.mouseDragged(e) }
    override func mouseUp(with e: NSEvent) { desk?.mouseUp(e) }
    override func mouseMoved(with e: NSEvent) { desk?.mouseMoved(e) }
    override func mouseEntered(with e: NSEvent) { desk?.mouseEntered(e) }
    override func mouseExited(with e: NSEvent) { desk?.mouseExited(e) }
    override func rightMouseDown(with e: NSEvent) { desk?.showMenu(e) }
}

final class Desk: NSObject, NSWindowDelegate {
    let config: WidgetConfig
    let window: DesktopPanel
    let view: DesktopView
    let surface: Surface
    private let positions: Positions
    /// Width over height of the movie's canvas, once loaded.
    private(set) var aspect: CGFloat?
    private var units = CGSize(width: 1, height: 1)
    /// The window's size in points, as configured or as the user left it.
    private var box: CGSize
    /// Whether the box came from the config's `size` or a remembered size
    /// (else it follows the movie's shape at the configured height).
    private var boxGiven: Bool
    /// The user resized the widget (now or before): its size is
    /// remembered. A move alone keeps the config's size in charge.
    private var sizeChosen: Bool
    private(set) var locked: Bool
    /// Placed by default (never moved, no `position`): placed again once
    /// the movie's shape gives the window its width. Else the widget's
    /// place among the desktop widgets is not needed.
    private var defaultIndex: Int?
    private(set) var hidden = false
    /// The size of the picture shown, in pixels (nil before the first).
    private var shownPixels: CGSize?
    private var pointer = (x: 0.0, y: 0.0, down: 0.0, hover: 0.0)
    private enum Drag { case move, resize(ResizeEdges) }
    private var drag: (kind: Drag, mouse: NSPoint, frame: NSRect)?
    private var reloadTimer: Timer?
    private var errorText: String?

    /// Open the widget's panel beside this view.
    var onOpenPanel: ((NSView) -> Void)?
    var onHide: (() -> Void)?
    var onImage: ((MovieError?) -> Void)?

    var scale: CGFloat { window.backingScaleFactor }

    /// `index`: the widget's place among the desktop widgets, for the
    /// first position of one never moved.
    init(config: WidgetConfig, host: HostConfig, index: Int, positions: Positions) {
        self.config = config
        self.positions = positions
        let saved = positions[config.name]
        locked = saved?.locked ?? false
        if config.desktop.resize != .fixed, let w = saved?.width, let h = saved?.height, w > 0, h > 0 {
            box = CGSize(width: w, height: h)
            boxGiven = true
            sizeChosen = true
        } else {
            sizeChosen = false
            box = config.desktopBox(aspect: nil)
            boxGiven = config.desktop.size != nil
        }
        let screens = NSScreen.screens.map(\.visibleFrame)
        let main = NSScreen.screens.first?.frame ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        var frame: CGRect
        if let s = saved {
            frame = CGRect(x: s.x, y: s.top - box.height, width: box.width, height: box.height)
        } else if let p = config.desktop.position {
            frame = DesktopGeometry.frame(position: p, size: box, main: main)
        } else {
            frame = Self.defaultFrame(index: index, size: box)
            defaultIndex = index
        }
        frame = DesktopGeometry.keepOnScreen(frame, screens: screens)
        window = DesktopPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        view = DesktopView(frame: CGRect(origin: .zero, size: frame.size))
        let scale = window.backingScaleFactor
        let r = DesktopGeometry.renderSize(box: box, aspect: nil, scale: scale)
        surface = Surface(kind: .desktop, widget: config, host: host, heightPx: r.height)
        super.init()
        view.desk = self
        window.contentView = view
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = config.desktop.shadow
        window.hidesOnDeactivate = false
        window.isReleasedWhenClosed = false
        window.becomesKeyOnlyIfNeeded = true
        window.ignoresMouseEvents = config.desktop.clickThrough
        window.title = config.name
        if config.windowPlace == .floating {
            window.level = .floating
            window.isFloatingPanel = true
        } else {
            // Above the desktop's icons, below every ordinary window.
            window.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
        }
        var behavior: NSWindow.CollectionBehavior = [.stationary, .ignoresCycle, .fullScreenAuxiliary]
        if config.desktop.spaces == .all { behavior.insert(.canJoinAllSpaces) }
        window.collectionBehavior = behavior
        window.delegate = self
        window.setFrameOrigin(DesktopGeometry.snap(frame.origin, scale: scale))
        window.orderFrontRegardless()
        surface.onLoad = { [weak self] meta in self?.loaded(meta) }
        surface.onImage = { [weak self] img, _, err in self?.show(img, err) }
        surface.load()
    }

    // MARK: frames

    func tick(now: CFTimeInterval, elapsed: Double, signals: [(String, Double)], log: SignalLog) {
        guard !hidden, window.isVisible else { return }
        // The first frame is drawn before the window can count as visible:
        // until then it shows nothing.
        guard surface.framesDrawn == 0 || window.occlusionState.contains(.visible) else { return }
        var sig = signals
        sig.append(("mousex", pointer.x))
        sig.append(("mousey", pointer.y))
        sig.append(("mousedown", pointer.down))
        sig.append(("hover", pointer.hover))
        surface.tick(now: now, elapsed: elapsed, signals: sig, log: log)
    }

    private func loaded(_ meta: MovieMeta) {
        units = CGSize(width: max(meta.unitWidth, 1), height: max(meta.unitHeight, 1))
        let first = aspect == nil
        aspect = meta.aspect.map { CGFloat($0) }
        if first, let a = aspect {
            // The configured height at the movie's shape, or the given box,
            // within the size limits.
            setBox(clamped(boxGiven ? box : config.desktopBox(aspect: Double(a))), save: false)
            // The real width is known now: the default place again (it is
            // measured from the screen's right edge), or kept on a screen.
            let f = defaultIndex.map { Self.defaultFrame(index: $0, size: box) }
                ?? DesktopGeometry.keepOnScreen(window.frame, screens: NSScreen.screens.map(\.visibleFrame))
            window.setFrame(CGRect(origin: DesktopGeometry.snap(f.origin, scale: scale), size: f.size), display: true)
            applySize()
        }
    }

    private func show(_ img: CGImage, _ err: MovieError?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        view.imageLayer.contents = img
        view.imageLayer.contentsScale = scale
        CATransaction.commit()
        shownPixels = CGSize(width: img.width, height: img.height)
        errorText = err.map { "\(config.name): \($0.kind): \($0.message)" }
        view.toolTip = errorText
        // In `aspect` mode the window takes the picture's exact size (the
        // pixels were rounded), so it is drawn 1:1 with nothing around it.
        if err == nil, drag == nil, config.desktop.resize != .free {
            let pts = CGSize(width: CGFloat(img.width) / scale, height: CGFloat(img.height) / scale)
            if abs(pts.width - box.width) < 2, abs(pts.height - box.height) < 2, pts != box {
                setBox(pts, save: false)
            }
        }
        layoutImage()
        onImage?(err)
    }

    /// The picture's place in the view: 1:1 and centred on the pixel grid
    /// when it fits, else (a resize not yet re-rendered) fitted.
    func layoutImage() {
        let b = view.bounds
        let r = shownPixels.map { DesktopGeometry.imageRect(pixels: $0, scale: scale, bounds: b) } ?? b
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        view.imageLayer.frame = r
        CATransaction.commit()
    }

    // MARK: size and place

    /// The `index`th desktop widget's first place on the main screen,
    /// down the right-hand side, 140 points apart.
    private static func defaultFrame(index: Int, size: CGSize) -> CGRect {
        let screen = NSScreen.main?.visibleFrame ?? NSScreen.screens.first?.visibleFrame
            ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        return DesktopGeometry.defaultFrame(index: index, size: size, screen: screen, above: CGFloat(index) * 140)
    }

    private var screenSize: CGSize {
        (window.screen ?? NSScreen.main)?.visibleFrame.size ?? CGSize(width: 1440, height: 900)
    }

    private func clamped(_ s: CGSize) -> CGSize {
        DesktopGeometry.clamp(s, aspect: aspect, mode: config.desktop.resize == .free ? .free : .aspect,
                              screen: screenSize, scale: scale)
    }

    /// A new window size, the top-left corner kept.
    private func setBox(_ s: CGSize, save: Bool) {
        box = s
        let f = window.frame
        let nf = CGRect(x: f.minX, y: f.maxY - s.height, width: s.width, height: s.height)
        window.setFrame(nf, display: true)
        if save { remember() }
    }

    /// Open the movie at the pixel size that fills the window.
    private func applySize() {
        reloadTimer?.invalidate()
        reloadTimer = nil
        let r = DesktopGeometry.renderSize(box: box, aspect: aspect, scale: scale)
        surface.setSize(width: r.width, height: r.height)
    }

    private func remember() {
        let f = window.frame
        positions.set(config.name, SavedPlace(
            x: Double(f.minX), top: Double(f.maxY),
            width: sizeChosen ? Double(box.width) : nil, height: sizeChosen ? Double(box.height) : nil, locked: locked))
    }

    /// The displays changed: back to the remembered place if it is on a
    /// screen again, else onto the nearest screen. Not saved, so the place
    /// the user chose comes back with its display.
    func screensChanged() {
        let screens = NSScreen.screens.map(\.visibleFrame)
        var target = window.frame
        if let s = positions[config.name] {
            target = CGRect(x: s.x, y: s.top - box.height, width: box.width, height: box.height)
        }
        let f = DesktopGeometry.keepOnScreen(target, screens: screens)
        if f.size != box { box = f.size }
        window.setFrame(CGRect(origin: DesktopGeometry.snap(f.origin, scale: scale), size: f.size), display: true)
        applySize()
    }

    func windowDidChangeBackingProperties(_ notification: Notification) {
        layoutImage()
        applySize()
    }

    // MARK: mouse

    private func point(_ e: NSEvent) -> CGPoint { view.convert(e.locationInWindow, from: nil) }

    private func edges(at p: CGPoint, command: Bool) -> ResizeEdges {
        guard !locked, config.desktop.resize != .fixed else { return [] }
        let b = view.bounds.size
        // A Command-drag from the bottom-right corner resizes; so does a
        // drag on any edge, within a band that leaves small widgets usable.
        let corner = min(20, min(b.width, b.height) / 3)
        if command && p.x >= b.width - corner && p.y <= corner { return [.right, .bottom] }
        return ResizeEdges.at(p, size: b, band: min(6, min(b.width, b.height) / 8))
    }

    private func setPointer(_ e: NSEvent) {
        let p = DesktopGeometry.pointer(point(e), image: view.imageLayer.frame, units: units)
        if p.x != pointer.x || p.y != pointer.y {
            pointer.x = p.x
            pointer.y = p.y
            surface.markDirty()
        }
    }

    func mouseDown(_ e: NSEvent) {
        if e.modifierFlags.contains(.control) { showMenu(e); return }
        let command = e.modifierFlags.contains(.command)
        let edges = edges(at: point(e), command: command)
        if !edges.isEmpty {
            drag = (.resize(edges), NSEvent.mouseLocation, window.frame)
            return
        }
        if command {
            if !locked { drag = (.move, NSEvent.mouseLocation, window.frame) }
            return
        }
        pointer.down = 1
        setPointer(e)
        surface.event("click", elapsed: CACurrentMediaTime() - widgetStart)
        surface.markDirty()
    }

    /// The widget's clock start, for event times (set by the widget).
    var widgetStart: CFTimeInterval = CACurrentMediaTime()

    func mouseDragged(_ e: NSEvent) {
        guard let d = drag else { setPointer(e); return }
        let m = NSEvent.mouseLocation
        let delta = CGSize(width: m.x - d.mouse.x, height: m.y - d.mouse.y)
        switch d.kind {
        case .move:
            let o = DesktopGeometry.snap(CGPoint(x: d.frame.minX + delta.width, y: d.frame.minY + delta.height), scale: scale)
            window.setFrameOrigin(o)
        case .resize(let edges):
            let mode: ResizeMode = config.desktop.resize == .free ? .free : .aspect
            var f = DesktopGeometry.resized(d.frame, edges: edges, delta: delta, aspect: aspect, mode: mode,
                                            screen: screenSize, scale: scale)
            f.origin = DesktopGeometry.snap(f.origin, scale: scale)
            box = f.size
            window.setFrame(f, display: true)
            layoutImage()
            // Opened again at the new size once the drag pauses; the last
            // frame is shown scaled meanwhile.
            reloadTimer?.invalidate()
            reloadTimer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in self?.applySize() }
        }
    }

    func mouseUp(_ e: NSEvent) {
        if let d = drag {
            drag = nil
            if case .resize = d.kind, window.frame.size != d.frame.size {
                sizeChosen = true
                applySize()
            }
            if window.frame != d.frame { remember() }
            return
        }
        pointer.down = 0
        setPointer(e)
        surface.markDirty()
    }

    func mouseMoved(_ e: NSEvent) {
        setPointer(e)
        let edges = edges(at: point(e), command: e.modifierFlags.contains(.command))
        if edges.isEmpty {
            NSCursor.arrow.set()
        } else if edges == [.left] || edges == [.right] {
            NSCursor.resizeLeftRight.set()
        } else if edges == [.top] || edges == [.bottom] {
            NSCursor.resizeUpDown.set()
        } else {
            NSCursor.crosshair.set()
        }
    }

    func mouseEntered(_ e: NSEvent) {
        pointer.hover = 1
        setPointer(e)
        surface.markDirty()
    }

    func mouseExited(_ e: NSEvent) {
        pointer.hover = 0
        pointer.down = 0
        surface.markDirty()
        NSCursor.arrow.set()
    }

    // MARK: menu

    func showMenu(_ e: NSEvent) {
        let menu = NSMenu()
        menu.autoenablesItems = false
        func add(_ title: String, _ action: Selector) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            menu.addItem(item)
        }
        add("Open Panel", #selector(openPanel))
        add(locked ? "Unlock Position" : "Lock Position", #selector(toggleLock))
        add("Hide Until Relaunch", #selector(hide))
        menu.addItem(.separator())
        let quit = NSMenuItem(title: "Quit psanim", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
        quit.target = NSApp
        menu.addItem(quit)
        NSMenu.popUpContextMenu(menu, with: e, for: view)
    }

    @objc private func openPanel() { onOpenPanel?(view) }

    @objc private func toggleLock() {
        locked.toggle()
        remember()
    }

    @objc private func hide() {
        hidden = true
        window.orderOut(nil)
        onHide?()
    }

    func stats() -> String {
        let vis = hidden ? "hidden" : (window.occlusionState.contains(.visible) ? "visible" : "occluded")
        let f = window.frame
        return "\(config.windowPlace?.rawValue ?? "desktop")[\(vis) \(Int(f.width))x\(Int(f.height))pt at \(Int(f.minX)),\(Int(f.maxY))\(locked ? " locked" : "")]"
    }

    var lastError: MovieError? { surface.lastError }

    func close() {
        reloadTimer?.invalidate()
        surface.close()
        window.orderOut(nil)
    }
}
