//! **AP#15 RED diagnostic — Button text MUST fit within painted bounds.**
//!
//! User-observed defect (post-P3.5.1 / post-Phase-3.5 main HEAD smoke
//! of `cargo run -p todo`): button text glyphs render OUTSIDE the
//! button's visual background/border rectangle. This is a DIFFERENT
//! regression from the pre-P3.5.1 truncation defect ("Add Item" →
//! "Adel"; "Clear Completed" → "lar Co"). P3.5.1 fixed truncation by
//! returning honest intrinsic size from `Button::layout`; the existing
//! seam test `seam_p3_5_1_button_paint_fits_label` still passes on
//! main. The new symptom (overflow) suggests the runtime layout chain
//! used by `examples/todo` is producing button bounds NARROWER than
//! the button's intrinsic width — yet Skia paints the cached
//! `LaidOutParagraph` at full intrinsic width regardless, so the
//! glyphs extend past the painted background's right edge.
//!
//! # Mechanism under test
//!
//! Per `crates/openapp-widgets/src/button.rs:564-760`, `Button::paint`:
//! - draws the background rounded-rect at the FULL parameter `bounds`
//!   (line 681 `fill_rrect(bounds, ...)`),
//! - then draws the cached label paragraph at `bounds.origin +
//!   padding.left` (line 722-725, 759), but does NOT clip the paragraph
//!   to `bounds.size.width - padding.left - padding.right`.
//!
//! When the runtime hands `Button::paint` a `bounds` whose width is
//! LESS than `intrinsic_label_width + 2*padding.left`, the rasterizer
//! happily emits glyphs past the painted background's right edge —
//! the user-observable "overflow" symptom.
//!
//! # AP#15 BINDING — RED-on-main diagnostic
//!
//! Per `docs/build/STAFF_GUIDE.md` AP#15: a defect must surface as a
//! failing test ON DISK BEFORE the fix lands. This file is committed
//! on branch `diag-button-overflow` ahead of the production fix to
//! pin the regression's mechanism. The fix-carrier card will turn
//! this file GREEN atomically with the production change.
//!
//! # Three button populations exercised
//!
//! The `examples/todo` binary has three button populations under
//! distinct layout chains. Each gets its own sub-test so the failure
//! message localizes the population that overflows:
//!
//! 1. **Main action row** — `row().gap(8.0).child(add).child(spacer())
//!    .child(toggle).child(clear)`. The `spacer()` requests
//!    `parent_max` width during pre-measure, leaving zero slack for
//!    the buttons when Taffy resolves the flex compute.
//! 2. **Sidebar filter column** — `column().gap(4.0).child(header)
//!    .child(filter_btn)*3`. The column lives inside a `Sidebar`
//!    that pins content width to `width.peek().clamp(...)` (default
//!    240 px); filter labels include count suffixes (e.g.,
//!    "Completed (3)") that may exceed the column's tight width.
//! 3. **FormDialog action row** — `row().gap(8).child(spacer())
//!    .child(cancel).child(apply)` — same shape as the main action
//!    row.
//!
//! # SEAM-TEST-TAXONOMY (per-test annotations below)
//!
//! Per closure-sharing protocol §5 (P3.5.1-fix3 atomic flip):
//! `main_action_row_buttons_fit_within_bounds` and
//! `formdialog_action_row_buttons_fit_within_bounds` flipped from
//! `kind=diagnostic` → `kind=mechanism-witness` in the same commit
//! as the production fix (`crates/openapp-widgets/src/spacer.rs`
//! pre-measure (0,0) + `flex_helper::constrain_child_for_flex`
//! `flex_grow: 1.0` emission for Spacer leaves). The two
//! sidebar / sanity sub-tests stay `kind=diagnostic` because they
//! pin adjacent invariants (sidebar width-too-tight; lone-button
//! unconstrained sanity) that the fix does not transit through.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::LaidOutParagraph;
use openapp_widget::Runtime;
use openapp_widgets::{button, column, row, spacer};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Button horizontal padding (Insets { left: 12, right: 12 }) per
/// `crates/openapp-widgets/src/button.rs:507-512`.
const BUTTON_H_PADDING: f32 = 24.0;
/// Body font-size used by `ComputedStyle::root_default` — the theme the
/// Runtime hands to every widget's paint pass via `PaintCtx::theme`.
const BODY_FONT_SIZE: f32 = 14.0;
/// `examples/todo` production window size (mirror of
/// `examples/todo/src/lib.rs::run` and
/// `openapp_platform::headless::DEFAULT_SIZE`).
const WINDOW_SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Tolerance for the bounds-vs-intrinsic comparison. Glyph metrics
/// round at sub-pixel granularity; a 1px slack swallows the rounding
/// noise without admitting a genuine overflow.
const WIDTH_EPS: f32 = 1.0;

/// Measure the intrinsic width a Button would PAINT for the given
/// label, using the EXACT shaping primitive that
/// `Button::paint`'s `LaidOutParagraph::from_simple_string` call uses
/// (`crates/openapp-widgets/src/button.rs:737`). Returns the
/// `label_intrinsic + 2*padding` value the button would need its
/// bounds.size.width to be ≥ for the glyphs to fit.
fn measured_label_full_width(label: &str) -> f32 {
    let probe = LaidOutParagraph::from_simple_string(
        label,
        BODY_FONT_SIZE,
        Color::rgb(0xFF, 0xFF, 0xFF),
        openapp_geo::LayoutDirection::Ltr,
    );
    probe.intrinsic_size().width + BUTTON_H_PADDING
}

/// Assert the runtime-resolved bounds of a button can paint its label
/// glyphs WITHOUT overflowing the painted background rect. Emits a
/// descriptive failure message naming the button population +
/// resolved bounds + label intrinsic so a CI failure points directly
/// at the layout chain at fault.
fn assert_button_bounds_fit_label(population: &str, label: &str, bounds: Rect) {
    let required = measured_label_full_width(label);
    assert!(
        bounds.size.width + WIDTH_EPS >= required,
        "Button text overflow within bounds [{population}]: \n  \
         label = {label:?}\n  \
         resolved button bounds.size.width = {actual} px\n  \
         label intrinsic + 2*padding ({pad}) = {required} px\n  \
         shortfall = {short} px (epsilon = {eps})\n\n  \
         `Button::paint` draws the background rrect at `bounds` (full \
         width above) but draws the cached `LaidOutParagraph` at \
         `bounds.origin.x + padding.left` with NO clip-rect — so the \
         glyphs extend {short} px past the painted background's right \
         edge. User-observable as text overflowing the button's visual \
         bounds in `cargo run -p todo`.\n\n  \
         Root-cause candidates:\n  \
           H1: sidebar column width-too-tight (label grew past column max)\n  \
           H2: main action row exhausts horizontal slack (spacer wins, buttons shrink)\n  \
           H3: Button::paint does not clip text to bounds parameter\n  \
           H4: Column/Row passes tight constraints upstream of intrinsic\n  \
         See `crates/openapp-widgets/src/button.rs:472-561` (layout) + \
         `crates/openapp-widgets/src/button.rs:564-760` (paint).",
        actual = bounds.size.width,
        pad = BUTTON_H_PADDING,
        required = required,
        short = (required - bounds.size.width).max(0.0),
        eps = WIDTH_EPS,
    );
}

// ─────────────────────────────────────────────────────────────────────
// Test 1: Main action row — Add Item / Mark Done / Clear Completed.
//
// Mirror of `examples/todo/src/lib.rs::build_todo_body` lines 919-925.
// Constructs the EXACT action-row shape the user-shipped binary uses
// (the buttons aren't reactive — they take `&'static str` labels — so
// the test doesn't need `examples/todo` as a dev-dep).
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Row+spacer with intrinsic-sized Button children resolves bounds wide enough to paint the label without overflowing the painted background — Spacer pre-measure (0,0) + flex_grow:1.0 (P3.5.1-fix3)
#[test]
fn main_action_row_buttons_fit_within_bounds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let add = button("Add Item");
            let mark = button("Mark Done");
            let clear = button("Clear Completed");

            // Action row geometry mirroring `examples/todo` exactly.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let action_row = runtime.scope_run(|| {
                row()
                    .gap(8.0)
                    .child(add)
                    .child(spacer())
                    .child(mark)
                    .child(clear)
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(action_row));
            runtime.set_root(root_id);
            runtime.layout(WINDOW_SIZE);

            // Walk root → child_ids → per-button bounds.
            let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
            let arena = runtime.arena();
            let root_widget = arena.get(root_id).expect("root widget exists");
            root_widget.children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                4,
                "Main action row should have 4 children (add, spacer, mark, clear); \
                 got {} ids",
                child_ids.len()
            );

            let bounds = runtime.bounds_for_test_support();
            let add_rect = bounds
                .get(child_ids[0])
                .expect("Add Item button bounds present");
            let mark_rect = bounds
                .get(child_ids[2])
                .expect("Mark Done button bounds present");
            let clear_rect = bounds
                .get(child_ids[3])
                .expect("Clear Completed button bounds present");

            assert_button_bounds_fit_label("main action row / Add Item", "Add Item", add_rect);
            assert_button_bounds_fit_label("main action row / Mark Done", "Mark Done", mark_rect);
            assert_button_bounds_fit_label(
                "main action row / Clear Completed",
                "Clear Completed",
                clear_rect,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Test 2: Sidebar filter column — All / Active / Completed buttons.
//
// Mirror of `examples/todo/src/lib.rs::build_todo_body` lines 663-692
// (the sidebar_body closure). The buttons live in a Column with
// `gap(4.0)` under a Container with `padding(uniform 16.0)`. The
// Sidebar itself pins the content width to ~220 px in
// `__lay_out_children`.
//
// Here we approximate the sidebar's content-width pin by laying the
// column out under a Runtime with a constrained "viewport" — the
// test runs the column directly under a 220px-wide window so the
// column's children get exactly the constraint a 220px sidebar would
// pass down.
//
// The labels mirror the production strings (with the checkmark prefix
// the production builder adds when the corresponding filter is the
// active one).
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=diagnostic; mechanism=sidebar filter Column at 208px content width keeps Button bounds wide enough to paint labels (pins the sibling sidebar-width-too-tight invariant; not transited by P3.5.1-fix3)
#[test]
fn sidebar_filter_buttons_fit_within_bounds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Use the LONGEST production label shape from
            // `examples/todo/src/lib.rs:630-658` — the inactive variants
            // pad with 5 leading spaces; the active variants prefix
            // "✓  " (U+2713 + two spaces).
            let label_all = String::from("✓  All");
            let label_active = String::from("     Active");
            let label_completed = String::from("     Completed");

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .gap(4.0)
                    .child(button(label_all.clone()))
                    .child(button(label_active.clone()))
                    .child(button(label_completed.clone()))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);

            // Sidebar default width = 240 px; subtract the
            // padding(uniform 16) the production sidebar_body wraps in
            // (16 left + 16 right → 32 px). Content column gets 208 px.
            let sidebar_content_size = Size {
                width: 208.0,
                height: 600.0,
            };
            runtime.layout(sidebar_content_size);

            let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
            let arena = runtime.arena();
            let root_widget = arena.get(root_id).expect("column root present");
            root_widget.children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                3,
                "filter column expects 3 button children"
            );

            let bounds = runtime.bounds_for_test_support();
            let all_rect = bounds
                .get(child_ids[0])
                .expect("All filter button bounds present");
            let active_rect = bounds
                .get(child_ids[1])
                .expect("Active filter button bounds present");
            let completed_rect = bounds
                .get(child_ids[2])
                .expect("Completed filter button bounds present");

            assert_button_bounds_fit_label("sidebar filter / All", &label_all, all_rect);
            assert_button_bounds_fit_label("sidebar filter / Active", &label_active, active_rect);
            assert_button_bounds_fit_label(
                "sidebar filter / Completed",
                &label_completed,
                completed_rect,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Test 3: FormDialog action row — Cancel / Apply.
//
// Mirror of `crates/openapp-widgets/src/form_dialog.rs:735-740` —
// `row().gap(ACTION_ROW_GAP=8.0).child(spacer()).child(cancel_button)
// .child(apply_button)`. Same Row+spacer shape as the main action row,
// but with a narrower parent (the FormDialog reserves ~210 px of the
// 800px window — see `examples/todo`'s V-23 calibration at
// `tests/v23_todo_user_binary.rs:155-159` where FORM_DIALOG_RECT_X ≈
// (580, 790) = 210 px wide).
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=FormDialog action row (spacer+Cancel+Apply) at 210px parent_max resolves Button bounds wide enough to paint labels without overflow — Spacer pre-measure (0,0) + flex_grow:1.0 (P3.5.1-fix3)
#[test]
fn formdialog_action_row_buttons_fit_within_bounds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cancel = button("Cancel");
            let apply = button("Apply");

            // FormDialog production shape: spacer + cancel + apply
            // (Cancel left of Apply per HIG per
            // `form_dialog.rs:735-740`).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(3).unwrap()));
            let action_row =
                runtime.scope_run(|| row().gap(8.0).child(spacer()).child(cancel).child(apply));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(action_row));
            runtime.set_root(root_id);

            // FormDialog interior width per V-23 calibration ≈ 210 px.
            let dialog_inner_size = Size {
                width: 210.0,
                height: 60.0,
            };
            runtime.layout(dialog_inner_size);

            let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
            let arena = runtime.arena();
            let root_widget = arena.get(root_id).expect("dialog row root present");
            root_widget.children(&mut child_ids);
            assert_eq!(child_ids.len(), 3, "dialog action row expects 3 children");

            let bounds = runtime.bounds_for_test_support();
            let cancel_rect = bounds
                .get(child_ids[1])
                .expect("Cancel button bounds present");
            let apply_rect = bounds
                .get(child_ids[2])
                .expect("Apply button bounds present");

            assert_button_bounds_fit_label("FormDialog action / Cancel", "Cancel", cancel_rect);
            assert_button_bounds_fit_label("FormDialog action / Apply", "Apply", apply_rect);
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Sanity: a Button under UNCONSTRAINED constraints (the P3.5.1 GREEN
// state) reports bounds that CAN paint its label. If this sanity
// regresses, the P3.5.1 fix has backslid and the three population
// tests above are masking a deeper issue.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=diagnostic; mechanism=lone Button under infinite viewport reports bounds that paint its intrinsic label width (sanity pin for the P3.5.1 fix; not transited by P3.5.1-fix3)
#[test]
fn lone_button_unconstrained_fits_label_sanity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let btn = button("Clear Completed");
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(4).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
            runtime.set_root(root_id);
            // Use INFINITE viewport so the button's bounds reflect
            // its honest intrinsic.
            runtime.layout(Size {
                width: f32::INFINITY,
                height: f32::INFINITY,
            });

            let bounds = runtime.bounds_for_test_support();
            let rect = bounds.get(root_id).expect("lone button bounds present");

            // The button under infinite constraint must fit its
            // intrinsic. If this fails, P3.5.1 has regressed.
            assert_button_bounds_fit_label("lone button (P3.5.1 sanity)", "Clear Completed", rect);
        });
    });
}
