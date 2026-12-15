//! Widget-facing image source enum + decode error type.
//!
//! This module defines the [`ImageSource`] +
//! [`ImageDecodeError`] enums the [`crate::ImageCache`] and the
//! `openapp_widgets::Image` widget consume, together with the
//! per-variant decode functions.
//!
//! ## Variant overview
//!
//! The source shape:
//!
//! ```text
//! pub enum ImageSource {
//!     Bytes(Arc<[u8]>),
//!     Path(PathBuf),
//!     Url(Url),        // network load async
//!     Image(Image),    // pre-decoded skia_safe::Image
//! }
//! ```
//!
//! Each variant has its own decode path into [`crate::ImageCache`] +
//! the `openapp_widgets::Image` widget paint path.
//!
//! ## Foreign-type discipline
//!
//! The `Image` variant carries the crate's own [`Image`] handle (the
//! `skia_safe::Image` stays `pub(crate)` inside it), so the variant is
//! feature-free.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::image::Image;

/// Source for an [`crate::Image`] (the decoded painter-facing handle).
///
/// Carries four variants; the per-variant decode paths route through
/// [`crate::ImageCache::get_or_decode`]. `Bytes` / `Path` / `Image` decode
/// synchronously in [`Self::decode`]. A `Url` source is loaded and decoded
/// **asynchronously** by the `openapp-widgets` URL image loader (fetch the
/// encoded bytes on a worker, decode on the main thread) — a synchronous [`Self::decode`] on a network source genuinely
/// cannot fetch it, so it returns [`ImageDecodeError::PendingAsync`] for
/// direct callers who bypass that loader.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention —
/// downstream code MUST handle the catch-all arm so later variants (e.g. a
/// stream source) land without a SemVer break.
#[non_exhaustive]
#[derive(Debug, Clone)]
pub enum ImageSource {
    /// In-memory encoded image bytes (PNG / JPEG / WebP / etc.). Decoded
    /// via `skia_safe::Image::from_encoded` in the production paint
    /// path; the bytes are `Arc<[u8]>` so multiple Image widgets sharing
    /// the same source pointer-equal-hit the [`crate::ImageCache`].
    Bytes(Arc<[u8]>),
    /// Filesystem path. Loaded via `std::fs::read` + the `Bytes` decode
    /// path; the read is synchronous because the paint path is
    /// synchronous. Errors map to [`ImageDecodeError::Io`].
    Path(PathBuf),
    /// HTTP(S) / `file://` URL. Loaded asynchronously by the
    /// `openapp-widgets` URL image loader (`spawn_blocking` +
    /// `openapp_net::fetch_blocking` on a worker, decode on the main thread
    /// at arrival). A direct, synchronous
    /// [`Self::decode`] on a `Url` cannot perform that fetch, so it returns
    /// [`ImageDecodeError::PendingAsync`] and emits a one-shot
    /// `log::warn!` pointing the caller at the loader.
    Url(url::Url),
    /// A pre-decoded [`Image`] handle (the crate's own type, feature-free).
    /// Wrapping is zero-cost.
    Image(Image),
}

/// Error returned when [`crate::ImageCache::get_or_decode`] (or its
/// per-variant decode helper) fails.
///
/// Exhaustive: a variant added later (e.g. `OutOfMemory`,
/// `ChecksumMismatch`) is a compile error in the caller's match.
#[derive(Debug)]
pub enum ImageDecodeError {
    /// I/O failure reading the source bytes (`ImageSource::Path` →
    /// `std::fs::read` error). The wrapped `std::io::Error` preserves
    /// the OS-level cause; downstream code uses
    /// `std::io::Error::kind` for branch logic.
    Io(std::io::Error),
    /// Skia decode failure — the bytes were readable but
    /// `skia_safe::Image::from_encoded` returned `None`. The `String`
    /// payload carries the diagnostic message (Skia does not surface a
    /// typed error). Typical causes: truncated file, malformed header.
    Decode(String),
    /// The encoded bytes' container format is recognised but the
    /// specific subtype is not supported by the current Skia build
    /// (e.g. AVIF on a build without the AVIF feature). The `String`
    /// payload names the rejected format.
    UnsupportedFormat(String),
    /// A synchronous [`ImageSource::decode`] was called on an
    /// [`ImageSource::Url`]. A network source cannot be fetched
    /// synchronously from this low-level `openapp-paint` layer (it has no
    /// `openapp-net` / `openapp-signals` edge), so `decode()` reports this
    /// for the not-yet-loaded state. Widgets do NOT hit this arm — they
    /// route `Url` sources through the `openapp-widgets` URL image loader,
    /// which fetches on a worker and decodes on the main thread at arrival.
    PendingAsync,
    /// The image's DECLARED decoded footprint (`width * height * 4`, RGBA)
    /// exceeds the cap passed to
    /// [`Image::from_encoded_bytes_capped`](crate::Image::from_encoded_bytes_capped)
    /// (default [`DEFAULT_MAX_DECODED_BYTES`](crate::Image::DEFAULT_MAX_DECODED_BYTES),
    /// 256 MiB). Rejected pre-rasterization — the bytes are never decoded into
    /// RAM.
    DecodedSizeExceedsCap {
        /// The would-be decoded byte count (`w * h * 4`).
        bytes: u64,
        /// The configured cap in bytes.
        cap: u64,
    },
}

impl std::fmt::Display for ImageDecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "image decode I/O failure: {e}"),
            Self::Decode(msg) => write!(f, "image decode failure: {msg}"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported image format: {msg}"),
            Self::PendingAsync => write!(
                f,
                "ImageSource::Url is loaded asynchronously by the openapp-widgets \
                 URL image loader; a synchronous decode() cannot fetch it"
            ),
            Self::DecodedSizeExceedsCap { bytes, cap } => {
                write!(f, "decoded image size {bytes} B exceeds the {cap} B cap")
            }
        }
    }
}

impl std::error::Error for ImageDecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// Why [`ImageSource::url`] or [`ImageSource::file_url`] could not build an
/// [`ImageSource::Url`].
///
/// Foreign-type-free (policy P5): the `url` crate's parse error never crosses
/// the public surface, only its message does. Exhaustive (an OUTPUT enum): a
/// new reason is a compile error in the caller's match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageUrlError {
    /// The string is not a valid absolute URL.
    InvalidUrl {
        /// The string as given.
        input: String,
        /// The parser's reason.
        reason: String,
    },
    /// A `file://` URL needs an absolute path; this one is relative.
    RelativePath {
        /// The path as given.
        path: PathBuf,
    },
    /// The target has no filesystem paths (wasm32), so no `file://` URL exists.
    NoFileSystem {
        /// The path as given.
        path: PathBuf,
    },
}

impl std::fmt::Display for ImageUrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl { input, reason } => write!(f, "invalid URL {input:?}: {reason}"),
            Self::RelativePath { path } =>
                write!(f, "cannot build a file:// URL from {path:?}: the path must be absolute"),
            Self::NoFileSystem { path } =>
                write!(f, "cannot build a file:// URL from {path:?}: filesystem paths do not exist on this target"),
        }
    }
}

impl std::error::Error for ImageUrlError {}

/// Process-wide one-shot guard for the
/// [`ImageDecodeError::PendingAsync`] / `Url`-variant warning. The first
/// direct, synchronous [`ImageSource::decode`] on a `Url` source logs a
/// one-shot `log::warn!` notice (through the workspace's `log` facade)
/// precedent) advising the caller that `Url` sources load through the
/// `openapp-widgets` URL image loader; subsequent attempts are silent so
/// test runs don't fan out the warning per Avatar instance.
static URL_VARIANT_WARNED: AtomicBool = AtomicBool::new(false);

#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __url_variant_warned_for_test() -> bool {
    URL_VARIANT_WARNED.load(Ordering::Relaxed)
}

#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn __reset_url_variant_warn_for_test() {
    URL_VARIANT_WARNED.store(false, Ordering::Relaxed);
}

const IMAGE_DIMENSIONS_CAPACITY: std::num::NonZeroUsize =
    std::num::NonZeroUsize::new(256).expect("positive dimensions-cache capacity");

thread_local! {
    // Dimensions only, never raster pixels. This independent entry bound
    // does not borrow the decoded-image byte budget; failed probes cache no geometry.
    static IMAGE_DIMENSIONS: std::cell::RefCell<lru::LruCache<crate::ImageHash, Option<openapp_geo::Size>>> =
        std::cell::RefCell::new(lru::LruCache::new(IMAGE_DIMENSIONS_CAPACITY));
}

impl ImageSource {
    /// The URL of a [`ImageSource::Url`] source, or `None` for every other
    /// variant (bytes, a path, a decoded image). Only a URL source is fetched
    /// by the asynchronous loader.
    pub fn as_url(&self) -> Option<&url::Url> {
        match self {
            ImageSource::Url(u) => Some(u),
            ImageSource::Bytes(_) | ImageSource::Path(_) | ImageSource::Image(_) => None,
        }
    }

    /// Native dimensions from encoded headers or a predecoded image, without
    /// rasterizing pixels. URL metadata is supplied by the async source loader.
    /// Unknown/broken sources have no intrinsic size or guessed aspect ratio.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn dimensions(&self) -> Option<openapp_geo::Size> {
        if matches!(self, Self::Url(_)) {
            return None;
        }
        let key = crate::ImageHash::from_source(self);
        IMAGE_DIMENSIONS.with(|cache| {
            if let Some(size) = cache.borrow_mut().get(&key).copied() {
                return size;
            }
            // Image::from_encoded_bytes checks header dimensions and the decode
            // budget before rasterization; reuse that one decoder/cap path.
            let size = self.decode().ok().and_then(|image| {
                (image.width() > 0 && image.height() > 0).then_some(openapp_geo::Size {
                    width: image.width() as f32,
                    height: image.height() as f32,
                })
            });
            cache.borrow_mut().put(key, size);
            size
        })
    }

    /// Parse a URL string into an [`ImageSource::Url`].
    ///
    /// The `Url` variant's payload is `url::Url`, so without this
    /// constructor every caller wanting a network image source must take
    /// its own third-party `url` dependency just to build the value. The
    /// error is [`ImageUrlError::InvalidUrl`], naming the offending input
    /// (`url::ParseError` never crosses the public surface, policy P5).
    pub fn url(s: &str) -> Result<Self, ImageUrlError> {
        url::Url::parse(s)
            .map(Self::Url)
            .map_err(|e| ImageUrlError::InvalidUrl {
                input: s.to_owned(),
                reason: e.to_string(),
            })
    }

    /// Convert an **absolute** filesystem path into a `file://`
    /// [`ImageSource::Url`].
    ///
    /// This is the hermetic-fixture idiom: `file://` sources ride the full
    /// async URL image loader path (worker fetch → main-thread decode →
    /// `Signal` publish) with zero sockets, which is how the loader's own
    /// witnesses and `examples/image-gallery` exercise it. For an ordinary
    /// local image that does NOT need the async loader, use
    /// [`ImageSource::Path`] instead — it decodes synchronously.
    ///
    /// Errors with [`ImageUrlError::RelativePath`] when `path` is not
    /// absolute, because a relative path has no well-defined `file://`
    /// form, and with [`ImageUrlError::NoFileSystem`] on wasm32.
    pub fn file_url(path: &Path) -> Result<Self, ImageUrlError> {
        // `url` compiles out `Url::from_file_path` on wasm32 (no OS paths
        // there), so the wasm arm errs instead of not compiling.
        #[cfg(not(target_arch = "wasm32"))]
        {
            url::Url::from_file_path(path).map(Self::Url).map_err(|()| {
                ImageUrlError::RelativePath {
                    path: path.to_owned(),
                }
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(ImageUrlError::NoFileSystem {
                path: path.to_owned(),
            })
        }
    }

    /// Decode this source into a painter-facing [`Image`].
    ///
    /// Per-variant routing:
    ///
    /// - [`Self::Bytes`] → [`Image::from_encoded_bytes`] (the canonical
    ///   PNG / JPEG / WebP decode path).
    /// - [`Self::Path`] → `std::fs::read` + [`Image::from_encoded_bytes`].
    /// - [`Self::Url`] → [`ImageDecodeError::PendingAsync`] + a one-shot
    ///   [`log::warn!`]. A network source cannot be fetched synchronously
    ///   from this layer, so a *direct* `decode()` on a `Url` is the
    ///   low-level sync-fallback contract; widgets instead route `Url`
    ///   sources through the `openapp-widgets` URL image loader (fetch on a
    ///   worker, decode on the main thread at arrival), which never calls
    ///   this arm.
    /// - [`Self::Image`] → the carried [`Image`] (zero-cost clone of the handle).
    pub fn decode(&self) -> Result<Image, ImageDecodeError> {
        match self {
            Self::Bytes(b) => Image::from_encoded_bytes(b),
            Self::Path(p) => {
                let bytes = std::fs::read(p).map_err(ImageDecodeError::Io)?;
                Image::from_encoded_bytes(&bytes)
            }
            Self::Url(_) => {
                // One-shot warn per process — see URL_VARIANT_WARNED.
                if URL_VARIANT_WARNED
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    log::warn!(
                        target: "openapp::paint",
                        "ImageSource::decode() was called synchronously on a Url source, \
                         which cannot be fetched from this layer; route Url sources through \
                         the openapp-widgets URL image loader instead."
                    );
                }
                Err(ImageDecodeError::PendingAsync)
            }
            Self::Image(img) => Ok(img.clone()),
        }
    }

    /// Return a stable content-hash for cache keying.
    ///
    /// Hashes the variant discriminant + the variant's content under
    /// `std::hash::DefaultHasher`. The hash identity is stable within a
    /// single Rust toolchain version; across toolchain upgrades the
    /// identity may drift (documented contract).
    ///
    /// - `Bytes` hashes the slice contents (collision-resistant for the
    ///   typical PNG / JPEG corpus; identical bytes → identical hash).
    /// - `Path` hashes the path string (NOT the file contents — the path
    ///   IS the identity; callers who want content-keyed caching wrap
    ///   the path in `Bytes` after a one-shot read).
    /// - `Url` hashes the URL string.
    /// - `Image` hashes the Skia image's unique ID (`unique_id()`),
    ///   which is stable for the lifetime of the `skia_safe::Image`
    ///   handle.
    pub fn content_hash(&self) -> [u8; 32] {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match self {
            Self::Bytes(b) => {
                0u8.hash(&mut h);
                b.as_ref().hash(&mut h);
            }
            Self::Path(p) => {
                1u8.hash(&mut h);
                p.hash(&mut h);
            }
            Self::Url(u) => {
                2u8.hash(&mut h);
                u.as_str().hash(&mut h);
            }
            Self::Image(img) => {
                3u8.hash(&mut h);
                // The wrapped handle's Skia unique id (0 for the undecoded
                // placeholder, which is never a distinct cache identity).
                // Without the `skia` backend every handle is the empty
                // placeholder: one identity. The variant itself is feature-free.
                #[cfg(feature = "skia")]
                img.skia
                    .as_ref()
                    .map(|img| img.unique_id())
                    .unwrap_or(0)
                    .hash(&mut h);
                #[cfg(not(feature = "skia"))]
                {
                    let _ = img;
                    0u32.hash(&mut h);
                }
            }
        }
        let v = h.finish();
        // Pack the u64 across the 32-byte buffer; remaining bytes pad
        // with the bit-rotated value so different DefaultHasher outputs
        // remain distinguishable across the full key buffer.
        let mut out = [0u8; 32];
        for (i, chunk) in out.chunks_mut(8).enumerate() {
            let mixed = v.rotate_left((i as u32) * 13);
            chunk.copy_from_slice(&mixed.to_le_bytes());
        }
        out
    }
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_paint::image_source::url_warning",
        Affinity::AnyThread,
        &["openapp_paint::image_source::URL_VARIANT_WARNED"],
        __reset_url_variant_warn_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_warning_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        URL_VARIANT_WARNED.store(true, Ordering::Relaxed);
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_paint::image_source::url_warning"])
            .unwrap();
        assert!(!URL_VARIANT_WARNED.load(Ordering::Relaxed));
    });
}
