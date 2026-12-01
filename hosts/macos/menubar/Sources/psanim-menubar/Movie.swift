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

    deinit { close() }

    func close() {
        if let h = handle { psanim_close(h) }
        handle = nil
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
    /// pixels high, with a wall-clock budget per call.
    func load(entry: String?, source: String?, params: [String: String], height: Int, timeoutMs: Double) throws -> MovieMeta {
        guard let h = handle else { throw MovieError(kind: "closed", message: "the movie is closed") }
        for (k, v) in params.sorted(by: { $0.key < $1.key }) {
            _ = psanim_param(h, k, v)
        }
        var o = psanim_options()
        o.height = UInt32(max(1, height))
        o.timeout_ms = timeoutMs
        o.premultiplied = 1
        let status: Int32
        if let entry {
            status = psanim_load_entry(h, entry, &o)
        } else {
            status = psanim_load(h, source ?? "", &o)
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
                loop: (m["loop"] as? Bool) ?? false, pure: (m["mode"] as? String ?? "pure") == "pure"),
            pixelWidth: Int(num("pixel_width")), pixelHeight: Int(num("pixel_height")),
            title: m["title"] as? String ?? "")
    }

    func setSignal(_ name: String, _ value: Double) {
        if let h = handle { _ = psanim_set_signal(h, name, value) }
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
