// The `system` feed: CPU, memory, network and battery, read through the
// host's own APIs (Mach host statistics, sysctl, IOKit power sources),
// never a shelled-out command. Reading is split from arithmetic: `sample`
// takes the raw counters; the functions below turn two samples into
// values, and are what the tests check.
import Darwin
import Foundation
import IOKit.ps

/// What a `system` feed reads. hosts/macos/README.md documents each.
public enum SystemMetric: String, Decodable, CaseIterable, Sendable {
    /// Busy share of all cores, 0 to 100.
    case cpu
    /// Fans out: `name` is the number of cores, `name0` ... each core's busy share.
    case cores
    /// Memory used (app, wired and compressed, as Activity Monitor counts it), percent of RAM.
    case memory
    /// The same, in bytes.
    case memoryUsed = "memory_used"
    /// Physical memory, bytes.
    case memoryTotal = "memory_total"
    /// Memory pressure as Activity Monitor colours it: 0 normal, 1 warning, 2 critical.
    case pressure
    /// Bytes a second received, over the interfaces counted.
    case netIn = "net_in"
    /// Bytes a second sent.
    case netOut = "net_out"
    /// Battery charge, percent.
    case battery
    /// 1 while the battery charges, else 0.
    case charging

    /// The sources a metric needs read.
    var source: SystemSource {
        switch self {
        case .cpu, .cores: return .cpu
        case .memory, .memoryUsed, .memoryTotal: return .memory
        case .pressure: return .pressure
        case .netIn, .netOut: return .network
        case .battery, .charging: return .battery
        }
    }
}

enum SystemSource: Hashable, Sendable {
    case cpu, memory, pressure, network, battery
}

/// One core's tick counters since boot (they wrap at 2^32).
public struct CPUTicks: Equatable, Sendable {
    public var user: UInt32, system: UInt32, idle: UInt32, nice: UInt32
    public init(user: UInt32, system: UInt32, idle: UInt32, nice: UInt32) {
        self.user = user
        self.system = system
        self.idle = idle
        self.nice = nice
    }
}

/// Busy percent between two readings of one or more cores, summed;
/// nil when no tick passed (or the core lists differ).
public func cpuBusy(_ prev: [CPUTicks], _ cur: [CPUTicks]) -> Double? {
    guard prev.count == cur.count, !cur.isEmpty else { return nil }
    var busy: UInt64 = 0, total: UInt64 = 0
    for (a, b) in zip(prev, cur) {
        // Wrapping differences: a counter that passed 2^32 still gives the ticks between.
        let u = UInt64(b.user &- a.user), s = UInt64(b.system &- a.system)
        let n = UInt64(b.nice &- a.nice), i = UInt64(b.idle &- a.idle)
        busy += u + s + n
        total += u + s + n + i
    }
    return total == 0 ? nil : Double(busy) / Double(total) * 100
}

/// The memory counters, in pages, and the sizes that turn them into bytes.
public struct MemoryReading: Equatable, Sendable {
    public var pageSize: UInt64
    public var total: UInt64
    public var internalPages: UInt64
    public var purgeablePages: UInt64
    public var wiredPages: UInt64
    public var compressorPages: UInt64

    public init(pageSize: UInt64, total: UInt64, internalPages: UInt64, purgeablePages: UInt64,
                wiredPages: UInt64, compressorPages: UInt64) {
        self.pageSize = pageSize
        self.total = total
        self.internalPages = internalPages
        self.purgeablePages = purgeablePages
        self.wiredPages = wiredPages
        self.compressorPages = compressorPages
    }

    /// Activity Monitor's "Memory Used": app memory (anonymous pages not
    /// purgeable), wired, and what the compressor holds.
    public var usedBytes: UInt64 {
        let app = internalPages > purgeablePages ? internalPages - purgeablePages : 0
        return (app + wiredPages + compressorPages) * pageSize
    }

    public var usedPercent: Double? {
        total == 0 ? nil : min(100, Double(usedBytes) / Double(total) * 100)
    }
}

/// The kernel's pressure level (kern.memorystatus_vm_pressure_level: 1
/// normal, 2 warning, 4 critical) as 0, 1 or 2.
public func pressureLevel(_ raw: Int32) -> Double {
    raw >= 4 ? 2 : raw >= 2 ? 1 : 0
}

/// One interface's byte and packet counters.
public struct NetCounters: Equatable, Sendable {
    public var bytesIn: UInt64, bytesOut: UInt64
    /// The packets, which tell a reset (they go back too) from a byte
    /// counter's wrap (they go on).
    public var packetsIn: UInt64, packetsOut: UInt64
    public init(bytesIn: UInt64, bytesOut: UInt64, packetsIn: UInt64 = 0, packetsOut: UInt64 = 0) {
        self.bytesIn = bytesIn
        self.bytesOut = bytesOut
        self.packetsIn = packetsIn
        self.packetsOut = packetsOut
    }
}

/// The kinds of interface left out of the sum when no `interface` is
/// named: their traffic also crosses a physical interface, or is a local
/// link that is not the Mac's network traffic. A VPN tunnel (`utun`,
/// `ipsec`, `ppp`) carries what its Wi-Fi or Ethernet interface carries
/// again; a bridge (`bridge0`, the Thunderbolt bridge; `bridge100`, a
/// VM's) sums its member interfaces; `vmenet` is a VM's side of one;
/// `gif` and `stf` are IPv6 tunnels; `awdl` and `llw` are AirDrop's
/// peer-to-peer Wi-Fi.
public let virtualInterfacePrefixes = ["utun", "ipsec", "ppp", "gif", "stf", "bridge", "vmenet", "awdl", "llw"]

/// Whether interface `name` counts in the sum over all interfaces: not one
/// of `virtualInterfacePrefixes` followed by its unit number.
public func countedByDefault(_ name: String) -> Bool {
    !virtualInterfacePrefixes.contains { p in
        name.hasPrefix(p) && name.count > p.count && name.dropFirst(p.count).allSatisfy { $0.isASCII && $0.isNumber }
    }
}

/// The fastest a counted interface carries, bytes a second (10 Gbit/s
/// Ethernet; the Thunderbolt bridge is not counted by default).
public let fastestLink = 1.25e9

/// The bytes between two readings of one counter, `dt` seconds apart. The
/// counters are 64-bit, but this process is given only their low 32 bits
/// (macOS 27.2: `NET_RT_IFLIST2` gives `netstat`, a system binary, the
/// whole count), so a byte counter wraps every 4 GB. A step back between
/// two 32-bit values is a wrap when the interface's packet counter went
/// on (`packetsBack` false) and the bytes across it are no more than
/// `fastestLink` could carry in `dt`. Otherwise it is a reset (a new
/// interface of the same name starts its counters, packets too, at 0) and
/// counts nothing.
public func counterDelta(_ a: UInt64, _ b: UInt64, dt: Double, packetsBack: Bool) -> UInt64 {
    if b >= a { return b - a }
    let range: UInt64 = 1 << 32
    guard a < range, !packetsBack else { return 0 }
    let wrapped = range - a + b
    return Double(wrapped) <= fastestLink * dt ? wrapped : 0
}

/// Bytes a second in and out between two readings, over the interfaces
/// present in both: the one named, or every one `countedByDefault`. A
/// counter that wrapped counts what passed (`counterDelta`); one reset (a
/// new interface of the same name) adds nothing, nor does an interface
/// that came or went. nil when `dt` is not positive.
public func netRates(_ prev: [String: NetCounters], _ cur: [String: NetCounters], dt: Double,
                     interface: String? = nil) -> (bytesIn: Double, bytesOut: Double)? {
    guard dt > 0 else { return nil }
    var din: UInt64 = 0, dout: UInt64 = 0
    for (name, b) in cur where interface.map({ name == $0 }) ?? countedByDefault(name) {
        guard let a = prev[name] else { continue }
        din += counterDelta(a.bytesIn, b.bytesIn, dt: dt, packetsBack: b.packetsIn < a.packetsIn)
        dout += counterDelta(a.bytesOut, b.bytesOut, dt: dt, packetsBack: b.packetsOut < a.packetsOut)
    }
    return (Double(din) / dt, Double(dout) / dt)
}

/// The internal battery's charge and whether it is charging, from IOKit's
/// power source descriptions; nil when there is no internal battery.
public struct BatteryReading: Equatable, Sendable {
    public var percent: Double
    public var charging: Bool
    public init(percent: Double, charging: Bool) {
        self.percent = percent
        self.charging = charging
    }
}

public func batteryReading(_ descriptions: [[String: Any]]) -> BatteryReading? {
    for d in descriptions {
        // A UPS or a Bluetooth device's battery also appears; only the Mac's own counts.
        if let type = d[kIOPSTypeKey] as? String, type != kIOPSInternalBatteryType { continue }
        if let present = d[kIOPSIsPresentKey] as? Bool, !present { continue }
        guard let cur = (d[kIOPSCurrentCapacityKey] as? NSNumber)?.doubleValue else { continue }
        let max = (d[kIOPSMaxCapacityKey] as? NSNumber)?.doubleValue ?? 100
        let percent = max > 0 ? min(100, Swift.max(0, cur / max * 100)) : cur
        let charging = (d[kIOPSIsChargingKey] as? Bool) ?? false
        return BatteryReading(percent: percent, charging: charging)
    }
    return nil
}

/// One reading of the sources asked for, at `time` (monotonic seconds).
public struct SystemSample: Sendable {
    public var time: Double
    public var cpu: [CPUTicks]?
    public var memory: MemoryReading?
    public var pressure: Double?
    public var network: [String: NetCounters]?
    /// Read, and no battery found: `.some(nil)`.
    public var battery: BatteryReading??
    /// Why a source could not be read.
    public var errors: [String] = []

    public init(time: Double) { self.time = time }
}

/// What one `system` signal gives for a pair of samples.
public enum SystemValue: Equatable {
    /// Signal name and value pairs (one, or for `cores` the count and each core).
    case values([(String, Double)])
    /// A rate or a share needs a second sample: nothing yet.
    case pending
    /// Nothing to read here (no battery): the signal is left unset.
    case absent(String)
    case failure(FeedError)

    public static func == (a: SystemValue, b: SystemValue) -> Bool {
        switch (a, b) {
        case (.values(let x), .values(let y)):
            return x.count == y.count && zip(x, y).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 }
        case (.pending, .pending): return true
        case (.absent(let x), .absent(let y)): return x == y
        case (.failure(let x), .failure(let y)): return x == y
        default: return false
        }
    }
}

/// The value of signal `name`, a `metric` feed, from the previous sample
/// (nil at the first) and this one.
public func systemValue(_ name: String, metric: SystemMetric, interface: String?,
                        prev: SystemSample?, cur: SystemSample) -> SystemValue {
    func unread(_ what: String) -> SystemValue {
        .failure(FeedError("could not read \(what)\(cur.errors.isEmpty ? "" : ": " + cur.errors.joined(separator: "; "))"))
    }
    switch metric {
    case .cpu, .cores:
        guard let c = cur.cpu else { return unread("the CPU load") }
        guard let p = prev?.cpu else { return .pending }
        if metric == .cpu {
            guard let v = cpuBusy(p, c) else { return .pending }
            return .values([(name, v)])
        }
        guard p.count == c.count else { return .pending }
        var out: [(String, Double)] = [(name, Double(c.count))]
        for k in c.indices {
            guard let v = cpuBusy([p[k]], [c[k]]) else { return .pending }
            out.append(("\(name)\(k)", v))
        }
        return .values(out)
    case .memory, .memoryUsed, .memoryTotal:
        guard let m = cur.memory else { return unread("the memory statistics") }
        switch metric {
        case .memory:
            guard let v = m.usedPercent else { return unread("the memory size") }
            return .values([(name, v)])
        case .memoryUsed: return .values([(name, Double(m.usedBytes))])
        default: return .values([(name, Double(m.total))])
        }
    case .pressure:
        guard let v = cur.pressure else { return unread("the memory pressure") }
        return .values([(name, v)])
    case .netIn, .netOut:
        guard let c = cur.network else { return unread("the network counters") }
        if let i = interface, c[i] == nil { return .failure(FeedError("no network interface \(i)")) }
        guard let p = prev, let pn = p.network, let r = netRates(pn, c, dt: cur.time - p.time, interface: interface) else {
            return .pending
        }
        return .values([(name, metric == .netIn ? r.bytesIn : r.bytesOut)])
    case .battery, .charging:
        guard let b = cur.battery else { return unread("the power sources") }
        guard let b else { return .absent("this Mac has no battery") }
        return .values([(name, metric == .battery ? b.percent : (b.charging ? 1 : 0))])
    }
}

/// Reading the counters. Blocking only briefly; call it off the main thread.
public enum SystemReader {
    // Each is asked for once: every call adds a reference to the port.
    private static let host: mach_port_t = mach_host_self()
    // The task's own port, without the C global `mach_task_self_`, which
    // Swift 6's checker may refuse as shared mutable state.
    private static let task: mach_port_t = task_self_trap()

    static func sources(_ metrics: [SystemMetric]) -> Set<SystemSource> { Set(metrics.map(\.source)) }

    /// One sample of the sources the metrics need.
    public static func sample(_ metrics: [SystemMetric], now: Double = ProcessInfo.processInfo.systemUptime) -> SystemSample {
        var s = SystemSample(time: now)
        let need = sources(metrics)
        if need.contains(.cpu) {
            switch cpuTicks() {
            case .success(let t): s.cpu = t
            case .failure(let e): s.errors.append(e.message)
            }
        }
        if need.contains(.memory) {
            switch memory() {
            case .success(let m): s.memory = m
            case .failure(let e): s.errors.append(e.message)
            }
        }
        if need.contains(.pressure) {
            if let level: Int32 = sysctlValue("kern.memorystatus_vm_pressure_level") {
                s.pressure = pressureLevel(level)
            } else {
                s.errors.append("sysctl kern.memorystatus_vm_pressure_level failed")
            }
        }
        if need.contains(.network) {
            switch network() {
            case .success(let n): s.network = n
            case .failure(let e): s.errors.append(e.message)
            }
        }
        if need.contains(.battery) {
            s.battery = .some(battery())
        }
        return s
    }

    /// Per-core ticks from host_processor_info (PROCESSOR_CPU_LOAD_INFO).
    static func cpuTicks() -> Result<[CPUTicks], FeedError> {
        var count: natural_t = 0
        var info: processor_info_array_t?
        var infoCount: mach_msg_type_number_t = 0
        let kr = host_processor_info(host, PROCESSOR_CPU_LOAD_INFO, &count, &info, &infoCount)
        guard kr == KERN_SUCCESS, let info else {
            return .failure(FeedError("host_processor_info failed (\(kr))"))
        }
        // The array is the kernel's, mapped into this task: give it back every time.
        defer {
            let size = vm_size_t(infoCount) * vm_size_t(MemoryLayout<integer_t>.stride)
            vm_deallocate(task, vm_address_t(UInt(bitPattern: info)), size)
        }
        let per = Int(CPU_STATE_MAX)
        guard Int(infoCount) >= Int(count) * per else { return .failure(FeedError("host_processor_info: short answer")) }
        var out: [CPUTicks] = []
        out.reserveCapacity(Int(count))
        for k in 0..<Int(count) {
            let b = k * per
            func at(_ i: Int32) -> UInt32 { UInt32(bitPattern: info[b + Int(i)]) }
            out.append(CPUTicks(user: at(CPU_STATE_USER), system: at(CPU_STATE_SYSTEM),
                                idle: at(CPU_STATE_IDLE), nice: at(CPU_STATE_NICE)))
        }
        return .success(out)
    }

    /// host_statistics64 (HOST_VM_INFO64), the page size and hw.memsize.
    static func memory() -> Result<MemoryReading, FeedError> {
        var vm = vm_statistics64_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64_data_t>.stride / MemoryLayout<integer_t>.stride)
        let kr = withUnsafeMutablePointer(to: &vm) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(host, HOST_VM_INFO64, $0, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return .failure(FeedError("host_statistics64 failed (\(kr))")) }
        var page: vm_size_t = 0
        guard host_page_size(host, &page) == KERN_SUCCESS, page > 0 else {
            return .failure(FeedError("host_page_size failed"))
        }
        guard let total: UInt64 = sysctlValue("hw.memsize") else { return .failure(FeedError("sysctl hw.memsize failed")) }
        return .success(MemoryReading(
            pageSize: UInt64(page), total: total,
            internalPages: UInt64(vm.internal_page_count), purgeablePages: UInt64(vm.purgeable_count),
            wiredPages: UInt64(vm.wire_count), compressorPages: UInt64(vm.compressor_page_count)))
    }

    /// Each interface's 64-bit byte counters, from sysctl NET_RT_IFLIST2;
    /// loopback interfaces are left out.
    static func network() -> Result<[String: NetCounters], FeedError> {
        var mib: [Int32] = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0]
        var len = 0
        guard sysctl(&mib, 6, nil, &len, nil, 0) == 0 else { return .failure(FeedError("sysctl NET_RT_IFLIST2 failed")) }
        // Room for an interface that appears between the two calls.
        len += 4096
        var buf = [UInt8](repeating: 0, count: len)
        guard sysctl(&mib, 6, &buf, &len, nil, 0) == 0 else { return .failure(FeedError("sysctl NET_RT_IFLIST2 failed")) }
        var out: [String: NetCounters] = [:]
        var name = [CChar](repeating: 0, count: Int(IF_NAMESIZE) + 1)
        buf.withUnsafeBytes { raw in
            var off = 0
            let headerSize = MemoryLayout<if_msghdr>.size
            while off + headerSize <= len {
                let hdr = raw.loadUnaligned(fromByteOffset: off, as: if_msghdr.self)
                let msglen = Int(hdr.ifm_msglen)
                if msglen <= 0 || off + msglen > len { break }
                if Int32(hdr.ifm_type) == RTM_IFINFO2, msglen >= MemoryLayout<if_msghdr2>.size {
                    let h2 = raw.loadUnaligned(fromByteOffset: off, as: if_msghdr2.self)
                    if h2.ifm_flags & IFF_LOOPBACK == 0, if_indextoname(UInt32(h2.ifm_index), &name) != nil {
                        let n = String(decoding: name.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
                        let d = h2.ifm_data
                        out[n] = NetCounters(bytesIn: d.ifi_ibytes, bytesOut: d.ifi_obytes,
                                             packetsIn: d.ifi_ipackets, packetsOut: d.ifi_opackets)
                    }
                }
                off += msglen
            }
        }
        return .success(out)
    }

    /// The internal battery, or nil when the Mac has none.
    static func battery() -> BatteryReading? {
        guard let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let list = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue() as? [CFTypeRef]
        else { return nil }
        let descriptions = list.compactMap {
            IOPSGetPowerSourceDescription(blob, $0)?.takeUnretainedValue() as? [String: Any]
        }
        return batteryReading(descriptions)
    }

    static func sysctlValue<T: FixedWidthInteger>(_ name: String) -> T? {
        var v: T = 0
        var size = MemoryLayout<T>.size
        guard sysctlbyname(name, &v, &size, nil, 0) == 0, size == MemoryLayout<T>.size else { return nil }
        return v
    }
}

/// Samples a group of `system` signals that share a rate: one reading of
/// what they need, then each signal's value against the reading before.
public struct SystemGroup {
    public let signals: [(name: String, feed: FeedConfig)]
    /// What the signals read: a caller that samples on another thread
    /// (`BoundedCall`) passes it to `SystemReader.sample`, then the sample to `values`.
    public let metrics: [SystemMetric]
    private var prev: SystemSample?

    public init(signals: [(name: String, feed: FeedConfig)]) {
        self.signals = signals
        metrics = signals.compactMap(\.feed.metric)
    }

    /// Take a sample and give each signal's value.
    public mutating func poll(now: Double = ProcessInfo.processInfo.systemUptime) -> [(String, SystemValue)] {
        values(SystemReader.sample(metrics, now: now))
    }

    /// Every signal failed with `error` (a reading that timed out): the
    /// last sample is forgotten, so the next rate is over one interval.
    public mutating func failAll(_ error: FeedError) -> [(String, SystemValue)] {
        prev = nil
        return signals.map { ($0.name, .failure(error)) }
    }

    /// Each signal's value for `sample`, which becomes the previous one.
    public mutating func values(_ sample: SystemSample) -> [(String, SystemValue)] {
        let out = signals.map { s in
            (s.name, systemValue(s.name, metric: s.feed.metric ?? .cpu, interface: s.feed.interface, prev: prev, cur: sample))
        }
        prev = sample
        return out
    }

    /// Forget the last sample (after a pause, a rate over the pause means nothing).
    public mutating func reset() { prev = nil }
}
