// The app: menu-bar only (no Dock icon), one status item per widget, one
// display link pacing them all, and everything paused while the screen is
// locked or asleep.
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
    private var widgets: [Widget] = []
    private var link: CADisplayLink?
    private var timer: Timer?
    /// When the display link last ticked, and the timer that stands in for
    /// it while it does not (its view hidden by a notch or a menu-bar
    /// manager, or on no screen) and nothing is paused.
    private var lastLinkTick = CACurrentMediaTime()
    private var fallback: Timer?
    /// Why everything is paused (sleep, screen sleep, lock, session switch).
    private var pausedBy = Set<String>()
    private var ticks = 0

    init(config: HostConfig, stats: Bool, timerPacing: Bool, openPanel: String?) {
        self.config = config
        self.openPanel = openPanel
        self.stats = stats
        self.timerPacing = timerPacing
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        log("psanim-menubar: library \(Movie.version); \(config.widgets.count) widget(s)")
        widgets = config.widgets.map { Widget(config: $0, host: config) }
        widgets.forEach { $0.startFeeds() }
        // The display link of the first item's view: it follows the screen
        // the menu bar is on (macOS 14's NSView.displayLink).
        if timerPacing {
            let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in self?.step() }
            RunLoop.main.add(t, forMode: .common)
            timer = t
            log("psanim-menubar: pacing with a timer (diagnostics), not the display link")
        } else if let view = widgets.first?.item.button {
            let l = view.displayLink(target: self, selector: #selector(tick(_:)))
            l.preferredFrameRateRange = CAFrameRateRange(minimum: 10, maximum: 60, preferred: 30)
            l.add(to: .main, forMode: .common)
            link = l
            observePause()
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
            log("psanim-menubar: the display link ticks again; fallback timer stopped")
        }
        step()
    }

    /// Once a second: if the display link has not ticked for 2 s while
    /// nothing is paused, pace with a 30 Hz timer until it does.
    private func watchLink() {
        guard link != nil, pausedBy.isEmpty, fallback == nil,
              CACurrentMediaTime() - lastLinkTick > 2 else { return }
        log("psanim-menubar: the display link has not ticked for 2 s; pacing with a timer until it does")
        let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in self?.step() }
        RunLoop.main.add(t, forMode: .common)
        fallback = t
    }

    private func step() {
        ticks += 1
        let now = CACurrentMediaTime()
        for w in widgets { w.tick(now: now) }
    }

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
            $0.startFeeds()
        }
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
