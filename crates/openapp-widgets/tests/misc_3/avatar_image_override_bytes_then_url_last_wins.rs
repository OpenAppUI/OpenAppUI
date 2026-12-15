//! phase7.4 p74h-02 — `Avatar::image(A).image(Url)` last-wins: overriding a
//! prior `Bytes`/`Path`/`Image` source with a `Url` must render the URL IMAGE,
//! not brick the avatar.
//!
//! ## The defect (avatar.rs `Avatar::image`)
//!
//! `Avatar::image(A)` for a `Bytes`/`Path`/`Image` source A eager-decodes it and
//! records `decode_status = Some(true)` on success. A subsequent `.image(Url)`
//! overwrites `image_source`/`image_cache_key` but EARLY-RETURNS without resetting
//! `decode_status`, so the stale `Some(true)` survives. In `Avatar::paint` the
//! eager-arm tuple `(Some(Url), Some(key), Some(true))` then matches → the painter
//! calls `Url::decode()` → `PendingAsync` → `draw_image_cached` no-ops, yet
//! `rendered_image = true` gates OUT both the URL-loader arm (so the loader is
//! NEVER kicked and the URL is never fetched) AND the initials fallback. The
//! avatar renders only its deterministic hash-of-name background — blank.
//!
//! ## RED-for-the-right-reason (pre-fix tree)
//!
//! The buggy `avatar.image(Bytes(magenta)).image(Url(file://magenta))` center
//! reads the HSL hash-of-name background (never magenta) even after the arrival
//! drain, because paint never consults the loader. The `Url`-only control renders
//! magenta. `assert buggy center == magenta == control` fails on the buggy tree.
//!
//! ## Band-aid-immune / production-symbol
//!
//! Asserts REAL rendered pixels off a Skia raster surface (the v22 framedump
//! idiom via `paint_and_read_center`) through the PRODUCTION `Avatar::paint`
//! state→draw mapping + the real `url_image_loader` kick/arrive/decode pipeline —
//! never a source string, never a local reimplementation of the builder.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `self.decode_status = Cell::new(None)` reset on the `Url`
//! early-return restores the stale `Some(true)` → the buggy center reverts to the
//! hash background → RED (the override tests fail).

#[allow(unused_imports)]
use crate::url_widget_support;

use url_widget_support::{
    is_magenta, maybe_dump, on_main, paint_and_read_center, write_magenta_png,
};

use std::path::Path;
use std::sync::Arc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::ImageSource;
use openapp_widgets::{avatar, Avatar};

const SURFACE: i32 = 80;
const AVATAR_SIZE: f32 = 48.0;
const AVATAR_BOUNDS: Rect = Rect {
    origin: Point::new(16.0, 16.0),
    size: Size {
        width: AVATAR_SIZE,
        height: AVATAR_SIZE,
    },
};

/// Raw encoded solid-magenta PNG bytes (the deterministic sentinel — never the
/// Avatar hash-of-name background at S=60%/L=45%).
fn magenta_png_bytes() -> Vec<u8> {
    openapp_paint::test_support::fixtures::sample_png_bytes(8, 8, [255, 0, 255, 255])
}

/// The four `ImageSource` variants, each built fresh over a magenta fixture so
/// the LAST override always resolves to the same magenta image (directly for the
/// synchronous variants; via the loader `Ready` state for `Url`).
#[derive(Clone, Copy, Debug)]
enum Kind {
    Bytes,
    Path,
    Image,
    Url,
}

fn make_source(kind: Kind, dir: &Path, tag: &str) -> ImageSource {
    match kind {
        Kind::Bytes => ImageSource::Bytes(Arc::from(magenta_png_bytes())),
        Kind::Path => {
            let p = dir.join(format!("{tag}.png"));
            std::fs::write(&p, magenta_png_bytes()).expect("write path fixture");
            ImageSource::Path(p)
        }
        Kind::Image => {
            let bytes = magenta_png_bytes();
            let data = skia_safe::Data::new_copy(&bytes);
            let img = skia_safe::Image::from_encoded(data).expect("decode skia handle");
            ImageSource::Image(openapp_paint::Image::from_skia_image(img))
        }
        // Distinct file per `tag` → distinct `content_hash` → a fresh loader
        // registry `Signal` per arm, so each `Url` arm exercises the full
        // kick→arrive→Ready flow rather than aliasing a prior arm's cached state.
        Kind::Url => ImageSource::Url(write_magenta_png(dir, &format!("{tag}.png"), 8, 8)),
    }
}

/// Paint (KICKS the loader for a `Url` last-source — paint is the kick site),
/// drain the worker→main arrival hop, repaint, and read the center pixel. For a
/// non-`Url` last source the eager arm already renders on the first paint and the
/// drain is a harmless no-op; the returned pixel is post-repaint in every case.
fn drive_center(av: &dyn openapp_widget::Widget) -> (u8, u8, u8, u8) {
    let _pre = paint_and_read_center(av, AVATAR_BOUNDS, SURFACE, SURFACE);
    openapp_async::drain_main_thread_queue();
    paint_and_read_center(av, AVATAR_BOUNDS, SURFACE, SURFACE)
}

#[test]
fn avatar_image_override_bytes_then_url_last_wins() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");

        // BUGGY path: a `Bytes` source (eager decode → `decode_status=Some(true)`)
        // overridden by a `Url`. The `Url` must win and render the magenta image.
        let bytes_src = ImageSource::Bytes(Arc::from(magenta_png_bytes()));
        let url_buggy = write_magenta_png(dir.path(), "override_buggy.png", 8, 8);
        let buggy = avatar("Zoe Zephyr")
            .size(AVATAR_SIZE)
            .image(bytes_src)
            .image(ImageSource::Url(url_buggy));
        let buggy_center = drive_center(&buggy);
        maybe_dump(
            &buggy,
            AVATAR_BOUNDS,
            SURFACE,
            SURFACE,
            "override_buggy_post",
        );

        // CONTROL: the proven-good `Url`-only path.
        let url_control = write_magenta_png(dir.path(), "override_control.png", 8, 8);
        let control = avatar("Zoe Zephyr")
            .size(AVATAR_SIZE)
            .image(ImageSource::Url(url_control));
        let control_center = drive_center(&control);

        assert!(
            is_magenta(control_center),
            "control (Url-only) center must show the magenta IMAGE; got {control_center:?}"
        );
        assert!(
            is_magenta(buggy_center),
            "Avatar::image(Bytes).image(Url) must render the URL IMAGE (last wins): a stale \
             decode_status=Some(true) left by the Bytes eager decode must NOT route the Url \
             through the eager arm and suppress both the loader and the initials fallback; \
             expected magenta like the control {control_center:?}, got {buggy_center:?}"
        );
        assert_eq!(
            buggy_center, control_center,
            "the Bytes→Url override result must equal the Url-only control pixel-for-pixel"
        );
    });
}

#[test]
fn avatar_image_override_matrix_last_source_wins() {
    on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let dir = tempfile::tempdir().expect("tempdir");
        let kinds = [Kind::Bytes, Kind::Path, Kind::Image, Kind::Url];

        // 4×4 A→B override matrix. Whatever B (the LAST source) is, it must win:
        // a `Url` last resolves Ready→image; a non-`Url` last renders its decoded
        // image. All fixtures are magenta, so the center is magenta for every arm.
        // On the buggy tree the (Bytes|Path|Image)→Url arms are RED (stale
        // Some(true) bricks the avatar); the 13 others are already green.
        for (i, &a) in kinds.iter().enumerate() {
            for (j, &b) in kinds.iter().enumerate() {
                let a_src = make_source(a, dir.path(), &format!("m_{i}_{j}_a"));
                let b_src = make_source(b, dir.path(), &format!("m_{i}_{j}_b"));
                let av = avatar("Zoe Zephyr")
                    .size(AVATAR_SIZE)
                    .image(a_src)
                    .image(b_src);
                let center = drive_center(&av);
                assert!(
                    is_magenta(center),
                    "override {a:?} -> {b:?}: the LAST source ({b:?}) must render the magenta \
                     image (Url last ⇒ loader Ready→image; non-Url last ⇒ decoded image); \
                     got {center:?}"
                );
            }
        }
    });
}

// ── Pure-core fuzz: no-panic over arbitrary name + color_seed (transitively
//    covers the private `hsl_to_rgb` across all reachable hues). ──────────────
use proptest::prelude::*;

proptest! {
    #[test]
    fn computed_initials_never_panics(name in ".*") {
        // The initials extractor must survive arbitrary (incl. non-ASCII,
        // whitespace-only, empty) names without panicking.
        let out = Avatar::computed_initials(&name);
        // At most a 2-"initial" string; never longer in char count than 2
        // uppercase mappings of leading chars (bounded, sanity invariant).
        prop_assert!(out.chars().count() <= 8);
    }

    #[test]
    fn computed_background_color_is_opaque_and_total(
        name in ".*",
        seed in proptest::option::of(any::<u64>()),
    ) {
        // Pure + total over any (name, seed); the hue is `hash % 360`, so this
        // drives `hsl_to_rgb` across its whole reachable domain. The result is
        // always an opaque color (alpha 255), never a panic.
        let c = Avatar::computed_background_color(&name, seed);
        prop_assert_eq!(c.a(), 255);
    }
}
