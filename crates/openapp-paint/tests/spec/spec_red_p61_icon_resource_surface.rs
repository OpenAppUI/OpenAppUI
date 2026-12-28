//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.1 App Primitives,
//! work-area C1-icon (the `Icon` resource + SVG usvg→Skia render pipeline).
//!
//! **EXPECTED TO FAIL until phase6.1 p61-11 lands the `Icon` resource in
//! `crates/openapp-paint/src/icon.rs` (`Icon::from_svg_bytes` /
//! `Icon::from_svg_str`, the resolution-independent retained vector + the
//! per-`(size, scale_factor)` rasterize-and-cache path, and the explicit
//! `.tint(Color)` monochrome-mask channel) plus the `src/lib.rs` re-exports.**
//!
//! # Gap (file:line — re-derived on the current tree @ 142b10c5)
//!
//! `DECISIONS.md` §D-C1 reverses P4.13 part-(b): an `Icon` *resource* now lands
//! in `openapp-paint` (sibling to [`openapp_paint::ImageSource`], the rasterizable
//! asset whose home crate is `openapp-paint` per §Crate layering). Today:
//!   - there is NO `pub struct Icon` / `src/icon.rs` in `openapp-paint`
//!     (`grep -rn "struct Icon" crates/openapp-paint/src` returns nothing; the
//!     only resource asset is `ImageSource` at `src/image_source.rs:59`);
//!   - there is NO SVG/vector pipeline anywhere in `openapp-paint`
//!     (`grep -rin "usvg\|svg\|from_svg" crates/openapp-paint/src` returns
//!     nothing — confirmed the only "SVG" mentions in the repo are a future
//!     *output* backend, not icon *input*);
//!   - `src/lib.rs` (the `pub use` block at lines 25-63) declares no `icon`
//!     module / `Icon` re-export.
//! Re-derived comment-stripped (the AP#15 idiom — a signature appearing only
//! inside a doc-comment must NOT false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield API
//! surface that has no symbol to link against yet (direct precedent in THIS
//! crate: `tests/spec_red_arch-s7-paint-core.rs`; sibling phase6.1 shape:
//! `crates/openapp-platform-services/tests/misc_4/spec_red_p61_app_dir_helper_surface.rs`).
//! It uses only `std::fs`, so it compiles today with no new API named and no
//! new dependency. A missing target file is read as `""` (NOT `.expect()`-ed)
//! so each failure lands at its genuine source-presence claim ("the spec'd
//! symbol is absent"), never a file-not-found panic.
//!
//! The BEHAVIORAL observables (DECISIONS §D-C1: (1) parse an SVG with a known
//! shape, render at scale 1.0 and 2.0, assert the rasterized buffer has the
//! expected non-transparent pixels at the expected device coords —
//! resolution-independence; (2) a `.tint(RED)` monochrome render produces
//! RED-channel pixels where the SVG had fills [mask behavior] while an untinted
//! multicolor render preserves authored colors) are authored by the EXECUTION
//! maker when the symbol exists — see card p61-11. This witness guards the
//! SHAPE so the frozen surface can't drift.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p61-11** greens this by landing `src/icon.rs` with:
//!   - `pub struct Icon` (retains the parsed vector tree — `usvg::Tree`, the
//!     ONE user-approved new dependency, parser-only via `--no-default-features`
//!     so no fontdb/rustybuzz/ttf-parser/tiny-skia-rasterizer is pulled);
//!   - `pub fn from_svg_bytes(bytes: &[u8]) -> Result<Icon, ...>` and
//!     `pub fn from_svg_str(svg: &str) -> Result<Icon, ...>` (parse → retain);
//!   - the per-`(size, scale_factor)` rasterize-and-cache path that walks the
//!     `usvg::Tree` (`Node::{Group,Path}` → `tiny_skia_path::Path::segments()`
//!     → `skia_safe::Path::{move_to,line_to,quad_to,cubic_to,close}` → the
//!     existing `skia_safe` canvas; NO tiny-skia rasterizer);
//!   - the explicit `pub fn tint(self, color: Color) -> Self` monochrome-mask
//!     channel (set → all fills replaced by the tint; unset → multicolor
//!     pass-through);
//! plus `src/lib.rs` `pub mod icon;` and the crate-root `pub use icon::{Icon, ...}`.
//! Reverting that module / the re-exports re-REDs every assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p61-11 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; work-area
//! C1-icon, card p61-11). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-C1 + §D-DEP + §Crate
//! layering (home crate = `openapp-paint`). Sibling shape:
//! `crates/openapp-platform-services/tests/misc_4/spec_red_p61_app_dir_helper_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case this witness is RED for — a missing file IS the
/// absence the gap asserts, so we map it to `""` rather than `.expect()`-ing).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature that appears ONLY inside a doc-comment can not false-green a
/// source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so substring matching is
/// robust to rustfmt line-wrapping of multi-arg signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized `src/icon.rs` (empty until it exists).
fn icon_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/icon.rs")))
}

/// Comment-stripped + whitespace-normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// SPEC-RED (a): `pub struct Icon` exists in `src/icon.rs`.
#[test]
fn icon_struct_is_declared_per_decisions_d_c1() {
    let src = icon_src_code();
    assert!(
        src.contains("pub struct Icon"),
        "phase6.1 C1 (DECISIONS §D-C1) requires a `pub struct Icon` resource in \
         `crates/openapp-paint/src/icon.rs` (sibling to `ImageSource` at \
         `src/image_source.rs:59`; home crate = openapp-paint per §Crate layering). \
         Absent today (checked comment-stripped). Land card p61-11."
    );
}

// SPEC-RED (b): the glyph SVG constructor (`template`; was `from_svg_bytes`).
#[test]
// Re-pointed by card `icon-intent`: the SVG constructors now state the colour
// intent (`template` / `original`) and take text or bytes (`impl AsRef<[u8]>`),
// replacing `from_svg_bytes` / `from_svg_str`.
fn icon_template_constructor_is_declared_per_decisions_d_c1() {
    let src = icon_src_code();
    assert!(
        src.contains("pub fn template("),
        "phase6.1 C1 (DECISIONS §D-C1) requires an SVG constructor (parse → retained \
         vector tree via usvg parser-only) in `src/icon.rs`; since icon-intent the glyph \
         one is `Icon::template(impl AsRef<[u8]>)`. Absent (checked comment-stripped)."
    );
}

// SPEC-RED (c): the artwork SVG constructor (`original`; was `from_svg_str`).
#[test]
fn icon_original_constructor_is_declared_per_decisions_d_c1() {
    let src = icon_src_code();
    assert!(
        src.contains("pub fn original("),
        "phase6.1 C1 (DECISIONS §D-C1) requires an SVG constructor (parse → retained \
         vector tree via usvg parser-only) in `src/icon.rs`; since icon-intent the artwork \
         one is `Icon::original(impl AsRef<[u8]>)`. Absent (checked comment-stripped)."
    );
}

// SPEC-RED (d): the explicit `.tint(Color)` monochrome-mask channel.
#[test]
fn icon_tint_channel_is_declared_per_decisions_d_c1() {
    let src = icon_src_code();
    let has_tint = src.contains("pub fn tint(self, color: Color)")
        || src.contains("pub fn tint(self, tint: Color)")
        || src.contains("pub fn tint(mut self, color: Color)")
        || src.contains("pub fn tint(mut self, tint: Color)");
    assert!(
        has_tint,
        "phase6.1 C1 (DECISIONS §D-C1) requires an explicit `Icon::tint(Color) -> Self` \
         monochrome-mask channel (set → SVG fills replaced by the tint as an alpha mask; \
         unset → multicolor pass-through). No `pub fn tint(self, ...: Color)` found in \
         `src/icon.rs` today (checked comment-stripped). Land card p61-11."
    );
}

// SPEC-RED (e): the resolution-independent per-(size, scale_factor) raster cache.
// The decision binds rasterize-per-(size, scale_factor) with a cache; this guard
// pins that the icon module names a scale-aware raster cache path (the symbol
// integrates with the existing scale-factor/pixel-snap machinery on PaintCtx).
#[test]
fn icon_rasterizes_per_scale_factor_with_cache_per_decisions_d_c1() {
    let src = icon_src_code();
    let scale_aware = src.contains("scale_factor");
    let cached = src.contains("cache") || src.contains("Cache");
    assert!(
        scale_aware && cached,
        "phase6.1 C1 (DECISIONS §D-C1) requires `Icon` to retain the vector and rasterize \
         per `(size, scale_factor)` into a Skia image/picture cached by key (resolution-\
         independence; integrates with the existing scale-factor/pixel-snap machinery on \
         PaintCtx). Today src/icon.rs: names-scale_factor={scale_aware}, names-cache={cached} \
         (checked comment-stripped). Land card p61-11."
    );
}

// SPEC-RED (f): lib.rs declares the module + re-exports `Icon`.
#[test]
fn lib_reexports_icon_per_crate_root_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod icon");
    let reexports = src.contains("pub use icon::") && src.contains("Icon");
    assert!(
        has_mod && reexports,
        "phase6.1 C1 requires `src/lib.rs` to `pub mod icon;` and `pub use icon::{{Icon, ...}}` \
         at the crate root, mirroring `pub use image_source::{{ImageDecodeError, ImageSource}};` \
         (lib.rs:43). Today: pub-mod-icon={has_mod}, reexports-Icon={reexports} (checked \
         comment-stripped). Land card p61-11."
    );
}
