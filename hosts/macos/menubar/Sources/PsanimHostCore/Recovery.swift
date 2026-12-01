// What the host does after a failed call into the library. The error
// kinds are psanim-ffi's (crates/psanim-ffi/include/psanim.h, Budgets
// and Panics).

public enum Recovery: Equatable {
    /// The movie is gone or poisoned (`timeout`, `panic`) or never loaded:
    /// show the error, then load it again after the delay.
    case reload(after: Double)
    /// The movie still works (`limitexceeded`, `interrupt`, a PostScript
    /// error in one frame), or the process was at its thread limit
    /// (`busy`): show the error and try a frame again after the delay.
    case retryFrame(after: Double)
}

/// The delay grows with each failure in a row: 2, 4, 8 ... up to 60 s.
public func backoff(_ failuresInARow: Int) -> Double {
    min(60, 2 * pow2(max(0, failuresInARow - 1)))
}

private func pow2(_ n: Int) -> Double {
    n >= 6 ? 64 : Double(1 << n)
}

/// `loaded`: whether the failed call was a frame on a loaded movie.
public func recovery(kind: String, loaded: Bool, poisoned: Bool, failuresInARow: Int) -> Recovery {
    let wait = backoff(failuresInARow)
    if !loaded || poisoned { return .reload(after: wait) }
    switch kind {
    case "timeout", "panic": return .reload(after: wait)
    case "busy": return .retryFrame(after: min(wait, 5))
    default: return .retryFrame(after: wait)
    }
}
