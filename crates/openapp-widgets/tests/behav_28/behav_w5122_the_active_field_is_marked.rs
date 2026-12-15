//! **The active field is marked while the picker has the focus** (card
//! `w5-122`, pair 2: paint).
//!
//! A focused TimePicker marks the segment its field cursor stands on: one box
//! behind that field's text, and the text in the mark's own ink. The mark is
//! OBSERVED, never listed: it is the fill present only in the focused frame.
//! It must hold the active field's text and touch no other field's text; the
//! active text's ink must differ from the other fields' ink; the mark follows
//! the cursor; without the focus there is none.
//!
//! RED before the card: a focused picker painted no field of its own.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Locale, Size};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{time_picker, Time, TimePicker};

use crate::common;
use common::on_main;

fn bounds() -> Rect {
    Rect {
        origin: Point::ZERO,
        size: Size {
            width: 180.0,
            height: 28.0,
        },
    }
}

fn dispatch(scope: &SignalScope, tp: &TimePicker, event: UiEvent<Committed>) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut effects);
        tp.handle(&mut ctx, &event)
    })
}

fn key(scope: &SignalScope, tp: &TimePicker, k: Key) {
    let _ = dispatch(
        scope,
        tp,
        openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
}

/// One painted frame: the fills (rect, colour) and the texts (text, box, ink).
struct Frame {
    fills: Vec<(Rect, u32)>,
    texts: Vec<(String, Rect, u32)>,
}

fn frame(tp: &TimePicker, geometry: &mut openapp_widgets_testkit::FixtureGeometry) -> Frame {
    geometry.publish(tp, bounds());
    crate::common::refresh_widget_geometry(tp, bounds());
    let mock: MockPainter = geometry.paint_into_mock(tp);
    let fills = mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                match paint {
                    openapp_paint::Paint::Solid(c) => Some((*rect, c.to_rgba_u32())),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let texts = mock
        .paragraph_records()
        .iter()
        .filter_map(|r| {
            r.cache_key.as_ref().map(|k| {
                let (text, _, _, ink) = k.paragraph_inputs_for_test();
                (
                    text.to_owned(),
                    Rect {
                        origin: r.origin,
                        size: r.intrinsic_size,
                    },
                    ink,
                )
            })
        })
        .collect();
    Frame { fills, texts }
}

fn contains(outer: Rect, inner: Rect) -> bool {
    let e = 0.01;
    inner.origin.x >= outer.origin.x - e
        && inner.origin.y >= outer.origin.y - e
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + e
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + e
}

/// The fills of `focused` that `rest` does not have: the mark.
fn marks(focused: &Frame, rest: &Frame) -> Vec<(Rect, u32)> {
    focused
        .fills
        .iter()
        .filter(|f| !rest.fills.contains(f))
        .copied()
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a focused TimePicker paints one mark behind the field its cursor stands on — holding that field's text, touching no other text, the text in an ink of its own — which follows ← / → and is gone without the focus (en-US 12-hour and de 24-hour)
#[test]
fn the_active_field_is_marked_while_the_picker_has_the_focus() {
    on_main(|| {
        let mut failures = Vec::new();
        // (locale, the field texts left to right at 14:05)
        for (tag, fields) in [("en-US", vec!["2", "05", "PM"]), ("de", vec!["14", "05"])] {
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(tag.parse::<Locale>().expect("tag"));
                let mut tp = time_picker(Signal::new(Time::from_hms(14, 5, 0)));
                let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
                geometry.prepare(&mut tp, bounds());
                let rest = frame(&tp, &mut geometry);
                let _ = dispatch(&scope, &tp, UiEvent::FocusGained);
                for (i, active) in fields.iter().enumerate() {
                    if i > 0 {
                        key(&scope, &tp, Key::ArrowRight);
                    }
                    let f = frame(&tp, &mut geometry);
                    let m = marks(&f, &rest);
                    let [(mark, _)] = m.as_slice() else {
                        failures.push(format!("{tag}: with the cursor on {active:?}, {} fills appear with the focus, want one mark", m.len()));
                        continue;
                    };
                    for (text, rect, _) in &f.texts {
                        if text == active && !contains(*mark, *rect) {
                            failures.push(format!("{tag}: the mark {mark:?} does not hold the active field {active:?} at {rect:?}"));
                        }
                        if text != active && mark.intersects(*rect) {
                            failures.push(format!("{tag}: the mark on {active:?} touches the field {text:?}"));
                        }
                    }
                    let ink_of = |t: &str| f.texts.iter().find(|(x, _, _)| x == t).map(|(_, _, c)| *c);
                    let others: Vec<u32> = fields.iter().filter(|t| *t != active).filter_map(|t| ink_of(t)).collect();
                    if let Some(ink) = ink_of(active) {
                        if others.contains(&ink) {
                            failures.push(format!("{tag}: the active field {active:?} keeps the other fields' ink {ink:08x}"));
                        }
                    }
                }
                let _ = dispatch(&scope, &tp, UiEvent::FocusLost);
                let after = frame(&tp, &mut geometry);
                let left = marks(&after, &rest);
                if !left.is_empty() {
                    failures.push(format!("{tag}: {} mark(s) stay after the focus left", left.len()));
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-122 active field]\n{}",
            failures.join("\n")
        );
    });
}
