//! Zombie-widget deferred-removal crash — the DISPATCH chokepoint (Card A).
//!
//! ## The bug (root cause, CONFIRMED)
//!
//! A reactive rebuild (`Dynamic::rebuild`) DISPOSES the outgoing subtree's
//! per-build `SignalScope` SYNCHRONOUSLY this tick, but the ARENA removal is
//! DEFERRED: `remove_widget` only pushes the root id onto `drop_queue`; the
//! real `arena.remove` runs at the TOP of the NEXT frame's tick. So for the
//! REST of the current frame the outgoing widget is a ZOMBIE: `arena.get(id)`
//! still returns `Some(widget)`, but ANY `Signal::get/set/peek` on its cells
//! panics via `Graph::dropped_signal_panic`.
//!
//! The post-layout focus-event drain (`drain_and_redispatch_focus_events` →
//! `redispatch_focus_event`) reaches the outgoing widget through a STALE
//! `target_path = vec![handle.id()]` — NOT `children()` — so the atomic flip
//! that scrubs the zombie from `children()` does not protect it. When the
//! focused field is torn down by a rebuild, the `FocusLost` re-dispatched in
//! the SAME frame lands on the zombie's `TextField::handle`, which does
//! `has_focus.set(false)` on a dead signal cell → panic.
//!
//! ## What this witness proves
//!
//! At HEAD, frame 3 (the rebuild frame) panics with
//! `"Signal::set touched a signal whose owning reactive scope was already torn
//! down"` via `redispatch_focus_event -> invoke_handle -> TextField::handle`.
//!
//! Post-fix (Card A guard in `dispatch::invoke_handle`): frame 3 completes
//! without panicking, focus settles to `None`, AND a NEW `text_field` id
//! exists distinct from the torn-down one — proving the rebuild actually ran
//! and the guard dropped ONLY the stale focus event, not the whole frame.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{App, WindowId};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{dynamic, Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, text_field, TextFieldHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::install_default_text_model_registry_factory();
    });
}

// ── Null painter (drives layout/paint without a Skia surface) ───────────

use openapp_paint::test_support::mock::MockPainter;
fn focused(app: &mut WidgetApp) -> Option<WidgetId> {
    app.runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist")
        .focus()
        .focused()
        .map(|h| h.id())
}

/// The reproduced P0: a rebuild tears down the FOCUSED field; the same frame's
/// post-layout focus drain re-dispatches `FocusLost` onto the now-zombie field.
#[test]
fn rebuild_of_focused_field_does_not_crash_on_redispatched_focus_lost() {
    on_main(|| {
        install_defaults();

        let flag = Signal::new(false);

        // Every build of the dynamic subtree records its text_field's handle so
        // the test can read the torn-down id (build #0) and prove a NEW id
        // exists after the rebuild (build #1).
        let handles: Rc<RefCell<Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>> =
            Rc::new(RefCell::new(Vec::new()));

        let body = {
            let handles = handles.clone();
            let flag = flag.clone();
            move || {
                let handles = handles.clone();
                let view = dynamic(flag, (), move |_: &bool, _| {
                    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
                    handles.borrow_mut().push(builder.handle());
                    column().child(builder.build())
                });
                WidgetApp::root(view)
            }
        };

        let mut app = WidgetApp::new_once(body);
        let mut painter = MockPainter::default();

        // Frame 1 — first build; the text_field is mounted.
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        assert_eq!(
            handles.borrow().len(),
            1,
            "precondition: exactly one build so far"
        );
        let field_id = handles.borrow()[0]
            .widget_id()
            .expect("precondition: build #0 text_field has an arena id after frame 1");

        // Focus the field, then frame 2 delivers the FocusGained and settles.
        app.runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(field_id));
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        assert_eq!(
            focused(&mut app),
            Some(field_id),
            "precondition: the field is focused before the rebuild"
        );

        // Frame 3 — flip the key. `Dynamic::rebuild` disposes the OLD subtree's
        // signal scope THIS tick (arena removal deferred), and the post-layout
        // focus drain re-dispatches `FocusLost` at the stale `field_id`.
        //
        // AT HEAD: panics "Signal::set touched a signal whose owning reactive
        // scope was already torn down" (redispatch_focus_event -> invoke_handle
        // -> TextField::handle FocusLost has_focus.set(false)).
        flag.set(true);
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        // ── Post-fix positive post-conditions (band-aid-immune) ──────────────
        // The rebuild must have actually run (a NEW build happened) …
        assert_eq!(
            handles.borrow().len(),
            2,
            "post: the rebuild ran and produced a second build"
        );
        let new_id = handles.borrow()[1]
            .widget_id()
            .expect("post: build #1 text_field has an arena id");
        // … producing a DISTINCT new text_field (not the torn-down zombie) …
        assert_ne!(
            new_id, field_id,
            "post: the rebuilt field is a genuinely new widget, not the stale zombie"
        );
        // … and the stale focus event was DROPPED, not delivered to the zombie:
        // focus settled to None (the old focus target is gone; nothing re-took it).
        assert_eq!(
            focused(&mut app),
            None,
            "post: focus settled to None — the stale FocusLost was dropped, not delivered"
        );
    });
}
