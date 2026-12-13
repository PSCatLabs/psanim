// The app: no Dock icon; per widget a status item in the menu bar, a
// window on the desktop or floating, or both; one display link pacing
// them all, and everything paused while the screen is locked or asleep.
import AppKit
import PsanimHostCore
import QuartzCore

final class AppDelegate: NSObject, NSApplicationDelegate {
    let config: HostConfig
    let stats: Bool
    /// Diagnostics: a 30 Hz timer instead of the display link, which does
    /// not tick while the screen is locked; it ignores lock and sleep.
    let timerPacing: Bool
    /// Diagnostics: the widget whose panel opens at launch.
    let openPanel: String?
    /// Where desktop widgets' positions and sizes are remembered.
    let positionsURL: URL
    /// The widget to open full screen at launch, and on which screen
    /// (1-based, in `NSScreen.screens`' order; nil: the first, the one with
    /// the menu bar).
    let fullScreen: (name: String, screen: Int?)?
    /// Diagnostics: full screen at the window's whole pixel size.
    let fullScreenNative: Bool
    private var widgets: [Widget] = []
    /// A menu-bar item of the app's own, shown only while every desktop
    /// widget is hidden and no widget has a menu-bar item: the way back.
    private var fallbackItem: NSStatusItem?
    private var link: CADisplayLink?
    private var timer: Timer?
    /// When the display link last ticked, and the timer that stands in for
    /// it while it does not (its view hidden by a notch or a menu-bar
    /// manager, or on no screen) and nothing is paused.
    private var lastLinkTick = CACurrentMediaTime()
    private var fallback: Timer?
    /// The view the display link belongs to, and when the fallback was last
    /// logged (at most once a minute, with a count of the rest).
    private weak var linkView: NSView?
    private var lastFallbackLog: CFTimeInterval = -.infinity
    private var fallbacksUnlogged = 0
    /// Why everything is paused (sleep, screen sleep, lock, session switch).
    private var pausedBy = Set<String>()
    private var ticks = 0

    init(config: HostConfig, stats: Bool, timerPacing: Bool, openPanel: String?, positionsURL: URL,
         fullScreen: (name: String, screen: Int?)? = nil, fullScreenNative: Bool = false)
    {
        self.config = config
        self.fullScreen = fullScreen
        self.fullScreenNative = fullScreenNative
        self.positionsURL = positionsURL
        self.openPanel = openPanel
        self.stats = stats
        self.timerPacing = timerPacing
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        log("psanim-menubar: library \(Movie.version); \(config.widgets.count) widget(s)")
        let positions = Positions(url: positionsURL)
        let mutes = Mutes(url: MuteStore.beside(positionsURL))
        let column = DefaultColumn()
        var deskIndex = 0
        widgets = config.widgets.map { w in
            let widget = Widget(config: w, host: config, deskIndex: deskIndex, positions: positions, column: column,
                                mutes: mutes)
            if w.windowPlace != nil { deskIndex += 1 }
            return widget
        }
        if deskIndex > 0 { log("psanim-menubar: \(deskIndex) desktop widget(s); places kept in \(positionsURL.path)") }
        for w in widgets {
            w.desk?.onVisibility = { [weak self] in self?.visibilityChanged() }
            w.anyHidden = { [weak self] in self?.anyHidden ?? false }
            w.onShowHidden = { [weak self] in self?.showHidden() }
            w.fullScreenNative = fullScreenNative
            w.fullScreenWhenOccluded = timerPacing
            w.onFullScreenChange = { [weak self] in self?.rehomeLink() }
        }
        updateFallbackItem()
        // Every widget's sound before any feed (an output tap leaves this
        // process out), #580.
        widgets.forEach { $0.startSound() }
        widgets.forEach { $0.startFeeds() }
        // The display link of the first menu-bar item's view (it follows
        // the screen the menu bar is on; macOS 14's NSView.displayLink), or
        // of the first desktop window's when no widget is in the menu bar.
        if timerPacing {
            let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in self?.step() }
            RunLoop.main.add(t, forMode: .common)
            timer = t
            log("psanim-menubar: pacing with a timer (diagnostics), not the display link")
        } else if widgets.contains(where: { $0.item != nil || $0.desk != nil }) || fullScreen != nil {
            // With every desktop widget hidden there is no view for the
            // link yet: it is made when one is shown.
            rehomeLink()
            observePause()
            // A desktop window that owns the link is hidden or covered: give
            // the link to one that can be seen.
            NotificationCenter.default.addObserver(
                forName: NSWindow.didChangeOcclusionStateNotification, object: nil, queue: .main
            ) { [weak self] _ in self?.rehomeLink() }
            // Started while the screen is locked: no notification will say so.
            if screenIsLocked() { pause("lock") }
            Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in self?.watchLink() }
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(screensChanged), name: NSApplication.didChangeScreenParametersNotification, object: nil)
        if let name = openPanel {
            if let w = widgets.first(where: { $0.config.name == name }) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { w.openPanel() }
            } else {
                log("psanim-menubar: no widget named \(name)")
            }
        }
        if let fs = fullScreen {
            if let w = widgets.first(where: { $0.config.name == fs.name }) {
                let screens = NSScreen.screens
                var screen = screens.first
                if let n = fs.screen {
                    if n >= 1 && n <= screens.count {
                        screen = screens[n - 1]
                    } else {
                        log("psanim-menubar: no screen \(n) (there are \(screens.count)); full screen on the first")
                    }
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { w.openFullScreen(on: screen) }
            } else {
                log("psanim-menubar: no widget named \(fs.name)")
            }
        }
        if stats {
            Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in self?.printStats() }
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        widgets.forEach { $0.close() }
    }

    @objc private func tick(_ link: CADisplayLink) {
        lastLinkTick = CACurrentMediaTime()
        if fallback != nil {
            fallback?.invalidate()
            fallback = nil
            logFallback("the display link ticks again; fallback timer stopped")
        }
        step()
    }

    /// The view for the display link: an open full-screen window that is
    /// not covered (its frames are the ones to keep in step with its
    /// display), else the first menu-bar item's (it follows the screen the
    /// menu bar is on), else the first desktop window that can be seen,
    /// else the first one not hidden.
    private func linkHome() -> NSView? {
        if let f = widgets.lazy.compactMap({ $0.fullScreen }).first(where: { $0.window.occlusionState.contains(.visible) }) {
            return f.view
        }
        if let b = widgets.lazy.compactMap({ $0.item?.button }).first { return b }
        let desks = widgets.compactMap(\.desk).filter { !$0.hidden }
        return (desks.first { $0.window.occlusionState.contains(.visible) } ?? desks.first)?.view
    }

    /// Put the display link on `linkHome()` if it is not there already.
    private func rehomeLink() {
        guard !timerPacing else { return }
        guard let view = linkHome() else {
            // Nothing can be seen (every desktop widget hidden): no link,
            // and no fallback timer, until one is shown.
            link?.invalidate()
            link = nil
            linkView = nil
            fallback?.invalidate()
            fallback = nil
            return
        }
        guard view !== linkView else { return }
        let paused = link?.isPaused ?? !pausedBy.isEmpty
        link?.invalidate()
        let l = view.displayLink(target: self, selector: #selector(tick(_:)))
        l.preferredFrameRateRange = CAFrameRateRange(minimum: 10, maximum: 60, preferred: 30)
        l.isPaused = paused
        l.add(to: .main, forMode: .common)
        link = l
        linkView = view
        lastLinkTick = CACurrentMediaTime()
    }

    /// The fallback's comings and goings, at most once a minute.
    private func logFallback(_ s: String) {
        let now = CACurrentMediaTime()
        guard now - lastFallbackLog >= 60 else {
            fallbacksUnlogged += 1
            return
        }
        let more = fallbacksUnlogged > 0 ? " (\(fallbacksUnlogged) more such changes in the last minute not logged)" : ""
        log("psanim-menubar: \(s)\(more)")
        lastFallbackLog = now
        fallbacksUnlogged = 0
    }

    /// Once a second: if the display link has not ticked for 2 s while
    /// nothing is paused, pace with a 30 Hz timer until it does.
    private func watchLink() {
        guard link != nil, pausedBy.isEmpty, fallback == nil,
              CACurrentMediaTime() - lastLinkTick > 2 else { return }
        logFallback("the display link has not ticked for 2 s; pacing with a timer until it does")
        let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in self?.step() }
        RunLoop.main.add(t, forMode: .common)
        fallback = t
    }

    private func step() {
        ticks += 1
        let now = CACurrentMediaTime()
        for w in widgets { w.tick(now: now) }
    }

    private var anyHidden: Bool { widgets.contains { $0.desk?.hidden == true } }

    private func showHidden() {
        widgets.forEach { $0.desk?.unhide() }
    }

    /// A desktop widget was hidden or shown: the display link moves to one
    /// that can be seen, and the app's own item comes or goes.
    private func visibilityChanged() {
        rehomeLink()
        updateFallbackItem()
    }

    /// With nothing left to show (no widget in the menu bar, every desktop
    /// widget hidden, which is remembered across launches), a menu-bar item
    /// of the app's own offers "Show Hidden Widgets" and Quit, so the app
    /// is never running with no way back.
    private func updateFallbackItem() {
        let shown = widgets.contains { $0.item != nil || ($0.desk.map { !$0.hidden } ?? false) }
        if shown {
            if let f = fallbackItem { NSStatusBar.system.removeStatusItem(f) }
            fallbackItem = nil
            return
        }
        guard fallbackItem == nil else { return }
        log("psanim-menubar: every widget is hidden; the menu-bar item \"psanim\" shows them again")
        let f = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let b = f.button {
            b.image = NSImage(systemSymbolName: "eye.slash", accessibilityDescription: "psanim: hidden widgets")
            if b.image == nil { b.title = "psanim" }
            b.toolTip = "psanim: every widget is hidden"
        }
        let menu = NSMenu()
        let show = NSMenuItem(title: "Show Hidden Widgets", action: #selector(showHiddenFromMenu), keyEquivalent: "")
        show.target = self
        menu.addItem(show)
        menu.addItem(.separator())
        let quit = NSMenuItem(title: "Quit psanim", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
        quit.target = NSApp
        menu.addItem(quit)
        f.menu = menu
        fallbackItem = f
    }

    @objc private func showHiddenFromMenu() { showHidden() }

    @objc private func screensChanged() {
        widgets.forEach { $0.screenChanged() }
    }

    // MARK: pause

    private func observePause() {
        let ws = NSWorkspace.shared.notificationCenter
        let pairs: [(NSNotification.Name, NSNotification.Name, String)] = [
            (NSWorkspace.willSleepNotification, NSWorkspace.didWakeNotification, "sleep"),
            (NSWorkspace.screensDidSleepNotification, NSWorkspace.screensDidWakeNotification, "screen sleep"),
            (NSWorkspace.sessionDidResignActiveNotification, NSWorkspace.sessionDidBecomeActiveNotification, "session"),
        ]
        for (off, on, why) in pairs {
            ws.addObserver(forName: off, object: nil, queue: .main) { [weak self] _ in self?.pause(why) }
            ws.addObserver(forName: on, object: nil, queue: .main) { [weak self] _ in self?.resume(why) }
        }
        let dist = DistributedNotificationCenter.default()
        dist.addObserver(forName: .init("com.apple.screenIsLocked"), object: nil, queue: .main) { [weak self] _ in
            self?.pause("lock")
        }
        dist.addObserver(forName: .init("com.apple.screenIsUnlocked"), object: nil, queue: .main) { [weak self] _ in
            self?.resume("lock")
        }
    }

    private func pause(_ why: String) {
        let was = pausedBy.isEmpty
        pausedBy.insert(why)
        guard was else { return }
        log("psanim-menubar: paused (\(why))")
        link?.isPaused = true
        fallback?.invalidate()
        fallback = nil
        widgets.forEach { $0.stopFeeds() }
    }

    private func resume(_ why: String) {
        guard pausedBy.remove(why) != nil, pausedBy.isEmpty else { return }
        log("psanim-menubar: resumed (\(why))")
        widgets.forEach {
            $0.wake()
            $0.startSound()
        }
        widgets.forEach { $0.startFeeds() }
        lastLinkTick = CACurrentMediaTime()
        link?.isPaused = false
    }

    private func printStats() {
        log("psanim-menubar: ticks \(ticks)\(pausedBy.isEmpty ? "" : " paused by \(pausedBy.sorted())")")
        for w in widgets { log("  " + w.stats()) }
    }
}

/// Whether the login session's screen is locked now.
func screenIsLocked() -> Bool {
    guard let d = CGSessionCopyCurrentDictionary() as? [String: Any] else { return false }
    return (d["CGSSessionScreenIsLocked"] as? Bool) ?? ((d["CGSSessionScreenIsLocked"] as? Int) ?? 0 != 0)
}

func log(_ s: String) {
    FileHandle.standardError.write(Data((s + "\n").utf8))
}
