//! Adversarial conformance — Card G (C6 async-loader-after-teardown), IMAGE arm.
//!
//! Sibling of `behav_adv_c6_loader_after_teardown_avatar.rs`; same C6 axis on
//! the standalone `Image` widget. The census gap: *"Image × C6 — URL loader
//! byte-arrival after the host widget is unmounted (widget-level
//! stale-write-fail-clean unproven; only arrival→repaint is pinned)."* The
//! landed suite pins the HAPPY path (`image_url_file_paints_pixels_after_arrival
//! .rs`); this pins the HOSTILE dual: the subscribing paint scope is disposed
//! (a `for_each` row removal — modelled by dropping the paint `EffectHandle`)
//! BEFORE the bytes arrive.
//!
//! Fail-clean post-conditions (band-aid-immune):
//!   1. no stale-write panic on `arrive`'s `set` into the zero-subscriber cell
//!      (reaching the post-drain assertions is the no-crash observable);
//!   2. the disposed paint effect does NOT re-run — a shared re-run counter
//!      stays `1`;
//!   3. a FRESH `url_image_state(src)` read after the drain settles to the
//!      correct terminal state (`Ready` for a valid PNG, `Failed` for garbage),
//!      and a new `Image` consumer over the same URL renders accordingly (Ready
//!      → magenta fixture, Failed/Loading → the no-op broken-image placeholder,
//!      i.e. NOT the fixture).
//!
//! `Image` is not `Clone`; the effect owns one instance, the standalone
//! framedump/probe frames build a second over the same keyed URL.

#[allow(unused_imports)]
use crate::url_widget_support;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use url_widget_support::{
    is_magenta, maybe_dump, on_main, paint_and_read_center, write_magenta_png,
};

use openapp_geo::Size;
use openapp_paint::ImageSource;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_widgets::url_image_loader::{
    url_image_registry_len_for_test, url_image_state, UrlImageState,
};
use openapp_widgets::{ImageFit, ImageWidget};

const SURFACE_W: i32 = 96;
const SURFACE_H: i32 = 96;
const IMAGE_BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(16.0, 16.0),
        size: Size {
            width: 64.0,
            height: 64.0,
        },
    };

/// Bytes that are decidedly NOT an encoded image → a completed `file://` fetch
/// yields `Ok(bytes)` whose decode fails → `arrive`'s decode-failure arm.
fn write_garbage_file(dir: &Path, name: &str) -> url::Url {
    let path = dir.join(name);
    std::fs::write(
        &path,
        b"this is plainly not a PNG/JPEG/WebP payload -- decode must fail",
    )
    .expect("write garbage fixture");
    url::Url::from_file_path(&path).expect("garbage fixture path is absolute")
}

/// Fresh `Image` over `url` (builder consumes `self`; `Image` is not `Clone`).
fn mk(url: &url::Url) -> ImageWidget {
    ImageWidget::new(ImageSource::Url(url.clone()))
        .fit(ImageFit::Cover)
        .width(64.0)
        .height(64.0)
}

fn run_teardown_then_arrival(url: url::Url, expect_ready: bool, tag: &str) {
    openapp_async::install_spawner(openapp_async::noop_spawner());
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_widgets::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_widgets::url_image_loader"])
            .expect("reset after fixture teardown")
    };

    let src = ImageSource::Url(url.clone());

    let paints = Rc::new(Cell::new(0u32));
    let last_center = Rc::new(Cell::new((0u8, 0u8, 0u8, 0u8)));

    // Host scope: the first subscriber. Its paint reads `url_image_state` on the
    // Url arm and kicks the one-and-only fetch. The effect OWNS the widget.
    let e = {
        let paints = Rc::clone(&paints);
        let last_center = Rc::clone(&last_center);
        let img_owned = mk(&url);
        guarded_effect(move || {
            paints.set(paints.get() + 1);
            let px = paint_and_read_center(&img_owned, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
            last_center.set(px);
        })
    };

    // Pre-arrival: the effect ran once; Loading → the Image paints its no-op
    // placeholder, not the fixture.
    assert_eq!(
        paints.get(),
        1,
        "[{tag}] paint effect runs once at registration"
    );
    assert!(
        !is_magenta(last_center.get()),
        "[{tag}] pre-arrival the Image paints its Loading placeholder, not the fixture; got {:?}",
        last_center.get()
    );
    // `before` framedump: a standalone probe reads the already-present Loading
    // cell (dedup = map presence → no second kick, no second arrive).
    let probe = mk(&url);
    maybe_dump(
        &probe,
        IMAGE_BOUNDS,
        SURFACE_W,
        SURFACE_H,
        &format!("image_{tag}_1_before_subscribed"),
    );
    drop(probe);

    // ── ADVERSITY: tear the host scope down BEFORE the bytes arrive. ──
    drop(e);
    let probe = mk(&url);
    maybe_dump(
        &probe,
        IMAGE_BOUNDS,
        SURFACE_W,
        SURFACE_H,
        &format!("image_{tag}_2_during_teardown"),
    );
    drop(probe);

    // Deliver the bytes into the now zero-subscriber cell.
    openapp_async::drain_main_thread_queue();
    SignalRuntime::flush();

    // (2) no repaint of the dead widget.
    assert_eq!(
        paints.get(),
        1,
        "[{tag}] the disposed paint effect must NOT re-run when the loader arrival set()s the \
         (now zero-subscriber) cell — got {} runs",
        paints.get()
    );

    // (3) coherent settle.
    let state = url_image_state(&src);
    if expect_ready {
        assert!(
            matches!(state, UrlImageState::Ready(_)),
            "[{tag}] a valid PNG arriving after teardown must settle the cell to Ready; got \
             {state:?}"
        );
    } else {
        assert!(
            matches!(state, UrlImageState::Failed(_)),
            "[{tag}] garbage bytes arriving after teardown must settle the cell to Failed; got \
             {state:?}"
        );
    }
    assert!(
        url_image_registry_len_for_test() >= 1,
        "[{tag}] the registry retains the resolved entry after teardown+arrival"
    );

    // Fresh consumer repaint.
    let probe = mk(&url);
    let post = paint_and_read_center(&probe, IMAGE_BOUNDS, SURFACE_W, SURFACE_H);
    maybe_dump(
        &probe,
        IMAGE_BOUNDS,
        SURFACE_W,
        SURFACE_H,
        &format!("image_{tag}_3_after_arrival"),
    );
    if expect_ready {
        assert!(
            is_magenta(post),
            "[{tag}] a fresh Image repaint after the post-teardown arrival draws the decoded \
             image; got {post:?}"
        );
    } else {
        assert!(
            !is_magenta(post),
            "[{tag}] a fresh Image repaint after a post-teardown decode-failure keeps the no-op \
             placeholder (never the fixture); got {post:?}"
        );
    }
}

/// G3 — valid PNG byte-arrival lands AFTER the subscribing Image's host scope is
/// torn down: fail-clean, no dead-widget repaint, cell settles Ready.
#[test]
fn image_url_success_arrival_after_host_teardown_is_fail_clean() {
    on_main(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "img_ok.png", 8, 8);
        run_teardown_then_arrival(url, true, "success");
        drop(dir);
    });
}

/// G4 — a decode FAILURE (garbage bytes) lands AFTER the subscribing Image's
/// host scope is torn down: fail-clean, no dead-widget repaint, cell settles
/// Failed, fresh repaint keeps the no-op placeholder.
#[test]
fn image_url_decode_failure_after_host_teardown_is_fail_clean() {
    on_main(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_garbage_file(dir.path(), "img_garbage.bin");
        run_teardown_then_arrival(url, false, "decode_failure");
        drop(dir);
    });
}

use openapp_widget::Sizable as _;
