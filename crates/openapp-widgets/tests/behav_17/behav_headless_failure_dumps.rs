//! hu-02 — failure dumps on panic: `HeadlessHarness`'s `Drop` writes the
//! frame + diagnostics to `<dump root>/headless-failures/<test-name>/`, and a
//! process-wide panic hook surfaces that directory on the panic.
//!
//! The house rule is to LOOK at the frame; today a test author must hand-place
//! `dump_png`. This witness pins the AUTOMATIC bundle a panicking test leaves
//! behind, against INDEPENDENT facts — the harness's own known 64×32 red
//! pixels and the root widget's id — never any counter or return value of the
//! dump routine:
//!
//! 1. `panic_while_alive_writes_the_dump_bundle` — mounts a solid-red 64×32
//!    root, then `catch_unwind`s a closure that OWNS the harness and panics
//!    (`panic!("probe")`). The unwinding drop writes the bundle. After the
//!    unwind: the dump directory exists with all five files; `frame.png`
//!    decodes (via the `png` crate) to a buffer byte-for-byte equal to a fresh
//!    64×32 red buffer; `layout.txt` has a line naming the ROOT widget's id;
//!    and `last_panic_message()` (what the production hook captured for the
//!    panic) contains `headless-failures`.
//! 2. `disabled_by_env_writes_nothing` — the same panic under
//!    `OPENAPP_HEADLESS_DUMPS=0` leaves NO directory on disk.
//!
//! A panic hook cannot mutate the in-flight `catch_unwind` payload (a Rust
//! invariant — the payload the closure panicked with is what the caller
//! catches), so the "the dir is surfaced on panic" observable is read from the
//! production hook's own captured message via
//! `openapp_platform::headless::last_panic_message()`, not off the caught
//! payload. The three filesystem assertions (dir + pixels + layout id) are the
//! band-aid-immune core: they are the genuine bytes the Drop mechanism wrote.
//!
//! AP#18: reverting the production wiring (the `Drop` dump arm + the panic
//! hook) turns this RED — `dir.is_dir()` fails (nothing written) and
//! `last_panic_message()` is `None`.

#[allow(unused_imports)]
use crate::common;

use common::{main_runtime, mount, on_main};
use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{container, Container};

const W: u32 = 64;
const H: u32 = 32;
const RED: [u8; 4] = [255, 0, 0, 255];

/// A solid-red root exactly the size of the window, so `frame.png` has a
/// KNOWN, theme-independent pixel value the witness can reconstruct.
fn red_root() -> Container {
    container()
        .width(W as f32)
        .height(H as f32)
        .background(Paint::Solid(Color::rgba(255, 0, 0, 255)))
}

#[test]
fn panic_while_alive_writes_the_dump_bundle() {
    on_main(|| {
        let mut h = mount(
            Size {
                width: W as f32,
                height: H as f32,
            },
            red_root,
        );

        // The root widget's id — an INDEPENDENT fact `layout.txt` must name.
        let root_id: WidgetId = main_runtime(&h)
            .root()
            .expect("the mounted app has a root after mount");

        // Sanity: the frame really is the known red before we panic.
        assert_eq!(h.snapshot().pixel(0, 0), RED, "root paints red at (0,0)");
        assert_eq!(
            h.snapshot().pixel(W - 1, H - 1),
            RED,
            "root paints red at the far corner"
        );

        // Where the drop is going to write, resolved the SAME way the harness
        // resolves it. Clear any stale bundle so `is_dir()` is meaningful.
        let dir = openapp_platform::headless::test_name()
            .map(|name| openapp_env::failure_dump_dir(&name))
            .expect("a test name is recorded on the worker thread (forwarded by on_main)");
        let _ = std::fs::remove_dir_all(&dir);

        // The closure OWNS the harness; panicking unwinds it, and the harness's
        // Drop — seeing `std::thread::panicking()` — writes the failure bundle.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _owned = h;
            panic!("probe");
        }));
        assert!(result.is_err(), "the probe closure panicked");

        // 1. The bundle directory exists with all five files.
        assert!(
            dir.is_dir(),
            "failure dump directory was created: {}",
            dir.display()
        );
        for name in [
            "frame.png",
            "frame.annotated.png",
            "layout.txt",
            "ax.txt",
            "report.txt",
        ] {
            assert!(
                dir.join(name).is_file(),
                "the drop wrote {name} into {}",
                dir.display()
            );
        }

        // 2. frame.png decodes to the harness's KNOWN 64×32 red pixels —
        // compared to a freshly-built red buffer, not to anything the harness
        // wrote elsewhere.
        let decoded = decode_rgba(&dir.join("frame.png"));
        assert_eq!(
            decoded.dims,
            (W, H),
            "the dumped PNG has the harness's physical dimensions"
        );
        let expected_red: Vec<u8> = std::iter::repeat_n(RED, (W * H) as usize)
            .flatten()
            .collect();
        assert_eq!(
            decoded.rgba, expected_red,
            "frame.png decodes to a solid 64×32 red frame"
        );

        // 3. layout.txt names the root widget's id (each line is
        // `id<TAB>type<TAB>rect`; the id is the first tab-delimited token).
        let layout = std::fs::read_to_string(dir.join("layout.txt")).expect("read layout.txt");
        let root_token = format!("{root_id:?}");
        assert!(
            layout
                .lines()
                .any(|l| l.split('\t').next() == Some(root_token.as_str())),
            "layout.txt has a line naming the root id {root_token}; got:\n{layout}"
        );

        // 4. The production panic hook surfaced the dump directory: the message
        // it captured for this panic contains `headless-failures`.
        let msg = openapp_platform::headless::last_panic_message()
            .expect("the panic hook captured this alive-harness panic");
        assert!(
            msg.contains("headless-failures"),
            "the panic hook surfaced the dump directory; got: {msg:?}"
        );

        // Preserve this ACTUAL verified native bundle before the test's
        // existing cleanup when an owning runner requests evidence.
        if let Some(root) = std::env::var_os("OPENAPP_DUMP_DIR") {
            let out =
                std::path::PathBuf::from(root).join("c-live-native-panic-bundle-before-cleanup");
            std::fs::create_dir_all(&out).unwrap();
            for entry in std::fs::read_dir(&dir).unwrap() {
                let entry = entry.unwrap();
                assert!(entry.file_type().unwrap().is_file());
                std::fs::copy(entry.path(), out.join(entry.file_name())).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    });
}

#[test]
fn disabled_by_env_writes_nothing() {
    on_main(|| {
        // Save + set OPENAPP_HEADLESS_DUMPS=0 for this test. Under the nextest
        // process-per-test runner this env is process-private; restored below.
        let prev = std::env::var_os("OPENAPP_HEADLESS_DUMPS");
        // SAFETY (edition 2024): single-threaded test body on the worker; no
        // other thread reads this env concurrently within this test process.
        unsafe {
            std::env::set_var("OPENAPP_HEADLESS_DUMPS", "0");
        }

        let h = mount(
            Size {
                width: W as f32,
                height: H as f32,
            },
            red_root,
        );

        let dir = openapp_platform::headless::test_name()
            .map(|name| openapp_env::failure_dump_dir(&name))
            .expect("a test name is recorded on the worker thread");
        let _ = std::fs::remove_dir_all(&dir);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _owned = h;
            panic!("probe");
        }));
        assert!(result.is_err(), "the probe closure panicked");

        // With dumps disabled the drop wrote NOTHING.
        assert!(
            !dir.exists(),
            "no failure dump directory under OPENAPP_HEADLESS_DUMPS=0: {}",
            dir.display()
        );

        // SAFETY: restore the prior value (see above).
        unsafe {
            match prev {
                Some(v) => std::env::set_var("OPENAPP_HEADLESS_DUMPS", v),
                None => std::env::remove_var("OPENAPP_HEADLESS_DUMPS"),
            }
        }
    });
}

// ── helpers ────────────────────────────────────────────────────────────────

struct Decoded {
    dims: (u32, u32),
    rgba: Vec<u8>,
}

/// Decode a PNG to RGBA8 with the `png` crate (same codec the harness writes
/// with), independent of any Skia path.
fn decode_rgba(path: &std::path::Path) -> Decoded {
    let decoder = png::Decoder::new(std::fs::File::open(path).expect("open dumped PNG"));
    let mut reader = decoder.read_info().expect("PNG header");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("PNG frame");
    buf.truncate(info.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba, "the dump is RGBA8");
    Decoded {
        dims: (info.width, info.height),
        rgba: buf,
    }
}

#[test]
fn retired_native_harness_does_not_advertise_a_failure_bundle_it_cannot_write() {
    on_main(|| {
        let mut harness = mount(
            Size {
                width: W as f32,
                height: H as f32,
            },
            red_root,
        );
        assert_eq!(harness.snapshot().pixel(0, 0), RED);
        common::dump(&mut harness, "c-retired-native-harness-before-panic").unwrap();
        let before = openapp_platform::headless::last_panic_message();
        drop(harness);
        let result = std::panic::catch_unwind(|| panic!("native harness already retired"));
        assert!(result.is_err());
        assert_eq!(
            openapp_platform::headless::last_panic_message(),
            before,
            "a retired native harness cannot advertise a dump directory with no native writer"
        );
    });
}
