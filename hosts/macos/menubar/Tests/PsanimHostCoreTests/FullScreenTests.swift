// A widget full screen (issue #309): the render size and the frame budget.
import CoreGraphics
import Testing
@testable import PsanimHostCore

private func size(_ w: CGFloat, _ h: CGFloat, scale: CGFloat = 1, aspect: CGFloat? = 2, step: Int = 0, native: Bool = false)
    -> (Int, Int)
{
    let r = FullScreenGeometry.renderSize(screen: CGSize(width: w, height: h), scale: scale, aspect: aspect, step: step, native: native)
    return (r.width, r.height)
}

@Test func fullScreenFitsTheShapeLetterboxed() {
    // A 2:1 movie on a 3440x1440 display: the height limits it.
    #expect(size(3440, 1440) == (2880, 1440))
    // On a 16:10 display at scale 2 (1512x982 points): the width limits it,
    // 3024x1512 pixels, over the pixel limit, so a little smaller.
    let (w, h) = size(1512, 982, scale: 2)
    #expect(w <= 3024 && h <= 1512)
    #expect(abs(CGFloat(w) / CGFloat(h) - 2) < 0.01)
    #expect(CGFloat(w * h) <= FullScreenGeometry.maxPixelCount)
    // A small screen is rendered at its size.
    #expect(size(1280, 800) == (1280, 640))
    // A tall movie on a wide screen.
    #expect(size(1920, 1080, aspect: 0.5) == (540, 1080))
}

@Test func fullScreenWithoutTheShapeUsesTheScreens() {
    #expect(size(1280, 800, aspect: nil) == (1280, 800))
}

@Test func fullScreenKeepsWithinThePixelLimits() {
    // A 5K display at scale 2 (2560x1440 points, 5120x2880 pixels).
    let (w, h) = size(2560, 1440, scale: 2)
    #expect(CGFloat(w * h) <= FullScreenGeometry.maxPixelCount)
    #expect(w <= 4096 && h <= 4096)
    // Native: the whole size, but never past 4096 a side.
    #expect(size(2560, 1440, scale: 2, native: true) == (4096, 2048))
    #expect(size(3440, 1440, native: true) == (2880, 1440))
}

@Test func fullScreenStepsDownToAFloor() {
    #expect(size(3440, 1440, step: 1) == (2160, 1080))
    #expect(size(3440, 1440, step: 2) == (1620, 810))
    // The floor: 360 pixels on the short side.
    #expect(size(3440, 1440, step: 20) == (720, 360))
    #expect(FullScreenGeometry.canStep(screen: CGSize(width: 3440, height: 1440), scale: 1, aspect: 2, step: 0))
    #expect(!FullScreenGeometry.canStep(screen: CGSize(width: 3440, height: 1440), scale: 1, aspect: 2, step: 20))
    // Native never steps.
    #expect(size(3440, 1440, step: 3, native: true) == (2880, 1440))
    // A screen already under the floor is not stepped.
    #expect(size(600, 300, step: 2) == (600, 300))
}

@Test func frameBudgetStepsOnASlowMedian() {
    var b = FrameBudget(fps: 30, window: 5, warmup: 0)
    #expect(b.budgetMs == 25)
    func notes(_ ms: [Double]) -> [Bool] { ms.map { b.note($0) } }
    // Fast frames, with one slow one, never step.
    #expect(notes([3, 4, 90, 3, 5, 4, 3]) == Array(repeating: false, count: 7))
    // A slow median steps as soon as most of the window is slow (the last
    // five are 3, 5, 4, 3 then 40, 40, 40), then the record starts over.
    #expect(notes([40, 40, 40]) == [false, false, true])
    #expect(notes([40, 40, 40, 40, 40]) == [false, false, false, false, true])
    // A new size forgets the times.
    #expect(notes([40, 40, 40, 40]) == [false, false, false, false])
    b.reset()
    #expect(notes([40, 40, 40, 40]) == [false, false, false, false])
}

@Test func frameBudgetSkipsTheFirstFramesOfASize() {
    var b = FrameBudget(fps: 30, window: 3, warmup: 2)
    func notes(_ ms: [Double]) -> [Bool] { ms.map { b.note($0) } }
    // Two slow frames are the warm-up; the next three are fast.
    #expect(notes([200, 200, 5, 5, 5]) == [false, false, false, false, false])
    // Two slow frames make the median of three slow; after the step the
    // warm-up starts again.
    #expect(notes([40, 40]) == [false, true])
    #expect(notes([90, 90, 5, 5, 5]) == Array(repeating: false, count: 5))
    // A lower frame rate has a larger budget.
    #expect(FrameBudget(fps: 15).budgetMs == 50)
}

// #352: the screen's shape as `Aspect`, and a movie laid out to it (its
// canvas rounded to whole units, 180 on the short side, as pkaudio's
// `vizsize` does) rendered at the screen's whole shape, with no bar.
private func vizAspect(_ param: String) -> CGFloat {
    let a = CGFloat(Double(param)!)
    let w = a >= 1 ? (180 * a).rounded() : 180
    let h = a >= 1 ? 180 : (180 / a).rounded()
    return w / h
}

@Test func fullScreenPassesTheScreensShape() {
    #expect(FullScreenGeometry.aspectParam(screen: CGSize(width: 1920, height: 1080)) == "1.777778")
    #expect(FullScreenGeometry.aspectParam(screen: CGSize(width: 1440, height: 900)) == "1.600000")
    #expect(FullScreenGeometry.aspectParam(screen: CGSize(width: 3440, height: 1440)) == "2.388889")
    #expect(FullScreenGeometry.aspectParam(screen: CGSize(width: 1080, height: 1920)) == "0.562500")
}

@Test func fullScreenFillsWithAMovieOfTheScreensShape() {
    for (w, h, scale) in [(1920.0, 1080.0, 1.0), (1440, 900, 2), (1512, 982, 2), (3440, 1440, 1), (1080, 1920, 1),
                          (2560, 1440, 2), (1280, 800, 1)] as [(CGFloat, CGFloat, CGFloat)]
    {
        let screen = CGSize(width: w, height: h)
        let a = vizAspect(FullScreenGeometry.aspectParam(screen: screen))
        #expect(FullScreenGeometry.fills(aspect: a, screen: screen), "\(w)x\(h)")
        let (rw, rh) = size(w, h, scale: scale, aspect: a)
        // The screen's shape to the pixel (the rest is the pixel limit).
        let px = CGSize(width: w * scale, height: h * scale)
        #expect(abs(CGFloat(rw) / CGFloat(rh) - px.width / px.height) < 0.002, "\(w)x\(h)@\(scale): \(rw)x\(rh)")
        #expect(CGFloat(rw * rh) <= FullScreenGeometry.maxPixelCount)
    }
    // Small enough for the pixel limit: the whole screen.
    #expect(size(1920, 1080, aspect: vizAspect("1.777778")) == (1920, 1080))
    #expect(size(1280, 800, aspect: vizAspect("1.600000")) == (1280, 800))
    // A movie that keeps its own 2:1 is still letterboxed.
    #expect(!FullScreenGeometry.fills(aspect: 2, screen: CGSize(width: 1920, height: 1080)))
    #expect(size(1920, 1080, aspect: 2) == (1920, 960))
}
