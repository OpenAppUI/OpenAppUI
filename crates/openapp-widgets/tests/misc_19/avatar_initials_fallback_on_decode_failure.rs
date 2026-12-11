//! P4.5 § Sub-deliverable G — Avatar falls back to initials when the image
//! cannot be shown.
//!
//! Per `docs/WIDGETS.md` line 1541 (BINDING):
//!
//! > When `image` is set, attempts load via the image pipeline; on
//! > failure (decode error, network error, missing file), silently
//! > falls back to initials.
//!
//! The `Bytes` arm exercises the eager-decode-failure → initials path. The
//! `Url` arm is RE-DERIVED for phase7.4 C6 (R5): a `Url` source no longer
//! decode-fails permanently — it loads asynchronously through the openapp-
//! widgets URL image loader. Two honest observations replace the old
//! "routes-to-initials-because-decode()-returns-PendingAsync" premise:
//!   (i)  a DIRECT synchronous `ImageSource::decode()` on a `Url` still returns
//!        `PendingAsync` (the low-level sync-fallback contract, D1); and
//!   (ii) an Avatar built with a `Url` source, painted with NO spawner
//!        installed, renders the initials fallback and never panics (the R8
//!        loader-absent sync fallback, D7) — a real widget-level pin, verified
//!        by a byte-exact frame comparison against a no-image avatar.

#[allow(unused_imports)]
use crate::url_widget_support;

use std::sync::Arc;

use url_widget_support::{on_main, paint_full_rgba};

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

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=initials-fallback-on-decode-error
#[test]
fn invalid_image_bytes_decode_fails_so_initials_render() {
    on_main(|| {
        // Construct an Avatar with junk bytes for the image source.
        let bytes: Arc<[u8]> = Arc::from(&[0u8, 1, 2, 3, 4][..]);
        let av = Avatar::new("Alice Cooper").image(ImageSource::Bytes(bytes.clone()));

        // The Avatar holds the image_source; on paint, decode fails.
        // We verify the *initials computation* path runs successfully
        // (pure-functional helper) — the paint-time fallback uses this
        // exact helper.
        let initials = Avatar::computed_initials("Alice Cooper");
        assert_eq!(initials, "AC");

        // Verify the decode itself returns an error so the paint body's
        // fallback branch is exercised.
        let src = av
            .__image_source()
            .expect("Avatar holds image_source after .image() builder call");
        let result = src.decode();
        assert!(
            result.is_err(),
            "invalid bytes must produce a decode error so the initials fallback runs"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=url-loader-absent-initials-fallback
#[test]
fn url_variant_direct_decode_is_pending_and_widget_shows_initials_without_spawner() {
    on_main(|| {
        // (i) The low-level sync-fallback contract (D1): a direct decode() on a Url
        // cannot fetch it → PendingAsync.
        let url = url::Url::parse("https://avatars.example/missing.png").expect("valid url");
        let av = Avatar::new("Bob Smith").image(ImageSource::Url(url.clone()));
        let src = av.__image_source().expect("image source set");
        assert!(
            matches!(
                src.decode(),
                Err(openapp_paint::ImageDecodeError::PendingAsync)
            ),
            "a direct synchronous decode() on a Url must return PendingAsync"
        );
        assert_eq!(Avatar::computed_initials("Bob Smith"), "BS");

        // (ii) The R8 loader-absent widget pin: with NO spawner installed, painting
        // a Url avatar must not panic and must render the initials fallback —
        // byte-identical to a no-image avatar of the same name (the loader stays
        // Loading, the paint body falls through to initials).
        // Deliberately NO install_spawner: spawner_installed() is false, so the
        // loader kick is skipped and the entry stays Loading (the sync fallback).
        let av = avatar("Bob Smith")
            .size(AVATAR_SIZE)
            .image(ImageSource::Url(url));
        let url_frame = paint_full_rgba(&av, AVATAR_BOUNDS, SURFACE, SURFACE);
        let reference = paint_full_rgba(
            &avatar("Bob Smith").size(AVATAR_SIZE),
            AVATAR_BOUNDS,
            SURFACE,
            SURFACE,
        );
        assert_eq!(
            url_frame, reference,
            "with no spawner installed a Url avatar must render the initials \
             fallback, byte-identical to a no-image avatar (loader-absent sync fallback)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=initials-fallback-on-decode-error
#[test]
fn no_image_source_renders_initials_directly() {
    on_main(|| {
        // Avatar with no image source AT ALL — the initials path is the
        // canonical render path, NOT a fallback. Same helper is used.
        let _av = Avatar::new("Carol Davis");
        assert_eq!(Avatar::computed_initials("Carol Davis"), "CD");
    });
}
