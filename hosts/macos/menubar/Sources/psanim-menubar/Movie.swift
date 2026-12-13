// A movie handle from the static library (crates/psanim-ffi). Every call
// blocks until the handle's worker answers (up to its budget plus 0.5 s),
// so a Movie is used only on its own serial queue, never the main thread.
// What a call returns is copied before the next call invalidates it.
import CPsanim
import Foundation
import PsanimHostCore

struct MovieError: Error, CustomStringConvertible {
    var kind: String
    var message: String
    var description: String { message }
}

struct MovieMeta {
    var timing: MovieTiming
    var pixelWidth: Int
    var pixelHeight: Int
    var title: String
    /// The canvas in the program's units (`/Size`): the pointer is given in these.
    var unitWidth: Double = 0
    var unitHeight: Double = 0
    /// Width over height, from the canvas.
    var aspect: Double? { unitWidth > 0 && unitHeight > 0 ? unitWidth / unitHeight : nil }
    /// The sounds the movie declares at their times (`/Cues`, #194).
    var cues: [SoundEvent] = []
}

/// A rendered frame: premultiplied RGBA, rows top to bottom.
struct Frame {
    var width: Int
    var height: Int
    var pixels: Data
}

final class Movie {
    private var handle: OpaquePointer?

    init() throws {
        guard let h = psanim_new() else {
            throw MovieError(kind: "busy", message: "the library could not start a thread")
        }
        handle = h
    }

    /// A handle not closed explicitly is closed on a background queue:
    /// psanim_close can block briefly, and a deinit may run on the main thread.
    deinit { closeInBackground() }

    /// On the movie's own queue (the call blocks briefly).
    func close() {
        if let h = handle { psanim_close(h) }
        handle = nil
    }

    func closeInBackground() {
        guard let h = handle else { return }
        handle = nil
        DispatchQueue.global(qos: .utility).async { psanim_close(h) }
    }

    /// Abandoned worker threads still running, across the process.
    static var stuckThreads: Int { Int(psanim_stuck_threads()) }

    /// Text for the library: a NUL would cut it short, so it is refused.
    private static func checked(_ s: String, _ what: String) throws -> String {
        if s.contains("\0") { throw MovieError(kind: "config", message: "\(what) contains a NUL byte") }
        return s
    }

    static var version: String { String(cString: psanim_version()) }

    var poisoned: Bool { handle.map { psanim_poisoned($0) != 0 } ?? false }

    private func lastError() -> MovieError {
        guard let h = handle else { return MovieError(kind: "closed", message: "the movie is closed") }
        let json = String(cString: psanim_error(h))
        let text = String(cString: psanim_error_text(h))
        var kind = "error"
        if let data = json.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let k = obj["kind"] as? String
        {
            kind = k
        }
        return MovieError(kind: kind, message: text.isEmpty ? json : text)
    }

    /// Load a catalog entry or a program's text with params, `height`
    /// pixels high (or `width` pixels wide, when given), with a wall-clock
    /// budget per call.
    func load(entry: String?, source: String?, params: [String: String], height: Int, width: Int? = nil,
              timeoutMs: Double) throws -> MovieMeta
    {
        guard let h = handle else { throw MovieError(kind: "closed", message: "the movie is closed") }
        for (k, v) in params.sorted(by: { $0.key < $1.key }) {
            if psanim_param(h, try Self.checked(k, "a parameter name"), try Self.checked(v, "parameter \(k)")) != 0 {
                throw lastError()
            }
        }
        var o = psanim_options()
        if let width {
            o.width = UInt32(min(4096, max(1, width)))
        } else {
            o.height = UInt32(min(4096, max(1, height)))
        }
        o.timeout_ms = timeoutMs
        o.premultiplied = 1
        let status: Int32
        if let entry {
            status = psanim_load_entry(h, try Self.checked(entry, "the entry name"), &o)
        } else {
            status = psanim_load(h, try Self.checked(source ?? "", "the program"), &o)
        }
        if status != 0 { throw lastError() }
        return try meta()
    }

    private func meta() throws -> MovieMeta {
        guard let h = handle, let p = psanim_meta(h) else {
            throw MovieError(kind: "meta", message: "no metadata")
        }
        let json = String(cString: p)
        guard let data = json.data(using: .utf8),
              let m = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { throw MovieError(kind: "meta", message: "unreadable metadata: \(json.prefix(200))") }
        let num = { (k: String) in (m[k] as? NSNumber)?.doubleValue ?? 0 }
        return MovieMeta(
            timing: MovieTiming(
                duration: num("duration"), fps: num("fps"),
                loop: (m["loop"] as? Bool) ?? false, pure: (m["mode"] as? String ?? "pure") == "pure",
                persistent: (m["mode"] as? String) == "persistent", tickRate: num("tick_rate")),
            pixelWidth: Int(num("pixel_width")), pixelHeight: Int(num("pixel_height")),
            title: m["title"] as? String ?? "", unitWidth: num("width"), unitHeight: num("height"),
            cues: SoundEvent.parse(list: m["cues"] as? [[String: Any]] ?? []))
    }

    func setSignal(_ name: String, _ value: Double) {
        guard let h = handle, !name.contains("\0") else { return }
        _ = psanim_set_signal(h, name, value)
    }

    /// Set the text signal `name` (`/name (default) textsignal`); nil
    /// forgets it. Cut to 256 bytes by the library; a NUL in it would cut
    /// it short, so such text is not given.
    func setText(_ name: String, _ text: String?) {
        guard let h = handle, !name.contains("\0"), !(text?.contains("\0") ?? false) else { return }
        if let text { _ = psanim_set_text(h, name, text) } else { _ = psanim_set_text(h, name, nil) }
    }

    /// Add a reading of `name` at movie time `t`, keeping the earlier ones
    /// (`signalago`, `signalseries`, `signalbetween` read them). A reading
    /// earlier than the track's newest starts the track again.
    func recordSignal(_ name: String, at t: Double, _ value: Double) {
        guard let h = handle, !name.contains("\0") else { return }
        _ = psanim_record_signal(h, name, t, value)
    }

    /// A reading of the bank `prefix` at movie time `t`: `values[k]` is
    /// recorded as `prefix.k`, in one call (`/prefix n signalbank`).
    func recordSignalBank(_ prefix: String, at t: Double, _ values: [Double]) {
        guard let h = handle, !prefix.contains("\0") else { return }
        values.withUnsafeBufferPointer { _ = psanim_record_signal_bank(h, prefix, t, $0.baseAddress, $0.count) }
    }

    /// Set the bank `prefix` to constants: `values[k]` becomes `prefix.k`
    /// (the waveform banks, set before each frame).
    func setSignalBank(_ prefix: String, _ values: [Double]) {
        guard let h = handle, !prefix.contains("\0") else { return }
        values.withUnsafeBufferPointer { _ = psanim_set_signal_bank(h, prefix, $0.baseAddress, $0.count) }
    }

    /// An event on the track `name` at movie time `t` (`/name sinceevent`).
    func event(_ name: String, at t: Double) {
        guard let h = handle, !name.contains("\0") else { return }
        _ = psanim_event(h, name, t)
    }

    /// The names of the hit regions (`hitregion`) of the picture last drawn
    /// that hold the point (`x`, `y`), canvas units with y up, topmost
    /// first (`psanim_hits`); none for no handle.
    func hits(x: Double, y: Double) -> [String] {
        guard let h = handle, let p = psanim_hits(h, x, y) else { return [] }
        // Copied at once: the string is the handle's until the next call.
        return HitEvent.names(json: String(cString: p))
    }

    /// The `hit.NAME` tracks `pressHit` added to, for `clearHits`.
    private var hitTracks = Set<String>()

    /// A press at (`x`, `y`) made at movie time `t`: when hit regions hold
    /// it, an event at `t` on the topmost's track `hit.NAME` (#655).
    /// Returns that name.
    @discardableResult
    func pressHit(x: Double, y: Double, at t: Double) -> String? {
        guard let name = hits(x: x, y: y).first else { return nil }
        let track = HitEvent.track(name)
        event(track, at: t)
        hitTracks.insert(track)
        return name
    }

    /// Forget the events `pressHit` added (a loop's clock went round). Called
    /// on the same queue as the presses, so it takes every press made before
    /// and none made after, whenever the host hears of them.
    func clearHits() {
        hitTracks.forEach(clearEvents)
        hitTracks.removeAll()
    }

    /// Forget the track's events (a loop's clock went round).
    func clearEvents(_ name: String) {
        guard let h = handle, !name.contains("\0") else { return }
        _ = psanim_clear_events(h, name)
    }

    /// Whether rendering `t` now, with the signals as set, would draw the
    /// last render's picture again (the engine knows which time words,
    /// signals and events that frame read). False when it cannot tell.
    func unchanged(at t: Double) -> Bool {
        guard let h = handle else { return false }
        return psanim_unchanged(h, t) == 1
    }

    /// What the last frame drawn read (`psanim_frame_reads`): JSON, empty
    /// when the last render drew nothing.
    func frameReads() -> String {
        guard let h = handle, let p = psanim_frame_reads(h) else { return "" }
        return String(cString: p)
    }

    /// The sounds the last frame drawn made (`psanim_sounds`), a JSON
    /// array; `[]` when it made none.
    func sounds() -> String {
        guard let h = handle, let p = psanim_sounds(h) else { return "[]" }
        return String(cString: p)
    }

    /// A built-in voice's samples at `rate` (`psanim_voice`): any thread,
    /// no handle. `opts` is a JSON object of its options.
    static func voice(_ name: String, _ opts: String, rate: Double) -> Result<[Float], SoundOut.SoundError> {
        if name.contains("\0") || opts.contains("\0") { return .failure(.init("a NUL in the sound's name")) }
        var len = 0
        guard let p = psanim_voice(name, opts, UInt32(rate.rounded()), &len) else {
            let why = psanim_voice_error().map { String(cString: $0) } ?? ""
            return .failure(.init(why.isEmpty ? "no such voice" : why))
        }
        defer { psanim_voice_free(p, len) }
        return .success(Array(UnsafeBufferPointer(start: p, count: len)))
    }

    func render(at t: Double) throws -> Frame {
        guard let h = handle else { throw MovieError(kind: "closed", message: "the movie is closed") }
        if psanim_render(h, t) != 0 { throw lastError() }
        let w = Int(psanim_width(h)), ht = Int(psanim_height(h))
        var len = 0
        guard let p = psanim_pixels(h, &len), len == w * ht * 4 else {
            throw MovieError(kind: "pixels", message: "no pixels after a render")
        }
        return Frame(width: w, height: ht, pixels: Data(bytes: p, count: len))
    }

    static var catalogNames: [String] {
        String(cString: psanim_catalog_names()).split(separator: "\n").map(String.init)
    }
}
