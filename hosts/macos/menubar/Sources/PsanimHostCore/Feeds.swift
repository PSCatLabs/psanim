// Feeds: turning a command's output or an HTTP JSON answer into a signal
// value. Signals are numbers, so text goes through the feed's `map`.
import Foundation

public struct FeedError: Error, Equatable, CustomStringConvertible {
    public var message: String
    public init(_ message: String) { self.message = message }
    public var description: String { message }
}

/// The value of a feed's text: a number if it reads as one, else the
/// feed's map (exact, then ignoring case), else its default.
public func feedValue(_ raw: String, map: [String: Double], otherwise: Double?) -> Result<Double, FeedError> {
    var text = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    if text.count >= 2, text.first == "\"", text.last == "\"" {
        text = String(text.dropFirst().dropLast())
    }
    if let v = map[text] { return .success(v) }
    if let v = Double(text), v.isFinite { return .success(v) }
    let lower = text.lowercased()
    if let v = map.first(where: { $0.key.lowercased() == lower })?.value { return .success(v) }
    switch lower {
    case "true": return .success(1)
    case "false": return .success(0)
    default: break
    }
    if let v = otherwise { return .success(v) }
    let shown = text.count > 60 ? String(text.prefix(60)) + "..." : text
    return .failure(FeedError("no number in \"\(shown)\" and the feed's map does not name it"))
}

/// The value at a key path (`a.b.0.c`) in parsed JSON; an empty path is the whole value.
public func jsonLookup(_ json: Any, path: String?) -> Any? {
    guard let path, !path.isEmpty else { return json }
    var cur: Any = json
    for key in path.split(separator: ".", omittingEmptySubsequences: false) {
        if let dict = cur as? [String: Any], let next = dict[String(key)] {
            cur = next
        } else if let arr = cur as? [Any], let i = Int(key), i >= 0, i < arr.count {
            cur = arr[i]
        } else {
            return nil
        }
    }
    return cur
}

/// The value of an HTTP feed's body: JSON, then the key path, then
/// numbers as they are and text through the map.
public func httpFeedValue(_ body: Data, path: String?, map: [String: Double], otherwise: Double?) -> Result<Double, FeedError> {
    let json: Any
    do {
        json = try JSONSerialization.jsonObject(with: body, options: [.fragmentsAllowed])
    } catch {
        return .failure(FeedError("the answer is not JSON"))
    }
    guard let v = jsonLookup(json, path: path) else {
        return .failure(FeedError("nothing at \(path ?? "") in the answer"))
    }
    if let n = v as? NSNumber {
        // JSON true/false arrive as NSNumber too; the map may name them.
        if CFGetTypeID(n) == CFBooleanGetTypeID() {
            return feedValue(n.boolValue ? "true" : "false", map: map, otherwise: otherwise)
        }
        return feedValue(n.stringValue, map: map, otherwise: otherwise)
    }
    if let s = v as? String { return feedValue(s, map: map, otherwise: otherwise) }
    if v is NSNull { return feedValue("null", map: map, otherwise: otherwise) }
    return .failure(FeedError("the value at \(path ?? "") is an object or array, not a number or text"))
}

/// Local seconds since midnight, with the fraction: the `clock` signal
/// the web element sets.
public func secondsSinceMidnight(_ date: Date = Date(), calendar: Calendar = .current) -> Double {
    let start = calendar.startOfDay(for: date)
    return date.timeIntervalSince(start)
}

/// Fetching a feed once. Blocking: call it off the main thread.
public enum FeedFetcher {
    /// The PATH a command sees: the user's, plus Homebrew's and the usual
    /// places, since an app started from Finder or Login Items gets a short one.
    public static func commandPath() -> String {
        let env = ProcessInfo.processInfo.environment["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin"
        var parts = env.split(separator: ":").map(String.init)
        for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"] where !parts.contains(extra) {
            parts.append(extra)
        }
        return parts.joined(separator: ":")
    }

    /// Run `/bin/sh -c command`; its trimmed standard output, or an error
    /// for a non-zero exit or a run past `timeout` (the process is killed).
    public static func runCommand(_ command: String, cwd: String?, timeout: Double) -> Result<String, FeedError> {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", command]
        var env = ProcessInfo.processInfo.environment
        env["PATH"] = commandPath()
        p.environment = env
        if let cwd { p.currentDirectoryURL = URL(fileURLWithPath: (cwd as NSString).expandingTildeInPath) }
        let out = Pipe(), err = Pipe()
        p.standardOutput = out
        p.standardError = err
        p.standardInput = FileHandle.nullDevice
        let done = DispatchSemaphore(value: 0)
        p.terminationHandler = { _ in done.signal() }
        do { try p.run() } catch {
            return .failure(FeedError("could not run the command: \(error.localizedDescription)"))
        }
        // Read both pipes while it runs, so a full pipe cannot block it.
        let outData = Locked(Data()), errData = Locked(Data())
        let readers = DispatchGroup()
        DispatchQueue.global().async(group: readers) { outData.set(out.fileHandleForReading.readDataToEndOfFile()) }
        DispatchQueue.global().async(group: readers) { errData.set(err.fileHandleForReading.readDataToEndOfFile()) }
        if done.wait(timeout: .now() + timeout) == .timedOut {
            p.terminate()
            if done.wait(timeout: .now() + 1) == .timedOut { kill(p.processIdentifier, SIGKILL) }
            _ = readers.wait(timeout: .now() + 1)
            return .failure(FeedError("the command ran past \(formatNumber(timeout)) s and was stopped"))
        }
        _ = readers.wait(timeout: .now() + 2)
        if p.terminationStatus != 0 {
            let msg = String(decoding: errData.get(), as: UTF8.self)
                .split(separator: "\n").first.map(String.init) ?? ""
            return .failure(FeedError("the command exited \(p.terminationStatus)\(msg.isEmpty ? "" : ": " + msg)"))
        }
        return .success(String(decoding: outData.get(), as: UTF8.self))
    }

    /// GET `url`; the body, or an error for a non-2xx answer or a timeout.
    public static func get(_ url: String, timeout: Double) -> Result<Data, FeedError> {
        guard let u = URL(string: url) else { return .failure(FeedError("not a URL: \(url)")) }
        var req = URLRequest(url: u, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: timeout)
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let result = Locked<Result<Data, FeedError>>(.failure(FeedError("no answer")))
        let done = DispatchSemaphore(value: 0)
        URLSession.shared.dataTask(with: req) { data, response, error in
            if let error {
                result.set(.failure(FeedError(error.localizedDescription)))
            } else if let http = response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
                result.set(.failure(FeedError("HTTP \(http.statusCode)")))
            } else {
                result.set(.success(data ?? Data()))
            }
            done.signal()
        }.resume()
        if done.wait(timeout: .now() + timeout + 1) == .timedOut {
            return .failure(FeedError("no answer in \(formatNumber(timeout)) s"))
        }
        return result.get()
    }

    /// One poll of a command or HTTP feed (not the clock).
    public static func fetch(_ feed: FeedConfig) -> Result<Double, FeedError> {
        switch feed.feed {
        case .clock:
            return .success(secondsSinceMidnight())
        case .command:
            return runCommand(feed.command ?? "", cwd: feed.cwd, timeout: feed.timeout)
                .flatMap { feedValue($0, map: feed.map, otherwise: feed.otherwise) }
        case .http:
            return get(feed.url ?? "", timeout: feed.timeout)
                .flatMap { httpFeedValue($0, path: feed.path, map: feed.map, otherwise: feed.otherwise) }
        }
    }
}

/// A value shared between a waiting thread and the callback that fills it.
final class Locked<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T
    init(_ value: T) { self.value = value }
    func set(_ v: T) { lock.lock(); value = v; lock.unlock() }
    func get() -> T { lock.lock(); defer { lock.unlock() }; return value }
}
