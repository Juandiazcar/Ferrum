//! The macOS window presenter on a real `NSView` (no window on screen is needed): surfaces of
//! any width, buffer ages that match what the surface holds, resize and release, and the
//! main-thread rule. `harness = false`: `AppKit` needs the main thread, where `main` runs.

#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code: a fake window handle over an NSView made here; the libtest protocol"
)]

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use ferrum_platform::present::{LayerPresenter, PresentError, Region};

    use super::Test;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_io_surface::{IOSurfaceLockOptions, IOSurfaceRef};
    use objc2_quartz_core::CALayer;
    use raw_window_handle::{
        AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
    };

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    /// An `NSView` that is not in any window, as a window handle.
    struct View(Retained<AnyObject>);

    impl View {
        fn new() -> Self {
            let class = AnyClass::get(c"NSView").expect("AppKit is linked");
            // SAFETY: `+[NSView new]` returns a retained, initialized view.
            let view: Retained<AnyObject> = unsafe { msg_send![class, new] };
            Self(view)
        }
    }

    impl HasWindowHandle for View {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let pointer: *const AnyObject = &raw const *self.0;
            let view = NonNull::new(pointer.cast_mut().cast::<c_void>()).unwrap();
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(view));
            // SAFETY: the view lives as long as `self`, which the handle borrows.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
        }
    }

    fn whole(width: u32, height: u32) -> [Region; 1] {
        [Region { x: 0, y: 0, width, height }]
    }

    /// Paints `value` everywhere and presents; returns the age the frame had.
    fn paint(presenter: &mut LayerPresenter, value: u32) -> (u8, Vec<u32>) {
        let (width, height) = presenter.size();
        let mut frame = presenter.next_frame().unwrap();
        let age = frame.age();
        let before = frame.pixels().to_vec();
        frame.pixels().fill(value);
        frame.present(&whole(width, height));
        (age, before)
    }

    fn ages_match_what_each_surface_holds() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        presenter.resize(64, 32);
        assert_eq!(paint(&mut presenter, 0x11).0, 0, "first surface: no frame yet");
        assert_eq!(paint(&mut presenter, 0x22).0, 0, "second surface: no frame yet");
        let (age, held) = paint(&mut presenter, 0x33);
        assert_eq!(age, 2, "two frames since the first surface was shown");
        assert!(held.iter().all(|&p| p == 0xFF00_0011), "it holds that frame, made opaque");
        let (age, held) = paint(&mut presenter, 0x44);
        assert_eq!((age, held.first().copied()), (2, Some(0xFF00_0022)));
        assert_eq!(held.len(), 64 * 32, "rows of exactly the width");
    }

    fn an_unpresented_frame_keeps_the_age() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        presenter.resize(8, 8);
        let _first = paint(&mut presenter, 1);
        drop(presenter.next_frame().unwrap()); // painted nothing: not presented
        assert_eq!(paint(&mut presenter, 2).0, 0, "the same, still fresh, surface");
        assert_eq!(paint(&mut presenter, 3).0, 2);
    }

    fn odd_sizes_have_rows_of_exactly_the_width() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        for (width, height) in [(1, 1), (3, 7), (1_001, 3), (1_441, 901), (2_879, 5)] {
            presenter.resize(width, height);
            let mut frame = presenter.next_frame().unwrap();
            let pixels = usize::try_from(width * height).unwrap();
            assert_eq!(frame.pixels().len(), pixels, "{width}×{height}");
        }
    }

    fn a_new_size_or_a_release_starts_over() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        presenter.resize(16, 16);
        let _painted = (paint(&mut presenter, 1), paint(&mut presenter, 2));
        presenter.resize(16, 16);
        assert_eq!(paint(&mut presenter, 3).0, 2, "the same size keeps the surfaces");
        presenter.resize(20, 16);
        assert_eq!(paint(&mut presenter, 4).0, 0, "a new size: new surfaces");
        presenter.release();
        assert_eq!(presenter.size(), (0, 0));
        assert_eq!(presenter.next_frame().err(), Some(PresentError::Empty));
        presenter.resize(20, 16);
        assert_eq!(paint(&mut presenter, 5).0, 0, "made again after the release");
    }

    /// The view's layer and the sublayers the presenter added.
    fn layers(view: &View) -> (Retained<CALayer>, Vec<Retained<CALayer>>) {
        // SAFETY: `-[NSView layer]` returns the view's layer (made by the presenter).
        let root: Option<Retained<CALayer>> = unsafe { msg_send![&*view.0, layer] };
        let root = root.expect("the presenter made the view layer-backed");
        // SAFETY: the sublayers are only read, on the main thread.
        let sublayers = unsafe { root.sublayers() }.map(|list| list.to_vec()).unwrap_or_default();
        (root, sublayers)
    }

    /// A frame as `softbuffer` takes it on Linux and Windows: `0RGB` words, row 0 at the top. Each
    /// pixel is distinct and its channels differ, so a flip, a mirror or a channel swap shows.
    fn known_frame(width: u32, height: u32) -> Vec<u32> {
        (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| ((x * 7 + 1) << 16) | ((y * 5 + 2) << 8) | ((x + y) % 251))
            })
            .collect()
    }

    /// The bytes of the surface the layer shows, row after row, as Core Animation reads them.
    fn shown_bytes(layer: &CALayer) -> (u32, Vec<u8>) {
        // SAFETY: the contents are only read, on the main thread.
        let contents = unsafe { layer.contents() }.expect("a frame is shown");
        let object: *const AnyObject = &raw const *contents;
        // SAFETY: the presenter sets an `IOSurface`, toll-free bridged to `IOSurfaceRef`; it is
        // retained by `contents` while it is read here.
        let surface: &IOSurfaceRef = unsafe { &*object.cast::<IOSurfaceRef>() };
        let read_only = IOSurfaceLockOptions::ReadOnly;
        // SAFETY: a valid surface; a null seed pointer asks for no seed.
        assert_eq!(unsafe { surface.lock(read_only, std::ptr::null_mut()) }, 0);
        let len = surface.bytes_per_row() * surface.height();
        let base = surface.base_address().cast::<u8>();
        // SAFETY: the surface holds `len` bytes from its base address while it is locked.
        let bytes = unsafe { std::slice::from_raw_parts(base.as_ptr(), len) }.to_vec();
        // SAFETY: unlocks the lock taken above.
        let _status = unsafe { surface.unlock(read_only, std::ptr::null_mut()) };
        (surface.pixel_format(), bytes)
    }

    fn the_surface_holds_the_softbuffer_frame_upright_and_opaque() {
        let (width, height) = (37, 11);
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        let (_root, sublayers) = layers(&view);
        let [layer] = sublayers.as_slice() else { panic!("one content layer") };
        presenter.resize(width, height);
        let frame = known_frame(width, height);
        let mut next = presenter.next_frame().unwrap();
        next.pixels().copy_from_slice(&frame);
        next.present(&whole(width, height));
        let (format, bytes) = shown_bytes(layer);
        assert_eq!(format, u32::from_be_bytes(*b"BGRA"), "the format Core Animation shows");
        let expected: Vec<u8> =
            frame.iter().flat_map(|pixel| (pixel | 0xFF00_0000).to_le_bytes()).collect();
        assert_eq!(bytes, expected, "row 0 first, left to right, blue green red alpha");
        assert!(bytes.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0xFF), "opaque alpha");
        assert!(layer.isOpaque(), "the layer is opaque");
        assert!(layer.isGeometryFlipped(), "row 0 is the top of the layer, as softbuffer's");
        // SAFETY: an immutable framework constant, compared only.
        let top_left = unsafe { objc2_quartz_core::kCAGravityTopLeft };
        assert_eq!(&*layer.contentsGravity(), top_left, "the frame is pinned to the top left");
    }

    fn the_layer_follows_the_view_and_goes_with_the_presenter() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        let (root, sublayers) = layers(&view);
        let [layer] = sublayers.as_slice() else { panic!("one content layer") };
        root.setBounds(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(720.0, 450.0)));
        root.setContentsScale(2.0);
        presenter.resize(1_440, 900);
        assert_eq!(layer.contentsScale(), 2.0, "a new scale is taken at the resize");
        assert_eq!(layer.frame().size, CGSize::new(720.0, 450.0), "sized to the view");
        // SAFETY: the contents are only compared with nil, on the main thread.
        let shown = |layer: &CALayer| unsafe { layer.contents() }.is_some();
        drop(paint(&mut presenter, 1));
        assert!(shown(layer), "the frame is shown");
        presenter.release();
        assert!(!shown(layer), "a released presenter shows nothing");
        drop(presenter);
        assert!(layers(&view).1.is_empty(), "the content layer leaves with the presenter");
    }

    /// A view's handle carried to another thread.
    struct Raw(RawWindowHandle);

    // SAFETY: test only; the presenter refuses off the main thread before touching the view.
    unsafe impl Send for Raw {}

    impl HasWindowHandle for Raw {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: the view outlives the scoped thread that uses this handle.
            Ok(unsafe { WindowHandle::borrow_raw(self.0) })
        }
    }

    fn off_the_main_thread_it_refuses() {
        let view = View::new();
        let raw = Raw(view.window_handle().unwrap().as_raw());
        let result = std::thread::scope(|scope| {
            scope.spawn(move || LayerPresenter::new(&raw).err()).join().unwrap()
        });
        assert_eq!(result, Some(PresentError::NotMainThread));
    }

    /// The reference window (`docs/03` §1).
    const REFERENCE: (u32, u32) = (1_440, 900);

    fn the_surface_waiting_for_the_next_frame_does_not_count() {
        let view = View::new();
        let mut presenter = LayerPresenter::new(&view).unwrap();
        presenter.resize(REFERENCE.0, REFERENCE.1);
        let footprint = || ferrum_platform::memory::process_memory(std::process::id()).unwrap();
        let fill = |presenter: &mut LayerPresenter, value: u32| {
            let mut frame = presenter.next_frame().unwrap();
            frame.pixels().fill(value);
            frame.present(&whole(REFERENCE.0, REFERENCE.1));
        };
        fill(&mut presenter, 1);
        let one = footprint();
        fill(&mut presenter, 2);
        fill(&mut presenter, 3);
        let surface = u64::from(REFERENCE.0 * REFERENCE.1 * 4);
        let held = presenter.surface_bytes();
        assert!((surface..surface * 2).contains(&held), "the shown surface counts, not the spare");
        let grown = footprint().saturating_sub(one);
        assert!(grown < surface / 2, "the spare surface counted: {grown} bytes more");
    }

    pub(crate) const TESTS: &[Test] = &[
        (
            "the_surface_waiting_for_the_next_frame_does_not_count",
            the_surface_waiting_for_the_next_frame_does_not_count,
        ),
        ("ages_match_what_each_surface_holds", ages_match_what_each_surface_holds),
        ("an_unpresented_frame_keeps_the_age", an_unpresented_frame_keeps_the_age),
        ("odd_sizes_have_rows_of_exactly_the_width", odd_sizes_have_rows_of_exactly_the_width),
        ("a_new_size_or_a_release_starts_over", a_new_size_or_a_release_starts_over),
        ("off_the_main_thread_it_refuses", off_the_main_thread_it_refuses),
        (
            "the_surface_holds_the_softbuffer_frame_upright_and_opaque",
            the_surface_holds_the_softbuffer_frame_upright_and_opaque,
        ),
        (
            "the_layer_follows_the_view_and_goes_with_the_presenter",
            the_layer_follows_the_view_and_goes_with_the_presenter,
        ),
    ];
}

#[cfg(target_os = "macos")]
use mac::TESTS;
#[cfg(not(target_os = "macos"))]
const TESTS: &[Test] = &[];

/// A test: its name and its function.
type Test = (&'static str, fn());

/// Speaks the part of the libtest protocol that `cargo test` and `cargo nextest` use: `--list`,
/// `--ignored` (nothing is ignored), and an exact name filter.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--ignored") {
        return;
    }
    if args.iter().any(|arg| arg == "--list") {
        for (name, _) in TESTS {
            println!("{name}: test");
        }
        return;
    }
    let filter = args.iter().find(|arg| !arg.starts_with('-'));
    for (name, test) in TESTS {
        if filter.is_none_or(|filter| name.contains(filter.as_str())) {
            test();
            println!("test {name} ... ok");
        }
    }
}
