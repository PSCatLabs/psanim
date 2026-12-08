// A widget full screen (issue #309): the size it is rendered at, and the
// rule that lowers that size when frames take too long.
import CoreGraphics
import Foundation

public enum FullScreenGeometry {
    /// The most pixels a full-screen frame starts at: 2880 by 1440, the
    /// fitted size of a 2:1 visualizer on a 3440 by 1440 display, about the
    /// same as on a 14-inch Retina laptop (3024 by 1512). A 5K or 6K display
    /// starts here too and is scaled up by the window.
    public static let maxPixelCount: CGFloat = 2880 * 1440
    /// Each step down multiplies both sides by this (about half the pixels).
    public static let stepFactor: CGFloat = 0.75
    /// No step goes below this height in pixels (or this width, for a
    /// movie taller than wide): four times the 360 by 180 panel's pixels.
    public static let minSide: CGFloat = 360

    /// How near a movie's shape must be to the screen's to be stretched to
    /// it instead of letterboxed (#352): a visualizer laid out to the
    /// screen's shape (`Aspect`) rounds its canvas to whole units, so its
    /// shape is a hair off the screen's (at most half a unit in 180).
    public static let fillTolerance: CGFloat = 0.01

    /// The `Aspect` parameter the full-screen window passes (#352): the
    /// screen's width over its height. A program that declares
    /// `/Aspect 2 param` lays itself out to it; one that does not ignores it.
    public static func aspectParam(screen: CGSize) -> String {
        let a = screen.height > 0 ? screen.width / screen.height : 2
        return String(format: "%.6f", locale: Locale(identifier: "en_US_POSIX"), Double(a))
    }

    /// Whether a movie of `aspect` is the screen's shape, near enough to be
    /// stretched to fill it (within `fillTolerance`): no bar a pixel or two
    /// wide along one edge.
    public static func fills(aspect: CGFloat?, screen: CGSize) -> Bool {
        guard let a = aspect, a > 0, screen.width > 0, screen.height > 0 else { return false }
        let s = screen.width / screen.height
        return abs(a - s) / s <= fillTolerance
    }

    /// The pixel size to render at, for a window of `screen` points at
    /// `scale`: the movie's shape fitted inside (letterboxed; the screen's
    /// own shape when the movie's is that within `fillTolerance`), at most
    /// `maxPixelCount` pixels and the library's 4096 a side, then made
    /// smaller by `stepFactor` per `step`, never below `minSide` on the
    /// short side (unless the fitted size itself is smaller). `native`
    /// skips the pixel-count limit and the steps (diagnostics). Without
    /// the shape yet, the screen's own shape stands in for it.
    public static func renderSize(screen: CGSize, scale: CGFloat, aspect: CGFloat?, step: Int = 0, native: Bool = false)
        -> (width: Int, height: Int)
    {
        let px = CGSize(width: max(1, screen.width * scale), height: max(1, screen.height * scale))
        let a = fills(aspect: aspect, screen: px) ? px.width / px.height
            : (aspect.map { $0 > 0 ? $0 : nil } ?? nil) ?? px.width / px.height
        var size = DesktopGeometry.fit(a, in: CGRect(origin: .zero, size: px)).size
        var k: CGFloat = 1
        if !native {
            let count = size.width * size.height
            if count > maxPixelCount { k = (maxPixelCount / count).squareRoot() }
            let short = min(size.width, size.height) * k
            if short > minSide {
                k *= max(pow(stepFactor, CGFloat(max(0, step))), minSide / short)
            }
        }
        let side = DesktopGeometry.maxPixels
        k = min(k, side / size.width, side / size.height)
        size = CGSize(width: size.width * k, height: size.height * k)
        return (Int(max(1, size.width.rounded(.down))), Int(max(1, size.height.rounded(.down))))
    }

    /// Whether a further step would make the picture any smaller.
    public static func canStep(screen: CGSize, scale: CGFloat, aspect: CGFloat?, step: Int) -> Bool {
        let a = renderSize(screen: screen, scale: scale, aspect: aspect, step: step)
        let b = renderSize(screen: screen, scale: scale, aspect: aspect, step: step + 1)
        return b.width < a.width || b.height < a.height
    }
}

/// Decides when a full-screen surface's frames take too long for its frame
/// rate: the median render time of the last `window` frames drawn at one
/// size is over `budgetMs`. The first `warmup` frames after a new size are
/// not counted (the first frames of a newly opened movie are slower). The
/// sizes only go down, so a busy moment does not make the picture hunt
/// between sizes.
public struct FrameBudget {
    public let budgetMs: Double
    public let window: Int
    public let warmup: Int
    private var times: [Double] = []
    private var skipped = 0

    /// `fps`: the frames a second the surface draws at most; the budget is
    /// three quarters of a frame, leaving room for the hand-over.
    public init(fps: Double, window: Int = 30, warmup: Int = 10) {
        budgetMs = 750 / max(1, fps)
        self.window = window
        self.warmup = warmup
    }

    /// One frame drawn, in milliseconds of rendering. True when the last
    /// `window` frames' median is over the budget (the record then starts
    /// again, for the next size).
    public mutating func note(_ ms: Double) -> Bool {
        if skipped < warmup {
            skipped += 1
            return false
        }
        times.append(ms)
        if times.count > window { times.removeFirst(times.count - window) }
        guard times.count == window else { return false }
        let sorted = times.sorted()
        let median = window % 2 == 1 ? sorted[window / 2] : (sorted[window / 2 - 1] + sorted[window / 2]) / 2
        guard median > budgetMs else { return false }
        reset()
        return true
    }

    /// A new size or a new movie: forget the times, and warm up again.
    public mutating func reset() {
        times = []
        skipped = 0
    }
}
