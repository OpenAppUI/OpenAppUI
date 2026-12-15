//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.1 App Primitives,
//! work-area C1-icon (the standalone `Icon` display widget + tint channel).
//!
//! **EXPECTED TO FAIL until phase6.1 p61-12 lands the `Icon` display widget
//! in `crates/openapp-widgets/src/icon.rs` (the `icon(Icon)` free function +
//! `Icon` widget struct with `.size(w, h)` / `.tint(Color)`) plus the
//! `src/lib.rs` re-export.**
//!
//! # Gap (file:line — re-derived on the current tree @ 142b10c5)
//!
//! `DECISIONS.md` §D-C1 ships the standalone glyph widget RD6 said didn't exist
//! ("there is no `Icon` widget" — `ARCHITECTURE.md:7084`, re-derived verbatim on
//! this tree). Today:
//!   - there is NO `src/icon.rs` widget module in `openapp-widgets`
//!     (`ls crates/openapp-widgets/src/icon.rs` → absent; the only `icon`
//!     mentions are commented/deferred — `WIDGETS.md:130-131` Button::icon, and
//!     stale doc-drift `Icon::Bold` / `segment_with_icon`);
//!   - `src/lib.rs` (the `pub use` block) declares no `icon` module / `icon`
//!     free-fn / `Icon` widget re-export. The closest sibling is the `Image`
//!     display widget (`pub use image::{Image, ImageFit};` at lib.rs:368).
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must NOT
//! false-green a source-presence guard).
//!
//! NOTE — distinct from the paint-crate `Icon` RESOURCE: the resource
//! (`Icon::from_svg_*`, parse + per-scale raster) lives in `openapp-paint`
//! (witness `crates/openapp-paint/tests/spec/spec_red_p61_icon_resource_surface.rs`,
//! card p61-11). THIS witness pins the *display widget* surface in
//! `openapp-widgets` (card p61-12), which consumes the paint resource. The
//! widget re-uses the resource `Icon` type; the widget struct is the renderable
//! that holds an `openapp_paint::Icon` + size + tint and paints it.
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface with
//! no symbol to link against yet (direct precedent in THIS crate:
//! `tests/spec_red_widgets-catalog-controls_1.rs`; sibling phase6.1 shape:
//! `tests/spec_red_p61_stack_api.rs`). It uses only `std::fs`, so it compiles
//! today with no new API named. A missing target file reads as `""` (NOT
//! `.expect()`-ed) so each failure lands at its genuine source-presence claim.
//!
//! The BEHAVIORAL observable (DECISIONS §D-C1: an `icon(Icon).size(w,h)` widget
//! lays out and paints the glyph within its bounds; `.tint(theme color)` masks
//! it monochrome) is authored by the EXECUTION maker when the symbol exists —
//! see card p61-12. This witness guards the SHAPE so the surface can't drift.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **p61-12** greens this by landing `src/icon.rs` with:
//!   - `pub fn icon(icon: openapp_paint::Icon) -> Icon` (the free-fn constructor,
//!     mirroring `pub fn image(...)`);
//!   - `pub struct Icon` (the widget) with builders
//!     `pub fn size(self, w: f32, h: f32) -> Self` and
//!     `pub fn tint(self, color: Color) -> Self`, plus the `Renderable::paint`
//!     body that draws the resource at the widget's resolved bounds + scale;
//! plus `src/lib.rs` `pub mod icon;` and the crate-root `pub use icon::{icon, Icon};`.
//! Reverting the module / re-exports re-REDs every assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p61-12 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.1-AppPrimitives/INDEX.md` (RED-test registry; work-area
//! C1-icon, card p61-12). Binding decisions:
//! `docs/build/phase6.1-AppPrimitives/DECISIONS.md` §D-C1 + §Crate layering
//! (home crate = `openapp-widgets`). Sibling shape: `tests/spec_red_p61_stack_api.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case — a missing file IS the absence the gap asserts).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence can not
/// false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + normalized `src/icon.rs` (empty until it exists).
fn icon_widget_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/icon.rs")))
}

/// Comment-stripped + normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// SPEC-RED (a): the `icon(...)` free-fn constructor exists.
#[test]
fn icon_widget_free_fn_is_declared_per_decisions_d_c1() {
    let src = icon_widget_src_code();
    assert!(
        src.contains("pub fn icon("),
        "phase6.1 C1 (DECISIONS §D-C1) requires a standalone `icon(Icon)` display-widget \
         constructor in `crates/openapp-widgets/src/icon.rs` (mirroring `pub fn image(...)`; \
         the glyph widget RD6 at ARCHITECTURE.md:7084 said didn't exist). Absent today \
         (checked comment-stripped). Land card p61-12."
    );
}

// SPEC-RED (b): the `Icon` widget struct exists.
#[test]
fn icon_widget_struct_is_declared_per_decisions_d_c1() {
    let src = icon_widget_src_code();
    assert!(
        src.contains("pub struct Icon"),
        "phase6.1 C1 (DECISIONS §D-C1) requires a `pub struct Icon` display widget in \
         `src/icon.rs` (the renderable that holds an `openapp_paint::Icon` + size + tint). \
         Absent today (checked comment-stripped). Land card p61-12."
    );
}

// SPEC-RED (c): the widget's size channel. Originally an inherent
// `.size(w, h)` builder; re-pointed by card `icon-aspect-size`: the channel is
// `impl Sizable for Icon` (`.width(..)` / `.height(..)`), whose one box the
// layout engine solves with the resource's intrinsic aspect ratio (the icon's
// `layout_style()` sets `aspect_ratio`) — and the second, non-deriving size API
// must not come back beside it.
#[test]
fn icon_widget_size_builder_is_declared_per_decisions_d_c1() {
    let src = icon_widget_src_code();
    assert!(
        src.contains("impl openapp_widget::Sizable for Icon")
            || src.contains("impl Sizable for Icon"),
        "phase6.1 C1 (DECISIONS §D-C1) requires a size channel for the display widget. \
         Since card `icon-aspect-size` that channel is `impl Sizable for Icon`; none found \
         in `src/icon.rs` (checked comment-stripped)."
    );
    assert!(
        src.contains("aspect_ratio = Some("),
        "the icon's `layout_style()` must hand the engine its intrinsic aspect ratio \
         (`style.aspect_ratio = Some(..)`), so one declared axis derives the other; none \
         found in `src/icon.rs` (checked comment-stripped)."
    );
    assert!(
        !src.contains("pub fn size("),
        "`Icon::size(w, h)` is a second size API beside `Sizable` that derives no axis \
         (card `icon-aspect-size` deleted it); `src/icon.rs` declares one again."
    );
}

// SPEC-RED (d): the widget's glyph colour channel. Originally an inherent
// `.tint(Color)` builder; re-pointed by card `lcd-icon-styled` (style axes): the
// channel is the PROPERTIES axis — `impl Styleable for Icon`, whose reactive
// `.color(..)` is the top rung of the resource's colour ladder — and the
// informal inherent builder must not come back beside it.
#[test]
fn icon_widget_tint_builder_is_declared_per_decisions_d_c1() {
    let src = icon_widget_src_code();
    assert!(
        src.contains("impl Styleable for Icon"),
        "phase6.1 C1 (DECISIONS §D-C1) requires a colour channel for the display widget's \
         glyph (monochrome theme glyph). Since the style-axes refactor that channel is \
         `impl Styleable for Icon` (`.color(..)`); none found in `src/icon.rs` \
         (checked comment-stripped)."
    );
    assert!(
        !src.contains("pub fn tint("),
        "`Icon::tint` is an informal style builder beside `Styled::color` (owner ruling \
         2026-09-18: only the three style axes); `src/icon.rs` declares one again."
    );
}

// SPEC-RED (e): lib.rs declares the module + re-exports `icon` + `Icon`.
#[test]
fn lib_reexports_icon_widget_per_crate_root_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod icon");
    let reexports = src.contains("pub use icon::");
    assert!(
        has_mod && reexports,
        "phase6.1 C1 requires `src/lib.rs` to `pub mod icon;` and `pub use icon::{{icon, Icon}};` \
         at the crate root, mirroring `pub use image::{{Image, ImageFit}};` (lib.rs:368). \
         Today: pub-mod-icon={has_mod}, reexports={reexports} (checked comment-stripped). \
         Land card p61-12."
    );
}
