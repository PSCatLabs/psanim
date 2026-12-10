// A widget full screen (issue #309): a borderless window the size of one
// screen, black around the movie's picture, which keeps its shape
// (letterboxed). The movie is given the screen's shape as its `Aspect`
// parameter (#352): a visualizer that takes it is laid out to the screen
// and fills it; one that does not keeps its own shape. Escape closes it; the pointer hides after two seconds
// still. It is one more surface of the widget, on a movie handle of its
// own, fed from the widget's feeds like the panel, so an audio feed is
// never opened twice. The picture is rendered at the window's pixel size,
// at most `FullScreenGeometry.maxPixelCount` pixels, and smaller by steps
// while its frames take more than three quarters of a frame to render;
// the window scales it up.
import AppKit
import PsanimHostCore
import QuartzCore

/// Can become key, so Escape reaches it, though it has no title bar.
final class FullScreenWindow: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    weak var owner: FullScreen?

    override func cancelOperation(_ sender: Any?) { owner?.close() }

    override func keyDown(with e: NSEvent) {
        if e.keyCode == 53 { owner?.close() } else { super.keyDown(with: e) }
    }
}

/// Black, with the picture in a sublayer that keeps its shape.
final class FullScreenView: NSView {
    weak var owner: FullScreen?
    let imageLayer = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = .black
        imageLayer.contentsGravity = .resizeAspect
        imageLayer.magnificationFilter = .linear
        imageLayer.minificationFilter = .trilinear
        imageLayer.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull()]
        imageLayer.frame = bounds
        layer?.addSublayer(imageLayer)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isOpaque: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        imageLayer.frame = bounds
        CATransaction.commit()
    }

    private var area: NSTrackingArea?
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let a = NSTrackingArea(rect: .zero, options: [.activeAlways, .mouseMoved, .inVisibleRect], owner: self, userInfo: nil)
        addTrackingArea(a)
        area = a
    }

    override func mouseMoved(with e: NSEvent) { owner?.pointerMoved() }
    override func keyDown(with e: NSEvent) {
        if e.keyCode == 53 { owner?.close() } else { super.keyDown(with: e) }
    }
}

final class FullScreen: NSObject, NSWindowDelegate {
    let window: FullScreenWindow
    let view: FullScreenView
    let surface: Surface
    /// The screen it covers (closed if that screen goes).
    private(set) var screen: NSScreen
    /// Diagnostics (`--full-screen-native`): the window's whole pixel size,
    /// never lowered.
    private let native: Bool
    private var aspect: CGFloat?
    /// How many times the size was lowered for slow frames.
    private(set) var step = 0
    private var budget: FrameBudget
    private var idleTimer: Timer?
    private var observers: [NSObjectProtocol] = []
    private var closed = false
    /// Diagnostics (`--timer`): drawn even while occluded, as under a
    /// locked screen, so its frame times can be measured there.
    var drawWhenOccluded = false
    /// Closed (Escape, its screen gone, the widget closing).
    var onClose: (() -> Void)?
    var onImage: ((MovieError?) -> Void)?

    /// The height of the first load, which learns the movie's shape.
    private static let probeHeight = 120

    /// Above the menu bar and the Dock while the app is active; an ordinary
    /// window while another app is, so it never traps the keyboard.
    private static let frontLevel = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.mainMenuWindow)) + 1)

    init(config: WidgetConfig, host: HostConfig, screen: NSScreen, native: Bool) {
        self.screen = screen
        self.native = native
        let frame = screen.frame
        window = FullScreenWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        view = FullScreenView(frame: CGRect(origin: .zero, size: frame.size))
        // The movie's shape is not known yet: a first load at a small height
        // learns it (a wide movie at the screen's height could be past the
        // engine's limit on a side), then `loaded` opens it at the fitted size.
        surface = Surface(kind: .fullscreen, widget: config, host: host, heightPx: FullScreen.probeHeight)
        surface.hostParams = ["Aspect": FullScreenGeometry.aspectParam(screen: frame.size)]
        budget = FrameBudget(fps: config.fps ?? 30)
        super.init()
        window.owner = self
        view.owner = self
        window.contentView = view
        window.isOpaque = true
        window.backgroundColor = .black
        // The frames are sRGB: in a window that is sRGB too, Core Animation
        // hands them to the compositor as they are, rather than converting
        // each one to the display's colour space on the main thread (5 to
        // 10 ms a frame at 2880 by 1440, seen in a sample).
        window.colorSpace = .sRGB
        window.hasShadow = false
        window.isReleasedWhenClosed = false
        window.hidesOnDeactivate = false
        window.title = "\(config.name) full screen"
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        window.delegate = self
        window.setFrame(frame, display: false)
        surface.onLoad = { [weak self] meta in self?.loaded(meta) }
        surface.onImage = { [weak self] img, _, err in self?.show(img, err) }
        surface.onRenderTime = { [weak self] ms in self?.rendered(ms) }
        surface.pointerOnScreen = { [weak self] in
            guard let self, window.isVisible else { return nil }
            let picture = window.convertToScreen(view.convert(pictureRect, to: nil))
            return (NSEvent.mouseLocation, picture)
        }
        surface.load()

        let nc = NotificationCenter.default
        observers.append(nc.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) {
            [weak self] _ in self?.window.level = .normal
        })
        observers.append(nc.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) {
            [weak self] _ in self?.window.level = FullScreen.frontLevel
        })
        window.level = FullScreen.frontLevel
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
        pointerMoved()
        // Activation is a request: if it was not granted, the window is an
        // ordinary one (Escape would go to the app in front), until a click
        // on it makes the app active.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
            guard let self, !closed, !NSApp.isActive else { return }
            window.level = .normal
            log("psanim-menubar: \(surface.widget.name): the app was not made active; the full-screen window is an ordinary window until clicked")
        }
    }

    /// Whether the movie is the screen's shape (it took `Aspect`): then it
    /// is stretched to the whole window, not fitted a pixel short.
    private var fillsScreen: Bool { FullScreenGeometry.fills(aspect: aspect, screen: screen.frame.size) }

    /// Where the picture is in the view: the movie's shape, fitted.
    private var pictureRect: CGRect {
        guard let a = aspect, !fillsScreen else { return view.bounds }
        return DesktopGeometry.fit(a, in: view.bounds)
    }

    private func renderSize() -> (width: Int, height: Int) {
        FullScreenGeometry.renderSize(screen: screen.frame.size, scale: window.backingScaleFactor, aspect: aspect, step: step,
                                      native: native)
    }

    /// Open the movie at the pixel size for the window, the shape and the step.
    private func applySize() {
        let r = renderSize()
        surface.setSize(width: r.width, height: r.height)
        budget.reset()
    }

    private func loaded(_ meta: MovieMeta) {
        // The pacer's rate: the config's `fps`, never above the movie's /FPS.
        budget = FrameBudget(fps: surface.pacer?.fps ?? 30)
        let a = meta.aspect.map { CGFloat($0) }
        aspect = a
        view.imageLayer.contentsGravity = fillsScreen ? .resize : .resizeAspect
        // The first load was a small one, or a reload for another screen
        // kept the old pixel size: opened again at the fitted size. (A
        // movie that ignores `Aspect` keeps its shape across a reload for a
        // screen of another shape, so this is checked whether or not the
        // shape changed.)
        let r = renderSize()
        if abs(r.width - meta.pixelWidth) > 1 || abs(r.height - meta.pixelHeight) > 1 { applySize() }
    }

    private func show(_ img: CGImage, _ err: MovieError?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        view.imageLayer.contents = img
        CATransaction.commit()
        onImage?(err)
    }

    /// A frame drawn: if frames take too long at this size, a smaller one.
    private func rendered(_ ms: Double) {
        guard !native, budget.note(ms) else { return }
        let s = window.backingScaleFactor
        guard FullScreenGeometry.canStep(screen: screen.frame.size, scale: s, aspect: aspect, step: step) else { return }
        step += 1
        let r = renderSize()
        log("psanim-menubar: \(surface.widget.name) (fullscreen): frames took over \(Int(budget.budgetMs)) ms; rendering at \(r.width)x\(r.height) and scaling up")
        applySize()
    }

    func tick(now: CFTimeInterval, elapsed: Double, signals: [(String, Double)], log: SignalLog,
              audio: AudioLog, wave: () -> AudioWaveBanks?, events: EventLog = EventLog(),
              texts: [(String, String)] = [])
    {
        guard !closed, window.isVisible else { return }
        // The first frame is drawn before the window can count as visible.
        guard surface.framesDrawn == 0 || drawWhenOccluded || window.occlusionState.contains(.visible) else { return }
        surface.tick(now: now, elapsed: elapsed, signals: signals, log: log, audio: audio, wave: wave, events: events,
                     texts: texts)
    }

    // MARK: the pointer

    /// The pointer moved: shown, and hidden again after two seconds still
    /// (until it moves; AppKit shows it then).
    func pointerMoved() {
        idleTimer?.invalidate()
        idleTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: false) { [weak self] _ in
            guard let self, !closed, window.isKeyWindow, NSMouseInRect(NSEvent.mouseLocation, window.frame, false) else { return }
            NSCursor.setHiddenUntilMouseMoves(true)
        }
    }

    // MARK: screens

    /// The displays changed: closed if its screen is gone, else fitted to
    /// the screen again.
    func screensChanged() {
        guard !closed else { return }
        guard let s = NSScreen.screens.first(where: { $0.displayID == screen.displayID }) else {
            log("psanim-menubar: \(surface.widget.name): the full-screen window's display is gone; closed")
            close()
            return
        }
        screen = s
        window.setFrame(s.frame, display: true)
        // A screen of another shape: the movie opened again for it (a
        // visualizer that takes `Aspect` lays itself out anew).
        let shape = FullScreenGeometry.aspectParam(screen: s.frame.size)
        if surface.hostParams["Aspect"] != shape {
            surface.hostParams["Aspect"] = shape
            surface.load()
        } else {
            view.imageLayer.contentsGravity = fillsScreen ? .resize : .resizeAspect
            applySize()
        }
    }

    func windowDidChangeBackingProperties(_ notification: Notification) { applySize() }

    func stats() -> String {
        let vis = window.occlusionState.contains(.visible) ? "visible" : "occluded"
        let f = window.frame
        let r = renderSize()
        let focus = (NSApp.isActive ? "active" : "inactive") + (window.isKeyWindow ? " key" : "")
        return "fullscreen[\(vis) \(focus) \(Int(f.width))x\(Int(f.height))pt rendering \(r.width)x\(r.height)px\(step > 0 ? " step \(step)" : "")]"
    }

    func close() {
        guard !closed else { return }
        closed = true
        idleTimer?.invalidate()
        observers.forEach { NotificationCenter.default.removeObserver($0) }
        observers = []
        surface.close()
        window.orderOut(nil)
        onClose?()
    }
}

extension NSScreen {
    /// The display's ID, which outlives the `NSScreen` object.
    var displayID: CGDirectDisplayID? {
        (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
    }

    /// The screen the pointer is on.
    static var withPointer: NSScreen? {
        let p = NSEvent.mouseLocation
        return screens.first { NSMouseInRect(p, $0.frame, false) } ?? main
    }
}
