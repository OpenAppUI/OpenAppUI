//! Built-in widget strings must not depend on WHEN the app builds its body.
//!
//! # The defect this pins
//!
//! The compiled-in widget catalog (`bundled_i18n.rs`) used to be installed
//! ONLY by the umbrella bootstrap (`openapp::install_default_factories`, called
//! from `WidgetApp::new`). But the canonical umbrella app shape builds the
//! widget body FIRST and constructs the `WidgetApp` around it afterwards:
//!
//! ```ignore
//! let (body, state) = build_body();                        // widgets built HERE
//! let app = WidgetApp::new(move || WidgetApp::root(body));  // catalog installed HERE
//! ```
//!
//! So every built-in string a widget resolved during construction saw an EMPTY
//! translator slot and latched the drift-G terminal fallback — the RAW KEY
//! LITERAL. `FormDialog`'s Apply/Cancel labels are `derived` memos whose only
//! subscribed dependency is the optional active-locale signal; the translator
//! slot is not a `Signal`, so the install that happened microseconds later
//! could never invalidate them. The button read `"form-dialog-apply"` instead
//! of `"Apply"` — for the FIRST `WidgetApp` in the process only. Every
//! subsequent app inherited the first app's install and resolved the SAME
//! strings differently, which is how a two-apps-in-one-process comparison (the
//! `examples/todo` determinism ship-gate) saw divergent layout: the wider
//! key-literal button widened the dialog and flipped the title's wrap decision.
//!
//! # The fix these legs pin
//!
//! Every `tr!` site in `openapp-widgets` routes through the crate-local
//! `bundled_i18n::tr!`, which ensures the guarded default install BEFORE
//! delegating. Resolution is therefore independent of construction order, and
//! the guard still never clobbers an app-supplied translator.
//!
//! # AP#18 revert-replay
//!
//! Point the crate's `tr!` back at `openapp_i18n::tr` and leg A goes RED
//! (`"form-dialog-apply"`), leg B goes RED (the two bodies disagree), leg C
//! stays GREEN (it never depended on the ensure). Verified RED-before /
//! GREEN-after against the production source during authoring.
//!
//! The RED evidence needs a COLD translator slot, which `cargo nextest`'s
//! process-per-test gives every leg here. The ASSERTIONS themselves are
//! order-independent — they pin "never a raw key literal" and "both bodies
//! agree", both of which hold whether or not a sibling warmed the slot.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_i18n::{
    install_translator, is_translator_installed, translate, FluentTranslator, TranslationArgs,
};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::build_arena::detached_build;
use openapp_widgets::{
    install_bundled_widget_catalog_if_absent, FormDialog, FormError, FormField, FormFields,
};

/// The minimal production `FormFields` — no fields, so no `TextField` child and
/// no text-model-registry dependency. The Apply/Cancel label channel under test
/// is built by `FormDialog::new` regardless of the field list.
struct NoFields;

impl FormFields for NoFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        Vec::new()
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Resolve the built-in Apply key through the SAME public entry point the
/// widget crate's `tr!` targets.
fn apply_key() -> String {
    translate("form-dialog-apply", &TranslationArgs::default()).into_owned()
}

// ── Leg A — constructing a built-in widget resolves built-in strings. ────────

// SEAM-TEST-TAXONOMY: cell=D3 x L4; kind=regression; mechanism=constructing a production FormDialog with a cold translator slot must resolve built-in widget strings, never the raw fluent key literal
#[test]
fn spec_form_dialog_construction_resolves_built_in_strings_without_the_bootstrap() {
    let (installed_after, apply) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The production construction path — NO explicit catalog install,
            // NO `WidgetApp::new`. This is exactly the state an app's
            // `build_body()` runs in.
            detached_build(|| {
                let _dialog = FormDialog::new(Signal::new(false), NoFields);
            });
            (is_translator_installed(), apply_key())
        })
    });

    assert!(
        installed_after,
        "constructing a built-in widget must leave the process able to resolve \
         built-in widget strings — the compiled-in catalog default was never \
         ensured, so every `tr!` during body construction degrades to its raw \
         key literal"
    );
    assert_eq!(
        apply, "Apply",
        "the built-in `form-dialog-apply` key must resolve to its catalog \
         string at widget-construction time; {apply:?} is the drift-G terminal \
         fallback (the raw key literal), which is what the FormDialog's \
         `derived` Apply label latches — permanently, since the translator slot \
         is not a Signal and cannot invalidate the memo"
    );
}

// ── Leg B — two app bodies in one process resolve identically. ───────────────

// SEAM-TEST-TAXONOMY: cell=D3 x L4; kind=regression; mechanism=two app bodies built in one process with the WidgetApp bootstrap between them must resolve the same built-in widget strings
#[test]
fn spec_two_app_bodies_in_one_process_resolve_identical_built_in_strings() {
    let (first, second) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // App 1: body first …
            detached_build(|| {
                let _dialog_a = FormDialog::new(Signal::new(false), NoFields);
            });
            let first = apply_key();
            // … then `WidgetApp::new`, which runs the guarded bootstrap.
            install_bundled_widget_catalog_if_absent();

            // App 2 in the SAME process: body first, again.
            detached_build(|| {
                let _dialog_b = FormDialog::new(Signal::new(false), NoFields);
            });
            let second = apply_key();
            (first, second)
        })
    });

    assert_eq!(
        first, second,
        "two app bodies built in one process must resolve the SAME built-in \
         widget strings — the first body saw an empty translator slot and got \
         {first:?} while the second inherited the first app's bootstrap install \
         and got {second:?}. That divergence is what makes a second `build_app()` \
         lay out differently from the first"
    );
    assert_ne!(
        first, "form-dialog-apply",
        "neither body may resolve the raw key literal"
    );
}

// ── Leg C — the REPLACEABLE explicit-install contract is untouched. ──────────

// SEAM-TEST-TAXONOMY: cell=D3 x L4; kind=contract; mechanism=an app-supplied translator installed before widget construction is never clobbered by the ensure-default the widget tr! performs
#[test]
fn spec_ensure_default_never_clobbers_an_app_supplied_translator() {
    let apply = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The app installs its own catalog BEFORE building any widget.
            install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[&[
                ("en-US", "form-dialog-apply = Save\n"),
            ]])));

            // Constructing a built-in widget must NOT install the bundled
            // default over it — the ensure is guarded by `is_translator_installed`.
            detached_build(|| {
                let _dialog = FormDialog::new(Signal::new(false), NoFields);
            });
            apply_key()
        })
    });

    assert_eq!(
        apply, "Save",
        "an app-supplied translator installed before widget construction must \
         still win — the widget-side ensure is the guarded \
         `install_bundled_widget_catalog_if_absent`, never an unconditional \
         install"
    );
}
