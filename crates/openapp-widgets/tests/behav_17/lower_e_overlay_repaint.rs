//! L26 reproduction: modal descendant of a genuinely scrolled viewport.
use crate::common;
use openapp_geo::{Point, Size};
use openapp_signals::Signal;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, ScrollController, Sizable, Widget};
use openapp_widgets::{column, container, scroll_area, ModalDialog};
struct Ink(Signal<bool>);
impl Renderable for Ink {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let color = if self.0.get() { 0x00ff00ff } else { 0xff0000ff };
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::from_rgba_u32(color)),
        );
    }
}
impl Widget for Ink {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 80.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(100.0))
            .with_height(openapp_style::Dimension::Px(80.0))
    }
    fn type_name(&self) -> &'static str {
        "L26Ink"
    }
}
#[test]
fn scrolled_modal_child_repaints() {
    common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let changed = Signal::new(false);
        let visible = Signal::new(false);
        let controller = ScrollController::new();
        let control = controller.clone();
        let child_changed = changed.clone();
        let child_visible = visible.clone();
        let mut h = common::mount(
            Size {
                width: 400.0,
                height: 300.0,
            },
            move || {
                scroll_area(
                    column()
                        .child(container().height(1000.0))
                        .child(ModalDialog::new(child_visible, Ink(child_changed)))
                        .child(container().height(1000.0)),
                )
                .with_controller(control)
                .height(300.0)
            },
        );
        controller.scroll_to(openapp_geo::space::Point::new(0.0, 500.0));
        h.tick_until_idle();
        assert_eq!(
            controller.offset_signal().peek().y,
            500.0,
            "real scroll precondition"
        );
        visible.set(true);
        h.tick_until_idle();
        let before = h.snapshot();
        assert!(
            before.rgba().chunks_exact(4).any(|p| p == [255, 0, 0, 255]),
            "modal child painted red"
        );
        changed.set(true);
        h.tick();
        let after = h.snapshot();
        let dump = common::dump(&mut h, "lower-e-l26-repaint").expect("frame dump");
        eprintln!("L26 frame dump: {}", dump.directory.display());
        assert!(
            after.rgba().chunks_exact(4).any(|p| p == [0, 255, 0, 255]),
            "changed modal child must paint green on its change frame"
        );
        assert!(
            !after.rgba().chunks_exact(4).any(|p| p == [255, 0, 0, 255]),
            "old red pixels must be replaced"
        );
    });
}

fn overlay_order_case(outside: bool) {
    common::on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let popup_open = Signal::new(true);
        let dialog_open = Signal::new(false);
        let popup = popup_open.clone();
        let mut h = common::mount(
            Size {
                width: 400.0,
                height: 300.0,
            },
            move || {
                column().child(
                    openapp_widget::popup_when(popup, || container().width(70.0).height(50.0))
                        .anchor(openapp_widget::PopupAnchor::AtPoint(Point::new(10.0, 10.0))),
                )
            },
        );
        h.tick_until_idle();
        assert!(popup_open.peek());
        dialog_open.set(true);
        // Low-level push_dialog permits the audited interleaving. The higher
        // level modal mount deliberately supersedes base popups; keep that rule.
        let window = h.window_id();
        let rt = h.app().runtime(window).unwrap();
        let root = rt.root().unwrap();
        let close = dialog_open.clone();
        let dialog = rt.push_dialog(
            root,
            openapp_widget::OverlayDismissPolicy::default(),
            Some(openapp_geo::Rect::new(100.0, 100.0, 100.0, 80.0)),
            Box::new(move || close.set(false)),
        );
        if outside {
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(0.0, 0.0),
                    button: openapp_platform::MouseButton::Left,
                    modifiers: openapp_platform::Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        } else {
            common::key_down(&mut h, openapp_platform::Key::Escape);
        }
        assert!(
            !dialog_open.peek(),
            "last-opened dialog owns dismissal input"
        );
        assert!(popup_open.peek(), "popup underneath stays open");
        h.app().runtime(window).unwrap().pop_dialog(dialog);
        h.tick_until_idle();
        common::key_down(&mut h, openapp_platform::Key::Escape);
        assert!(!popup_open.peek(), "next Escape closes the remaining popup");
    });
}

#[test]
fn escape_closes_dialog_opened_above_popup() {
    overlay_order_case(false)
}
#[test]
fn outside_click_closes_dialog_opened_above_popup() {
    overlay_order_case(true)
}
