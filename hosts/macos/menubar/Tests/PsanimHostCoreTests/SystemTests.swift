import Foundation
import IOKit.ps
import Testing
@testable import PsanimHostCore

// MARK: the system feed's config

private func feed(_ json: String) throws -> FeedConfig {
    try JSONDecoder().decode(FeedConfig.self, from: Data(json.utf8))
}

@Test func systemFeedsParse() throws {
    let f = try feed(#"{"feed": "system", "metric": "cpu"}"#)
    #expect(f.feed == .system)
    #expect(f.metric == .cpu)
    #expect(f.every == 1)          // a system feed polls every second by default
    #expect(f.record)              // and is recorded
    #expect(try feed(#"{"feed": "system", "metric": "net_in", "interface": "en0", "every": 0.5}"#).interface == "en0")
    #expect(try feed(#"{"feed": "system", "metric": "memory_used", "record": false}"#).record == false)
    #expect(try feed(#"{"feed": "command", "command": "echo 1"}"#).record == false)
    #expect(try feed(#"{"feed": "command", "command": "echo 1", "record": true}"#).record)
    for m in SystemMetric.allCases {
        #expect(try feed(#"{"feed": "system", "metric": "\#(m.rawValue)"}"#).metric == m)
    }
}

@Test func systemFeedsRejectMistakes() {
    #expect(throws: (any Error).self) { try feed(#"{"feed": "system"}"#) }                                  // no metric
    #expect(throws: (any Error).self) { try feed(#"{"feed": "system", "metric": "gpu"}"#) }                 // unknown
    #expect(throws: (any Error).self) { try feed(#"{"feed": "command", "command": "x", "metric": "cpu"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "system", "metric": "cpu", "interface": "en0"}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "system", "metric": "cpu", "every": 0.1}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "command", "command": "x", "every": 0.5}"#) }
    #expect(throws: (any Error).self) { try feed(#"{"feed": "clock", "record": true}"#) }
}

// MARK: CPU

private func ticks(_ u: UInt32, _ s: UInt32, _ i: UInt32, _ n: UInt32 = 0) -> CPUTicks {
    CPUTicks(user: u, system: s, idle: i, nice: n)
}

@Test func cpuBusyIsTheShareOfTicksNotIdle() {
    #expect(cpuBusy([ticks(100, 50, 1000)], [ticks(130, 60, 1060)]) == 40)   // 40 busy of 100
    #expect(cpuBusy([ticks(0, 0, 0, 0)], [ticks(10, 0, 0, 10)]) == 100)       // nice counts as busy
    #expect(cpuBusy([ticks(5, 5, 5)], [ticks(5, 5, 105)]) == 0)
    // Summed over cores: 10 busy of 20, and 0 of 20.
    #expect(cpuBusy([ticks(0, 0, 0), ticks(0, 0, 0)], [ticks(10, 0, 10), ticks(0, 0, 20)]) == 25)
}

@Test func cpuBusyWithoutTicksOrMatchingCoresIsNil() {
    #expect(cpuBusy([ticks(1, 1, 1)], [ticks(1, 1, 1)]) == nil)
    #expect(cpuBusy([ticks(1, 1, 1)], [ticks(2, 2, 2), ticks(2, 2, 2)]) == nil)
    #expect(cpuBusy([], []) == nil)
}

@Test func cpuTickCountersWrap() {
    // user passes 2^32: 20 ticks, all busy, still counted right.
    #expect(cpuBusy([ticks(UInt32.max - 9, 0, 0)], [ticks(10, 0, 0)]) == 100)
    #expect(cpuBusy([ticks(UInt32.max, 0, UInt32.max - 2)], [ticks(2, 0, 0)]) == 50)
}

@Test func coresFanOut() {
    var prev = SystemSample(time: 0)
    prev.cpu = [ticks(0, 0, 0), ticks(0, 0, 0)]
    var cur = SystemSample(time: 1)
    cur.cpu = [ticks(30, 0, 70), ticks(90, 10, 0)]
    #expect(systemValue("core", metric: .cores, interface: nil, prev: prev, cur: cur)
        == .values([("core", 2), ("core0", 30), ("core1", 100)]))
    #expect(systemValue("cpu", metric: .cpu, interface: nil, prev: prev, cur: cur) == .values([("cpu", 65)]))
    // The first sample has nothing to compare with.
    #expect(systemValue("cpu", metric: .cpu, interface: nil, prev: nil, cur: cur) == .pending)
    #expect(systemValue("core", metric: .cores, interface: nil, prev: nil, cur: cur) == .pending)
}

// MARK: memory

@Test func memoryUsedCountsAppWiredAndCompressed() {
    let m = MemoryReading(pageSize: 16384, total: 16 * 1 << 30, internalPages: 500_000, purgeablePages: 20_000,
                          wiredPages: 150_000, compressorPages: 330_000)
    #expect(m.usedBytes == UInt64(960_000) * 16384)
    #expect(abs(m.usedPercent! - Double(960_000 * 16384) / Double(16 << 30) * 100) < 1e-9)
    // More purgeable than internal (a moment between two counts) is not negative.
    let odd = MemoryReading(pageSize: 4096, total: 1 << 30, internalPages: 10, purgeablePages: 20, wiredPages: 0, compressorPages: 0)
    #expect(odd.usedBytes == 0)
    #expect(MemoryReading(pageSize: 4096, total: 0, internalPages: 1, purgeablePages: 0, wiredPages: 0, compressorPages: 0).usedPercent == nil)
}

@Test func memoryMetrics() {
    var s = SystemSample(time: 0)
    s.memory = MemoryReading(pageSize: 1024, total: 4096, internalPages: 1, purgeablePages: 0, wiredPages: 1, compressorPages: 0)
    #expect(systemValue("m", metric: .memory, interface: nil, prev: nil, cur: s) == .values([("m", 50)]))
    #expect(systemValue("m", metric: .memoryUsed, interface: nil, prev: nil, cur: s) == .values([("m", 2048)]))
    #expect(systemValue("m", metric: .memoryTotal, interface: nil, prev: nil, cur: s) == .values([("m", 4096)]))
    #expect(systemValue("m", metric: .memory, interface: nil, prev: nil, cur: SystemSample(time: 0)).isFailure)
}

@Test func pressureLevels() {
    #expect(pressureLevel(1) == 0)
    #expect(pressureLevel(2) == 1)
    #expect(pressureLevel(4) == 2)
    #expect(pressureLevel(0) == 0)
}

// MARK: network

@Test func networkRatesAreBytesASecond() {
    let a = ["en0": NetCounters(bytesIn: 1000, bytesOut: 500), "en1": NetCounters(bytesIn: 0, bytesOut: 0)]
    let b = ["en0": NetCounters(bytesIn: 5000, bytesOut: 1500), "en1": NetCounters(bytesIn: 2000, bytesOut: 0)]
    let r = netRates(a, b, dt: 2)!
    #expect(r.bytesIn == 3000)     // (4000 + 2000) / 2
    #expect(r.bytesOut == 500)
    #expect(netRates(a, b, dt: 2, interface: "en1")!.bytesIn == 1000)
    #expect(netRates(a, b, dt: 0) == nil)
}

@Test func networkCountersThatResetOrAppearAddNothing() {
    let a = ["en0": NetCounters(bytesIn: 9000, bytesOut: 9000)]
    let b = ["en0": NetCounters(bytesIn: 100, bytesOut: 9100),         // in reset, out +100
             "utun4": NetCounters(bytesIn: 1 << 40, bytesOut: 1 << 40)] // new: its whole count is not a rate
    let r = netRates(a, b, dt: 1)!
    #expect(r.bytesIn == 0)
    #expect(r.bytesOut == 100)
}

@Test func networkMetrics() {
    var a = SystemSample(time: 10)
    a.network = ["en0": NetCounters(bytesIn: 0, bytesOut: 0)]
    var b = SystemSample(time: 10.5)
    b.network = ["en0": NetCounters(bytesIn: 1000, bytesOut: 10)]
    #expect(systemValue("in", metric: .netIn, interface: nil, prev: a, cur: b) == .values([("in", 2000)]))
    #expect(systemValue("out", metric: .netOut, interface: "en0", prev: a, cur: b) == .values([("out", 20)]))
    #expect(systemValue("in", metric: .netIn, interface: nil, prev: nil, cur: b) == .pending)
    #expect(systemValue("in", metric: .netIn, interface: "en9", prev: a, cur: b).isFailure)
}

// MARK: battery

@Test func batteryFromPowerSourceDescriptions() {
    let laptop: [String: Any] = [
        kIOPSTypeKey: kIOPSInternalBatteryType, kIOPSIsPresentKey: true,
        kIOPSCurrentCapacityKey: 76, kIOPSMaxCapacityKey: 100, kIOPSIsChargingKey: true,
        kIOPSPowerSourceStateKey: kIOPSACPowerValue,
    ]
    #expect(batteryReading([laptop]) == BatteryReading(percent: 76, charging: true))
    // Capacity in other units than percent.
    var mah = laptop
    mah[kIOPSCurrentCapacityKey] = 2500
    mah[kIOPSMaxCapacityKey] = 5000
    mah[kIOPSIsChargingKey] = false
    #expect(batteryReading([mah]) == BatteryReading(percent: 50, charging: false))
    // A UPS is not the Mac's battery; nothing at all is no battery.
    let ups: [String: Any] = [kIOPSTypeKey: kIOPSUPSType, kIOPSCurrentCapacityKey: 90, kIOPSMaxCapacityKey: 100]
    #expect(batteryReading([ups]) == nil)
    #expect(batteryReading([ups, laptop]) == BatteryReading(percent: 76, charging: true))
    #expect(batteryReading([]) == nil)
    var gone = laptop
    gone[kIOPSIsPresentKey] = false
    #expect(batteryReading([gone]) == nil)
}

@Test func batteryMetrics() {
    var s = SystemSample(time: 0)
    s.battery = .some(BatteryReading(percent: 42, charging: false))
    #expect(systemValue("b", metric: .battery, interface: nil, prev: nil, cur: s) == .values([("b", 42)]))
    #expect(systemValue("c", metric: .charging, interface: nil, prev: nil, cur: s) == .values([("c", 0)]))
    s.battery = .some(nil)
    #expect(systemValue("b", metric: .battery, interface: nil, prev: nil, cur: s) == .absent("this Mac has no battery"))
}

// MARK: sampling this Mac

@Test func aGroupSamplesTheRealCounters() throws {
    let feeds: [(name: String, feed: FeedConfig)] = try SystemMetric.allCases.map {
        ($0.rawValue, try feed(#"{"feed": "system", "metric": "\#($0.rawValue)"}"#))
    }
    var group = SystemGroup(signals: feeds)
    let first = Dictionary(uniqueKeysWithValues: group.poll(now: 100))
    #expect(first["cpu"] == .pending)
    #expect(first["net_in"] == .pending)
    Thread.sleep(forTimeInterval: 0.2)
    let second = Dictionary(uniqueKeysWithValues: group.poll(now: 100.2))
    guard case .values(let cpu) = second["cpu"] else { Issue.record("cpu: \(String(describing: second["cpu"]))"); return }
    #expect((0...100).contains(cpu[0].1))
    guard case .values(let cores) = second["cores"] else { Issue.record("cores"); return }
    #expect(cores[0].1 == Double(ProcessInfo.processInfo.activeProcessorCount) || cores[0].1 == Double(ProcessInfo.processInfo.processorCount))
    #expect(cores.count == Int(cores[0].1) + 1)
    guard case .values(let total) = second["memory_total"] else { Issue.record("memory_total"); return }
    #expect(total[0].1 == Double(ProcessInfo.processInfo.physicalMemory))
    guard case .values(let mem) = second["memory"] else { Issue.record("memory"); return }
    #expect(mem[0].1 > 0 && mem[0].1 <= 100)
    guard case .values(let p) = second["pressure"] else { Issue.record("pressure"); return }
    #expect([0, 1, 2].contains(p[0].1))
    guard case .values(let rin) = second["net_in"] else { Issue.record("net_in"); return }
    #expect(rin[0].1 >= 0)
    // A Mac with a battery gives a charge; one without leaves it unset.
    switch second["battery"] {
    case .values(let b): #expect((0...100).contains(b[0].1))
    case .absent: break
    default: Issue.record("battery: \(String(describing: second["battery"]))")
    }
    // After a reset the next sample is a first one again.
    group.reset()
    #expect(Dictionary(uniqueKeysWithValues: group.poll(now: 101))["cpu"] == .pending)
}

@Test func sampleReadsOnlyWhatIsAsked() {
    let s = SystemReader.sample([.memoryTotal])
    #expect(s.memory != nil)
    #expect(s.cpu == nil && s.network == nil && s.pressure == nil)
    #expect(s.battery == nil)   // not read, unlike read-and-none
}

// MARK: the log of recorded readings

@Test func theLogKeepsTheNewestOfEachSignal() {
    var log = SignalLog(perSignal: 3)
    for k in 0..<10 {
        log.append("a", t: Double(k), value: Double(k))
        if k % 2 == 0 { log.append("b", t: Double(k), value: Double(-k)) }
    }
    let w = log.window
    #expect(w.filter { $0.name == "a" }.map(\.value) == [7, 8, 9])
    #expect(w.filter { $0.name == "b" }.map(\.value) == [-4, -6, -8])
    #expect(w.map(\.seq) == w.map(\.seq).sorted())   // in the order they came
    #expect(log.latestTime == 9)
    #expect(log.lastSeq == 15)
    #expect(log.readings.count < 2 * log.capacity)   // dropped as it goes
}

@Test func theLogGivesWhatIsNewer() {
    var log = SignalLog(perSignal: 100)
    for k in 1...5 { log.append("x", t: Double(k), value: Double(k)) }
    #expect(log.readings(after: 3).map(\.value) == [4, 5])
    #expect(log.readings(after: 5).isEmpty)
    #expect(log.readings(after: nil).count == 5)
    #expect(log.readings(after: 0).count == 5)
}

@Test func aCursorGivesEachReadingOnceThenReseeds() {
    var log = SignalLog(perSignal: 2)
    var cur = RecordCursor()
    log.append("x", t: 1, value: 1)
    #expect(cur.take(from: log).map(\.value) == [1])   // a new movie: the window
    #expect(cur.take(from: log).isEmpty)               // nothing new
    log.append("x", t: 2, value: 2)
    log.append("x", t: 3, value: 3)
    #expect(cur.take(from: log, reseedFactor: 10).map(\.value) == [2, 3])
    // Past reseedFactor x capacity given since the seeding, the window again,
    // oldest first: its first reading is older than the movie's newest, which
    // makes the engine start the track afresh.
    var c2 = RecordCursor()
    var l2 = SignalLog(perSignal: 2)
    var given: [[Double]] = []
    for k in 1...8 {
        l2.append("x", t: Double(k), value: Double(k))
        given.append(c2.take(from: l2, reseedFactor: 1).map(\.value))
    }
    // Capacity 2: the seed [1], then [2] (two given since the seed), then
    // the window each time, since every seeding gives two.
    #expect(given == [[1], [2], [2, 3], [3, 4], [4, 5], [5, 6], [6, 7], [7, 8]])
    // A fresh cursor (a reloaded movie) gets the window.
    var c3 = RecordCursor()
    #expect(c3.take(from: l2).map(\.value) == [7, 8])
}

extension SystemValue {
    var isFailure: Bool {
        if case .failure = self { return true }
        return false
    }
}
