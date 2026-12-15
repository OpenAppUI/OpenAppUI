//! **G63 witness — a `MenuItem::Command` row publishes a reactive checked
//! tri-state through the action registry.**
//!
//! Mirrors the consumer acceptance
//! `CoWriterOA/tests/menu_polish_shipgate.rs::format_menu_marks_the_active_line_spacing`:
//! every in-header picker row is a registry `MenuItem::command(id)`, so the
//! ACTIVE value's row must announce `checked = Some(AxToggle::On)` and an inactive
//! sibling in the same checkable group `Some(AxToggle::Off)` — not the flat `None`
//! the pre-G63 Command arm published unconditionally
//! (`menu_widget.rs::MenuRow::accessibility`, the `Command` arm).
//!
//! A Command whose action carries NO `checked_when` still reads `None` (an
//! uncheckable row), so ordinary command rows are unaffected.
//!
//! Band-aid-immune: reads the openapp `AxState.checked` the live `MenuRow`
//! publishes (the tri-state the HeadlessHarness surfaces as
//! `node.state.checked`), not a paint glyph.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::{register_action, ActionDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Popup, Runtime, Widget};

struct InertRoot;
impl openapp_widget::Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 640.0,
            height: 480.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

/// Read the published `checked` tri-state of the Nth row of a menu built from
/// `items`.
fn row_checked(items: Vec<MenuItem>, row_index: usize) -> Option<openapp_widget::AxToggle> {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9401).unwrap()));
    let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
    rt.set_root(root);
    let popup: Popup = Popup::new(openapp_widgets::Menu::new(items));
    let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    let mut painter = MockPainter::new();
    rt.tick(
        &[],
        Size {
            width: 640.0,
            height: 480.0,
        },
        &mut painter as &mut dyn Painter,
    );

    let menu_id = {
        let arena = rt.arena();
        let popup_id = rt.popup_stack_topmost_id().unwrap().widget_id();
        let p = arena.get(popup_id).unwrap();
        let mut kids = Vec::new();
        Widget::children(p, &mut kids);
        *kids.first().unwrap()
    };
    // Card `w6-05b1` RE-POINT (not a weakening): the row is the Menu's
    // accessibility ITEM at `row_index`.
    let node = rt
        .arena()
        .get(menu_id)
        .unwrap()
        .accessibility_items()
        .expect("a Menu publishes its rows as items")
        .items
        .into_iter()
        .find(|item| item.position == row_index)
        .expect("row publishes")
        .node;
    node.state.checked
}

#[test]
fn command_row_publishes_reactive_checked_tristate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::commands::actions"])
                    .expect("reset after fixture teardown")
            };
            let active = Signal::new(true);
            let other = Signal::new(false);
            register_action(ActionDef::new("ls.1_1", "1.1 (default)").checked_when(active.clone()));
            register_action(ActionDef::new("ls.2_0", "Double").checked_when(other.clone()));
            // A plain command with no checked_when — must stay uncheckable.
            register_action(ActionDef::new("edit.selall", "Select All"));

            // The ACTIVE row announces Some(AxToggle::On).
            assert_eq!(
                row_checked(vec![MenuItem::command("ls.1_1")], 0),
                Some(openapp_widget::AxToggle::On),
                "the active line-spacing Command row publishes checked=Some(AxToggle::On)"
            );
            // An INACTIVE row in the checkable group announces Some(AxToggle::Off),
            // not None — an AT reads the group as a set of choices.
            assert_eq!(
                row_checked(vec![MenuItem::command("ls.2_0")], 0),
                Some(openapp_widget::AxToggle::Off),
                "an inactive checkable Command row publishes checked=Some(AxToggle::Off)"
            );
            // A Command with no checked_when stays uncheckable (None).
            assert_eq!(
                row_checked(vec![MenuItem::command("edit.selall")], 0),
                None,
                "a Command with no checked_when publishes checked=None (uncheckable)"
            );
            // An unresolved id also publishes None.
            assert_eq!(
                row_checked(vec![MenuItem::command("no.such.id")], 0),
                None,
                "an unresolved Command id publishes checked=None"
            );

            // Reactive flip: toggling the signal moves the tri-state.
            active.set(false);
            assert_eq!(
                row_checked(vec![MenuItem::command("ls.1_1")], 0),
                Some(openapp_widget::AxToggle::Off),
                "flipping checked_when re-publishes the Command row's tri-state"
            );

            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::commands::actions"])
                    .expect("reset after fixture teardown")
            };
        });
    });
}
