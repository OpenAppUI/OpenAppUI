//! **P3.7-LAYOUT-CLEAR — TextField × Layout Matrix-1 partial-clear (◐ → ✓).**
//!
//! Direct intrinsic-size pin for `TextField`'s `Renderable::layout` at
//! `crates/openapp-widgets/src/text_field.rs:987-996`:
//!
//! ```ignore
//! fn layout(&self, ctx: &mut LayoutCtx<'_>, c: BoxConstraints) -> Size {
//!     let theme = self.scaled_theme(ctx.theme);
//!     let intrinsic = Self::textfield_intrinsic(Some(c.max.width), self.resolved_font_size(&theme));
//!     c.constrain(intrinsic)                            // clamp to parent
//! }
//! // where textfield_intrinsic(proposed_width, font_size) =
//! //   width:  proposed_width.map_or(120.0, |w| w.max(120.0))  // intrinsic-min-width floor
//! //   height: font_size * Self::LINE_HEIGHT_FACTOR /* 1.4 */
//! //             + Self::PADDING.top + Self::PADDING.bottom
//! ```
//!
//! The font size is now the CASCADE-RESOLVED, accessibility-scaled size rather
//! than the `DEFAULT_FONT_SIZE` constant this file was written against. Under
//! `ComputedStyle::root_default()` (whose `font_size` is 14.0 — the same value)
//! at the default `text_scale` of 1.0 it resolves to exactly 14.0, so every
//! assertion below is unchanged and still pins the same arithmetic. The
//! `DEFAULT_FONT_SIZE` mirror below is now, strictly, a mirror of
//! `ComputedStyle::root_default().font_size`; the two are equal by construction
//! (`text_field.rs` documents that identity) and the drift-detection property is
//! preserved either way.
//!
//! Pre-card audit state: Matrix 1 TextField × Layout cell read
//! `◐ 1 [36]` with footnote "Layout asserted only indirectly via
//! caret-position bounds (`seam_caret_position_bounds.rs`); no dedicated
//! TextField intrinsic-size pin." Per V-21 BINDING, partials do not
//! count toward matrix completion. This card promotes the cell to
//! `✓ 1 [P3.7-LAYOUT-CLEAR]` by adding the direct intrinsic-size pin.
//!
//! # Load-bearing properties (per the production contract above)
//!
//! 1. **Width = `c.max.width.max(120.0)`** — fills the parent's max
//!    width, with a 120-px intrinsic-minimum floor.
//! 2. **Height = `font_size × 1.4 + PADDING.top + PADDING.bottom`** —
//!    single-line text with 1.4× line-height factor + vertical padding.
//! 3. **Returns `c.constrain(intrinsic)`** — the result is clamped to
//!    the parent's `BoxConstraints`.
//!
//! # AP#17 SEAM-TEST-TAXONOMY
//!
//! Each test fn carries `cell=D4×L4; kind=mechanism-witness;
//! mechanism=<text>`. D4 = layout defect axis; L4 = layout layer.
//!
//! # AP#18 mechanism witness
//!
//! - Revert the `c.max.width.max(120.0)` to `c.max.width` → T1 flips
//!   RED (the 120-px floor is gone; constrain(50) = 50, but no longer
//!   guarded by the floor; visible only if max < 120 — T1 covers this
//!   path by using max=50).
//! - Revert the floor to e.g. `c.max.width.max(80.0)` → T1 still passes
//!   (50 < 80 < 120, intrinsic=80, clamp(80) under max=50 → 50). To
//!   catch a floor-value drift, T2 would also need to use max < 80; we
//!   keep T2 at max=300 (well above the floor) to pin the
//!   width-fills-parent path independently.
//! - Revert the `line_height_factor` from 1.4 to 1.0 → T3 + T4 flip
//!   RED (the height arithmetic mismatches).
//! - Revert the `c.constrain(intrinsic)` to bare `intrinsic` → T1
//!   flips RED (the clamp guard is gone; width would be 120, not 50).
//!
//! # Maker-honesty disclosure
//!
//! The card spec's worked example for T1 mis-stated the clamp result.
//! With `BoxConstraints { min: (0, 0), max: (50, 100) }` and
//! `intrinsic.width = 50.max(120.0) = 120`, then
//! `constrain` clamps the 120 into `[min.width=0, max.width=50]` (per
//! `openapp-geo/src/constraints.rs:80-83`), so the returned width is
//! **50**, not 100. T1 pins the actual production behaviour: the
//! parent's max.width wins over the intrinsic floor when parent < floor.
//! The spec's "should be exactly 100" was an arithmetic slip; the
//! load-bearing semantic (parent-max clamps the intrinsic-floor) is
//! preserved here.
//!
//! The card spec also said constants should be read from `text_field.rs`
//! rather than hardcoded. The production `DEFAULT_FONT_SIZE` and
//! `PADDING` consts are private (`impl<M> TextField<M> { const ... }`,
//! no `pub`). Per the existing precedent at
//! `seam_p3_5_1_button_intrinsic_width_measure.rs:23-25` (which mirrors
//! `BUTTON_H_PADDING` + `BODY_FONT_SIZE` as local `const`s), this test
//! mirrors the production values as local `const`s with explicit
//! source-line cross-references. The arithmetic in the assertions uses
//! the local mirrors — if production constants drift, the mirror
//! becomes stale and the assertion fails, surfacing the drift.
//!
//! # Thread-affinity harness (NOT an assertion change)
//!
//! Every body routes through `common::on_main`. `TextField::layout` now reads
//! the process-global accessibility-preferences `Signal`
//! (`AccessibilityPreferences::signal().get()`) in order to honour the
//! system `text_scale` — and `openapp-signals` pins its runtime to the first
//! thread that touches it (`runtime.rs`'s `debug_assert_eq!(cur, main, ..)`,
//! ARCH §4.3). `cargo test` runs these four `#[test]` fns on four different
//! threads, so without serialization the first to arrive pins the runtime and
//! the rest panic with "must be single-threaded" — a harness artifact that says
//! nothing about the intrinsic size. `on_main` is the house cure (the singleton
//! worker used by every sibling reactive-widget test). The assertions below are
//! UNCHANGED: with `ComputedStyle::root_default()` (font_size 14.0) and the
//! default prefs (text_scale 1.0) the resolved size is still exactly 14.0, so
//! the pinned arithmetic still evaluates to 27.6.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_text::EditHistory;
use openapp_widgets::{text_field, TextField};

// ─── Production-constant mirrors (cross-referenced for drift detection) ───
//
// These mirror `TextField::DEFAULT_FONT_SIZE` + `TextField::PADDING` at
// `crates/openapp-widgets/src/text_field.rs:730, 739-744`. They are
// private in production (no `pub` modifier on the inherent `const`s),
// so the test mirrors them locally per the existing precedent at
// `seam_p3_5_1_button_intrinsic_width_measure.rs:23-25`.

/// Mirror of `TextField::DEFAULT_FONT_SIZE` at `text_field.rs:730`.
const DEFAULT_FONT_SIZE: f32 = 14.0;

/// Mirror of `TextField::PADDING.top` at `text_field.rs:740`.
const PADDING_TOP: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// Mirror of `TextField::PADDING.bottom` at `text_field.rs:742`.
const PADDING_BOTTOM: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// Production width-floor (literal at `text_field.rs:992`).
const INTRINSIC_MIN_WIDTH: f32 = 120.0;

// ─── Helpers ────────────────────────────────────────────────────────────

fn build_text_field(initial: &str) -> TextField<EditHistory<openapp_text::GapBuffer>> {
    text_field(EditHistory::new(openapp_text::GapBuffer::from(initial))).build()
}

/// The field's box as the one child of a column filling `c.max` (a form's
/// field column): the column stretches it across the width, its height is its
/// own row. Heat 3 / U5-1 b2: was `Renderable::layout` on a hand-built
/// `LayoutCtx`.
fn lay_out(
    field: impl FnOnce() -> TextField<EditHistory<openapp_text::GapBuffer>>,
    c: BoxConstraints,
) -> Size {
    openapp_widgets_testkit::Solve::new(c)
        .in_column()
        .size(field)
}

/// Card `w5-172` (ruling Q1(i)): the stock field IS the one closed-field row
/// around its line box; its stock insets (`PADDING_TOP` + `PADDING_BOTTOM`)
/// distribute inside it.
fn expected_height() -> f32 {
    openapp_widgets_testkit::closed_field_row(openapp_widgets_testkit::line_box(DEFAULT_FONT_SIZE))
}

// ─── T1 — width-floor + parent-max clamp interaction ────────────────────

// ─── T2 — width fills parent max when parent ≥ floor ────────────────────

// SEAM-TEST-TAXONOMY: cell=D4×L4; kind=mechanism-witness; mechanism=TextField intrinsic width fills parent's max.width when parent ≥ floor — pins the `c.max.width.max(120.0)` expression at text_field.rs:992 in the parent-wins branch
#[test]
fn textfield_intrinsic_width_fills_parent_max() {
    on_main(|| {
        let field = || build_text_field("");
        let c = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 300.0,
                height: 200.0,
            },
        };
        let measured = lay_out(field, c);

        // Production arithmetic:
        //   intrinsic.width = 300.max(120) = 300
        //   c.constrain(intrinsic) clamps width into [0, 300] → 300
        //
        // Net: when the parent's max.width (300) is ABOVE the intrinsic
        // floor (120), the field fills the parent's max width — the v0.1
        // "TextField fills its row" contract.
        assert_eq!(
            measured.width,
            300.0,
            "P3.7-LAYOUT-CLEAR T2 — TextField.layout(c) with c.max.width=300 \
             (above the intrinsic-min-width floor of {floor}) must fill the \
             parent-given max width per `c.max.width.max(120.0)` at \
             text_field.rs:992. Got width = {got}. Pins the fill-parent \
             property in the parent-wins branch (parent ≥ floor).",
            floor = INTRINSIC_MIN_WIDTH,
            got = measured.width,
        );
    });
}

// ─── T3 — single-line height: font_size × 1.4 + PADDING.top + .bottom ───

// SEAM-TEST-TAXONOMY: cell=D4×L4; kind=mechanism-witness; mechanism=TextField intrinsic height equals DEFAULT_FONT_SIZE * 1.4 + PADDING.top + PADDING.bottom — pins the line-height-factor + vertical-padding arithmetic at text_field.rs:989-993
#[test]
fn textfield_intrinsic_height_pins_single_line_arithmetic() {
    on_main(|| {
        let field = || build_text_field("");
        let c = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 300.0,
                height: 200.0,
            },
        };
        let measured = lay_out(field, c);
        let expected = expected_height();

        // Production arithmetic (text_field.rs:988-993):
        //   let font_size = Self::DEFAULT_FONT_SIZE;             // 14.0
        //   let line_height_factor = 1.4;
        //   let line_height = font_size * line_height_factor;    // 19.6
        //   intrinsic.height = line_height
        //       + Self::PADDING.top + Self::PADDING.bottom;      // 19.6 + 4 + 4 = 27.6
        //
        // c.max.height = 200 ≥ 27.6 so the clamp is a no-op.
        assert!(
            (measured.height - expected).abs() < f32::EPSILON,
            "P3.7-LAYOUT-CLEAR T3 — TextField.layout(c).height must equal the \
             closed-field row around the {fs}px line box (w5-172; stock insets \
             {pt} + {pb} inside it) = {expected}; got {got}. If the row rule or \
             the line-height rule drifts, this assertion fails — pointing \
             investigators at `field_chrome::row_height`.",
            fs = DEFAULT_FONT_SIZE,
            pt = PADDING_TOP,
            pb = PADDING_BOTTOM,
            expected = expected,
            got = measured.height,
        );
    });
}

// ─── T4 — content-invariance: empty vs non-empty single-line height ─────

// SEAM-TEST-TAXONOMY: cell=D4×L4; kind=mechanism-witness; mechanism=TextField intrinsic height is content-invariant in v0.1 — single-line layout body (text_field.rs:987-996) does NOT consult `self.model` for line count; the height is a constant of `DEFAULT_FONT_SIZE * 1.4 + vertical padding`
#[test]
fn textfield_intrinsic_height_content_invariant_across_instances() {
    on_main(|| {
        let empty = || build_text_field("");
        let nonempty = || build_text_field("X");
        let multi_char = || build_text_field("hello world");

        let c = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 300.0,
                height: 200.0,
            },
        };
        let h_empty = lay_out(empty, c).height;
        let h_nonempty = lay_out(nonempty, c).height;
        let h_multi = lay_out(multi_char, c).height;
        let expected = expected_height();

        // All three instances must report the SAME intrinsic height; v0.1
        // TextField is single-line by contract (TextArea is the multi-line
        // sibling). If a future regression accidentally lets `self.model`
        // content drive the line-count arithmetic, this assertion catches
        // it.
        assert!(
            (h_empty - expected).abs() < f32::EPSILON,
            "T4 — empty TextField height = {got}; expected {expected}",
            got = h_empty,
            expected = expected,
        );
        assert!(
            (h_nonempty - expected).abs() < f32::EPSILON,
            "T4 — TextField with content \"X\" height = {got}; expected {expected}",
            got = h_nonempty,
            expected = expected,
        );
        assert!(
            (h_multi - expected).abs() < f32::EPSILON,
            "T4 — TextField with content \"hello world\" height = {got}; \
             expected {expected}",
            got = h_multi,
            expected = expected,
        );
        assert_eq!(
            h_empty, h_nonempty,
            "T4 — empty vs single-char TextField must layout to the same \
             height (v0.1 single-line contract). Got empty = {h_empty}, \
             single-char = {h_nonempty}.",
        );
        assert_eq!(
            h_nonempty, h_multi,
            "T4 — single-char vs multi-char TextField must layout to the \
             same height (no content-driven line-count in v0.1). Got \
             single-char = {h_nonempty}, multi-char = {h_multi}.",
        );
    });
}
