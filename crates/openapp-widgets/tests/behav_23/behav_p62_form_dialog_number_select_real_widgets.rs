//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations
//! card `formdialog-fields` (the `FormFieldKind::Number` + `FormFieldKind::Select`
//! variants + the FormDialog match arms that build real `NumberField` /
//! `Combobox` children) lands.
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the AP#15 acceptance gate for the Phase 6.2 **formdialog-fields**
//! entry. The band-aid-immune observable it pins:
//!
//!   Build a `FormDialog<TestFields>` whose `FormFields::fields()` returns one
//!   `FormFieldKind::Number { value: Signal<Option<f64>>, .. }` and one
//!   `FormFieldKind::Select { selected: Signal<String>, options:
//!   Signal<Vec<String>> }`; `insert_dyn` the dialog into a `WidgetArena`;
//!   collect every descendant reachable via the canonical `Widget::children`
//!   traversal (mirroring `tests/seam_p3_2_form_dialog_renders_child_widgets.rs:136`,
//!   which itself mirrors the runtime's `paint_subtree` walk); then assert at
//!   least ONE descendant has `arena.get(id).type_name() == "NumberField"`
//!   AND at least ONE has `type_name() == "Combobox"`.
//!
//! **Arena residency by `type_name` is the band-aid-immune observable.** It is
//! NOT a return value, NOT a trace, NOT a `NextWake` proxy: the dialog must
//! actually CONSTRUCT a real `NumberField` and a real `Combobox` widget and
//! migrate them into the arena through `register_children`, exactly as the
//! Text→`TextField` / Toggle→`Button` arms do today. A stub that paints a grey
//! rectangle, or a match arm that builds a placeholder `Text` widget instead of
//! the real `NumberField` / `Combobox`, does NOT satisfy these assertions —
//! the `type_name` strings are emitted by the SHIPPING widgets
//! (`number/mod.rs:638` returns `"NumberField"`; `combobox.rs:1139` returns
//! `"Combobox"`), so only the genuine widgets green the test.
//!
//! # Why this is a SOURCE-PRESENCE RED (compile-gated, not a runtime assertion yet)
//!
//! The `FormFieldKind` enum at `crates/openapp-widgets/src/form_dialog.rs:272-299`
//! has ONLY two variants today — `Text { value: Signal<String>, placeholder:
//! Option<String> }` and `Toggle { value: Signal<bool> }`. The
//! `FormFieldKind::Number { .. }` and `FormFieldKind::Select { .. }` variants
//! this test names **do not exist** (confirmed by grep: zero
//! `FormFieldKind::Number` / `FormFieldKind::Select` occurrences anywhere under
//! `crates/` or `examples/`).
//!
//! Because the variants cannot be NAMED in compiling code today, this file
//! **fails to COMPILE** at HEAD (`error[E0599]: no variant named `Number` /
//! `Select` for enum `FormFieldKind``). Per the Phase-Planning doctrine ("where
//! the type genuinely cannot be named yet, a source-presence guard is the honest
//! RED — `is_red` can still be true; classify it as source-presence"), this is
//! classified as a SOURCE-PRESENCE RED: the witness is authored against the
//! POST-card enum shape and is RED-by-compile-failure until the variants land.
//! The very same source text then becomes a BEHAVIORAL test — once it compiles,
//! the arena-residency `type_name` assertions run and are the band-aid-immune
//! downstream observable. (We deliberately author the post-card behavioral
//! shape rather than a `std::fs` text-grep so the GREEN state exercises the
//! REAL production construct→insert_dyn→children path, not a string match.)
//!
//! # Greens on
//!
//! The phase6.2 `formdialog-fields` card (p62-06):
//!   - adds `FormFieldKind::Number { value: Signal<Option<f64>>, .. }` and
//!     `FormFieldKind::Select { selected: Signal<String>, options:
//!     Signal<Vec<String>> }` to the `#[non_exhaustive]` enum at
//!     `form_dialog.rs:272`; and
//!   - extends the per-field build loop in `FormDialog::new` with match arms
//!     that construct a REAL `NumberField` (`number_field(value)` /
//!     `NumberField::new(value)`) for `Number` and a REAL `Combobox`
//!     (`Combobox::new(selected).options(options)`) for `Select`, appended to the same
//!     `Column` wrapper the Text/Toggle arms feed, so `register_children`
//!     migrates them into the arena and `Widget::children` exposes them.
//!
//! These are SELF-MANAGING widgets (NumberField/Combobox read their own bound
//! signals in their own layout/paint — the RadioGroup/SegmentedControl/Combobox
//! idiom that ships working). NO `dynamic()` / `show` / `for_each` /
//! reactive-swap node is involved (per the Phase 6.2 REACTIVE-SWAP-P0
//! constraint: the swap enqueuer is DEAD on the real prod mount path, so a
//! witness must NOT — and this one does not — depend on it; the fields are
//! snapshotted ONCE at construction and built eagerly, exactly as the existing
//! Text/Toggle arms do).
//!
//! # AP#18 revert-replay
//!
//! Reverting the `formdialog-fields` wiring re-REDs this witness:
//!   - delete the `FormFieldKind::Number` / `::Select` variants → this file no
//!     longer COMPILES (the variants cannot be named) → RED.
//!   - keep the variants but stub the build arms to emit a placeholder `Text`
//!     widget instead of `NumberField` / `Combobox` → the descendants contain
//!     NO `"NumberField"` / `"Combobox"` `type_name` → the `assert!`s fire → RED.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED on the phase6.2 branch.
//! Registry:
//! `$WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_signals::{Signal, SignalScope};

// `WidgetArena::get` returns `Option<&dyn Widget>`; `.type_name()` and
// `.children(..)` dispatch through the trait object's vtable, so no explicit
// `use openapp_widget::Widget` is needed.
use openapp_widget::WidgetArena;

use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Verbatim mirror of the worker in
// `tests/seam_p3_2_form_dialog_renders_child_widgets.rs:76-130`. FormDialog's
// `FormFieldKind::Text` arm builds a real `TextField` child whose
// `__register_text_model` would panic in `Caret::new` against the no-op
// fallback registry; the worker installs the real text-model factory once at
// thread start so any TextField child registers cleanly. This witness's
// `TestFields` declares only Number + Select fields (no Text field), but the
// install is process-wide + idempotent and harmless, and keeping the worker
// shape identical to the sibling test means a future Text field added to the
// fixture would not silently break.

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
/// `Widget::children` traversal — mirrors the runtime's `paint_subtree` walk so
/// the test exercises the production-reachable surface, not a test-only
/// shortcut. Verbatim mirror of
/// `tests/seam_p3_2_form_dialog_renders_child_widgets.rs:136`.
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

/// Minimal `FormFields` impl for the diagnostic — one `FormFieldKind::Number`
/// (`Signal<Option<f64>>`) field + one `FormFieldKind::Select`
/// (`selected: Signal<String>`, `options: Signal<Vec<String>>`) field. The
/// shape mirrors `seam_p3_2`'s `TestFields`, swapping the Text/Toggle pair for
/// the new Number/Select pair this entry adds.
struct TestFields {
    /// Bound to the `FormFieldKind::Number` field. `f64` implements the
    /// `openapp_widgets::Number` trait (`number/number_trait.rs:156`), so the
    /// build arm constructs a `NumberField<f64>`.
    quantity: Signal<Option<f64>>,
    /// Bound to the `FormFieldKind::Select` field's current selection.
    category: Signal<String>,
    /// The selectable options for the `Select` field. `Combobox<String>` is
    /// built from `(selected, options)` (`combobox.rs:541`).
    categories: Signal<Vec<String>>,
}

impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        // `Signal<Option<f64>>` is `Copy`; `Signal<String>` / `Signal<Vec<String>>`
        // handles are constant-time-clonable slotmap-key + scope pairs. The
        // `FormFieldKind` variants take ownership; cloning fans a single handle
        // into a `FormField` without surrendering the outer struct's handle
        // (mirrors `examples/todo`'s pattern + `seam_p3_2`'s `TestFields`).
        vec![
            FormField::new(
                "Quantity",
                // A bare Number uses the field's own defaults: the build arm
                // forwards `.min`/`.max`/`.step` only when `Some`, so a
                // `FormFieldKind::number(value)` with no bound or step leaves
                // the NumberField at its own defaults — the documented
                // bare-Number shape.
                FormFieldKind::number(self.quantity.clone()),
                true,
            ),
            FormField::new(
                "Category",
                FormFieldKind::select(self.category.clone(), self.categories.clone()),
                false,
            ),
        ]
    }

    fn validate(&self) -> Result<(), FormError> {
        if self.category.peek().is_empty() {
            return Err(FormError::field(1, "category required"));
        }
        Ok(())
    }
}

/// **phase6.2 `formdialog-fields` — FormDialog Number/Select → real
/// NumberField/Combobox arena-residency contract pin.**
///
/// **Pre-card state (today):** `FormFieldKind` has only `Text` + `Toggle`
/// (`form_dialog.rs:272-299`). The `FormFieldKind::Number` / `::Select`
/// variants this fixture constructs do not exist → THIS FILE FAILS TO COMPILE
/// (`error[E0599]: no variant named `Number`/`Select``). That compile failure
/// IS the source-presence RED.
///
/// **Post-card state:** `FormFieldKind::Number { value: Signal<Option<f64>>, .. }` +
/// `FormFieldKind::Select { selected: Signal<String>, options:
/// Signal<Vec<String>> }` exist, and `FormDialog::new`'s per-field build loop
/// has match arms constructing a real `NumberField` for `Number` and a real
/// `Combobox` for `Select`. The file compiles and the assertions below run:
/// the descendants reachable from the dialog contain at least one widget whose
/// `type_name()` is `"NumberField"` AND at least one whose `type_name()` is
/// `"Combobox"`.
///
/// **AP#15 mechanism witness.** The arena-residency `type_name` assertion is
/// band-aid-immune: the strings are emitted by the SHIPPING `NumberField`
/// (`number/mod.rs:638`) and `Combobox` (`combobox.rs:1139`) widgets — a
/// placeholder `Text`-widget stub would not produce them, so only the genuine
/// real-widget construction greens the test. AP#18: revert the variants (or
/// the build arms) and the witness re-REDs (compile failure, or absent
/// `type_name`).
#[test]
fn behav_p62_form_dialog_builds_number_field_and_combobox_children() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let fields = TestFields {
                quantity: Signal::new(Some(1.0_f64)),
                category: Signal::new(String::from("Books")),
                categories: Signal::new(vec![
                    String::from("Books"),
                    String::from("Music"),
                    String::from("Film"),
                ]),
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields).title("Add Item")
            });

            // Register the FormDialog through the canonical insertion path. A
            // correct FormDialog calls `arena.insert_dyn(...)` on each
            // constructed child inside `register_children`, before the
            // parent's slot is minted.
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            // Walk the arena from the FormDialog's id via the canonical
            // `Widget::children` traversal (the runtime's `paint_subtree`
            // surface).
            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, dialog_id, &mut descendants);

            // Gather the `type_name` of every reachable descendant.
            let type_names: Vec<&'static str> = descendants
                .iter()
                .filter_map(|id| arena.get(*id).map(|w| w.type_name()))
                .collect();

            let has_number_field = type_names.contains(&"NumberField");
            let has_combobox = type_names.contains(&"Combobox");

            // Contract pin (a): the Number field built a real NumberField.
            assert!(
                has_number_field,
                "phase6.2 `formdialog-fields`: FormDialog<F> with a \
                 FormFieldKind::Number field must build a real `NumberField` \
                 child reachable in the arena via Widget::children. Expected a \
                 descendant with type_name() == \"NumberField\" \
                 (number/mod.rs:638), but the reachable type_names were {:?}. \
                 The build arm in FormDialog::new must construct \
                 `number_field(value)` / `NumberField::new(value)` for the \
                 Number variant (not a placeholder Text-widget stub).",
                type_names
            );

            // Contract pin (b): the Select field built a real Combobox.
            assert!(
                has_combobox,
                "phase6.2 `formdialog-fields`: FormDialog<F> with a \
                 FormFieldKind::Select field must build a real `Combobox` child \
                 reachable in the arena via Widget::children. Expected a \
                 descendant with type_name() == \"Combobox\" \
                 (combobox.rs:1139), but the reachable type_names were {:?}. \
                 The build arm in FormDialog::new must construct \
                 `Combobox::new(selected).options(options)` for the Select variant \
                 (not a placeholder Text-widget stub).",
                type_names
            );
        });
    });
}
