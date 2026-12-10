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
    let a = ["en0": NetCounters(bytesIn: 9000, bytesOut: 9000, packetsIn: 90, packetsOut: 90)]
    let b = ["en0": NetCounters(bytesIn: 100, bytesOut: 9100, packetsIn: 1, packetsOut: 91),   // in reset, out +100
             "en5": NetCounters(bytesIn: 1 << 40, bytesOut: 1 << 40)]   // new: its whole count is not a rate
    let r = netRates(a, b, dt: 1)!
    #expect(r.bytesIn == 0)
    #expect(r.bytesOut == 100)
    // Over a minute too: the packets went back with the bytes, so a reset, not a wrap.
    #expect(netRates(a, b, dt: 60)!.bytesIn == 0)
}

@Test func aCounterThatWrapsAt32BitsCountsWhatPassed() {
    let top: UInt64 = (1 << 32) - 1000
    // Seen on macOS 27.2: the counters this process gets wrap at 2^32.
    let a = ["en1": NetCounters(bytesIn: top, bytesOut: 5000, packetsIn: 100, packetsOut: 10)]
    let b = ["en1": NetCounters(bytesIn: 4000, bytesOut: 6000, packetsIn: 105, packetsOut: 11)]
    let r = netRates(a, b, dt: 2)!
    #expect(r.bytesIn == 2500)     // (1000 to the wrap + 4000) / 2
    #expect(r.bytesOut == 500)
    #expect(counterDelta(top, 4000, dt: 1, packetsBack: false) == 5000)
    #expect(counterDelta(top, 4000, dt: 1, packetsBack: true) == 0)              // packets back too: a reset
    #expect(counterDelta(9000, 100, dt: 1, packetsBack: false) == 0)             // 4 GB in a second: a reset
    #expect(counterDelta(9000, 100, dt: 60, packetsBack: true) == 0)             // a reset over a minute
    #expect(counterDelta(1 << 40, 100, dt: 600, packetsBack: false) == 0)        // a 64-bit count going back
    // 3 GB across a wrap in 600 s (5 MB/s): a wrap, though the step back is under half the range.
    #expect(counterDelta(3_000_000_000, 1_705_032_704, dt: 600, packetsBack: false) == 3_000_000_000)
    #expect(counterDelta(3_000_000_000, 1_705_032_704, dt: 1, packetsBack: false) == 0)  // 3 GB in a second
}

@Test func virtualInterfacesAreLeftOutOfTheSum() {
    for n in ["utun0", "utun12", "ipsec0", "ppp0", "gif0", "stf0", "bridge0", "bridge100", "vmenet0", "awdl0", "llw0"] {
        #expect(!countedByDefault(n), "\(n)")
    }
    for n in ["en0", "en12", "utun", "bridge", "utunx0", "anpi0", "ap1", "lo0x", "pppoe0"] {
        #expect(countedByDefault(n), "\(n)")
    }
    // A VPN's tunnel and a bridge carry what en0 and en2 carry again.
    let a = ["en0": NetCounters(bytesIn: 0, bytesOut: 0), "utun4": NetCounters(bytesIn: 0, bytesOut: 0),
             "en2": NetCounters(bytesIn: 0, bytesOut: 0), "bridge0": NetCounters(bytesIn: 0, bytesOut: 0)]
    let b = ["en0": NetCounters(bytesIn: 1000, bytesOut: 100), "utun4": NetCounters(bytesIn: 900, bytesOut: 90),
             "en2": NetCounters(bytesIn: 50, bytesOut: 5), "bridge0": NetCounters(bytesIn: 50, bytesOut: 5)]
    let all = netRates(a, b, dt: 1)!
    #expect(all.bytesIn == 1050 && all.bytesOut == 105)
    // Named, a virtual interface is read.
    #expect(netRates(a, b, dt: 1, interface: "utun4")!.bytesIn == 900)
    var pa = SystemSample(time: 0), pb = SystemSample(time: 1)
    pa.network = a
    pb.network = b
    #expect(systemValue("v", metric: .netOut, interface: "utun4", prev: pa, cur: pb) == .values([("v", 90)]))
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
    let first = Dictionary(uniqueKeysWithValues: group.poll())
    #expect(first["cpu"] == .pending)
    #expect(first["net_in"] == .pending)
    // The rates need every core's ticks and the counters to move between two
    // samples; on a loaded machine 0.2 s may not be enough, so the wait
    // doubles (each sample is against the one before) until a deadline.
    func ready(_ r: [String: SystemValue]) -> Bool {
        ["cpu", "cores", "net_in", "net_out"].allSatisfy { if case .values = r[$0] { true } else { false } }
    }
    let deadline = ProcessInfo.processInfo.systemUptime + 10
    var wait = 0.2
    var second: [String: SystemValue] = [:]
    repeat {
        Thread.sleep(forTimeInterval: wait)
        second = Dictionary(uniqueKeysWithValues: group.poll())
        wait *= 2
    } while !ready(second) && ProcessInfo.processInfo.systemUptime + wait < deadline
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
    #expect(Dictionary(uniqueKeysWithValues: group.poll())["cpu"] == .pending)
}

// MARK: a widget that records runs

@Test func aRecordingWidgetRuns() throws {
    func widget(_ time: String?, _ signal: String) throws -> WidgetConfig {
        let t = time.map { #""time": "\#($0)", "# } ?? ""
        return try JSONDecoder().decode(WidgetConfig.self, from: Data(
            #"{"name": "w", "entry": "monitor", \#(t)"signals": {"s": \#(signal)}}"#.utf8))
    }
    let sys = #"{"feed": "system", "metric": "cpu"}"#
    let cmd = #"{"feed": "command", "command": "echo 1"}"#
    let cmdRecorded = #"{"feed": "command", "command": "echo 1", "record": true}"#
    #expect(try widget(nil, sys).time == .run)
    #expect(try widget("hold", sys).time == .run)
    #expect(try widget("loop", cmdRecorded).time == .run)
    #expect(try widget("run", sys).time == .run)
    // Nothing recorded: the mode asked for, or none.
    #expect(try widget("loop", cmd).time == .loop)
    #expect(try widget(nil, cmd).time == nil)
    // Asking for another mode gives a note; leaving it out does not.
    #expect(timeMode(asked: .hold, recorded: true, widget: "w").note?.contains("\"hold\" becomes \"run\"") == true)
    #expect(timeMode(asked: nil, recorded: true, widget: "w").note == nil)
    #expect(timeMode(asked: .loop, recorded: false, widget: "w") == (.loop, nil))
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

@Test func aGapIsMarkedAtTheFirstReadingAfterIt() {
    var log = SignalLog()
    log.append("x", t: 1, value: 1)
    #expect(log.continuousSince == nil)
    #expect(log.samplesStart == 0)   // no gap yet: from the widget's start
    log.markGap(at: 2)
    // Sampled before the stop, delivered after: still before the gap.
    log.append("x", t: 1.5, value: 2)
    #expect(log.samplesStart == 0)
    log.markGap(at: 3)               // a second stop before any reading keeps the first
    log.append("x", t: 10, value: 3)
    #expect(log.continuousSince == 10)
    log.append("x", t: 11, value: 4)
    #expect(log.samplesStart == 10)  // later readings do not move it
    log.markGap(at: 12)
    #expect(log.samplesStart == 10)  // until one comes after the next gap
    log.append("x", t: 20, value: 5)
    #expect(log.samplesStart == 20)
}

@Test func aSlowerSignalMovesTheGapToItsFirstReading() {
    var log = SignalLog()
    log.append("mem", t: 1, value: 1)
    log.append("net", t: 1, value: 1)
    log.markGap(at: 5)
    log.append("mem", t: 30, value: 2)     // read every second: back at once
    #expect(log.samplesStart == 30)
    log.append("mem", t: 31, value: 2)
    log.append("net", t: 90, value: 3)     // read every minute: its first rate a minute on
    #expect(log.samplesStart == 90)        // so net is not joined across the gap
    log.append("net", t: 150, value: 3)
    #expect(log.samplesStart == 90)
}

@Test func aGapKeepsWhereTheReadingsBeforeItEnd() {
    var log = SignalLog()
    for t in 1...5 { log.append("x", t: Double(t), value: 1) }
    #expect(log.gaps.isEmpty)
    log.markGap(at: 5.5)
    log.append("x", t: 5.2, value: 2)      // sampled before the stop, delivered after
    #expect(log.gaps.isEmpty)               // no reading after it yet
    log.append("x", t: 10, value: 3)
    #expect(log.gaps == [SignalLog.Gap(before: 5.2, after: 10)])
    log.append("x", t: 11, value: 3)
    #expect(log.gaps == [SignalLog.Gap(before: 5.2, after: 10)])
    // The next gap keeps this one, until it is one too many.
    log.markGap(at: 12)
    #expect(log.gaps == [SignalLog.Gap(before: 5.2, after: 10)])
    log.markGap(at: 12.5)                   // a second stop before any reading keeps the first
    log.append("x", t: 20, value: 4)
    #expect(log.gaps == [SignalLog.Gap(before: 5.2, after: 10), SignalLog.Gap(before: 11, after: 20)])
    for k in 0..<SignalLog.maxGaps {
        log.markGap(at: Double(30 + 10 * k))
        log.append("x", t: Double(35 + 10 * k), value: 5)
    }
    #expect(log.gaps.count == SignalLog.maxGaps)
    #expect(log.gaps.first == SignalLog.Gap(before: 20, after: 35))
    #expect(log.gaps.last == SignalLog.Gap(before: Double(15 + 10 * SignalLog.maxGaps), after: Double(25 + 10 * SignalLog.maxGaps)))
}

@Test func aGapEndsAtTheEarliestLastReadingOfTheSignalsThatResumed() {
    var log = SignalLog()
    log.append("mem", t: 29, value: 1)     // read every second
    log.append("net", t: 0, value: 1)      // read every minute
    log.append("bat", t: 1, value: 1)      // never reads again (unplugged)
    log.markGap(at: 30)
    log.append("mem", t: 50, value: 2)
    // Only mem has resumed: net is not joined across the gap yet anyway.
    #expect(log.gaps == [SignalLog.Gap(before: 29, after: 50)])
    log.append("net", t: 110, value: 2)
    // Neither signal is joined across it: up to net's last reading before
    // it, and from net's first after it.
    #expect(log.gaps == [SignalLog.Gap(before: 0, after: 110)])
    // A signal that first reads after the gap has no reading before it.
    var fresh = SignalLog()
    fresh.markGap(at: 3)
    fresh.append("x", t: 4, value: 1)
    #expect(fresh.gaps == [SignalLog.Gap(before: 0, after: 4)])
}

@Test func aSignalThatFirstReadsAfterALaterStopWidensTheEarlierGaps() {
    // #511: the network reads at 0 and next at 60; memory every second.
    var log = SignalLog()
    log.append("net", t: 0, value: 1)
    for t in 0...9 { log.append("mem", t: Double(t), value: 1) }
    log.markGap(at: 10)
    for t in 20...29 { log.append("mem", t: Double(t), value: 1) }
    #expect(log.gaps == [SignalLog.Gap(before: 9, after: 20)])
    log.markGap(at: 30)
    for t in 40...49 { log.append("mem", t: Double(t), value: 1) }
    #expect(log.gaps == [SignalLog.Gap(before: 9, after: 20), SignalLog.Gap(before: 29, after: 40)])
    log.markGap(at: 50)
    log.append("mem", t: 55, value: 1)
    log.append("net", t: 60, value: 1)
    // net is joined across none of the three stops: each gap runs from
    // its reading at 0 to its reading at 60, not where memory's end.
    #expect(log.gaps == [SignalLog.Gap(before: 0, after: 60), SignalLog.Gap(before: 0, after: 60),
                         SignalLog.Gap(before: 0, after: 60)])
    // A signal that read between the stops leaves the earlier gap as it was.
    var between = SignalLog()
    for t in 0...9 { between.append("mem", t: Double(t), value: 1) }
    between.append("net", t: 9, value: 1)
    between.markGap(at: 10)
    between.append("mem", t: 20, value: 1)
    between.append("net", t: 21, value: 1)
    between.markGap(at: 30)
    between.append("mem", t: 40, value: 1)
    between.append("net", t: 60, value: 1)
    #expect(between.gaps == [SignalLog.Gap(before: 9, after: 21), SignalLog.Gap(before: 20, after: 60)])
    // Its first reading after the first stop sampled before the second
    // and delivered after it: the first gap still runs from 0 to it.
    var late = SignalLog()
    late.append("net", t: 0, value: 1)
    late.append("mem", t: 9, value: 1)
    late.markGap(at: 10)
    late.append("mem", t: 20, value: 1)
    late.append("mem", t: 29, value: 1)
    late.markGap(at: 30)
    late.append("net", t: 25, value: 1)
    late.append("mem", t: 40, value: 1)
    late.append("net", t: 60, value: 1)
    #expect(late.gaps == [SignalLog.Gap(before: 0, after: 25), SignalLog.Gap(before: 25, after: 60)])
}

@Test func theGapsAreGivenAsTheSamplegapBank() {
    var log = SignalLog()
    #expect(SampleGaps.signals(log, { $0 }).map(\.0) == ["samplegaps"])
    #expect(SampleGaps.signals(log, { $0 }).map(\.1) == [0])
    log.append("x", t: 1, value: 1)
    log.markGap(at: 2)
    log.append("x", t: 4, value: 1)
    log.markGap(at: 5)
    log.append("x", t: 8, value: 1)
    let s = SampleGaps.signals(log, { $0 + 100 })
    #expect(s.map(\.0) == ["samplegaps", "samplegap.0", "samplegap.1", "samplegap.2", "samplegap.3"])
    #expect(s.map(\.1) == [2, 101, 104, 104, 108])
}

// MARK: a call with a time limit

@Test func aBoundedCallGivesAnAnswerInTime() {
    let call = BoundedCall(label: "test.bounded.fast")
    guard case .done(let v) = call.run(timeout: 5, { 42 }) else { Issue.record("not done"); return }
    #expect(v == 42)
    #expect(!call.busy)
}

@Test func aHungCallTimesOutAndNoneStartsUntilItReturns() {
    let call = BoundedCall(label: "test.bounded.hung")
    let release = DispatchSemaphore(value: 0)
    let returned = DispatchSemaphore(value: 0)
    // Blocked until released: a wedged Mach or IOKit call.
    let first = call.run(timeout: 0.05) { () -> Int in
        release.wait()
        returned.signal()
        return 1
    }
    guard case .timedOut = first else { Issue.record("expected a timeout, got \(first)"); return }
    #expect(call.busy)
    // While it hangs nothing else starts, and the answer is immediate.
    let started = ManagedAtomicFlag()
    let second = call.run(timeout: 5) { () -> Int in started.set(); return 2 }
    guard case .stillRunning = second else { Issue.record("expected stillRunning, got \(second)"); return }
    release.signal()
    returned.wait()
    // The late call has returned (its answer dropped): the next one runs.
    var third: BoundedCall.Outcome<Int> = .stillRunning
    for _ in 0..<100 {
        third = call.run(timeout: 5) { 3 }
        if case .stillRunning = third { Thread.sleep(forTimeInterval: 0.01) } else { break }
    }
    guard case .done(let v) = third else { Issue.record("expected done, got \(third)"); return }
    #expect(v == 3)
    #expect(!started.isSet)
}

/// A flag set from another thread.
private final class ManagedAtomicFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    func set() { lock.lock(); value = true; lock.unlock() }
    var isSet: Bool { lock.lock(); defer { lock.unlock() }; return value }
}

@Test func aTimedOutReadingFailsEverySignalAndForgetsTheLastSample() throws {
    var group = SystemGroup(signals: [("c", try feed(#"{"feed": "system", "metric": "cpu"}"#))])
    var s = SystemSample(time: 0)
    s.cpu = [CPUTicks(user: 0, system: 0, idle: 0, nice: 0)]
    _ = group.values(s)
    let r = group.failAll(FeedError("slow"))
    #expect(r.count == 1 && r[0].0 == "c" && r[0].1 == .failure(FeedError("slow")))
    // The next sample is a first one again: no rate over the hang.
    s.time = 5
    s.cpu = [CPUTicks(user: 10, system: 0, idle: 10, nice: 0)]
    #expect(group.values(s)[0].1 == .pending)
}

extension SystemValue {
    var isFailure: Bool {
        if case .failure = self { return true }
        return false
    }
}
