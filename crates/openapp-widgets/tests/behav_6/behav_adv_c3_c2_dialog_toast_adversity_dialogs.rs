//! **Adversarial conformance — Card T (dialogs half).**
//!
//! Condition classes: **C3** (lifecycle hostility — focus-trap teardown while
//! the trap is active) and **C2** (mid-interaction model mutation — FormDialog
//! fields mutated mid-validation + apply/cancel races).
//!
//! Oracle = DOCUMENTED behavior, not merely no-crash:
//!
//! - **C3 focus-restore-on-dismiss** (`runtime.rs::unmount_modal`, WIDGETS.md
//!   §21 "On dismiss the runtime restores focus … to whatever field was focused
//!   before the popup opened"): focus restores to the pre-dialog widget ONLY IF
//!   it is still resident in the arena; a pre-dialog owner REMOVED while the
//!   dialog was open must NEVER be re-focused (slotmap generational keys make a
//!   removed id unambiguous — never re-focus a stale id). This is the
//!   adversarial teardown the pinned `behav_modal_dialog_production_lifecycle`
//!   witness #6 (normal restore) and #9 (modal-severed) do NOT cover: here the
//!   *prior owner* is the thing torn out mid-open.
//!
//! - **C2 FormDialog validation** (`form_dialog.rs::try_apply`, WIDGETS.md §22):
//!   `try_apply` reads the form's CURRENT (live) field values via
//!   `FormFields::validate`; on `Err` it writes `last_error` and STAYS OPEN with
//!   no reset (preserve the user's input); on `Ok` it fires `on_apply(&fields)`
//!   with the live values, resets every field to its construction value, then
//!   sets `visible=false`. A field mutated between two `try_apply` calls must be
//!   observed at its mutated value — no stale snapshot. `trigger_cancel` clears
//!   the error and closes regardless of validation state.
//!
//! Every witness drives the REAL production pipeline (`runtime.tick`, real
//! `Signal` writes, real `arena.remove`) and asserts band-aid-immune observables
//! (`focus().focused()`, `focus().scope_stack_depth()`, `last_error_signal().peek()`,
//! `visible().peek()`, the bound field signal). No `__p3_12_*` __test-support
//! hooks.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};

use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, UiEvent, Widget, WidgetHandle,
};
use openapp_widgets::{
    modal_dialog, text, FormDialog, FormError, FormField, FormFieldKind, FormFields, ModalDialog,
};

// ─── fresh runtime (unique WindowId per construction) ──────────────────────

fn fresh_runtime() -> Runtime {
    use std::sync::{Mutex, OnceLock};
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

// ─── A focusable leaf under the scrim ──────────────────────────────────────

struct FocusLeaf;
impl Renderable for FocusLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "FocusLeaf"
    }
}

// ─── Structural root overlapping children at the full viewport ─────────────
// (mirrors the pinned production-lifecycle `OverlapRoot`)

struct OverlapRoot {
    ids: Vec<WidgetId>,
}
impl Renderable for OverlapRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OverlapRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OverlapRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|id| StructuralChildPlacement::new(*id, rect))
                .collect(),
        ))
    }
}

// ════════════════════════════════════════════════════════════════════════
// Cell T1 — ModalDialog C3: focus-trap teardown, prior owner removed mid-open.
// ════════════════════════════════════════════════════════════════════════

/// Control (non-vacuous companion, mirrors pinned #6): a RESIDENT pre-dialog
/// owner is restored on close. Establishes the restore path fires at all so the
/// adversarial arm's "did NOT restore the stale id" is meaningful.
#[test]
fn modal_c3_control_resident_prior_owner_restored() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        // Two focusable leaves live under the modal so the tree stays non-empty.
        let (owner_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let (keep_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![owner_id, keep_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(owner_id));

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[T1 control] modal traps focus while open"
        );

        // Owner is STILL resident → restore fires.
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[T1 control] scope popped"
        );
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(owner_id),
            "[T1 control] a RESIDENT pre-dialog owner is restored on close"
        );
    });
}

/// Adversarial: the pre-dialog focus owner is REMOVED FROM THE ARENA while the
/// modal is open. On close the runtime must NOT re-focus the now-stale id — the
/// documented guard restores focus only to a still-resident widget. Band-aid-
/// immune post-conditions: scope popped (teardown completed), focus is NOT the
/// removed id, and any surviving focus target is a currently-resident widget
/// (never a stale/removed id). No panic through the whole teardown.
#[test]
fn modal_c3_prior_owner_removed_mid_open_no_stale_restore() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        let (owner_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        // A second resident leaf keeps the live subtree non-empty after the
        // owner is severed (so post-teardown layout has a valid child).
        let (keep_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let dialog: ModalDialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));
        let (modal_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![owner_id, keep_id, modal_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // owner holds focus before the modal opens.
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(owner_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(owner_id),
            "[T1 pre] owner holds focus before open"
        );

        // Open → mount → the mount captures `pre_dialog_focus = owner_id`.
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[T1 pre] focus scope trapped while open"
        );

        // ── Adversity: remove the prior focus owner WHILE the modal is open ──
        let removed = runtime.arena_mut().remove(owner_id);
        assert!(removed.is_some(), "[T1] owner was resident before removal");
        assert!(
            runtime.arena().get(owner_id).is_none(),
            "[T1] owner id is now stale (slotmap generational key freed)"
        );

        // Close → unmount → the restore guard must SKIP the stale owner.
        visible.set(false);
        tick(&mut runtime);

        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[T1] teardown still completes — the trap scope is popped even though the \
             prior owner vanished"
        );
        let focused = runtime.focus().focused().map(|h| h.id());
        assert_ne!(
            focused,
            Some(owner_id),
            "[T1] focus-restore must NOT re-focus the REMOVED prior owner (stale id) — \
             the guard restores only a still-resident widget"
        );
        if let Some(f) = focused {
            assert!(
                runtime.arena().get(f).is_some(),
                "[T1] whatever holds focus after teardown must be a currently-resident \
                 widget — never a stale/removed id (got {f:?})"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell T2 — FormDialog C3: same adversarial teardown.
// ════════════════════════════════════════════════════════════════════════

struct TrivialFields {
    flag: Signal<bool>,
}
impl FormFields for TrivialFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Flag",
            FormFieldKind::toggle(self.flag.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

#[test]
fn form_dialog_c3_prior_owner_removed_mid_open_no_stale_restore() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = fresh_runtime();
        let visible = runtime.scope_run(|| Signal::<bool>::new(false));

        let (owner_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let (keep_id, _) = runtime.insert_dyn_scoped(Box::new(FocusLeaf) as Box<dyn Widget>);
        let dialog: FormDialog<TrivialFields> = runtime.scope_run(|| {
            FormDialog::new(
                visible.clone(),
                TrivialFields {
                    flag: Signal::new(false),
                },
            )
            .title("Edit")
        });
        let (form_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(OverlapRoot {
            ids: vec![owner_id, keep_id, form_id],
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);

        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(owner_id));

        visible.set(true);
        tick(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[T2 pre] FormDialog traps focus while open"
        );

        // Remove the prior owner mid-open.
        let removed = runtime.arena_mut().remove(owner_id);
        assert!(removed.is_some(), "[T2] owner was resident before removal");

        visible.set(false);
        tick(&mut runtime);

        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[T2] FormDialog teardown pops the trap scope despite the vanished owner"
        );
        let focused = runtime.focus().focused().map(|h| h.id());
        assert_ne!(
            focused,
            Some(owner_id),
            "[T2] FormDialog focus-restore must NOT re-focus the removed prior owner"
        );
        if let Some(f) = focused {
            assert!(
                runtime.arena().get(f).is_some(),
                "[T2] post-teardown focus must be a resident widget (got {f:?})"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
// Cell T3 — FormDialog C2: fields mutated mid-validation + apply/cancel race.
// ════════════════════════════════════════════════════════════════════════

struct AmountFields {
    amount: Signal<Option<f64>>,
}
impl FormFields for AmountFields {
    /// The typed Apply payload: the LIVE amount at the moment of Apply
    /// (snapshotted BEFORE the post-Apply reset).
    type Values = f64;
    fn values(&self) -> f64 {
        self.amount.peek().unwrap()
    }
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Amount",
            FormFieldKind::number(self.amount.clone()),
            true,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        // Reads the LIVE field value — a mutation between two try_apply calls
        // must be observed here (no stale snapshot).
        if self.amount.peek().unwrap() < 0.0 {
            Err(FormError::field(0, "must be non-negative"))
        } else {
            Ok(())
        }
    }
}

/// The field signal is mutated between validation attempts. `try_apply` must
/// read the CURRENT value each time: an out-of-range mutation makes it stay open
/// with an error and no reset; a subsequent in-range mutation makes it apply
/// (with the LIVE value visible to `on_apply`), reset the field to its
/// construction value, and close. Band-aid-immune observables: `last_error`,
/// `visible`, the applied value captured in `on_apply`, and the post-apply
/// reset value of the bound signal.
#[test]
fn form_dialog_c2_try_apply_reads_live_mutated_field_value() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let runtime = fresh_runtime();
        runtime.scope_run(|| {
            let visible = Signal::<bool>::new(true);
            let amount = Signal::<Option<f64>>::new(Some(5.0)); // construction value = 5.0
            let applied_seen: Rc<Cell<Option<f64>>> = Rc::new(Cell::new(None));
            let apply_count = Rc::new(Cell::new(0u32));

            let seen = applied_seen.clone();
            let count = apply_count.clone();
            let dialog: FormDialog<AmountFields> =
                openapp_widget::build_arena::detached_build(|| {
                    FormDialog::new(
                        visible.clone(),
                        AmountFields {
                            amount: amount.clone(),
                        },
                    )
                    .title("Amount")
                    .reset_on_apply(true)
                });
            // Owner ruling #1: the applied value arrives as the `applied()`
            // one-shot's payload — snapshotted by `values()` BEFORE the reset.
            let _applied_sub = dialog.applied().subscribe(move |v: &f64| {
                seen.set(Some(*v));
                count.set(count.get() + 1);
            });
            let last_error = dialog.last_error_signal();

            // ── Mutate the field to an INVALID value, then try to apply ──
            amount.set(Some(-1.0));
            dialog.try_apply();
            SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                last_error.peek().is_some(),
                "[T3] an out-of-range mutation makes try_apply fail (last_error set)"
            );
            assert_eq!(
                last_error.peek().as_ref().map(|e| e.target),
                Some(openapp_widgets::FormErrorTarget::Field(0)),
                "[T3] the error names the offending field"
            );
            assert!(
                visible.peek(),
                "[T3] a failed validation must keep the dialog OPEN (preserve input)"
            );
            assert_eq!(
                apply_count.get(),
                0,
                "[T3] `applied` did NOT fire on failure"
            );
            assert_eq!(
                amount.peek().unwrap(),
                -1.0,
                "[T3] no reset on failure — the mutated (invalid) input is preserved"
            );

            // ── Mutate to a VALID value, then apply ──
            amount.set(Some(10.0));
            dialog.try_apply();
            SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                applied_seen.get(),
                Some(10.0),
                "[T3] `applied` must carry the LIVE mutated value (10.0), not a stale \
                 snapshot of 5.0 or -1.0"
            );
            assert_eq!(apply_count.get(), 1, "[T3] `applied` fired exactly once");
            assert!(
                last_error.peek().is_none(),
                "[T3] a successful apply clears the prior validation error"
            );
            assert!(
                !visible.peek(),
                "[T3] a successful apply closes the dialog (visible=false)"
            );
            assert_eq!(
                amount.peek().unwrap(),
                5.0,
                "[T3] a successful apply re-seeds the Number field to its CONSTRUCTION \
                 value (5.0) — symmetric reset, documented in try_apply"
            );
        });
    });
}

/// Apply/cancel race: after a FAILED apply leaves the dialog open with an error
/// showing, `trigger_cancel` must clear the error and close regardless of the
/// (still-invalid) validation state — cancel wins over a pending error.
#[test]
fn form_dialog_c2_cancel_after_failed_apply_clears_error_and_closes() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let runtime = fresh_runtime();
        runtime.scope_run(|| {
            let visible = Signal::<bool>::new(true);
            let amount = Signal::<Option<f64>>::new(Some(0.0));
            let cancel_count = Rc::new(Cell::new(0u32));
            let cc = cancel_count.clone();
            let dialog: FormDialog<AmountFields> =
                openapp_widget::build_arena::detached_build(|| {
                    FormDialog::new(
                        visible.clone(),
                        AmountFields {
                            amount: amount.clone(),
                        },
                    )
                    .title("Amount")
                });
            let _cancel_sub = dialog.cancelled().subscribe(move |_| cc.set(cc.get() + 1));
            let last_error = dialog.last_error_signal();

            // Force a validation failure so the dialog is open WITH an error.
            amount.set(Some(-5.0));
            dialog.try_apply();
            SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(last_error.peek().is_some(), "[T3-cancel pre] error showing");
            assert!(visible.peek(), "[T3-cancel pre] still open");

            // Cancel while the error is still displayed and the value invalid.
            dialog.trigger_cancel();
            SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                last_error.peek().is_none(),
                "[T3-cancel] trigger_cancel clears the pending validation error"
            );
            assert!(
                !visible.peek(),
                "[T3-cancel] trigger_cancel closes the dialog regardless of validity"
            );
            assert_eq!(
                cancel_count.get(),
                1,
                "[T3-cancel] `cancelled` fired exactly once"
            );
            // The field is NOT reset by cancel (only Apply resets) — the invalid
            // value is left as-is; coherent per the documented reset asymmetry.
            assert_eq!(
                amount.peek().unwrap(),
                -5.0,
                "[T3-cancel] cancel does not reset fields — value left untouched"
            );
        });
    });
}
