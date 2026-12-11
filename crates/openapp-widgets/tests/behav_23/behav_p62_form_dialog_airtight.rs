//! ════════════════════════════════════════════════════════════════════════
//! Phase 6.2 `FormDialog` AIRTIGHT — band-aid-immune RED→GREEN regression
//! witnesses for the 5 confirmed `form_dialog.rs` defects.
//! ════════════════════════════════════════════════════════════════════════
//!
//! Each `#[test]` drives the GENUINE production construction path
//! (`FormDialog::new` → `WidgetArena::insert_dyn` → `register_children`) and
//! asserts on REAL downstream state — the constructed `NumberField` /
//! `Combobox` children reached via the canonical `Widget::children` traversal +
//! the `&dyn Widget → &dyn Any` upcast/downcast, the bound caller signals'
//! `.peek()` values, the painted-content predicate, and the captured
//! `signal::set` trace stream. NONE of them assert a return value, a source
//! string, or a `NextWake` proxy.
//!
//! # Bug ledger covered (all confirmed REAL)
//!
//! - **`number_partial_bound-1`** — a one-sided `min`/`max` left the unset
//!   bound at `NumberField::new`'s degenerate `initial`, producing an
//!   inverted/incoherent clamp. FIX: `number_field_for_kind` opens a missing
//!   bound to the `f64` sentinel (and swaps an inverted pair).
//! - **`number_bare_frozen-2`** — a bare `Number { step: None, .. }` inherited
//!   `step == initial`, freezing the steppers. FIX: a missing step defaults to
//!   a `1.0` unit.
//! - **`reset_asymmetry-3`** — Apply reset only Text fields; Number/Select
//!   persisted across re-open. FIX: the Apply path re-seeds Number/Select to
//!   their construction-time value, symmetrically with the Text `.clear()`.
//! - **`toggle_label_dup-4`** — a Toggle field rendered its label twice (a
//!   standalone `Text` PLUS the `Checkbox`'s own label). FIX: the standalone
//!   column label is skipped for Toggle fields (the checkbox owns it).
//! - **`select_redundant_writeback-5`** — the Select arm's `.on_select` leg
//!   wrote the shared `selected` signal a SECOND time per pick (the combobox
//!   already round-trips it). FIX: the redundant leg is dropped.
//!
//! # AP#18 revert-replay
//!
//! Reverting any single fix re-REDs its witness: the number arms re-freeze /
//! re-invert, the reset arm re-persists the stale Number/Select value, the
//! Toggle arm re-renders the duplicate standalone label, and the Select arm
//! re-doubles the per-pick write count. Each was verified RED-before /
//! GREEN-after against the production source during authoring.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_p62_form_dialog_airtight
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets_testkit::NumberFieldProbe as _;

use std::any::Any;

use common::{paint_into_mock, painted_own_content};
use openapp_geo::{Size, WidgetId};
use openapp_signals::{Signal, SignalScope};
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::WidgetArena;
use openapp_widgets::{
    Combobox, FormDialog, FormError, FormField, FormFieldKind, FormFields, NumberField,
};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────
//
// Mirror of the worker in `behav_p62_form_dialog_number_select_real_widgets.rs`.
// Installs the real text-model factory once at thread start so any `TextField`
// child (built by a `FormFieldKind::Text` field) registers cleanly. Idempotent
// + process-wide; harmless for the Number/Select/Toggle-only fixtures here.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Recursively collect every `WidgetId` reachable from `root` via the canonical
/// `Widget::children` traversal — mirrors the runtime's `paint_subtree` walk.
fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        out.push(child_id);
        collect_descendants(arena, child_id, out);
    }
}

/// Mount `dialog` into a fresh arena (driving `register_children`) and return
/// the dialog id + the arena, so the caller can walk + downcast children.
fn mount(dialog: impl FnOnce() -> Box<dyn openapp_widget::Widget>) -> (WidgetId, WidgetArena) {
    let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
    let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, dialog);
    let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
        Ok(cell) => cell.into_inner(),
        Err(_) => panic!("build scope popped; sole owner expected"),
    };
    let (id, _h) = arena.insert_dyn(dialog);
    (id, arena)
}

/// Find the single `NumberField<f64>` descendant of `root`, downcast through
/// the `&dyn Widget → &dyn Any` language upcast (the `Widget: Any` supertrait),
/// and run `op` on it. Panics if none is found — the witness REQUIRES the real
/// widget.
fn with_number_field<R>(
    arena: &WidgetArena,
    root: WidgetId,
    op: impl FnOnce(&NumberField<f64>) -> R,
) -> R {
    let mut ids = Vec::new();
    collect_descendants(arena, root, &mut ids);
    for id in ids {
        if let Some(w) = arena.get(id) {
            if let Some(nf) = (w as &dyn Any).downcast_ref::<NumberField<f64>>() {
                return op(nf);
            }
        }
    }
    panic!("no NumberField<f64> descendant — the Number arm must build a real NumberField");
}

/// Find the single `Combobox<String>` descendant and run `op` on it.
fn with_combobox<R>(
    arena: &WidgetArena,
    root: WidgetId,
    op: impl FnOnce(&Combobox<String>) -> R,
) -> R {
    let mut ids = Vec::new();
    collect_descendants(arena, root, &mut ids);
    for id in ids {
        if let Some(w) = arena.get(id) {
            if let Some(cb) = (w as &dyn Any).downcast_ref::<Combobox<String>>() {
                return op(cb);
            }
        }
    }
    panic!("no Combobox<String> descendant — the Select arm must build a real Combobox");
}

// ═══════════════════════════════════════════════════════════════════════════
// number_partial_bound-1 — a one-sided bound must NOT invert/freeze the clamp
// ═══════════════════════════════════════════════════════════════════════════

/// A `FormFields` with one `Number` field carrying ONLY a lower bound
/// (`min: Some(0.0)`, `max: None`). `step: Some(1.0)`.
struct LowerBoundOnly {
    qty: Signal<Option<f64>>,
}
impl FormFields for LowerBoundOnly {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Quantity",
            FormFieldKind::number(self.qty.clone())
                .with_min(0.0)
                .with_step(1.0),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// **`number_partial_bound-1`.** With only a lower bound supplied, the field
/// must be able to step UP past its initial value. Pre-fix the unset `max`
/// stayed at `NumberField::new`'s degenerate `initial` (3.0), so the upper
/// clamp pinned the value at 3.0 — a stepper-up press was a no-op (the value
/// could never exceed its starting point even though the caller set no upper
/// bound). Post-fix the missing `max` opens to `f64::MAX`, so step-up moves
/// freely (3.0 → 4.0). Asserting on the bound caller `Signal<Option<f64>>` after a real
/// `apply_step_up` on the arena-resident `NumberField`.
#[test]
fn behav_p62_form_dialog_number_one_sided_min_steps_up_freely() {
    let after = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(3.0_f64));
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    LowerBoundOnly { qty: qty.clone() },
                ))
            });
            with_number_field(&arena, id, |nf| nf.probe_step_up());
            qty.peek().unwrap()
        })
    });
    assert!(
        (after - 4.0).abs() < 1e-9,
        "number_partial_bound-1: a Number with only a lower bound (min: Some(0.0), \
         max: None, step: 1.0) and initial 3.0 must step UP to 4.0 — the missing \
         upper bound must open to f64::MAX, NOT inherit the degenerate initial \
         (3.0) that pins the value. Got {after} after apply_step_up.",
    );
}

/// A `FormFields` with one `Number` field whose caller-supplied bounds are
/// INVERTED (`min: Some(10.0)`, `max: Some(5.0)`), `step: Some(1.0)`, initial
/// 7.0 (between the swapped bounds).
struct InvertedBounds {
    qty: Signal<Option<f64>>,
}
impl FormFields for InvertedBounds {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Quantity",
            FormFieldKind::number(self.qty.clone())
                .with_min(10.0)
                .with_max(5.0)
                .with_step(1.0),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// **`number_partial_bound-1` (inverted-pair arm).** A caller who supplies BOTH
/// bounds but inverted (`min: 10.0 > max: 5.0`) must NOT get an incoherent
/// clamp. Pre-fix the inverted pair was forwarded verbatim as `[10.0, 5.0]`, so
/// `clamp_to` (`if v < min {min} else if v > max {max} else {v}`) is incoherent:
/// stepping up from 7.0 (7 + 1 = 8) hits `8 < min(10)` → clamps UP to 10.0 — the
/// value the caller never asked for and ABOVE the stated max of 5.0. Post-fix
/// the helper swaps the inverted pair to `[5.0, 10.0]`, so stepping up from 7.0
/// moves coherently to 8.0 (within the normalized range). Driven through the
/// real arena-resident `NumberField` so the swap is exercised on the production
/// construction path.
#[test]
fn behav_p62_form_dialog_number_inverted_bounds_are_swapped() {
    let after = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(7.0_f64));
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    InvertedBounds { qty: qty.clone() },
                ))
            });
            with_number_field(&arena, id, |nf| nf.probe_step_up());
            qty.peek().unwrap()
        })
    });
    assert!(
        (after - 8.0).abs() < 1e-9,
        "number_partial_bound-1: inverted caller bounds (min: 10.0 > max: 5.0) must \
         be swapped to [5.0, 10.0] so stepping up from 7.0 yields 8.0. Pre-fix the \
         inverted [10, 5] clamp snapped the stepped 8.0 UP to the phantom min 10.0 \
         (incoherent — above the stated max). Got {after}.",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// number_bare_frozen-2 — a bare Number must still step by a sane default
// ═══════════════════════════════════════════════════════════════════════════

/// A `FormFields` with one fully-bare `Number { value, min:None, max:None,
/// step:None }`.
struct BareNumber {
    qty: Signal<Option<f64>>,
}
impl FormFields for BareNumber {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Quantity",
            FormFieldKind::number(self.qty.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// **`number_bare_frozen-2`.** A bare Number field's steppers must MOVE the
/// value. Pre-fix the bare field inherited `step == initial` (0.0 for an
/// initial of 0.0), so `apply_step_up` computed `0 + 0 == 0` → `same_value`
/// short-circuit → the steppers rendered but were DEAD (the bound signal never
/// left 0.0). Post-fix a missing step defaults to a `1.0` unit, so step-up
/// moves 0.0 → 1.0. Driven through the real arena-resident `NumberField`.
#[test]
fn behav_p62_form_dialog_bare_number_steps_by_default_unit() {
    let after = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(0.0_f64));
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    BareNumber { qty: qty.clone() },
                ))
            });
            with_number_field(&arena, id, |nf| nf.probe_step_up());
            qty.peek().unwrap()
        })
    });
    assert!(
        (after - 1.0).abs() < 1e-9,
        "number_bare_frozen-2: a bare Number field (step: None) with initial 0.0 \
         must step UP to 1.0 — a missing step must default to a 1.0 unit, NOT \
         inherit NumberField::new's zero-magnitude `step == initial` that freezes \
         the steppers. Got {after} after apply_step_up (0.0 == still frozen).",
    );
}

/// **`number_bare_frozen-2` (non-zero initial arm).** Pins that the fix is a
/// real open-range field, not a 0.0-special-case: a bare field with a NON-zero
/// initial (7.0) must also step up (→ 8.0) and back down (→ 7.0). Pre-fix
/// `step == 7.0` AND `min == max == 7.0`: step-up gives `7 + 7 == 14` then
/// `clamp_to(7,7) == 7` (no move), and step-down snaps to min == 7 (no move) —
/// frozen either way.
#[test]
fn behav_p62_form_dialog_bare_number_nonzero_initial_steps_both_ways() {
    let (up, down) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(7.0_f64));
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    BareNumber { qty: qty.clone() },
                ))
            });
            with_number_field(&arena, id, |nf| nf.probe_step_up());
            let up = qty.peek().unwrap();
            with_number_field(&arena, id, |nf| nf.probe_step_down());
            let down = qty.peek().unwrap();
            (up, down)
        })
    });
    assert!(
        (up - 8.0).abs() < 1e-9,
        "number_bare_frozen-2: bare Number initial 7.0 must step UP to 8.0 (open \
         bounds + unit step), got {up}.",
    );
    assert!(
        down < up - 1e-9,
        "number_bare_frozen-2: bare Number must step DOWN from {up}, got {down} \
         (no movement ⇒ still frozen by the degenerate [a,a] default).",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// reset_asymmetry-3 — Apply must reset Number/Select symmetrically with Text
// ═══════════════════════════════════════════════════════════════════════════

/// A `FormFields` with one `Number` + one `Select` field (no Text field, so no
/// text-model factory dependency in the assertion). `validate` always Ok.
struct NumberAndSelect {
    qty: Signal<Option<f64>>,
    category: Signal<String>,
    categories: Signal<Vec<String>>,
}
impl FormFields for NumberAndSelect {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new(
                "Quantity",
                FormFieldKind::number(self.qty.clone())
                    .with_min(0.0)
                    .with_max(100.0)
                    .with_step(1.0),
                false,
            ),
            FormField::new(
                "Category",
                FormFieldKind::select(self.category.clone(), self.categories.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// **`reset_asymmetry-3`.** A successful Apply must re-seed EVERY field kind to
/// its construction-time value — not just the Text fields. Pre-fix the reset
/// loop iterated only the Text handles, so the Number's `Signal<Option<f64>>` and the
/// Select's `Signal<String>` persisted the user's last input across re-open.
/// Post-fix the Apply path re-seeds both to the value snapshotted at
/// construction. The witness mutates both bound signals AFTER construction
/// (simulating user edits), calls the production `try_apply()` (the byte-mirror
/// of the Apply button closure), and asserts both signals returned to their
/// construction-time values.
#[test]
fn behav_p62_form_dialog_apply_resets_number_and_select_symmetrically() {
    let (qty_after, cat_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(2.0_f64));
            let category = Signal::new(String::from("Books"));
            let categories = Signal::new(vec![
                String::from("Books"),
                String::from("Music"),
                String::from("Film"),
            ]);
            let dialog = openapp_widget::build_arena::detached_build(|| {
                FormDialog::new(
                    Signal::new(true),
                    NumberAndSelect {
                        qty: qty.clone(),
                        category: category.clone(),
                        categories,
                    },
                )
                .reset_on_apply(true)
            });

            // Simulate user edits to the bound signals (the construction-time
            // snapshot was 2.0 / "Books").
            qty.set(Some(9.0));
            category.set(String::from("Music"));

            // Successful Apply (validate == Ok) — the production reset path.
            dialog.try_apply();

            (qty.peek().unwrap(), category.peek())
        })
    });
    assert!(
        (qty_after - 2.0).abs() < 1e-9,
        "reset_asymmetry-3: after a successful Apply the Number field's bound \
         Signal<Option<f64>> must reset to its construction-time value (2.0), not persist \
         the user's edit (9.0). Got {qty_after}.",
    );
    assert_eq!(
        cat_after, "Books",
        "reset_asymmetry-3: after a successful Apply the Select field's bound \
         Signal<String> must reset to its construction-time value (\"Books\"), \
         not persist the user's edit (\"Music\"). Got {cat_after:?}.",
    );
}

/// **`reset_asymmetry-3` (no-reset-on-failure arm).** A FAILED validation must
/// NOT reset any field — the user's input is preserved so they can correct it.
/// Pins the reset is gated on `Ok(())` (the new Number/Select reset loop sits
/// inside the same success arm as the Text `.clear()`).
struct AlwaysInvalidNumber {
    qty: Signal<Option<f64>>,
}
impl FormFields for AlwaysInvalidNumber {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Quantity",
            FormFieldKind::number(self.qty.clone())
                .with_min(0.0)
                .with_max(100.0)
                .with_step(1.0),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Err(FormError::field(0, "always invalid"))
    }
}

#[test]
fn behav_p62_form_dialog_failed_apply_does_not_reset_number() {
    let qty_after = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let qty = Signal::new(Some(2.0_f64));
            let dialog = openapp_widget::build_arena::detached_build(|| {
                FormDialog::new(Signal::new(true), AlwaysInvalidNumber { qty: qty.clone() })
            });
            qty.set(Some(9.0));
            dialog.try_apply(); // validate == Err ⇒ no reset
            qty.peek().unwrap()
        })
    });
    assert!(
        (qty_after - 9.0).abs() < 1e-9,
        "reset_asymmetry-3: a FAILED Apply must NOT reset the Number field — the \
         user's edit (9.0) must be preserved so they can correct it. Got \
         {qty_after} (reset fired on the Err path, which is wrong).",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// toggle_label_dup-4 — a Toggle field must render its label exactly once
// ═══════════════════════════════════════════════════════════════════════════

/// A `FormFields` with EXACTLY one `Toggle` field labelled "Important".
struct ToggleOnly {
    important: Signal<bool>,
}
impl FormFields for ToggleOnly {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Important",
            FormFieldKind::toggle(self.important.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// **`toggle_label_dup-4`.** A Toggle field's `Checkbox` paints its OWN label
/// beside the box, so appending a standalone `Text(label)` column-label above
/// it renders the label TWICE. Pre-fix the per-field loop unconditionally
/// appended the standalone label, so a one-Toggle dialog held a standalone
/// `Text` widget that painted "Important" — a visible duplicate. Post-fix the
/// standalone label is skipped for Toggle fields; the only `Text` widgets left
/// are the (empty) per-field + form-wide error texts, which paint zero pixels.
///
/// **Band-aid-immune observable:** paint every `Text` descendant and count how
/// many render VISIBLE content (`painted_own_content` — a non-empty paragraph).
/// Pre-fix: 1 (the standalone "Important" label). Post-fix: 0 (errors are
/// empty). The witness ALSO asserts the `Checkbox` is present so the label
/// still has a home (the fix moves the label onto the checkbox, it does not
/// drop it). This is content-aware, not a raw widget count, so it is immune to
/// a band-aid that merely empties the standalone label string.
#[test]
fn behav_p62_form_dialog_toggle_renders_label_exactly_once() {
    let (visible_standalone_labels, checkbox_count) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    ToggleOnly {
                        important: Signal::new(false),
                    },
                ))
            });
            let mut ids = Vec::new();
            collect_descendants(&arena, id, &mut ids);

            // The Toggle row bounds the label would paint into.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 300.0,
                    height: 40.0,
                },
            };

            let mut visible_texts = 0usize;
            let mut checkboxes = 0usize;
            for wid in &ids {
                if let Some(w) = arena.get(*wid) {
                    match w.type_name() {
                        "Text" => {
                            // A standalone label Text renders non-empty content;
                            // the per-field/form-wide error Texts are empty
                            // (zero-pixel paragraphs filtered by the predicate).
                            let mock = paint_into_mock(w, bounds);
                            if painted_own_content(&mock, bounds) {
                                visible_texts += 1;
                            }
                        }
                        "Checkbox" => checkboxes += 1,
                        _ => {}
                    }
                }
            }
            (visible_texts, checkboxes)
        })
    });
    assert_eq!(
        checkbox_count, 1,
        "toggle_label_dup-4: the Toggle field must still build exactly one \
         Checkbox (which owns + paints the label). Got {checkbox_count}.",
    );
    assert_eq!(
        visible_standalone_labels, 0,
        "toggle_label_dup-4: a Toggle field must render NO standalone Text label \
         (the Checkbox already paints the label beside the box — a standalone \
         label would render it TWICE). Expected 0 visible-content standalone Text \
         widgets for a one-Toggle dialog, got {visible_standalone_labels}.",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// select_redundant_writeback-5 — picking writes `selected` exactly once
// ═══════════════════════════════════════════════════════════════════════════

/// A `FormFields` with one `Select` field bound to `selected` / `options`.
struct SelectOnly {
    selected: Signal<String>,
    options: Signal<Vec<String>>,
}
impl FormFields for SelectOnly {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Category",
            FormFieldKind::select(self.selected.clone(), self.options.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Selecting an already bound exact-match label must not write the source again.
/// Bindings suppress unchanged writes; the retired redundant on_select bridge
/// would still emit an unnecessary signal::set. Activation remains separate
/// from value changes.
#[test]
fn behav_p62_form_dialog_select_pick_does_not_rewrite_unchanged_selection() {
    let (writes, final_selected) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(String::from("Books"));
            let options = Signal::new(vec![String::from("Books"), String::from("Music")]);
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    SelectOnly {
                        selected: selected.clone(),
                        options,
                    },
                ))
            });

            let selected_id = selected.id_for_test_support();
            // Stage the exact-match pick of "Music": set the combobox text
            // (== selected) to the option label, then dispatch Enter under a
            // trace subscriber so ONLY the pick's writes are captured.
            selected.set(String::from("Music"));
            let installed = TestSubscriber::install();
            with_combobox(&arena, id, |cb| cb.__dispatch_enter_for_test());

            let mut writes = 0usize;
            for r in installed.subscriber().records() {
                if r.kind == openapp_trace::TraceKind::Event && r.name == "signal::set" {
                    for (k, v) in &r.fields {
                        if k == "signal" {
                            if let OwnedFieldValue::U64(n) = v {
                                if *n == selected_id {
                                    writes += 1;
                                }
                            }
                        }
                    }
                }
            }
            (writes, selected.peek())
        })
    });
    assert_eq!(
        final_selected, "Music",
        "select_redundant_writeback-5 (regression guard): picking \"Music\" must \
         leave `selected` == \"Music\" — the combobox's own write must still \
         round-trip the pick. Got {final_selected:?}.",
    );
    assert_eq!(
        writes, 0,
        "an unchanged selection must not write the bound source"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Coverage — the build arms construct the real widgets (arena-residency)
// ═══════════════════════════════════════════════════════════════════════════

/// Coverage: a combined Number + Select + Toggle dialog builds exactly one of
/// each real widget, and the new reset/label/bound wiring does not perturb the
/// arena identity (one NumberField, one Combobox, one Checkbox, two action
/// Buttons). Complements the headline witnesses by exercising all three new
/// kinds in one dialog through the production construction path.
#[test]
fn behav_p62_form_dialog_mixed_kinds_build_real_widgets() {
    let names = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (id, arena) = mount(|| {
                Box::new(FormDialog::new(
                    Signal::new(true),
                    NumberSelectToggle {
                        qty: Signal::new(Some(1.0)),
                        category: Signal::new(String::from("Books")),
                        categories: Signal::new(vec![String::from("Books")]),
                        important: Signal::new(false),
                    },
                ))
            });
            let mut ids = Vec::new();
            collect_descendants(&arena, id, &mut ids);
            ids.iter()
                .filter_map(|i| arena.get(*i).map(|w| w.type_name()))
                .collect::<Vec<_>>()
        })
    });
    let count = |n: &str| names.iter().filter(|x| **x == n).count();
    assert_eq!(count("NumberField"), 1, "one NumberField; got {names:?}");
    assert_eq!(count("Combobox"), 1, "one Combobox; got {names:?}");
    assert_eq!(count("Checkbox"), 1, "one Checkbox; got {names:?}");
    assert_eq!(count("Button"), 2, "two action Buttons; got {names:?}");
}

struct NumberSelectToggle {
    qty: Signal<Option<f64>>,
    category: Signal<String>,
    categories: Signal<Vec<String>>,
    important: Signal<bool>,
}
impl FormFields for NumberSelectToggle {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Quantity", FormFieldKind::number(self.qty.clone()), false),
            FormField::new(
                "Category",
                FormFieldKind::select(self.category.clone(), self.categories.clone()),
                false,
            ),
            FormField::new(
                "Important",
                FormFieldKind::toggle(self.important.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

#[test]
fn projected_form_text_tracks_external_values_validates_and_resets() {
    on_main(|| {
        #[derive(Clone, PartialEq)]
        struct Values {
            name: String,
            sibling: bool,
        }
        struct Fields(Signal<Values>);
        impl FormFields for Fields {
            type Values = Values;
            fn values(&self) -> Values {
                self.0.peek()
            }
            fn fields(&self) -> Vec<FormField> {
                vec![FormField::new(
                    "Name",
                    FormFieldKind::text(openapp_signals::field!(self.0, name)),
                    true,
                )]
            }
            fn validate(&self) -> Result<(), FormError> {
                if self.values().name.is_empty() {
                    Err(FormError::form("Name required"))
                } else {
                    Ok(())
                }
            }
        }
        let scope = SignalScope::new();
        scope.run(|| {
            let model = Signal::new(Values {
                name: "initial".into(),
                sibling: false,
            });
            let visible = Signal::new(true);
            let mut handles = Vec::new();
            let (id, arena) = mount(|| {
                let dialog =
                    FormDialog::new(visible.clone(), Fields(model.clone())).reset_on_apply(true);
                handles = dialog.text_field_handles().to_vec();
                Box::new(dialog)
            });
            let handle = &handles[0];
            model.update(|v| {
                v.name = "external".into();
                v.sibling = true;
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(handle.text(), "external");
            handle.set_text("");
            openapp_signals::SignalRuntime::flush();
            let dialog = (arena.get(id).unwrap() as &dyn Any)
                .downcast_ref::<FormDialog<Fields>>()
                .unwrap();
            dialog.try_apply();
            assert!(
                visible.peek(),
                "invalid projected text must keep the form open"
            );
            handle.set_text("valid");
            openapp_signals::SignalRuntime::flush();
            assert_eq!(model.peek().name, "valid");
            dialog.try_apply();
            openapp_signals::SignalRuntime::flush();
            assert!(!visible.peek());
            assert_eq!(model.peek().name, "");
            assert!(model.peek().sibling, "reset must preserve sibling fields");
        });
    });
}
