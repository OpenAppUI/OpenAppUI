//! **A click never selects** (card `w5-88`, found building its sheet).
//!
//! The four editors that extend a drag's selection to the release point
//! (`TextField`, `TextArea`, `RichTextField`, `RichTextArea`) read ONE click
//! tolerance — `openapp_widget::drag::DRAG_THRESHOLD_PX`, the runtime's own
//! drag-promote rule — through `caret_edit::ClickTolerance`:
//!
//! 1. a press released inside the tolerance is a click: the caret stays
//!    collapsed, even where the release point hits the next character;
//! 2. a release beyond it extends the selection, as before;
//! 3. the tolerance latches: a drag that left it and comes back inside it keeps
//!    extending.
//!
//! RED before the card: the release-extend (meant for a fast drag with no
//! MouseMove) turned a click whose release hit the neighbouring character into
//! a one-character selection — and a NumberField ungrouping its text under the
//! pointer on focus did so on every click.
//!
//! Geometry-free: the press and release points straddle a character boundary
//! the editor's OWN hit test finds (a scan of single clicks), 2.5 px apart.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{AxTextPosition, WidgetApp};
use openapp_widgets::{column, rich_text_area, rich_text_field, text_area, text_field};

use common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 240.0,
};
const TEXT: &str = "Hello wide world";

/// Builds one editor's app.
type EditorApp = fn() -> WidgetApp;

/// The four editors that extend on release, each labelled "E".
fn editors() -> Vec<(&'static str, EditorApp)> {
    vec![
        ("TextField", || {
            WidgetApp::new(|| {
                WidgetApp::root(
                    column().child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            TEXT.to_owned(),
                        )))
                        .accessibility_label("E")
                        .build(),
                    ),
                )
            })
        }),
        ("TextArea", || {
            WidgetApp::new(|| {
                WidgetApp::root(
                    column().child(
                        text_area(EditHistory::new(openapp_text::GapBuffer::from(
                            TEXT.to_owned(),
                        )))
                        .accessibility_label("E")
                        .build(),
                    ),
                )
            })
        }),
        ("RichTextField", || {
            WidgetApp::new(|| {
                WidgetApp::root(
                    column().child(
                        rich_text_field(StyledString::with_text(TEXT, RichStyle::plain()))
                            .accessibility_label("E")
                            .build(),
                    ),
                )
            })
        }),
        ("RichTextArea", || {
            WidgetApp::new(|| {
                WidgetApp::root(
                    column().child(
                        rich_text_area(StyledString::with_text(TEXT, RichStyle::plain()))
                            .accessibility_label("E")
                            .build(),
                    ),
                )
            })
        }),
    ]
}

fn press(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let e: UiEvent = __w606_input_1;
        let _ = h.dispatch_event(&e);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
}

fn release(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build();
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let e: UiEvent = __w606_input_1;
        let _ = h.dispatch_event(&e);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
}

fn move_to(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build();
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let e: UiEvent = __w606_input_1;
        let _ = h.dispatch_event(&e);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
}

/// The editor's (anchor, caret), as it publishes them to accessibility.
fn selection(h: &HeadlessHarness<WidgetApp>) -> Option<(AxTextPosition, AxTextPosition)> {
    let id = h
        .find(openapp_platform::query::Query::label("E"))
        .unique_ax()
        .and_then(|n| n.widget_id())
        .expect("the editor is mounted");
    let rt = common::main_runtime(h);
    let arena = rt.arena();
    arena
        .get(id)
        .and_then(|w| w.accessibility_text())
        .and_then(|t| t.selection)
}

/// A press and a release 2.5 px apart that the editor's own hit test puts on
/// the two sides of one character boundary (inside the first word), and the
/// caret position a click at the release point gives.
fn straddle(h: &mut HeadlessHarness<WidgetApp>) -> (Point, Point, AxTextPosition) {
    let b = h
        .find(openapp_platform::query::Query::label("E"))
        .unique_ax()
        .and_then(|n| n.bounds)
        .expect("the editor has bounds");
    let y = b.origin.y + 12.0_f32.min(b.size.height * 0.5);
    let mut last = None;
    for step in 0..80 {
        let at = Point::new(b.origin.x + 8.0 + step as f32, y);
        press(h, at);
        release(h, at);
        let caret = selection(h).map(|(_, focus)| focus);
        if let (Some(prev), Some(now)) = (last, caret) {
            if now != prev && prev.character > 0 {
                return (Point::new(at.x - 1.5, y), Point::new(at.x + 1.0, y), now);
            }
        }
        last = caret;
    }
    panic!("no character boundary found by single clicks (last caret {last:?})");
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural-matrix; mechanism=every editor that extends a drag to the release point reads the one click tolerance: a press released inside it is a click (collapsed caret), a release beyond it extends, and a drag that left it keeps extending when it comes back
#[test]
fn a_press_released_inside_the_click_tolerance_is_a_click() {
    on_main(|| {
        let mut failures = Vec::new();
        for (name, app) in editors() {
            install_default_text_model_registry_factory();
            let mut h = HeadlessHarness::new(app(), WIN);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let (a, b, at_b) = straddle(&mut h);
            let far = Point::new(a.x + 40.0, a.y);

            // 1. Inside the tolerance: a click.
            press(&mut h, a);
            release(&mut h, b);
            match selection(&h) {
                Some((anchor, caret)) if anchor == caret => {}
                other => failures.push(format!(
                    "{name}: a press released 2.5 px away selected {other:?}"
                )),
            }

            // 2. Beyond it: the release extends.
            press(&mut h, a);
            release(&mut h, far);
            match selection(&h) {
                Some((anchor, caret)) if anchor != caret => {}
                other => failures.push(format!(
                    "{name}: a release 40 px away left {other:?}, want a selection"
                )),
            }

            // 3. Latched: out and back inside keeps extending — to the release
            // point itself, not to where the pointer was outside the tolerance.
            press(&mut h, a);
            let (pressed, _) = selection(&h).expect("a caret after the press");
            move_to(&mut h, far);
            move_to(&mut h, b);
            release(&mut h, b);
            match selection(&h) {
                Some((anchor, caret)) if anchor == pressed && caret == at_b && caret != anchor => {}
                other => failures.push(format!(
                    "{name}: a drag out and back inside left {other:?}, want {pressed:?} extended to the release point {at_b:?}"
                )),
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-88 click tolerance]\n{}",
            failures.join("\n")
        );
    });
}
