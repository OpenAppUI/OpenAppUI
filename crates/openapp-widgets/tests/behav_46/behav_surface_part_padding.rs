//! ===========================================================================
//! **A `SurfaceStyle` part honours the `padding` it offers.**
//! ===========================================================================
//!
//! w3-01 item 3. `SurfaceStyle` offers `.padding(..)` and
//! `SurfaceStyle::resolve_padding` implements it, but the shared part plumbing
//! (`SurfaceChrome::new`) PANICKED when a caller set it — from ~17 public
//! `*_style(SurfaceStyle)` builders, so `Dialog::card_style(SurfaceStyle::new()
//! .padding(..))` aborted the process on a legal value of a public type.
//!
//! The arm sets the padding on a `Dialog`'s card part and pins that the
//! content box MOVES by it (the field is honoured, not merely tolerated):
//! the child's painted rect insets by the padding delta.
//!
//! RED before the card: the process panics while BUILDING the dialog.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Insets, Size};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Paint};
use openapp_signals::SignalScope;
use openapp_widget::{Sizable, Styled, SurfaceStyle, WidgetApp};
use openapp_widgets::{container, dialog};

use crate::common::on_main;

/// The child's fill — a colour nothing else in the dialog paints.
const CHILD: Color = Color::rgb(0x12, 0x9A, 0x34);

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 320.0,
        height: 200.0,
    },
};

/// The origin of the child's fill inside a dialog whose card part carries
/// `padding`.
fn child_origin(padding: Option<f32>) -> Option<Point> {
    let mut part = SurfaceStyle::new();
    if let Some(p) = padding {
        part = part.padding(Insets::uniform(p));
    }
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            dialog(container().background(Paint::Solid(CHILD)))
                .card_style(part)
                .width(BOUNDS.size.width)
                .height(BOUNDS.size.height),
        )
    });
    let mut harness = common::MountSpec::new(BOUNDS.size).unpainted().install(app);
    harness.tick_until_idle();
    let mut mock = common::MockPainter::new();
    common::paint_frame_into(&mut harness, &mut mock);
    mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. }
            if matches!(paint, Paint::Solid(c) if *c == CHILD) =>
        {
            Some(rect.origin)
        }
        _ => None,
    })
}

#[test]
fn a_card_part_padding_moves_the_dialog_content_box() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let stock = child_origin(None).expect("the dialog paints its child's fill");
            let padded = child_origin(Some(40.0))
                .expect("a dialog whose card part sets `padding` paints its child's fill");
            assert!(
                padded.x > stock.x + 1.0 && padded.y > stock.y + 1.0,
                "a `SurfaceStyle::padding` on the card part must MOVE the \
                 content box: stock child at {stock:?}, padded child at \
                 {padded:?}. The part type offers the field and its resolver \
                 implements it (w3-01 item 3)."
            );
        });
    });
}

#[test]
fn asymmetric_card_padding_updates_titled_and_untitled_live_children() {
    on_main(|| {
        use openapp_signals::Signal;
        use openapp_style::SpacingInsets;
        for titled in [false, true] {
            let padding = Signal::new(SpacingInsets::from(Insets {
                left: 20.0,
                right: 30.0,
                top: 10.0,
                bottom: 15.0,
            }));
            let source = padding.clone();
            let app = WidgetApp::new_once(move || {
                let card = dialog(container().background(Paint::Solid(CHILD)))
                    .card_style(SurfaceStyle::new().padding(source))
                    .width(BOUNDS.size.width)
                    .height(BOUNDS.size.height);
                WidgetApp::root(if titled { card.title("Title") } else { card })
            });
            let mut h = common::MountSpec::new(BOUNDS.size).unpainted().install(app);
            h.tick_until_idle();
            let record = |h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>| {
                let mut mock = common::MockPainter::new();
                common::paint_frame_into(h, &mut mock);
                mock.calls
                    .iter()
                    .find_map(|call| match call {
                        PaintCall::FillRect { rect, paint }
                        | PaintCall::FillRrect { rect, paint, .. }
                            if matches!(paint, Paint::Solid(c) if *c == CHILD) =>
                        {
                            Some(*rect)
                        }
                        _ => None,
                    })
                    .expect("registered content must paint")
            };
            let before = record(&mut h);
            padding.set(SpacingInsets::from(Insets {
                left: 32.0,
                right: 34.0,
                top: 18.0,
                bottom: 20.0,
            }));
            h.tick_until_idle();
            let after = record(&mut h);
            assert_eq!(after.origin.x, before.origin.x + 12.0);
            assert_eq!(after.origin.y, before.origin.y + 8.0);
            assert_eq!(after.size.width, before.size.width - 16.0);
            assert_eq!(after.size.height, before.size.height - 13.0);
        }
    });
}

#[test]
fn card_overflow_mapping_reads_the_live_part_padding_for_both_dialog_kinds() {
    on_main(|| {
        openapp_widget::build_arena::paint_build(|| {
            use openapp_signals::Signal;
            use openapp_style::SpacingInsets;
            use openapp_widget::Widget;
            let padding = Signal::new(SpacingInsets::from(Insets::ZERO));
            let d = dialog(container()).card_style(SurfaceStyle::new().padding(padding.clone()));
            let m = openapp_widgets::modal_dialog(Signal::new(true), container())
                .card_style(SurfaceStyle::new().padding(padding.clone()));
            // These are unmounted mapping declarations at a literal box, not a
            // substitute for the mounted child-paint checks above.
            let (dm, mm) = (d.mapping(), m.mapping());
            for value in [
                Insets::ZERO,
                Insets {
                    left: 1000.0,
                    right: 800.0,
                    top: 600.0,
                    bottom: 400.0,
                },
                Insets::ZERO,
            ] {
                padding.set(SpacingInsets::from(value));
                let insets = openapp_geo::BoxInsets::new(Insets::ZERO, value);
                let plain = dm.resolve(openapp_geo::LayoutDirection::Ltr, BOUNDS);
                let modal = mm.resolve(openapp_geo::LayoutDirection::Ltr, BOUNDS);
                assert_eq!(
                    plain.clip,
                    openapp_widget::box_overflow_clip(BOUNDS, insets)
                );
                // A modal's content is always clipped: to the content box when the part padding
                // does not fit the card, to the card otherwise.
                let card = modal.surface.expect("modal card surface");
                assert_eq!(
                    modal.clip,
                    openapp_widget::box_overflow_clip(card, insets)
                        .or(Some(openapp_widget::ChildClip::square(card)))
                );
                assert!(modal.visible && !modal.skip);
            }
        })
    });
}
