// The system output feed's no-permission hint (#677): SilenceWatch fed
// from a fake source (zeros, then a sound), never a live tap.
import Foundation
import Testing
@testable import PsanimHostCore

/// A buffer of 10 ms at 48 kHz, as a tap delivers about.
private let zeros = [Float](repeating: 0, count: 480)
private var tone: [Float] { (0..<480).map { Float(sin(Double($0) * 0.1)) * 0.2 } }

/// Push `n` zero buffers; the changes reported, in order.
private func pushZeros(_ w: inout SilenceWatch, _ n: Int) -> [SilenceWatch.Change] {
    (0..<n).compactMap { _ in w.push(zeros) }
}

@Test func exactZerosAreReportedOnceAtTheThreshold() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(w.threshold == 240_000)
    // 4.99 s: nothing yet.
    #expect(pushZeros(&w, 499).isEmpty)
    // The 500th buffer reaches 5 s.
    #expect(w.push(zeros) == .silent)
    #expect(w.reported)
    // More silence says nothing again.
    #expect(pushZeros(&w, 1000).isEmpty)
}

@Test func theFirstSoundClearsItAndSilenceAfterASoundIsOnlySilence() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(pushZeros(&w, 500) == [.silent])
    #expect(w.push(tone) == .sound)
    #expect(w.heard && !w.reported)
    // Allowed and nothing playing is exact zeros too: never reported now.
    #expect(pushZeros(&w, 5000).isEmpty)
    #expect(w.push(tone) == nil)
}

@Test func aSoundBeforeTheThresholdMeansNoReport() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(pushZeros(&w, 300).isEmpty)
    #expect(w.push(tone) == nil)
    #expect(pushZeros(&w, 5000).isEmpty)
}

@Test func oneQuietSampleIsNotSilence() {
    // Not exactly zero: a sound, however quiet (a tap without permission
    // gives exact zeros).
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    var quiet = zeros
    quiet[17] = 1e-9
    #expect(w.push(quiet) == nil)
    #expect(w.heard)
    #expect(pushZeros(&w, 1000).isEmpty)
}

@Test func aNewStreamCountsAgainUntilASoundWasHeard() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(pushZeros(&w, 500) == [.silent])
    // A device change restarts the tap and clears the feed's status.
    w.reset(rate: 48_000)
    #expect(!w.reported && w.zeros == 0)
    #expect(pushZeros(&w, 499).isEmpty)
    #expect(w.push(zeros) == .silent)
    // Half way through a stream, then a restart: the count starts over.
    var v = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(pushZeros(&v, 400).isEmpty)
    v.reset(rate: 48_000)
    #expect(pushZeros(&v, 499).isEmpty)
    #expect(v.push(zeros) == .silent)
    // Once heard, a restart does not re-arm it.
    #expect(v.push(tone) == .sound)
    v.reset(rate: 48_000)
    #expect(pushZeros(&v, 5000).isEmpty)
}

@Test func aNewStreamAtAnotherRateCountsItsOwnSeconds() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    w.reset(rate: 96_000)
    #expect(w.threshold == 480_000)
    #expect(pushZeros(&w, 999).isEmpty)
    #expect(w.push(zeros) == .silent)
}

@Test func anEmptyBufferChangesNothing() {
    var w = SilenceWatch(rate: 48_000, seconds: 5)
    #expect(w.push([Float]()) == nil)
    #expect(w.zeros == 0 && !w.heard)
}
