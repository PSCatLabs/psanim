// A menu-bar picture shown in a layer over the status item's button
// instead of as the button's image (#273; template images #407).
//
// Each image set on the button costs AppKit a snapshot of the button for
// every replicant of the item: copies of it kept off screen, which look
// tied to the Spaces. On a Mac with ten Spaces that was 20 snapshots, 5 to
// 12 ms of CPU a picture. A
// layer's contents change is not a display of the button, so it does not
// update the replicants. They are brought up to date by marking the
// button for display (the snapshot draws the layer too), at most once a
// second; a picture that comes sooner is picked up by one pending
// refresh, so the last picture reaches them within about a second.
//
// The button keeps a blank image of the picture's size, so the item's
// length, the click area, the menu, the popover's anchor and the pointer
// geometry stay as they were.
//
// A template image has to be tinted as the button would tint it, so the
// button's own cell draws it: into the layer's contents for the screen,
// and again in each replicant's snapshot, whose appearance may be another.
// The button's blank image is then a template too. That was found by
// measuring, not in documentation: with a blank image that is not one,
// AppKit dims the snapshots it dims (half of them here) differently.
import AppKit
import QuartzCore

final class BarPicture {
    /// The layer's view: centred on the button, the picture's size in
    /// points, and transparent to clicks.
    private final class PictureView: NSView {
        var appearanceChanged: (() -> Void)?
        /// Draws the template picture; nil for one that is not a template.
        var drawTemplate: ((CGContext, CGRect) -> Void)?
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
        override func makeBackingLayer() -> CALayer { PictureLayer() }
        override func viewDidChangeEffectiveAppearance() { appearanceChanged?() }
    }

    /// What a snapshot of the button draws. The screen shows `contents`.
    private final class PictureLayer: CALayer {
        override func render(in ctx: CGContext) {
            if let draw = (delegate as? PictureView)?.drawTemplate { draw(ctx, bounds) } else { super.render(in: ctx) }
        }
    }

    /// The longest the replicants lag the picture, in seconds.
    static let replicantInterval = 1.0

    private weak var button: NSStatusBarButton?
    private var view: PictureView?
    private var size: CGSize?
    /// The template picture shown, and the appearance it was tinted for.
    private var template: (picture: CGImage, image: NSImage)?
    private var tintedFor: NSAppearance.Name?
    private var tintPending = false
    private var lastRefresh = -Double.infinity
    private var refreshPending = false

    init(button: NSStatusBarButton) {
        self.button = button
    }

    /// Show `img` at `size` points, tinted for the menu bar if it is a
    /// template. (A widget's pictures are all templates or none is.)
    func show(_ img: CGImage, size: CGSize, template isTemplate: Bool) {
        guard let button else { return }
        let v = view ?? makeView(in: button)
        if self.size != size || v.isHidden {
            self.size = size
            let blank = NSImage(size: size)
            blank.isTemplate = isTemplate
            button.image = blank
            v.removeConstraints(v.constraints)
            v.widthAnchor.constraint(equalToConstant: size.width).isActive = true
            v.heightAnchor.constraint(equalToConstant: size.height).isActive = true
            v.isHidden = false
        }
        if isTemplate {
            let image = NSImage(cgImage: img, size: size)
            image.isTemplate = true
            template = (img, image)
            v.drawTemplate = { [weak self] ctx, rect in self?.drawTemplate(in: ctx, rect) }
            tint()
        } else {
            setContents(img)
        }
        refreshReplicants()
    }

    private func setContents(_ img: CGImage?) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        view?.layer?.contents = img
        CATransaction.commit()
    }

    /// The template picture as the button's cell draws it, into `rect`.
    private func drawTemplate(in ctx: CGContext, _ rect: CGRect) {
        guard let button, let cell = button.cell as? NSButtonCell, let image = template?.image else { return }
        NSGraphicsContext.saveGraphicsState()
        ctx.saveGState()
        // The cell draws in the button's coordinates, y down.
        ctx.translateBy(x: 0, y: rect.minY + rect.maxY)
        ctx.scaleBy(x: 1, y: -1)
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        cell.drawImage(image, withFrame: rect, in: button)
        ctx.restoreGState()
        NSGraphicsContext.restoreGraphicsState()
    }

    /// Tint the template picture for the button's appearance now, at its
    /// own pixels, and show it.
    private func tint() {
        guard let button, let size, let img = template?.picture,
              let ctx = CGContext(data: nil, width: img.width, height: img.height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
        ctx.scaleBy(x: CGFloat(img.width) / size.width, y: CGFloat(img.height) / size.height)
        tintedFor = button.effectiveAppearance.name
        button.effectiveAppearance.performAsCurrentDrawingAppearance {
            drawTemplate(in: ctx, CGRect(origin: .zero, size: size))
        }
        setContents(ctx.makeImage())
    }

    /// The menu bar went light or dark: a picture that stands still has to
    /// be tinted again. Every snapshot changes the appearance and puts it
    /// back, so look once those are over.
    private func appearanceChanged() {
        guard template != nil, !tintPending else { return }
        tintPending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            tintPending = false
            if template != nil, button?.effectiveAppearance.name != tintedFor { tint() }
        }
    }

    /// Back to the button's own image (the error glyph): the layer is
    /// cleared and hidden.
    func hide() {
        guard let v = view, !v.isHidden else { return }
        setContents(nil)
        template = nil
        v.isHidden = true
        size = nil
    }

    private func makeView(in button: NSStatusBarButton) -> PictureView {
        let v = PictureView()
        v.wantsLayer = true
        v.layer?.contentsGravity = .resize
        v.translatesAutoresizingMaskIntoConstraints = false
        button.addSubview(v)
        v.centerXAnchor.constraint(equalTo: button.centerXAnchor).isActive = true
        v.centerYAnchor.constraint(equalTo: button.centerYAnchor).isActive = true
        v.appearanceChanged = { [weak self] in self?.appearanceChanged() }
        view = v
        return v
    }

    /// Mark the button for display (which updates the replicants) now if
    /// the last time was over `replicantInterval` ago, else once that long
    /// after it, so the last picture reaches them too.
    private func refreshReplicants() {
        let now = CACurrentMediaTime()
        let wait = lastRefresh + Self.replicantInterval - now
        if wait <= 0 {
            lastRefresh = now
            button?.needsDisplay = true
        } else if !refreshPending {
            refreshPending = true
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self else { return }
                refreshPending = false
                lastRefresh = CACurrentMediaTime()
                button?.needsDisplay = true
            }
        }
    }
}
