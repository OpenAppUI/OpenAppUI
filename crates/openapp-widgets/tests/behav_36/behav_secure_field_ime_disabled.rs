//! ===========================================================================
//! SECURE FIELD — the OS IME is DISABLED for a `password(true)` field.
//! ===========================================================================
//!
//! **The finding (IME visual hunt, point 2).** A `password(true)` `TextField`
//! is OpenApp's secure input. It already redacts its on-screen glyphs to
//! bullets (`password_substitute` (deleted in tt-3, now DisplayMap)), refuses copy/cut, and is excluded from
//! find. But it did NOT sever the OS IME seam: while a secure field was
//! focused the runtime
//!
//!   * fired `set_ime_allowed(true)` — leaving the OS input method / candidate
//!     window ENABLED over the password, so a CJK/JP/KR candidate IME could
//!     observe the typed characters and surface them in the OS candidate popup
//!     (raw plaintext leak via the OS, off-surface), and
//!   * anchored the OS candidate window over the field's caret
//!     (`set_ime_cursor_area`), and
//!   * routed an `ImeComposition` into the bound model (storing the provisional
//!     preedit — masked on-screen, but still resident in the model + reflected
//!     to the IME).
//!
//! macOS's `NSSecureTextField` turns the input method OFF so a secure field can
//! never be composed into. The winit analogue is `set_ime_allowed(false)`;
//! OpenApp routes that through the runtime's focus-managed enablement seam
//! (Card EN). This suite pins that a `password(true)` field takes that path:
//! the OS IME is disabled, no candidate window is anchored, and no preedit is
//! ever stored — while a PLAIN field (the control) keeps full IME.
//!
//! ## Band-aid-immune observables (AP#15)
//!
//!   * `secure_field_disables_os_ime` — captures the REAL production
//!     `set_ime_allowed_request` sink (the exact closure the platform wires to
//!     `WindowHandle::set_ime_allowed`); a focused secure field fires `false`,
//!     a focused plain field fires `true`. Not a source-string proxy.
//!   * `secure_field_publishes_no_candidate_anchor` — captures the REAL
//!     `set_ime_cursor_area_request` sink; composing into a secure field never
//!     publishes a candidate-window rect, while the plain control does.
//!   * `secure_field_stores_no_preedit` — after an `ImeComposition` the secure
//!     field's SSOT display string is still empty (nothing entered the model);
//!     the plain control shows the composed run. Reads `display_string_for_test`
//!     (the exact string the paint body shapes), not an op count.
//!
//! ## AP#18 revert-replay (stated for the maker)
//!
//! Neuter the secure gate in ANY of the three runtime sites — remove
//! `&& !w.secure_text_input()` from `focused_is_ime_model_target`, drop the
//! `!secure` term in `publish_ime_allowed`, or delete the secure early-return
//! in `publish_ime_cursor_area` — and the corresponding witness re-REDs (the
//! secure field again allows IME / anchors the candidate window / stores the
//! preedit). Verified in this campaign.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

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

/// Build a single-field runtime — `password` picks secure vs plain — laid out
/// in `VP`. Returns `(runtime, field_id)`.
fn make_field(window_id: WindowId, password: bool, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(window_id);
    let field: TextField<EditHistory<openapp_text::GapBuffer>> = runtime.scope_run(|| {
        text_field(EditHistory::new(openapp_text::GapBuffer::from(
            content.to_string(),
        )))
        .password(password)
        .build()
    });
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
    runtime.set_root(id);
    runtime.layout(VP);
    (runtime, id)
}

/// Drive one full `Runtime::tick` (dispatch + flush + layout + paint, incl. the
/// step-7 IME enablement + candidate publishers) into a throwaway painter.
fn tick(runtime: &mut Runtime, events: &[UiEvent]) {
    let mut p = MockPainter::new();
    runtime.tick(events, VP, &mut p as &mut dyn Painter);
}

/// Click the center of `id` (the production click-to-focus path).
fn focus_click(runtime: &mut Runtime, id: WidgetId) {
    let rect = runtime
        .bounds_snapshot_for_test()
        .iter()
        .find(|(i, _)| *i == id)
        .map(|(_, r)| *r)
        .expect("field must be laid out");
    let c = Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: c,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: c,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

fn field_ref(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("widget present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded TextField")
    })
}

fn compose(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

// ── (1) The OS IME is DISABLED for a secure field, ENABLED for a plain one ───
#[test]
fn secure_field_disables_os_ime() {
    on_main(|| {
        // SECURE — set_ime_allowed must fire `false`.
        let (mut runtime, id) = make_field(wid(6101), true, "");
        let captured: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let sink = Rc::clone(&captured);
        runtime.bind_window_sink(std::rc::Rc::new(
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
        focus_click(&mut runtime, id);
        tick(&mut runtime, &[]);
        assert_eq!(
            captured.get(),
            Some(false),
            "focusing a password(true) field must DISABLE the OS IME \
             (set_ime_allowed(false)) — the winit analogue of NSSecureTextField. \
             RED at HEAD: the runtime fires set_ime_allowed(true), leaving the OS \
             candidate IME live over the password."
        );

        // CONTROL — a PLAIN field keeps IME enabled (non-vacuity: the sink fires
        // `true` on this exact focus path, so the secure `false` is a real flip).
        let (mut plain_rt, plain_id) = make_field(wid(6102), false, "");
        let plain_cap: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let psink = Rc::clone(&plain_cap);
        plain_rt.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| psink.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus_click(&mut plain_rt, plain_id);
        tick(&mut plain_rt, &[]);
        assert_eq!(
            plain_cap.get(),
            Some(true),
            "CONTROL: a plain (non-secure) editable field must ENABLE the OS IME \
             (set_ime_allowed(true)) — proving the harness drives the enablement \
             sink and the secure `false` is a genuine divergence"
        );
    });
}

// ── (2) No OS candidate window is anchored over a secure field ───────────────
#[test]
fn secure_field_publishes_no_candidate_anchor() {
    on_main(|| {
        // SECURE — neither focusing NOR composing publishes a candidate-window
        // rect. The anchor-gate is load-bearing on the FOCUS EDGE (merely
        // focusing a secure field anchored the popup at HEAD) as well as while
        // composing, so both edges are asserted (do NOT reset between them).
        let (mut runtime, id) = make_field(wid(6103), true, "");
        let anchor: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
        let sink = Rc::clone(&anchor);
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |r| sink.set(Some(r)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus_click(&mut runtime, id);
        tick(&mut runtime, &[]);
        assert_eq!(
            anchor.get(),
            None,
            "merely FOCUSING a password(true) field must NOT anchor the OS IME \
             candidate window — even before any composition. RED at HEAD / under \
             AP#18 (anchor-gate removed): the focus-edge publisher docks the \
             candidate window at the secure caret."
        );
        tick(&mut runtime, &[compose("パスワード")]);
        assert_eq!(
            anchor.get(),
            None,
            "composing into a password(true) field must NEVER anchor the OS IME \
             candidate window (set_ime_cursor_area) — the candidate popup would \
             render the password's composition candidates on screen."
        );

        // CONTROL — a PLAIN field DOES anchor the candidate window on the SAME
        // focus edge (non-vacuity: the publish path is live, so the secure None
        // is a genuine divergence, not a dead path).
        let (mut plain_rt, plain_id) = make_field(wid(6104), false, "");
        let panchor: Rc<Cell<Option<Rect>>> = Rc::new(Cell::new(None));
        let psink = Rc::clone(&panchor);
        plain_rt.bind_window_sink(std::rc::Rc::new(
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
        focus_click(&mut plain_rt, plain_id);
        tick(&mut plain_rt, &[]);
        assert!(
            panchor.get().is_some(),
            "CONTROL: focusing a plain (non-secure) editable field MUST anchor \
             the OS candidate window at its caret — proving this harness \
             exercises the candidate-anchor publish path"
        );
    });
}

// ── (3) A secure field STORES NO preedit — the composition never enters the
//    model (nothing to reflect back to the IME or to leave resident) ──────────
#[test]
fn secure_field_stores_no_preedit() {
    on_main(|| {
        // SECURE — after an ImeComposition the SSOT display string is still empty.
        let (mut runtime, id) = make_field(wid(6105), true, "");
        let sink: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
        let s2 = Rc::clone(&sink);
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(bool)> = Rc::new(move |b| s2.set(Some(b)));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeAllowed(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        focus_click(&mut runtime, id);
        tick(&mut runtime, &[]);
        tick(&mut runtime, &[compose("abc")]);
        assert_eq!(
            field_ref(&runtime, id).display_string_for_test(),
            "",
            "an ImeComposition into a password(true) field must store NO preedit \
             — the secure field is not a framework IME model target, so the \
             composition is inert. RED at HEAD: the preedit lands in the model \
             (display string becomes 3 bullets)."
        );

        // CONTROL — the identical composition into a PLAIN field stores 3 glyphs.
        let (mut plain_rt, plain_id) = make_field(wid(6106), false, "");
        focus_click(&mut plain_rt, plain_id);
        tick(&mut plain_rt, &[]);
        tick(&mut plain_rt, &[compose("abc")]);
        assert_eq!(
            field_ref(&plain_rt, plain_id).display_string_for_test(),
            "abc",
            "CONTROL: composing 'abc' into a plain field stores the preedit run \
             (display string 'abc') — proving the harness drives a real \
             composition, so the secure empty string is a genuine divergence"
        );
    });
}
