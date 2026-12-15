//! **F3 / G65 — per-item-type menu row metrics (consumer RED
//! `menu_polish_shipgate::separator_rows_are_shorter_than_item_rows`).**
//!
//! The in-canvas [`Menu`] historically laid EVERY row out at one
//! `MENU_ITEM_ROW_HEIGHT = 24.0` — action, submenu, and separator alike —
//! so a divider consumed a full item slot with ~11.5px of dead space above
//! AND below its 1px rule. The owner sees "too much vertical spacing
//! between the row text and the line"; the native NSMenu separator is
//! roughly HALF an item row.
//!
//! The fix gives a separator the compact `MENU_SEPARATOR_ROW_HEIGHT = 12.0`
//! while label-bearing rows keep 24.0, and replaces every uniform
//! `row × MENU_ITEM_ROW_HEIGHT` computation with ACCUMULATED per-type tops:
//! the leaf layout height, the paint loop, the `row_at` hit resolution, the
//! registered `MenuRow` per-row extent, and the submenu cascade anchor all
//! resolve their geometry through the one `menu_row_height` source of truth.
//!
//! These witnesses pin the USER-VISIBLE consequences through the production
//! (registered arena-row) path — the committed per-row bounds that VoiceOver
//! reads and the AT `Action::Click` drain presses at, the pointer→row hit
//! resolution, and the child-menu cascade placement:
//!
//! 1. a separator row commits the compact height, shorter than an item row;
//! 2. a mixed menu's rows stack at accumulated per-type tops (no uniform
//!    double-count once a compact separator sits above a row);
//! 3. the pointer→row hit resolution follows those per-type bands (a click
//!    at the item BELOW a separator resolves to that item, not the ghost of
//!    a full-height separator slot);
//! 4. a submenu child popup anchors at its trigger row's REAL top.
//!
//! Band-aid immunity: every assertion reads a live committed geometry or a
//! through-runtime dispatch outcome — not a private constant — so a change
//! that shrank the const but left one of the five geometry paths on the old
//! uniform math fails here.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Modifiers, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::{Popup, Runtime, Widget, WidgetId};
use openapp_widgets::Menu;

/// The label-bearing row height. Card `w3-24`: a menu row is the Small row
/// type × the density — the stock Small row.
fn item_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
/// The compact native separator metric (mirrors the private
/// `MENU_SEPARATOR_ROW_HEIGHT = 12.0`) — HALF an item row.
const SEP_H: f32 = 12.0;
/// v0.1 fixed menu width (the `Menu::layout` 200px NSMenu default).
const MENU_WIDTH: f32 = 200.0;
/// **GAPS G83 re-pin.** The panel reserves a vertical content inset above its
/// first row (`menu_chrome::MENU_PANEL_INSET_Y`), so a window-local `y`
/// converts to a content-local one by subtracting it. The F3 contract this
/// file pins — NON-UNIFORM per-type row bands, so a compact separator does
/// not shift the row below it by a full item slot — is untouched: every
/// expectation below is still built from `item_h()`/`SEP_H` accumulation, just
/// anchored at the row band's real top instead of the panel's edge.
const PANEL_INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;

/// Window-local `y` of the point `offset` px into the content-local band that
/// starts at `content_top`.
fn at_content(content_top: f32, offset: f32) -> f32 {
    PANEL_INSET_Y + content_top + offset
}

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Minimal through-runtime harness (the `behav_menu_a11y_rows.rs` shape):
/// a fresh `Runtime`, the root `Menu` mounted as a REAL `Popup<Menu>` on
/// the popup stack, plus one full frame so the popup content drains into
/// the arena, lays out (committing per-row bounds), and paints. A
/// `Popup::new` default `Below` anchor over a zero-size target at (0,0)
/// resolves to origin (0,0), so committed row tops equal menu-local tops.
struct Harness {
    rt: Runtime,
}

impl Harness {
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

    /// One full frame (empty event batch): tick → reconcile → layout →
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

    /// The TOPMOST menu widget (downcast), for `highlighted_for_test`.
    fn topmost_menu_highlight(&self) -> Option<usize> {
        let arena_ref = self.rt.arena();
        let menu = arena_ref.get(self.menu_id()).expect("menu in arena");
        (menu as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("popup content is a Menu")
            .highlighted_for_test()
    }

    /// Card `w6-05b1` RE-POINT (not a weakening): the rows are the Menu's
    /// accessibility ITEMS (the `MenuRow` arena children are retired) — their
    /// published frames are what VoiceOver reads and the AT press targets, in
    /// declaration order.
    fn rows(&self) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        let update = self.rt.publish_full_ax_tree().into_accesskit();
        let node =
            |id: &accesskit::NodeId| update.nodes.iter().find(|(n, _)| n == id).map(|(_, n)| n);
        let (_, menu) = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Menu)
            .expect("the Menu node");
        menu.children()
            .iter()
            .filter_map(node)
            .filter(|n| {
                matches!(
                    n.role(),
                    accesskit::Role::MenuItem | accesskit::Role::Splitter
                )
            })
            .map(|n| {
                let b = n.bounds().expect("a row item has a frame");
                openapp_geo::space::Rect::new(
                    b.x0 as f32,
                    b.y0 as f32,
                    (b.x1 - b.x0) as f32,
                    (b.y1 - b.y0) as f32,
                )
            })
            .collect()
    }

    /// A widget's committed window-local bounds (the same hit-test map the
    /// AT `Action::Click` drain and VoiceOver `attach_bounds` read).
    fn bounds_of(&self, id: WidgetId) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        self.rt
            .bounds_for_test_support()
            .get(id)
            .expect("committed bounds for the widget")
    }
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

fn submenu_item(label: &str, leaf: &str) -> MenuItem {
    MenuItem::submenu(MenuDef::new(
        label,
        vec![
            MenuItem::item(leaf, None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:198", openapp_signals::Event::new()),
            MenuItem::item("Second", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:199", openapp_signals::Event::new()),
        ],
    ))
}

// ─── W1 — a separator commits the compact native height ────────────────

/// **RED at HEAD.** With every row pinned to `MENU_ITEM_ROW_HEIGHT`, a
/// separator commits a full 24px slot. The fix commits it at the compact
/// `MENU_SEPARATOR_ROW_HEIGHT` (12px), strictly shorter than an item row —
/// exactly the consumer RED
/// (`menu_polish_shipgate::separator_rows_are_shorter_than_item_rows`).
#[test]
fn separator_row_commits_the_compact_native_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let h = Harness::new(
                71001,
                vec![
                    MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:219", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::item("Bravo", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:221", openapp_signals::Event::new()),
                ],
            );
            let rows = h.rows();
            assert_eq!(rows.len(), 3, "three rows published as the menu's items");

            let action_h = rows[0].size.height;
            let sep_h = rows[1].size.height;
            let action2_h = rows[2].size.height;

            assert_eq!(
                action_h, item_h(),
                "a label-bearing row keeps the full item height (the Small row × the density)"
            );
            assert_eq!(
                action2_h, item_h(),
                "the item BELOW the separator also keeps the full item height"
            );
            assert_eq!(
                sep_h, SEP_H,
                "a separator row commits the compact native metric (12px), \
                 not a full item slot"
            );
            assert!(
                sep_h < action_h,
                "a separator row ({sep_h}px) must be shorter than an item \
                 row ({action_h}px) — the consumer RED spec"
            );
        });
    });
}

// ─── W2 — mixed rows stack at accumulated per-type tops ────────────────

/// **RED at HEAD.** Walk the card's synthetic menu
/// `[action, sep, action, submenu, sep, action]`. Under the old uniform
/// metric the committed tops are `0,24,48,72,96,120` and the menu is 144px
/// tall; under the fix they are `0,24,36,60,84,96` and the menu is 120px
/// tall (two separators shave 24px total). Every row below the first
/// separator sat at the WRONG top before the fix.
#[test]
fn mixed_menu_rows_commit_accumulated_per_type_tops() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let h = Harness::new(
                71002,
                vec![
                    MenuItem::item("A0", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:269", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::item("A2", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:271", openapp_signals::Event::new()),
                    submenu_item("Sub3", "Leaf"),
                    MenuItem::separator(),
                    MenuItem::item("A5", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:274", openapp_signals::Event::new()),
                ],
            );
            let rows = h.rows();
            assert_eq!(rows.len(), 6, "six rows published");

            // (expected top, expected height) per row.
            // The accumulated per-type tops at the label row's pitch.
            let i = item_h();
            let expected: [(f32, f32); 6] = [
                (0.0, i),                     // A0
                (i, SEP_H),                   // sep
                (i + SEP_H, i),               // A2  — a uniform 2 × row would sit lower
                (2.0 * i + SEP_H, i),         // Sub3
                (3.0 * i + SEP_H, SEP_H),     // sep
                (3.0 * i + 2.0 * SEP_H, i),   // A5
            ];
            // Menu-local tops are measured against the FIRST row's top
            // (justify Start, no padding ⇒ row 0 top == menu top).
            let menu_origin_y = rows[0].origin.y;
            for (i, (top, height)) in expected.iter().enumerate() {
                let b = rows[i];
                assert_eq!(
                    b.origin.y - menu_origin_y,
                    *top,
                    "row {i} top (menu-local) must be the accumulated per-type \
                     top {top} — a uniform i × row drifts once a compact separator \
                     sits above the row"
                );
                assert_eq!(
                    b.size.height, *height,
                    "row {i} commits its per-type height {height}"
                );
            }

            // The row envelope spans Σ per-type heights = 120, not 6×24 = 144:
            // the last row's bottom minus the first row's top (the two compact
            // separators shave 24px off the uniform 144).
            let last = rows[5];
            let envelope = (last.origin.y + last.size.height) - menu_origin_y;
            assert_eq!(
                envelope, 4.0 * item_h() + 2.0 * SEP_H,
                "the stacked-row envelope is the SUM of per-type row heights \
                 (4 rows + 2 compact separators), not a uniform 6 rows"
            );
        });
    });
}

// ─── W3 — hit resolution follows the per-type bands ────────────────────

/// **RED at HEAD.** Pointer→row resolution (`Menu::row_at`, shared by the
/// MouseDown activation and MouseMove hover arms) must walk accumulated
/// per-type tops. In `[action, sep, action]` the second action owns the
/// band `[36, 60)`, and the separator owns the compact `[24, 36)`. Under
/// the old uniform divide, y=37 floors to row 1 (the separator — not
/// selectable), so hovering the item just below a separator would highlight
/// NOTHING. The witness hovers exactly at the per-type boundary.
#[test]
fn hover_resolves_rows_by_the_per_type_bands() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = Harness::new(
                71003,
                vec![
                    MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:342", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    MenuItem::item("Bravo", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:344", openapp_signals::Event::new()),
                ],
            );
            let x = MENU_WIDTH * 0.5;

            // y in the compact separator band [24,36): a separator is not
            // selectable, so nothing highlights (and the ghost of a
            // full-height slot must not swallow the item below it).
            { let __w606_arg_0 = x; let __w606_arg_1 = at_content(item_h(), SEP_H * 0.5); let __w606_receiver = &mut h; let x: f32 = __w606_arg_0; let y: f32 = __w606_arg_1;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new ( x, y ),
            modifiers: Modifiers::default(),
        }.build());
};
            assert_eq!(
                h.topmost_menu_highlight(),
                None,
                "hovering the compact separator band highlights nothing"
            );

            // The TOP of the second action's per-type band (content-local
            // `item_h() + SEP_H` = 36) must resolve to row 2 (Bravo). Old
            // uniform arithmetic: content-local 36 → row 1 (the separator).
            { let __w606_arg_0 = x; let __w606_arg_1 = at_content(item_h() + SEP_H, 0.0); let __w606_receiver = &mut h; let x: f32 = __w606_arg_0; let y: f32 = __w606_arg_1;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new ( x, y ),
            modifiers: Modifiers::default(),
        }.build());
};
            assert_eq!(
                h.topmost_menu_highlight(),
                Some(2),
                "the pixel at the second action's real top (y=36) resolves \
                 to that action, not the separator's ghost slot"
            );

            // Mid first action still resolves to row 0.
            { let __w606_arg_0 = x; let __w606_arg_1 = at_content(0.0, item_h() * 0.5); let __w606_receiver = &mut h; let x: f32 = __w606_arg_0; let y: f32 = __w606_arg_1;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new ( x, y ),
            modifiers: Modifiers::default(),
        }.build());
};
            assert_eq!(
                h.topmost_menu_highlight(),
                Some(0),
                "mid-first-row resolves to row 0"
            );
        });
    });
}

// ─── W4 — submenu child anchors at its trigger row's REAL top ──────────

/// **RED at HEAD.** The cascade anchor y is `parent.top + row_top(row)`.
/// With a compact separator ABOVE the submenu trigger, `row_top` is
/// smaller than `row × 24`. Parent `[action, sep, submenu]`: the submenu is
/// row 2 with real top `24 + 12 = 36`; the old uniform anchor put the child
/// at `2 × 24 = 48`. The child popup's top edge must align with its trigger
/// row's REAL top.
#[test]
fn submenu_child_anchors_at_its_rows_real_top() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = Harness::new(
                71004,
                vec![
                    MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f3_menu_separator_metrics.rs:412", openapp_signals::Event::new()),
                    MenuItem::separator(),
                    submenu_item("More", "Deep"),
                ],
            );
            assert_eq!(h.rt.popup_stack_depth(), 1, "pre: only the root menu");

            // Hover the submenu trigger (row 2, band [36,60)) to open its
            // child. Its real centre is 48; a uniform metric would place the
            // trigger band at [48,72) with centre 60.
            { let __w606_arg_0 = MENU_WIDTH * 0.5; let __w606_arg_1 = at_content(item_h() + SEP_H, item_h() * 0.5); let __w606_receiver = &mut h; let x: f32 = __w606_arg_0; let y: f32 = __w606_arg_1;
let _ = __w606_receiver.rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new ( x, y ),
            modifiers: Modifiers::default(),
        }.build());
};
            h.frame();
            assert_eq!(
                h.rt.popup_stack_depth(),
                2,
                "hovering the submenu row opens its child popup"
            );

            // The child popup is now topmost; its committed bounds top must
            // equal the trigger row's real top (36), and its left the
            // parent's right edge (200).
            let child_id =
                h.rt.popup_stack_topmost_id()
                    .expect("child popup mounted")
                    .widget_id();
            let child_bounds = h.bounds_of(child_id);
            assert_eq!(
                child_bounds.origin.y,
                at_content(item_h() + SEP_H, 0.0),
                "the child menu's top edge aligns with its trigger row's REAL \
                 PAINTED top (panel inset + a row + a separator), not a uniform 2 rows"
            );
            assert_eq!(
                child_bounds.origin.x, MENU_WIDTH,
                "the child menu's left edge sits at the parent's right edge"
            );
        });
    });
}
