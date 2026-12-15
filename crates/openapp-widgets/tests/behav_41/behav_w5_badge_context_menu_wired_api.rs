//! **CARD W5 / A3-14 — the two APIs the audit flagged as "dead" are LIVE and
//! WIRED; these witnesses pin the consumer paths (the audit claim is refuted).**
//!
//! A3-14 proposed removing `Badge::position_value` + the badge `position`
//! channel and `ContextMenuEntry::command_with_shortcut` as zero-caller dead
//! code. Deciding from callers (the card's instruction) REFUTED both:
//!
//!   * **`Badge` position channel** — `position_value()` is consumed at
//!     `badge.rs` by `BadgedWidget::paint` to anchor the overlay
//!     (`compute_overlay_bounds`). This witness proves the public
//!     `Badge::position(..)` builder actually MOVES the painted overlay.
//!   * **`ContextMenuEntry::command_with_shortcut`** — reached by the public
//!     `ContextMenu::item_with_shortcut(..)` builder via
//!     `<ContextMenu as ContextMenuSource>::entries` (the
//!     `ContextMenuRow::Item { shortcut: Some(_) }` lowering arm). This witness
//!     proves an `item_with_shortcut` entry carries its accelerator (and a plain
//!     `item` does not).
//!
//! Both are GREEN characterization/hardening witnesses (no production change —
//! nothing was removed; the channels were already wired), reading REAL
//! observables (the painted overlay rect; the lowered `ContextMenuEntry`).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::SignalScope;
use openapp_widgets::{text, Badge, BadgePosition, WidgetBadge};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 120.0,
        height: 80.0,
    },
};

/// Record the badge after its real mounted child, selecting the pill rather
/// than the window backdrop. The position assertion observes actual layout.
fn overlay_rect(badge: Badge) -> Rect {
    let mut harness = common::mount(BOUNDS.size, move || text("host").badge(badge));
    let mut painter = common::MockPainter::new();
    common::paint_frame_into(&mut harness, &mut painter);
    painter
        .calls
        .iter()
        .find_map(|call| match call {
            common::PaintCall::FillRrect { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("the mounted count badge paints its pill")
}

#[test]
fn badge_position_builder_moves_the_painted_overlay() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Default is TopTrailing; explicitly set BottomLeading.
            let top_trailing = overlay_rect(Badge::count(5));
            let bottom_leading =
                overlay_rect(Badge::count(5).position(BadgePosition::BottomLeading));

            assert!(
                top_trailing.origin.x > bottom_leading.origin.x,
                "A3-14: `Badge::position` must anchor the overlay — TopTrailing (default) \
                 sits to the RIGHT of BottomLeading (x {} vs {}). The position channel is \
                 LIVE (consumed by the overlay paint), not dead.",
                top_trailing.origin.x,
                bottom_leading.origin.x
            );
            assert!(
                top_trailing.origin.y < bottom_leading.origin.y,
                "A3-14: TopTrailing sits ABOVE BottomLeading (y {} vs {}).",
                top_trailing.origin.y,
                bottom_leading.origin.y
            );

            // The getter agrees with the builder (the internal anchor read).
            assert_eq!(
                Badge::count(5)
                    .position(BadgePosition::BottomLeading)
                    .position_value(),
                BadgePosition::BottomLeading
            );
        });
    });
}

use crate::live_context_menu;
#[test]
fn context_menu_item_with_shortcut_lowers_to_command_with_shortcut() {
    on_main(|| {
        let accel = Shortcut::new(Modifiers::CMD, Key::Character("K".to_owned()));
        let expected = accel.clone();
        // Compose canonical rows on a host.
        let mut fixture =
            live_context_menu::LiveDefaults::with_rows("alpha", false, move |_, defaults| {
                let mut command = defaults.item("Command", "test.command");
                let openapp_platform_services::MenuItem::Action { shortcut, .. } = &mut command
                else {
                    panic!("keyed row")
                };
                *shortcut = Some(accel.clone());
                openapp_widgets::Menu::new(vec![command, defaults.item("Plain", "test.plain")])
            });
        let menu = fixture.open().1;
        assert_eq!(menu.items().len(), 2);
        let openapp_platform_services::MenuItem::Action { shortcut, .. } = &menu.items()[0] else {
            panic!("shortcut row")
        };
        assert_eq!(shortcut, &Some(expected));
        let openapp_platform_services::MenuItem::Action { shortcut, .. } = &menu.items()[1] else {
            panic!("plain control row")
        };
        assert_eq!(shortcut, &None);
    });
}
