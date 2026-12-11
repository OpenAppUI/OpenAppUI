//! Heat 3 follow-up (owner, 2026-10-21) — **a text-selection drag keeps the
//! I-beam for the whole drag**, as native macOS does. RED-first.
//!
//! One table over the text widgets: each sits in a fixed box above an empty
//! (cursorless) area. Press in its text, drag OUT of the widget over that
//! empty area, and the window cursor is still the I-beam (the drag's hold
//! carries the text cursor — `hold_cursor_until_release(IBeam)`). After the
//! release the hover cursor resumes there; after a cancel (PointerCancelled,
//! window FocusLost, a positionless release) the hold and its cursor are gone.
//!
//! Control: a Slider drag stays CURSORLESS (U5-2) — mid-drag over the empty
//! area the cursor is that area's own hover cursor, never an I-beam.
//!
//! RED at base: text drags take the cursorless `hold_pointer_gesture()` (heat
//! 1 U5-2, heat 3 RDA), so mid-drag over the empty area the cursor is the
//! area's hover cursor, not the I-beam.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, CursorIcon, Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::*;

const SEED: &str = "alpha beta gamma delta epsilon zeta eta theta";
const WIN: Size = Size {
    width: 520.0,
    height: 400.0,
};
/// The widget's box: the top `BOX` px of the window; below it is empty.
const BOX: f32 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    TextField,
    TextArea,
    RichTextField,
    RichTextArea,
    CodeArea,
    RichDocArea,
    /// Control: stays cursorless.
    Slider,
}
const TEXT_ROSTER: [Kind; 7] = [
    Kind::Text,
    Kind::TextField,
    Kind::TextArea,
    Kind::RichTextField,
    Kind::RichTextArea,
    Kind::CodeArea,
    Kind::RichDocArea,
];

#[derive(Clone, Copy, Debug)]
enum Leg {
    PointerCancelled,
    WindowFocusLost,
    PositionlessRelease,
}
const LEGS: [Leg; 3] = [
    Leg::PointerCancelled,
    Leg::WindowFocusLost,
    Leg::PositionlessRelease,
];

fn widget(kind: Kind) -> Box<dyn Widget> {
    match kind {
        Kind::Text => Box::new(text(SEED).selectable(true)),
        Kind::TextField => Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .build(),
        ),
        Kind::TextArea => Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .build(),
        ),
        Kind::RichTextField => {
            Box::new(rich_text_field(StyledString::with_text(SEED, RichStyle::plain())).build())
        }
        Kind::RichTextArea => {
            Box::new(rich_text_area(StyledString::with_text(SEED, RichStyle::plain())).build())
        }
        Kind::CodeArea => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned(),
        )))),
        Kind::RichDocArea => {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), SEED);
            Box::new(rich_doc_area_shared(SharedRichDocModel::new(model)))
        }
        Kind::Slider => Box::new(Slider::new(Signal::new(0.0_f32)).range(0.0, 100.0)),
    }
}

/// The press point inside the widget's text (the slider: on its track).
fn press_point(kind: Kind) -> Point {
    match kind {
        Kind::Slider => Point::new(60.0, 12.0),
        _ => Point::new(14.0, 12.0),
    }
}

/// A point below the widget's box, over the empty area.
fn outside() -> Point {
    Point::new(200.0, BOX + 120.0)
}

fn mounted(kind: Kind) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let w = widget(kind);
    let mut h = openapp_widgets_testkit::mount(WIN, move || {
        column()
            .child(column().child(w).width(WIN.width).height(BOX))
            .child(spacer_of(WIN.height - BOX))
    });
    for _ in 0..4 {
        let _ = h.tick();
    }
    h
}

/// Press in the widget and drag out over the empty area; the cursor there.
fn dragged_out(kind: Kind) -> (HeadlessHarness<WidgetApp>, CursorIcon) {
    let mut h = mounted(kind);
    let at = press_point(kind);
    let _ = h.mouse_move(at);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.mouse_move(Point::new(at.x + 40.0, at.y));
    let _ = h.mouse_move(outside());
    let _ = h.tick();
    let cursor = h.last_resolved_cursor();
    (h, cursor)
}

/// The cursor a buttonless hover over the empty area resolves.
fn hover_outside(h: &mut HeadlessHarness<WidgetApp>) -> CursorIcon {
    let _ = h.mouse_move(Point::new(outside().x + 1.0, outside().y));
    let _ = h.tick();
    h.last_resolved_cursor()
}

fn cancel(h: &mut HeadlessHarness<WidgetApp>, leg: Leg) {
    match leg {
        Leg::PointerCancelled => {
            h.dispatch_event(&UiEvent::PointerCancelled);
        }
        Leg::WindowFocusLost => {
            h.env().set_window_focused(false);
            h.env().set_window_focused(true);
        }
        Leg::PositionlessRelease => {
            let window = h.window_id();
            <WidgetApp as App>::pointer_released_without_position(
                h.app_mut(),
                window,
                MouseButton::Left,
                Modifiers::NONE,
            );
        }
    }
    let _ = h.tick();
}

#[test]
fn a_text_drag_out_of_the_widget_keeps_the_ibeam_and_releases_it() {
    on_main(|| {
        let idle = hover_outside(&mut mounted(Kind::Text));
        assert_ne!(
            idle,
            CursorIcon::IBeam,
            "precondition: the empty area's own hover cursor is not an I-beam"
        );
        let mut failures = Vec::new();
        for kind in TEXT_ROSTER {
            let (mut h, mid) = dragged_out(kind);
            if mid != CursorIcon::IBeam {
                failures.push(format!(
                    "{kind:?}: mid-drag over the empty area the cursor is {mid:?}, not the I-beam"
                ));
            }
            let _ = h.mouse_up(outside());
            let _ = h.tick();
            let after = hover_outside(&mut h);
            if after != idle {
                failures.push(format!("{kind:?}: after the release the hover cursor is {after:?}, not the area's {idle:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "a text-selection drag holds the I-beam until release (native macOS) — {} finding(s):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    });
}

#[test]
fn a_cancelled_text_drag_drops_its_ibeam_hold() {
    on_main(|| {
        let idle = hover_outside(&mut mounted(Kind::Text));
        let mut failures = Vec::new();
        for kind in TEXT_ROSTER {
            for leg in LEGS {
                let (mut h, _) = dragged_out(kind);
                cancel(&mut h, leg);
                let after = hover_outside(&mut h);
                if after != idle {
                    failures.push(format!("{kind:?} × {leg:?}: after the cancel the cursor is {after:?}, not the area's {idle:?}"));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "a cancel retires the text drag's hold and its cursor:\n  {}",
            failures.join("\n  ")
        );
    });
}

#[test]
fn a_slider_drag_stays_cursorless() {
    on_main(|| {
        let idle = hover_outside(&mut mounted(Kind::Slider));
        let (_, mid) = dragged_out(Kind::Slider);
        assert_eq!(mid, idle, "a slider drag pins no cursor: mid-drag the empty area resolves its own hover cursor (U5-2)");
    });
}
