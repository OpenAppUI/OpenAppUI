//! **SegmentedControl declared `.width()` — hit-test safety pin.**
//!
//! Regression pin for a CoWriter-port finding (observed against main
//! ~1b4520a95, no longer reproducible after the sizing-SSOT wave): a
//! SegmentedControl with a DECLARED `.width()` (an `IntrinsicLeaf` taffy
//! contribution whose declared width undercuts its intrinsic) developed a
//! dead hit stripe spanning the control's x-range at FULL window height,
//! swallowing every click on widgets below it (click-to-focus on the editor
//! under the toolbar went dead). `.max_width()` on the same control showed
//! no artifact — the consumer's shipped workaround.
//!
//! These arms mirror the consumer's toolbar structure (fixed-height header
//! container > percent-width column > stretch row > center-aligned controls
//! row holding the control, declared width FAR below the intrinsic) and pin:
//!
//! 1. a click INSIDE the control's x-band but BELOW the header reaches and
//!    focuses the widget underneath — for `.width()`, `.max_width()`, AND
//!    the consumer-exact icon-only + `.style()`/`.indicator_style()` shape;
//! 2. positive control: a click ON the control still selects a segment (the
//!    control is live, not hit-dead).
//!
//! If the stripe class ever regresses, the `declared_width` arms go RED
//! while the `max_width` arm stays green — the same split the consumer
//! observed.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{Insets, Point, Size};
use openapp_paint::Color;
use openapp_paint::Paint;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable};
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, row, segmented_control, spacer, text_field};

const SIZE: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// A solid near-full-bleed white rect — the icon-only consumer shape.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

/// Which sizing declaration the control under test carries.
#[derive(Clone, Copy)]
enum Arm {
    /// `.width(84)` — the declared width that produced the stripe.
    DeclaredWidth,
    /// `.max_width(84)` — the consumer workaround; the always-green control
    /// arm of the split.
    MaxWidth,
    /// `.width(84)` + icon-only segments + `.style()`/`.indicator_style()` —
    /// the consumer-exact toolbar shape.
    DeclaredWidthIconStyled,
}

/// Build the consumer-shaped tree, click below the header inside the
/// control's x-band, and assert the field underneath takes focus. Returns
/// the control's bound selection signal for the positive-control arm.
fn run_arm(arm: Arm) {
    on_main(move || {
        install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let handle = builder.handle();
        let sel: Signal<u8> = Signal::new(0);
        let sel_probe = sel.clone();

        let root = move || {
            let ctl = match arm {
                Arm::DeclaredWidth => segmented_control(sel.clone())
                    .segment(0u8, "L")
                    .segment(1u8, "C")
                    .segment(2u8, "R")
                    .width(84.0),
                Arm::MaxWidth => segmented_control(sel.clone())
                    .segment(0u8, "L")
                    .segment(1u8, "C")
                    .segment(2u8, "R")
                    .max_width(84.0),
                Arm::DeclaredWidthIconStyled => {
                    let icon = || {
                        openapp_paint::Icon::template(SOLID_RECT_SVG).expect("parse solid-rect SVG")
                    };
                    segmented_control(sel.clone())
                        .segment_icon_only(0u8, icon(), "Left")
                        .segment_icon_only(1u8, icon(), "Center")
                        .segment_icon_only(2u8, icon(), "Right")
                        .style(Style::default().with_background(Paint::TRANSPARENT))
                        .selected_style(
                            Style::default()
                                .with_background(Color::from_rgba_u32(0x0000_004D))
                                .with_corner_radius(4.0),
                        )
                        .width(84.0)
                }
            };

            let field = builder.build();

            let controls = row()
                .gap(12.0)
                .align(openapp_layout::AlignItems::Center)
                .child(ctl)
                .child(spacer())
                .flex_grow(1.0);

            let header = container()
                .height(64.0)
                .padding(Insets {
                    top: 6.0,
                    right: 20.0,
                    bottom: 8.0,
                    left: 40.0,
                })
                .body(
                    column()
                        .width(openapp_widget::Dimension::Percent(1.0))
                        .gap(4.0)
                        .child(
                            row()
                                .child(controls)
                                .align_self(openapp_widget::SelfAlign::Stretch)
                                .width(openapp_widget::Dimension::Percent(1.0))
                                .height(36.0),
                        ),
                );

            WidgetApp::root(column().child(header).child(field))
        };
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let bounds = harness
            .widget_bounds(field_id)
            .expect("field laid out after warmup");

        // 1. THE STRIPE PIN — click INSIDE the control's x-band (the control
        // sits at x=40..124: header padding.left=40 + declared width 84) but
        // on the FIELD's y-band below the header. A dead stripe swallows
        // exactly this click.
        let below = Point::new(60.0, bounds.origin.y + bounds.size.height * 0.5);
        harness.click_at(below);
        assert_eq!(
            harness.focused_widget(),
            Some(field_id),
            "clicking the field below the header, inside the control's \
             x-band, must focus the field — a full-height dead hit stripe \
             under the declared-width control swallows it"
        );

        // 2. POSITIVE CONTROL — the control itself is live: a click on its
        // LAST segment's band (5/6 across the control's laid-out box, at its
        // vertical middle) selects segment 2 through the production pointer
        // path.
        //
        // w3-34: the control's floor (80 per segment) is its minimum, so a
        // declared `.width(84)` — and a `.max_width(84)`: a minimum beats a
        // maximum (CSS) — lays it out at its floor, not at 84; the click aims
        // at the box it has. The pin's class (no dead stripe below the
        // control) is unchanged.
        assert_eq!(sel_probe.peek(), 0u8, "precondition: segment 0 selected");
        let control = {
            let rt = harness
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .expect("MAIN runtime");
            let id = *rt
                .find(openapp_platform::query::Query::type_name(
                    "SegmentedControl",
                ))
                .first()
                .expect("the control is mounted");
            harness.widget_bounds(id).expect("the control is laid out")
        };
        let on_control = Point::new(
            control.origin.x + control.size.width * 5.0 / 6.0,
            control.origin.y + control.size.height * 0.5,
        );
        harness.click_at(on_control);
        harness.tick();
        assert_eq!(
            sel_probe.peek(),
            2u8,
            "a click on the control's own band still selects the hit segment \
             (the control is live, not hit-dead)"
        );
    });
}

#[test]
fn declared_width_control_does_not_swallow_clicks_below() {
    run_arm(Arm::DeclaredWidth);
}

#[test]
fn max_width_control_does_not_swallow_clicks_below() {
    run_arm(Arm::MaxWidth);
}

#[test]
fn consumer_exact_icon_styled_declared_width_is_hit_safe() {
    run_arm(Arm::DeclaredWidthIconStyled);
}
