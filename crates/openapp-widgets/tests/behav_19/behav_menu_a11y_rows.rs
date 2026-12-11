//! **Menu a11y recomposition — rows as arena AX children.**
//!
//! The in-canvas [`Menu`] historically painted its rows as raw glyphs and
//! hit-tested by rect: zero `accessibility()` impls, empty `children()`.
//! Consequence: every in-canvas menu surface (MenuBar dropdowns, MenuButton
//! bodies, context menus, submenu cascades, the correction menu) was
//! invisible to VoiceOver — the `AccessibilityNode` contract has no
//! children field, so a painted-raw widget structurally CANNOT expose
//! per-row nodes; the publish walk derives AX topology from
//! `Widget::children()` alone.
//!
//! These witnesses pin the owner-blessed recomposition (2026-07-15):
//!
//! 1. Rows become lightweight paint+AX arena children publishing
//!    `AxRole::MenuItem` (name = label, enabled in state); the `Menu`
//!    itself publishes `AxRole::Menu`; separators publish
//!    `AxRole::Separator`. The publish walk parents them automatically.
//! 2. The parent `Menu` KEEPS owning interaction (hover, arrow nav,
//!    Enter, accelerators, cascade) — rows are NOT focusable Buttons.
//! 3. The highlighted row is reflected into its AX state (`selected`),
//!    and a submenu trigger reflects its open child (`expanded`), so
//!    VoiceOver tracks arrow-key navigation live.
//! 4. AT activation: an AccessKit `Action::Click` targeting a row's
//!    published NodeId fires the row's action through the same one-shot
//!    path pointer clicks use (the runtime tick step-1a drain
//!    synthesizes a positional press at the row's committed bounds
//!    centre — which is exactly why per-row committed bounds are
//!    load-bearing).
//!
//! Submenus stay DETACHED popups on the runtime stack (the D4 BINDING
//! route) — rows-as-children is a different axis and does not descend
//! into child menus.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_platform_services::{MenuDef, MenuItem, MenuRole};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{Popup, Runtime, Widget, WidgetId};
use openapp_widgets::Menu;

/// v0.1 fixed per-item row height (mirrors the private
/// `MENU_ITEM_ROW_HEIGHT = 24.0` in `menu_widget.rs`).
/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
/// GAPS G83 — the panel's vertical content inset
/// (`menu_chrome::MENU_PANEL_INSET_Y`), stamped as the menu flex container's
/// padding so the COMMITTED per-row bounds (the `attach_bounds` /
/// VoiceOver input this file gates) start below it.
const PANEL_INSET_Y: f32 = 4.0;
/// v0.1 fixed menu width (the `Menu::layout` 200px NSMenu default).
const MENU_WIDTH: f32 = 200.0;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Minimal through-runtime harness (the `behav_s3_8_submenu_cascade.rs`
/// shape): a fresh `Runtime`, the root `Menu` mounted as a REAL
/// `Popup<Menu>` on the popup stack via the canonical
/// `Runtime::push_popup`, plus one full frame so the popup content drains
/// into the arena, lays out, and paints.
struct MenuAxHarness {
    rt: Runtime,
}

impl MenuAxHarness {
    fn new(seed: u64, items: Vec<MenuItem>) -> Self {
        Self::from_menu(seed, Menu::new(items))
    }

    fn from_menu(seed: u64, menu: Menu) -> Self {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
        let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
        rt.set_root(root);
        let popup: Popup = Popup::new(menu)
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
        let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        let mut h = Self { rt };
        h.frame();
        h
    }

    /// One full frame (empty event batch): tick → reconciles → layout →
    /// paint. Paint resolves popup anchors and commits popup bounds.
    fn frame(&mut self) {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
    }

    /// The TOPMOST popup's drained `Menu` content arena id.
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
    // accessibility ITEMS (`Menu::accessibility_items` through
    // `items::ax_item`) — the retired `MenuRow` arena children published the
    // same nodes. A row is named by its position; its node is the item's, its
    // frame the published item frame.

    /// The Menu's rows, in declaration order (their positions).
    fn row_ids(&self) -> Vec<usize> {
        (0..self.items().len()).collect()
    }

    /// The Menu's published items.
    fn items(&self) -> Vec<openapp_a11y::AxItem> {
        let arena_ref = self.rt.arena();
        let menu = arena_ref.get(self.menu_id()).expect("menu in arena");
        menu.accessibility_items()
            .expect("a Menu publishes its rows as items")
            .items
    }

    /// Row `row`'s live `AccessibilityNode` (what the publish path stamps
    /// onto the item node).
    fn row_node(&self, row: usize) -> Option<openapp_widget::AccessibilityNode> {
        self.items()
            .into_iter()
            .find(|item| item.position == row)
            .map(|item| item.node)
    }

    /// Row `row`'s published frame (window-local, logical px — the frame the
    /// AT reads and its press targets).
    fn row_bounds(
        &self,
        row: usize,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        let menu = self.bounds_of(self.menu_id())?;
        let item = self.items().into_iter().find(|item| item.position == row)?;
        let [x, y, w, h] = item.rect?;
        Some(openapp_geo::space::Rect::new(
            menu.origin.x + x,
            menu.origin.y + y,
            w,
            h,
        ))
    }

    /// The published item NodeId of row `row` (the engine's `(menu, key)`
    /// allocation the inbound AT actions resolve back through).
    /// Row `row` of the menu `menu` (not necessarily the topmost).
    fn row_node_in(&self, menu: WidgetId, row: usize) -> Option<openapp_widget::AccessibilityNode> {
        let arena_ref = self.rt.arena();
        let menu = arena_ref.get(menu).expect("menu in arena");
        menu.accessibility_items()?
            .items
            .into_iter()
            .find(|item| item.position == row)
            .map(|item| item.node)
    }

    fn row_node_id(&self, row: usize) -> accesskit::NodeId {
        let key = openapp_widget::ax_key(&row);
        *self
            .rt
            .ax_state_for_test()
            .ax_item_nodes()
            .get(&(self.menu_id(), key))
            .expect("row item published")
    }

    /// A widget's committed window-local bounds from the runtime's
    /// hit-test map (the same map the AT `Action::Click` drain reads).
    fn bounds_of(
        &self,
        id: WidgetId,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        self.rt.bounds_for_test_support().get(id)
    }
}

/// Row `row`'s item NodeId in an already-borrowed AX state.
fn h_row_id(ax: &openapp_widget::WindowAxState, menu: WidgetId, row: usize) -> accesskit::NodeId {
    *ax.ax_item_nodes()
        .get(&(menu, openapp_widget::ax_key(&row)))
        .expect("row item published")
}

/// Inert root so the runtime has a connected tree under the popups.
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

/// y squarely inside row `idx` of the ROOT menu (painted at the viewport
/// origin — `Popup::new`'s default `Below` anchor over a zero-size
/// target at (0,0) resolves to origin (0,0)).
fn row_center_y(idx: usize) -> f32 {
    row_height() * (idx as f32) + row_height() / 2.0
}

// ─── Card A — structure + publish ────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=a mounted Popup<Menu>'s drained Menu content publishes AxRole::Menu (the container node the rows parent under)
#[test]
fn mounted_menu_publishes_menu_role_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let h = MenuAxHarness::new(
                9101,
                vec![
                    MenuItem::item("Copy", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:229", openapp_signals::Event::new()),
                    MenuItem::item("Paste", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:230", openapp_signals::Event::new()),
                ],
            );
            let arena_ref = h.rt.arena();
            let node = arena_ref
                .get(h.menu_id())
                .expect("menu content in arena")
                .accessibility()
                .expect(
                    "a mounted Menu must publish an AccessibilityNode — the \
                     AxRole::Menu container every MenuItem row parents under. \
                     None ⇒ the whole menu surface is invisible to VoiceOver.",
                );
            assert_eq!(
                node.role,
                AxRole::Menu,
                "the Menu widget's node must carry AxRole::Menu"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=Menu's rows are arena children publishing per-variant AX nodes (MenuItem name=label + disabled/checked; Separator role); children() returns them in declaration order
#[test]
fn menu_rows_are_arena_children_publishing_menuitem_nodes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let wrap = Signal::new(true);
            let items = vec![
                MenuItem::item("Copy", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:260", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::item("Redo", None, "u48.literal.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:286", {
                let __u48_callback = Rc::new(|| {});
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            }).enabled(false),
                MenuItem::disabled("Recent Files"),
                MenuItem::item("Word Wrap", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:272", openapp_signals::Event::new()).checked(wrap),
                MenuItem::submenu(MenuDef::new(
                    "Share",
                    vec![MenuItem::item("Mail", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:275", openapp_signals::Event::new())],
                )),
            ];
            let h = MenuAxHarness::new(9102, items);
            let rows = h.row_ids();
            assert_eq!(
                rows.len(),
                6,
                "every MenuItem row must be an arena child of the Menu \
                 (children() empty ⇒ the publish walk has no topology to \
                 parent per-row nodes with). Got {} children.",
                rows.len()
            );

            // Row 0 — enabled Action: MenuItem role, name = label, enabled.
            let n0 = h.row_node(rows[0]).expect("Action row publishes");
            assert_eq!(n0.role, AxRole::MenuItem);
            assert_eq!(n0.name.as_deref(), Some("Copy"));
            assert!(
                !n0.state.disabled,
                "enabled Action row must not be disabled"
            );
            assert_eq!(
                n0.state.expanded, None,
                "a plain Action row is NOT expandable — expanded must stay \
                 None (Some(_) would announce a phantom submenu)"
            );

            // Row 1 — Separator: structural Separator role (the Divider
            // precedent, P3.7.9) so AT clients can skip it by role.
            let n1 = h.row_node(rows[1]).expect("Separator row publishes");
            assert_eq!(n1.role, AxRole::Separator);

            // Row 2 — statically-disabled Action: disabled state carried.
            let n2 = h.row_node(rows[2]).expect("disabled Action row publishes");
            assert_eq!(n2.role, AxRole::MenuItem);
            assert_eq!(n2.name.as_deref(), Some("Redo"));
            assert!(
                n2.state.disabled,
                "Action {{ enabled: false }} must publish state.disabled"
            );

            // Row 3 — Disabled display label: named + disabled.
            let n3 = h.row_node(rows[3]).expect("Disabled row publishes");
            assert_eq!(n3.role, AxRole::MenuItem);
            assert_eq!(n3.name.as_deref(), Some("Recent Files"));
            assert!(n3.state.disabled);

            // Row 4 — checked Action: tri-state checked reflected.
            let n4 = h.row_node(rows[4]).expect("checked Action row publishes");
            assert_eq!(
                n4.state.checked,
                Some(openapp_widget::AxToggle::On),
                "a `.checked(signal)` Action row must reflect the live \
                 checkmark into AxState.checked"
            );

            // Row 5 — Submenu trigger: named MenuItem, expandable
            // (expanded = Some(false) while its child is closed).
            let n5 = h.row_node(rows[5]).expect("Submenu row publishes");
            assert_eq!(n5.role, AxRole::MenuItem);
            assert_eq!(n5.name.as_deref(), Some("Share"));
            assert_eq!(
                n5.state.expanded,
                Some(false),
                "a Submenu trigger row is expandable: expanded = Some(false) \
                 while its child popup is closed"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=row children get COMMITTED window-local bounds at the 24px row pitch (VoiceOver navigates by geometry; the AT Click drain presses at the committed rect centre)
#[test]
fn menu_rows_commit_row_pitch_bounds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let h = MenuAxHarness::new(
                9103,
                vec![
                    MenuItem::item("One", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:356", openapp_signals::Event::new()),
                    MenuItem::item("Two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:357", openapp_signals::Event::new()),
                    MenuItem::item("Three", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:358", openapp_signals::Event::new()),
                ],
            );
            let menu_bounds = h
                .bounds_of(h.menu_id())
                .expect("mounted menu has committed bounds");
            let rows = h.row_ids();
            assert_eq!(rows.len(), 3, "three rows published as the menu's items");
            for (i, row) in rows.iter().enumerate() {
                let rb = h.row_bounds(*row).unwrap_or_else(|| {
                    panic!(
                        "row {i} must have COMMITTED bounds — a boundless \
                         node reports NSRect::ZERO on macOS and VoiceOver \
                         cannot navigate onto it (attach_bounds contract)"
                    )
                });
                // GAPS G83 — the rows sit under the panel's vertical content
                // inset (`menu_chrome::MENU_PANEL_INSET_Y`, stamped as the
                // flex container's padding), so the FIRST row starts that far
                // below the menu's origin. The 24px pitch this pins is
                // unchanged; the band's origin moved.
                let expected_y = menu_bounds.origin.y + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + PANEL_INSET_Y + (i as f32) * row_height();
                assert!(
                    (rb.origin.y - expected_y).abs() < 0.5,
                    "row {i} y: got {}, expected {} (the row pitch under the \
                     menu origin + panel inset)",
                    rb.origin.y,
                    expected_y
                );
                assert!(
                    (rb.size.height - row_height()).abs() < 0.5,
                    "row {i} height: got {}, expected {}",
                    rb.size.height,
                    row_height()
                );
                assert!(
                    (rb.size.width - (MENU_WIDTH - 2.0 * openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH)).abs() < 0.5,
                    "row {i} width: got {}, expected the menu's {MENU_WIDTH}px \
                     (rows stretch the menu's cross axis)",
                    rb.size.width
                );
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=Runtime::publish_ax emits the Menu node parenting the MenuItem row nodes in one TreeUpdate (the wire shape an AT client consumes)
#[test]
fn menu_treeupdate_wire_parents_menuitem_rows_under_menu_node() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = MenuAxHarness::new(
                9104,
                vec![
                    MenuItem::item("Copy", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:413", openapp_signals::Event::new()),
                    MenuItem::item("Paste", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:414", openapp_signals::Event::new()),
                ],
            );
            let menu_id = h.menu_id();
            let rows = h.row_ids();
            assert_eq!(rows.len(), 2, "two rows published as the menu's items");

            // Deterministically seed the publish set (the directly-seeded
            // ax_dirty_set bootstrap idiom from
            // behav_p62_dropdown_disabled_and_keynav.rs) and drive the REAL
            // production publish path. The rows publish with their menu
            // (items, card `w6-05b1`).
            {
                let mut ax = h.rt.ax_state_for_test();
                ax.ax_dirty_set_mut().insert(menu_id);
            }
            let update = h.rt.publish_ax().into_accesskit();

            let (_, menu_node) = update
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::Menu)
                .expect(
                    "wire pin — the Menu's AxRole::Menu node must be in the \
                     emitted TreeUpdate",
                );
            let item_ids: Vec<accesskit::NodeId> = update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::MenuItem)
                .map(|(id, _)| *id)
                .collect();
            assert_eq!(
                item_ids.len(),
                2,
                "wire pin — both MenuItem row nodes must be in the TreeUpdate"
            );
            for id in &item_ids {
                assert!(
                    menu_node.children().contains(id),
                    "wire pin — the Menu node must list each MenuItem row \
                     node as its child (the children_of linkage the publish \
                     walk derives from Widget::children)"
                );
            }

            // Identity pin — the published row NodeIds are EXACTLY the
            // engine's `(menu, item key)` allocations, and each resolves back
            // to that pair. This is what makes the inbound ActionRequest
            // NodeId → row round-trip invertible: a publish that minted
            // different ids would leave a VoiceOver press silently targeting
            // nothing. Card `w6-05b1` RE-POINT: the rows are the menu's items
            // .
            let mut expected: Vec<u64> = rows.iter().map(|r| h.row_node_id(*r).0).collect();
            let mut got: Vec<u64> = item_ids.iter().map(|id| id.0).collect();
            expected.sort_unstable();
            got.sort_unstable();
            assert_eq!(
                got, expected,
                "wire pin — published MenuItem NodeIds must be the engine's \
                 (menu, item key) allocations"
            );
            {
                let ax = h.rt.ax_state_for_test();
                for r in &rows {
                    let id = h_row_id(&ax, menu_id, *r);
                    assert_eq!(
                        ax.ax_item_owner().get(&id).copied(),
                        Some((menu_id, openapp_widget::ax_key(r))),
                        "wire pin — row {r}'s node resolves back to (menu, its key)"
                    );
                }
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=Predefined rows publish the framework role label; unresolved Command rows publish the ⟨id⟩ diagnostic fallback + disabled (mirrors the paint-side rendering)
#[test]
fn predefined_and_command_rows_publish_their_rendered_labels() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let h = MenuAxHarness::new(
                9109,
                vec![
                    MenuItem::predefined(MenuRole::Copy),
                    MenuItem::command("menu-a11y-test.no.such.command"),
                ],
            );
            let rows = h.row_ids();
            assert_eq!(rows.len(), 2);

            // Predefined row — framework label, enabled MenuItem.
            let n0 = h.row_node(rows[0]).expect("Predefined row publishes");
            assert_eq!(n0.role, AxRole::MenuItem);
            assert_eq!(
                n0.name.as_deref(),
                Some(MenuRole::Copy.label().as_str()),
                "a Predefined row's accessible name must be the framework \
                 role label the row renders"
            );
            assert!(!n0.state.disabled, "Predefined rows are always enabled");

            // Unresolved Command row — the ⟨id⟩ diagnostic fallback the
            // paint path renders, published disabled (unresolved ids are
            // not activatable).
            let n1 = h.row_node(rows[1]).expect("Command row publishes");
            assert_eq!(n1.role, AxRole::MenuItem);
            assert_eq!(
                n1.name.as_deref(),
                Some("⟨menu-a11y-test.no.such.command⟩"),
                "an UNRESOLVED Command row must publish the same ⟨id⟩ \
                 diagnostic label the row renders"
            );
            assert!(
                n1.state.disabled,
                "an unresolved Command row must publish disabled (it is \
                 not activatable until the registry resolves the id)"
            );
        });
    });
}

// ─── Card B — highlight / expanded reflection ────────────────────────

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=arrow-key navigation reflects the highlighted row into AxState.selected live (VoiceOver tracks the keyboard highlight)
#[test]
fn arrow_nav_reflects_selected_ax_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = MenuAxHarness::new(
                9105,
                vec![
                    MenuItem::item("One", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:551", openapp_signals::Event::new()),
                    MenuItem::item("Two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:552", openapp_signals::Event::new()),
                    MenuItem::item("Three", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:553", openapp_signals::Event::new()),
                ],
            );
            let rows = h.row_ids();
            assert_eq!(rows.len(), 3);

            // Baseline: nothing highlighted → nothing selected.
            for (i, r) in rows.iter().enumerate() {
                let n = h.row_node(*r).expect("row publishes");
                assert!(
                    !n.state.selected,
                    "row {i} must not be selected before any Arrow key"
                );
            }

            // ArrowDown → row 0 highlighted → selected reflected.
            { let __w606_arg_0 = Key::ArrowDown; let __w606_receiver = &mut h; let key: Key = __w606_arg_0;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }.build());
};
            h.frame();
            let n0 = h.row_node(rows[0]).expect("row 0 publishes");
            assert!(
                n0.state.selected,
                "ArrowDown highlights row 0 — its AX node must reflect \
                 state.selected so VoiceOver tracks the keyboard highlight"
            );

            // ArrowDown again → highlight moves: row 1 selected, row 0 not.
            { let __w606_arg_0 = Key::ArrowDown; let __w606_receiver = &mut h; let key: Key = __w606_arg_0;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }.build());
};
            h.frame();
            let n0 = h.row_node(rows[0]).expect("row 0 publishes");
            let n1 = h.row_node(rows[1]).expect("row 1 publishes");
            assert!(
                !n0.state.selected,
                "after the highlight moves on, row 0 must drop selected"
            );
            assert!(n1.state.selected, "row 1 must reflect the moved highlight");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=arrow-nav REPUBLISHES the row through the live tick publish (PaintOnly signal edge → ax_dirty_set → incremental TreeUpdate on the adapter wire), with NO manual ax_dirty seeding
#[test]
fn arrow_nav_republishes_selected_through_the_wire() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = MenuAxHarness::new(
                9108,
                vec![
                    MenuItem::item("One", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:613", openapp_signals::Event::new()),
                    MenuItem::item("Two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:614", openapp_signals::Event::new()),
                ],
            );

            // Recording adapter: `tick` forwards every incremental publish
            // to `update_if_active`, so the recorded TreeUpdates ARE what a
            // live AT client would receive.
            let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> =
                Rc::new(RefCell::new(Vec::new()));
            let recorder = RecordingBackend {
                updates: Rc::clone(&updates),
            };
            let router = Arc::new(register_action_handler(|_req| {}));
            let handle = AdapterHandle::new(Box::new(recorder), router);
            h.rt.set_adapter_handle(handle);

            // Flush the install-frame publishes, then start clean.
            h.frame();
            updates.borrow_mut().clear();

            // ArrowDown, then ONE ordinary frame — no manual ax_dirty_set
            // seeding. The live chain under test: the row paint's
            // `highlighted.get()` PaintOnly edge → the signal-dirty drain
            // inserts the published row into ax_dirty_set → the tick's
            // incremental publish emits the row node → the adapter wire.
            { let __w606_arg_0 = Key::ArrowDown; let __w606_receiver = &mut h; let key: Key = __w606_arg_0;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }.build());
};
            h.frame();

            let recorded = updates.borrow();
            let selected_menuitem_on_wire = recorded.iter().any(|u| {
                u.nodes.iter().any(|(_, n)| {
                    n.role() == accesskit::Role::MenuItem && n.is_selected() == Some(true)
                })
            });
            assert!(
                selected_menuitem_on_wire,
                "after ArrowDown a live tick publish must carry the \
                 highlighted row's MenuItem node with selected=true to the \
                 adapter (got {} updates with {} total nodes) — if the \
                 PaintOnly→ax_dirty_set chain drops rows, VoiceOver keeps \
                 stale selection state even though direct accessibility() \
                 reads look correct",
                recorded.len(),
                recorded.iter().map(|u| u.nodes.len()).sum::<usize>()
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=opening a Submenu row's child popup reflects expanded=Some(true) on the trigger row's AX node
#[test]
fn submenu_open_reflects_expanded_on_trigger_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = MenuAxHarness::new(
                9106,
                vec![
                    MenuItem::item("One", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:678", openapp_signals::Event::new()),
                    MenuItem::submenu(MenuDef::new(
                        "Share",
                        vec![MenuItem::item("Mail", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:681", openapp_signals::Event::new())],
                    )),
                ],
            );
            let rows = h.row_ids();
            assert_eq!(rows.len(), 2);
            let trigger = rows[1];
            // The child popup becomes the topmost; the trigger row is the ROOT
            // menu's item.
            let root_menu = h.menu_id();

            let before = h.row_node_in(root_menu, trigger).expect("trigger publishes");
            assert_eq!(before.state.expanded, Some(false), "closed pre-open");

            // Hover the Submenu row → its child Popup<Menu> mounts on the
            // next frame (the deferred mount drains at dispatch end).
            { let __w606_arg_0 = MENU_WIDTH / 2.0; let __w606_arg_1 = row_center_y(1); let __w606_receiver = &mut h; let x: f32 = __w606_arg_0; let y: f32 = __w606_arg_1;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new ( x, y ),
            modifiers: Modifiers::default(),
        }.build());
};
            h.frame();
            assert_eq!(
                h.rt.popup_stack_depth(),
                2,
                "hovering the Submenu row mounts the child popup (1→2)"
            );

            let after = h.row_node_in(root_menu, trigger).expect("trigger publishes");
            assert_eq!(
                after.state.expanded,
                Some(true),
                "the trigger row's AX node must reflect its OPEN child \
                 (expanded = Some(true)) so AT users know the submenu is up"
            );

            // Escape dismisses the child level; the child popup's
            // on_dismiss clears the parent's open-row marker (row-guarded)
            // and the trigger row must flip back to collapsed.
            { let __w606_arg_0 = Key::Escape; let __w606_receiver = &mut h; let key: Key = __w606_arg_0;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::default(),
            repeat: false,
        }.build());
};
            h.frame();
            assert_eq!(
                h.rt.popup_stack_depth(),
                1,
                "Escape dismisses the child popup (2→1)"
            );
            let closed = h.row_node_in(root_menu, trigger).expect("trigger publishes");
            assert_eq!(
                closed.state.expanded,
                Some(false),
                "after the child dismisses, the trigger row must return to \
                 expanded = Some(false) (the on_dismiss row-guarded clear \
                 through the open_child_row signal)"
            );
        });
    });
}

// ─── Card C — AT activation end-to-end ───────────────────────────────

/// Discard backend mirroring the production `NoopAdapterBackend` (the
/// `seam_p4_11_red_accesskit-inbound-action-dispatch.rs` idiom).
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Recording backend — captures every incremental publish `tick` forwards,
/// so witnesses can assert on exactly what a live AT client receives.
struct RecordingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=an inbound AccessKit Action::Click targeting a MenuItem row's published NodeId fires that row's action through the tick step-1a drain (the VoiceOver "press" path) and ONLY that row's
#[test]
fn at_click_on_menuitem_row_fires_action() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = Rc::new(Cell::new(false));
            let other_fired = Rc::new(Cell::new(false));
            let f1 = Rc::clone(&fired);
            let f2 = Rc::clone(&other_fired);
            let mut h = MenuAxHarness::new(
                9107,
                vec![
                    {
        let __u48_label = "Increment";
        let __u48_shortcut = None;
        let __u48_callback = move || f1.set(true);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:779", __u48_sink)
    },
                    {
        let __u48_label = "Reset";
        let __u48_shortcut = None;
        let __u48_callback = move || f2.set(true);
        let __u48_sink = openapp_signals::Event::new();
        __u48_sink.listen(move |_| __u48_callback());
        MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:780", __u48_sink)
    },
                ],
            );

            // Install the AT-thread → main-thread channel-poll seam: the
            // test holds the SAME router `tick` step-1a drains.
            let router = Arc::new(register_action_handler(|_req| {}));
            let router_for_test = Arc::clone(&router);
            let handle = AdapterHandle::new(Box::new(NoopBackend), router);
            h.rt.set_adapter_handle(handle);

            let rows = h.row_ids();
            assert_eq!(rows.len(), 2, "two rows published as the menu's items");
            // Target the SECOND row — an id-agnostic "always press the
            // first row" band-aid cannot green this.
            let target_row = rows[1];
            let target_node = h.row_node_id(target_row);

            // A VoiceOver "press" on the row's published node.
            router_for_test.at_thread_send(accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node,
                data: None,
            });

            // The next tick drains the router and synthesizes a positional
            // press at the row's committed-bounds centre through the normal
            // event system — the same one-shot path pointer clicks use.
            h.frame();

            assert!(
                other_fired.get(),
                "an inbound Action::Click on the SECOND row's NodeId must \
                 fire THAT row's action (the drain presses at the row's \
                 committed rect centre; boundless or child-less rows make \
                 this a silent no-op — the pre-recomposition state)"
            );
            assert!(
                !fired.get(),
                "the non-target FIRST row's action must stay un-fired \
                 (catches an id-agnostic press-the-first-row band-aid)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=every TreeUpdate an ACTIVE AT consumer receives is COHERENT — a node first published after activation arrives either in a full-tree update (tree: Some) or as a child of a node the consumer already knows; an orphan node panics accesskit_consumer (live crash 2026-07-16)
#[test]
fn first_publish_of_fresh_popup_reaches_active_consumer_coherently() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Adapter installed BEFORE the popup exists — modeling a
            // VoiceOver session that activated on the bare window and is
            // consuming incremental updates when a menu later opens (the
            // exact live-crash sequence: accesskit_consumer tree.rs:307
            // "TreeUpdate includes 1 nodes which are neither in the
            // current tree nor a child of another node from the update").
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9110).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> =
                Rc::new(RefCell::new(Vec::new()));
            let recorder = RecordingBackend {
                updates: Rc::clone(&updates),
            };
            let router = Arc::new(register_action_handler(|_req| {}));
            rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
            let mut h = MenuAxHarness { rt };
            h.frame();

            // The menu popup mounts AFTER activation; its subtree is
            // unknown to the active consumer.
            let popup: Popup = Popup::new(Menu::new(vec![
                MenuItem::item(
                    "One",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:855",
                    openapp_signals::Event::new(),
                ),
                MenuItem::item(
                    "Two",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:856",
                    openapp_signals::Event::new(),
                ),
            ]))
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
            let _ =
                h.rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            h.frame();

            // First interaction — the frame that FIRST publishes the fresh
            // menu subtree through the live republish chain.
            {
                let __w606_arg_0 = Key::ArrowDown;
                let __w606_receiver = &mut h;
                let key: Key = __w606_arg_0;
                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.frame();
            {
                let __w606_arg_0 = Key::ArrowDown;
                let __w606_receiver = &mut h;
                let key: Key = __w606_arg_0;
                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.frame();

            // Replay the consumer's model over the recorded stream: a
            // full update (tree: Some) resets the known set; an
            // incremental update may only introduce a node as a child of
            // a node in the SAME update or one already known. Any other
            // introduction is the orphan accesskit_consumer panics on.
            let recorded = updates.borrow();
            assert!(
                recorded.iter().any(|u| u
                    .nodes
                    .iter()
                    .any(|(_, n)| n.role() == accesskit::Role::Menu)),
                "fixture non-vacuity: the interaction frames must publish \
                 the fresh menu to the active consumer (nothing on the wire \
                 ⇒ the live-republish chain regressed)"
            );
            let mut known: std::collections::HashSet<accesskit::NodeId> =
                std::collections::HashSet::new();
            for (i, u) in recorded.iter().enumerate() {
                if u.tree.is_some() {
                    // Full self-contained update — the consumer replaces
                    // its tree wholesale.
                    known = u.nodes.iter().map(|(id, _)| *id).collect();
                    continue;
                }
                let referenced: std::collections::HashSet<accesskit::NodeId> = u
                    .nodes
                    .iter()
                    .flat_map(|(_, n)| n.children().iter().copied())
                    .collect();
                for (id, _) in &u.nodes {
                    assert!(
                        known.contains(id) || referenced.contains(id),
                        "update #{i}: node {id:?} is an ORPHAN — not in the \
                         active consumer's tree and not a child of any node \
                         in the same update. accesskit_consumer panics on \
                         this (tree.rs:307, the 2026-07-16 live crash). A \
                         frame that FIRST publishes fresh widgets must \
                         deliver a FULL tree update (tree: Some) to an \
                         active consumer instead of an incoherent \
                         incremental."
                    );
                }
                known.extend(u.nodes.iter().map(|(id, _)| *id));
            }
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=MOUNTING a popup menu publishes its subtree to an ACTIVE AT consumer on the mount frame itself — no interaction required (an Inspector/VoiceOver user cannot hover what they cannot see)
#[test]
fn menu_mount_publishes_to_active_consumer_without_interaction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9111).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> =
                Rc::new(RefCell::new(Vec::new()));
            let recorder = RecordingBackend {
                updates: Rc::clone(&updates),
            };
            let router = Arc::new(register_action_handler(|_req| {}));
            rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
            let mut h = MenuAxHarness { rt };
            h.frame();
            updates.borrow_mut().clear();

            // Open the menu; run ONLY the mount frame — no hover, no keys.
            let popup: Popup = Popup::new(Menu::new(vec![
                MenuItem::item(
                    "New",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:952",
                    openapp_signals::Event::new(),
                ),
                MenuItem::item(
                    "Word Wrap",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:953",
                    openapp_signals::Event::new(),
                )
                .checked(Signal::new(true)),
            ]))
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
            let _ =
                h.rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            h.frame();

            let recorded = updates.borrow();
            let delivered = |pred: &dyn Fn(&accesskit::Node) -> bool| {
                recorded
                    .iter()
                    .any(|u| u.nodes.iter().any(|(_, n)| pred(n)))
            };
            assert!(
                delivered(&|n| n.role() == accesskit::Role::Menu),
                "the MOUNT frame must deliver the fresh Menu node to the \
                 active consumer (got {} updates, {} nodes) — without this an \
                 Accessibility Inspector / VoiceOver session sees NOTHING \
                 when a menu opens until the user happens to interact with \
                 it, which an AT user has no reason to do",
                recorded.len(),
                recorded.iter().map(|u| u.nodes.len()).sum::<usize>()
            );
            assert!(
                delivered(
                    &|n| n.role() == accesskit::Role::MenuItem && n.label() == Some("Word Wrap")
                ),
                "the mount-frame delivery must carry the row nodes too \
                 (the 'can't get Word Wrap in the accessibility menu' report)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=A11Y-MENU × L8; kind=mechanism-witness; mechanism=DISMISSING a popup menu removes its subtree from the ACTIVE consumer's tree (a top-level drop has no parent to re-publish its removal — the consumer would keep a ghost menu forever)
#[test]
fn menu_dismissal_removes_from_active_consumer() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9112).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> =
                Rc::new(RefCell::new(Vec::new()));
            let recorder = RecordingBackend {
                updates: Rc::clone(&updates),
            };
            let router = Arc::new(register_action_handler(|_req| {}));
            rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
            let mut h = MenuAxHarness { rt };
            h.frame();

            let popup: Popup = Popup::new(Menu::new(vec![MenuItem::item(
                "New",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_a11y_rows.rs:1006",
                openapp_signals::Event::new(),
            )]))
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
            let _ =
                h.rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            h.frame();
            // Interact so the menu is delivered (belt and braces even once
            // mount-publish lands).
            {
                let __w606_arg_0 = Key::ArrowDown;
                let __w606_receiver = &mut h;
                let key: Key = __w606_arg_0;
                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.frame();

            // Replay the consumer model to confirm the menu is KNOWN.
            let menu_known = |recorded: &[accesskit::TreeUpdate]| -> bool {
                let mut known: std::collections::HashMap<accesskit::NodeId, bool> =
                    std::collections::HashMap::new();
                for u in recorded {
                    if u.tree.is_some() {
                        known.clear();
                    }
                    for (id, n) in &u.nodes {
                        known.insert(*id, n.role() == accesskit::Role::Menu);
                    }
                }
                known.values().any(|is_menu| *is_menu)
            };
            assert!(
                menu_known(&updates.borrow()),
                "fixture non-vacuity: the open menu must be in the \
                 consumer's tree before dismissal"
            );

            // Escape dismisses; the reconcile unmounts on the next frame.
            {
                let __w606_arg_0 = Key::Escape;
                let __w606_receiver = &mut h;
                let key: Key = __w606_arg_0;
                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
            };
            h.frame();
            h.frame();
            assert_eq!(h.rt.popup_stack_depth(), 0, "Escape dismissed the popup");

            assert!(
                !menu_known(&updates.borrow()),
                "after dismissal the ACTIVE consumer's reconstructed tree \
                 must no longer contain the Menu node — a dismissed popup is \
                 a TOP-LEVEL drop with no parent node to re-publish its \
                 removal, so without a full-tree update the consumer keeps a \
                 ghost menu forever (VoiceOver could navigate into a menu \
                 that no longer exists)"
            );
        });
    });
}
