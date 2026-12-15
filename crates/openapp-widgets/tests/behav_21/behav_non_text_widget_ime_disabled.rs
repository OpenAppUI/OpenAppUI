//! ===========================================================================
//! NON-TEXT FOCUSABLE WIDGET — the OS IME is DISABLED while it holds focus.
//! ===========================================================================
//!
//! **The finding (follow-on to Card EN — the IME-enablement seam).** Card EN
//! wired the OS IME enablement to focus: on every focus transition the runtime
//! reads the newly-focused widget's `Widget::accepts_text_input()` and drives
//! `set_ime_allowed(accepts_text_input)` + gates the candidate-window anchor on
//! it (`Runtime::publish_ime_allowed` / `publish_ime_cursor_area`). But
//! `accepts_text_input()` DEFAULTED to `true`, and every NON-TEXT focusable
//! widget (`button`, `checkbox`, `slider`, `menu_button`, `switch`,
//! `segmented_control`, `toggle_button`, `radio`, `stepper`, …) inherits that
//! default. So focusing a plain `Button` left `set_ime_allowed(true)` AND
//! docked an OS IME candidate window at the button's origin — the exact
//! "IME active over a non-editable widget" defect Card EN was meant to fix.
//! EN's gate was a no-op for these widgets.
//!
//! The fix is DEFAULT-DENY: `Widget::accepts_text_input()` now defaults to
//! `false`, and every genuinely-editable widget declares `-> true`
//! (`text_field` / `text_area` / `rich_text_field` / `rich_text_area` already
//! did; `code_area` — a G18 custom editor that owns its document model and
//! handles IME in its own `Widget::handle` — now declares it explicitly).
//!
//! ## Band-aid-immune observables (AP#15)
//!
//!   * `non_text_widget_disables_os_ime` — captures the REAL production
//!     `set_ime_allowed_request` sink (the exact closure the platform wires to
//!     `WindowHandle::set_ime_allowed`); focusing a real `button` / `checkbox`
//!     fires `false`, focusing a real `text_field` fires `true`. Not a
//!     source-string proxy — the captured `bool` off the live focus→tick path.
//!   * `non_text_widget_anchors_no_candidate_window` — captures the REAL
//!     `set_ime_cursor_area_request` sink; focusing a laid-out `button`
//!     publishes NO candidate-window rect, while a laid-out `text_field`
//!     control does (proving the anchor path is live, so the button `None` is
//!     a genuine divergence, not a dead path).
//!   * `code_area_keeps_os_ime_enabled_on_focus` — GUARD against the
//!     default-flip breaking the G18 `code_area`: it owns its document model
//!     and handles IME in `handle`, so it MUST still fire `set_ime_allowed(true)`
//!     on focus. RED if the `code_area` explicit override is dropped.
//!
//! ## AP#18 revert-replay (verified in this campaign)
//!
//! Revert the `Widget::accepts_text_input()` default to `true` (widget.rs) and
//! `non_text_widget_disables_os_ime` re-REDs: the button again fires
//! `set_ime_allowed(true)`. Drop the `code_area` `accepts_text_input -> true`
//! override and `code_area_keeps_os_ime_enabled_on_focus` re-REDs.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{button, checkbox, code_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VP: Size = Size {
    width: 400.0,
    height: 200.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Drive one full `Runtime::tick` (dispatch + flush + layout + paint, incl. the
/// step-7 IME enablement + candidate publishers) into a throwaway painter.
fn tick(runtime: &mut Runtime, events: &[UiEvent]) {
    let mut p = MockPainter::new();
    runtime.tick(events, VP, &mut p as &mut dyn Painter);
}

/// Focus `id` through the runtime's focus API (the production focus edge the
/// Card EN effect subscribes to), deterministic across widget types (a click
/// does not always focus a `Button`).
fn focus(runtime: &mut Runtime, id: WidgetId) {
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
}

// ── (1) A focused non-text widget DISABLES the OS IME; a text field ENABLES it ─
#[test]
fn non_text_widget_disables_os_ime() {
    on_main(|| {
        install_defaults();

        // BUTTON — a real, non-editable focusable widget relying on the
        // DEFAULT `accepts_text_input()`. Focusing it must DISABLE the OS IME.
        let mut btn_rt = Runtime::new(wid(7201));
        let btn = btn_rt.scope_run(|| button("OK"));
        let (btn_id, _bh) = btn_rt.insert_dyn_scoped(Box::new(btn));
        btn_rt.set_root(btn_id);
        btn_rt.layout(VP);
        let btn_cap: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let bsink = Rc::clone(&btn_cap);
        btn_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| bsink.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut btn_rt, btn_id);
        tick(&mut btn_rt, &[]);
        assert_eq!(
            btn_cap.get(),
            Some(false),
            "focusing a non-text focusable widget (Button) must DISABLE the OS \
             IME — set_ime_allowed(false). RED at HEAD / under AP#18 (default \
             `accepts_text_input()` == true): the runtime fires \
             set_ime_allowed(true), leaving the OS candidate IME live over a \
             button."
        );

        // CHECKBOX — a second non-text focusable widget, proving the behavior
        // rides the DEFAULT (not a button-specific override).
        let mut cb_rt = Runtime::new(wid(7202));
        let cb = cb_rt.scope_run(|| checkbox("Notify me", openapp_signals::Signal::new(false)));
        let (cb_id, _ch) = cb_rt.insert_dyn_scoped(Box::new(cb));
        cb_rt.set_root(cb_id);
        cb_rt.layout(VP);
        let cb_cap: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let csink = Rc::clone(&cb_cap);
        cb_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| csink.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut cb_rt, cb_id);
        tick(&mut cb_rt, &[]);
        assert_eq!(
            cb_cap.get(),
            Some(false),
            "focusing a Checkbox must DISABLE the OS IME — set_ime_allowed(false)"
        );

        // CONTROL — a real text field ENABLES the OS IME on the SAME focus path
        // (non-vacuity: the sink fires `true` here, so the non-text `false` is
        // a genuine flip, not a dead path).
        let mut tf_rt = Runtime::new(wid(7203));
        let field = tf_rt.scope_run(|| {
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "hi".to_string(),
            )))
            .build()
        });
        let (tf_id, _th) = tf_rt.insert_dyn_scoped(Box::new(field));
        tf_rt.set_root(tf_id);
        tf_rt.layout(VP);
        let tf_cap: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let tsink = Rc::clone(&tf_cap);
        tf_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| tsink.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut tf_rt, tf_id);
        tick(&mut tf_rt, &[]);
        assert_eq!(
            tf_cap.get(),
            Some(true),
            "CONTROL: a text field must ENABLE the OS IME (set_ime_allowed(true)) \
             — proving the harness drives the enablement sink and the non-text \
             `false` is a real divergence"
        );
    });
}

// ── (2) A focused non-text widget anchors NO OS candidate window ─────────────
#[test]
fn non_text_widget_anchors_no_candidate_window() {
    on_main(|| {
        install_defaults();

        // BUTTON — laid out (so `publish_ime_cursor_area` reaches the
        // editability gate rather than a missing-bounds early return). Focusing
        // it must anchor NO candidate window.
        let mut btn_rt = Runtime::new(wid(7211));
        let btn = btn_rt.scope_run(|| button("OK"));
        let (btn_id, _bh) = btn_rt.insert_dyn_scoped(Box::new(btn));
        btn_rt.set_root(btn_id);
        btn_rt.layout(VP);
        let anchor: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
        let asink = Rc::clone(&anchor);
        btn_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |r| asink.set(Some(r)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut btn_rt, btn_id);
        tick(&mut btn_rt, &[]);
        assert_eq!(
            anchor.get(),
            None,
            "focusing a non-text focusable widget (Button) must NOT anchor the \
             OS IME candidate window. RED at HEAD / under AP#18 (default \
             `accepts_text_input()` == true): the None-caret fallback docks the \
             candidate window at the button's origin."
        );

        // CONTROL — a laid-out text field DOES anchor the candidate window on
        // the SAME focus edge (non-vacuity: the publish path is live).
        let mut tf_rt = Runtime::new(wid(7212));
        let field = tf_rt.scope_run(|| {
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "hi".to_string(),
            )))
            .build()
        });
        let (tf_id, _th) = tf_rt.insert_dyn_scoped(Box::new(field));
        tf_rt.set_root(tf_id);
        tf_rt.layout(VP);
        let panchor: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
        let psink = Rc::clone(&panchor);
        tf_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |r| psink.set(Some(r)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut tf_rt, tf_id);
        tick(&mut tf_rt, &[]);
        assert!(
            panchor.get().is_some(),
            "CONTROL: focusing a text field MUST anchor the OS candidate window \
             at its caret — proving this harness exercises the candidate-anchor \
             publish path"
        );
    });
}

// ── (3) GUARD — the default-flip must NOT break the G18 `code_area` ──────────
// `code_area` owns its own document model and handles `ImeCommit` /
// `ImeComposition` in its OWN `Widget::handle` (it registers no framework
// `TextModel`). It therefore relied on the OLD permissive `true` default for
// IME enablement; under default-deny it MUST declare `accepts_text_input()
// -> true` explicitly. This pins that it still fires `set_ime_allowed(true)`.
#[test]
fn code_area_keeps_os_ime_enabled_on_focus() {
    on_main(|| {
        install_defaults();

        let mut rt = Runtime::new(wid(7221));
        let ca = rt.scope_run(|| {
            code_area(EditHistory::new(openapp_text::GapBuffer::from(
                "fn main() {}".to_string(),
            )))
        });
        let (ca_id, _h) = rt.insert_dyn_scoped(Box::new(ca));
        rt.set_root(ca_id);
        rt.layout(VP);
        let cap: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let sink = Rc::clone(&cap);
        rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| sink.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus(&mut rt, ca_id);
        tick(&mut rt, &[]);
        assert_eq!(
            cap.get(),
            Some(true),
            "focusing a `code_area` (a G18 custom editor that handles IME in its \
             own handle) must ENABLE the OS IME — set_ime_allowed(true). RED if \
             the `code_area` explicit `accepts_text_input -> true` override is \
             dropped after the default flip to `false`."
        );
    });
}
