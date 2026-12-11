//! Phase 6.2 `Form` AIRTIGHT witnesses — the PERMANENT finiteness regression
//! guard (form-1) + behavioral coverage closing `form.rs` from ~66% → ~90%.
//!
//! # form-1 — hostile `Form::gap` must NOT corrupt the production layout
//!
//! `Form::gap(g)` is a PUBLIC builder; a real app can pass a computed gap that
//! resolves `NaN` / `-40.0` / `+Inf`. Before the fix the value flowed verbatim
//! into the inner `Grid`'s `gap` and from there into the connected-solve
//! `GridContainer` taffy stamp with NO finitization, so:
//!   - `gap(NaN)`  → every label/field cell origin resolves `NaN` (`Form`
//!     renders nowhere; field hit-testing breaks — every `NaN` comparison is
//!     false);
//!   - `gap(-40.0)` → the field column origin is driven BACKWARD onto the label
//!     column (overlap — negative inter-cell stride);
//!   - `gap(+Inf)` → taffy's "11.7 Expand Flexible Tracks" distribution loop
//!     NEVER converges (a near-infinite layout-thread HANG / DoS — the most
//!     dangerous symptom).
//!
//! The fix finitizes the gap at the `Form` boundary (`Form::gap`, FIX form-1 —
//! the belt-and-suspenders guard) AND at the shared `Grid` builder + shadow
//! `GridContainer` stamp (grid_gap-4, already landed). This witness drives the
//! GENUINE production layout path (`Runtime::layout`) and asserts on resolved
//! ABSOLUTE rects read from `bounds_for_test_support()` — the real layout-engine
//! output, NOT a return value, trace, or source text.
//!
//! ## Band-aid immunity (AP#18 revert-replay)
//!
//! Reverting the finitize chain (the `Form::gap` guard AND the grid_gap-4
//! `finitize_length` on `Grid::gap` / the shadow `GridContainer` stamp) re-REDs
//! every arm below: `gap(NaN)` re-leaks `NaN` origins, `gap(-40.0)` re-overlaps
//! the field column onto the label column, and `gap(+Inf)` re-introduces the
//! layout HANG (this test never returns). The assertions are satisfiable ONLY
//! by a genuinely finitized gap. They cannot be band-aided green by clamping a
//! single arm: each value is driven independently through the real solve.
//!
//! This file SUPERSEDES the throwaway `_zz_form_gap_probe.rs` (deleted): it is
//! permanent, un-`#[ignore]`'d, and ships with the crate.
//!
//! # Coverage (form.rs → ~90%)
//!
//! The remaining tests exercise the structural `Widget` surface the headline
//! witness does not: the empty-form arm (`register_children` early-return →
//! `grid_id` stays `None`, `children()` empty), a single row, many rows,
//! `forget_child` clearing `grid_id`, the gap threading into the inner `Grid`,
//! and a reactive (`Signal<String>`) label resolving through the production
//! layout. All behavioral — they read real arena / bounds state, never source.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_p62_form_finitize_and_coverage
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{form, Form};

// ─── shared production-path harness (mirrors behav_p62_form_shared_label_column) ─

/// Recursively collect `(type_name, absolute Rect)` for every descendant of
/// `root` the runtime placed (DFS). Reads the WHOLE subtree from the resolved
/// `WidgetBounds` sidecar, so it is agnostic to the Option-A pass-through inner
/// `Grid` (the descendants reached are the same observable label/field rects).
fn collect_descendant_rects(
    runtime: &Runtime,
    root: WidgetId,
) -> Vec<(
    &'static str,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    let bounds = runtime.bounds_for_test_support();
    while let Some(id) = stack.pop() {
        if let Some(node) = runtime.arena().get(id) {
            let mut kids: Vec<WidgetId> = Vec::new();
            node.children(&mut kids);
            if let Some(r) = bounds.get(id) {
                out.push((node.type_name(), r));
            }
            for k in kids.into_iter().rev() {
                stack.push(k);
            }
        }
    }
    out
}

/// Mount `form` as a `Runtime` root under `viewport`, run the real production
/// layout, and return the resolved absolute rects for the LABEL leaves (`Text`)
/// and the FIELD leaves (`TestBox`), each sorted top-to-bottom. Mirrors
/// `form_label_and_field_rects` in `behav_p62_form_shared_label_column.rs`.
fn form_label_and_field_rects(
    form: impl FnOnce() -> Form,
    viewport: Size,
) -> (
    Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(21).unwrap()));
        let form = runtime.scope_run(form);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(form));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let all = collect_descendant_rects(&runtime, root_id);

        let mut labels: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
            .iter()
            .filter(|(name, _)| *name == "Text")
            .map(|(_, r)| *r)
            .collect();
        let mut fields: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
            .iter()
            .filter(|(name, _)| *name == "TestBox")
            .map(|(_, r)| *r)
            .collect();

        labels.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
        fields.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
        (labels, fields)
    })
}

/// A rect is "clean" iff every coordinate is finite (so it can be hit-tested,
/// painted, and compared).
fn rect_is_finite<S>(r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
}

// ─── form-1 — PERMANENT finiteness regression witness ──────────────────────

/// Drive a hostile `gap` through the REAL production layout (two rows whose
/// labels differ in width). For each of `NaN`, `-40.0`, `+Inf` the witness
/// asserts:
///   (a) layout TERMINATES (reaching the assertions at all proves `+Inf` did
///       not hang the taffy track-expansion loop — the test would never return
///       on the un-finitized path);
///   (b) every committed label/field rect is FINITE (no `NaN`/`Inf` origin);
///   (c) the field column does NOT overlap the label column (field left edge
///       >= label column right edge — a negative gap must not drive the field
///       origin backward).
#[test]
fn behav_form_finitizes_hostile_gap_through_production_layout() {
    for &bad in &[f32::NAN, -40.0_f32, f32::INFINITY] {
        let (labels, fields) = on_main(move || {
            // Distinct label widths so the shared `Auto` column is non-degenerate
            // (the field left edge then genuinely depends on the gap).
            let form = move || {
                Form::new()
                    .gap(bad)
                    .row("Name", test_box(60.0, 20.0))
                    .row("Email Address", test_box(60.0, 20.0))
            };
            form_label_and_field_rects(
                form,
                Size {
                    width: 400.0,
                    height: 200.0,
                },
            )
        });

        // (a) TERMINATION — reaching here at all proves +Inf did not hang.
        assert_eq!(
            labels.len(),
            2,
            "form-1: a hostile gap ({bad}) must still place exactly 2 label \
             leaves through the production layout (got {}). Reaching this \
             assertion AT ALL proves the +Inf arm did not hang taffy's track- \
             expansion loop.",
            labels.len()
        );
        assert_eq!(
            fields.len(),
            2,
            "form-1: a hostile gap ({bad}) must still place exactly 2 field \
             leaves through the production layout (got {}).",
            fields.len()
        );

        // (b) FINITENESS — no NaN / Inf leaked into any committed rect.
        for (which, r) in [
            ("label[0]", labels[0]),
            ("label[1]", labels[1]),
            ("field[0]", fields[0]),
            ("field[1]", fields[1]),
        ] {
            assert!(
                rect_is_finite(r),
                "form-1: gap({bad}) leaked a non-finite rect into committed \
                 bounds for {which}: {r:?}. A NaN/Inf gap must be finitized to \
                 0.0 at the Form boundary (and the shared Grid stamp) so every \
                 cell origin stays finite — otherwise Form renders nowhere and \
                 hit-testing breaks.",
            );
        }

        // (c) NON-OVERLAP — the field column starts at or after the label
        //     column's right edge (a negative gap must not drive it backward).
        let label_col_right = labels[0].origin.x + labels[0].size.width;
        let eps = 0.5_f32;
        assert!(
            fields[0].origin.x + eps >= label_col_right,
            "form-1: gap({bad}) overlapped the field column onto the label \
             column — field left edge {} < label column right edge {}. A \
             negative gap must be floored to 0.0 so the field column never \
             starts left of the label column.",
            fields[0].origin.x,
            label_col_right
        );

        // The fields share one left edge regardless of the (now-finitized) gap.
        assert!(
            (fields[0].origin.x - fields[1].origin.x).abs() < eps,
            "form-1: gap({bad}) — both fields must still share one left edge \
             (got {} vs {}).",
            fields[0].origin.x,
            fields[1].origin.x
        );
    }
}

/// With the gap finitized to `0.0`, a hostile gap collapses to a ZERO inter-
/// column stride: the field left edge equals the label column's right edge
/// EXACTLY (not merely "non-overlapping"). Pins that the finitize floors to
/// `0.0` rather than to some arbitrary positive default.
#[test]
fn behav_form_hostile_gap_collapses_to_zero_stride() {
    let (labels, fields) = on_main(move || {
        let form = move || {
            Form::new()
                .gap(f32::NAN)
                .row("Name", test_box(60.0, 20.0))
                .row("Email Address", test_box(60.0, 20.0))
        };
        form_label_and_field_rects(
            form,
            Size {
                width: 400.0,
                height: 200.0,
            },
        )
    });

    let label_col_right = labels[0].origin.x + labels[0].size.width;
    let eps = 0.5_f32;
    assert!(
        (fields[0].origin.x - label_col_right).abs() < eps,
        "form-1: a NaN gap must finitize to 0.0, so the field column left edge \
         ({}) equals the label column right edge ({}) with NO stride. A field \
         left edge far from the label right edge would mean the gap was not \
         floored to 0.",
        fields[0].origin.x,
        label_col_right
    );
}

// ─── form.rs coverage (→ ~90%) ─────────────────────────────────────────────

/// An EMPTY form (no rows): `register_children` early-returns, so `grid_id`
/// stays `None` and `children()` yields nothing. Drives the real arena
/// registration (`insert_dyn` calls `register_children`).
#[test]
fn behav_form_empty_no_inner_grid_no_children() {
    let kids = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(22).unwrap()));
            // `form()` free fn (mirrors grid()/stack()) with no rows.
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(form()));
            let mut out: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut out);
            out
        })
    });
    assert!(
        kids.is_empty(),
        "an empty Form must register NO inner Grid (grid_id None) → children() \
         empty, got {} child id(s).",
        kids.len()
    );
}

/// A SINGLE-row form places exactly one label + one field through the
/// production layout (the n==1 `rows`/`columns` arm of `register_children`).
#[test]
fn behav_form_single_row_places_one_label_and_field() {
    let (labels, fields) = on_main(|| {
        let form = move || Form::new().gap(8.0).row("Only", test_box(50.0, 18.0));
        form_label_and_field_rects(
            form,
            Size {
                width: 300.0,
                height: 100.0,
            },
        )
    });
    assert_eq!(labels.len(), 1, "single-row Form → exactly 1 label leaf.");
    assert_eq!(fields.len(), 1, "single-row Form → exactly 1 field leaf.");
    assert!(
        rect_is_finite(labels[0]) && rect_is_finite(fields[0]),
        "single-row Form rects must be finite.",
    );
}

/// A MANY-row form (5 rows): the `rows = [Auto; N]` track vector and the
/// per-row `child_at` loop place all 5 label/field pairs, each on a distinct
/// (monotonically increasing) y baseline.
#[test]
fn behav_form_many_rows_all_placed_monotonic_y() {
    let (labels, fields) = on_main(|| {
        let form = move || {
            let mut form = Form::new().gap(6.0);
            for i in 0..5u32 {
                // Rows added via the builder; vary label width to exercise the
                // shared-Auto-column max over many rows.
                let label = format!("Field number {i}");
                form = form.row(label, test_box(40.0, 16.0));
            }
            form
        };
        form_label_and_field_rects(
            form,
            Size {
                width: 500.0,
                height: 400.0,
            },
        )
    });
    assert_eq!(labels.len(), 5, "5-row Form → 5 label leaves.");
    assert_eq!(fields.len(), 5, "5-row Form → 5 field leaves.");
    // All label x-origins shared (single Auto column) + y strictly increasing.
    let eps = 0.5_f32;
    for i in 1..labels.len() {
        assert!(
            (labels[i].origin.x - labels[0].origin.x).abs() < eps,
            "all label columns share one x origin; row {i} = {} vs row0 = {}.",
            labels[i].origin.x,
            labels[0].origin.x
        );
        assert!(
            labels[i].origin.y > labels[i - 1].origin.y,
            "row {i} label must sit BELOW row {} (monotonic y stacking): {} \
             !> {}.",
            i - 1,
            labels[i].origin.y,
            labels[i - 1].origin.y
        );
    }
}

/// `forget_child` clears `grid_id` when the inner Grid is removed from the
/// arena, so `children()` stops yielding the stale id (mirrors
/// `Container::forget_child`). Driven through the PRODUCTION removal path:
/// `arena.remove(grid_id)` resolves the Form as the Grid's parent (via the
/// `parent_of` reverse map stamped at insert) and dispatches `Form::
/// forget_child(grid_id)` — exactly as the runtime teardown does.
#[test]
fn behav_form_forget_child_clears_grid_id() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Register a 1-row Form through a real arena so
            // `register_children` builds the inner Grid + sets grid_id, and
            // the insert stamps the Grid→Form `parent_of` link.
            let form = move || Form::new().row("A", test_box(30.0, 12.0));
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(24).unwrap()));
            let form = runtime.scope_run(form);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(form));

            let mut kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut kids);
            let before = kids.clone();
            let grid_id = kids[0];

            // Remove the inner Grid via the arena — this dispatches the parent
            // Form's `forget_child(grid_id)` (resolved through `parent_of`),
            // clearing `grid_id` to None. Re-read children() — must be empty.
            runtime.arena_mut().remove(grid_id);
            let mut after: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut after);
            (before, after)
        })
    });
    assert_eq!(
        before.len(),
        1,
        "a 1-row Form exposes exactly its inner Grid as its single child."
    );
    assert!(
        after.is_empty(),
        "after forget_child(grid_id) the Form must stop yielding the stale \
         Grid id (grid_id cleared to None), got {} child id(s).",
        after.len()
    );
}

/// A non-zero, FINITE gap threads into the inner `Grid` and is honored by the
/// production solve: the field left edge equals `label_col_right + gap` (the
/// gap is genuinely applied, not silently dropped by the finitize). Pins that
/// the boundary finitize is a PASS-THROUGH for legal values.
#[test]
fn behav_form_finite_gap_threads_into_inner_grid() {
    let gap = 17.0_f32;
    let (labels, fields) = on_main(move || {
        let form = move || {
            Form::new()
                .gap(gap)
                .row("Name", test_box(60.0, 20.0))
                .row("Email Address", test_box(60.0, 20.0))
        };
        form_label_and_field_rects(
            form,
            Size {
                width: 400.0,
                height: 200.0,
            },
        )
    });
    let label_col_right = labels[0].origin.x + labels[0].size.width;
    let expected_field_x = label_col_right + gap;
    let eps = 0.5_f32;
    assert!(
        (fields[0].origin.x - expected_field_x).abs() < eps,
        "a finite gap ({gap}) must thread into the inner Grid unchanged: field \
         left edge expected {expected_field_x} (label_col_right {label_col_right} \
         + gap {gap}), got {}. The boundary finitize must be a no-op for legal \
         values.",
        fields[0].origin.x
    );
}

/// A REACTIVE label (`Signal<String>` coerced via `impl Into<MaybeSignal<
/// String>>`) resolves through the production layout: the label `Text` leaf is
/// placed with a finite, non-zero-width rect reflecting the signal's CURRENT
/// value. Pins the house reactive-field idiom (`Form::row` accepts a Signal
/// label), reading `peek()` to confirm the driving value.
#[test]
fn behav_form_reactive_signal_label_resolves_through_layout() {
    let (labels, fields, peeked) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let label: Signal<String> = Signal::new("Reactive Label Wide".to_string());
            let peeked = label.peek();
            // `Signal<String>` -> `MaybeSignal<String>` via `From<Signal<T>>`.
            let form = move || {
                Form::new()
                    .gap(10.0)
                    .row(label, test_box(50.0, 20.0))
                    .row("Short", test_box(50.0, 20.0))
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(25).unwrap()));
            let form = runtime.scope_run(form);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(form));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 400.0,
                height: 200.0,
            });

            let all = collect_descendant_rects(&runtime, root_id);
            let mut labels: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
                .iter()
                .filter(|(n, _)| *n == "Text")
                .map(|(_, r)| *r)
                .collect();
            let mut fields: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
                .iter()
                .filter(|(n, _)| *n == "TestBox")
                .map(|(_, r)| *r)
                .collect();
            labels.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
            fields.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
            (labels, fields, peeked)
        })
    });

    assert_eq!(
        peeked, "Reactive Label Wide",
        "signal drives the label value."
    );
    assert_eq!(labels.len(), 2, "reactive-label Form → 2 label leaves.");
    assert_eq!(fields.len(), 2, "reactive-label Form → 2 field leaves.");
    // The wider reactive label drives the shared Auto column width; both labels
    // share that column origin + width, and the rects are finite.
    let eps = 0.5_f32;
    assert!(
        rect_is_finite(labels[0]) && rect_is_finite(labels[1]),
        "reactive-label rects must be finite."
    );
    assert!(
        labels[0].size.width > eps,
        "the shared Auto label column (sized to the wider reactive label) must \
         have non-zero width, got {}.",
        labels[0].size.width
    );
    assert!(
        (labels[0].origin.x - labels[1].origin.x).abs() < eps,
        "both labels share the single Auto column origin (reactive row + static \
         row): {} vs {}.",
        labels[0].origin.x,
        labels[1].origin.x
    );
}
