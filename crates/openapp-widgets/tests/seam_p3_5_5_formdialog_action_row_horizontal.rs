//! **P3.5.5 carrier — FormDialog action-row horizontal layout.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-5-formdialog-action-row-horizontal-layout.md`.
//! Cell sub-axis: **D4 × L5 — macOS HIG action-row layout**.
//!
//! # AP#15 BINDING — was RED on main `d7371b5`; now GREEN at carrier
//!
//! Pre-fix: `FormDialog<F>` appended Apply / Cancel as two `Column`
//! children — see the pre-P3.5.5 source at
//! `crates/openapp-widgets/src/form_dialog.rs:678`
//! (`wrapper = wrapper.child(apply_button).child(cancel_button);`).
//! Column lays children vertically: Apply at row N, Cancel at row
//! N+1. `Apply.center.y != Cancel.center.y` — violates the macOS
//! HIG action-row convention (Cancel LEFT of primary at the SAME
//! vertical baseline; both right-aligned at content-rect bottom-
//! right). Post-fix: a `Row` wrapper with a leading flex-spacer
//! pushes the buttons to the right; Cancel before Apply.
//!
//! # Test shape — Runtime arena layout + bounds lookup
//!
//! Each test:
//! 1. Constructs a `FormDialog<TestFields>` with one Text + one Toggle
//!    field (the minimum FormFields shape that still drives the
//!    action-row composition).
//! 2. Inserts the dialog through `WidgetArena::insert_dyn` to migrate
//!    every constructed child into the arena (TextField + toggle
//!    Button + Apply + Cancel + per-field labels + error texts).
//! 3. Sets the dialog as the root + drives `Runtime::layout(viewport)`
//!    so every child gets a resolved `WidgetBounds` entry.
//! 4. Walks descendants via `Widget::children`, finds the two final
//!    `Button`-`type_name()` widgets in pre-order — the last two
//!    Buttons are Cancel (penultimate) and Apply (final), since the
//!    action row is built as
//!    `row().child(spacer()).child(cancel_button).child(apply_button)`.
//! 5. Looks up each Button's bounds via
//!    `Runtime::bounds_for_test_support()` + asserts the macOS HIG
//!    action-row contract:
//!    - `Apply.center.x > Cancel.center.x`     (Apply right of Cancel)
//!    - `Apply.center.y == Cancel.center.y`    (same vertical baseline)
//!    - Apply right-aligned at the row's content-rect right edge
//!    - Leading flex spacer pushes the pair to the right edge.
//!
//! # Load-bearing per AP#18
//!
//! Reverting the production composition at
//! `crates/openapp-widgets/src/form_dialog.rs::FormDialog::new` back
//! to the two-Column-child shape causes:
//!
//! - `seam_p3_5_5_formdialog_apply_right_of_cancel_horizontal` FAILS
//!   on the `Apply.center.y == Cancel.center.y` invariant — vertical
//!   stacking puts Apply at one row above (or below, depending on
//!   declaration order) Cancel, so the y-coords differ by the Column
//!   gap + button height.
//! - `seam_p3_5_5_cancel_left_of_apply_position_pin` FAILS on
//!   `Apply.center.x > Cancel.center.x` — Column children share the
//!   same x-coord (left-aligned in the wrapper).
//! - `seam_p3_5_5_action_row_right_alignment_cross_window_size` FAILS
//!   on the right-edge alignment — Column children sit at the
//!   wrapper's left edge regardless of window size.
//!
//! # SEAM-TEST-TAXONOMY annotations
//!
//! Per AP#17 BINDING + Phase 3.5 INDEX D6:
//!
//! 1. `seam_p3_5_5_formdialog_apply_right_of_cancel_horizontal` —
//!    `mechanism-witness` (carrier flip from P3.5.0 `kind=diagnostic`
//!    per closure-sharing protocol §5).
//! 2. `seam_p3_5_5_cancel_left_of_apply_position_pin` —
//!    `mechanism-witness`.
//! 3. `seam_p3_5_5_action_row_right_alignment_cross_window_size` —
//!    `ship-gate` (cross-window-size cascade pin).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Phase 3.2 P3.2.3 worker-init: install the
            // openapp-text TextModelRegistryImpl factory so
            // FormDialog's real `TextField` child widgets can
            // register their text models during
            // `arena.insert_dyn`. Idempotent process-wide hook.
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

// ─── Test fixtures ────────────────────────────────────────────────────

/// Minimal `FormFields` impl for the action-row carrier tests — one
/// `FormFieldKind::Text` + one `FormFieldKind::Toggle`. Mirrors the
/// `examples/todo` `TodoItemFields` shape (the AP#11 production
/// caller).
struct TestFields {
    title: Signal<String>,
    important: Signal<bool>,
}

impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Title", FormFieldKind::text(self.title.clone()), true),
            FormField::new(
                "Important",
                FormFieldKind::toggle(self.important.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        if self.title.peek().is_empty() {
            return Err(FormError::field(0, "title required"));
        }
        Ok(())
    }
}

/// Mint a per-test `Runtime` with a no-op repaint callback. The
/// `WindowId` seed keeps internal state isolated when many tests run
/// in the same singleton scope.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal, in pre-order (parent before
/// children). Mirrors the runtime's `paint_subtree` walk; the returned
/// vec preserves declaration order, which the tests use to identify
/// Cancel / Apply by their position within the action row.
fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// Find the two Button widgets that compose the FormDialog's
/// auto-appended action row. The action-row composition is:
///
/// ```ignore
/// row().gap(ACTION_ROW_GAP).child(spacer()).child(cancel_button).child(apply_button)
/// ```
///
/// So the LAST two Buttons in pre-order traversal are Cancel
/// (penultimate) and Apply (final). The Toggle-field bridge also
/// emits a Button (with a `[x] Important` / `[ ] Important` derived
/// label) — that toggle button precedes Cancel + Apply because the
/// per-field widgets are appended BEFORE the action row in
/// `FormDialog::new`.
///
/// Returns `(cancel_id, apply_id)`.
fn find_cancel_apply_button_ids(arena: &WidgetArena, root: WidgetId) -> (WidgetId, WidgetId) {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);

    let mut button_ids: Vec<WidgetId> = Vec::new();
    for id in &all_ids {
        if let Some(widget) = arena.get(*id) {
            if widget.type_name() == "Button" {
                button_ids.push(*id);
            }
        }
    }

    assert!(
        button_ids.len() >= 2,
        "FormDialog<TestFields> must have at least 2 Button descendants (Cancel + Apply + the Toggle-field bridge button). Found {} Buttons among {} descendants. The action-row composition at form_dialog.rs::FormDialog::new is missing or unwired.",
        button_ids.len(),
        all_ids.len(),
    );

    let n = button_ids.len();
    (button_ids[n - 2], button_ids[n - 1])
}

/// Read a widget's bounds rect from the runtime's bounds sidecar.
/// Panics with a clear diagnostic if missing (post-`Runtime::layout`
/// every registered widget must have an entry per the
/// `WidgetBounds`-vs-runtime invariant).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P3.5.5 — widget `{}` (id {}) has NO entry in the WidgetBounds sidecar after Runtime::layout(viewport). The FormDialog's __lay_out_children path did not reach this widget. See form_dialog.rs::FormDialog::__lay_out_children + the action-row composition.",
                label,
                id.raw().get()
            )
        })
}

/// Build a FormDialog, register it in a fresh Runtime arena, run a
/// single layout pass at the given viewport, and return the runtime +
/// the dialog's root id. The dialog's visibility signal is set to
/// `true` so layout reaches the body's contents.
fn build_and_layout(viewport: Size, runtime_seed: u64) -> (Runtime, WidgetId) {
    let visible = Signal::new(true);
    let fields = TestFields {
        title: Signal::new(String::from("seed")),
        important: Signal::new(false),
    };
    let mut runtime = make_runtime(runtime_seed);
    let dialog = runtime.scope_run(|| FormDialog::new(visible, fields).title("Add Item"));

    let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
    runtime.set_root(dialog_id);
    runtime.layout(viewport);
    (runtime, dialog_id)
}

// ─── T1: Apply right of Cancel + same vertical baseline ───────────────

/// **P3.5.5 carrier flip — Apply right of Cancel, same vertical baseline.**
///
/// Pre-fix: `Apply.center.y < Cancel.center.y` (Column stacked them
/// vertically; Apply appended first ⇒ Apply at row N, Cancel at row
/// N+1).
///
/// Post-fix:
/// - `Apply.center.x > Cancel.center.x`            (Apply right of Cancel)
/// - `(Apply.center.y - Cancel.center.y).abs() < 1.0`  (same baseline)
/// - `Cancel.right <= Apply.left + 1px`            (no overlap)
///
/// **Mutation pin (AP#18 load-bearing).** Reverting
/// `FormDialog::new`'s action-row composition back to the pre-P3.5.5
/// `wrapper.child(apply_button).child(cancel_button)` Column-child
/// shape causes:
/// - Cancel + Apply land on different rows → y-baseline assertion fails
/// - Cancel + Apply share the same x → no-overlap assertion fails
///   (they fully overlap horizontally).
// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=FormDialog Apply-Cancel buttons land on a single horizontal row with Apply right of Cancel and same y-baseline via row+leading-spacer composition
#[test]
fn seam_p3_5_5_formdialog_apply_right_of_cancel_horizontal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            let (runtime, dialog_id) = build_and_layout(viewport, 0x5005_0001);

            let (cancel_id, apply_id) = find_cancel_apply_button_ids(&runtime.arena(), dialog_id);
            let cancel = bounds_of(&runtime, cancel_id, "Cancel");
            let apply = bounds_of(&runtime, apply_id, "Apply");

            let cancel_center_x = cancel.origin.x + cancel.size.width * 0.5;
            let cancel_center_y = cancel.origin.y + cancel.size.height * 0.5;
            let apply_center_x = apply.origin.x + apply.size.width * 0.5;
            let apply_center_y = apply.origin.y + apply.size.height * 0.5;

            // AC1 — Apply right of Cancel.
            assert!(
                apply_center_x > cancel_center_x,
                "P3.5.5 AC1 violation — Apply.center.x ({apply_center_x}) must be > Cancel.center.x ({cancel_center_x}). \
                 Pre-fix Column composition stacks them with the same x. Cancel rect = {cancel:?}, Apply rect = {apply:?}.",
            );

            // AC2 — same vertical baseline.
            let y_drift = (apply_center_y - cancel_center_y).abs();
            assert!(
                y_drift < 1.0,
                "P3.5.5 AC2 violation — Apply.center.y ({apply_center_y}) must match Cancel.center.y ({cancel_center_y}) within 1.0 px (drift = {y_drift}). \
                 Pre-fix Column composition produces ~36 px vertical drift. Cancel rect = {cancel:?}, Apply rect = {apply:?}.",
            );

            // AC2b — strictly no horizontal overlap.
            let cancel_right = cancel.origin.x + cancel.size.width;
            assert!(
                cancel_right <= apply.origin.x + 1.0,
                "P3.5.5 AC2b violation — Cancel.right ({cancel_right}) must be <= Apply.left ({}) within 1.0 px tolerance. \
                 The Row's gap setting failed to separate the buttons. Cancel rect = {cancel:?}, Apply rect = {apply:?}.",
                apply.origin.x,
            );
        });
    });
}

// ─── T2: Cancel left of Apply position pin ────────────────────────────

/// **Cancel-button position pin — left of Apply, on the right side of
/// the row.**
///
/// Companion to T1; pins the Cancel side of the action-row contract
/// with an explicit witness on Cancel's coords. Distinct from T1
/// because T1 covers ordering and baseline, while T2 specifically pins
/// that the LEADING SPACER pushed the pair toward the right edge —
/// dropping the spacer keeps Cancel left of Apply (T1 still passes)
/// but lands the pair at the left edge of the row (T2 fails).
///
/// Asserts:
/// - `Cancel.center.x < Apply.center.x` (mirror of T1).
/// - `Cancel.origin.x > content_rect.left + content_rect.width * 0.3`
///   — Cancel is past 30% of the content rect width past the left edge.
///   The leading flex-spacer is doing its job.
///
/// **Mutation pin (AP#18 load-bearing).** Dropping the leading
/// `spacer()` from the action-row composition makes the Row left-align
/// by default → Cancel + Apply pack at the row's left edge →
/// `Cancel.origin.x` near content rect left → the 30%-of-width
/// assertion fails.
// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=FormDialog Cancel button sits in the right portion of the action row left of Apply, leading flex-spacer pushes the pair to the row's right edge
#[test]
fn seam_p3_5_5_cancel_left_of_apply_position_pin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            let (runtime, dialog_id) = build_and_layout(viewport, 0x5005_0002);

            // Dialog content rect (60% of viewport per
            // `crate::dialog::dialog_content_rect`).
            let content_rect_left = 0.5 * (viewport.width - viewport.width * 0.6);
            let content_rect_width = viewport.width * 0.6;

            let (cancel_id, apply_id) = find_cancel_apply_button_ids(&runtime.arena(), dialog_id);
            let cancel = bounds_of(&runtime, cancel_id, "Cancel");
            let apply = bounds_of(&runtime, apply_id, "Apply");

            let cancel_center_x = cancel.origin.x + cancel.size.width * 0.5;
            let apply_center_x = apply.origin.x + apply.size.width * 0.5;

            // Cancel left of Apply.
            assert!(
                cancel_center_x < apply_center_x,
                "P3.5.5 Cancel-left-of-Apply pin violated — Cancel.center.x ({cancel_center_x}) must be < Apply.center.x ({apply_center_x}). \
                 Action-row composition lost the cancel-before-apply child order. Cancel rect = {cancel:?}, Apply rect = {apply:?}.",
            );

            // Cancel in the right portion of the content rect.
            let cancel_threshold_x = content_rect_left + content_rect_width * 0.3;
            assert!(
                cancel.origin.x > cancel_threshold_x,
                "P3.5.5 leading-spacer pin violated — Cancel.origin.x ({}) must be > {cancel_threshold_x} (30% of content width past the left edge). \
                 The action-row's leading flex-spacer failed to push the button pair toward the right edge. Cancel rect = {cancel:?}, content_rect left = {content_rect_left}, width = {content_rect_width}.",
                cancel.origin.x,
            );
        });
    });
}

// ─── T3: Cross-window-size right-alignment ship-gate ──────────────────

/// **Right-alignment cascade across multiple window sizes.**
///
/// The action-row right-alignment must scale with the dialog content
/// rect's right edge — at 600×450, 800×600, and 1200×900 viewports
/// the Apply button's right edge must track the content rect's right
/// edge within a small tolerance.
///
/// **Mutation pin (AP#18 load-bearing).** Reverting the action-row to
/// two Column children produces Apply at the LEFT edge of the wrapper
/// at every viewport — `Apply.origin.x` does NOT scale with the
/// content rect's right edge. The right-alignment assertion fails at
/// every viewport (Apply.right stays near the left edge while the
/// content rect's right edge grows with the window).
// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=ship-gate; mechanism=FormDialog action-row right-alignment scales with content rect right edge across multiple viewports via leading flex-spacer cascade
#[test]
fn seam_p3_5_5_action_row_right_alignment_cross_window_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let viewports = [
                Size {
                    width: 600.0,
                    height: 450.0,
                },
                Size {
                    width: 800.0,
                    height: 600.0,
                },
                Size {
                    width: 1200.0,
                    height: 900.0,
                },
            ];

            for (i, viewport) in viewports.iter().enumerate() {
                let seed = 0x5005_1000 + i as u64;
                let (runtime, dialog_id) = build_and_layout(*viewport, seed);

                // w5-62 (R1): the card FITS its form, so the content rect is
                // the form's own column — its full-width text field spans it
                // (the card is no longer the 60 % window fraction).
                let (content_rect_left, content_rect_right) = {
                    let mut ids = Vec::new();
                    collect_descendants_preorder(&runtime.arena(), dialog_id, &mut ids);
                    let field = ids
                        .into_iter()
                        .find(|id| runtime.arena().get(*id).is_some_and(|w| w.type_name() == "TextField"))
                        .expect("the form's text field");
                    let r = bounds_of(&runtime, field, "TextField");
                    (r.origin.x, r.origin.x + r.size.width)
                };

                let (cancel_id, apply_id) =
                    find_cancel_apply_button_ids(&runtime.arena(), dialog_id);
                let cancel = bounds_of(&runtime, cancel_id, "Cancel");
                let apply = bounds_of(&runtime, apply_id, "Apply");

                // Apply's right edge must be within a generous slack
                // of the content rect's right edge. The slack accounts
                // for:
                //   - FormDialog's INSET wrapper inset (8 px)
                //   - Column's inner padding (0 px in this composition)
                // 32 px is generous enough to tolerate the inset
                // while still failing decisively if Apply lands at
                // the LEFT edge (a spacer-regression hypothetical).
                let apply_right = apply.origin.x + apply.size.width;
                let slack = 32.0;
                assert!(
                    (content_rect_right - apply_right).abs() <= slack,
                    "P3.5.5 cross-size right-alignment violated at viewport {viewport:?} — Apply.right ({apply_right}) must be within ±{slack} px of content_rect.right ({content_rect_right}). \
                     The action-row's right-alignment failed to scale with the content rect. Apply rect = {apply:?}, Cancel rect = {cancel:?}, content_rect [{content_rect_left}..{content_rect_right}].",
                );

                // Cross-size sanity: Cancel still left of Apply at
                // every viewport.
                assert!(
                    cancel.origin.x + cancel.size.width <= apply.origin.x + 1.0,
                    "P3.5.5 cross-size Cancel-left-of-Apply violated at viewport {viewport:?} — Cancel.right ({}) must be <= Apply.left ({}). Cancel rect = {cancel:?}, Apply rect = {apply:?}.",
                    cancel.origin.x + cancel.size.width,
                    apply.origin.x,
                );
            }
        });
    });
}
