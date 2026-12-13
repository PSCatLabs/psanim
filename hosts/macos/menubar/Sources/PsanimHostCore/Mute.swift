// "Mute Sound" remembered across launches (#580): the widgets whose sound
// the user muted, by name, in `sound-muted.json` beside the desktop
// widgets' positions file (so `--positions` moves it too). Written as
// the positions are: read again, merged and replaced holding a lock, so
// two hosts muting different widgets keep both.
import Foundation

public struct MuteStore: Equatable {
    public let url: URL
    public private(set) var muted: Set<String>

    public init(url: URL, muted: Set<String> = []) {
        self.url = url
        self.muted = muted
    }

    struct File: Codable {
        var version: Int
        var muted: [String]
    }

    /// The file beside a positions file.
    public static func beside(_ positions: URL) -> URL {
        positions.deletingLastPathComponent().appendingPathComponent("sound-muted.json")
    }

    public var lockURL: URL { url.appendingPathExtension("lock") }

    /// Where an unreadable file is kept before it is overwritten.
    public var backupURL: URL { url.appendingPathExtension("bak") }

    /// The names in the file; `problem` when it exists and cannot be read.
    static func read(_ url: URL) -> (muted: Set<String>, problem: String?) {
        guard let data = try? Data(contentsOf: url) else { return ([], nil) }
        do {
            return (Set(try JSONDecoder().decode(File.self, from: data).muted), nil)
        } catch {
            return ([], "cannot read \(url.path) (\(error)); no widget starts muted")
        }
    }

    /// The store at `url`; `problem` says why an existing file was not read.
    public static func load(_ url: URL) -> (store: MuteStore, problem: String?) {
        let r = read(url)
        return (MuteStore(url: url, muted: r.muted), r.problem)
    }

    public func isMuted(_ name: String) -> Bool { muted.contains(name) }

    /// Mute or unmute one widget and write it: the file is read again and
    /// only this name changed, holding the lock. A file that could not be
    /// read is copied to `backupURL` first. Returns the problem reading it.
    @discardableResult
    public mutating func set(_ name: String, muted on: Bool) throws -> String? {
        let (merged, problem) = try PositionStore.withLock(lockURL) { () throws -> (Set<String>, String?) in
            let r = Self.read(url)
            if r.problem != nil {
                try? FileManager.default.removeItem(at: backupURL)
                try FileManager.default.copyItem(at: url, to: backupURL)
            }
            var merged = r.muted
            if on { merged.insert(name) } else { merged.remove(name) }
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            let enc = JSONEncoder()
            enc.outputFormatting = [.prettyPrinted, .sortedKeys]
            try enc.encode(File(version: 1, muted: merged.sorted())).write(to: url, options: .atomic)
            return (merged, r.problem)
        }
        muted = merged
        return problem
    }
}
