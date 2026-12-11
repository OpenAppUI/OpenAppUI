//! **Card G92 (GAPS G92) — a SIDE-OPENING actionable row publishes the SAME
//! `expanded` disclosure semantics a `Submenu` row does.**
//!
//! RED at HEAD → GREEN with this card.
//!
//! A side-opening row cascades an app-owned peer surface, so to an AT client
//! it is a disclosure — exactly like a framework `Submenu` trigger. The
//! framework does not own the peer popup, so it publishes the COLLAPSED
//! disclosure state (`expanded == Some(false)`); the point is that it is
//! `Some(_)` (an expandable node VoiceOver announces as such) and NOT `None`
//! (which reads as "not expandable" and hides the cascade). A plain row
//! stays `None`.
//!
//! # The witnesses (band-aid-immune, through the AX publish path)
//!
//! - a side-opening `Command` row's node carries `expanded == Some(_)`;
//! - a side-opening `Action` row's node carries `expanded == Some(_)`;
//! - a real `Submenu` control row carries `expanded == Some(_)` (the shape
//!   the side-opening rows must MATCH);
//! - a PLAIN `Command` / `Action` row carries `expanded == None` (the flag
//!   gates the disclosure state, it is not published for every row).
//!
//! # AP#18 revert
//!
//! Revert the AX `expanded` arms in `menu_widget.rs`'s `MenuRow::accessibility`
//! (`side_opening.then_some(false)` back to `None`) → the side-opening rows
//! publish `None` → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::{register_action, ActionDef, MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::{Popup, Runtime, Widget, WidgetId};
use openapp_widgets::Menu;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

struct MenuAxHarness {
    rt: Runtime,
}

impl MenuAxHarness {
    fn new(seed: u64, items: Vec<MenuItem>) -> Self {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
        let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
        rt.set_root(root);
        let popup: Popup = Popup::new(Menu::new(items))
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
        let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        let mut h = Self { rt };
        h.frame();
        h
    }

    fn frame(&mut self) {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
    }

    fn menu_id(&self) -> WidgetId {
        let popup_id = self
            .rt
            .popup_stack_topmost_id()
            .expect("a topmost popup is mounted")
            .widget_id();
        let arena_ref = self.rt.arena();
        let popup = arena_ref.get(popup_id).expect("topmost popup in arena");
        let mut kids: Vec<WidgetId> = Vec::new();
        Widget::children(popup, &mut kids);
        *kids
            .first()
            .expect("mounted popup has a drained content child")
    }

    // Card `w6-05b1` RE-POINT (not a weakening): a Menu's rows are its
    // accessibility ITEMS (the retired `MenuRow` arena children published the
    // same nodes); a row is named by its position.
    fn items(&self) -> Vec<openapp_a11y::AxItem> {
        let arena_ref = self.rt.arena();
        let menu = arena_ref.get(self.menu_id()).expect("menu in arena");
        menu.accessibility_items()
            .expect("a Menu publishes its rows as items")
            .items
    }

    fn row_ids(&self) -> Vec<usize> {
        self.items().iter().map(|item| item.position).collect()
    }

    fn expanded_of(&self, row: usize) -> Option<bool> {
        self.items()
            .into_iter()
            .find(|item| item.position == row)
            .expect("a menu row publishes an item")
            .node
            .state
            .expanded
    }
}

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
        Some(openapp_widget::IntrinsicSize::new(VIEWPORT))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

// SEAM-TEST-TAXONOMY: cell=G92×A11Y-MENU; kind=ship-gate; mechanism=a side-opening Command/Action row publishes expanded==Some(_) (the same disclosure state a Submenu row does), a plain row publishes None. AP#18: revert the `side_opening.then_some(false)` AX arms → side-opening rows publish None → RED.
#[test]
fn side_opening_rows_publish_the_same_disclosure_state_as_a_submenu() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_platform_services::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_platform_services::commands::actions"]).expect("reset after fixture teardown") };
            register_action(ActionDef::new("g92.table", "Table size"));
            register_action(ActionDef::new("g92.image", "Image"));

            // Rows, in order:
            //   0 side-opening Command (the consumer's Insert ▸ Table shape)
            //   1 plain Command (negative control)
            //   2 side-opening Action (the example's shape)
            //   3 plain Action (negative control)
            //   4 real Submenu (the disclosure shape rows 0/2 must MATCH)
            let h = MenuAxHarness::new(
                9201,
                vec![
                    MenuItem::command("g92.table").side_opening(),
                    MenuItem::command("g92.image"),
                    MenuItem::item("Table size", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g92_side_opening_ax_disclosure.rs:156", openapp_signals::Event::new()).side_opening(),
                    MenuItem::item("Bold", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g92_side_opening_ax_disclosure.rs:157", openapp_signals::Event::new()),
                    MenuItem::submenu(MenuDef::new(
                        "Page Size",
                        vec![MenuItem::item("Letter", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g92_side_opening_ax_disclosure.rs:160", openapp_signals::Event::new())],
                    )),
                ],
            );
            let rows = h.row_ids();
            assert_eq!(rows.len(), 5, "all five rows publish item nodes");

            let submenu_disclosure = h.expanded_of(rows[4]);
            assert!(
                submenu_disclosure.is_some(),
                "a real Submenu row must publish an `expanded` disclosure \
                 state (the control); got {submenu_disclosure:?}"
            );

            assert_eq!(
                h.expanded_of(rows[0]),
                submenu_disclosure,
                "the side-opening Command row must publish the SAME `expanded` \
                 disclosure state a closed Submenu row does — a cascade the AT \
                 announces. Got {:?} vs the Submenu's {submenu_disclosure:?}.",
                h.expanded_of(rows[0]),
            );
            assert_eq!(
                h.expanded_of(rows[2]),
                submenu_disclosure,
                "the side-opening Action row must publish the SAME `expanded` \
                 disclosure state a closed Submenu row does. Got {:?}.",
                h.expanded_of(rows[2]),
            );

            assert_eq!(
                h.expanded_of(rows[1]),
                None,
                "a PLAIN command row must publish `expanded == None` (not \
                 expandable) — the flag gates the disclosure state."
            );
            assert_eq!(
                h.expanded_of(rows[3]),
                None,
                "a PLAIN action row must publish `expanded == None`."
            );
        });
    });
}
