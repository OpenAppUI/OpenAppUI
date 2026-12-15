//! Adversarial conformance — Card G (C6 async-loader-after-teardown), AVATAR arm.
//!
//! # The adversarial axis (C6)
//!
//! The census names the exact gap: *"Avatar × C6 — URL loader byte-arrival
//! after the host widget is unmounted (widget-level stale-write-fail-clean
//! **unproven**; only arrival→repaint is pinned)."* The landed suite pins the
//! HAPPY path — a subscribed avatar repaints when `arrive` `set`s the loader
//! cell (`avatar_url_arrival_reactively_repaints.rs`). This witness pins the
//! HOSTILE dual: the subscribing host scope is torn down (a `for_each` row
//! removal — modelled here by dropping the paint `EffectHandle`, whose `Drop`
//! disposes the computation and unsubscribes its tracked deps, exactly as a
//! removed row's paint scope is disposed) BEFORE the bytes arrive. The
//! delivery — `drain_main_thread_queue()` → `arrive` → `Signal::set` on the now
//! zero-subscriber loader cell — must be FAIL-CLEAN:
//!
//!   1. **no stale-write panic** — `set`+`flush` on a cell whose only subscriber
//!      was just disposed must not touch a dangling computation (the arena-live /
//!      scope-dead zombie class the recent 416254f9 / e753904f wave hardened);
//!      reaching the post-drain assertions at all is the no-crash observable.
//!   2. **no repaint of the dead widget** — the disposed paint effect must NOT
//!      re-run: a shared re-run counter stays at its pre-teardown value (`1`).
//!      A leaked subscription that survived teardown would re-run it to `2`.
//!   3. **the arrival still lands coherently on the registry cell** — a FRESH
//!      read of `url_image_state(src)` after the drain resolves to the correct
//!      terminal state (`Ready` for a valid PNG, `Failed` for garbage bytes), so
//!      a *new* consumer of the same URL sees a settled value: the write was not
//!      lost, and the entry was neither resurrected-from-absent nor left stuck
//!      `Loading`.
//!
//! # Band-aid-immune observables
//!
//! - the re-run counter is incremented INSIDE the production paint effect,
//!   driven only by the production `url_image_state` subscription — not a proxy
//!   flag;
//! - the terminal state is read through the production `url_image_state` paint
//!   surface (the real registry `Signal`), never a local reimplementation;
//! - the registry entry count is the production `url_image_registry_len_for_test`
//!   seam.
//!
//! No-crash alone is NOT the oracle — (2) and (3) are the load-bearing
//! post-conditions.
//!
//! # Framedumps
//!
//! Three moments per cell are dumped to `$OPENAPP_C6_FRAMEDUMP`:
//! `before` (subscribed, Loading fallback), `during` (host scope dropped, still
//! Loading), `after` (post-arrival standalone repaint). Evidence for the human
//! LOOK, in addition to the programmatic assertions. `Avatar` is not `Clone`, so
//! the standalone frames paint a SECOND avatar over the SAME URL — a genuinely
//! new consumer of the same keyed registry cell.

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
use openapp_widgets::{avatar, Avatar};

const SURFACE: i32 = 80;
const AVATAR_SIZE: f32 = 48.0;
const AVATAR_BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(16.0, 16.0),
        size: Size {
            width: AVATAR_SIZE,
            height: AVATAR_SIZE,
        },
    };

/// Write bytes that are decidedly NOT an encoded image and return their
/// `file://` URL. A completed native `file://` fetch yields `Ok(bytes)`, so the
/// only route to `Failed` is the decode step — this exercises `arrive`'s
/// decode-failure arm through a real file source.
fn write_garbage_file(dir: &Path, name: &str) -> url::Url {
    let path = dir.join(name);
    std::fs::write(
        &path,
        b"this is plainly not a PNG/JPEG/WebP payload -- decode must fail",
    )
    .expect("write garbage fixture");
    url::Url::from_file_path(&path).expect("garbage fixture path is absolute")
}

/// A fresh avatar over `url` (the builder consumes `self`, and `Avatar` is not
/// `Clone`, so each consumer is constructed on demand).
fn mk(url: &url::Url) -> Avatar {
    avatar("Zoe Zephyr")
        .size(AVATAR_SIZE)
        .image(ImageSource::Url(url.clone()))
}

/// Build an avatar over `url`, subscribe a paint effect (which kicks the fetch
/// and captures the loader subscription), assert the pre-arrival Loading frame,
/// then DROP the effect (host-scope teardown) BEFORE draining. Deliver the bytes
/// and assert the three fail-clean post-conditions. `expect_ready` selects the
/// valid-PNG (Ready) vs garbage (Failed) terminal.
fn run_teardown_then_arrival(url: url::Url, expect_ready: bool, tag: &str) {
    // Deterministic synchronous spawner: `spawn_blocking` runs the loader's
    // `fetch_blocking` inline and posts `arrive` to the main-thread FIFO, so
    // arrival is deferred to the explicit drain below (no sleep-race).
    openapp_async::install_spawner(openapp_async::noop_spawner());
    // Start from a clean registry so the entry-count assertion is exact
    // regardless of sibling tests sharing the process-singleton worker thread.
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

    // The host scope: a paint effect whose body reads `url_image_state` on the
    // Url arm (the production subscription) + kicks the fetch on first sight
    // (this is the FIRST subscriber, so its paint queues the one-and-only
    // `arrive` this test drives). The effect OWNS the avatar; disposing the
    // effect drops it (as a removed row's widget is dropped).
    let e = {
        let paints = Rc::clone(&paints);
        let last_center = Rc::clone(&last_center);
        let av_owned = mk(&url);
        guarded_effect(move || {
            paints.set(paints.get() + 1);
            let px = paint_and_read_center(&av_owned, AVATAR_BOUNDS, SURFACE, SURFACE);
            last_center.set(px);
        })
    };

    // Pre-arrival: the effect ran once; the loader is Loading (arrive queued,
    // not run) → the avatar paints its initials fallback, not the fixture.
    assert_eq!(
        paints.get(),
        1,
        "[{tag}] paint effect runs once at registration"
    );
    assert!(
        !is_magenta(last_center.get()),
        "[{tag}] pre-arrival the avatar paints its Loading fallback, not the image; got {:?}",
        last_center.get()
    );
    // `before` framedump: a standalone probe over the SAME URL reads the already
    // present (Loading) cell — it neither re-kicks nor queues a second arrive
    // (dedup is map presence), so it does not perturb the one in-flight fetch.
    let probe = mk(&url);
    maybe_dump(
        &probe,
        AVATAR_BOUNDS,
        SURFACE,
        SURFACE,
        &format!("avatar_{tag}_1_before_subscribed"),
    );
    drop(probe);

    // ── ADVERSITY: tear the host scope down BEFORE the bytes arrive. ──
    // Dropping the handle disposes the paint computation and unsubscribes its
    // tracked deps (EffectHandle::drop → dispose_computation), exactly as a
    // removed `for_each` row's paint scope is disposed.
    drop(e);
    // `during` framedump: a standalone probe over the same URL, still Loading
    // (the entry's fetch has not arrived; the effect is gone).
    let probe = mk(&url);
    maybe_dump(
        &probe,
        AVATAR_BOUNDS,
        SURFACE,
        SURFACE,
        &format!("avatar_{tag}_2_during_teardown"),
    );
    drop(probe);

    // Deliver the bytes: `arrive` decodes and `set`s the loader cell whose only
    // subscriber was just disposed. This must NOT panic (stale-write / zombie
    // scope) and must NOT re-run the disposed effect.
    openapp_async::drain_main_thread_queue();
    SignalRuntime::flush();

    // (2) no repaint of the dead widget: the disposed effect did not re-run.
    assert_eq!(
        paints.get(),
        1,
        "[{tag}] the disposed paint effect must NOT re-run when the loader arrival set()s the \
         (now zero-subscriber) cell — got {} runs",
        paints.get()
    );

    // (3) the arrival landed coherently: a FRESH read of the same URL resolves
    // to the correct terminal state (write not lost, entry not resurrected).
    let state = url_image_state(&src);
    if expect_ready {
        assert!(
            matches!(state, UrlImageState::Ready(_)),
            "[{tag}] a valid PNG arriving after teardown must settle the registry cell to Ready; \
             got {state:?}"
        );
    } else {
        assert!(
            matches!(state, UrlImageState::Failed(_)),
            "[{tag}] garbage bytes arriving after teardown must settle the registry cell to \
             Failed; got {state:?}"
        );
    }
    // The entry survived teardown+arrival (the fresh read above re-touched it).
    assert!(
        url_image_registry_len_for_test() >= 1,
        "[{tag}] the registry retains the resolved entry after teardown+arrival"
    );

    // A standalone post-arrival repaint (a NEW consumer): success flips to the
    // fixture, failure keeps the initials fallback (the same no-op fallback the
    // Loading frame drew — a decode failure is drawn identically to loading).
    let probe = mk(&url);
    let post = paint_and_read_center(&probe, AVATAR_BOUNDS, SURFACE, SURFACE);
    maybe_dump(
        &probe,
        AVATAR_BOUNDS,
        SURFACE,
        SURFACE,
        &format!("avatar_{tag}_3_after_arrival"),
    );
    if expect_ready {
        assert!(
            is_magenta(post),
            "[{tag}] a fresh avatar repaint after the post-teardown arrival draws the decoded \
             image; got {post:?}"
        );
    } else {
        assert!(
            !is_magenta(post),
            "[{tag}] a fresh avatar repaint after a post-teardown decode-failure keeps the \
             initials fallback (never the fixture); got {post:?}"
        );
    }
}

/// G1 — valid PNG byte-arrival lands AFTER the subscribing avatar's host scope
/// is torn down: fail-clean, no dead-widget repaint, cell settles Ready.
#[test]
fn avatar_url_success_arrival_after_host_teardown_is_fail_clean() {
    on_main(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_magenta_png(dir.path(), "avatar_ok.png", 8, 8);
        run_teardown_then_arrival(url, true, "success");
        drop(dir);
    });
}

/// G2 — a decode FAILURE (garbage bytes) lands AFTER the subscribing avatar's
/// host scope is torn down: fail-clean, no dead-widget repaint, cell settles
/// Failed, fresh repaint keeps the initials fallback.
#[test]
fn avatar_url_decode_failure_after_host_teardown_is_fail_clean() {
    on_main(|| {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = write_garbage_file(dir.path(), "avatar_garbage.bin");
        run_teardown_then_arrival(url, false, "decode_failure");
        drop(dir);
    });
}
