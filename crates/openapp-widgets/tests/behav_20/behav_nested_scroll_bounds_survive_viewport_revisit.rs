//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ NESTED scroll content keeps its PAGE-COMPOSED bounds when an       ║
//! ║ incremental pass re-visits the outer viewport.                     ║
//! ║                                                                    ║
//! ║ The commit walk anchors each detached scroll-content root at its   ║
//! ║ viewport's already-accumulated rect (`out[scroll_id]`), so the     ║
//! ║ `scroll_content_roots` iteration is ORDER-SENSITIVE: an INNER      ║
//! ║ viewport (one living inside another content root) is only in `out` ║
//! ║ after its OUTER content root has been walked. The Phase-7.1        ║
//! ║ visit-scoped refresh (`retain` + `push`, shadow.rs reconcile)      ║
//! ║ MOVES a re-visited viewport's entry to the END of the vec — so a   ║
//! ║ layout-affecting dirty that re-visits the OUTER page viewport      ║
//! ║ (while the inner one stays clean) flips the order to               ║
//! ║ [inner, outer]: the inner content anchors at the DEFAULT zero rect ║
//! ║ and its widgets land in INNER-LOCAL space, thousands of px above   ║
//! ║ their on-screen position — the viewport clip culls them and the    ║
//! ║ list "disappears" (owner live report: pressing the Theme-Scope     ║
//! ║ card's toggle erased the Scrolling card's items; probe-verified    ║
//! ║ `SCROLL-ORDER-MISS ... order = [(inner), (outer)]`).               ║
//! ║                                                                    ║
//! ║ The witness pins the mechanism end-to-end: deep-scrolled page,     ║
//! ║ nested list, then a click on a toggle inside a `with_theme` band   ║
//! ║ (the layout-affecting dirty that re-visits the page viewport). The ║
//! ║ inner items' committed bounds MUST NOT move.                       ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-widgets \
//!   --test behav_nested_scroll_bounds_survive_viewport_revisit
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, ScrollPhase, UiEvent, WindowId};
use openapp_signals::{derived, Signal};
use openapp_style::ThemeSpec;
use openapp_widget::{Sizable, WidgetApp, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, scroll_area, text, toggle_button, with_theme, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};
/// Tall filler above the nested list — the page must be scrolled DEEP for the
/// default-rect anchor to displace the items out of the clip.
const FILLER_H: f32 = 4500.0;

fn collect(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect(arena, k, out);
    }
}

/// The committed rects of every `Text` whose solved rect sits BELOW the filler
/// (the inner list's items live in page-content space past `FILLER_H`).
fn deep_text_rects(
    h: &HeadlessHarness<WidgetApp>,
) -> Vec<(
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
    let arena = rt.arena();
    let mut ids = Vec::new();
    if let Some(root) = rt.root() {
        collect(&arena, root, &mut ids);
    }
    let mut out: Vec<(
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    )> = ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "Text")
                .unwrap_or(false)
        })
        .filter_map(|id| rt.bounds_for_test_support().get(id).map(|r| (id, r)))
        .filter(|(_, r)| r.origin.y > FILLER_H)
        .collect();
    out.sort_by_key(|(id, _)| id.raw().get());
    out
}

/// Committed center of the toggle button (for a coordinate-true click).
fn toggle_center(h: &HeadlessHarness<WidgetApp>) -> Point {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
    let arena = rt.arena();
    let mut ids = Vec::new();
    if let Some(root) = rt.root() {
        collect(&arena, root, &mut ids);
    }
    let id = ids
        .into_iter()
        .find(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "ToggleButton")
                .unwrap_or(false)
        })
        .expect("fixture: toggle not found");
    let r = rt
        .bounds_for_test_support()
        .get(id)
        .expect("fixture: toggle has no committed bounds");
    // Committed bounds are in page-CONTENT space; the click needs WINDOW
    // space — subtract the page scroll offset.
    let off = rt
        .published_child_scroll_for_test(rt.root().expect("root"))
        .unwrap_or(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0));
    Point::new(
        r.origin.x + r.size.width / 2.0 - off.x,
        r.origin.y + r.size.height / 2.0 - off.y,
    )
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-NEST × L8; kind=mechanism-witness; mechanism=an incremental pass that re-visits the OUTER page viewport must not re-anchor a clean INNER scroll-content root at the default rect — the inner items' committed bounds are pass-invariant
#[test]
fn nested_list_bounds_survive_toggle_relayout_at_deep_scroll() {
    on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let toggled: Signal<bool> = Signal::new(false);
            let app = WidgetApp::new_once({
                let toggled = toggled.clone();
                move || {
                    let mut items = column().gap(4.0);
                    for i in 1..=30 {
                        items = items.child(text(format!("Item {i}")));
                    }
                    let status = derived({
                        let toggled = toggled.clone();
                        move || {
                            if toggled.get() {
                                String::from("toggle is ON")
                            } else {
                                String::from("toggle is OFF")
                            }
                        }
                    });
                    let band = container()
                        .padding(openapp_geo::Insets {
                            top: 8.0,
                            left: 8.0,
                            bottom: 8.0,
                            right: 8.0,
                        })
                        .background(openapp_paint::Paint::Solid(Color::rgb(0x00, 0x7a, 0xff)))
                        .body(
                            column()
                                .gap(4.0)
                                .child(toggle_button("Latch", toggled))
                                .child(text(status)),
                        );
                    WidgetApp::root(scroll_area(
                        column()
                            .gap(16.0)
                            .child(container().height(Dimension::Px(FILLER_H)))
                            .child(
                                container()
                                    .height(Dimension::Px(220.0))
                                    .body(scroll_area(items).min_width(Dimension::Px(500.0))),
                            )
                            .child(with_theme(
                                ThemeSpec::for_surface(Color::rgb(0x00, 0x7a, 0xff)),
                                band,
                            )),
                    ))
                }
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = VIEW;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // Scroll DEEP (legacy notches — no gesture latch in play).
            for _ in 0..3 {
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos: openapp_geo::space::Point::new(300.0, 200.0),
                    delta_x: 0.0,
                    delta_y: 1600.0,
                    modifiers: Modifiers::NONE,
                    phase: ScrollPhase::Moved,
                });
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
            let before = deep_text_rects(&h);
            assert!(
                before.len() >= 20,
                "fixture: expected the inner list's items committed past the \
                 filler; found {}",
                before.len()
            );

            // The layout-affecting dirty: click the toggle (latch + status
            // text change), which re-visits the outer page viewport.
            let pos = toggle_center(&h);
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(
                toggled.peek(),
                "fixture: the toggle click did not land (state still false) — \
                 the relayout trigger never fired"
            );

            let after = deep_text_rects(&h);
            assert_eq!(
                before.len(),
                after.len(),
                "NESTED-SCROLL — the inner list's items must keep their \
                 page-composed committed bounds across the toggle's relayout \
                 pass; {} of {} slipped out of page space (re-anchored at the \
                 default rect — the order-sensitive scroll_content_roots walk).",
                before.len() - after.len(),
                before.len(),
            );
            for ((id_b, r_b), (id_a, r_a)) in before.iter().zip(after.iter()) {
                assert_eq!(id_b, id_a, "NESTED-SCROLL — item set changed");
                assert!(
                    (r_b.origin.y - r_a.origin.y).abs() <= 0.5
                        && (r_b.origin.x - r_a.origin.x).abs() <= 0.5,
                    "NESTED-SCROLL — item {} moved {:?} → {:?} across the \
                     unrelated toggle relayout",
                    id_b.raw().get(),
                    r_b,
                    r_a,
                );
            }
        });
    });
}
