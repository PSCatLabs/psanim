// Pixels to CoreGraphics: the library's premultiplied RGBA straight into
// a CGImage, a template version for the menu bar, the error glyph, and
// PNG files for --render-once.
import CoreGraphics
import Accelerate
import Foundation
import ImageIO
import UniformTypeIdentifiers

enum Images {
    static let rgb = CGColorSpace(name: CGColorSpace.sRGB)!
    /// Premultiplied RGBA, bytes in that order (what psanim-ffi writes
    /// with `premultiplied = 1`).
    static let rgbaInfo = CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue)
        .union(.byteOrder32Big)

    static func image(_ f: Frame) -> CGImage? {
        image(width: f.width, height: f.height, pixels: f.pixels)
    }

    /// CoreGraphics' native order, premultiplied BGRA (alpha first,
    /// little-endian), which Core Animation takes without converting: for
    /// the full-screen window, where converting 16 MB a frame on the main
    /// thread cost about 5 ms (issue #309).
    static let bgraInfo = CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue)
        .union(.byteOrder32Little)

    static func nativeImage(_ f: Frame) -> CGImage? {
        var out = Data(count: f.pixels.count)
        let ok = f.pixels.withUnsafeBytes { (src: UnsafeRawBufferPointer) -> Bool in
            out.withUnsafeMutableBytes { (dst: UnsafeMutableRawBufferPointer) -> Bool in
                var s = vImage_Buffer(data: UnsafeMutableRawPointer(mutating: src.baseAddress), height: vImagePixelCount(f.height),
                                      width: vImagePixelCount(f.width), rowBytes: f.width * 4)
                var d = vImage_Buffer(data: dst.baseAddress, height: vImagePixelCount(f.height),
                                      width: vImagePixelCount(f.width), rowBytes: f.width * 4)
                // RGBA bytes to BGRA bytes.
                let map: [UInt8] = [2, 1, 0, 3]
                return vImagePermuteChannels_ARGB8888(&s, &d, map, vImage_Flags(kvImageNoFlags)) == kvImageNoError
            }
        }
        guard ok, let provider = CGDataProvider(data: out as CFData) else { return nil }
        return CGImage(
            width: f.width, height: f.height, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: f.width * 4, space: rgb, bitmapInfo: bgraInfo, provider: provider,
            decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    static func image(width: Int, height: Int, pixels: Data) -> CGImage? {
        guard let provider = CGDataProvider(data: pixels as CFData) else { return nil }
        return CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: width * 4, space: rgb, bitmapInfo: rgbaInfo, provider: provider,
            decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    /// A template image for the menu bar: brightness becomes opacity, so a
    /// lit digit and a faint unlit segment stay apart when macOS tints
    /// them. The brightest pixel becomes opaque and the rest follow the
    /// square of their brightness against it, which keeps a dim segment
    /// (a sixth of the ink's brightness) at a few percent. With
    /// premultiplied pixels the luminance already includes the alpha.
    static func templatePixels(_ f: Frame) -> Data {
        var out = Data(count: f.pixels.count)
        f.pixels.withUnsafeBytes { (src: UnsafeRawBufferPointer) in
            var maxLum = 1.0
            var i = 0
            while i < src.count {
                maxLum = max(maxLum, 0.2126 * Double(src[i]) + 0.7152 * Double(src[i + 1]) + 0.0722 * Double(src[i + 2]))
                i += 4
            }
            out.withUnsafeMutableBytes { (dst: UnsafeMutableRawBufferPointer) in
                var i = 0
                while i < src.count {
                    let lum = 0.2126 * Double(src[i]) + 0.7152 * Double(src[i + 1]) + 0.0722 * Double(src[i + 2])
                    let a = lum / maxLum
                    dst[i] = 0
                    dst[i + 1] = 0
                    dst[i + 2] = 0
                    dst[i + 3] = UInt8(max(0, min(255, (a * a * 255).rounded())))
                    i += 4
                }
            }
        }
        return out
    }

    /// The error state: a red rounded square with a white "!", drawn with
    /// shapes only (no fonts), `height` pixels high.
    static func errorImage(height: Int) -> CGImage? {
        let h = max(8, height), w = h
        guard let ctx = CGContext(
            data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
            space: rgb, bitmapInfo: rgbaInfo.rawValue)
        else { return nil }
        let s = CGFloat(h)
        let inset = s * 0.12
        let box = CGRect(x: inset, y: inset, width: s - 2 * inset, height: s - 2 * inset)
        ctx.setFillColor(CGColor(srgbRed: 0.86, green: 0.2, blue: 0.18, alpha: 1))
        ctx.addPath(CGPath(roundedRect: box, cornerWidth: s * 0.18, cornerHeight: s * 0.18, transform: nil))
        ctx.fillPath()
        ctx.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
        let barW = s * 0.13
        ctx.addPath(CGPath(
            roundedRect: CGRect(x: (s - barW) / 2, y: s * 0.40, width: barW, height: s * 0.36),
            cornerWidth: barW / 2, cornerHeight: barW / 2, transform: nil))
        ctx.fillPath()
        ctx.fillEllipse(in: CGRect(x: (s - barW) / 2, y: s * 0.22, width: barW, height: barW))
        return ctx.makeImage()
    }

    /// `img` over a solid colour; for a template image, tinted the way the
    /// menu bar tints it (black on a light bar, white on a dark one).
    static func composite(_ img: CGImage, over bg: (Double, Double, Double), template: Bool) -> CGImage? {
        let w = img.width, h = img.height
        guard let ctx = CGContext(
            data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
            space: rgb, bitmapInfo: rgbaInfo.rawValue)
        else { return nil }
        let rect = CGRect(x: 0, y: 0, width: w, height: h)
        ctx.setFillColor(CGColor(srgbRed: bg.0, green: bg.1, blue: bg.2, alpha: 1))
        ctx.fill(rect)
        if template {
            let dark = (bg.0 + bg.1 + bg.2) / 3 < 0.5
            ctx.saveGState()
            ctx.clip(to: rect, mask: alphaMask(img) ?? img)
            ctx.setFillColor(dark ? CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.9)
                : CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.85))
            ctx.fill(rect)
            ctx.restoreGState()
        } else {
            ctx.draw(img, in: rect)
        }
        return ctx.makeImage()
    }

    /// The image's alpha as a grey mask (for clipping).
    private static func alphaMask(_ img: CGImage) -> CGImage? {
        let w = img.width, h = img.height
        guard let ctx = CGContext(
            data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w,
            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue)
        else { return nil }
        ctx.draw(img, in: CGRect(x: 0, y: 0, width: w, height: h))
        guard let data = ctx.data else { return nil }
        let bytes = Data(bytes: data, count: w * h)
        guard let provider = CGDataProvider(data: bytes as CFData) else { return nil }
        // A grey image, not an image mask: clip(to:mask:) reads its samples
        // as coverage (white paints).
        return CGImage(
            width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 8, bytesPerRow: w,
            space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue),
            provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    static func writePNG(_ img: CGImage, to url: URL) throws {
        guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
            throw MovieError(kind: "io", message: "cannot write \(url.path)")
        }
        CGImageDestinationAddImage(dest, img, nil)
        if !CGImageDestinationFinalize(dest) {
            throw MovieError(kind: "io", message: "cannot write \(url.path)")
        }
    }
}
