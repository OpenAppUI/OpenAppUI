//! INTENTIONAL RED — Phase 6.2 AppShellFoundations, entry `formdialog-fields`.
//!
//! EXPECTED TO FAIL until phase6.2-AppShellFoundations card p62-07
//! (Toggle-arm → real `Checkbox` rewire). This test is committed to the
//! branch UN-`#[ignore]`'d and STAYS RED until the production wiring lands.
//! See `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point — do NOT 'fix' them".
//!
//! # The gap (band-aid-immune observable)
//!
//! `FormDialog<F>` renders a `FormFieldKind::Toggle` field by calling
//! `toggle_button_for_signal` (`crates/openapp-widgets/src/form_dialog.rs:623`),
//! which builds a `Button` via `button(label_signal)`
//! (`form_dialog.rs:1294-1312`). That `Button`'s `Widget::type_name()`
//! returns `"Button"` (`crates/openapp-widgets/src/button.rs:1771`) — NOT
//! `"Checkbox"`. The real [`openapp_widgets::Checkbox`] widget already
//! ships (Phase 4.6 §5) and its `type_name()` returns `"Checkbox"`
//! (`crates/openapp-widgets/src/checkbox.rs:598`), but the Toggle arm was
//! never rewired to it (the `FormFieldKind::Toggle` rustdoc at
//! `form_dialog.rs:283-298` calls the rewire an "optional follow-on
//! (P4.6.2 Out-of-scope)").
//!
//! # Why this is RED today, and why it is band-aid-immune
//!
//! The test builds a `FormDialog<TestFields>` whose form has EXACTLY ONE
//! field — a `FormFieldKind::Toggle` — then mounts the dialog into a live
//! `WidgetArena` via `WidgetArena::insert_dyn` (the canonical production
//! insertion path; `arena.rs:1068`) and walks every reachable descendant
//! through the runtime-reachable `Widget::children` traversal. It then
//! inspects the REAL backing-widget identity of each mounted descendant
//! via `arena.get(id).type_name()` — not a return value, not a trace, not
//! a `NextWake` proxy, not a reactive-node swap. Two assertions:
//!
//!   (A) EXACTLY ONE mounted descendant reports `type_name() == "Checkbox"`.
//!       Today: ZERO — the Toggle arm mounts a `Button`. RED.
//!   (B) The mounted `Button` count is EXACTLY 2 (the fixed Apply + Cancel
//!       action-row pair). Today: 3 — the toggle adds a third `Button`. RED.
//!
//! Because the assertions read the live arena's backing-widget identity,
//! they cannot be band-aided: nothing short of mounting a genuine
//! `Checkbox` (and dropping the toggle `Button`) for the Toggle field can
//! turn BOTH assertions GREEN. A cosmetic relabel of the `Button`, a
//! return-value tweak, or a reactive-swap that never fires on the prod
//! mount path (see the REACTIVE-SWAP P0 note below) all leave it RED.
//!
//! # The production mechanism that greens it
//!
//! Card **p62-07**: rewire the `FormFieldKind::Toggle { value }` match
//! arm in `FormDialog::new` (`form_dialog.rs:622-625`) to build
//! `Checkbox::new(field.label.clone()).value(value)`
//! (`crates/openapp-widgets/src/checkbox.rs:216` + `:236`) instead of the
//! `Button` bridge, and retire the `toggle_button_for_signal` helper
//! (`form_dialog.rs:1294`). The `Checkbox` is a self-managing,
//! signal-backed leaf — it reads its own `checked` `Signal<bool>` in its
//! own paint path, so the rewire does NOT depend on the dead reactive
//! subtree-swap mechanism. Post-rewire the single mounted Toggle field is
//! a `Checkbox` (assertion A → 1) and only Apply + Cancel remain `Button`s
//! (assertion B → 2).
//!
//! # AP#18 revert-replay
//!
//! After p62-07 lands GREEN, reverting the Toggle-arm rewire (restoring
//! the `toggle_button_for_signal` call) MUST re-RED this test: the
//! Checkbox count drops back to 0 (assertion A fails) and the Button count
//! climbs back to 3 (assertion B fails). That round-trip proves the test
//! is pinned to the genuine wiring, not to incidental structure.
//!
//! # DO NOT
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or
//! invert the assertions. The only legitimate way to make it GREEN is to
//! land the p62-07 production wiring described above.
//!
//! # Registry
//!
//! Tracked in the Phase 6.2 RED-test registry:
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md` (entry
//! `formdialog-fields`).

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_signals::{Signal, SignalScope};

// `WidgetArena::get` returns `Option<&dyn Widget>`; the `children` and
// `type_name` calls dispatch via the trait object's vtable — no explicit
// `use openapp_widget::Widget` needed.
use openapp_widget::WidgetArena;

use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors `crates/openapp-widgets/tests/seam_9/seam_p3_2_form_dialog_renders_child_widgets.rs`.
// FormDialog's `TextField` children (none in this single-Toggle form, but
// the worker-init is kept identical to the sibling so the harness is a
// faithful mirror) register their text models during `insert_dyn`; the
// worker installs the openapp-text registry factory so that path is sound
// regardless of the field mix.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Install the openapp-text TextModelRegistryImpl factory so
            // any text-bearing child widget can register its text model
            // during `arena.insert_dyn`. Process-wide + idempotent
            // (the underlying `OnceLock` accepts only the first
            // install). Every TextField-using test in the workspace
            // performs this same one-line setup.
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal — mirrors the runtime's
/// `paint_subtree` walk so the test exercises the production-reachable
/// surface, not a test-only shortcut. Identical in shape to the sibling
/// `seam_p3_2_form_dialog_renders_child_widgets.rs::collect_descendants`.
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

/// Minimal `FormFields` impl with EXACTLY ONE field — a
/// `FormFieldKind::Toggle`. A single Toggle (no Text field) makes the
/// post-rewire counts crisp: exactly 1 Checkbox + exactly 2 Buttons
/// (Apply + Cancel). Any extra structural containers the maker adds
/// (Column / Row / spacer / Text label) are neither `"Checkbox"` nor
/// `"Button"`, so they do not perturb either count.
struct TestFields {
    important: Signal<bool>,
}

impl FormFields for TestFields {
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

/// **Phase 6.2 `formdialog-fields` — Toggle field mounts a real `Checkbox`,
/// not a `Button`.**
///
/// Pre-p62-07 (today): the single Toggle field mounts a `Button` via
/// `toggle_button_for_signal` (`form_dialog.rs:623`). Live-arena identity:
/// 0 `Checkbox` descendants, 3 `Button` descendants (toggle + Apply +
/// Cancel). BOTH assertions fail RED.
///
/// Post-p62-07: the Toggle arm builds `Checkbox::new(label).value(value)`.
/// Live-arena identity: exactly 1 `Checkbox`, exactly 2 `Button`s
/// (Apply + Cancel). BOTH assertions pass GREEN.
#[test]
fn behav_p62_form_dialog_toggle_renders_checkbox() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let fields = TestFields {
                important: Signal::new(false),
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields).title("Toggle Only")
            });

            // Mount the FormDialog through the canonical production
            // insertion path. `insert_dyn` drives `register_children`,
            // which migrates every constructed child widget (the per-field
            // input + the fixed Apply/Cancel pair) into the live arena.
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            // Walk every descendant reachable via the runtime-reachable
            // `Widget::children` traversal.
            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, dialog_id, &mut descendants);

            // Inspect the REAL backing-widget identity of each mounted
            // descendant. This is the band-aid-immune observable: it reads
            // the live arena's vtable-dispatched `type_name()`, not a
            // return value / trace / reactive-node swap.
            let checkbox_count = descendants
                .iter()
                .filter(|id| {
                    arena
                        .get(**id)
                        .map(|w| w.type_name() == "Checkbox")
                        .unwrap_or(false)
                })
                .count();
            let button_count = descendants
                .iter()
                .filter(|id| {
                    arena
                        .get(**id)
                        .map(|w| w.type_name() == "Button")
                        .unwrap_or(false)
                })
                .count();

            // Assertion (A): the single Toggle field mounts EXACTLY ONE
            // real `Checkbox`. RED today (0 — Toggle mounts a `Button`).
            assert_eq!(
                checkbox_count,
                1,
                "formdialog-fields: a FormDialog with one FormFieldKind::Toggle must mount \
                 EXACTLY ONE real Checkbox widget (type_name == \"Checkbox\", \
                 checkbox.rs:598), but found {checkbox_count}. The Toggle arm at \
                 form_dialog.rs:623 calls toggle_button_for_signal (form_dialog.rs:1294) \
                 which builds a Button via button(...) (Button::type_name == \"Button\", \
                 button.rs:1771) — NOT a Checkbox. Card p62-07 rewires the arm to \
                 Checkbox::new(label, value) (checkbox.rs:216 + :236) and retires \
                 toggle_button_for_signal. Descendant type_names: {names:?}",
                names = descendants
                    .iter()
                    .filter_map(|id| arena.get(*id).map(|w| w.type_name()))
                    .collect::<Vec<_>>()
            );

            // Assertion (B): only the fixed Apply + Cancel pair are
            // `Button`s. RED today (3 — toggle Button + Apply + Cancel).
            assert_eq!(
                button_count,
                2,
                "formdialog-fields: the only Buttons in a FormDialog with one \
                 FormFieldKind::Toggle must be the fixed Apply + Cancel action-row pair \
                 (count == 2), but found {button_count}. The extra Button is the toggle \
                 bridge built by toggle_button_for_signal (form_dialog.rs:623/:1294); \
                 card p62-07 mounts a real Checkbox for the Toggle field instead, \
                 dropping the Button count back to 2. Descendant type_names: {names:?}",
                names = descendants
                    .iter()
                    .filter_map(|id| arena.get(*id).map(|w| w.type_name()))
                    .collect::<Vec<_>>()
            );
        });
    });
}
