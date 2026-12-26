// One widget: its menu-bar item, its desktop or floating window, its
// panel (a popover with a larger view), its full-screen window, its feeds
// and the signals they set.
import AppKit
import PsanimHostCore
import QuartzCore

final class Widget: NSObject, NSPopoverDelegate {
    let config: WidgetConfig
    let host: HostConfig
    /// The menu-bar item and its surface, when `place` has the menu bar.
    let item: NSStatusItem?
    let bar: Surface?
    /// The bar's picture when it is not a template image (#273).
    private var barPicture: BarPicture?
    /// The desktop or floating window, when `place` has one.
    private(set) var desk: Desk?
    private(set) var panel: Surface?
    /// The full-screen window, while open (issue #309).
    private(set) var fullScreen: FullScreen?
    /// Diagnostics: full screen at the window's whole pixel size.
    var fullScreenNative = false
    /// Diagnostics (`--timer`): the full-screen window draws while occluded.
    var fullScreenWhenOccluded = false
    /// The full-screen window opened or closed (the app moves the display link).
    var onFullScreenChange: (() -> Void)?
    private let popover = NSPopover()
    private let panelImage = NSImageView()
    private let panelStatus = NSTextField(wrappingLabelWithString: "")
    private let showHiddenButton = NSButton(title: "Show Hidden Widgets", target: nil, action: nil)
    private let fullScreenButton = NSButton(title: "Full Screen", target: nil, action: nil)
    /// Whether some desktop widget is hidden, and show them all (set by the app).
    var anyHidden: (() -> Bool)? {
        didSet { desk?.anyHidden = anyHidden }
    }
    var onShowHidden: (() -> Void)? {
        didSet { desk?.onShowHidden = onShowHidden }
    }
    private let t0 = CACurrentMediaTime()
    private var signals: [String: Double] = [:]
    /// Text signals (`textsignal`), given to every surface each frame.
    private var texts: [String: String] = [:]
    private var feedErrors: [String: String] = [:]
    /// Signals with nothing to read (a Mac with no battery): left unset,
    /// said once on stderr, not in the panel.
    private var feedAbsent: [String: String] = [:]
    private var pollers: [FeedPoller] = []
    private var systemPollers: [SystemPoller] = []
    private let clockNames: [String]
    /// The signal names the config declares (a feed named `weektime` replaces the wall clock's).
    private let declaredSignals: [String]
    /// Readings of the recorded signals, given to each movie with their times.
    private var log = SignalLog()
    /// The signals that are recorded rather than set (a `cores` feed adds one per core).
    private var recorded: Set<String> = []
    /// The audio feed, if any, and its readings on the widget's clock.
    private var audioFeed: AudioFeed?
    private var audioLog = AudioLog()
    private var statsRows = 0
    /// The file feeds (agents), and the events they give the movies.
    private var fileFeeds: [String: FileFeedState] = [:]
    private var filePollers: [FilePoller] = []
    private var events = EventLog()
    /// The widget's sound out (#476), when its config turns sound on; one
    /// surface at a time sounds (`tick`). Muted from a menu, remembered
    /// across launches (`mutes`, #580).
    private var soundOut: SoundOut?
    /// Its OSC out (#478), when its config gives `sound.osc`: every sound
    /// played (or that would be, with `on` false) is sent there too.
    private var oscOut: OscOut?
    private(set) var muted = false
    private let mutes: Mutes
    private var soundStats = SoundStats()
    /// How far the sounding surface's frames have taken the movie's cues:
    /// one for all the surfaces (#684).
    private let cueCursor = CueCursorBox()

    /// `deskIndex`: this widget's place among the desktop widgets.
    init(config: WidgetConfig, host: HostConfig, deskIndex: Int, positions: Positions, column: DefaultColumn,
         mutes: Mutes)
    {
        self.config = config
        self.host = host
        self.mutes = mutes
        if config.place.contains(.menubar) {
            item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            bar = Surface(kind: .menubar, widget: config, host: host, heightPx: 36)
        } else {
            item = nil
            bar = nil
        }
        clockNames = config.signals.filter { $0.value.feed == .clock }.map(\.key)
        declaredSignals = Array(config.signals.keys)
        super.init()
        var system: [Double: [(name: String, feed: FeedConfig)]] = [:]
        for (name, feed) in config.signals.sorted(by: { $0.key < $1.key }) {
            if feed.record { recorded.insert(name) }
            if let v = feed.initial {
                if feed.record { log.append(name, t: 0, value: v) } else { signals[name] = v }
            }
            switch feed.feed {
            case .clock: continue
            case .system: system[feed.every, default: []].append((name, feed))
            case .audio:
                // The bank's size is a constant signal; the rest are recorded per row.
                recorded.remove(name)
                signals["\(name).bands"] = Double(feed.bands)
                // A widget that plays sounds is not heard by the system output's tap.
                let a = AudioFeed(name: name, config: feed, fileURL: host.feedFileURL(feed), widget: config.name,
                                  excludeSelf: host.anySound)
                a.onReadings = { [weak self] rows, onsets in self?.audioReadings(rows, onsets) }
                a.onStatus = { [weak self] why in self?.audioStatus(name, why) }
                audioFeed = a
            case .file:
                let path = host.feedFileURL(feed)?.path ?? ""
                fileFeeds[name] = FileFeedState(config: feed)
                let p = FilePoller(signal: name, config: feed, path: path, widget: config.name)
                p.onResult = { [weak self, weak p] r, wall, at, run in
                    guard let p else { return }
                    guard run == p.run, let self else { p.finish(keep: false); return }   // from before a stop
                    p.finish(keep: self.fileResult(name, r, wall: wall, at: at))
                }
                filePollers.append(p)
            case .command, .http:
                let p = FeedPoller(signal: name, config: feed, widget: config.name)
                p.onResult = { [weak self, weak p] n, r, at, run in
                    guard let p, run == p.run else { return }   // from before a stop
                    self?.feedResult(n, r, at: at)
                }
                pollers.append(p)
            }
        }
        for (every, group) in system.sorted(by: { $0.key < $1.key }) {
            let p = SystemPoller(signals: group, every: every, widget: config.name)
            p.onResult = { [weak self, weak p] r, at, run in
                guard let p, run == p.run else { return }   // from before a stop
                self?.systemResult(r, at: at)
            }
            systemPollers.append(p)
        }
        if let button = item?.button {
            button.title = config.name   // until the first frame
            button.imagePosition = .imageOnly
            button.target = self
            button.action = #selector(toggle(_:))
            // A right-click (or Control-click) opens the item's menu.
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
            button.toolTip = config.name
        }
        bar?.onImage = { [weak self] img, _, err in self?.showBar(img, err) }
        // The pointer anywhere, from where each picture is on screen (#215).
        bar?.pointerOnScreen = { [weak self] in
            guard let button = self?.item?.button, let w = button.window, let size = button.image?.size else { return nil }
            let box = w.convertToScreen(button.convert(button.bounds, to: nil))
            return (NSEvent.mouseLocation, DesktopGeometry.centred(size, in: box))
        }
        if config.sound.on {
            let name = config.name
            let out = SoundOut(config: config.sound, files: host.soundFileURLs(config), label: name,
                               voice: { Movie.voice($0, $1, rate: $2) }, clock: SoundOut.hostClock)
            out.warn = { m in FileHandle.standardError.write(Data("psanim-menubar: \(name): \(m)\n".utf8)) }
            soundOut = out
        }
        if let endpoint = config.sound.osc {
            let name = config.name
            let o = OscOut(endpoint: endpoint, label: name)
            o.warn = { m in FileHandle.standardError.write(Data("psanim-menubar: \(name): \(m)\n".utf8)) }
            oscOut = o
        }
        if soundOut != nil || oscOut != nil, mutes.isMuted(config.name) {
            muted = true
            psanim_menubar.log("psanim-menubar: \(config.name): sound muted (remembered; Mute Sound in its menu turns it back on)")
        }
        buildPanel()
        if let bar {
            let px = barHeightPx()
            if px == bar.heightPx { bar.load() } else { bar.setHeight(px) }   // setHeight loads
        }
        if config.windowPlace != nil {
            let d = Desk(config: config, host: host, index: deskIndex, positions: positions, column: column)
            d.widgetStart = t0
            d.onOpenPanel = { [weak self] view in self?.openPanel(from: view) }
            d.onImage = { [weak self] _ in self?.updateStatus() }
            d.fullScreenItems = { [weak self, weak d] in
                self?.fullScreenMenuItems(defaultScreen: d?.window.screen) ?? []
            }
            d.soundItems = { [weak self] in self?.soundMenuItems() ?? [] }
            d.surface.onSounds = { [weak self] s, t, i, k in self?.sounds(s, frameTime: t, interval: i, tickInterval: k) }
            d.surface.onCues = { [weak self] c in self?.playCues(c) }
            d.surface.cueCursor = cueCursor
            desk = d
        }
    }

    // MARK: sizes

    var scale: CGFloat {
        item?.button?.window?.backingScaleFactor ?? desk?.scale ?? NSScreen.main?.backingScaleFactor ?? 2
    }

    /// The menu bar's thickness less a margin, unless the config says.
    var barHeightPoints: CGFloat {
        config.menubar.height.map { CGFloat($0) } ?? max(12, min(NSStatusBar.system.thickness, 24) - 4)
    }

    func barHeightPx() -> Int { Int((barHeightPoints * scale).rounded()) }

    var panelHeightPoints: CGFloat { CGFloat(config.panel.height ?? 120) }

    /// The screen or its scale changed: render at the new pixel size.
    func screenChanged() {
        bar?.setHeight(barHeightPx())
        panel?.setHeight(Int((panelHeightPoints * scale).rounded()))
        desk?.screensChanged()
        fullScreen?.screensChanged()
    }

    // MARK: frames

    func tick(now: CFTimeInterval) {
        let elapsed = now - t0
        let sig = frameSignals(signals, clockNames: clockNames, declared: declaredSignals)
        let txt = texts.sorted { $0.key < $1.key }.map { ($0.key, $0.value) }
        // The waveform banks, made once a tick and only if a surface draws.
        var waveMade = false
        var waveBanks: AudioWaveBanks?
        let wave = { [audioFeed] () -> AudioWaveBanks? in
            if !waveMade { waveBanks = audioFeed?.wave(); waveMade = true }
            return waveBanks
        }
        // The one surface that sounds: the one being used (full screen, the
        // open panel, else the desktop window); the menu bar's never does.
        let sounding: Surface? = soundOut?.running == true || oscOut?.running == true
            ? fullScreen?.surface ?? (popover.isShown ? panel : nil) ?? desk.flatMap { $0.hidden ? nil : $0.surface }
            : nil
        for s in [bar, panel, desk?.surface, fullScreen?.surface].compactMap({ $0 }) { s.soundOn = s === sounding }
        // One cue cursor for every surface (#684): kept across a takeover,
        // so no cue plays twice; afresh once sounding starts again.
        if sounding == nil { cueCursor.cursor.reset() }
        if let bar, let w = item?.button?.window, w.occlusionState.contains(.visible) {
            bar.tick(now: now, elapsed: elapsed, signals: sig, log: log, audio: audioLog, wave: wave, events: events,
                     texts: txt)
        }
        desk?.tick(now: now, elapsed: elapsed, signals: sig, log: log, audio: audioLog, wave: wave, events: events,
                   texts: txt)
        // The panel's first frame is drawn before its window can be
        // visible: until then the popover has nothing to show, no size.
        if popover.isShown, let panel,
           panel.framesDrawn == 0 || panelImage.window?.occlusionState.contains(.visible) == true
        {
            panel.tick(now: now, elapsed: elapsed, signals: sig, log: log, audio: audioLog, wave: wave, events: events,
                       texts: txt)
        }
        fullScreen?.tick(now: now, elapsed: elapsed, signals: sig, log: log, audio: audioLog, wave: wave, events: events,
                         texts: txt)
    }

    private func showBar(_ img: CGImage, _ err: MovieError?) {
        guard let button = item?.button else { return }
        let s = scale
        let size = NSSize(width: CGFloat(img.width) / s, height: CGFloat(img.height) / s)
        if err == nil && !config.menubar.template {
            // In a layer: an image set on the button costs a snapshot per replicant.
            let p = barPicture ?? BarPicture(button: button)
            barPicture = p
            p.show(img, size: size)
        } else {
            barPicture?.hide()
            let ns = NSImage(cgImage: img, size: size)
            ns.isTemplate = err == nil && config.menubar.template
            button.image = ns
        }
        if !button.title.isEmpty { button.title = "" }
        let tip = err.map { "\(config.name): \($0.kind): \($0.message)" } ?? config.name
        if button.toolTip != tip { button.toolTip = tip }
        updateStatus()
    }

    // MARK: feeds

    func startFeeds() {
        pollers.forEach { $0.start() }
        systemPollers.forEach { $0.start() }
        filePollers.forEach { $0.start() }
        audioFeed?.start()
    }

    // MARK: sound

    /// Start the sound out and the OSC out, unless muted. The app starts
    /// every widget's before any feed, so this process is known to Core
    /// Audio when an output tap looks for it to leave out (#580).
    func startSound() {
        guard !muted else { return }
        oscOut?.start()
        guard let out = soundOut, let why = out.start() else { return }
        FileHandle.standardError.write(Data("psanim-menubar: \(config.name): sound: \(why)\n".utf8))
    }

    /// A frame of the sounding surface, as its picture goes up, and its
    /// sounds: each at its time on the sound out's clock (docs/audio.md, "Live").
    private func sounds(_ s: [SoundEvent], frameTime: Double, interval: Double, tickInterval: Double) {
        let local = soundOut?.running == true, osc = oscOut?.running == true
        guard local || osc, !muted else { return }
        let shown = CACurrentMediaTime()
        let (play, dropped) = SoundTiming.schedule(s, frameTime: frameTime, shown: shown, interval: interval,
                                                   tickInterval: tickInterval)
        soundStats.frame(shown: shown, frameTime: frameTime, plays: play.map(\.1), dropped: dropped)
        if local { soundOut?.play(play) }
        // The wall clock against the host's, read once a frame.
        if osc, !play.isEmpty {
            oscOut?.send(OSC.soundPackets(play, hostNow: CACurrentMediaTime(), unixNow: Date().timeIntervalSince1970))
        }
    }

    /// The movie's cues (`/Cues`, #194) the sounding surface's frame took,
    /// each at its host time: played as a frame's sounds are, by the sound
    /// out and the OSC out, unless muted.
    private func playCues(_ play: [(SoundEvent, Double)]) {
        let local = soundOut?.running == true, osc = oscOut?.running == true
        guard local || osc, !muted, !play.isEmpty else { return }
        soundStats.cues(played: play.count)
        if local { soundOut?.play(play) }
        if osc {
            oscOut?.send(OSC.soundPackets(play, hostNow: CACurrentMediaTime(), unixNow: Date().timeIntervalSince1970))
        }
    }

    /// "Mute Sound", for a widget whose config turns sound or OSC on.
    func soundMenuItems() -> [NSMenuItem] {
        guard soundOut != nil || oscOut != nil else { return [] }
        let i = NSMenuItem(title: "Mute Sound", action: #selector(toggleMute), keyEquivalent: "")
        i.target = self
        i.state = muted ? .on : .off
        return [i]
    }

    @objc private func toggleMute() {
        muted.toggle()
        mutes.set(config.name, muted: muted)
        if muted {
            soundOut?.stop()
            oscOut?.stop()
        } else {
            startSound()
        }
    }

    /// Stopped (sleep, a screen lock): the widget's clock runs on, so the
    /// recorded readings have a gap here, and `samplestart` says where
    /// they resume, so a movie does not draw a line across it.
    func stopFeeds() {
        log.markGap(at: CACurrentMediaTime() - t0)
        pollers.forEach { $0.stop() }
        systemPollers.forEach { $0.stop() }
        filePollers.forEach { $0.stop() }
        audioFeed?.stop()
        soundOut?.stop()
        oscOut?.stop()
    }

    /// A file feed's poll: its new lines, read at `wall` (seconds since
    /// 1970) and `at` (CACurrentMediaTime). Lines put the agents in the
    /// tracker; those that came while the widget was open, and not late
    /// (after a sleep), are events too. Every poll moves the tracker's
    /// clock on (its counts span a window) and sets the signals. Answers
    /// whether the lines were taken.
    private func fileResult(_ name: String, _ r: Result<[String], FeedError>, wall: Double, at: CFTimeInterval) -> Bool {
        guard var f = fileFeeds[name] else { return false }
        let now = CACurrentMediaTime() - t0
        var taken = false
        switch r {
        case .success(let lines):
            feedErrors[name] = nil
            taken = true
            let readAt = at - t0
            // Lines stamped earlier than this were written while the feed
            // was not reading (before the widget opened, or during a sleep).
            // Never before the widget opened (time 0): those were read back.
            let late = max(0, readAt - max(2, 3 * f.config.every))
            for l in lines {
                guard let line = AgentLine.parse(l) else { continue }
                let t = f.clock.widgetTime(line, wallNow: wall, now: readAt)
                f.queue.append((line, t, f.config.replay || t >= late))
            }
        case .failure(let e):
            failed(name, e.message)
        }
        // Lines due by now (a replay's are due at their recorded times).
        var changed = false
        while let (line, t, live) = f.queue.first, t <= now {
            f.queue.removeFirst()
            // Time passes up to each line, so a batch read at once (the
            // tail read back at the start) gives the slots as live lines would.
            for e in f.tracker.advance(now: t) + f.tracker.apply(line, at: t, events: live) {
                events.append("\(name).\(e.name)", t: e.t)
                changed = true
            }
        }
        // Stops that settled since the last line finish their agents.
        for e in f.tracker.advance(now: now) {
            events.append("\(name).\(e.name)", t: e.t)
            changed = true
        }
        fileFeeds[name] = f
        for (k, v) in f.tracker.signals(prefix: name, now: now) where signals[k] != v {
            signals[k] = v
            changed = true
        }
        for (k, v) in f.tracker.texts(prefix: name) where texts[k] != v {
            texts[k] = v
            changed = true
        }
        if changed { markAllDirty() }
        updateStatus()
        return taken
    }

    /// Audio rows and onsets, timed on CACurrentMediaTime's clock.
    private func audioReadings(_ rows: [(t: Double, level: Double, bands: [Double])], _ onsets: [Double]) {
        for r in rows { audioLog.append(t: r.t - t0, level: r.level, bands: r.bands) }
        for t in onsets { audioLog.onset(t: t - t0) }
        // Not marked as an input: readings come 100 times a second, so the
        // frames come at the widget's `fps` and read the newest rows.
    }

    /// The audio feed stopped or could not start (why), or runs (nil).
    private func audioStatus(_ name: String, _ why: String?) {
        if let why { failed(name, why) } else { feedErrors[name] = nil }
        updateStatus()
    }

    private func feedResult(_ name: String, _ r: Result<Double, FeedError>, at: CFTimeInterval) {
        switch r {
        case .success(let v): took([(name, v)], at: at)
        case .failure(let e): failed(name, e.message)
        }
        updateStatus()
    }

    private func systemResult(_ results: [(String, SystemValue)], at: CFTimeInterval) {
        var values: [(String, Double)] = []
        for (name, r) in results {
            switch r {
            case .values(let vs):
                // A `cores` feed's per-core signals are recorded as the feed is.
                if config.signals[name]?.record == true { vs.forEach { recorded.insert($0.0) } }
                values += vs
                feedErrors[name] = nil
            case .pending:
                break
            case .absent(let why):
                if feedAbsent[name] != why {
                    FileHandle.standardError.write(Data("psanim-menubar: \(config.name): feed \(name): \(why); left unset\n".utf8))
                }
                feedAbsent[name] = why
                feedErrors[name] = nil   // read, so not stale (after a reading that timed out)
            case .failure(let e):
                failed(name, e.message)
            }
        }
        took(values, at: at)
        updateStatus()
    }

    /// New values read at `at` (CACurrentMediaTime): recorded with that
    /// time, or held until the next.
    private func took(_ values: [(String, Double)], at: CFTimeInterval) {
        let t = at - t0
        var changed = false
        for (name, v) in values {
            feedErrors[name] = nil
            if recorded.contains(name) {
                log.append(name, t: t, value: v)
                changed = true
            } else if signals[name] != v {
                signals[name] = v
                changed = true
            }
        }
        if changed { markAllDirty() }
    }

    /// A failed poll: the signal keeps its last value, and the panel says
    /// why it is stale. The same reason again is not printed again.
    private func failed(_ name: String, _ message: String) {
        if feedErrors[name] != message {
            FileHandle.standardError.write(Data("psanim-menubar: \(config.name): feed \(name): \(message)\n".utf8))
        }
        feedErrors[name] = message
    }

    /// Everything after the first wake: marks every surface to draw again.
    func wake() { markAllDirty() }

    private func markAllDirty() {
        bar?.markDirty()
        panel?.markDirty()
        desk?.surface.markDirty()
        fullScreen?.surface.markDirty()
    }

    // MARK: panel

    private func buildPanel() {
        panelImage.imageScaling = .scaleProportionallyUpOrDown
        panelStatus.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        panelStatus.textColor = .secondaryLabelColor
        panelStatus.preferredMaxLayoutWidth = 320
        let quit = NSButton(title: "Quit psanim", target: NSApp, action: #selector(NSApplication.terminate(_:)))
        quit.bezelStyle = .rounded
        quit.controlSize = .small
        showHiddenButton.target = self
        showHiddenButton.action = #selector(showHidden)
        showHiddenButton.bezelStyle = .rounded
        showHiddenButton.controlSize = .small
        showHiddenButton.isHidden = true
        fullScreenButton.target = self
        fullScreenButton.action = #selector(fullScreenFromPanel)
        fullScreenButton.bezelStyle = .rounded
        fullScreenButton.controlSize = .small
        let buttons = NSStackView(views: [fullScreenButton, showHiddenButton, quit])
        buttons.orientation = .horizontal
        buttons.spacing = 8
        let stack = NSStackView(views: [panelImage, panelStatus, buttons])
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 10, right: 12)
        let vc = NSViewController()
        vc.view = stack
        popover.contentViewController = vc
        popover.behavior = .transient
        popover.delegate = self
    }

    @objc private func toggle(_ sender: Any?) {
        if let e = NSApp.currentEvent,
           e.type == .rightMouseUp || e.modifierFlags.contains(.control)
        {
            showItemMenu()
            return
        }
        if popover.isShown {
            popover.performClose(sender)
            return
        }
        openPanel()
    }

    /// The menu-bar item's menu: the panel, the hidden widgets, quit.
    private func showItemMenu() {
        guard let item else { return }
        if popover.isShown { popover.performClose(nil) }
        let menu = NSMenu()
        menu.autoenablesItems = false
        let open = NSMenuItem(title: "Open Panel", action: #selector(openPanelFromMenu), keyEquivalent: "")
        open.target = self
        menu.addItem(open)
        let show = NSMenuItem(title: "Show Hidden Widgets", action: #selector(showHidden), keyEquivalent: "")
        show.target = self
        show.isEnabled = anyHidden?() ?? false
        menu.addItem(show)
        for i in fullScreenMenuItems(defaultScreen: nil) { menu.addItem(i) }
        for i in soundMenuItems() { menu.addItem(i) }
        menu.addItem(.separator())
        let quit = NSMenuItem(title: "Quit psanim", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "")
        quit.target = NSApp
        menu.addItem(quit)
        // Shown as the item's own menu, then taken off so a click opens the panel again.
        item.menu = menu
        item.button?.performClick(nil)
        item.menu = nil
    }

    @objc private func openPanelFromMenu() { openPanel() }

    // MARK: full screen

    /// "Full Screen" (or "Exit Full Screen"), on `defaultScreen` or the
    /// pointer's; with more than one display, one item per display too.
    func fullScreenMenuItems(defaultScreen: NSScreen?) -> [NSMenuItem] {
        if fullScreen != nil {
            let exit = NSMenuItem(title: "Exit Full Screen", action: #selector(exitFullScreen), keyEquivalent: "")
            exit.target = self
            return [exit]
        }
        let screens = NSScreen.screens
        let one = NSMenuItem(title: "Full Screen", action: #selector(fullScreenFromMenu(_:)), keyEquivalent: "")
        one.target = self
        one.representedObject = defaultScreen
        guard screens.count > 1 else { return [one] }
        let on = NSMenuItem(title: "Full Screen On", action: nil, keyEquivalent: "")
        let sub = NSMenu()
        for s in screens {
            let i = NSMenuItem(title: s.localizedName, action: #selector(fullScreenFromMenu(_:)), keyEquivalent: "")
            i.target = self
            i.representedObject = s
            sub.addItem(i)
        }
        on.submenu = sub
        return [one, on]
    }

    @objc private func fullScreenFromMenu(_ sender: NSMenuItem) {
        openFullScreen(on: sender.representedObject as? NSScreen)
    }

    @objc private func fullScreenFromPanel() {
        let screen = panelImage.window?.screen
        if popover.isShown { popover.performClose(nil) }
        openFullScreen(on: screen)
    }

    @objc private func exitFullScreen() { fullScreen?.close() }

    /// Open the widget full screen on `screen` (else the pointer's), or move
    /// it there if it is open on another.
    func openFullScreen(on screen: NSScreen? = nil) {
        guard let s = screen ?? NSScreen.withPointer ?? NSScreen.screens.first else { return }
        if let f = fullScreen {
            if f.screen.displayID == s.displayID { return }
            f.close()
        }
        let f = FullScreen(config: config, host: host, screen: s, native: fullScreenNative)
        f.onClose = { [weak self, weak f] in
            guard let self, fullScreen === f else { return }
            fullScreen = nil
            onFullScreenChange?()
            updateStatus()
        }
        f.onImage = { [weak self] _ in self?.updateStatus() }
        f.surface.onSounds = { [weak self] s, t, i, k in self?.sounds(s, frameTime: t, interval: i, tickInterval: k) }
        f.surface.onCues = { [weak self] c in self?.playCues(c) }
        f.surface.cueCursor = cueCursor
        f.drawWhenOccluded = fullScreenWhenOccluded
        fullScreen = f
        onFullScreenChange?()
    }

    @objc private func showHidden() {
        onShowHidden?()
        showHiddenButton.isHidden = !(anyHidden?() ?? false)
    }

    /// The panel, beside `view` (the desktop window, from its menu), else
    /// under the menu-bar item, else beside the desktop window.
    func openPanel(from view: NSView? = nil) {
        guard let anchor = view ?? item?.button ?? desk.flatMap({ $0.hidden ? nil : $0.view }), !popover.isShown else { return }
        if panel == nil {
            let p = Surface(kind: .panel, widget: config, host: host,
                            heightPx: Int((panelHeightPoints * scale).rounded()))
            p.onImage = { [weak self] img, _, err in self?.showPanel(img, err) }
            p.onSounds = { [weak self] s, t, i, k in self?.sounds(s, frameTime: t, interval: i, tickInterval: k) }
            p.onCues = { [weak self] c in self?.playCues(c) }
            p.cueCursor = cueCursor
            p.pointerOnScreen = { [weak self] in
                guard let v = self?.panelImage, let w = v.window, let size = v.image?.size else { return nil }
                let box = w.convertToScreen(v.convert(v.bounds, to: nil))
                return (NSEvent.mouseLocation, DesktopGeometry.centred(size, in: box))
            }
            panel = p
            p.load()
        } else {
            panel?.markDirty()
        }
        showHiddenButton.isHidden = !(anyHidden?() ?? false)
        updateStatus()
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
    }

    private func showPanel(_ img: CGImage, _ err: MovieError?) {
        let s = scale
        let size = NSSize(width: CGFloat(img.width) / s, height: CGFloat(img.height) / s)
        if panelImage.image?.size != size {
            panelImage.removeConstraints(panelImage.constraints)
            panelImage.widthAnchor.constraint(equalToConstant: size.width).isActive = true
            panelImage.heightAnchor.constraint(equalToConstant: size.height).isActive = true
        }
        panelImage.image = NSImage(cgImage: img, size: size)
        updateStatus()
    }

    private func updateStatus() {
        var lines: [String] = []
        // Recorded signals are what the widget draws, often many: only
        // their errors are listed.
        // A file feed's slot banks are for the movie: only its counts are listed.
        let banks = fileFeeds.keys.flatMap { n in ["slot", "since", "until", "slots"].map { "\(n).\($0)" } }
        for (name, v) in signals.sorted(by: { $0.key < $1.key })
            where !banks.contains(where: { name == $0 || name.hasPrefix($0 + ".") })
        {
            lines.append("\(name) = \(formatNumber(v))\(feedErrors[name].map { "  (stale: \($0))" } ?? "")")
        }
        for (name, e) in feedErrors.sorted(by: { $0.key < $1.key }) where signals[name] == nil {
            lines.append("\(name): \(e)")
        }

        for s in [bar, desk?.surface, panel, fullScreen?.surface].compactMap({ $0 }) {
            if let e = s.lastError {
                lines.append("\(s.kind.rawValue): \(e.kind): \(e.message.split(separator: "\n").first ?? "")")
            }
        }
        panelStatus.stringValue = lines.isEmpty ? config.name : "\(config.name)\n" + lines.joined(separator: "\n")
    }

    func stats() -> String {
        func s(_ x: Surface?) -> String {
            guard let x, let p = x.pacer else { return "-" }
            // asked: frames the pacer sent; slept: the engine knew they would
            // repeat; drawn: rendered; same: rendered, pixels as before;
            // skipped: ticks with no new frame number or input.
            // ms: the mean per frame drawn in the last interval, in the
            // render, making the image, and on the main thread.
            let ms = x.takeTimes().map { String(format: " ms %.2f/%.2f/%.2f", $0.render, $0.image, $0.main) } ?? ""
            return "asked \(p.framesDrawn) slept \(x.framesSlept) drawn \(x.framesDrawn) same \(x.framesUnchanged) skipped \(p.frameSkips)\(ms)\(x.lastError.map { " error \($0.kind)" } ?? "")"
        }
        let barVisible = item?.button?.window?.occlusionState.contains(.visible) ?? false
        let panelVisible = panelImage.window?.occlusionState.contains(.visible) ?? false
        let panelState = popover.isShown ? (panelVisible ? "shown, visible" : "shown, occluded") : "closed"
        let barPart = item == nil ? "" : "bar[\(barVisible ? "visible" : "hidden")] \(s(bar)); "
        let deskPart = desk.map { "\($0.stats()) \(s($0.surface)); " } ?? ""
        var audioPart = ""
        if audioFeed != nil {
            // Rows since the last stats line, and how far behind now the
            // newest row's time is (the window's half plus the device's buffer).
            let rows = audioLog.rowsTotal - statsRows
            statsRows = audioLog.rowsTotal
            let age = audioLog.rows.last.map { "\(Int(((CACurrentMediaTime() - t0 - $0.t) * 1000).rounded())) ms" } ?? "-"
            // The system output exactly silent since it started (#677).
            let silent = audioFeed?.silentHint == true ? " (exactly silent: no permission?)" : ""
            audioPart = "; audio rows \(rows) newest \(age) ago\(silent)"
        }
        let fullPart = fullScreen.map { "; \($0.stats()) \(s($0.surface))" } ?? ""
        let oscPart = oscOut.map { o -> String in
            let (sent, failed) = o.takeCounts()
            return " osc \(o.running ? "" : "(stopped) ")sent \(sent) failed \(failed)"
        } ?? ""
        let soundPart = soundOut.map { out -> String in
            var part = "; \(out.running ? (out.idle ? "(idle) " : "") : "(stopped) ")\(soundStats.take())"
            // Where the mixer put them: on their sample, or late at a
            // buffer's start; and how far ahead of now a buffer is heard.
            if let (m, lead) = out.takeTiming(), m.onTime + m.late > 0 || m.hostTimed + m.guessed > 0 {
                if let lead { part += String(format: " lead %.1f ms", lead * 1000) }
                part += String(format: " mix on time %d late %d (max %.1f ms)", m.onTime, m.late, m.lateMax * 1000)
                if m.aheadCount > 0 { part += String(format: " ahead %.1f ms", m.aheadSum / Double(m.aheadCount) * 1000) }
                if m.guessed > 0 { part += " (no host time in \(m.guessed) of \(m.hostTimed + m.guessed) renders)" }
            }
            return part + oscPart
        } ?? (oscOut == nil ? "" : "; \(soundStats.take())\(oscPart)")
        // Each file feed: agents running, and events given so far.
        let filePart = fileFeeds.sorted { $0.key < $1.key }
            .map { "; \($0.key) running \($0.value.tracker.runningCount) events \(events.lastSeq)" }.joined()
        return "\(config.name): \(barPart)\(deskPart)panel[\(panelState)] \(s(panel))\(fullPart)\(audioPart)\(filePart)\(soundPart)"
    }

    func close() {
        stopFeeds()
        bar?.close()
        panel?.close()
        desk?.close()
        fullScreen?.close()
        if let item { NSStatusBar.system.removeStatusItem(item) }
    }
}

/// One file feed's state on the main thread: the agents it has seen, the
/// clock that puts its lines on the widget's, and lines not yet due (a
/// replay's, each at its time), with whether each is an event.
struct FileFeedState {
    let config: FeedConfig
    var tracker: AgentTracker
    var clock: AgentClock
    var queue: [(AgentLine, Double, Bool)] = []

    init(config: FeedConfig) {
        self.config = config
        tracker = AgentTracker(slots: config.slots, window: config.window, stale: config.stale, settle: config.settle)
        clock = AgentClock(replay: config.replay)
    }
}

/// The widgets muted from their menus, shared by every widget and written
/// after each change (#580).
final class Mutes {
    private var store: MuteStore

    init(url: URL) {
        let (s, problem) = MuteStore.load(url)
        store = s
        if let problem { log("psanim-menubar: \(problem)") }
    }

    func isMuted(_ name: String) -> Bool { store.isMuted(name) }

    func set(_ name: String, muted: Bool) {
        guard store.isMuted(name) != muted else { return }
        do {
            if let problem = try store.set(name, muted: muted) {
                log("psanim-menubar: \(problem); the old file is kept as \(store.backupURL.path)")
            }
        } catch {
            log("psanim-menubar: cannot save \(store.url.path): \(error)")
        }
    }
}
