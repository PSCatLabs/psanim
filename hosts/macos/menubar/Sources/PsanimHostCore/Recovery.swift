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
    /// Stop: keep showing the error. Each `timeout` leaves an abandoned
    /// worker thread running, and the library allows 64 across the
    /// process, so a widget that keeps timing out would starve the others.
    case giveUp
}

/// Consecutive `timeout` errors after which a surface stops reloading.
public let maxTimeoutsInARow = 3

/// Abandoned threads still running (psanim_stuck_threads) at or above
/// which a reload waits the longest delay, to leave room for the others.
public let stuckThreadsCaution = 16

/// The delay grows with each failure in a row: 2, 4, 8 ... up to 60 s.
public func backoff(_ failuresInARow: Int) -> Double {
    min(60, 2 * pow2(max(0, failuresInARow - 1)))
}

private func pow2(_ n: Int) -> Double {
    n >= 6 ? 64 : Double(1 << n)
}

/// `loaded`: whether the failed call was a frame on a loaded movie.
/// `timeoutsInARow` counts this failure if it is a `timeout`.
public func recovery(kind: String, loaded: Bool, poisoned: Bool, failuresInARow: Int,
                     timeoutsInARow: Int = 0, stuckThreads: Int = 0) -> Recovery {
    if timeoutsInARow >= maxTimeoutsInARow { return .giveUp }
    var wait = backoff(failuresInARow)
    let reload = !loaded || poisoned || kind == "timeout" || kind == "panic"
    if reload {
        if stuckThreads >= stuckThreadsCaution { wait = 60 }
        return .reload(after: wait)
    }
    return kind == "busy" ? .retryFrame(after: min(wait, 5)) : .retryFrame(after: wait)
}
