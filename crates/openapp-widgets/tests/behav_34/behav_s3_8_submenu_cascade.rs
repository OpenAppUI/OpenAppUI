//! ARCH §3.8 — v0.2 submenu cascade, THROUGH-RUNTIME behavioural coverage.
//!
//! `Menu::open_submenu` (menu_widget.rs) mounts a `MenuItem::Submenu` row's
//! child menu as a nested `Popup<Menu>` on the runtime popup stack —
//! anchored at the trigger row's right edge — on click, hover, and
//! ArrowRight/Enter; ArrowLeft closes a submenu level; swapping to a
//! different submenu row flags the stale child chain closed and the
//! runtime's BY-ID self-managed reconcile collapses it even though the
//! replacement child mounts above it on the stack first.
//!
//! Every witness here drives `Runtime::dispatch_event` / `Runtime::tick`
//! (never a widget `handle()` directly), mirroring the D4 dispatch-harness
//! discipline from `runtime_dispatch_routing.rs`. The direct-drive
//! CONSUMED-contract witness lives in `arch_s3_8_context_menu_surface.rs::
//! red_submenu_row_click_opens_child_or_is_consumed`; this file pins the
//! runtime-visible halves:
//!
//!   - click on a Submenu row mounts the child popup (stack depth 1→2)
//!     anchored PIXEL-EXACT at (parent.right, parent.top + row*24);
//!   - re-activating the SAME row is a consumed dedup no-op (depth stays);
//!   - ArrowRight opens the highlighted submenu (child highlight seeded on
//!     its first selectable row); ArrowLeft closes that level (the child
//!     flags its own dismiss_when_open; the tick reconcile pops it);
//!   - hovering a DIFFERENT submenu row SWAPS: the stale child is flagged
//!     while the replacement mounts ABOVE it, and the by-id reconcile
//!     dismisses the mid-stack stale entry on the next tick;
//!   - Esc unwinds one level per press through the canonical Popup arm.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::{Popup, Runtime};
use openapp_widgets::Menu;

/// v0.1 fixed per-item row height (mirrors the private
/// `MENU_ITEM_ROW_HEIGHT = 24.0` in `menu_widget.rs`).
/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
/// GAPS G83 — the menu panel's vertical content inset
/// (`menu_chrome::MENU_PANEL_INSET_Y`).
const PANEL_INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;
/// v0.1 fixed menu width (the `Menu::layout` 200px NSMenu default).
const MENU_WIDTH: f32 = 200.0;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Minimal through-runtime harness: a fresh `Runtime`, the root `Menu`
/// mounted as a REAL `Popup<Menu>` on the popup stack via the canonical
/// `Runtime::push_popup` (the same route `EventCtx::mount_popup`
/// delegates to), plus one layout+paint pass so the menu records its
/// paint geometry (`last_paint_bounds`) and the stack entry commits its
/// `content_bounds` (both feed the dispatch-path hit-tests).
struct CascadeHarness {
    rt: Runtime,
}

impl CascadeHarness {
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

    /// One full frame (empty event batch): tick → reconciles (incl. the
    /// self-managed popup sweep) → layout → paint. Paint resolves popup
    /// anchors and commits popup bounds.
    fn frame(&mut self) {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
    }

    /// Settle the input's ordinary receiving frame. Signal-owned bindings are
    /// claimed by their mounted host during that frame, before paint.
    fn dispatch(&mut self, event: &openapp_platform::UiEvent) -> EventResult {
        let result = self.rt.dispatch_event(event);
        self.frame();
        result
    }

    fn depth(&self) -> usize {
        self.rt.popup_stack_depth()
    }

    /// Downcast the TOPMOST popup's content back to `Menu` and read `f`.
    fn with_topmost_menu<R>(&self, f: impl FnOnce(&Menu) -> R) -> R {
        let id = self
            .rt
            .popup_stack_topmost_id()
            .expect("a topmost popup is mounted")
            .widget_id();
        let arena_ref = self.rt.arena();
        let w = arena_ref.get(id).expect("topmost popup in arena");
        let p = (w as &dyn std::any::Any)
            .downcast_ref::<Popup>()
            .expect("topmost popup is a Popup");
        // phase7.3-popup-arena-migration — the `Menu` content is a drained
        // first-class arena node reached via the popup's child id.
        let mut kids = Vec::new();
        openapp_widget::Widget::children(p, &mut kids);
        let menu = (arena_ref
            .get(*kids.first().expect("popup has a content child"))
            .expect("menu content in arena") as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("popup content is a Menu");
        f(menu)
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

/// y squarely inside row `idx` of the ROOT menu (painted at the viewport
/// origin — `Popup::new`'s default `Below` anchor over a zero-size
/// target at (0,0) resolves to origin (0,0)).
fn row_center_y(idx: usize) -> f32 {
    row_height() * (idx as f32) + row_height() / 2.0
}

fn submenu_item(label: &str, leaf: &str) -> MenuItem {
    MenuItem::submenu(MenuDef::new(
        label,
        vec![MenuItem::item(
            leaf,
            None,
            "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade.rs:160",
            openapp_signals::Event::new(),
        )],
    ))
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=v0.2 submenu cascade — MouseDown on a Submenu row through Runtime::dispatch_event mounts the child Popup<Menu> (stack 1→2) anchored pixel-exact at the trigger row's right edge
#[test]
fn submenu_click_mounts_child_popup_anchored_at_row_right_edge() {
    on_main(|| {
        let mut h = CascadeHarness::new(
            8301,
            vec![
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade.rs:171", openapp_signals::Event::new()),
                submenu_item("More", "Deep"),
            ],
        );
        assert_eq!(h.depth(), 1, "pre: only the root menu popup is mounted");

        // Click row 1 (the Submenu trigger). The click lands INSIDE the
        // topmost (root menu) popup, falls through the popup arm to the
        // generic walk, reaches Menu::handle's Submenu arm, and the
        // deferred mount drains at dispatch end.
        let r = {
            let __w606_receiver = &mut h;
            let x: f32 = 10.0;
            let y: f32 = row_center_y(1);

            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            )
        };
        assert_eq!(
            r,
            EventResult::Handled,
            "clicking a Submenu row through the runtime is CONSUMED. \
             AP#18: revert the Submenu MouseDown arm → Ignored → RED."
        );
        assert_eq!(
            h.depth(),
            2,
            "the child Popup<Menu> mounts on the popup stack (1→2). \
             AP#18: revert Menu::open_submenu's ctx.mount_popup → depth \
             stays 1 → RED."
        );

        // Child content is the submenu's items.
        h.with_topmost_menu(|m| {
            assert_eq!(m.items().len(), 1, "child menu carries the MenuDef items");
        });

        // Paint a frame so the overlay pass resolves the child's anchor,
        // then pin the PIXEL-EXACT cascade placement: child left = parent
        // right edge (200), child top = trigger row top (row 1 → 24).
        h.frame();
        let child_id =
            h.rt.popup_stack_topmost_id()
                .expect("child popup mounted")
                .widget_id();
        let b =
            h.rt.bounds_for_test_support()
                .get(child_id)
                .expect("child popup bounds committed by the overlay paint");
        assert_eq!(
            b.origin.x, MENU_WIDTH,
            "pixel-exact: child menu's left edge sits at the parent's \
             right edge (AtPoint anchor from the recorded paint geometry)"
        );
        // GAPS G83 — the trigger row's PAINTED top is the panel's content
        // inset plus the accumulated row tops; the cascade anchors on the
        // painted top, so the child lands flush with the row the pointer is
        // on (the invariant), not with the panel's border box.
        assert_eq!(
            b.origin.y,
            PANEL_INSET_Y + row_height(),
            "pixel-exact: child menu's top edge aligns with its trigger \
             row's PAINTED top (panel inset + row 1 → y = 28)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=v0.2 submenu cascade — re-activating the SAME submenu row while its child is open is a consumed dedup no-op (no double-mount)
#[test]
fn submenu_same_row_reactivation_is_dedup_consumed() {
    on_main(|| {
        let mut h = CascadeHarness::new(
            8302,
            vec![
                submenu_item("More", "Deep"),
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade.rs:248", openapp_signals::Event::new()),
            ],
        );
        let _ = {
            let __w606_receiver = &mut h;
            let x: f32 = 10.0;
            let y: f32 = row_center_y(0);

            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            )
        };
        assert_eq!(h.depth(), 2, "first activation mounts the child");
        h.frame();

        // Hovering the SAME trigger row again must not re-mount. (A click
        // there would be consumed by the popup arm as an outside-click on
        // the topmost child — hover is the path that reaches the parent.)
        let _ = {
            let __w606_arg_0 = 10.0;
            let __w606_arg_1 = row_center_y(0);
            let __w606_receiver = &mut h;
            let x: f32 = __w606_arg_0;
            let y: f32 = __w606_arg_1;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build(),
            )
        };
        h.frame();
        assert_eq!(
            h.depth(),
            2,
            "same-row re-activation is a dedup no-op — no popup stacking. \
             AP#18: drop the open_child_row guard in open_submenu → a \
             second child mounts → depth 3 → RED."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=v0.2 submenu cascade — ArrowRight on the highlighted Submenu row opens the child (highlight seeded on its first selectable row); ArrowLeft flags the child's own dismiss_when_open and the tick reconcile pops it
#[test]
fn submenu_keyboard_right_opens_and_left_closes() {
    on_main(|| {
        let mut h = CascadeHarness::new(
            8303,
            vec![
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade.rs:291", openapp_signals::Event::new()),
                submenu_item("More", "Deep"),
            ],
        );

        // ArrowDown ×2 highlights row 1 — the Submenu row IS selectable
        // in v0.2 (is_selectable's Submenu arm).
        let _ = {
            let __w606_arg_0 = Key::ArrowDown;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        let _ = {
            let __w606_arg_0 = Key::ArrowDown;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        h.with_topmost_menu(|m| {
            assert_eq!(
                m.highlighted_for_test(),
                Some(1),
                "v0.2: Arrow nav reaches the Submenu row (selectable). \
                 AP#18: revert is_selectable's Submenu arm → nav clamps \
                 at row 0 → RED."
            );
        });

        // ArrowRight opens the highlighted submenu.
        let r = {
            let __w606_arg_0 = Key::ArrowRight;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        assert_eq!(
            r,
            EventResult::Handled,
            "ArrowRight on a highlighted Submenu row is consumed (opens)"
        );
        assert_eq!(h.depth(), 2, "ArrowRight mounts the child popup (1→2)");
        h.with_topmost_menu(|m| {
            assert_eq!(
                m.highlighted_for_test(),
                Some(0),
                "keyboard-open seeds the child's highlight on its first \
                 selectable row (NSMenu semantics)"
            );
        });

        // ArrowLeft routes to the TOPMOST popup (the child, via the
        // trapping focus scope) and closes that level: the child flags
        // its own dismiss_when_open; the next tick's self-managed
        // reconcile dismisses the popup.
        let r = {
            let __w606_arg_0 = Key::ArrowLeft;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        assert_eq!(
            r,
            EventResult::Handled,
            "ArrowLeft inside a submenu body is consumed (closes level). \
             AP#18: revert the ArrowLeft arm → Ignored → RED."
        );
        h.frame();
        assert_eq!(
            h.depth(),
            1,
            "the tick reconcile dismisses the ArrowLeft-flagged child \
             (2→1); the root menu survives"
        );

        // ArrowLeft in the ROOT menu is inert (un-claimed — no self_open).
        let r = {
            let __w606_arg_0 = Key::ArrowLeft;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        assert_eq!(
            r,
            EventResult::Ignored,
            "ArrowLeft in a ROOT menu is left un-claimed (NSMenu: inert)"
        );
        assert_eq!(h.depth(), 1, "root menu unaffected by ArrowLeft");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=v0.2 submenu cascade — hovering a DIFFERENT submenu row swaps: the stale child is flagged while the replacement mounts ABOVE it, and the BY-ID self-managed reconcile dismisses the mid-stack stale entry on the next tick
#[test]
fn submenu_hover_swap_dismisses_stale_child_mid_stack() {
    on_main(|| {
        let mut h = CascadeHarness::new(
            8304,
            vec![
                submenu_item("First", "F-leaf"),
                submenu_item("Second", "S-leaf"),
            ],
        );

        // Hover row 0 → child F mounts; hover also merges into the
        // shared highlight model.
        let _ = {
            let __w606_arg_0 = 10.0;
            let __w606_arg_1 = row_center_y(0);
            let __w606_receiver = &mut h;
            let x: f32 = __w606_arg_0;
            let y: f32 = __w606_arg_1;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build(),
            )
        };
        assert_eq!(h.depth(), 2, "hovering a Submenu row opens its child");
        h.frame();

        let stale = h.rt.popup_stack_topmost_id().unwrap().widget_id();

        // Hover row 1 (a DIFFERENT submenu row; still inside the parent,
        // outside child F — MouseMove is not intercepted by the popup
        // arm, so it reaches the parent's hover arm). The swap flags
        // child F's dismiss signal AND defer-mounts child S — which
        // lands ABOVE the flagged F on the stack.
        let _ = {
            let __w606_arg_0 = 10.0;
            let __w606_arg_1 = row_center_y(1);
            let __w606_receiver = &mut h;
            let x: f32 = __w606_arg_0;
            let y: f32 = __w606_arg_1;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build(),
            )
        };
        assert_eq!(
            h.depth(),
            2,
            "the settled frame contains root and replacement only"
        );
        assert_ne!(
            h.rt.popup_stack_topmost_id().unwrap().widget_id(),
            stale,
            "the replacement is a fresh root"
        );
        h.frame(); // Canonical deferred subtree reclamation.
        assert!(
            h.rt.arena().get(stale).is_none(),
            "the stale popup actually ended"
        );
        assert_eq!(
            h.depth(),
            2,
            "a later ending sweep must not pop the replacement"
        );
        h.with_topmost_menu(|m| {
            assert_eq!(
                m.items().len(),
                1,
                "survivor sanity: the topmost popup still has the child shape"
            );
        });
        // The surviving topmost child is SECOND's menu (S-leaf), not
        // FIRST's: hover row 1's parent highlight moved too.
        let _ = {
            let __w606_arg_0 = 10.0;
            let __w606_arg_1 = row_center_y(1);
            let __w606_receiver = &mut h;
            let x: f32 = __w606_arg_0;
            let y: f32 = __w606_arg_1;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, y),
                    modifiers: Modifiers::default(),
                }
                .build(),
            )
        };
        h.frame();
        assert_eq!(
            h.depth(),
            2,
            "dedup after swap: row 1's child is the live one — re-hover \
             does not re-mount"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=mechanism-witness; mechanism=v0.2 submenu cascade — Esc unwinds ONE level per press through the canonical Popup dismiss arm (child first, then the root), D4 single dismiss path
#[test]
fn submenu_esc_unwinds_one_level_per_press() {
    on_main(|| {
        let mut h = CascadeHarness::new(
            8305,
            vec![
                submenu_item("More", "Deep"),
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade.rs:472", openapp_signals::Event::new()),
            ],
        );
        let _ = {
            let __w606_receiver = &mut h;
            let x: f32 = 10.0;
            let y: f32 = row_center_y(0);

            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            )
        };
        assert_eq!(h.depth(), 2, "child open");
        h.frame();

        let r = {
            let __w606_arg_0 = Key::Escape;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        assert_eq!(r, EventResult::Handled, "Esc claimed by the popup arm");
        assert_eq!(h.depth(), 1, "Esc dismisses the CHILD level first (2→1)");

        let r = {
            let __w606_arg_0 = Key::Escape;
            let __w606_receiver = &mut h;
            let key: Key = __w606_arg_0;
            __w606_receiver.dispatch(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            )
        };
        assert_eq!(r, EventResult::Handled, "second Esc claimed");
        assert_eq!(h.depth(), 0, "second Esc dismisses the root menu (1→0)");
    });
}
