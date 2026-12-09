// A widget with a recorded signal runs: its clock only goes forward.
// hosts/macos/README.md says why, after the `system` metrics table.
import Foundation

/// The time mode for a widget given the one its config asks for. A
/// recorded signal is stamped with the movie time it came at; in `hold`
/// the movie's time stops at its end, so every later reading would share
/// one time, and in `loop` each wrap would go back and start every track
/// afresh. So such a widget runs. Asking for `loop` or `hold` anyway
/// gives a note to print; leaving `time` out just runs. A `file` feed
/// stamps its events with the widget's clock, so it counts as recorded. `"record": false`
/// on every feed (a `system` feed records by default) is the way out.
public func timeMode(asked: TimeMode?, recorded: Bool, widget: String) -> (mode: TimeMode?, note: String?) {
    guard recorded, asked != .run else { return (asked, nil) }
    guard let asked else { return (.run, nil) }
    return (.run, "widget \(widget): \"time\": \"\(asked.rawValue)\" becomes \"run\", since it records a signal or has a file feed (\"record\": false on a feed keeps it from recording)")
}
