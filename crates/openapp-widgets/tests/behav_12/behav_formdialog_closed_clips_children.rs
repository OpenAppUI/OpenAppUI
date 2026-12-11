//! Behavioral witness — a CLOSED `FormDialog` (visible=false) must suppress
//! its per-field child PAINT via the runtime's `clip_children` hook.
//!
//! # The bug (frame-dump-proven)
//!
//! `FormDialog::paint` early-returns on `!visible` (form_dialog.rs:1176), so
//! a closed dialog draws no scrim/card chrome. But the per-field child
//! widgets (Title `TextField` / Important `Checkbox` / Apply+Cancel
//! `Button`s) paint THEMSELVES down the runtime's `paint_subtree` walk —
//! which enumerates children via `Widget::children` and recurses regardless
//! of the parent's own paint result. Frame-dump proof: the todo example's
//! dialog fields render on-screen while `dialog_visible=false`.
//!
//! # Why gating `children()` is WRONG (and what this pins instead)
//!
//! Gating `children()` on visibility would drop the wrapper from the shadow
//! tree. But the dialog starts closed, and the reconcile does NOT add a
//! subtree that appears on a later `children()` growth — so the fields would
//! never render on open (the leak was load-bearing for opening). The fields
//! must STAY in the layout tree; the leak is fixed PAINT-side via the
//! runtime's `clip_children(bounds)` hook (read at runtime.rs:12699 in the
//! `paint_subtree` recursion): a closed dialog clips its child subtree to an
//! EMPTY band so the walk draws nothing for the fields; an open dialog
//! returns `None` and they paint normally.
//!
//! # Why this is RED at HEAD
//!
//! At HEAD `FormDialog` does not override `clip_children`, so the trait
//! default returns `None` even when closed → the fields paint → assertion
//! (A) fails RED. The fix adds the override.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `clip_children` override re-REDs (A): a closed dialog
//! returns `None`, so the child subtree is not clipped and the fields paint.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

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

/// **A closed FormDialog clips its child subtree to nothing; an open one
/// clips to the resolved card (G23).**
///
/// The runtime reads `Widget::clip_children` at the `paint_subtree`
/// recursion site (runtime.rs:12699) and wraps the child recursion in
/// `clip_rect(band)`. A closed dialog must return an EMPTY band so its
/// per-field widgets draw nothing; an open dialog must return `None` so
/// they paint. Reads the live `clip_children` hook — the exact surface the
/// runtime consumes — so it is band-aid-immune.
#[test]
fn closed_form_dialog_clips_children_to_empty_band() {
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
                .title("Hidden")
            });

            // Any non-empty probe bounds; the hook keys on `visible`, not
            // on the bounds' extent.
            let probe = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(100.0, 100.0),
                size: Size {
                    width: 200.0,
                    height: 150.0,
                },
            };

            // (A) CLOSED: clip the child subtree to an EMPTY band.
            let closed = dialog
                .mapping()
                .resolve(openapp_geo::LayoutDirection::Ltr, probe)
                .clip;
            assert!(
                matches!(closed, Some(c) if c.band.size.width == 0.0 && c.band.size.height == 0.0),
                "[A] a CLOSED FormDialog (visible=false) must clip its child \
                 subtree to an EMPTY band so the per-field widgets do not paint \
                 down the paint_subtree walk (the field-leak fix). \
                 clip_children returned {closed:?} — expected Some(0x0). At HEAD \
                 the trait default returns None (no clip) → the fields leak."
            );

            // (B) OPENED: clip to the resolved CARD (G23) — a NON-degenerate
            // band the size of the dialog card, so the fields (placed inside
            // the card) paint normally while anything that would overflow the
            // card (content taller than the window — the fit clamp's ceiling)
            // cannot render onto the scrim as unreachable UI. With a cold fit
            // cache the resolved card is the declared/60% `dialog_panel_rect`
            // over the probe bounds.
            visible.set(true);
            let open = dialog
                .mapping()
                .resolve(openapp_geo::LayoutDirection::Ltr, probe)
                .clip;
            let card =
                openapp_widget::dialog_panel_rect(probe, &openapp_widget::LayoutStyle::default());
            assert!(
                matches!(open, Some(c) if (c.band.origin.x - card.origin.x).abs() < 0.01
                    && (c.band.origin.y - card.origin.y).abs() < 0.01
                    && (c.band.size.width - card.size.width).abs() < 0.01
                    && (c.band.size.height - card.size.height).abs() < 0.01),
                "[B] an OPENED FormDialog (visible=true) must clip its children \
                 to the resolved CARD {card:?} (non-degenerate — the fields \
                 inside it paint; scrim-overflow cannot); clip_children \
                 returned {open:?}."
            );
        });
    });
}
