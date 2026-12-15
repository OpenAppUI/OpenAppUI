//! Behavioral witness — a CLOSED `FormDialog` / `ModalDialog` (visible=false)
//! must be POINTER-TRANSPARENT via the runtime's `hit_test_skip` hook, so it
//! does not swallow clicks meant for the content beneath it.
//!
//! # The bug
//!
//! `FormDialog::layout` / `ModalDialog::layout` return `c.constrain(c.max)`
//! UNCONDITIONALLY — a closed dialog left mounted in the tree still occupies
//! full-window committed bounds. Hit-testing (`hit_test::visit`) resolves a
//! click to the first widget whose bounds contain the point, so the closed
//! dialog (declared topmost) claims every click and the content underneath
//! (the editor) is never reached — click-to-focus even auto-focuses a hidden
//! dialog field. The dialog paints nothing (its `clip_children` empties the
//! child band + `paint` early-returns on `!visible`), so to the user the
//! editor silently goes dead.
//!
//! # The fix this pins
//!
//! `FormDialog` / `ModalDialog` override `Widget::hit_test_skip` to return
//! `!visible.peek()`. `hit_test::visit` consults it and, when `true`, skips
//! the widget AND its subtree — so the sibling loop falls through to the
//! content underneath. `clip_children` suppresses PAINT; `hit_test_skip`
//! suppresses HIT-TESTING; together a closed dialog is fully transparent and
//! an app can leave it mounted and just toggle `visible`.
//!
//! This reads the live `hit_test_skip` hook — the exact surface `hit_test`
//! consumes off the arena-stored `&dyn Widget` — so it is band-aid-immune. The
//! `visit`-integration half (a skipped widget falls through to its sibling) is
//! pinned by the `openapp-widget` `hit_test.rs` unit tests
//! (`hit_test_skip_widget_falls_through_to_sibling_underneath` +
//! `hit_test_skip_container_hides_its_subtree`).
//!
//! # Why RED at HEAD
//!
//! At HEAD neither dialog overrides `hit_test_skip`, so the trait default
//! returns `false` even when closed → assertion (A) fails RED. The fix adds
//! the override.
//!
//! # AP#18 revert-replay
//!
//! Reverting either `hit_test_skip` override re-REDs (A): a closed dialog
//! returns the `false` trait default, so it stays an opaque hit target.

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields, ModalDialog};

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

/// **A closed FormDialog is pointer-transparent; an open one is not.**
#[test]
fn closed_form_dialog_is_hit_test_transparent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(false);
            let dialog = openapp_widget::build_arena::detached_build(|| {
                FormDialog::new(
                    visible.clone(),
                    TestFields {
                        important: Signal::new(false),
                    },
                )
                .title("Link")
            });

            // (A) CLOSED: skip hit-testing (pointer-transparent) so clicks
            // fall through to the content beneath.
            assert!(
                dialog
                    .mapping()
                    .resolve(
                        openapp_geo::LayoutDirection::Ltr,
                        openapp_geo::space::Rect::default()
                    )
                    .skip,
                "[A] a CLOSED FormDialog (visible=false) must be pointer-\
                 transparent (hit_test_skip() == true) so a closed dialog left \
                 mounted does not swallow clicks meant for the content beneath. \
                 At HEAD the trait default returns false → the closed dialog \
                 eats every click."
            );

            // (B) OPEN: NOT skipped — the scrim captures clicks modally.
            visible.set(true);
            assert!(
                !dialog
                    .mapping()
                    .resolve(
                        openapp_geo::LayoutDirection::Ltr,
                        openapp_geo::space::Rect::default()
                    )
                    .skip,
                "[B] an OPEN FormDialog (visible=true) must NOT be skipped \
                 (hit_test_skip() == false) so its full-window scrim captures \
                 clicks modally; hit_test_skip returned true."
            );
        });
    });
}

/// **A closed ModalDialog is pointer-transparent; an open one is not.**
#[test]
fn closed_modal_dialog_is_hit_test_transparent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(false);
            let dialog = openapp_widget::build_arena::detached_build(|| {
                ModalDialog::new(visible.clone(), openapp_widgets::text("Body")).title("Confirm")
            });

            // (A) CLOSED: pointer-transparent.
            assert!(
                dialog
                    .mapping()
                    .resolve(
                        openapp_geo::LayoutDirection::Ltr,
                        openapp_geo::space::Rect::default()
                    )
                    .skip,
                "[A] a CLOSED ModalDialog (visible=false) must be pointer-\
                 transparent (hit_test_skip() == true); at HEAD the trait \
                 default returns false → it swallows clicks."
            );

            // (B) OPEN: NOT skipped.
            visible.set(true);
            assert!(
                !dialog
                    .mapping()
                    .resolve(
                        openapp_geo::LayoutDirection::Ltr,
                        openapp_geo::space::Rect::default()
                    )
                    .skip,
                "[B] an OPEN ModalDialog (visible=true) must NOT be skipped so \
                 its scrim captures clicks modally; hit_test_skip returned true."
            );
        });
    });
}
