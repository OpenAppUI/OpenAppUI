//! **G108-W — the DRAWN menu strip materialises `MenuItem::SubmenuDynamic`.**
//!
//! G108 landed [`MenuItem::submenu_dynamic`](openapp_platform_services::MenuItem::submenu_dynamic)
//! + the native NSMenu re-materialisation. The DRAWN (`openapp-widgets`) `Menu`
//! strip had NO `SubmenuDynamic` arm — every hit-test / paint / cascade match
//! fell through the `#[non_exhaustive]` `_` catch-all, so a dynamic row rendered
//! as an inert, unselectable no-op (worse than a stale one). This wave teaches
//! the drawn strip to CASCADE a dynamic submenu, materialising the CURRENT rows
//! through the ONE shared reader
//! [`MenuItem::submenu_dynamic_items`](openapp_platform_services::MenuItem::submenu_dynamic_items)
//! — the SAME function the native rebuild effect reads.
//!
//! These witnesses drive the runtime (never a widget `handle()` directly),
//! mirroring the sibling `behav_s3_8_submenu_cascade` harness. They pin:
//!
//!   1. A dynamic submenu row is an ENABLED, SELECTABLE cascade trigger (not
//!      the pre-G108-W inert no-op): clicking it mounts a child `Popup<Menu>`.
//!   2. The cascade materialises the CURRENT signal value — a `set()` performed
//!      AFTER the menu is built but BEFORE the cascade opens is reflected (the
//!      reactive read at open, not a snapshot baked at menu construction).
//!   3. Dropped rows are GONE from the materialised child (no grey-out).
//!   4. An EMPTY row source cascades the framework's disabled placeholder, never
//!      a zero-row panel.
//!   5. The drawn child's rows are byte-for-byte what the shared reader
//!      `submenu_dynamic_items` returns — the ONE materialisation, shared with
//!      the native path (structural witness).
//!
//! # v0.1 boundary — materialised at cascade-open (see the LEDGER)
//!
//! A `set()` while the drawn submenu is ALREADY OPEN does not re-materialise the
//! open panel in place; the next open reflects it. The in-place live rebuild is
//! recorded as the larger issue in `docs/build/main-green/LEDGER.md` (G108-W):
//! `openapp-widgets` cannot reach the private `Rebuildable` in-place seam, and
//! the public `dynamic`/`for_each` wrappers cannot serve as the popup-body
//! keyboard-route target. The consumer's acceptance (set THEN open) is met by
//! the cascade-open materialisation these witnesses pin.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::MenuItem;
use openapp_signals::Signal;
use openapp_widget::{Popup, Runtime};
use openapp_widgets::Menu;

/// v0.1 fixed per-item row height (mirrors the private
/// `MENU_ITEM_ROW_HEIGHT = 24.0` in `menu_widget.rs`).
const ROW_HEIGHT: f32 = 24.0;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Minimal through-runtime harness (the `behav_s3_8_submenu_cascade` shape).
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

    fn frame(&mut self) {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
    }

    fn dispatch(&mut self, event: &openapp_platform::UiEvent) -> openapp_platform::EventResult {
        let result = self.rt.dispatch_event(event);
        self.frame();
        result
    }

    fn depth(&self) -> usize {
        self.rt.popup_stack_depth()
    }

    /// The label of every `Action` / `Disabled` row of the TOPMOST popup's
    /// `Menu` content (the materialised child submenu).
    fn topmost_menu_labels(&self) -> Vec<String> {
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
        let mut kids = Vec::new();
        openapp_widget::Widget::children(p, &mut kids);
        let menu = (arena_ref
            .get(*kids.first().expect("popup has a content child"))
            .expect("menu content in arena") as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("popup content is a Menu");
        menu.items()
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label.peek()),
                MenuItem::Disabled { label, .. } => Some(label.peek()),
                _ => None,
            })
            .collect()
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

/// y squarely inside row `idx` of the ROOT menu (painted at the viewport origin).
fn row_center_y(idx: usize) -> f32 {
    ROW_HEIGHT * (idx as f32) + ROW_HEIGHT / 2.0
}

fn action(label: &str) -> MenuItem {
    MenuItem::item(label, None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_g108w_drawn_dynamic_submenu.rs:154", openapp_signals::Event::new())
}

// SEAM-TEST-TAXONOMY: cell=G108-W × L8; kind=mechanism-witness; mechanism=clicking a drawn SubmenuDynamic row through Runtime::dispatch_event cascades a child Popup<Menu> (stack 1→2) carrying the signal's CURRENT rows — pre-G108-W the drawn strip had no arm and the click was an inert no-op
#[test]
fn drawn_dynamic_submenu_cascade_materialises_current_rows() {
    on_main(|| {
        // Vec<MenuItem> is !Send (Rc<dyn Fn> callbacks) → new_shared_payload.
        let sig = Signal::new_shared_payload(vec![action("a.txt"), action("b.txt")]);
        let mut h = CascadeHarness::new(
            108_001,
            vec![
                action("Alpha"),
                MenuItem::submenu_dynamic("Open Recent", sig.clone()),
            ],
        );
        assert_eq!(h.depth(), 1, "pre: only the root menu popup is mounted");

        // Click row 1 (the dynamic submenu trigger). Pre-G108-W this fell into
        // the `_ => {}` catch-all — an inert no-op, depth stays 1.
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
            "clicking a dynamic submenu row is CONSUMED like a static Submenu. \
             AP#18: revert the SubmenuDynamic MouseDown arm → the row falls into \
             `_ => {{}}` → Ignored → RED."
        );
        assert_eq!(
            h.depth(),
            2,
            "the child Popup<Menu> mounts (1→2). AP#18: revert \
             Menu::open_dynamic_submenu's cascade → depth stays 1 → RED."
        );

        assert_eq!(
            h.topmost_menu_labels(),
            vec!["a.txt".to_string(), "b.txt".to_string()],
            "the cascaded child materialises the signal's CURRENT rows"
        );
    })
}

// SEAM-TEST-TAXONOMY: cell=G108-W × L8; kind=mechanism-witness; mechanism=the drawn cascade reads the row source at OPEN (reactive read) — a set() after menu construction but before the cascade is reflected, and a dropped row is GONE (no grey-out)
#[test]
fn drawn_dynamic_submenu_reflects_a_set_before_open() {
    on_main(|| {
        let sig = Signal::new_shared_payload(vec![action("New"), action("Old")]);
        let mut h = CascadeHarness::new(
            108_002,
            vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
        );

        // Mutate the source AFTER the menu is built, BEFORE the cascade opens:
        // drop "Old", add "Fresh". A snapshot baked at construction would still
        // read ["New","Old"].
        sig.set(vec![action("New"), action("Fresh")]);

        assert_eq!(
            {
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
            },
            EventResult::Handled
        );
        assert_eq!(h.depth(), 2, "the dynamic submenu cascades");

        let labels = h.topmost_menu_labels();
        assert_eq!(
            labels,
            vec!["New".to_string(), "Fresh".to_string()],
            "the cascade materialises the CURRENT signal value (reactive read \
             at open); the dropped row is gone (no grey-out). Got {labels:?}"
        );
    })
}

// SEAM-TEST-TAXONOMY: cell=G108-W × L8; kind=mechanism-witness; mechanism=an EMPTY dynamic-submenu row source cascades the framework's disabled placeholder row, never a zero-row panel
#[test]
fn drawn_empty_dynamic_submenu_shows_framework_placeholder() {
    on_main(|| {
        let sig: Signal<Vec<MenuItem>> = Signal::new_shared_payload(Vec::new());
        let mut h = CascadeHarness::new(
            108_003,
            vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
        );

        assert_eq!(
            {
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
            },
            EventResult::Handled
        );
        assert_eq!(
            h.depth(),
            2,
            "an empty dynamic submenu still cascades a (placeholder) panel"
        );
        assert_eq!(
            h.topmost_menu_labels(),
            vec!["No Items".to_string()],
            "an empty row source shows the framework's disabled placeholder"
        );
    })
}

// SEAM-TEST-TAXONOMY: cell=G108-W × L8; kind=mechanism-witness; mechanism=the drawn cascade's materialised rows are byte-for-byte what the shared reader MenuItem::submenu_dynamic_items returns — the ONE materialisation shared with the native NSMenu rebuild
#[test]
fn drawn_cascade_rows_equal_the_shared_reader_output() {
    on_main(|| {
        let sig =
            Signal::new_shared_payload(vec![action("one.txt"), action("two.txt"), action("three")]);
        // The ONE shared reader — the same function the native NSMenu rebuild
        // effect materialises through (crate::macos::menu).
        let expected: Vec<String> = MenuItem::submenu_dynamic("x", sig.clone())
            .submenu_dynamic_items()
            .expect("submenu_dynamic_items reads a SubmenuDynamic")
            .iter()
            .filter_map(|it| match it {
                MenuItem::Action { label, .. } => Some(label.peek()),
                _ => None,
            })
            .collect();

        let mut h = CascadeHarness::new(
            108_004,
            vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
        );
        assert_eq!(
            {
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
            },
            EventResult::Handled
        );
        assert_eq!(
            h.topmost_menu_labels(),
            expected,
            "the drawn cascade routes through the ONE shared materialisation \
             reader — its rows equal submenu_dynamic_items()'s"
        );
    })
}

// SEAM-TEST-TAXONOMY: cell=G108-W × L8; kind=mechanism-witness; mechanism=ArrowRight opens a highlighted drawn dynamic submenu (keyboard cascade parity with a static Submenu row)
#[test]
fn drawn_dynamic_submenu_opens_on_arrow_right() {
    on_main(|| {
        let sig = Signal::new_shared_payload(vec![action("a"), action("b")]);
        let mut h = CascadeHarness::new(
            108_005,
            vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
        );
        // ArrowDown highlights row 0 (the only selectable row), ArrowRight opens.
        assert_eq!(
            {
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
            },
            EventResult::Handled
        );
        assert_eq!(
            {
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
            },
            EventResult::Handled
        );
        assert_eq!(
            h.depth(),
            2,
            "ArrowRight cascades the highlighted dynamic submenu. AP#18: revert \
             the ArrowRight SubmenuDynamic arm → depth stays 1 → RED."
        );
        assert_eq!(
            h.topmost_menu_labels(),
            vec!["a".to_string(), "b".to_string()]
        );
    })
}
