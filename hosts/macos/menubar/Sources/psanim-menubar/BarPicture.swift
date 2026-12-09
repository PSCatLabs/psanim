// A menu-bar picture that is not a template image, shown in a layer over
// the status item's button instead of as the button's image (#273).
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
// geometry stay as they were. Template images stay on the button, which
// tints them for the menu bar.
import AppKit
import QuartzCore

final class BarPicture {
    /// The layer's view: centred on the button, the picture's size in
    /// points, and transparent to clicks.
    private final class PictureView: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    /// The longest the replicants lag the picture, in seconds.
    static let replicantInterval = 1.0

    private weak var button: NSStatusBarButton?
    private var view: PictureView?
    private var size: CGSize?
    private var lastRefresh = -Double.infinity
    private var refreshPending = false

    init(button: NSStatusBarButton) {
        self.button = button
    }

    /// Show `img` at `size` points.
    func show(_ img: CGImage, size: CGSize) {
        guard let button else { return }
        let v = view ?? makeView(in: button)
        if self.size != size || v.isHidden {
            self.size = size
            button.image = NSImage(size: size)
            v.removeConstraints(v.constraints)
            v.widthAnchor.constraint(equalToConstant: size.width).isActive = true
            v.heightAnchor.constraint(equalToConstant: size.height).isActive = true
            v.isHidden = false
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        v.layer?.contents = img
        CATransaction.commit()
        refreshReplicants()
    }

    /// Back to the button's own image (a template image or the error
    /// glyph): the layer is cleared and hidden.
    func hide() {
        guard let v = view, !v.isHidden else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        v.layer?.contents = nil
        CATransaction.commit()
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
