// OSC out (#478): the config key, the encoding to the byte, the timetag,
// and real packets over UDP on localhost, received by a plain socket and
// decoded here. Nothing here makes a sound.
import Darwin
import Foundation
import Testing
@testable import PsanimHostCore

// MARK: a decoder and a listener, for the tests

/// A decoded message: its address and arguments (strings, floats, ints).
private struct Message: Equatable {
    var address: String
    var tags: String
    var args: [OSC.Argument]
}

private struct Reader {
    let d: [UInt8]
    var i = 0
    init(_ data: Data) { d = [UInt8](data) }

    mutating func string() -> String? {
        guard let end = d[i...].firstIndex(of: 0) else { return nil }
        let s = String(decoding: d[i..<end], as: UTF8.self)
        let padded = (end - i) / 4 * 4 + 4
        guard i + padded <= d.count, d[end..<(i + padded)].allSatisfy({ $0 == 0 }) else { return nil }
        i += padded
        return s
    }

    mutating func u32() -> UInt32? {
        guard i + 4 <= d.count else { return nil }
        defer { i += 4 }
        return d[i..<(i + 4)].reduce(0) { $0 << 8 | UInt32($1) }
    }

    var atEnd: Bool { i == d.count }
}

private func decodeMessage(_ data: Data) -> Message? {
    var r = Reader(data)
    guard let address = r.string(), let tags = r.string(), tags.hasPrefix(",") else { return nil }
    var args: [OSC.Argument] = []
    for t in tags.dropFirst() {
        switch t {
        case "s": guard let s = r.string() else { return nil }; args.append(.string(s))
        case "f": guard let u = r.u32() else { return nil }; args.append(.float(Float(bitPattern: u)))
        case "i": guard let u = r.u32() else { return nil }; args.append(.int(Int32(bitPattern: u)))
        default: return nil
        }
    }
    return r.atEnd ? Message(address: address, tags: tags, args: args) : nil
}

/// A bundle of messages: its timetag and its elements, decoded.
private func decodeBundle(_ data: Data) -> (timetag: UInt64, messages: [Message])? {
    var r = Reader(data)
    guard r.string() == "#bundle", let hi = r.u32(), let lo = r.u32() else { return nil }
    var messages: [Message] = []
    while !r.atEnd {
        guard let n = r.u32(), n % 4 == 0, r.i + Int(n) <= r.d.count,
              let m = decodeMessage(Data(r.d[r.i..<(r.i + Int(n))]))
        else { return nil }
        r.i += Int(n)
        messages.append(m)
    }
    return (UInt64(hi) << 32 | UInt64(lo), messages)
}

/// A UDP socket bound on 127.0.0.1 (`port` 0: any free one), each
/// `receive` waiting at most `timeout` seconds.
private final class Listener {
    let fd: Int32
    let port: UInt16

    init(port: UInt16 = 0, timeout: Double = 2) throws {
        let fd = socket(AF_INET, SOCK_DGRAM, 0)
        guard fd >= 0 else { throw POSIXError(.EIO) }
        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = port.bigEndian
        addr.sin_addr.s_addr = inet_addr("127.0.0.1")
        let bound = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) }
        }
        guard bound == 0 else { close(fd); throw POSIXError(.EADDRINUSE) }
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { getsockname(fd, $0, &len) }
        }
        var tv = timeval(tv_sec: Int(timeout), tv_usec: Int32((timeout - Double(Int(timeout))) * 1e6))
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        self.fd = fd
        self.port = UInt16(bigEndian: addr.sin_port)
    }

    /// The next datagram, or nil after the timeout.
    func receive() -> Data? {
        var buf = [UInt8](repeating: 0, count: 4096)
        let n = recv(fd, &buf, buf.count, 0)
        return n > 0 ? Data(buf[0..<n]) : nil
    }

    deinit { close(fd) }
}

private func widget(_ sound: String) throws -> WidgetConfig {
    let json = "{\"widgets\": [{\"name\": \"w\", \"entry\": \"clock-digital\"\(sound)}]}"
    return try HostConfig.parse(Data(json.utf8), baseDirectory: URL(fileURLWithPath: "/tmp/cfg")).widgets[0]
}

private func hex(_ d: Data) -> String { d.map { String(format: "%02x", $0) }.joined() }

// MARK: the config

@Test func oscIsOffByDefault() throws {
    #expect(try widget("").sound.osc == nil)
    #expect(try widget(", \"sound\": {\"on\": true}").sound.osc == nil)
}

@Test func oscConfigReadsAnEndpoint() throws {
    let w = try widget(", \"sound\": {\"osc\": \"127.0.0.1:57120\"}")
    #expect(w.sound.osc == OscEndpoint(host: "127.0.0.1", port: 57120))
    // OSC alone does not play the sounds here, nor leave this process out of the output tap.
    #expect(!w.sound.on)
    #expect(!HostConfig(widgets: [w], baseDirectory: URL(fileURLWithPath: "/")).anySound)
    #expect(OscEndpoint("localhost:9000") == OscEndpoint(host: "localhost", port: 9000))
    #expect(OscEndpoint("[::1]:57120") == OscEndpoint(host: "::1", port: 57120))
    #expect(OscEndpoint("[::1]:57120")?.description == "[::1]:57120")
    #expect(OscEndpoint("127.0.0.1:57120")?.description == "127.0.0.1:57120")
}

@Test func oscConfigRefusesBadEndpoints() {
    for bad in ["57120", "127.0.0.1", "127.0.0.1:", ":57120", "127.0.0.1:0", "127.0.0.1:65536", "127.0.0.1:x",
                "a host:1", "[]:1"]
    {
        #expect(OscEndpoint(bad) == nil, "\(bad)")
        #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"osc\": \"\(bad)\"}") }
    }
    #expect(throws: DecodingError.self) { try widget(", \"sound\": {\"osc\": 57120}") }
}

@Test func theOscExampleSendsWithoutPlaying() throws {
    let examples = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("examples")
    let c = try HostConfig.load(examples.appendingPathComponent("sound-osc.json"))
    #expect(c.widgets.map(\.name) == ["metronome"])
    #expect(c.widgets[0].sound == SoundConfig(on: false, osc: OscEndpoint(host: "127.0.0.1", port: 57120)))
    #expect(FileManager.default.fileExists(atPath: c.sourceURL(c.widgets[0])!.path))
}

// MARK: the encoding

@Test func oscStringsArePaddedToFourBytes() throws {
    // A string of a multiple of 4 bytes still takes a whole word of NULs.
    let m = try #require(OSC.message("/a", [.string("tick"), .string("abc"), .string("")]))
    #expect(hex(m) == "2f610000" + "2c737373" + "00000000" + "7469636b" + "00000000" + "61626300" + "00000000")
    #expect(m.count % 4 == 0)
    #expect(decodeMessage(m) == Message(address: "/a", tags: ",sss", args: [.string("tick"), .string("abc"), .string("")]))
}

@Test func oscNumbersAreBigEndian() throws {
    let m = try #require(OSC.message("/n", [.float(1), .float(-0.5), .int(-2)]))
    #expect(hex(m) == "2f6e0000" + "2c666669" + "00000000" + "3f800000" + "bf000000" + "fffffffe")
}

@Test func oscRefusesANul() {
    #expect(OSC.message("/a", [.string("ti\0ck")]) == nil)
    #expect(OSC.soundMessage(SoundEvent(t: 0, name: "a\0b")) == nil)
    #expect(OSC.soundPackets([(SoundEvent(t: 0, name: "a\0b"), 1), (SoundEvent(t: 0, name: "tick"), 1)],
                             hostNow: 0, unixNow: 1_700_000_000).count == 1)
}

@Test func oscBundleLayout() throws {
    let m = try #require(OSC.message("/x", []))
    let b = OSC.bundle(timetag: 0x0102_0304_0506_0708, [m])
    #expect(hex(b) == "2362756e646c6500" + "0102030405060708" + "00000008" + "2f780000" + "2c000000")
}

@Test func theSoundsMessage() throws {
    let s = SoundEvent(t: 1.5, name: "glide", opts: ["Gain": 0.5, "Pitch": 660, "Length": 0.9, "Pan": -0.25,
                                                      "From": 330, "Hold": 0.2, "Seed": 7])
    let data = try #require(OSC.soundMessage(s))
    let m = try #require(decodeMessage(data))
    #expect(m.address == "/psanim/sound")
    #expect(m.tags == ",sfffffffi")
    #expect(m.args == [.string("glide"), .float(1.5), .float(0.5), .float(660), .float(0.9), .float(-0.25),
                       .float(330), .float(0.2), .int(7)])
    // Options not given: gain 1, pan 0, and 0 (the voice's own) for the rest.
    let bareData = try #require(OSC.soundMessage(SoundEvent(t: 2, name: "tick")))
    let bare = try #require(decodeMessage(bareData))
    #expect(bare.args == [.string("tick"), .float(2), .float(1), .float(0), .float(0), .float(0), .float(0), .float(0),
                          .int(0)])
}

@Test func theSoundsMessageToTheByte() throws {
    // `click` at t 0.5 with /Seed 2147483647, the largest: the seed is the
    // last argument, an int32 (#625), exact where a float32 would round.
    let m = try #require(OSC.soundMessage(SoundEvent(t: 0.5, name: "click", opts: ["Seed": 2_147_483_647.0])))
    #expect(hex(m) == "2f7073616e696d2f736f756e64" + "000000" // "/psanim/sound", padded to 16
        + "2c736666666666666669" + "0000" // ",sfffffffi", padded to 12
        + "636c69636b000000" // "click", padded to 8
        + "3f000000" + "3f800000" + "00000000" + "00000000" + "00000000" + "00000000" + "00000000" // t gain ... hold
        + "7fffffff")
    // No seed: 0, the voice's own noise.
    let bare = try #require(OSC.soundMessage(SoundEvent(t: 0.5, name: "click")))
    #expect(hex(bare).hasSuffix("00000000" + "00000000"))
    #expect(hex(bare).dropLast(8) == hex(m).dropLast(8))
}

@Test func aSeedTheMovieWouldRefuseIsSentAs0() {
    let bad: [Double] = [-1, 0.5, 2_147_483_648, .nan, .infinity, -.infinity]
    for v in bad {
        #expect(OSC.seed(v) == 0, "\(v)")
    }
    #expect(OSC.seed(nil) == 0)
    #expect(OSC.seed(0) == 0)
    #expect(OSC.seed(16_777_217) == 16_777_217)   // past 2^24: a float32 would send 16777216
    #expect(OSC.seed(2_147_483_647) == Int32.max)
}

// MARK: the timetag

@Test func theTimetagIsTheScheduledTimeOnTheWallClock() {
    // Played 0.25 s after the host's now; the wall clock reads x.5 then.
    let tag = OSC.timetag(at: 100.25, hostNow: 100, unixNow: 1_700_000_000.5)
    #expect(tag >> 32 == 1_700_000_000 + 2_208_988_800)
    #expect(tag & 0xFFFF_FFFF == 0xC000_0000)
    // Two sounds of one frame keep their spacing to the timetag's grain.
    let a = OSC.timetag(at: 100.0 + 1.0 / 60, hostNow: 100, unixNow: 1_700_000_000.5)
    let b = OSC.timetag(at: 100.0 + 2.0 / 60, hostNow: 100, unixNow: 1_700_000_000.5)
    let gap = Double(b - a) / 4_294_967_296
    #expect(abs(gap - 1.0 / 60) < 1e-6)
}

@Test func theTimetagsFractionCarries() {
    // Just under 5 s after 1900: the fraction rounds up to a whole second.
    let tag = OSC.timetag(at: 0, hostNow: 0, unixNow: -OSC.secondsFrom1900To1970 + 5 - 1e-12)
    #expect(tag == 5 << 32)
}

@Test func theTimetagIsNeverAtOnce() {
    // 1 means "at once" in OSC; 0 and before are not a time.
    #expect(OSC.timetag(at: 0, hostNow: 0, unixNow: -OSC.secondsFrom1900To1970 + 1.0 / 4_294_967_296) == 2)
    #expect(OSC.timetag(at: 0, hostNow: 0, unixNow: -OSC.secondsFrom1900To1970 - 1) == 2)
    #expect(OSC.timetag(at: .nan, hostNow: 0, unixNow: 0) == 2)
}

// MARK: over UDP

/// Collect `n` datagrams (or fewer, at the timeout).
private func collect(_ l: Listener, _ n: Int) -> [Data] {
    var got: [Data] = []
    while got.count < n, let d = l.receive() { got.append(d) }
    return got
}

/// One at a time: one of them binds a port another freed.
@Suite(.serialized) struct OscOverUDP {
    @Test func soundsGoOutOverUDP() throws {
        let l = try Listener()
        let out = OscOut(endpoint: OscEndpoint(host: "127.0.0.1", port: l.port), label: "test")
        out.start()
        defer { out.stop() }
        // Sounds are dropped until the connection is ready.
        for _ in 0..<100 where !out.isReady { usleep(10_000) }
        #expect(out.isReady)
        // A frame at 2 s of movie time, 30 fps: a catch-up sound (never
        // sent), a stale one (dropped) and two to play.
        let sounds = [SoundEvent(t: 1.95, name: "knock", catchup: true),
                      SoundEvent(t: 1.0, name: "thud"),
                      SoundEvent(t: 2.0 - 1.0 / 30, name: "knock", opts: ["Pan": -1]),
                      SoundEvent(t: 2.0 - 1.0 / 60, name: "tick", opts: ["Pitch": 2700, "Gain": 0.4])]
        let shown = 500.0
        let (play, dropped) = SoundTiming.schedule(sounds, frameTime: 2, shown: shown, interval: 1.0 / 30)
        #expect(dropped == 1)
        let unixNow = 1_800_000_000.0
        out.send(OSC.soundPackets(play, hostNow: shown, unixNow: unixNow))
        let got = collect(l, 2)
        #expect(got.count == 2)
        let bundles = got.compactMap(decodeBundle)
        #expect(bundles.count == 2)
        #expect(bundles.map { $0.messages.count } == [1, 1])
        let byName = Dictionary(uniqueKeysWithValues: bundles.map { b -> (String, (UInt64, Message)) in
            guard case .string(let n) = b.messages[0].args[0] else { return ("", (0, b.messages[0])) }
            return (n, (b.timetag, b.messages[0]))
        })
        #expect(Set(byName.keys) == ["knock", "tick"])
        let ntp = { (at: Double) in (unixNow + OSC.secondsFrom1900To1970 + (at - shown)) }
        // The knock is a frame old: it plays as the picture goes up; the tick half a frame later.
        let knock = try #require(byName["knock"]), tick = try #require(byName["tick"])
        #expect(abs(Double(knock.0) / 4_294_967_296 - ntp(shown)) < 1e-6)
        #expect(abs(Double(tick.0) / 4_294_967_296 - ntp(shown + 1.0 / 60)) < 1e-6)
        #expect(knock.1.args == [.string("knock"), .float(Float(2.0 - 1.0 / 30)), .float(1), .float(0), .float(0), .float(-1),
                                 .float(0), .float(0), .int(0)])
        #expect(tick.1.args == [.string("tick"), .float(Float(2.0 - 1.0 / 60)), .float(0.4), .float(2700), .float(0), .float(0),
                                .float(0), .float(0), .int(0)])
        out.flush()
        // The counts settle when the network has taken the packets.
        var counts = (sent: 0, failed: 0)
        for _ in 0..<50 where counts.sent < 2 {
            let c = out.takeCounts()
            counts.sent += c.sent; counts.failed += c.failed
            if counts.sent < 2 { usleep(20_000) }
        }
        #expect(counts.sent == 2 && counts.failed == 0)
    }

    @Test func nothingIsSentWhileStopped() throws {
        let l = try Listener(timeout: 0.3)
        let out = OscOut(endpoint: OscEndpoint(host: "127.0.0.1", port: l.port), label: "test")
        let packets = OSC.soundPackets([(SoundEvent(t: 0, name: "tick"), 1)], hostNow: 0, unixNow: 1_800_000_000)
        out.send(packets)
        out.start()
        out.stop()
        out.send(packets)
        out.flush()
        #expect(l.receive() == nil)
    }

    @Test func aListenerThatComesLaterHearsTheRest() throws {
        // The host usually starts first and SuperCollider later (or again):
        // packets to a port no one listens on are lost, and later ones arrive.
        let port: UInt16
        do { port = try Listener().port }   // a free port, closed again
        let out = OscOut(endpoint: OscEndpoint(host: "127.0.0.1", port: port), label: "test")
        out.retryAfter = 0.1
        out.start()
        defer { out.stop() }
        let early = OSC.soundPackets([(SoundEvent(t: 0, name: "early"), 1)], hostNow: 0, unixNow: 1_800_000_000)
        // The first is refused (ICMP), the second fails on that refusal.
        for _ in 0..<2 {
            out.send(early)
            out.flush()
            usleep(300_000)
        }
        let l = try Listener(port: port, timeout: 0.2)
        let late = OSC.soundPackets([(SoundEvent(t: 0, name: "late"), 1)], hostNow: 0, unixNow: 1_800_000_000)
        var heard: [String] = []
        for _ in 0..<25 where heard.count < 3 {
            out.send(late)
            for d in collect(l, 1) {
                if let m = decodeBundle(d)?.messages.first, case .string(let n) = m.args.first { heard.append(n) }
            }
        }
        // A packet sent while no one listened is never sent late, with a later one.
        #expect(heard.count == 3)
        #expect(!heard.contains("early"))
    }
}
