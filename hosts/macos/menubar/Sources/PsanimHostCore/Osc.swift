// OSC out (#478): every sound a widget plays is also sent, when its config
// says where (`"sound": {"osc": "127.0.0.1:57120"}`), as one OSC message in
// a bundle timetagged with the time it is scheduled for, over UDP, so
// SuperCollider, Pure Data, Max or a DAW can voice it their own way.
// docs/audio.md, "OSC out", is the message's layout; hosts/macos/README.md,
// "Sound out", what the host does.
//
// The encoding (OSC 1.0: big-endian, every part padded to 4 bytes) is
// written here, not taken from a library: a message of a string and
// floats in a bundle is all it needs.
import Foundation
import Network

// MARK: where to send

/// A UDP destination, `host:port` (`[v6]:port` for an IPv6 address).
public struct OscEndpoint: Equatable, Sendable, CustomStringConvertible {
    public var host: String
    public var port: UInt16

    public init(host: String, port: UInt16) {
        self.host = host
        self.port = port
    }

    /// Nil unless `host:port` with a host and a port from 1 to 65535.
    public init?(_ s: String) {
        guard let colon = s.lastIndex(of: ":") else { return nil }
        var host = String(s[..<colon])
        if host.hasPrefix("["), host.hasSuffix("]") { host = String(host.dropFirst().dropLast()) }
        guard !host.isEmpty, !host.contains(where: { $0.isWhitespace || $0 == "[" || $0 == "]" }),
              let port = UInt16(s[s.index(after: colon)...]), port > 0
        else { return nil }
        self.host = host
        self.port = port
    }

    public var description: String { host.contains(":") ? "[\(host)]:\(port)" : "\(host):\(port)" }
}

// MARK: the encoding

/// OSC 1.0 packets, and the sound's message (docs/audio.md, "OSC out").
public enum OSC {
    /// The address every sound is sent to.
    public static let soundAddress = "/psanim/sound"

    /// One argument of a message.
    public enum Argument: Equatable, Sendable {
        case string(String)
        case float(Float)
        case int(Int32)
    }

    /// Seconds from 1900 (NTP's era 0) to 1970 (Unix time).
    public static let secondsFrom1900To1970: Double = 2_208_988_800

    /// A string, NUL-terminated and padded with NULs to a multiple of 4.
    static func appendString(_ s: String, to d: inout Data) {
        d.append(contentsOf: Array(s.utf8))
        let pad = 4 - (s.utf8.count % 4)
        d.append(contentsOf: [UInt8](repeating: 0, count: pad))
    }

    static func appendUInt32(_ v: UInt32, to d: inout Data) {
        withUnsafeBytes(of: v.bigEndian) { d.append(contentsOf: $0) }
    }

    /// A message: its address, the type tags, the arguments. Nil when a
    /// string holds a NUL (it would end the string early).
    public static func message(_ address: String, _ args: [Argument]) -> Data? {
        var d = Data()
        var tags = ","
        for a in args {
            switch a {
            case .string(let s):
                if s.utf8.contains(0) { return nil }
                tags += "s"
            case .float: tags += "f"
            case .int: tags += "i"
            }
        }
        if address.utf8.contains(0) { return nil }
        appendString(address, to: &d)
        appendString(tags, to: &d)
        for a in args {
            switch a {
            case .string(let s): appendString(s, to: &d)
            case .float(let f): appendUInt32(f.bitPattern, to: &d)
            case .int(let i): appendUInt32(UInt32(bitPattern: i), to: &d)
            }
        }
        return d
    }

    /// A bundle of `elements` (each a message or a bundle) at `timetag`.
    public static func bundle(timetag: UInt64, _ elements: [Data]) -> Data {
        var d = Data()
        appendString("#bundle", to: &d)
        appendUInt32(UInt32(timetag >> 32), to: &d)
        appendUInt32(UInt32(timetag & 0xFFFF_FFFF), to: &d)
        for e in elements {
            appendUInt32(UInt32(e.count), to: &d)
            d.append(e)
        }
        return d
    }

    /// The NTP timetag (seconds from 1900 in the high 32 bits, the
    /// fraction in the low) of host time `at` (seconds on
    /// CACurrentMediaTime's clock), given that clock's `hostNow` and the
    /// wall clock's `unixNow` read at the same moment. Never 1, which
    /// OSC keeps for "at once".
    public static func timetag(at: Double, hostNow: Double, unixNow: Double) -> UInt64 {
        let ntp = unixNow + secondsFrom1900To1970 + (at - hostNow)
        guard ntp.isFinite, ntp > 0, ntp < 1e15 else { return 2 }
        var secs = ntp.rounded(.down)
        var frac = ((ntp - secs) * 4_294_967_296).rounded()
        if frac >= 4_294_967_296 { secs += 1; frac = 0 }
        // NTP's seconds wrap in 2036 (era 1): keep the low 32 bits, as it does.
        let s = UInt64(UInt32(truncatingIfNeeded: UInt64(secs)))
        let tag = s << 32 | UInt64(frac)
        return tag <= 1 ? 2 : tag
    }

    /// The sound's message: `/psanim/sound`, then `name t gain pitch length
    /// pan from hold seed`, a string, seven floats and an int32. An option
    /// not given is its default: `/Gain` 1, `/Pan` 0, and 0 for `/Pitch`,
    /// `/Length`, `/From` and `/Hold`, meaning the voice's own (none of
    /// them can be 0 when given, except `/Hold`, whose default is 0), and
    /// `/Seed` 0, the voice's own noise (#625). The seed is an int32, not
    /// a float: it runs to 2147483647, and a float32 rounds whole numbers
    /// past 2^24. Nil for a name with a NUL.
    public static func soundMessage(_ s: SoundEvent) -> Data? {
        func f(_ key: String, _ otherwise: Double) -> Argument {
            let v = s.opts[key] ?? otherwise
            return .float(v.isFinite ? Float(v) : Float(otherwise))
        }
        return message(soundAddress, [
            .string(s.name), .float(s.t.isFinite ? Float(s.t) : 0),
            f("Gain", 1), f("Pitch", 0), f("Length", 0), f("Pan", 0), f("From", 0), f("Hold", 0),
            .int(seed(s.opts["Seed"])),
        ])
    }

    /// `/Seed` as the message's int32: a whole number from 0 to
    /// 2147483647 as given, 0 for none or anything else (the movie
    /// refuses any other seed, so this is only a guard: `Int32(_:)` would
    /// trap on NaN or a value out of range).
    static func seed(_ v: Double?) -> Int32 {
        guard let v, v >= 0, let i = Int32(exactly: v) else { return 0 }
        return i
    }

    /// The packets for one frame's sounds to play (`SoundTiming.schedule`'s
    /// list, so no catch-up or stale sound): one bundle a sound, at its
    /// time. `hostNow` and `unixNow` are read once for the frame, so the
    /// sounds of one frame keep their spacing exactly.
    public static func soundPackets(_ play: [(SoundEvent, Double)], hostNow: Double, unixNow: Double) -> [Data] {
        play.compactMap { s, at in
            soundMessage(s).map { bundle(timetag: timetag(at: at, hostNow: hostNow, unixNow: unixNow), [$0]) }
        }
    }
}

// MARK: the sender

/// One widget's OSC out: a UDP connection (Network.framework) to its
/// endpoint, on a serial queue of its own. `start`, `stop` and `send` are
/// called on the main thread. Until the connection is ready (and while it
/// waits for a network) a sound is dropped, never queued. A send refused (no one listens on a local
/// port) is counted as failed and the connection made afresh, so nothing
/// it held is sent late; a connection that fails (a host that does not
/// resolve) is made again a second later, for as long as it is wanted.
public final class OscOut: @unchecked Sendable {
    public let endpoint: OscEndpoint
    /// Said once each on stderr.
    public var warn: @Sendable (String) -> Void = { _ in }
    /// Seconds before a failed connection is made again.
    public var retryAfter = 1.0

    private let queue: DispatchQueue
    // The main thread's.
    public private(set) var running = false
    // The queue's.
    private var wanted = false
    private var connection: NWConnection?
    /// The connection is ready: until it is (and while it waits for a
    /// network), packets are dropped, never queued to go out late.
    private var ready = false
    private var generation = 0
    private var sent = 0
    private var failed = 0
    private var warned = Set<String>()

    public init(endpoint: OscEndpoint, label: String) {
        self.endpoint = endpoint
        queue = DispatchQueue(label: "psanim.osc.\(label)", qos: .userInteractive)
    }

    public func start() {
        guard !running else { return }
        running = true
        queue.async { [self] in
            wanted = true
            if connection == nil { open() }
        }
    }

    public func stop() {
        guard running else { return }
        running = false
        queue.async { [self] in
            wanted = false
            close()
        }
    }

    /// Send each packet as one datagram.
    public func send(_ packets: [Data]) {
        guard running, !packets.isEmpty else { return }
        queue.async { [self] in
            guard let c = connection, ready else {
                failed += packets.count
                return
            }
            let g = generation
            for p in packets {
                c.send(content: p, completion: .contentProcessed { [weak self] error in
                    guard let self else { return }
                    if let error {
                        self.failed += 1
                        self.once("osc \(self.endpoint): not sent: \(error.localizedDescription)")
                        // A refusal (no one listening on localhost) leaves the
                        // packet with the connection, which sends it with the
                        // next one, late: start afresh, without it.
                        if g == self.generation, self.wanted {
                            self.close()
                            self.open()
                        }
                    } else {
                        self.sent += 1
                    }
                })
            }
        }
    }

    /// Packets sent and not sent since the last call (`--stats`).
    public func takeCounts() -> (sent: Int, failed: Int) {
        queue.sync {
            defer { sent = 0; failed = 0 }
            return (sent, failed)
        }
    }

    /// Wait for the queue (tests).
    public func flush() { queue.sync {} }

    /// Whether the connection is ready to send (tests).
    public var isReady: Bool { queue.sync { ready } }

    // On the queue.
    private func open() {
        guard let port = NWEndpoint.Port(rawValue: endpoint.port) else { return }
        let c = NWConnection(host: NWEndpoint.Host(endpoint.host), port: port, using: .udp)
        generation += 1
        let g = generation
        c.stateUpdateHandler = { [weak self] state in
            guard let self, g == self.generation else { return }
            self.ready = state == .ready
            if case .waiting(let error) = state {
                self.once("osc \(self.endpoint): waiting: \(error.localizedDescription); sounds dropped meanwhile")
            }
            if case .failed(let error) = state {
                self.once("osc \(self.endpoint): \(error.localizedDescription); trying again")
                self.close()
                self.queue.asyncAfter(deadline: .now() + self.retryAfter) { [weak self] in
                    guard let self, self.wanted, self.connection == nil else { return }
                    self.open()
                }
            }
        }
        connection = c
        c.start(queue: queue)
    }

    private func close() {
        generation += 1
        ready = false
        connection?.cancel()
        connection = nil
    }

    private func once(_ message: String) {
        if warned.insert(message).inserted { warn(message) }
    }
}
