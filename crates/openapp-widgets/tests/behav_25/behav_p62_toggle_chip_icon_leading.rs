//! INTENTIONAL RED (source-presence) — Phase 6.2 App-Shell Foundations,
//! work-area "icon-sweep" (card a). Extends the Phase 6.1 `Button::icon`
//! contract (p61-13) to its label-bearing control siblings — `ToggleButton`
//! and `Chip` — so a `.icon(glyph)` paints a LEADING icon to the LEFT of the
//! white label glyphs, shifting the label right, with a label-only control
//! painting NO icon pixels at the unshifted origin.
//!
//! # The behavioral observable this guards (authored at execution time)
//!
//! The band-aid-immune downstream observable — IDENTICAL in shape to the
//! shipped `tests/behav_p61_button_icon_position.rs` Leading case (REAL Skia
//! pixels read back from the production `Renderable::paint` / `Chip::paint_at`,
//! NOT a return value, getter, trace, or source text):
//!
//! 1. **Leading (ToggleButton + Chip):** `.icon(red_glyph)` painted through the
//!    GENUINE production paint body lays the RED-tinted glyph to the LEFT of the
//!    white label text — the icon's painted draw-rect ends LEFT of where the
//!    label glyphs begin.
//! 2. **Within bounds:** the icon and the label draw-rects both fall inside the
//!    control's resolved bounds (no overflow / clip).
//! 3. **Additive-only:** a label-only control (no `.icon(...)`) records NO red
//!    icon pixels and paints the label at the UNSHIFTED origin — the icon arm is
//!    fully short-circuited when the icon is `None`.
//!
//! # Why this witness is a SOURCE-PRESENCE guard (not the pixel test yet)
//!
//! `ToggleButton` and `Chip` carry NO `.icon()` builder today, so the pixel
//! observable above CANNOT be named — a test that called `ToggleButton::icon(..)`
//! would fail to COMPILE (a weaker, band-aid-able RED), not fail at a genuine
//! downstream assertion. Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` (the §"RED
//! tests on `main` are the point" contract) the honest RED for a not-yet-nameable
//! symbol is a SOURCE-PRESENCE guard: comment-stripped (so a doc-comment cannot
//! false-green it) grep for the planned production symbols, scoped to the exact
//! `impl`/paint regions where the wiring must land. This file uses only
//! `std::fs`, so it compiles today with no new API named; a missing region reads
//! as `""` (never `.expect()`-ed) so each failure lands at its genuine
//! source-presence claim. The EXECUTION maker authors the full pixel test
//! (mirroring `behav_p61_button_icon_position.rs` verbatim for both widgets) once
//! the symbols exist — exactly as p61-12's pixel witness followed
//! `spec_red_p61_icon_widget_surface.rs`.
//!
//! ## False-green trap closed (load-bearing scoping)
//!
//! `button.rs` ALREADY contains `pub fn icon(` (Button's builder, button.rs:730)
//! and `ctx.painter.draw_image(` (Button's paint icon arm, button.rs:1620). A
//! whole-file grep would therefore FALSE-GREEN the ToggleButton claims. The
//! guards below slice `button.rs` to the `impl ToggleButton { … }` builder block
//! and the `impl Renderable for ToggleButton { … }` paint block specifically, so
//! the assertions read ONLY ToggleButton's regions — never Button's. `Chip`
//! lives in its own file (`chip/chip_widget.rs`) with no pre-existing `icon`
//! builder or `draw_image`, so its guards read the whole file.
//!
//! # Gap (file:line — re-derived on the current tree)
//!
//! - `crates/openapp-widgets/src/button.rs:907-914` — the `impl ToggleButton`
//!   block carries an explicit `NOTE — … Button icon(…) builder … DEFERRED`
//!   comment; NO `pub fn icon` in the block. The ToggleButton paint body
//!   (`impl Renderable for ToggleButton`, button.rs:1011-1138) paints the label
//!   at the UNSHIFTED `label_origin` (button.rs:1109-1112) with NO `draw_image`
//!   icon arm.
//! - `crates/openapp-widgets/src/chip/chip_widget.rs` — `Chip` has NO `pub fn
//!   icon` builder and NO `icon` field; `Chip::paint_at` (chip_widget.rs:210-290)
//!   paints the label at the unshifted `bounds.origin.x + 12.0` (chip_widget.rs:247-250)
//!   with NO `draw_image` icon arm.
//! - `crates/openapp-widgets/src/lib.rs` — re-exports the `Icon` *display widget*
//!   (`pub use icon::{icon, Icon};`, lib.rs:389) but NOT the `openapp_paint::Icon`
//!   RESOURCE / `IconError` (the type the `.icon()` builders consume). No
//!   `openapp_paint::Icon` umbrella re-export today.
//! All re-derived comment-stripped (AP#15 idiom — a doc/comment occurrence must
//! NOT false-green a source-presence guard).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **"icon-sweep" a** mirrors `Button::icon` (p61-13) onto ToggleButton +
//! Chip:
//!   - `ToggleButton`/`Chip` gain an `Option<openapp_paint::Icon>` field + a
//!     `pub fn icon(self, icon: openapp_paint::Icon) -> Self` builder;
//!   - `layout`/intrinsic reserves `button_icon_box(font_size) + ICON_LABEL_GAP`
//!     so the icon does not eat label width;
//!   - the paint body gains the LEADING `draw_image` arm: rasterize the glyph via
//!     `Icon::rasterized_image(..)` and blit through the existing
//!     `Painter::draw_image`, shifting the label origin right by `icon_box + gap`;
//!   - `src/lib.rs` re-exports `openapp_paint::{Icon, IconError}` from the
//!     umbrella paint surface so callers can name the builder's argument.
//! Reverting any of these re-REDs the matching guard below; reverting the paint
//! placement (draw the icon at the label origin regardless) re-REDs the
//! execution maker's Leading left-of-label pixel assertions.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card "icon-sweep" a lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md` (RED-test registry;
//! work-area "icon-sweep", card a). Sibling shapes:
//! `tests/behav_p61_button_icon_position.rs` (the pixel observable this guards),
//! `tests/spec_red_p61_icon_widget_surface.rs` (the source-presence idiom).
//!
//! Run (single named target only — never the whole-crate suite, which carries an
//! intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --test behav_p62_toggle_chip_icon_leading
//! ```

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist (a missing file IS an absence the gap asserts — never `.expect()`-ed, so
/// a failure lands at the genuine source-presence claim, not a setup panic).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment / `// NOTE … DEFERRED`
/// occurrence cannot false-green a source-presence guard (AP#15 idiom).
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

/// Slice the (raw) source to the body of the FIRST top-level item whose header
/// line starts with `header` — e.g. `"impl ToggleButton {"` or
/// `"impl Renderable for ToggleButton {"`. Returns the substring from the header
/// up to (but not including) the next top-level item header (a line beginning at
/// column 0 with `impl `, `pub fn `, `pub struct `, `pub enum `, or `fn `), or to
/// end-of-file if none follows. Empty string if the header is absent.
///
/// This is the load-bearing false-green guard: `button.rs` holds BOTH `Button`
/// and `ToggleButton`; slicing by the exact `impl … ToggleButton` header reads
/// ONLY the ToggleButton region, so Button's pre-existing `pub fn icon` /
/// `draw_image` cannot satisfy a ToggleButton claim.
fn slice_top_level_item(src: &str, header: &str) -> String {
    // Top-level item starts (column 0). All such headers begin a line per the
    // crate's rustfmt layout.
    const STARTS: &[&str] = &["impl ", "pub fn ", "pub struct ", "pub enum ", "fn "];
    let lines: Vec<&str> = src.lines().collect();
    let mut start = None;
    for (idx, line) in lines.iter().enumerate() {
        if line.starts_with(header) {
            start = Some(idx);
            break;
        }
    }
    let Some(start) = start else {
        return String::new();
    };
    let mut end = lines.len();
    for (offset, line) in lines.iter().enumerate().skip(start + 1) {
        if STARTS.iter().any(|s| line.starts_with(s)) {
            end = offset;
            break;
        }
    }
    lines[start..end].join("\n")
}

/// Comment-stripped + normalized body of a named top-level item in `button.rs`.
fn button_item_code(header: &str) -> String {
    let raw = read_crate_src("src/button.rs");
    let item = slice_top_level_item(&raw, header);
    normalize_ws(&strip_comments(&item))
}

/// Comment-stripped + normalized `chip/chip_widget.rs`.
fn chip_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/chip/chip_widget.rs")))
}

/// Comment-stripped + normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// ─── Self-check: the slicer must actually isolate ToggleButton (anti-false-green) ──
//
// If `slice_top_level_item` failed to find the `impl ToggleButton` header (e.g.
// a future refactor renamed it), every ToggleButton guard below would read `""`
// and "pass the absence" for the WRONG reason. This sentinel pins that the
// builder slice is non-empty AND does NOT contain Button's distinctive
// `on_click` builder — i.e. we sliced ToggleButton, not the whole file.
#[test]
fn slicer_isolates_toggle_button_builder_region_not_button() {
    let toggle_builders = button_item_code("impl ToggleButton {");
    assert!(
        toggle_builders.contains("value: impl Into<SignalBinding<bool>>"),
        "self-check: the `impl ToggleButton` slice must contain ToggleButton's own \
         constructor binding `value: impl Into<SignalBinding<bool>>` (its bound ON-state signal) — if \
         this fails the slicer is mis-targeting and every ToggleButton source-presence \
         guard would read the wrong region. (Not the phase6.2 gap; a witness-integrity \
         sentinel. The former sentinel `on_toggle` was deleted under owner ruling #1; \
         the one after it, `latched_style`, by card `styleable-adoption`; the one \
         after that, the `pub fn value(` builder, by hunt U6-12 — the binding is the \
         constructor's `value` parameter now.)"
    );
    assert!(
        !toggle_builders.contains("pub fn on_click("),
        "self-check: the `impl ToggleButton` slice must NOT contain Button's `on_click` \
         builder — leaking Button's region would let Button's pre-existing `pub fn icon` \
         false-green the ToggleButton claim. (Witness-integrity sentinel.)"
    );
}

// ─── (1) ToggleButton gains the `.icon()` builder ─────────────────────────────

#[test]
fn toggle_button_gains_icon_builder_per_icon_sweep() {
    let builders = button_item_code("impl ToggleButton {");
    assert!(
        builders.contains("pub fn icon("),
        "phase6.2 icon-sweep (card a) requires a `ToggleButton::icon(openapp_paint::Icon) \
         -> Self` builder mirroring `Button::icon` (button.rs:730). The `impl ToggleButton` \
         block carries only a `DEFERRED` NOTE today (button.rs:907-914) — no `pub fn icon(` \
         in the block (checked comment-stripped, scoped to the ToggleButton impl so Button's \
         own builder cannot false-green it). Land card icon-sweep a."
    );
}

// ─── (2) ToggleButton::paint gains the leading `draw_image` icon arm ───────────

#[test]
fn toggle_button_paint_gains_leading_draw_image_arm_per_icon_sweep() {
    let paint = button_item_code("impl Renderable for ToggleButton {");
    assert!(
        paint.contains("draw_image"),
        "phase6.2 icon-sweep (card a) requires `ToggleButton::paint` to blit the leading \
         icon glyph via `Painter::draw_image` (mirroring Button's icon arm, button.rs:1619-1620). \
         The ToggleButton paint body paints the label at the UNSHIFTED `label_origin` \
         (button.rs:1109-1112) with NO `draw_image` today (checked comment-stripped, scoped to \
         `impl Renderable for ToggleButton` so Button's paint arm cannot false-green it). \
         Land card icon-sweep a."
    );
}

// ─── (3) Chip gains the `.icon()` builder ─────────────────────────────────────

#[test]
fn chip_gains_icon_builder_per_icon_sweep() {
    let src = chip_src_code();
    assert!(
        src.contains("pub fn icon("),
        "phase6.2 icon-sweep (card a) requires a `Chip::icon(openapp_paint::Icon) -> Self` \
         builder mirroring `Button::icon`. `Chip` has no icon builder today \
         (chip/chip_widget.rs, checked comment-stripped). Land card icon-sweep a."
    );
}

// ─── (4) Chip::paint_at gains the leading `draw_image` icon arm ────────────────

#[test]
fn chip_paint_at_gains_leading_draw_image_arm_per_icon_sweep() {
    let src = chip_src_code();
    assert!(
        src.contains("draw_image"),
        "phase6.2 icon-sweep (card a) requires `Chip::paint_at` to blit the leading icon \
         glyph via `Painter::draw_image` and shift the label right. `Chip::paint_at` paints \
         the label at the unshifted `bounds.origin.x + 12.0` (chip/chip_widget.rs:247-250) \
         with NO `draw_image` today (checked comment-stripped). Land card icon-sweep a."
    );
}

// ─── (5) lib.rs re-exports the `Icon` RESOURCE + `IconError` (the builder arg) ─

#[test]
fn lib_reexports_icon_resource_and_icon_error_per_icon_sweep() {
    let src = lib_src_code();
    // The `.icon()` builders consume `openapp_paint::Icon`; callers need to name
    // it (and its parse error) from the umbrella widgets surface. Today lib.rs
    // re-exports the `Icon` *display widget* (`pub use icon::{icon, Icon};`,
    // lib.rs:389) but NOT the paint RESOURCE / `IconError`. Accept either a
    // grouped or split re-export of the paint `Icon` resource, and require
    // `IconError` by name.
    let reexports_resource =
        src.contains("openapp_paint::Icon") || src.contains("pub use openapp_paint::");
    let reexports_error = src.contains("IconError");
    assert!(
        reexports_resource && reexports_error,
        "phase6.2 icon-sweep (card a) requires `src/lib.rs` to re-export the \
         `openapp_paint::Icon` RESOURCE + `IconError` from the umbrella paint surface (the \
         type the `.icon()` builders consume). Today only the `Icon` display WIDGET is \
         re-exported (lib.rs:389); no paint-resource / `IconError` re-export. \
         reexports_resource={reexports_resource}, reexports_error={reexports_error} \
         (checked comment-stripped). Land card icon-sweep a."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL witness (AUTHORED at execution time — card p62-08).
//
// The band-aid-immune downstream observable: REAL Skia pixels read back from
// each widget's GENUINE production paint body (NOT a return value, getter,
// trace, or source text) — IDENTICAL in shape to the shipped
// `tests/behav_p61_button_icon_position.rs` Leading case, generalized to the
// three stored-leading controls this card ships:
//
//   1. **Leading:** `.icon(red_glyph)` painted through the production paint
//      body lays the RED-tinted glyph to the LEFT of the label text — the
//      icon's painted draw-rect ends LEFT of where the label glyphs begin.
//   2. **Within bounds:** icon + label draw-rects both inside the control's
//      resolved bounds (no overflow / clip).
//   3. **Additive-only:** a label-only control (no `.icon(...)`) records NO red
//      icon pixels AND paints the label at the UNSHIFTED origin (further left
//      than the with-icon label) — the icon arm is fully short-circuited when
//      `None`.
//
// AP#18 revert-replay (verified by the maker via a scratch revert):
//   - Delete a `pub fn icon` builder / the `openapp_paint::{Icon, IconError}`
//     re-export → the matching source-presence guard above re-REDs AND this
//     module fails to compile / records no icon pixels.
//   - Revert a paint placement (draw the icon at the label origin / drop the
//     `draw_image` call) → guard 2/4 re-RED AND the Leading left-of-label pixel
//     assertion re-REDs.
//
// These drive the SELF-MANAGING production paint path (no reactive-swap node,
// no `finalize()`): each widget reads its own state and paints its own glyph.
// ════════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::common;

#[cfg(test)]
mod behavioral {

    use openapp_geo::{BoxConstraints, Size};
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
    use openapp_signals::Signal;

    use openapp_widgets::{Chip, DisclosureGroup, ToggleButton};

    use super::common::on_main;

    /// A single solid filled rect covering most of a 100×100 viewBox — a known
    /// shape so the icon's painted bbox is a solid block (the `.tint(RED)` masks
    /// the authored fill to RED), unambiguous against the label glyphs and the
    /// control background.
    const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

    const SURFACE_W: i32 = 400;
    const SURFACE_H: i32 = 80;

    /// Build a fresh RED-tinted icon RESOURCE (the p61-11 type `.icon()` takes).
    fn red_icon() -> IconResource {
        IconResource::template(SOLID_RECT_SVG)
            .expect("parse solid-rect SVG fixture")
            .tint(Color::rgb(0xFF, 0x00, 0x00))
    }

    /// Solve a widget's layout against a loose constraint to get its resolved
    /// intrinsic size, anchored at a fixed offset inside the surface. The
    /// genuine `Renderable::layout` solve — including this card's icon
    /// intrinsic-width reservation — is used so the "within bounds" assertions
    /// test the production size, not a hand-picked rect.
    fn resolve_bounds<W: openapp_widget::Widget + 'static>(
        w: impl FnOnce() -> W,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        let size = openapp_widgets_testkit::Solve::new(BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        })
        .size(w);
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(12.0, 12.0),
            size,
        }
    }

    /// Paint `w` through its REAL production `Renderable::paint` into a fresh
    /// transparent surface at scale 1.0 into `bounds`, returning the drained
    /// surface.
    fn render(
        w: &dyn openapp_widget::Widget,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> skia_safe::Surface {
        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
        // Clear transparent so any non-zero alpha is exactly a pixel the widget
        // painted — an unambiguous readback.
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

        let mut painter = build_test_painter(surface);
        // Touch the painter once so its trace counters initialise before the
        // widget paint body runs (mirrors behav_p61's harness).
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 0.0,
                    height: 0.0,
                },
            },
            &Paint::Solid(Color::rgba(0, 0, 0, 0)),
        );

        let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
        openapp_widgets_testkit::paint_prepared_fixture((w, bounds, &fixture), &mut painter);

        drain_test_painter(painter).expect("test-mode painter yields surface")
    }

    /// Canonical platform-independent RGBA8888/Unpremul ImageInfo (`[R,G,B,A]`
    /// per pixel regardless of the surface's native kN32 byte order).
    fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
        skia_safe::ImageInfo::new(
            (w, h),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        )
    }

    fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
        let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
        let row_bytes = (SURFACE_W as usize) * 4;
        let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
        let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
        assert!(ok, "whole-surface read_pixels failed");
        buf
    }

    /// Horizontal bounding box `(min_x, max_x)` of every pixel matching `pred`
    /// (canonical `(r,g,b,a)`), or `None` when no pixel matches.
    fn x_extent(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
        let row_bytes = (SURFACE_W as usize) * 4;
        let mut min_x = i32::MAX;
        let mut max_x = -1;
        for y in 0..SURFACE_H {
            for x in 0..SURFACE_W {
                let i = (y as usize) * row_bytes + (x as usize) * 4;
                let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
                if pred(r, g, b, a) {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        (max_x >= 0).then_some((min_x, max_x))
    }

    /// `(min_x, max_x)` of pixels matching `pred` whose x is strictly greater
    /// than `after` — used to isolate the LABEL glyphs to the right of the icon
    /// when both share a colour class (e.g. DisclosureGroup's dark chevron +
    /// dark title text).
    fn x_extent_after(
        buf: &[u8],
        after: i32,
        pred: impl Fn(u8, u8, u8, u8) -> bool,
    ) -> Option<(i32, i32)> {
        let row_bytes = (SURFACE_W as usize) * 4;
        let mut min_x = i32::MAX;
        let mut max_x = -1;
        for y in 0..SURFACE_H {
            for x in (after + 1)..SURFACE_W {
                let i = (y as usize) * row_bytes + (x as usize) * 4;
                let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
                if pred(r, g, b, a) {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        (max_x >= 0).then_some((min_x, max_x))
    }

    /// RED-dominant opaque pixel = the tinted icon glyph.
    fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
        a > 40 && r > 150 && g < 90 && b < 90
    }

    /// Near-white opaque pixel = the on-accent (white) ToggleButton label glyphs
    /// (its primary-variant background is system blue, b-dominant — a white-ish
    /// pixel can only be the label text).
    fn is_label_white(r: u8, g: u8, b: u8, a: u8) -> bool {
        a > 40 && r > 180 && g > 180 && b > 180
    }

    /// Near-black opaque pixel = the dark label glyphs on Chip (light-gray fill)
    /// and DisclosureGroup (transparent header). The icon is RED (excluded) and
    /// the fills are light — a dark-ish opaque pixel can only be text.
    fn is_label_dark(r: u8, g: u8, b: u8, a: u8) -> bool {
        a > 80 && r < 90 && g < 90 && b < 90
    }

    // ── (1) ToggleButton — exact mirror of the Button Leading case. ──────────

    #[test]
    fn toggle_button_icon_paints_leading_left_of_label_and_within_bounds() {
        on_main(|| {
            let tb_build = || ToggleButton::new("Bold", Signal::new(false)).icon(red_icon());
            let tb = tb_build();
            let bounds = resolve_bounds(tb_build);
            let mut surf = render(&tb, bounds);
            let buf = read_surface(&mut surf);

            let (icon_min, icon_max) = x_extent(&buf, is_icon_red)
                .expect("ToggleButton Leading: the tinted icon must paint RED pixels");
            let (label_min, label_max) = x_extent(&buf, is_label_white)
                .expect("ToggleButton Leading: the label must paint white text pixels");

            assert!(
                icon_max < label_min,
                "ToggleButton Leading: icon x-extent ({icon_min}..{icon_max}) must end LEFT of \
                 the label ({label_min}..{label_max})"
            );

            let left = bounds.origin.x as i32;
            let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
            assert!(
                icon_min >= left - 1 && icon_max <= right + 1,
                "ToggleButton: icon x-extent ({icon_min}..{icon_max}) within bounds ({left}..{right})"
            );
            assert!(
                label_min >= left - 1 && label_max <= right + 1,
                "ToggleButton: label x-extent ({label_min}..{label_max}) within bounds ({left}..{right})"
            );
        });
    }

    #[test]
    fn toggle_button_label_only_no_icon_unshifted() {
        on_main(|| {
            let with_icon_build = || ToggleButton::new("Bold", Signal::new(false)).icon(red_icon());
            let with_icon = with_icon_build();
            let no_icon_build = || ToggleButton::new("Bold", Signal::new(false));
            let no_icon = no_icon_build();

            let b_with = resolve_bounds(with_icon_build);
            let mut surf_with = render(&with_icon, b_with);
            let buf_with = read_surface(&mut surf_with);
            let (label_with_min, _) = x_extent(&buf_with, is_label_white)
                .expect("with-icon ToggleButton: label paints white text");

            let b_plain = resolve_bounds(no_icon_build);
            let mut surf_plain = render(&no_icon, b_plain);
            let buf_plain = read_surface(&mut surf_plain);

            assert!(
                x_extent(&buf_plain, is_icon_red).is_none(),
                "label-only ToggleButton must record NO icon pixels (arm short-circuited on None)"
            );
            let (label_plain_min, _) = x_extent(&buf_plain, is_label_white)
                .expect("label-only ToggleButton: label paints white text");

            assert!(
                label_plain_min < label_with_min,
                "label-only ToggleButton label must paint at the UNSHIFTED origin (further left): \
                 plain min x={label_plain_min}, with-icon min x={label_with_min}"
            );
        });
    }

    // ── (2) Chip — dark label on light-gray fill. ────────────────────────────

    #[test]
    fn chip_icon_paints_leading_left_of_label_and_within_bounds() {
        on_main(|| {
            let chip_build = || Chip::new("urgent").icon(red_icon());
            let chip = chip_build();
            let bounds = resolve_bounds(chip_build);
            let mut surf = render(&chip, bounds);
            let buf = read_surface(&mut surf);

            let (icon_min, icon_max) =
                x_extent(&buf, is_icon_red).expect("Chip Leading: the tinted icon must paint RED");
            let (label_min, label_max) = x_extent(&buf, is_label_dark)
                .expect("Chip Leading: the label must paint dark text pixels");

            assert!(
                icon_max < label_min,
                "Chip Leading: icon x-extent ({icon_min}..{icon_max}) must end LEFT of the label \
                 ({label_min}..{label_max})"
            );

            let left = bounds.origin.x as i32;
            let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
            assert!(
                icon_min >= left - 1 && icon_max <= right + 1,
                "Chip: icon x-extent ({icon_min}..{icon_max}) within bounds ({left}..{right})"
            );
            assert!(
                label_min >= left - 1 && label_max <= right + 1,
                "Chip: label x-extent ({label_min}..{label_max}) within bounds ({left}..{right})"
            );
        });
    }

    #[test]
    fn chip_label_only_no_icon_unshifted() {
        on_main(|| {
            let with_icon_build = || Chip::new("urgent").icon(red_icon());
            let with_icon = with_icon_build();
            let no_icon_build = || Chip::new("urgent");
            let no_icon = no_icon_build();

            let b_with = resolve_bounds(with_icon_build);
            let mut surf_with = render(&with_icon, b_with);
            let buf_with = read_surface(&mut surf_with);
            let (label_with_min, _) =
                x_extent(&buf_with, is_label_dark).expect("with-icon Chip: label paints dark text");

            let b_plain = resolve_bounds(no_icon_build);
            let mut surf_plain = render(&no_icon, b_plain);
            let buf_plain = read_surface(&mut surf_plain);

            assert!(
                x_extent(&buf_plain, is_icon_red).is_none(),
                "label-only Chip must record NO icon pixels (arm short-circuited on None)"
            );
            let (label_plain_min, _) = x_extent(&buf_plain, is_label_dark)
                .expect("label-only Chip: label paints dark text");

            assert!(
                label_plain_min < label_with_min,
                "label-only Chip label must paint at the UNSHIFTED origin (further left): \
                 plain min x={label_plain_min}, with-icon min x={label_with_min}"
            );
        });
    }

    // ── (3) DisclosureGroup — icon after the chevron, before the title. ──────

    #[test]
    fn disclosure_group_icon_paints_leading_left_of_label() {
        on_main(|| {
            // Fixed header-band bounds (the header paints into the top
            // HEADER_HEIGHT band of `bounds`; no body registration needed for
            // the header glyph observable).
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(12.0, 12.0),
                size: Size {
                    width: 300.0,
                    height: 32.0,
                },
            };
            let dg = DisclosureGroup::new("Advanced", Signal::new(false)).icon(red_icon());
            let mut surf = render(&dg, bounds);
            let buf = read_surface(&mut surf);

            let (icon_min, icon_max) = x_extent(&buf, is_icon_red)
                .expect("DisclosureGroup Leading: the tinted icon must paint RED pixels");
            // The TITLE text is the dark glyphs to the RIGHT of the icon (the
            // chevron is dark too but sits LEFT of the icon, so slice after the
            // icon's right edge to isolate the label).
            let (label_min, label_max) = x_extent_after(&buf, icon_max, is_label_dark).expect(
                "DisclosureGroup Leading: the title must paint dark text right of the icon",
            );

            assert!(
                icon_max < label_min,
                "DisclosureGroup Leading: icon x-extent ({icon_min}..{icon_max}) must end LEFT of \
                 the title ({label_min}..{label_max})"
            );

            let left = bounds.origin.x as i32;
            let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
            assert!(
                icon_min >= left - 1 && icon_max <= right + 1,
                "DisclosureGroup: icon x-extent ({icon_min}..{icon_max}) within bounds ({left}..{right})"
            );
        });
    }

    #[test]
    fn disclosure_group_label_only_no_icon() {
        on_main(|| {
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(12.0, 12.0),
                size: Size {
                    width: 300.0,
                    height: 32.0,
                },
            };
            let no_icon = DisclosureGroup::new("Advanced", Signal::new(false));
            let mut surf = render(&no_icon, bounds);
            let buf = read_surface(&mut surf);

            assert!(
                x_extent(&buf, is_icon_red).is_none(),
                "label-only DisclosureGroup must record NO icon pixels (arm short-circuited on None)"
            );

            // The title still paints (dark text) — sanity that the no-icon path
            // is live, not a blank render.
            assert!(
                x_extent(&buf, is_label_dark).is_some(),
                "label-only DisclosureGroup must still paint its dark title text"
            );
        });
    }
}
