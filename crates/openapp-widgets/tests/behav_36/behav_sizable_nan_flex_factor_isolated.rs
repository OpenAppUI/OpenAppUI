//! Behavioral witness — **a non-finite / negative `flex_grow` / `flex_shrink`
//! factor on ONE flex child must NOT poison the WHOLE flex line** (audit A2-04
//! / Card W6).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS PINS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `Sizable::flex_grow` / `flex_shrink` stamped the caller's `f32` straight
//! into the taffy style. taffy SUMS the line's factors and gates the grow/shrink
//! redistribution on `sum > 0.0`; a single `NaN` factor makes that sum `NaN`,
//! and `NaN > 0.0` is `false`, so the grow (and, symmetrically, shrink) branch
//! is skipped for EVERY sibling — one poisoned child freezes the entire line at
//! its basis. A NEGATIVE factor is worse: it passes `sum > 0.0` yet distributes
//! a negative share, silently stealing/absorbing space. Every other numeric
//! channel in the reconciler is finitized; grow/shrink were the lone exception.
//!
//! Reach: `container().flex_grow(weight / total)` with `total == 0` yields
//! `NaN`/`inf`; a computed weight can go negative.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS (band-aid-immune DIFFERENTIAL vs the grow/shrink-0
//!  schedule, read off the LIVE arena bounds sidecar through the REAL runtime
//!  layout — never taffy directly)
//!
//! The fix sanitizes a non-finite/negative factor to `0.0` AT THE BUILDER. So a
//! `NaN` (or `-1`, or `+inf`) grow factor on the middle child must produce the
//! EXACT allocation of a middle child declared `flex_grow(0.0)` — a finite value
//! the fix never touches, so the `0.0` row is the invariant reference schedule.
//!
//!   A. grow NaN ≡ grow 0.0 — three `.fill()` children in a fixed-width row,
//!      middle `flex_grow(NaN)`. Post-fix the outer two still absorb the free
//!      width exactly as the `0.0` control does; pre-fix the NaN freezes ALL
//!      three at basis (the two schedules diverge → RED).
//!   B. grow +inf ≡ grow 0.0 — a non-finite factor sanitizes identically (taffy
//!      would otherwise divide by an infinite sum → NaN allocations).
//!   C. shrink NaN ≡ shrink 0.0 — an OVERFLOWING row, middle `flex_shrink(NaN)`.
//!      Post-fix the other two still shrink to relieve overflow exactly as the
//!      `0.0` control; pre-fix nobody shrinks (line stays overflowed → RED).
//!
//! (A NEGATIVE grow factor is also sanitized to `0.0` at the builder — the
//! report's `n < 0.0` arm — but taffy already clamps a negative grow to `0.0`
//! internally, so it is not separately witnessable here; the builder floor is
//! defense-in-depth against a future taffy that does not.)
//!
//! Each arm carries a SANITY assertion that the `0.0` reference schedule genuinely
//! redistributes (outer ≫ middle), so the equality is non-vacuous — no uniform
//! collapse can satisfy both the equality and the spread.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay: revert the `flex_grow`/`flex_shrink` builder sanitizers
//!  → the `NaN` factor again poisons the line → arm A/C's equality assertion
//!  flips RED (the NaN row freezes at basis while the `0.0` row redistributes).
//!  DO NOT weaken / invert / `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{Dimension, Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, row, text, Row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Whole-pixel tolerance (taffy rounds to integer px); far below every signal
/// here (the ~240px per-child grow share, the multi-hundred-px shrink relief).
const EPS: f32 = 1.5;

fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// Build the `Row` app root, tick it laid-out, return the committed widths of
/// each DIRECT child of the root row, in declaration order.
fn measure_row_child_widths(build: impl FnOnce() -> Row + Send + 'static) -> Vec<f32> {
    on_main(move || {
        let app = WidgetApp::new_once(move || WidgetApp::root(build()));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let mut kids = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("root present")
            .children(&mut kids);
        kids.iter()
            .map(|id| bounds_of(rt, *id).size.width)
            .collect()
    })
}

const ROW_W: f32 = 600.0;
const ROW_H: f32 = 100.0;
const BASIS: f32 = 40.0;

/// Three grow children in a fixed-width row; the middle carries `mid_grow`.
fn three_grow_children(mid_grow: f32) -> Row {
    row()
        .width(Dimension::Px(ROW_W))
        .height(Dimension::Px(ROW_H))
        .child(container().fill().body(test_box(BASIS, BASIS)))
        .child(
            container()
                .fill()
                .flex_grow(mid_grow)
                .body(test_box(BASIS, BASIS)),
        )
        .child(container().fill().body(test_box(BASIS, BASIS)))
}

fn assert_schedules_equal(bad: &[f32], reference: &[f32], label: &str) {
    assert_eq!(bad.len(), 3, "{label}: expected three row children");
    assert_eq!(
        reference.len(),
        3,
        "{label}: reference expected three children"
    );
    for i in 0..3 {
        assert!(
            (bad[i] - reference[i]).abs() <= EPS,
            "{label}: child {i} width must match the grow/shrink-0.0 reference \
             schedule (a sanitized factor behaves as 0.0). got {} vs reference \
             {}. full: bad={bad:?} reference={reference:?}",
            bad[i],
            reference[i],
        );
    }
}

/// ARM A — a `NaN` grow factor on the middle child must leave the outer two
/// absorbing the free width exactly as `flex_grow(0.0)` on the middle does.
#[test]
fn nan_grow_factor_matches_grow_zero_schedule() {
    let reference = measure_row_child_widths(|| three_grow_children(0.0));
    // Sanity: the 0.0 reference genuinely redistributes — the outer growers are
    // far wider than the pinned middle (else the equality below is vacuous).
    assert!(
        reference[0] > reference[1] + 100.0 && reference[2] > reference[1] + 100.0,
        "sanity: the grow-0.0 middle stays at basis while the fill siblings \
         absorb the free width. got {reference:?}"
    );

    let nan_row = measure_row_child_widths(|| three_grow_children(f32::NAN));
    assert_schedules_equal(&nan_row, &reference, "grow NaN");
}

/// A `+inf` grow factor is non-finite and must sanitize to the `0.0` schedule
/// too (taffy would otherwise divide by an infinite sum → `NaN` allocations).
#[test]
fn infinite_grow_factor_matches_grow_zero_schedule() {
    let reference = measure_row_child_widths(|| three_grow_children(0.0));
    let inf_row = measure_row_child_widths(|| three_grow_children(f32::INFINITY));
    assert_schedules_equal(&inf_row, &reference, "grow +inf");
}

/// The multi-word string whose flex BASIS (natural one-line width) exceeds its
/// min-content width (longest word), so a wrapping `Container` can genuinely
/// compress its WIDTH under row overflow — the axis on which `flex_shrink` is
/// observable (mirrors the sibling `behav_sizable_hug_pins_main_axis` rationale).
const WRAPPY: &str = "the quick brown fox jumps over the lazy dog again and again";

/// Three wrapping-text children in a NARROW row (overflow pressure); the middle
/// carries `mid_shrink`, the outer two shrink at the default `1.0`.
fn three_shrink_children(mid_shrink: f32) -> Row {
    row()
        .width(Dimension::Px(240.0))
        .height(Dimension::Px(ROW_H))
        .child(container().body(text(WRAPPY)))
        .child(container().flex_shrink(mid_shrink).body(text(WRAPPY)))
        .child(container().body(text(WRAPPY)))
}

/// ARM C — a `NaN` shrink factor on the middle child must leave the outer two
/// relieving the overflow exactly as `flex_shrink(0.0)` on the middle does. At
/// HEAD the NaN makes taffy's `sum_flex_shrink > 0.0` gate false so NOBODY
/// shrinks (the whole line stays overflowed), diverging from the 0.0 schedule.
#[test]
fn nan_shrink_factor_matches_shrink_zero_schedule() {
    let reference = measure_row_child_widths(|| three_shrink_children(0.0));
    // Sanity: with the middle's shrink pinned at 0.0 it holds a WIDER basis than
    // the two shrinking siblings — the schedule genuinely redistributes.
    assert!(
        reference[1] > reference[0] + 20.0 && reference[1] > reference[2] + 20.0,
        "sanity: the shrink-0.0 middle stays wide while the shrink-1.0 siblings \
         compress to relieve overflow. got {reference:?}"
    );

    let nan_row = measure_row_child_widths(|| three_shrink_children(f32::NAN));
    assert_schedules_equal(&nan_row, &reference, "shrink NaN");
}
