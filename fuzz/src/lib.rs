//! `openapp-fuzz` — workspace-root cargo-fuzz library.
//!
//! This lib exposes the SUTs the three fuzz targets exercise:
//! - [`error`] / [`model`] / [`grapheme`] / [`gap_buffer`] —
//!   re-mounted from `crates/openapp-text/src/*.rs` via `#[path]`.
//! - [`ime`] — re-mounted from `crates/openapp-platform/src/ime.rs`.
//!
//! ## Why a lib + `#[path]` re-mount?
//!
//! Per the rationale in `Cargo.toml`'s `[dependencies]` block, this
//! crate cannot path-dep on `openapp-text` or `openapp-platform`
//! directly because both transitively activate `openapp-paint/skia`,
//! whose C++ symbols (`SkPathOps::Op`, `SkJpegDecoder::Decode`, etc.)
//! don't link under cargo-fuzz's RUSTFLAGS (`-Cpasses=sancov-module
//! -Zsanitizer=address -Ccodegen-units=1`). The host's prebuilt skia
//! archive lacks the `pathops` + `jpeg` C++ symbol set, and cargo-fuzz's
//! sanitizer-coverage build retains them in the `.rlib` instead of
//! letting LTO drop them.
//!
//! The `#[path]` re-mount keeps the source byte-for-byte canonical —
//! every line of `crates/openapp-text/src/gap_buffer.rs` (the SUT
//! the `text_model_replace` target exercises) and
//! `crates/openapp-platform/src/ime.rs` (the SUT the `ime_state_machine`
//! target exercises) is shared between the production crate and this
//! fuzz crate. The `crate::*` paths resolve here because the four files
//! mount as top-level modules, mirroring the openapp-text crate's lib
//! layout.
//!
//! When/if `skia-safe`'s prebuilt archive ships a fuzz-compatible
//! release that resolves the missing-symbol issue, this crate can
//! switch to ordinary path-deps (`openapp-text = { path = ..., }`,
//! `openapp-platform = { path = ..., }`).

#![allow(dead_code)]
// The fuzz binaries import only what they need;
// remaining items are SUT surface for future
// expansion (e.g. the `EditHistory` wrapper or
// `ImeTransition` introspection).

// The `#[path]`-re-mounted source files contain `[crate::*]` doc links
// that originally pointed at items in `openapp-text` / `openapp-platform`.
// In this crate's namespace, `crate::*` resolves to `openapp_fuzz::*` —
// some of those linked items aren't re-mounted here (e.g.
// `EditHistory`, `Window::set_ime_cursor_area`). Suppress the
// intra-doc-link warnings; the canonical doc lives in the openapp-text
// + openapp-platform crates.
#![allow(rustdoc::broken_intra_doc_links)]

// ── Minimal shims (NOT `#[path]` re-mounts) ──────────────────────────
//
// The `#[path]`-mounted source files below grew cross-module deps that
// the fuzz crate cannot satisfy without re-introducing the
// `openapp-paint/skia` link problem (see the Cargo.toml rationale):
//
//   - `model.rs` / `gap_buffer.rs` import `crate::caret::{BytePos,
//     CaretPos}`. The real `caret.rs` pulls `openapp-signals` /
//     `openapp-trace` / `openapp-widget` (heavy + skia-tainted), but the
//     ONLY items the mounted text modules actually reference are the two
//     byte/USV newtypes. We define a `caret` shim carrying ONLY those
//     two, matching the canonical shape byte-for-byte
//     (`crates/openapp-text/src/caret.rs:218-240`):
//         #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
//         pub struct CaretPos(pub usize);
//         pub struct BytePos(pub usize);
//     so the mounted `model.rs` / `gap_buffer.rs` compile UNCHANGED.
//
//   - `ime.rs` imports `crate::event::UiEvent`. The real `event.rs`
//     (`crates/openapp-platform/src/event.rs:53-165`) declares a large
//     `#[non_exhaustive] #[derive(Clone, Debug)] enum UiEvent`, but the
//     ONLY variant `ime.rs` constructs in code is
//     `ImeCompositionTruncated { original_len: usize, truncated_len:
//     usize }` (returned from `take_truncation_event`). The `event` shim
//     defines a single-variant `UiEvent` with the matching derives +
//     field shape so `ime.rs` compiles UNCHANGED.
//
// These shims are the same "define only what the mounted SUT references"
// discipline the existing `#[path]` seam uses; they keep the SUT byte-
// for-byte canonical while severing the heavy transitive dep.

/// Shim for `crate::caret` — see the module-level comment above. Carries
/// ONLY the two type-safe-unit newtypes the mounted `model.rs` /
/// `string_model.rs` reference, with the canonical derive set + public
/// `.0` field (`crates/openapp-text/src/caret.rs:218-240`).
pub mod caret {
    /// USV-counted caret position. Matches the canonical
    /// `crates/openapp-text/src/caret.rs` `CaretPos` shape: tuple newtype
    /// over `usize` with a public field and the full derive set.
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct CaretPos(pub usize);

    /// Byte offset into a text model. Matches the canonical `BytePos`
    /// shape (same file, same derive set, public field).
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct BytePos(pub usize);
}

/// Shim for `crate::event` — see the module-level comment above. Carries
/// ONLY the single `UiEvent` variant the mounted `ime.rs` constructs.
pub mod event {
    /// Minimal stand-in for `openapp_platform::event::UiEvent`. The real
    /// enum (`crates/openapp-platform/src/event.rs`) is large +
    /// `#[non_exhaustive]` with `#[derive(Clone, Debug)]`; the mounted
    /// `ime.rs` only ever names `ImeCompositionTruncated`, so the shim
    /// reproduces that one variant with the matching field shape +
    /// derives. (`#[non_exhaustive]` is intentionally omitted — the shim
    /// is local, so no downstream-add concern applies.)
    #[derive(Clone, Debug)]
    pub enum UiEvent {
        /// An IME composition string exceeded the byte cap and was
        /// truncated. Field shape matches
        /// `crates/openapp-platform/src/event.rs:156-165`.
        ImeCompositionTruncated {
            /// Byte length of the original (untruncated) composition.
            original_len: usize,
            /// Byte length after char-boundary truncation.
            truncated_len: usize,
        },
    }
}

#[path = "../../crates/openapp-text/src/error.rs"]
pub mod error;

#[path = "../../crates/openapp-text/src/grapheme.rs"]
pub mod grapheme;

#[path = "../../crates/openapp-text/src/model.rs"]
pub mod model;

// Was: `string_model.rs` (`impl TextModel for String`), retired by w5-90;
// the plain model is the owned `GapBuffer`.
// `gap_buffer.rs` clamps composition ranges through this module.
#[path = "../../crates/openapp-text/src/composition_range.rs"]
pub(crate) mod composition_range;

#[path = "../../crates/openapp-text/src/gap_buffer.rs"]
pub mod gap_buffer;

#[path = "../../crates/openapp-platform/src/ime.rs"]
pub mod ime;

// ── i18n airtight fuzz SUTs (i18n-airtight-gates) ──────────────────────
//
// The PURE locale modules from `openapp-i18n`. Their only deps are
// `openapp-geo` / `unic-langid` / `icu_locale` (skia-free leaves added as
// ordinary fuzz deps — see Cargo.toml), so they mount cleanly with NO link
// dodge. `crate::bridge::*` resolves here because both mount as top-level
// modules mirroring the openapp-i18n crate layout (the fixed `negotiation.rs`
// calls `crate::bridge::language_identifier_prefix`).

#[path = "../../crates/openapp-i18n/src/bridge.rs"]
pub mod bridge;

#[path = "../../crates/openapp-i18n/src/negotiation.rs"]
pub mod negotiation;

// The Q4 bridges are `pub(crate)` in the non-test build arm (`bridge.rs` gates a
// `pub` re-exposure only under `test` / `feature = "__test-support"`, neither of
// which this fuzz crate enables). Re-expose thin `pub` wrappers so the
// `fuzz_i18n_bridges` BIN (a separate crate) can drive them.

/// `pub` wrapper over the `pub(crate)` [`bridge::to_langid`] for the fuzz bin.
pub fn fuzz_to_langid(loc: &openapp_geo::Locale) -> unic_langid::LanguageIdentifier {
    bridge::to_langid(loc)
}

/// `pub` wrapper over the `pub(crate)` [`bridge::to_icu_locale`] for the fuzz bin.
pub fn fuzz_to_icu_locale(loc: &openapp_geo::Locale) -> icu_locale::Locale {
    bridge::to_icu_locale(loc)
}
