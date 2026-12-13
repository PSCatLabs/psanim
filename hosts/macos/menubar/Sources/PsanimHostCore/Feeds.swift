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
/// the web element sets. Wall-clock time from the calendar's components,
/// not time elapsed since midnight, so it is right on a day with a
/// daylight-saving change (noon is 43,200 either way).
public func secondsSinceMidnight(_ date: Date = Date(), calendar: Calendar = .current) -> Double {
    let c = calendar.dateComponents([.hour, .minute, .second, .nanosecond], from: date)
    let whole = (c.hour ?? 0) * 3600 + (c.minute ?? 0) * 60 + (c.second ?? 0)
    return Double(whole) + Double(c.nanosecond ?? 0) / 1e9
}

/// Local seconds since Monday 00:00, with the fraction: the `weektime`
/// signal the web elements set, what `weektime` reads outside a playlist
/// and in a playlist's scenes with `/Clock /signal`. Monday is day 0, as
/// psanim counts, whatever the calendar's first weekday; the time of day
/// is `secondsSinceMidnight`'s, so it is wall-clock time on a day with a
/// daylight-saving change too.
public func secondsSinceMonday(_ date: Date = Date(), calendar: Calendar = .current) -> Double {
    // `.weekday` is 1 for Sunday in the Gregorian calendar, whatever `firstWeekday` is.
    let weekday = calendar.component(.weekday, from: date)
    return Double((weekday + 5) % 7) * 86400 + secondsSinceMidnight(date, calendar: calendar)
}

/// The signals for one frame: the feeds' values, then the wall clock, read
/// from one `date`: `clock` (and any other name a clock feed was given),
/// and `weektime`, unless the widget declares a signal named `weektime`
/// (`declared`: its config's signal names), as on the web, where a page's
/// own `weektime` wins. Decided from the config, not the values: a feed
/// with no value yet, or a recorded one (not in `feeds`), still owns it.
public func frameSignals(_ feeds: [String: Double], clockNames: [String], declared: [String] = [],
                         date: Date = Date(), calendar: Calendar = .current) -> [(String, Double)] {
    let clock = secondsSinceMidnight(date, calendar: calendar)
    var out = feeds.sorted { $0.key < $1.key }.map { ($0.key, $0.value) }
    out.append(("clock", clock))
    if feeds["weektime"] == nil, !declared.contains("weektime"), !clockNames.contains("weektime") {
        out.append(("weektime", secondsSinceMonday(date, calendar: calendar)))
    }
    for n in clockNames where n != "clock" { out.append((n, clock)) }
    return out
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

    /// The most of a command's output, or an HTTP body, that is kept.
    public static let outputCap = 16 * 1024
    public static let bodyCap = 1024 * 1024

    /// Run `/bin/sh -c command` in a process group of its own; its
    /// standard output (at most `outputCap` bytes), or an error for a
    /// non-zero exit or a run past `timeout`. Past it the whole group is
    /// killed (TERM, then KILL half a second later), so a pipeline's other
    /// processes go too, and the pipes are closed. No thread is started:
    /// this thread polls the pipes and the process.
    public static func runCommand(_ command: String, cwd: String?, timeout: Double) -> Result<String, FeedError> {
        if command.contains("\0") || (cwd?.contains("\0") ?? false) {
            return .failure(FeedError("the command contains a NUL byte"))
        }
        var outFds: [Int32] = [-1, -1], errFds: [Int32] = [-1, -1]
        guard pipe(&outFds) == 0 else { return .failure(FeedError("pipe: \(String(cString: strerror(errno)))")) }
        guard pipe(&errFds) == 0 else {
            close(outFds[0]); close(outFds[1])
            return .failure(FeedError("pipe: \(String(cString: strerror(errno)))"))
        }
        var actions: posix_spawn_file_actions_t?
        posix_spawn_file_actions_init(&actions)
        defer { posix_spawn_file_actions_destroy(&actions) }
        posix_spawn_file_actions_addopen(&actions, 0, "/dev/null", O_RDONLY, 0)
        posix_spawn_file_actions_adddup2(&actions, outFds[1], 1)
        posix_spawn_file_actions_adddup2(&actions, errFds[1], 2)
        if let cwd { posix_spawn_file_actions_addchdir_np(&actions, (cwd as NSString).expandingTildeInPath) }
        var attr: posix_spawnattr_t?
        posix_spawnattr_init(&attr)
        defer { posix_spawnattr_destroy(&attr) }
        // Its own process group (to kill it whole), no other descriptor of
        // ours inherited, and default signal handling.
        posix_spawnattr_setflags(&attr, Int16(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGDEF | POSIX_SPAWN_SETSIGMASK))
        posix_spawnattr_setpgroup(&attr, 0)
        var all = sigset_t(), none = sigset_t()
        sigfillset(&all)
        sigemptyset(&none)
        posix_spawnattr_setsigdefault(&attr, &all)
        posix_spawnattr_setsigmask(&attr, &none)

        var env = ProcessInfo.processInfo.environment
        env["PATH"] = commandPath()
        // Typed out: Swift 6.3 cannot infer these (CI's toolchain).
        let shellArgs: [String] = ["/bin/sh", "-c", command]
        let argv: [UnsafeMutablePointer<CChar>?] = shellArgs.map { strdup($0) } + [nil]
        let envp: [UnsafeMutablePointer<CChar>?] = env.map { strdup("\($0.key)=\($0.value)") } + [nil]
        defer {
            argv.forEach { free($0) }
            envp.forEach { free($0) }
        }
        var pid: pid_t = 0
        let rc = posix_spawn(&pid, "/bin/sh", &actions, &attr, argv, envp)
        close(outFds[1])
        close(errFds[1])
        guard rc == 0 else {
            close(outFds[0]); close(errFds[0])
            return .failure(FeedError("could not run the command: \(String(cString: strerror(rc)))"))
        }
        for fd in [outFds[0], errFds[0]] { _ = fcntl(fd, F_SETFL, fcntl(fd, F_GETFL) | O_NONBLOCK) }

        let deadline = Date().addingTimeInterval(timeout)
        var out = Data(), err = Data()
        var open = [outFds[0]: true, errFds[0]: true]
        var status: Int32 = 0
        var exited = false
        var timedOut = false
        var buf = [UInt8](repeating: 0, count: 4096)
        while true {
            let left = deadline.timeIntervalSinceNow
            if left <= 0 { timedOut = true; break }
            let wait = Int32(min(left, 0.05) * 1000) + 1
            var fds = open.filter(\.value).map { pollfd(fd: $0.key, events: Int16(POLLIN), revents: 0) }
            _ = poll(&fds, nfds_t(fds.count), wait)   // with no descriptors, a sleep
            for p in fds where p.revents != 0 {
                // At most one pipe buffer (64 KB) per pass, so a producer
                // that refills the pipe as fast as it is read cannot keep
                // this loop from reaching the deadline check above.
                var drained = 0
                while drained < 64 * 1024 {
                    let n = read(p.fd, &buf, buf.count)
                    if n > 0 { drained += n }
                    if n > 0 {
                        if p.fd == outFds[0] {
                            if out.count < outputCap { out.append(contentsOf: buf[0..<min(n, outputCap - out.count)]) }
                        } else if err.count < outputCap {
                            err.append(contentsOf: buf[0..<min(n, outputCap - err.count)])
                        }
                        continue   // drain past the cap, so the command never blocks on a full pipe
                    }
                    if n == 0 || (errno != EAGAIN && errno != EINTR) { open[p.fd] = false }
                    break
                }
            }
            if !exited, waitpid(pid, &status, WNOHANG) == pid { exited = true }
            if exited && !open.values.contains(true) { break }
        }
        if timedOut {
            kill(-pid, SIGTERM)
            let grace = Date().addingTimeInterval(0.5)
            while !exited && Date() < grace {
                if waitpid(pid, &status, WNOHANG) == pid { exited = true } else { usleep(10_000) }
            }
            kill(-pid, SIGKILL)   // the rest of the group, whatever the shell did
            if !exited { waitpid(pid, &status, 0) }
        }
        close(outFds[0])
        close(errFds[0])
        if timedOut {
            return .failure(FeedError("the command ran past \(formatNumber(timeout)) s and was stopped"))
        }
        let code = (status & 0x7f) == 0 ? (status >> 8) & 0xff : 128 + (status & 0x7f)
        if code != 0 {
            let msg = String(decoding: err, as: UTF8.self).split(separator: "\n").first.map(String.init) ?? ""
            return .failure(FeedError("the command exited \(code)\(msg.isEmpty ? "" : ": " + msg)"))
        }
        return .success(String(decoding: out, as: UTF8.self))
    }

    /// GET `url` (http or https only); the body (at most `bodyCap`
    /// bytes), or an error for a non-2xx answer or a request that takes
    /// longer than `timeout` in all. The request is cancelled then.
    public static func get(_ url: String, timeout: Double) -> Result<Data, FeedError> {
        guard let u = URL(string: url), let scheme = u.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            return .failure(FeedError("not an http or https URL: \(url)"))
        }
        var req = URLRequest(url: u, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: timeout)
        req.setValue("application/json", forHTTPHeaderField: "Accept")
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = timeout
        config.timeoutIntervalForResource = timeout   // total, not idle
        let fetch = CappedFetch(cap: bodyCap)
        let session = URLSession(configuration: config, delegate: fetch, delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        let task = session.dataTask(with: req)
        task.resume()
        if fetch.done.wait(timeout: .now() + timeout + 0.5) == .timedOut {
            task.cancel()
            return .failure(FeedError("no answer in \(formatNumber(timeout)) s"))
        }
        return fetch.result.get()
    }

    /// One poll of a command or HTTP feed. A clock feed reads the clock; a
    /// system feed is read by a `SystemGroup`, which keeps the reading before.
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
        case .system:
            return .failure(FeedError("a system feed is read by its group"))
        case .audio:
            return .failure(FeedError("an audio feed streams; it is not polled"))
        case .file:
            return .failure(FeedError("a file feed is tailed by its poller"))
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

/// Collects a body, cancelling past `cap` bytes.
final class CappedFetch: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    let cap: Int
    let done = DispatchSemaphore(value: 0)
    let result = Locked<Result<Data, FeedError>>(.failure(FeedError("no answer")))
    private var body = Data()   // touched on the session's delegate queue only
    private var status = 200
    private var tooBig = false

    init(cap: Int) { self.cap = cap }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        status = (response as? HTTPURLResponse)?.statusCode ?? 200
        completionHandler(.allow)
    }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        body.append(data)
        if body.count > cap {
            tooBig = true
            dataTask.cancel()
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if tooBig {
            result.set(.failure(FeedError("the answer is over \(cap / 1024) KB")))
        } else if let error {
            result.set(.failure(FeedError(error.localizedDescription)))
        } else if !(200..<300).contains(status) {
            result.set(.failure(FeedError("HTTP \(status)")))
        } else {
            result.set(.success(body))
        }
        done.signal()
    }
}
