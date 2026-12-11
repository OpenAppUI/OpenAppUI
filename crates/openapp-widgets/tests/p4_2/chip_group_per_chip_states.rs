//! **badge-chip-styled — a ChipGroup's pointer states are PER CHIP.**
//!
//! The group paints its chips inline, and handed EVERY one of them the
//! GROUP's pseudo-state view (`psr.with_disabled(chip.own_disabled())`), so
//! hovering one chip washed all of them and a press lit the whole row. With
//! `Styleable` on Chip that also means one chip's `hover_style(..)` would
//! paint on its neighbours.
//!
//! Real mount (a `Runtime`, real layout, real input, real paint into a
//! recording `MockPainter`): the pointer moves onto the middle chip, then
//! presses. Only that chip may answer.
//!
//! Card `w3-13` re-point: a pointer state is a translucent LAYER painted over
//! the chip's fill (a second fill of the same pill), not a replacement fill.
//! So "answers" now means: the pointed chip keeps its fill and gains the
//! layer, at the `Theme::wash` token's alpha for that state; its neighbours
//! gain nothing. Reading the pills as one colour each would count the layer
//! as a fourth pill and shift every index after it.
//!
//! AP#18: handing the group's view back to every chip re-REDs both rows.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{chip, ChipGroup};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 400.0,
    height: 120.0,
};

/// Mount a three-chip group and return the runtime.
fn mount() -> Runtime {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        let items = Signal::new(vec!["One".to_string(), "Two".into(), "Three".into()]);
        Box::new(ChipGroup::new(items).chip_builder(|t| chip(t.clone())))
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt
}

/// One chip's pill as painted: its rect, its fill, and the state layer
/// painted over that same rect (if any) — card `w3-13`.
#[derive(Clone, Debug, PartialEq)]
struct Pill {
    rect: Rect,
    fill: Color,
    layer: Option<Color>,
}

/// The chips' pills, left to right: the pill-sized rounded-rect fills of one
/// frame, grouped BY RECT so a fill and the layer over it are one pill.
fn chip_pills(rt: &mut Runtime, events: &[UiEvent]) -> Vec<Pill> {
    SignalRuntime::flush();
    let mut p = MockPainter::new();
    rt.tick(events, VIEW, &mut p as &mut dyn Painter);
    let mut pills: Vec<(Rect, Vec<Color>)> = Vec::new();
    for (rect, col) in p
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (*rect, col))
            }
            _ => None,
        })
        .filter(|(r, _)| r.size.height >= 20.0 && r.size.width >= 20.0)
    {
        match pills.iter_mut().find(|(r, _)| *r == rect) {
            Some((_, ops)) => ops.push(col),
            None => pills.push((rect, vec![col])),
        }
    }
    pills.sort_by(|a, b| a.0.origin.x.total_cmp(&b.0.origin.x));
    pills
        .into_iter()
        .map(|(rect, ops)| {
            assert!(
                ops.len() <= 2,
                "a pill paints its fill and at most one state layer: {ops:?}"
            );
            Pill {
                rect,
                fill: ops[0],
                layer: ops.get(1).copied(),
            }
        })
        .collect()
}

fn centre(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

#[test]
fn only_the_chip_under_the_pointer_takes_the_hover_and_press_look() {
    on_main(|| {
        let theme = Theme::light();
        let mut rt = mount();
        let idle = chip_pills(&mut rt, &[]);
        assert_eq!(idle.len(), 3, "three chips paint a pill each: {idle:?}");
        assert!(
            idle.iter()
                .all(|p| p.fill == idle[0].fill && p.layer.is_none()),
            "the idle row is uniform and carries no state layer: {idle:?}"
        );

        let middle = centre(idle[1].rect);
        let mut offenders = Vec::new();
        for (what, event, alpha) in [
            (
                "hovered",
                {
                    let __w606_input_0 = middle;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseMove {
                        pos,
                        modifiers: Modifiers::NONE,
                    }
                    .build()
                },
                theme.wash.hover,
            ),
            (
                "pressed",
                {
                    let __w606_input_0 = middle;
                    let pos: Point = __w606_input_0;

                    openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                },
                theme.wash.pressed,
            ),
        ] {
            let now = chip_pills(&mut rt, &[event]);
            if now.len() != 3 {
                offenders.push(format!("{what}: expected three pills, got {now:?}"));
                continue;
            }
            match now[1].layer {
                Some(layer) if layer.a() == alpha => {}
                other => offenders.push(format!(
                    "the {what} chip carries no {what} layer at the token's alpha {alpha}: \
                     {other:?}"
                )),
            }
            if now[1].fill != idle[1].fill {
                offenders.push(format!(
                    "the {what} chip REPLACED its fill instead of layering over it: {:?} -> {:?}",
                    idle[1].fill, now[1].fill
                ));
            }
            for i in [0, 2] {
                if now[i] != idle[i] {
                    offenders.push(format!(
                        "chip {i} changed while its NEIGHBOUR was {what}: {:?} -> {:?}",
                        idle[i], now[i]
                    ));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "a ChipGroup's hover / press belong to the chip under the pointer:\n  {}",
            offenders.join("\n  ")
        );
    });
}
