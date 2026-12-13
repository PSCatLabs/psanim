// A widget on the desktop or floating (issue #203): a borderless,
// non-activating panel showing the movie's frames, transparent around
// them. A click goes to the movie as an event and the pointer as signals;
// a Command-drag moves the window (a plain drag too, when the movie reads
// no pointer) and a drag on an edge or corner (or a Command-drag on the
// bottom-right) resizes it. The movie is opened again at the new pixel
// size once a resize pauses. Position, size, the lock, hiding and "Keep in
// Front" are remembered per widget name.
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

    /// Write one widget's entry, merged into the file as it is now (another
    /// host may have written other widgets since).
    func set(_ name: String, _ place: SavedPlace) {
        guard store[name] != place else { return }
        do {
            if let problem = try store.set(name, place) {
                log("psanim-menubar: \(problem); the old file is kept as \(store.backupURL.path)")
            }
        } catch {
            log("psanim-menubar: cannot save \(store.url.path): \(error)")
        }
    }
}

/// The default places: down the right-hand side of the primary display,
/// each widget below the ones before it by their real heights, which are
/// known only once each movie has loaded; a widget is placed again when
/// one before it reports its height, until the user moves it.
final class DefaultColumn {
    private var heights: [Int: CGFloat] = [:]
    private var members: [Int: () -> Void] = [:]

    func frame(index: Int, size: CGSize) -> CGRect {
        let screen = NSScreen.screens.first?.visibleFrame ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        return DesktopGeometry.defaultFrame(
            index: index, size: size, screen: screen, above: DesktopGeometry.stackOffset(index: index, heights: heights))
    }

    /// `restack` is called when a widget before this one reports its height.
    func join(index: Int, restack: @escaping () -> Void) { members[index] = restack }

    func report(index: Int, height: CGFloat) {
        guard heights[index] != height else { return }
        heights[index] = height
        for (i, restack) in members where i > index { restack() }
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
    /// The grab places, shown while Command is held over the widget: a
    /// faint outline (light over dark) and a bottom-right handle.
    private let outline = CAShapeLayer()
    private let outlineDark = CAShapeLayer()
    private let handle = CAShapeLayer()
    private let handleDark = CAShapeLayer()
    private var grips: (shown: Bool, handle: Bool) = (false, false)

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = .clear
        imageLayer.contentsGravity = .resize
        imageLayer.minificationFilter = .trilinear
        layer?.addSublayer(imageLayer)
        for (l, light) in [(outlineDark, false), (outline, true), (handleDark, false), (handle, true)] {
            l.fillColor = nil
            l.strokeColor = light ? CGColor(gray: 1, alpha: 0.6) : CGColor(gray: 0, alpha: 0.35)
            l.lineWidth = 1
            l.isHidden = true
            l.actions = ["hidden": NSNull(), "path": NSNull(), "position": NSNull(), "bounds": NSNull()]
            layer?.addSublayer(l)
        }
    }

    /// Show or hide the grab places (`handle`: the resize corner too).
    func showGrips(_ shown: Bool, handle withHandle: Bool) {
        guard grips != (shown, withHandle) || shown else { return }
        grips = (shown, withHandle)
        let b = bounds
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        outline.path = CGPath(rect: b.insetBy(dx: 0.5, dy: 0.5), transform: nil)
        outlineDark.path = CGPath(rect: b.insetBy(dx: 1.5, dy: 1.5), transform: nil)
        // Three short diagonals in the bottom-right corner (y up).
        let c = DesktopGeometry.commandCorner(b.size)
        let grip = CGMutablePath()
        for k in [0.35, 0.6, 0.85] {
            let d = c * k
            grip.move(to: CGPoint(x: b.maxX - d, y: b.minY + 2))
            grip.addLine(to: CGPoint(x: b.maxX - 2, y: b.minY + d))
        }
        handle.path = grip
        handleDark.path = grip.copy(using: [CGAffineTransform(translationX: -1, y: 0)])
        handle.lineWidth = 1.5
        outline.isHidden = !shown
        outlineDark.isHidden = !shown
        handle.isHidden = !(shown && withHandle)
        handleDark.isHidden = !(shown && withHandle)
        CATransaction.commit()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isOpaque: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    private var area: NSTrackingArea?
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let a = NSTrackingArea(
            rect: .zero, options: [.activeAlways, .mouseEnteredAndExited, .mouseMoved, .cursorUpdate, .inVisibleRect],
            owner: self, userInfo: nil)
        addTrackingArea(a)
        area = a
    }

    override func layout() {
        super.layout()
        desk?.layoutImage()
        // The grab places follow a resize while Command is held.
        if grips.shown { showGrips(true, handle: grips.handle) }
    }

    override func mouseDown(with e: NSEvent) { desk?.mouseDown(e) }
    override func mouseDragged(with e: NSEvent) { desk?.mouseDragged(e) }
    override func mouseUp(with e: NSEvent) { desk?.mouseUp(e) }
    override func mouseMoved(with e: NSEvent) { desk?.mouseMoved(e) }
    override func cursorUpdate(with e: NSEvent) { desk?.updateCursor(e) }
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
    /// The same, of a load that was given no `Aspect` (the movie's own
    /// shape; nil until there is one): a `free` window within a hair of it
    /// passes none either.
    private var ownAspect: CGFloat?
    private var units = CGSize(width: 1, height: 1)
    /// Where the widget is meant to be (and what is saved); the window
    /// shows it kept on a screen.
    private var placement: DeskPlacement
    /// The window's size in points as shown (the intended size, unless a
    /// screen too small for it shrank it).
    private var box: CGSize
    /// Whether the size came from the config's `size` or a remembered size
    /// (else it follows the movie's shape at the configured height).
    private var boxGiven: Bool
    var locked: Bool { placement.locked }
    private let index: Int
    private let column: DefaultColumn
    /// Hidden from its menu (remembered until shown again).
    var hidden: Bool { placement.hidden }
    /// Above other windows ("Keep in Front", else the config's `place`).
    var floats: Bool { placement.floats(configured: config.windowPlace ?? .desktop) }
    /// Whether the movie reads the pointer, from what its frames read: a
    /// plain drag moves a widget whose movie does not.
    private var pointerUse = PointerUse()
    /// The pointer is over the window, and Command is held.
    private var inside = false
    private var commandHeld = false
    private var modifierTimer: Timer?
    /// The size of the picture shown, in pixels (nil before the first).
    private var shownPixels: CGSize?
    private var pointer = (x: 0.0, y: 0.0, down: 0.0, hover: 0.0)
    private enum Drag { case move, resize(ResizeEdges) }
    private var drag: (kind: Drag, mouse: NSPoint, frame: NSRect)?
    private var reloadTimer: Timer?
    private var errorText: String?

    /// Open the widget's panel beside this view.
    var onOpenPanel: ((NSView) -> Void)?
    /// Hidden or shown again.
    var onVisibility: (() -> Void)?
    /// Whether some widget is hidden, and show them all (for the menu).
    var anyHidden: (() -> Bool)?
    var onShowHidden: (() -> Void)?
    var onImage: ((MovieError?) -> Void)?
    /// The full-screen items for the menu (set by the widget).
    var fullScreenItems: (() -> [NSMenuItem])?
    /// "Mute Sound", when the widget sounds (set by the widget).
    var soundItems: (() -> [NSMenuItem])?

    var scale: CGFloat { window.backingScaleFactor }

    /// `index`: the widget's place among the desktop widgets, for the
    /// first position of one never moved.
    init(config: WidgetConfig, host: HostConfig, index: Int, positions: Positions, column: DefaultColumn) {
        self.config = config
        self.positions = positions
        self.index = index
        self.column = column
        let primary = NSScreen.screens.first?.frame ?? CGRect(x: 0, y: 0, width: 1440, height: 900)
        placement = DeskPlacement(
            saved: positions[config.name], box: config.desktopBox(aspect: nil), resize: config.desktop.resize,
            position: config.desktop.position, primary: primary,
            defaultFrame: { column.frame(index: index, size: $0) })
        boxGiven = placement.sizeChosen || config.desktop.size != nil
        let frame = placement.onScreen(NSScreen.screens.map(\.visibleFrame), aspect: nil)
        box = frame.size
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
        applyLevel()
        var behavior: NSWindow.CollectionBehavior = [.stationary, .ignoresCycle, .fullScreenAuxiliary]
        if config.desktop.spaces == .all { behavior.insert(.canJoinAllSpaces) }
        window.collectionBehavior = behavior
        window.delegate = self
        window.setFrameOrigin(DesktopGeometry.snap(frame.origin, scale: scale))
        if !placement.hidden { window.orderFrontRegardless() }
        column.join(index: index) { [weak self] in self?.restack() }
        surface.onLoad = { [weak self] meta in self?.loaded(meta) }
        surface.onImage = { [weak self] img, _, err in self?.show(img, err) }
        surface.pointerOnScreen = { [weak self] in
            guard let self, window.isVisible else { return nil }
            let picture = window.convertToScreen(view.convert(view.imageLayer.frame, to: nil))
            return (NSEvent.mouseLocation, picture)
        }
        surface.watchReads = true
        surface.onReads = { [weak self] r in
            guard let self else { return }
            pointerUse.note(r)
            if !pointerUse.watching { surface.watchReads = false }
        }
        // A free window of a size already chosen opens at its shape.
        surface.hostParams["Aspect"] = shapeParam()
        surface.load()
    }

    /// The `Aspect` the movie is given for the window's shape (#388), if
    /// any: only a `free` window has one of its own.
    private func shapeParam() -> String? {
        DesktopGeometry.shapeParam(box: box, mode: config.desktop.resize, own: ownAspect, given: boxGiven)
    }

    /// The window level: floating above other windows, or just above the
    /// desktop's icons, below every ordinary window.
    private func applyLevel() {
        if floats {
            window.level = .floating
            window.isFloatingPanel = true
        } else {
            window.isFloatingPanel = false
            window.level = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.desktopIconWindow)) + 1)
        }
    }

    // MARK: frames

    func tick(now: CFTimeInterval, elapsed: Double, signals: [(String, Double)], log: SignalLog,
              audio: AudioLog = AudioLog(), wave: () -> AudioWaveBanks? = { nil }, events: EventLog = EventLog(),
              texts: [(String, String)] = [])
    {
        guard !hidden, window.isVisible else { return }
        // The first frame is drawn before the window can count as visible:
        // until then it shows nothing.
        guard surface.framesDrawn == 0 || window.occlusionState.contains(.visible) else { return }
        var sig = signals
        sig.append(("mousex", pointer.x))
        sig.append(("mousey", pointer.y))
        sig.append(("mousedown", pointer.down))
        sig.append(("hover", pointer.hover))
        surface.tick(now: now, elapsed: elapsed, signals: sig, log: log, audio: audio, wave: wave, events: events,
                     texts: texts)
    }

    private func loaded(_ meta: MovieMeta) {
        units = CGSize(width: max(meta.unitWidth, 1), height: max(meta.unitHeight, 1))
        let first = aspect == nil
        aspect = meta.aspect.map { CGFloat($0) }
        if surface.hostParams["Aspect"] == nil { ownAspect = aspect }
        if first, let a = aspect {
            // The configured height at the movie's shape, or the given box,
            // within the size limits.
            // A remembered or configured size is the intended one: only its
            // shape and the minimum apply here, never this screen's size, so a
            // launch on a smaller display does not shrink it for good
            // (`showPlacement` fits the shown frame to the screen).
            let size = boxGiven
                ? clamped(placement.home.size, screen: CGSize(width: 100_000, height: 100_000))
                : clamped(config.desktopBox(aspect: Double(a)))
            placement.setSize(size)
            // The real width and height are known now: the default place
            // again (measured from the screen's right edge, below the ones
            // before), unless the user has moved it meanwhile.
            if placement.isDefault {
                placement.placeByDefault(column.frame(index: index, size: size))
                column.report(index: index, height: size.height)
            }
            showPlacement()
        } else if !first, config.desktop.resize == .free {
            // A movie laid out anew for the window's shape is another
            // shape than the one the size was worked out for: opened again
            // at the size that fills the window (if it is not already).
            let r = DesktopGeometry.renderSize(box: box, aspect: aspect, scale: scale)
            if !DesktopGeometry.isLoadedAt(r, pixelWidth: meta.pixelWidth, pixelHeight: meta.pixelHeight) { applySize() }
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
            // Only when it is shown at its intended size (not shrunk onto a
            // small screen), so the intended size follows the pixels.
            if abs(pts.width - box.width) < 2, abs(pts.height - box.height) < 2, pts != box, box == placement.home.size {
                placement.setSize(pts)
                box = pts
                let f = window.frame
                window.setFrame(CGRect(x: f.minX, y: f.maxY - pts.height, width: pts.width, height: pts.height), display: true)
            }
        }
        layoutImage()
        // The shadow follows the picture's alpha: drawn again for the new one.
        if window.hasShadow { window.invalidateShadow() }
        onImage?(err)
    }

    /// The picture's place in the view: 1:1 and centred on the pixel grid
    /// when it fits, else (a resize not yet re-rendered) fitted.
    func layoutImage() {
        let b = view.bounds
        // Stretched over the window only when the movie took its shape.
        let mode: ResizeMode = config.desktop.resize == .free && surface.hostParams["Aspect"] != nil ? .free : .aspect
        let r = shownPixels.map { DesktopGeometry.imageRect(pixels: $0, scale: scale, bounds: b, mode: mode) } ?? b
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        view.imageLayer.frame = r
        CATransaction.commit()
    }

    // MARK: size and place

    /// A widget before this one in the default column reported its height.
    private func restack() {
        guard placement.isDefault, drag == nil, aspect != nil else { return }
        placement.placeByDefault(column.frame(index: index, size: placement.home.size))
        showPlacement()
    }

    /// Show the intended place, kept on a screen (moved first; shrunk,
    /// keeping the shape, only if the screen is too small), and render at
    /// the size shown. Nothing is saved.
    private func showPlacement() {
        let keep = config.desktop.resize == .free ? nil : aspect
        let f = placement.onScreen(NSScreen.screens.map(\.visibleFrame), aspect: keep)
        box = f.size
        window.setFrame(CGRect(origin: DesktopGeometry.snap(f.origin, scale: scale), size: f.size), display: true)
        layoutImage()
        applySize()
    }

    private var screenSize: CGSize {
        (window.screen ?? NSScreen.main)?.visibleFrame.size ?? CGSize(width: 1440, height: 900)
    }

    private func clamped(_ s: CGSize, screen: CGSize? = nil) -> CGSize {
        DesktopGeometry.clamp(s, aspect: aspect, mode: config.desktop.resize == .free ? .free : .aspect,
                              screen: screen ?? screenSize, scale: scale)
    }

    /// Open the movie at the pixel size that fills the window, and, in a
    /// `free` window, laid out to its shape (`Aspect`, #388): opened again
    /// when the shape changed, as full screen is for another screen.
    private func applySize() {
        reloadTimer?.invalidate()
        reloadTimer = nil
        let shape = shapeParam()
        let reshaped = surface.hostParams["Aspect"] != shape
        surface.hostParams["Aspect"] = shape
        let r = DesktopGeometry.renderSize(box: box, aspect: aspect, scale: scale)
        // A free window whose movie already is the size that fills it (a
        // visualizer's canvas, rounded to units, is a hair off the box's
        // shape, which can flip the width asked for) is not opened again.
        if !reshaped, config.desktop.resize == .free, !surface.isLoading, let m = surface.meta,
           DesktopGeometry.isLoadedAt(r, pixelWidth: m.pixelWidth, pixelHeight: m.pixelHeight) { return }
        surface.setSize(width: r.width, height: r.height, reload: reshaped)
    }

    /// Save the intended place (never one a display change forced).
    private func remember() {
        positions.set(config.name, placement.saved)
    }

    /// The displays changed: back to the intended place if it is on a
    /// screen again, else onto the nearest screen, at its intended size if
    /// that fits. Not saved, so the place the user chose comes back with
    /// its display.
    func screensChanged() {
        showPlacement()
    }

    func windowDidChangeBackingProperties(_ notification: Notification) {
        layoutImage()
        applySize()
    }

    // MARK: mouse

    private func point(_ e: NSEvent) -> CGPoint { view.convert(e.locationInWindow, from: nil) }

    private var resizable: Bool { !locked && config.desktop.resize != .fixed }

    private func edges(at p: CGPoint, command: Bool) -> ResizeEdges {
        guard resizable else { return [] }
        let b = view.bounds.size
        // A Command-drag from the bottom-right corner resizes; so does a
        // drag on any edge, within a band that leaves small widgets usable.
        let corner = DesktopGeometry.commandCorner(b)
        if command && p.x >= b.width - corner && p.y <= corner { return [.right, .bottom] }
        return ResizeEdges.at(p, size: b, band: DesktopGeometry.edgeBand(b))
    }

    /// The cursor for a press here: a resize arrow on an edge or corner.
    private func cursor(for edges: ResizeEdges) -> NSCursor {
        if edges.isEmpty { return .arrow }
        if #available(macOS 15.0, *) {
            let position: NSCursor.FrameResizePosition
            switch (edges.contains(.top), edges.contains(.bottom), edges.contains(.left), edges.contains(.right)) {
            case (true, _, true, _): position = .topLeft
            case (true, _, _, true): position = .topRight
            case (_, true, true, _): position = .bottomLeft
            case (_, true, _, true): position = .bottomRight
            case (true, _, _, _): position = .top
            case (_, true, _, _): position = .bottom
            case (_, _, true, _): position = .left
            default: position = .right
            }
            return .frameResize(position: position, directions: .all)
        }
        if edges == [.left] || edges == [.right] { return .resizeLeftRight }
        if edges == [.top] || edges == [.bottom] { return .resizeUpDown }
        return .crosshair
    }

    /// The cursor for where the pointer is (a drag in progress keeps its own).
    func updateCursor(_ e: NSEvent? = nil) {
        guard drag == nil else { return }
        let p = e.map(point) ?? view.convert(window.mouseLocationOutsideOfEventStream, from: nil)
        cursor(for: edges(at: p, command: commandHeld)).set()
    }

    /// Command held over the widget: show where it can be grabbed.
    private func modifiersChanged(_ flags: NSEvent.ModifierFlags) {
        let held = flags.contains(.command)
        guard held != commandHeld else { return }
        commandHeld = held
        view.showGrips(inside && held && !locked, handle: resizable)
        if inside { updateCursor() }
    }

    private func setPointer(_ e: NSEvent) {
        let p = DesktopGeometry.pointer(point(e), image: view.imageLayer.frame, units: units)
        if p.x != pointer.x || p.y != pointer.y {
            pointer.x = p.x
            pointer.y = p.y
            surface.markDirty()
        }
    }

    /// A press that is neither a move nor a resize: the movie's (or none).
    private var pressToMovie = false

    func mouseDown(_ e: NSEvent) {
        if e.modifierFlags.contains(.control) { showMenu(e); return }
        let command = e.modifierFlags.contains(.command)
        pressToMovie = false
        switch PressAction.of(edges: edges(at: point(e), command: command), command: command, locked: locked,
                              plainMoves: pointerUse.plainDragMoves)
        {
        case .resize(let edges):
            drag = (.resize(edges), NSEvent.mouseLocation, window.frame)
            return
        case .move:
            drag = (.move, NSEvent.mouseLocation, window.frame)
            NSCursor.closedHand.set()
            return
        case .none:
            return
        case .movie:
            break
        }
        pressToMovie = true
        pointer.down = 1
        setPointer(e)
        surface.press(x: pointer.x, y: pointer.y, elapsed: CACurrentMediaTime() - widgetStart)
        surface.markDirty()
    }

    /// The widget's clock start, for event times (set by the widget).
    var widgetStart: CFTimeInterval = CACurrentMediaTime()

    func mouseDragged(_ e: NSEvent) {
        guard let d = drag else {
            if pressToMovie { setPointer(e) }
            return
        }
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
            if window.frame != d.frame {
                if case .resize = d.kind, window.frame.size != d.frame.size {
                    placement.resized(to: window.frame)
                    applySize()
                } else {
                    placement.moved(to: window.frame)
                }
                remember()
            }
            updateCursor(e)
            return
        }
        guard pressToMovie else { return }
        pressToMovie = false
        pointer.down = 0
        setPointer(e)
        surface.markDirty()
    }

    func mouseMoved(_ e: NSEvent) {
        setPointer(e)
        modifiersChanged(e.modifierFlags)
        updateCursor(e)
    }

    func mouseEntered(_ e: NSEvent) {
        inside = true
        pointer.hover = 1
        setPointer(e)
        surface.markDirty()
        // The app is seldom active, so it gets no flagsChanged: Command is
        // read while the pointer is over the window.
        commandHeld = false
        modifiersChanged(e.modifierFlags)
        modifierTimer?.invalidate()
        modifierTimer = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { [weak self] _ in
            self?.modifiersChanged(NSEvent.modifierFlags)
        }
        updateCursor(e)
    }

    func mouseExited(_ e: NSEvent) {
        stopWatchingModifiers()
        pointer.hover = 0
        pointer.down = 0
        surface.markDirty()
        if drag == nil { NSCursor.arrow.set() }
    }

    private func stopWatchingModifiers() {
        inside = false
        modifierTimer?.invalidate()
        modifierTimer = nil
        view.showGrips(false, handle: false)
        commandHeld = false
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
        add("Keep in Front", #selector(toggleFront))
        menu.items.last?.state = floats ? .on : .off
        for i in fullScreenItems?() ?? [] { menu.addItem(i) }
        for i in soundItems?() ?? [] { menu.addItem(i) }
        add("Hide", #selector(hide))
        if anyHidden?() == true { add("Show Hidden Widgets", #selector(showHidden)) }
        menu.addItem(.separator())
        let quit = NSMenuItem(title: "Quit psanim", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
        quit.target = NSApp
        menu.addItem(quit)
        NSMenu.popUpContextMenu(menu, with: e, for: view)
    }

    @objc private func openPanel() { onOpenPanel?(view) }

    @objc private func toggleLock() {
        placement.locked.toggle()
        remember()
    }

    /// Floating above other windows, or on the desktop below them.
    @objc private func toggleFront() {
        placement.front = !floats
        applyLevel()
        remember()
    }

    @objc private func showHidden() { onShowHidden?() }

    @objc private func hide() {
        placement.hidden = true
        remember()
        mouseLeft()
        window.orderOut(nil)
        onVisibility?()
    }

    /// Shown again ("Show Hidden Widgets").
    func unhide() {
        guard placement.hidden else { return }
        placement.hidden = false
        remember()
        showPlacement()
        window.orderFrontRegardless()
        surface.markDirty()
        onVisibility?()
    }

    /// The pointer is no longer over the window (it was hidden).
    private func mouseLeft() {
        stopWatchingModifiers()
        pointer.hover = 0
        pointer.down = 0
        pressToMovie = false
        drag = nil
    }

    func stats() -> String {
        let vis = hidden ? "hidden" : (window.occlusionState.contains(.visible) ? "visible" : "occluded")
        let f = window.frame
        // What it is rendered at, and the shape it was given (if any).
        let drawn = surface.meta.map { " rendering \($0.pixelWidth)x\($0.pixelHeight)px" } ?? ""
        let shape = surface.hostParams["Aspect"].map { " Aspect \($0)" } ?? ""
        return "\(floats ? "floating" : "desktop")[\(vis) \(Int(f.width))x\(Int(f.height))pt at \(Int(f.minX)),\(Int(f.maxY))\(locked ? " locked" : "")\(drawn)\(shape) loads \(surface.generation)]"
    }

    var lastError: MovieError? { surface.lastError }

    func close() {
        reloadTimer?.invalidate()
        modifierTimer?.invalidate()
        surface.close()
        window.orderOut(nil)
    }
}
