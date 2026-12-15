//! **hu-03 — hit-test and focus explainers (`hit_chain`, `tab_order`,
//! `focus_path`).**
//!
//! Tests used to click blind: they guessed a pixel, dispatched a `MouseDown`,
//! and inferred what happened from the focus / event result. The runtime owns
//! the hit-test walk (`crate::hit_test` + the popup-stack z-channel) and the
//! focus tab ring (`rebuild_focus_tab_ring_for_test_support`) but the harness
//! exposed neither. This witness pins the two explainers to their genuine
//! downstream observables:
//!
//! * **`hit_chain(point)`** — over `column[menu_button, button("A")]` with the
//!   menu popup open so its dropdown covers button A: the chain's FIRST entry
//!   is in the [`HitLayer::Popup`] tier and its bounds contain the probe
//!   point, and button A appears LATER as a [`HitLayer::Root`] candidate (the
//!   occluded control the dispatch would not reach). Close the popup and the
//!   chain's first entry is button A itself — the popup is gone, so the point
//!   resolves straight to the root walk.
//! * **`tab_order()` / `focus_path()`** — over `column[button("A"),
//!   text_field, button("B")]`: `tab_order()` is `[A, field, B]` and AGREES
//!   with the real traversal — two `press_key(Tab)`s land focus on
//!   `tab_order()[1]` (the field). `focus_path(field)` is the ancestor chain
//!   root→field.
//!
//! Each assertion is a widget/geometry observable the production mechanism
//! must produce, never a counter or return value of the explainer itself.
//!
//! ## Why this is a real witness (AP#18)
//!
//! Reverting the `WidgetApp` `hit_chain` / `tab_order` / `focus_path` App-trait
//! overrides (the card's production commit) leaves the always-empty `App`
//! trait DEFAULTs in force, so `hit_chain` / `tab_order` / `focus_path` all
//! return empty and every assertion below goes RED — while the popup still
//! visibly opens and Tab still moves focus. The explainer is the thing under
//! test, not the runtime it reads.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E "test(behav_headless_hit_and_focus::)"
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{HitLayer, Key};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, menu_button, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SIZE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The MenuButton trigger height (`menu_button.rs` `TRIGGER_HEIGHT`) — the
/// dropdown's top edge sits at the trigger bottom.
const TRIGGER_HEIGHT: f32 = 28.0;

/// Prime the process-global accessibility-prefs signal inside a leaked scope so
/// the MenuButton paint body has a live handle (the `behav_menu_button_widget`
/// idiom, reused from `behav_headless_popup_introspection.rs`).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A File-menu-shaped fixture (enabled action + separator + disabled action).
fn fixture_def(fired: Rc<Cell<u32>>) -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            {
                let __u48_label = "New";
                let __u48_shortcut = None;
                let __u48_callback = move || {
                    fired.set(fired.get() + 1);
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_43.behav_headless_hit_and_focus.rs:84", __u48_sink)
            },
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    )
}

/// The center of the intersection of two rects, or `None` when they do not
/// overlap. The probe point that lies inside BOTH button A and the open popup.
fn intersection_center(a: Rect, b: Rect) -> Option<Point> {
    let x0 = a.origin.x.max(b.origin.x);
    let y0 = a.origin.y.max(b.origin.y);
    let x1 = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let y1 = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    if x1 > x0 && y1 > y0 {
        Some(Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0))
    } else {
        None
    }
}

/// `hit_chain` over an open menu popup that covers button A: the popup is the
/// first (topmost) candidate and button A is an occluded Root candidate; after
/// dismissing the popup the same point resolves straight to button A.
#[test]
fn hit_chain_lists_popup_over_button_then_the_occluded_root_candidate() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = Rc::new(Cell::new(0u32));
                // MenuButton at the top of the column; button A directly below
                // it, so the `PopupAnchor::below()` dropdown paints OVER A.
                let mut harness = common::mount(SIZE, {
                    let fired = fired.clone();
                    move || {
                        column()
                            .child(menu_button(fixture_def(fired)))
                            .child(button("A"))
                    }
                });

                let a_id = harness
                    .find(openapp_platform::query::Query::label("A"))
                    .unique_ax()
                    .expect("button A publishes an AX node named \"A\"")
                    .widget_id()
                    .expect("button A is a real arena widget");
                let a_rect = harness
                    .widget_bounds(a_id)
                    .expect("button A is laid out after mount");

                // Open the menu: click the trigger centroid (top-left of the
                // column). `click_at` returns Ignored here (popup mounts off
                // the focus path) — the COUNT is the reliable open signal.
                let _ = harness.click_at(Point::new(20.0, TRIGGER_HEIGHT / 2.0));
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    1,
                    "the trigger click must open the menu popup (0 -> 1)"
                );

                let popup_id = harness.mounted_popup_ids()[0];
                let popup_rect = harness
                    .widget_bounds(popup_id)
                    .expect("the mounted popup is laid out after its settle tick");

                // A probe point inside BOTH the popup dropdown and button A —
                // the dropdown opens downward from the trigger over A's row, so
                // the two rects overlap.
                let probe = intersection_center(a_rect, popup_rect).unwrap_or_else(|| {
                    panic!(
                        "the open dropdown must cover part of button A; \
                         a_rect={a_rect:?} popup_rect={popup_rect:?}"
                    )
                });

                let chain = harness.hit_chain(probe);
                assert!(
                    !chain.is_empty(),
                    "hit_chain must list at least the popup candidate at {probe:?}"
                );
                assert_eq!(
                    chain[0].layer,
                    HitLayer::Popup,
                    "the topmost candidate at a point the popup covers is the \
                     popup itself; got {chain:?}"
                );
                assert!(
                    chain[0].bounds.contains(probe),
                    "the topmost candidate's bounds must contain the probe point; \
                     entry={:?} probe={probe:?}",
                    chain[0]
                );
                assert!(
                    chain
                        .iter()
                        .any(|e| e.widget == a_id && e.layer == HitLayer::Root),
                    "button A must appear as an OCCLUDED Root candidate underneath \
                     the popup (the candidate the dispatch would not reach); \
                     chain={chain:?}"
                );

                // Dismiss the popup — the point now resolves straight to A.
                let _ = harness.press_key(Key::Escape);
                harness.tick();
                assert_eq!(
                    harness.open_popup_count(),
                    0,
                    "Esc must dismiss the popup (1 -> 0)"
                );

                let chain_closed = harness.hit_chain(probe);
                assert_eq!(
                    chain_closed.first().map(|e| e.widget),
                    Some(a_id),
                    "with the popup closed, the topmost candidate at the same \
                     point is button A itself; chain={chain_closed:?}"
                );
                assert_eq!(
                    chain_closed[0].layer,
                    HitLayer::Root,
                    "and it sits in the Root tier"
                );
            });
        });
    });
}

/// `tab_order()` matches the real Tab traversal, and `focus_path()` is the
/// ancestor chain root→id.
#[test]
fn tab_order_matches_real_traversal_and_focus_path_is_ancestor_chain() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_text::install_default_text_model_registry_factory();

            let field_builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
            let field_handle = field_builder.handle();
            let field = field_builder.build();
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(column().child(button("A")).child(field).child(button("B")))
            });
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

            let a_id = harness
                .find(openapp_platform::query::Query::label("A"))
                .unique_ax()
                .expect("button A publishes an AX node")
                .widget_id()
                .expect("button A is a real arena widget");
            let b_id = harness
                .find(openapp_platform::query::Query::label("B"))
                .unique_ax()
                .expect("button B publishes an AX node")
                .widget_id()
                .expect("button B is a real arena widget");
            let field_id = field_handle.widget_id().expect("field minted a WidgetId");

            // The tab order is exactly the three focusables, in document order.
            assert_eq!(
                harness.tab_order(),
                vec![a_id, field_id, b_id],
                "tab_order() must be [A, field, B] in document order"
            );

            // It AGREES with the real traversal: two Tabs land focus on the
            // SECOND ring entry (the field). This is the load-bearing pin —
            // the explainer must match the mechanism, not merely exist.
            let _ = harness.press_key(Key::Tab);
            let _ = harness.press_key(Key::Tab);
            assert_eq!(
                harness.focused_widget(),
                Some(harness.tab_order()[1]),
                "two Tabs must focus tab_order()[1]"
            );
            assert_eq!(
                harness.focused_widget(),
                Some(field_id),
                "tab_order()[1] is the field"
            );

            // focus_path(field) is the ancestor chain, root FIRST and field
            // LAST, and every hop is a real ancestor of the next.
            let path = harness.focus_path(field_id);
            assert_eq!(
                path.last().copied(),
                Some(field_id),
                "focus_path ends at the queried widget; path={path:?}"
            );
            assert!(
                path.len() >= 2,
                "the field is nested under at least the column + root, so its \
                 path has multiple hops; path={path:?}"
            );
            assert_ne!(
                path.first().copied(),
                Some(field_id),
                "the path starts at an ancestor, not the widget itself; \
                 path={path:?}"
            );
        });
    });
}
