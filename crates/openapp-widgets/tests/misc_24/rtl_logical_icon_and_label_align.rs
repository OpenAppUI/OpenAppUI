//! In a right-to-left window the logical sides follow the reading direction.
//!
//! A button's `IconPosition::Leading` icon stands on the reading start of the
//! label (its right in a right-to-left window), `Trailing` on the reading end.
//! A logical `Start*` / `End*` alignment (`label_align`, a stack's `align`, an
//! image's `alignment`) anchors at the reading start / end of its box. Each case
//! is mounted in a real runtime with the window direction set before the first
//! layout, painted through a recording painter, and asserts only which side the
//! content landed on, against the left-to-right placement as a control.

use openapp_geo::{Alignment, LayoutDirection, Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Icon, ImageSource, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{
    column, container, stack, toggle_button, Button, IconPosition, ImageFit, ImageWidget,
};
use openapp_widgets_testkit::on_main;

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

const VIEW: Size = Size {
    width: 480.0,
    height: 300.0,
};
const LABEL: &str = "Refresh";
const GLYPH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;
const PNG: &[u8] = include_bytes!("../style_support/image_witness_48x24.png");

fn glyph() -> Icon {
    Icon::template(GLYPH)
        .expect("icon fixture")
        .tint(Color::rgb(0xFF, 0, 0))
}

/// Mount `build` as the root of a window of `dir` (set before the first
/// layout), lay it out and paint it once.
fn painted(
    dir: LayoutDirection,
    build: impl FnOnce() -> Box<dyn Widget>,
) -> (Runtime, MockPainter) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    rt.set_direction_for_test(dir);
    let root = rt.scope_run(build);
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt.layout(VIEW);
    let mut p = MockPainter::new();
    rt.paint(&mut p as &mut dyn Painter);
    (rt, p)
}

fn bounds_of(rt: &Runtime, type_name: &str) -> (WidgetId, Rect) {
    let mut hits: Vec<_> = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .filter(|(id, _)| {
            rt.arena().get(*id).is_some_and(|w| {
                w.type_name()
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .split('<')
                    .next()
                    == Some(type_name)
            })
        })
        .collect();
    assert!(!hits.is_empty(), "a mounted {type_name}");
    hits.remove(0)
}

/// The painted label (x-extent) and the painted icon (x-extent).
fn label_and_icon(p: &MockPainter) -> ((f32, f32), (f32, f32)) {
    let label = p
        .paragraph_records
        .iter()
        .find(|r| r.glyph_count as usize == LABEL.len())
        .expect("the label paragraph was painted");
    assert_eq!(p.image_rects.len(), 1, "the icon was painted once");
    let icon = p.image_rects[0];
    (
        (label.origin.x, label.origin.x + label.intrinsic_size.width),
        (icon.origin.x, icon.origin.x + icon.size.width),
    )
}

fn button_with_icon(position: IconPosition) -> Box<dyn Widget> {
    Box::new(
        column().align(AlignItems::Start).child(
            Button::new(LABEL)
                .icon(glyph())
                .icon_position(position)
                .width(300.0),
        ),
    )
}

fn icon_side(dir: LayoutDirection, position: IconPosition) -> &'static str {
    let (_rt, p) = painted(dir, || button_with_icon(position));
    let ((label_l, label_r), (icon_l, icon_r)) = label_and_icon(&p);
    if icon_r <= label_l + 0.5 {
        "left"
    } else if icon_l + 0.5 >= label_r {
        "right"
    } else {
        "overlapping"
    }
}

#[test]
fn leading_icon_stands_at_the_reading_start_of_the_label() {
    on_main(|| {
        assert_eq!(
            icon_side(LayoutDirection::Ltr, IconPosition::Leading),
            "left",
            "control: left-to-right"
        );
        assert_eq!(
            icon_side(LayoutDirection::Rtl, IconPosition::Leading),
            "right",
            "a Leading icon must stand before the label in reading order: right of it in a right-to-left window"
        );
    });
}

#[test]
fn trailing_icon_stands_at_the_reading_end_of_the_label() {
    on_main(|| {
        assert_eq!(
            icon_side(LayoutDirection::Ltr, IconPosition::Trailing),
            "right",
            "control: left-to-right"
        );
        assert_eq!(
            icon_side(LayoutDirection::Rtl, IconPosition::Trailing),
            "left",
            "a Trailing icon must stand after the label in reading order: left of it in a right-to-left window"
        );
    });
}

#[test]
fn toggle_button_icon_leads_in_reading_order() {
    on_main(|| {
        let side = |dir| {
            let (_rt, p) = painted(dir, || {
                Box::new(
                    column().align(AlignItems::Start).child(
                        toggle_button(LABEL, Signal::new(false))
                            .icon(glyph())
                            .width(300.0),
                    ),
                )
            });
            let ((label_l, _), (icon_l, _)) = label_and_icon(&p);
            if icon_l < label_l {
                "left"
            } else {
                "right"
            }
        };
        assert_eq!(side(LayoutDirection::Ltr), "left", "control: left-to-right");
        assert_eq!(
            side(LayoutDirection::Rtl),
            "right",
            "a toggle's icon leads the label: right of it in a right-to-left window"
        );
    });
}

/// Which half of the control's box the painted label's centre falls in.
fn label_half(dir: LayoutDirection, toggle: bool, align: Alignment) -> &'static str {
    let (rt, p) = painted(dir, move || {
        let control: Box<dyn Widget> = if toggle {
            Box::new(
                toggle_button(LABEL, Signal::new(false))
                    .label_align(align)
                    .width(300.0),
            )
        } else {
            Box::new(Button::new(LABEL).label_align(align).width(300.0))
        };
        Box::new(column().align(AlignItems::Start).child(control))
    });
    let (_, rect) = bounds_of(&rt, if toggle { "ToggleButton" } else { "Button" });
    let label = p
        .paragraph_records
        .iter()
        .find(|r| r.glyph_count as usize == LABEL.len())
        .expect("the label paragraph was painted");
    let centre = label.origin.x + label.intrinsic_size.width / 2.0;
    if centre < rect.origin.x + rect.size.width / 2.0 {
        "left"
    } else {
        "right"
    }
}

#[test]
fn start_aligned_label_sits_at_the_reading_start() {
    on_main(|| {
        for toggle in [false, true] {
            assert_eq!(
                label_half(LayoutDirection::Ltr, toggle, Alignment::StartCenter),
                "left",
                "control (toggle={toggle})"
            );
            assert_eq!(
                label_half(LayoutDirection::Rtl, toggle, Alignment::StartCenter),
                "right",
                "a StartCenter label must sit at the right edge in a right-to-left window (toggle={toggle})"
            );
            assert_eq!(
                label_half(LayoutDirection::Rtl, toggle, Alignment::EndCenter),
                "left",
                "an EndCenter label must sit at the left edge in a right-to-left window (toggle={toggle})"
            );
        }
    });
}

#[test]
fn start_aligned_stack_child_sits_at_the_reading_start() {
    on_main(|| {
        let half = |dir| {
            let (rt, _) = painted(dir, || {
                Box::new(
                    stack()
                        .align(Alignment::StartTop)
                        .child(container().width(120.0).height(40.0))
                        .width(VIEW.width)
                        .height(VIEW.height),
                )
            });
            let (_, outer) = bounds_of(&rt, "Stack");
            let (_, child) = bounds_of(&rt, "Container");
            if child.origin.x + child.size.width / 2.0 < outer.origin.x + outer.size.width / 2.0 {
                "left"
            } else {
                "right"
            }
        };
        assert_eq!(half(LayoutDirection::Ltr), "left", "control: left-to-right");
        assert_eq!(
            half(LayoutDirection::Rtl),
            "right",
            "a StartTop stack child must sit at the right edge in a right-to-left window"
        );
    });
}

#[test]
fn start_aligned_image_sits_at_the_reading_start() {
    on_main(|| {
        let half = |dir| {
            let (rt, p) = painted(dir, || {
                Box::new(
                    column().align(AlignItems::Start).child(
                        ImageWidget::new(ImageSource::Bytes(std::sync::Arc::from(PNG)))
                            .fit(ImageFit::Contain)
                            .alignment(Alignment::StartCenter)
                            .width(300.0)
                            .height(100.0),
                    ),
                )
            });
            let (_, outer) = bounds_of(&rt, "Image");
            assert_eq!(p.image_rects.len(), 1, "the bitmap was painted once");
            let image = p.image_rects[0];
            assert!(
                image.size.width < outer.size.width - 1.0,
                "control: the fit leaves horizontal slack"
            );
            if image.origin.x + image.size.width / 2.0 < outer.origin.x + outer.size.width / 2.0 {
                "left"
            } else {
                "right"
            }
        };
        assert_eq!(half(LayoutDirection::Ltr), "left", "control: left-to-right");
        assert_eq!(
            half(LayoutDirection::Rtl),
            "right",
            "a StartCenter image must sit at the right edge in a right-to-left window"
        );
    });
}
