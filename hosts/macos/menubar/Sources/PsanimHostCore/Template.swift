// A menu-bar frame as a template image: which opacity each pixel gets.
// macOS tints the result black or white to suit the bar.
import Foundation

/// How a template image's opacity follows the brightness drawn
/// (`menubar.brightness` in the config).
public enum TemplateBrightness: String, Decodable, Sendable {
    /// Each frame against its own brightest pixel, squared: any ink colour
    /// fills the bar's tint, and a faint unlit segment stays faint. A frame
    /// drawn dimmer as a whole looks the same, so loudness does not show.
    case normalized
    /// The brightness as drawn: white is opaque, a pixel at 40% is 40%
    /// opaque in every frame. For a widget drawn in white that means
    /// something by how bright it is, such as a visualizer (#607).
    case drawn
}

public enum Template {
    /// Premultiplied RGBA pixels as black with an opacity. The luminance of
    /// a premultiplied pixel already includes its alpha.
    public static func pixels(_ pixels: Data, _ brightness: TemplateBrightness) -> Data {
        var out = Data(count: pixels.count)
        pixels.withUnsafeBytes { (src: UnsafeRawBufferPointer) in
            func luminance(_ i: Int) -> Double {
                0.2126 * Double(src[i]) + 0.7152 * Double(src[i + 1]) + 0.0722 * Double(src[i + 2])
            }
            let last = src.count - src.count % 4
            var brightest = 1.0
            if brightness == .normalized {
                for i in stride(from: 0, to: last, by: 4) { brightest = max(brightest, luminance(i)) }
            }
            out.withUnsafeMutableBytes { (dst: UnsafeMutableRawBufferPointer) in
                // The colour bytes stay 0, as `Data(count:)` made them.
                for i in stride(from: 0, to: last, by: 4) {
                    let opacity: Double
                    switch brightness {
                    case .normalized:
                        let a = luminance(i) / brightest
                        opacity = a * a * 255
                    case .drawn:
                        opacity = luminance(i)
                    }
                    dst[i + 3] = UInt8(max(0, min(255, opacity.rounded())))
                }
            }
        }
        return out
    }
}
