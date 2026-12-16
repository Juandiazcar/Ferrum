//! The window's content layer: a `CALayer` added over the view's own layer, sized to it, whose
//! contents are the presented `IOSurface`.

#![allow(unsafe_code, reason = "docs/05 §4: AppKit and Core Animation calls, each with SAFETY")]

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{MainThreadMarker, Message, msg_send};
use objc2_core_foundation::CGPoint;
use objc2_io_surface::IOSurfaceRef;
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityTopLeft};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::PresentError;

/// The layer that shows the frames, and the view's layer it is fitted to.
#[derive(Debug)]
pub(super) struct ContentLayer {
    view: Retained<AnyObject>,
    root: Retained<CALayer>,
    layer: Retained<CALayer>,
}

impl ContentLayer {
    /// Adds the content layer to `window`'s view, which is made layer-backed.
    pub(super) fn new(window: &impl HasWindowHandle) -> Result<Self, PresentError> {
        let _main = MainThreadMarker::new().ok_or(PresentError::NotMainThread)?;
        let handle = window.window_handle().map_err(|_| PresentError::NotAppKit)?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(PresentError::NotAppKit);
        };
        // SAFETY: a `WindowHandle` guarantees that `ns_view` points to a live `NSView` while the
        // handle is borrowed, and this runs on the main thread (checked above), as AppKit needs.
        let view: &AnyObject = unsafe { handle.ns_view.cast().as_ref() };
        let view = view.retain();
        // SAFETY: `-[NSView setWantsLayer:]` takes a `BOOL` and returns nothing.
        let () = unsafe { msg_send![&*view, setWantsLayer: Bool::YES] };
        // SAFETY: `-[NSView layer]` returns the view's (optional) layer, retained by the view.
        let root: Option<Retained<CALayer>> = unsafe { msg_send![&*view, layer] };
        let root = root.ok_or(PresentError::NoLayer)?;
        let layer = CALayer::new();
        // The renderer's rows run from the top: row 0 is the top of the layer.
        layer.setAnchorPoint(CGPoint::new(0.0, 0.0));
        layer.setGeometryFlipped(true);
        layer.setOpaque(true);
        // SAFETY: `kCAGravityTopLeft` is an immutable framework constant.
        layer.setContentsGravity(unsafe { kCAGravityTopLeft });
        root.addSublayer(&layer);
        let this = Self { view, root, layer };
        this.fit();
        Ok(this)
    }

    /// The highest refresh rate of the screen showing the view, in frames per second
    /// (`-[NSScreen maximumFramesPerSecond]`); `None` while the view is in no window or on no
    /// screen.
    pub(super) fn screen_frames_per_second(&self) -> Option<u32> {
        // SAFETY: `-[NSView window]` returns the view's (optional) window; main thread only, as
        // every presenter call.
        let window: Option<Retained<AnyObject>> = unsafe { msg_send![&*self.view, window] };
        // SAFETY: `-[NSWindow screen]` returns the (optional) screen the window is on.
        let screen: Option<Retained<AnyObject>> = unsafe { msg_send![&*window?, screen] };
        // SAFETY: `-[NSScreen maximumFramesPerSecond]` (macOS 12) returns an `NSInteger`.
        let rate: isize = unsafe { msg_send![&*screen?, maximumFramesPerSecond] };
        u32::try_from(rate).ok().filter(|&rate| rate > 0)
    }

    /// Sizes the layer to the view's layer and takes its scale (a resize or a new display).
    pub(super) fn fit(&self) {
        transaction(|| {
            self.layer.setContentsScale(self.root.contentsScale());
            self.layer.setFrame(self.root.bounds());
        });
    }

    /// Shows `surface`, or nothing (the frames released).
    pub(super) fn show(&self, surface: Option<&IOSurfaceRef>) {
        let contents = surface.map(|surface| {
            let object: *const IOSurfaceRef = surface;
            // SAFETY: an `IOSurfaceRef` is a Core Foundation object, toll-free bridged to the
            // Objective-C `IOSurface` class, so it is a valid `AnyObject` for as long as `surface`.
            unsafe { &*object.cast::<AnyObject>() }
        });
        // SAFETY: `CALayer.contents` takes an `IOSurface` (as WebKit, Chromium and GTK do), which
        // the layer retains, or nil; this runs on the main thread like every presenter call.
        transaction(|| unsafe { self.layer.setContents(contents) });
    }
}

impl Drop for ContentLayer {
    fn drop(&mut self) {
        // The view keeps its sublayers: without this, a dropped presenter's last frame stays.
        transaction(|| {
            // SAFETY: nil contents release the surface the layer holds.
            unsafe { self.layer.setContents(None) };
            self.layer.removeFromSuperlayer();
        });
    }
}

/// Runs `change` without Core Animation's implicit animations (a content or size change would
/// fade or slide for a quarter second).
fn transaction(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}
