//! Opaque font (typeface) handle + decode entry point.
//!
//! Mirrors [`crate::Image`]: a foreign-type-clean wrapper around a
//! `pub(crate) skia_safe::Typeface`, constructed from encoded TTF/OTF
//! bytes via Skia's `FontMgr`. The public construction surface takes
//! encoded-byte slices only; no `skia_safe::*` type appears in any
//! `pub` signature (the foreign-type discipline — the same
//! pattern [`crate::Image`] uses for its Skia storage).
//!
//! # Why a font handle lives in `openapp-paint`, not `openapp-text`
//!
//! `openapp-text` (which owns [`FontCollection`](../../openapp_text/struct.FontCollection.html)
//! and the shaper) depends on `openapp-style`, and `openapp-style`'s
//! hot-reload producer `watched_font` re-exports THIS type as the
//! payload of `openapp_style::FontHandle`. A font handle hosted in
//! `openapp-text` would therefore force `openapp-style → openapp-text`,
//! closing the very `openapp-style ↔ openapp-text` dependency cycle the
//! typography-enum split was created to break. `openapp-paint` is the
//! only Skia-capable crate BELOW `openapp-style` in the graph, so the
//! standalone typeface handle lives here alongside [`crate::Image`].

use core::fmt;
#[cfg(feature = "skia")]
mod collection_member;

/// A decoded, validated font face (typeface) loaded from encoded
/// TTF/OTF bytes.
///
/// Consumed by `openapp_style::watched_font` (which wraps it as the
/// payload of `openapp_style::FontHandle`) and available to any future
/// single-font load path. The Skia-backed storage is `pub(crate)` so
/// the shaper / painter can reach the underlying `skia_safe::Typeface`
/// without leaking it onto the public surface (foreign-type discipline
/// — see the module docs).
///
/// Cloning is cheap: `skia_safe::Typeface` is a reference-counted
/// `RCHandle`, so a `Font` clone shares the same underlying face.
#[derive(Clone)]
pub struct Font {
    /// Crate-private validated typeface, always present on a Skia Font.
    /// The no-Skia decoder returns an error before constructing any Font.
    #[cfg(feature = "skia")]
    pub(crate) skia: skia_safe::Typeface,
    #[cfg(not(feature = "skia"))]
    _marker: core::marker::PhantomData<()>,
}

impl Font {
    /// Decode + validate an in-memory encoded font byte slice (TTF/OTF)
    /// via Skia's `FontMgr`.
    ///
    /// Mirrors [`crate::Image::from_encoded_bytes`]: the byte slice is
    /// copied into a Skia `Data` handle and parsed by the platform font
    /// manager. On success the returned [`Font`] owns a validated
    /// typeface; on failure (`FontMgr::new_from_data` returned `None` —
    /// truncated file, malformed table directory, unsupported flavor)
    /// it returns [`crate::PaintError::InvalidFont`] with a diagnostic
    /// string.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, crate::PaintError> {
        Self::from_bytes_at_index(bytes, 0)
    }

    /// Decode one exact face from encoded TTF/OTF or TTC collection bytes.
    ///
    /// `index` is zero-based; a standalone font has only member zero. Invalid
    /// bytes, absent members and indices outside the native range return
    /// [`crate::PaintError::InvalidFont`], never another member or a panic.
    /// The returned opaque face uses the same manager and registration path as
    /// [`Self::from_bytes`]. Without `skia`, decoding returns InvalidFont.
    #[cfg(feature = "skia")]
    pub fn from_bytes_at_index(bytes: &[u8], index: usize) -> Result<Self, crate::PaintError> {
        if index > i32::MAX as usize {
            return Err(crate::PaintError::InvalidFont(
                "font collection index exceeds the native range".into(),
            ));
        }
        // CoreText-backed Skia rejects nonzero collection indices. Extract
        // only the selected container member, then use the SAME native decoder.
        // ttf-parser owns container validation; no second font manager is used.
        let member = if index != 0 && bytes.starts_with(b"ttcf") {
            Some(
                collection_member::standalone(bytes, index as u32).ok_or_else(|| {
                    crate::PaintError::InvalidFont("invalid font collection member".into())
                })?,
            )
        } else {
            None
        };
        let mgr = default_font_manager();
        let (data, native_index) = member
            .as_ref()
            .map_or((bytes, index), |data| (data.as_slice(), 0));
        let native_index = u32::try_from(native_index).map_err(|_| {
            crate::PaintError::InvalidFont("font collection index exceeds the native range".into())
        })?;
        match mgr.new_from_data(skia_safe::Data::new_copy(data), Some(native_index)) {
            Some(typeface) => Ok(Self { skia: typeface }),
            None => Err(crate::PaintError::InvalidFont(format!(
                "font decode failed for member {index} ({} bytes input)",
                bytes.len()
            ))),
        }
    }

    /// Compile-parity decoder; no font can be constructed without a renderer.
    #[cfg(not(feature = "skia"))]
    pub fn from_bytes_at_index(_bytes: &[u8], _index: usize) -> Result<Self, crate::PaintError> {
        Err(crate::PaintError::InvalidFont(
            "openapp-paint built without `skia` feature (no font manager)".into(),
        ))
    }

    /// The typeface's family name (e.g. `"Helvetica"`).
    ///
    /// A stable, content-derived observable: two different font files
    /// decode to `Font`s with different family names, so a hot-reload
    /// consumer can witness that a reload swapped the face. On a
    /// no-`skia` build this returns the empty string (no `Font` value
    /// can actually be constructed there — [`Self::from_bytes`] errors).
    #[cfg(feature = "skia")]
    pub fn family_name(&self) -> String {
        self.skia.family_name()
    }

    /// Non-skia stub — no typeface is ever held, so the family name is
    /// the empty string. Unreachable in practice ([`Self::from_bytes`]
    /// errors before a `Font` exists on a no-`skia` build).
    #[cfg(not(feature = "skia"))]
    pub fn family_name(&self) -> String {
        String::new()
    }
}

impl fmt::Debug for Font {
    /// Hand-written (not derived) because `skia_safe::Typeface` does not
    /// implement `Debug`. Prints the family name — the one cheap,
    /// stable, human-meaningful observable — so `Font` satisfies the
    /// `T: Debug` bound `openapp_signals::Signal::set` requires without
    /// dumping opaque Skia internals.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "skia")]
        {
            f.debug_struct("Font")
                .field("family_name", &self.family_name())
                .finish()
        }
        #[cfg(not(feature = "skia"))]
        {
            f.debug_struct("Font").finish_non_exhaustive()
        }
    }
}

#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;
    use crate::test_support::fixtures::host_font_bytes;

    #[test]
    fn from_bytes_decodes_a_valid_host_font() {
        let Some(bytes) = host_font_bytes("Helvetica") else {
            eprintln!("no host font available; skipping");
            return;
        };
        let font = Font::from_bytes(&bytes).expect("valid host font bytes decode");
        assert!(
            !font.family_name().is_empty(),
            "a decoded host font must expose a non-empty family name"
        );
    }

    #[test]
    fn from_bytes_rejects_garbage() {
        let err = Font::from_bytes(b"not a font at all").expect_err("garbage must not decode");
        assert!(
            matches!(err, crate::PaintError::InvalidFont(_)),
            "garbage bytes must surface PaintError::InvalidFont, got {err:?}"
        );
        // Display carries the §14.1 diagnostic vocabulary.
        assert!(format!("{err}").contains("invalid font"));
    }

    #[test]
    fn debug_prints_family_name_not_opaque_skia() {
        let Some(bytes) = host_font_bytes("Helvetica") else {
            return;
        };
        let font = Font::from_bytes(&bytes).expect("decode");
        let dbg = format!("{font:?}");
        assert!(
            dbg.contains("Font") && dbg.contains("family_name"),
            "got {dbg}"
        );
    }
}

/// Internal renderer bridge; backend consumers share the validated face.
/// App-facing Font signatures contain no native Skia type.
#[cfg(feature = "skia")]
pub(crate) fn font_typeface(font: &Font) -> &skia_safe::Typeface {
    &font.skia
}

/// Internal renderer service: one immutable platform font manager per render thread.
/// Clones retain the service; decoding and collection construction share it.
#[cfg(feature = "skia")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn default_font_manager() -> skia_safe::FontMgr {
    thread_local! {
        // Retained immutable backend service, not fixture-owned installed font state.
        static MANAGER: skia_safe::FontMgr = skia_safe::FontMgr::new();
    }
    MANAGER.with(Clone::clone)
}
