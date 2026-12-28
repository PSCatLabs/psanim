// The feed file: which widgets to show, what they draw, and where each
// signal comes from. hosts/macos/README.md documents the format.
import CoreGraphics
import Foundation

/// A parameter value: the library reads text as `--param` does (a number
/// if it parses as one, else a string), so numbers and booleans become text.
public struct ParamValue: Decodable, Equatable {
    public var text: String

    public init(_ text: String) { self.text = text }

    public init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self) {
            text = s
        } else if let b = try? c.decode(Bool.self) {
            text = b ? "true" : "false"
        } else if let d = try? c.decode(Double.self) {
            text = formatNumber(d)
        } else {
            throw DecodingError.dataCorruptedError(
                in: c, debugDescription: "a parameter is text, a number or true/false (arrays cannot be passed)")
        }
    }
}

/// How the widget's clock (seconds since it opened) maps to movie time,
/// as `time` on `<psanim-widget>`.
public enum TimeMode: String, Decodable {
    case loop, hold, run
}

/// One place a widget is drawn: the menu bar or its panel.
public struct SurfaceConfig: Decodable, Equatable {
    /// Height in points; the movie is rendered at this times the screen's scale.
    public var height: Double?
    /// Parameters added to (and overriding) the widget's own for this surface.
    public var params: [String: ParamValue]
    /// Menu bar only: draw as a template image (brightness becomes
    /// opacity; macOS tints it for a light or dark bar).
    public var template: Bool
    /// A template image: what its opacity follows, each frame's own
    /// brightest pixel (default) or the brightness as drawn.
    public var brightness: TemplateBrightness

    public init(height: Double? = nil, params: [String: ParamValue] = [:], template: Bool = false,
                brightness: TemplateBrightness = .normalized) {
        self.height = height
        self.params = params
        self.template = template
        self.brightness = brightness
    }

    enum CodingKeys: String, CodingKey { case height, params, template, brightness }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        height = try c.decodeIfPresent(Double.self, forKey: .height)
        params = try c.decodeIfPresent([String: ParamValue].self, forKey: .params) ?? [:]
        template = try c.decodeIfPresent(Bool.self, forKey: .template) ?? false
        let named = try c.decodeIfPresent(String.self, forKey: .brightness)
        guard let b = named.map(TemplateBrightness.init(rawValue:)) ?? .normalized else {
            throw DecodingError.dataCorruptedError(
                forKey: .brightness, in: c, debugDescription: "`brightness` is \"normalized\" or \"drawn\"")
        }
        if named != nil && !template {
            throw DecodingError.dataCorruptedError(
                forKey: .brightness, in: c, debugDescription: "`brightness` is for a menu-bar view with `template: true`")
        }
        brightness = b
    }
}

/// What an `audio` feed without a `file` hears.
public enum AudioSource: String, Decodable, Sendable {
    /// The default input device (the microphone).
    case input
    /// Everything the Mac plays, through a Core Audio process tap (macOS
    /// 14.2 and later; #199).
    case output
}

/// Where a signal's value comes from.
public enum FeedKind: String, Decodable {
    /// Local seconds since midnight, set before every frame.
    case clock
    /// A shell command run every `every` seconds; its standard output is the value.
    case command
    /// An HTTP GET every `every` seconds; the JSON value at `path` is the value.
    case http
    /// The machine's CPU, memory, network or battery (`metric`), read through
    /// host APIs every `every` seconds (default 1).
    case system
    /// Sound, from the microphone or a file (`file`): the audio contract's
    /// signals under the feed's name as prefix (docs/audio.md).
    case audio
    /// A JSON-lines file (`file`) another program appends to, tailed every
    /// `every` seconds (default 0.5) and read by its `format`: `agents`,
    /// the lines hosts/agents/hook.zsh writes from Claude Code's hooks,
    /// as signals and events under the feed's name as prefix.
    case file
}

/// How a `file` feed reads its lines.
public enum FileFormat: String, Decodable {
    /// Claude Code agents starting and finishing (hosts/agents/hook.zsh).
    case agents
}

public struct FeedConfig: Decodable, Equatable {
    public var feed: FeedKind
    public var command: String?
    public var url: String?
    /// A key path into the JSON: `a.b.0.c` (a number indexes an array).
    public var path: String?
    /// Seconds between polls.
    public var every: Double
    /// Seconds a poll may take before it is abandoned (and a command killed).
    public var timeout: Double
    /// The working directory for a command.
    public var cwd: String?
    /// Text to number, for output that is not a number (signals are numbers).
    public var map: [String: Double]
    /// The value for text the map does not name; without it, such text is an error.
    public var otherwise: Double?
    /// The value before the first poll answers.
    public var initial: Double?
    /// A `system` feed: what it reads.
    public var metric: SystemMetric?
    /// A `system` feed of `net_in` or `net_out`: one interface (`en0`); all
    /// but loopback and the virtual ones (`countedByDefault`) without it.
    public var interface: String?
    /// Keep each reading with its time (the movie's `signalago`,
    /// `signalseries` and `signalbetween` read the past), instead of
    /// holding the latest. Default: true for a `system` feed, else false.
    public var record: Bool
    /// An `audio` feed: a sound file to play and analyze instead of the
    /// microphone (relative to the config file's directory).
    public var file: String?
    /// An `audio` feed: what it hears when there is no `file` (default
    /// `input`, the microphone; `output`, what the Mac plays, #199).
    public var source: AudioSource
    /// An `audio` feed: how many bands (default 16, at most 64).
    public var bands: Int
    /// An `audio` feed from a file: play it aloud (default true).
    public var play: Bool
    /// An `audio` feed from a file: start again at its end (default true).
    public var loop: Bool
    /// A `file` feed: how its lines are read (default `agents`).
    public var format: FileFormat
    /// A `file` feed: the seconds the `started` and `finished` counts span (default 10).
    public var window: Double
    /// A `file` feed: how many agents are drawn at once (default 8, 1 to 32).
    public var slots: Int
    /// A `file` feed: play the file from its first line at the widget's
    /// start, at the pace it was written, instead of following its end.
    public var replay: Bool
    /// A `file` feed: seconds after which an agent still running is
    /// forgotten (its session died without saying so; default 7200).
    public var stale: Double
    /// A `file` feed: seconds a SubagentStop is held before its agent
    /// counts as finished, in case another stop follows (default 5; 0:
    /// the first stop finishes it).
    public var settle: Double

    enum CodingKeys: String, CodingKey {
        case feed, command, url, path, every, timeout, cwd, map, initial, metric, interface, record
        case file, bands, play, loop, source
        case format, window, slots, replay, stale, settle
        case otherwise = "default"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        feed = try c.decode(FeedKind.self, forKey: .feed)
        command = try c.decodeIfPresent(String.self, forKey: .command)
        url = try c.decodeIfPresent(String.self, forKey: .url)
        path = try c.decodeIfPresent(String.self, forKey: .path)
        every = try c.decodeIfPresent(Double.self, forKey: .every) ?? (feed == .system ? 1 : feed == .file ? 0.5 : 60)
        timeout = try c.decodeIfPresent(Double.self, forKey: .timeout) ?? min(30, max(1, every))
        cwd = try c.decodeIfPresent(String.self, forKey: .cwd)
        map = try c.decodeIfPresent([String: Double].self, forKey: .map) ?? [:]
        otherwise = try c.decodeIfPresent(Double.self, forKey: .otherwise)
        initial = try c.decodeIfPresent(Double.self, forKey: .initial)
        metric = try c.decodeIfPresent(SystemMetric.self, forKey: .metric)
        interface = try c.decodeIfPresent(String.self, forKey: .interface)
        record = try c.decodeIfPresent(Bool.self, forKey: .record) ?? (feed == .system || feed == .audio)
        file = try c.decodeIfPresent(String.self, forKey: .file)
        source = try c.decodeIfPresent(AudioSource.self, forKey: .source) ?? .input
        bands = try c.decodeIfPresent(Int.self, forKey: .bands) ?? AudioContract.defaultBands
        play = try c.decodeIfPresent(Bool.self, forKey: .play) ?? true
        loop = try c.decodeIfPresent(Bool.self, forKey: .loop) ?? true
        format = try c.decodeIfPresent(FileFormat.self, forKey: .format) ?? .agents
        window = try c.decodeIfPresent(Double.self, forKey: .window) ?? 10
        slots = try c.decodeIfPresent(Int.self, forKey: .slots) ?? 8
        replay = try c.decodeIfPresent(Bool.self, forKey: .replay) ?? false
        stale = try c.decodeIfPresent(Double.self, forKey: .stale) ?? 7200
        settle = try c.decodeIfPresent(Double.self, forKey: .settle) ?? 5
        switch feed {
        case .command where command == nil:
            throw DecodingError.dataCorruptedError(forKey: .command, in: c, debugDescription: "a command feed needs `command`")
        case .http where url == nil:
            throw DecodingError.dataCorruptedError(forKey: .url, in: c, debugDescription: "an http feed needs `url`")
        case .file where file?.isEmpty != false:
            throw DecodingError.dataCorruptedError(forKey: .file, in: c, debugDescription: "a file feed needs `file`, a path")
        case .system where metric == nil:
            throw DecodingError.dataCorruptedError(
                forKey: .metric, in: c,
                debugDescription: "a system feed needs `metric`: \(SystemMetric.allCases.map(\.rawValue).joined(separator: ", "))")
        default: break
        }
        if metric != nil && feed != .system {
            throw DecodingError.dataCorruptedError(forKey: .metric, in: c, debugDescription: "`metric` is for a system feed")
        }
        if interface != nil && !(metric == .netIn || metric == .netOut) {
            throw DecodingError.dataCorruptedError(forKey: .interface, in: c, debugDescription: "`interface` is for net_in and net_out")
        }
        if feed == .audio {
            if !record {
                throw DecodingError.dataCorruptedError(
                    forKey: .record, in: c, debugDescription: "an audio feed is always recorded (live producers record their readings)")
            }
            if !(1...AudioContract.maxBands).contains(bands) {
                throw DecodingError.dataCorruptedError(
                    forKey: .bands, in: c, debugDescription: "`bands` is 1 to \(AudioContract.maxBands)")
            }
            if initial != nil {
                throw DecodingError.dataCorruptedError(forKey: .initial, in: c, debugDescription: "an audio feed has no `initial`: before sound comes, `hassignal` is false")
            }
            if file?.isEmpty == true {
                throw DecodingError.dataCorruptedError(forKey: .file, in: c, debugDescription: "`file` is a path")
            }
            if file != nil && c.contains(.source) {
                throw DecodingError.dataCorruptedError(
                    forKey: .source, in: c, debugDescription: "give `file` or `source`, not both: a file is its own source")
            }
        } else {
            let given = [CodingKeys.bands, .play, .loop, .source].filter { c.contains($0) } + (feed == .file || !c.contains(.file) ? [] : [.file])
            if let k = given.first {
                throw DecodingError.dataCorruptedError(
                    forKey: k, in: c, debugDescription: "`\(k.stringValue)` is for an audio feed\(k == .file ? " or a file feed" : "")")
            }
        }
        if feed == .file {
            if record {
                throw DecodingError.dataCorruptedError(
                    forKey: .record, in: c, debugDescription: "a file feed sets its signals; it does not record them")
            }
            if initial != nil {
                throw DecodingError.dataCorruptedError(forKey: .initial, in: c, debugDescription: "a file feed has no `initial`")
            }
            if !(window > 0 && window <= 3600) {
                throw DecodingError.dataCorruptedError(forKey: .window, in: c, debugDescription: "`window` is above 0 and at most 3600 seconds")
            }
            if !(1...32).contains(slots) {
                throw DecodingError.dataCorruptedError(forKey: .slots, in: c, debugDescription: "`slots` is 1 to 32")
            }
            if !(stale > 0) {
                throw DecodingError.dataCorruptedError(forKey: .stale, in: c, debugDescription: "`stale` is above 0 seconds")
            }
            if !(settle >= 0 && settle <= 60) {
                throw DecodingError.dataCorruptedError(forKey: .settle, in: c, debugDescription: "`settle` is 0 to 60 seconds")
            }
        } else {
            let given = [CodingKeys.format, .window, .slots, .replay, .stale, .settle].filter { c.contains($0) }
            if let k = given.first {
                throw DecodingError.dataCorruptedError(
                    forKey: k, in: c, debugDescription: "`\(k.stringValue)` is for a file feed")
            }
        }
        if record && feed == .clock {
            throw DecodingError.dataCorruptedError(forKey: .record, in: c, debugDescription: "a clock feed is not recorded")
        }
        // A system reading is cheap, so it may be taken more often than a command.
        let least = feed == .system ? 0.25 : feed == .file ? 0.1 : 1
        if !(every >= least && every <= 86400) {
            throw DecodingError.dataCorruptedError(
                forKey: .every, in: c, debugDescription: "`every` is \(formatNumber(least)) to 86400 seconds")
        }
        if !(timeout > 0 && timeout <= 600) {
            throw DecodingError.dataCorruptedError(forKey: .timeout, in: c, debugDescription: "`timeout` is above 0 and at most 600 seconds")
        }
        if feed == .http, let u = url.flatMap(URL.init(string:)), !["http", "https"].contains(u.scheme?.lowercased() ?? "") {
            throw DecodingError.dataCorruptedError(forKey: .url, in: c, debugDescription: "an http feed's `url` is http or https")
        }
    }
}

public struct WidgetConfig: Decodable, Equatable {
    public var name: String
    /// A catalog entry (`clock-digital`), or
    public var entry: String?
    /// a program file, relative to the config file's directory.
    public var source: String?
    public var params: [String: ParamValue]
    public var time: TimeMode?
    /// The most frames a second to draw (at most the movie's /FPS).
    public var fps: Double?
    /// The wall-clock budget for a load and each frame, in milliseconds.
    public var timeoutMs: Double
    public var menubar: SurfaceConfig
    public var panel: SurfaceConfig
    public var signals: [String: FeedConfig]
    /// Where the widget is shown: the menu bar (default), the desktop, or
    /// floating above other windows; the menu bar and one of the others.
    public var place: [Place]
    /// The desktop or floating window.
    public var desktop: DesktopConfig
    /// For `--render-once` only: this widget is meant to fail (a test fixture).
    public var expectError: Bool
    /// The movie's sounds (#476): off unless `"sound": { "on": true }`.
    public var sound: SoundConfig

    enum CodingKeys: String, CodingKey {
        case name, entry, source, params, time, fps, menubar, panel, signals, place, desktop, sound
        case timeoutMs = "timeout_ms"
        case expectError = "expect_error"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        entry = try c.decodeIfPresent(String.self, forKey: .entry)
        source = try c.decodeIfPresent(String.self, forKey: .source)
        params = try c.decodeIfPresent([String: ParamValue].self, forKey: .params) ?? [:]
        time = try c.decodeIfPresent(TimeMode.self, forKey: .time)
        fps = try c.decodeIfPresent(Double.self, forKey: .fps)
        timeoutMs = try c.decodeIfPresent(Double.self, forKey: .timeoutMs) ?? 1000
        menubar = try c.decodeIfPresent(SurfaceConfig.self, forKey: .menubar) ?? SurfaceConfig()
        panel = try c.decodeIfPresent(SurfaceConfig.self, forKey: .panel) ?? SurfaceConfig()
        signals = try c.decodeIfPresent([String: FeedConfig].self, forKey: .signals) ?? [:]
        expectError = try c.decodeIfPresent(Bool.self, forKey: .expectError) ?? false
        place = try c.decodeIfPresent(PlaceList.self, forKey: .place)?.places ?? [.menubar]
        desktop = try c.decodeIfPresent(DesktopConfig.self, forKey: .desktop) ?? DesktopConfig()
        sound = try c.decodeIfPresent(SoundConfig.self, forKey: .sound) ?? SoundConfig()
        if place.isEmpty || Set(place).count != place.count {
            throw DecodingError.dataCorruptedError(
                forKey: .place, in: c, debugDescription: "widget \(name): `place` names each place once, and at least one")
        }
        if desktop.clickThrough && windowPlace != nil && !place.contains(.menubar) {
            throw DecodingError.dataCorruptedError(
                forKey: .desktop, in: c,
                debugDescription: "widget \(name): `click_through` ignores the mouse, so without a menu-bar item nothing could move it, open its menu or quit: add \"menubar\" to `place`")
        }
        if place.contains(.desktop) && place.contains(.floating) {
            throw DecodingError.dataCorruptedError(
                forKey: .place, in: c, debugDescription: "widget \(name): `place` is desktop or floating, not both")
        }
        if (entry == nil) == (source == nil) {
            throw DecodingError.dataCorruptedError(
                forKey: .entry, in: c, debugDescription: "widget \(name): give exactly one of `entry` and `source`")
        }
        if signals.values.filter({ $0.feed == .audio }).count > 1 {
            throw DecodingError.dataCorruptedError(
                forKey: .signals, in: c, debugDescription: "widget \(name): one audio feed a widget")
        }
        if timeoutMs <= 0 {
            throw DecodingError.dataCorruptedError(forKey: .timeoutMs, in: c, debugDescription: "`timeout_ms` is above 0")
        }
        // A file feed's events are stamped with the widget's clock, which
        // only `run` keeps in step, as a recorded signal's readings are.
        let forced = timeMode(asked: time, recorded: signals.values.contains { $0.record || $0.feed == .file }, widget: name)
        time = forced.mode
        if let note = forced.note { FileHandle.standardError.write(Data((note + "\n").utf8)) }
    }

    /// The desktop or floating place, if the widget has one.
    public var windowPlace: Place? { place.first { $0 != .menubar } }

    /// The desktop window's parameters: the widget's, the panel's, then the
    /// desktop block's (the desktop view starts as the panel's view).
    public var desktopParams: [String: String] {
        var out = params(for: panel)
        for (k, v) in desktop.params { out[k] = v.text }
        return out
    }

    /// The desktop window's first box in points: `size`, else `height` (or
    /// the panel's) by the movie's shape, once known.
    public func desktopBox(aspect: Double?) -> CGSize {
        if let s = desktop.size { return s }
        let h = desktop.height ?? panel.height ?? 120
        return CGSize(width: h * (aspect ?? 1), height: h)
    }

    /// The parameters for one surface: the widget's, then the surface's over them.
    public func params(for surface: SurfaceConfig) -> [String: String] {
        var out: [String: String] = [:]
        for (k, v) in params { out[k] = v.text }
        for (k, v) in surface.params { out[k] = v.text }
        return out
    }
}

public struct HostConfig: Decodable, Equatable {
    public var widgets: [WidgetConfig]
    /// The directory `source` paths are read from (the config file's).
    public var baseDirectory: URL = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)

    enum CodingKeys: String, CodingKey { case widgets }

    public init(widgets: [WidgetConfig], baseDirectory: URL) {
        self.widgets = widgets
        self.baseDirectory = baseDirectory
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        widgets = try c.decode([WidgetConfig].self, forKey: .widgets)
        var seen = Set<String>()
        for w in widgets where !seen.insert(w.name).inserted {
            throw DecodingError.dataCorruptedError(forKey: .widgets, in: c, debugDescription: "two widgets are named \(w.name)")
        }
    }

    public static func parse(_ data: Data, baseDirectory: URL) throws -> HostConfig {
        var config = try JSONDecoder().decode(HostConfig.self, from: data)
        config.baseDirectory = baseDirectory
        return config
    }

    public static func load(_ url: URL) throws -> HostConfig {
        try parse(Data(contentsOf: url), baseDirectory: url.deletingLastPathComponent())
    }

    /// ~/.config/psanim/widgets.json
    public static var defaultPath: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/psanim/widgets.json")
    }

    /// What runs when there is no config file: the clock alone.
    public static let fallbackJSON = """
        {"widgets": [{"name": "clock", "entry": "clock-digital", "time": "run", "fps": 2,
          "params": {"Signal": "clock", "Seconds": 0},
          "menubar": {"template": true, "params": {"Panel": 0, "Slant": 0}},
          "panel": {"height": 80}}]}
        """

    /// The widget's audio feed, if it has one: its name (the prefix) and config.
    public func audioFeed(_ widget: WidgetConfig) -> (name: String, feed: FeedConfig)? {
        widget.signals.first { $0.value.feed == .audio }.map { ($0.key, $0.value) }
    }

    /// An audio or file feed's file, resolved against the config's directory.
    public func feedFileURL(_ feed: FeedConfig) -> URL? {
        guard let s = feed.file else { return nil }
        let expanded = (s as NSString).expandingTildeInPath
        if expanded.hasPrefix("/") { return URL(fileURLWithPath: expanded) }
        return baseDirectory.appendingPathComponent(expanded).standardizedFileURL
    }

    /// A widget's sound files (`"sound": {"sounds": ...}`) by sound name,
    /// resolved against the config's directory.
    public func soundFileURLs(_ widget: WidgetConfig) -> [String: URL] {
        widget.sound.sounds.mapValues { s in
            let expanded = (s.file as NSString).expandingTildeInPath
            if expanded.hasPrefix("/") { return URL(fileURLWithPath: expanded) }
            return baseDirectory.appendingPathComponent(expanded).standardizedFileURL
        }
    }

    /// Whether any widget plays sounds (the system output's tap then
    /// leaves this process out, so a widget does not hear its own).
    public var anySound: Bool { widgets.contains { $0.sound.on } }

    /// A widget's program file, resolved against the config's directory.
    public func sourceURL(_ widget: WidgetConfig) -> URL? {
        guard let s = widget.source else { return nil }
        let expanded = (s as NSString).expandingTildeInPath
        if expanded.hasPrefix("/") { return URL(fileURLWithPath: expanded) }
        return baseDirectory.appendingPathComponent(expanded).standardizedFileURL
    }
}

/// A number as short text: 2 not 2.0.
public func formatNumber(_ d: Double) -> String {
    if d.rounded() == d, abs(d) < 1e15 { return String(Int64(d)) }
    return String(d)
}
