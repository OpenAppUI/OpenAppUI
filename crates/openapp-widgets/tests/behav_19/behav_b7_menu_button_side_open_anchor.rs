//! **CARD B7 (GAPS G84) — `MenuButton` owns its `Menu` privately; the app
//! reaches the dropdown ONLY through the trigger's public surface.**
//!
//! The G67 side-open seam (`Menu::cursor_signal` + `Menu::row_anchor_rect`)
//! shipped reachable only via `Runtime::arena()` + downcast to `Menu` — dead
//! public API for an app that mounts through a `MenuButton` (which builds a fresh
//! `Menu` per open and never hands it back). B7 closes that with ONE reactive,
//! button-owned surface:
//!
//!   `MenuButton::highlighted_row_anchor_signal() -> Signal<Option<(usize, Rect)>>`
//!
//! and threads the B6 part builders through the trigger. Every witness here
//! drives the LIVE production path (a real `Runtime` → hit-test → dispatch →
//! popup stack) and reaches the dropdown through the `MenuButton` PUBLIC API
//! ONLY — no `arena()`, no `downcast_ref::<Menu>()`. That is the point of the
//! card: the app never touches the private menu.
//!
//! # What it pins (band-aid-immune, RELATIONAL — not absolute pixels)
//!
//! 1. **closed ⇒ `None`** — before an open, and after an open with no hovered
//!    row, the surface reads `None`.
//! 2. **hovered row ⇒ `Some((idx, rect))`** — hovering a selectable row makes
//!    the surface name THAT row's index and its WINDOW-LOCAL band. The band's
//!    top tracks the ACCUMULATED (post-F3 non-uniform) row tops: the row below a
//!    compact separator sits `ITEM_H + SEP_H` lower than the first row, NOT a
//!    uniform `2·ITEM_H` (a uniform-slot wrong fix re-REDs the delta), and both
//!    rows span the full menu width at the same left edge.
//! 3. **close ⇒ `None`** — Esc (any dismissal route) resets the surface.
//! 4. **survives menu rebuild** — the trigger rebuilds a fresh `Menu` on every
//!    open; the SAME button signal re-tracks the new menu (open→hover→Some;
//!    close→None; RE-open→hover→Some), because the cell is the button's.
//! 5. **consumer end-to-end** — an app mounts its OWN peer `Popup<W>` anchored at
//!    `AtPoint(rect.right, rect.top)` read straight off the public signal — the
//!    "Insert ▸ Table" side-open, through the public API with no arena/downcast.
//! 6. **menu part builders reach the dropdown paint** — `menu_panel_style`
//!    (SURFACE) + `menu_separator_style` (HAIRLINE) threaded through the trigger
//!    reach the OPENED dropdown's paint; an un-styled trigger paints neither
//!    override color.
//!
//! # AP#18 revert-replay arms
//! - Revert the `root_effect` bridge in `MenuButton::build_menu_popup` → 1/2/4/5
//!   re-RED (the surface never leaves `None`).
//! - Revert the `hot_for_dismiss.set(None)` on_dismiss reset → 3 re-REDs (the
//!   surface keeps the last hovered row after close).
//! - Revert the `.panel_style(..)/.separator_style(..)` threading in
//!   `build_menu_popup` → 6 re-REDs (the styled dropdown equals the default).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::{HairlineStyle, PaintCtx, Popup, Renderable, Runtime, SurfaceStyle, Widget};
use openapp_widgets::{menu_button, MenuButton};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface comfortably fitting the trigger + its dropdown (Menu width 200).
const SURFACE: Size = Size {
    width: 360.0,
    height: 320.0,
};
/// Trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;
/// Panel top content inset (`menu_chrome::MENU_PANEL_INSET_Y`) — the band above
/// row 0.
const PANEL_INSET_Y: f32 = 4.0;
/// Label-bearing row height (`menu_widget.rs` `MENU_ITEM_ROW_HEIGHT`).
/// The stock Small row (the Small row type × the density).
fn item_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
/// Compact separator row height (`menu_widget.rs` `MENU_SEPARATOR_ROW_HEIGHT`).
const SEP_H: f32 = 12.0;
/// v0.1 fixed menu width (`Menu::layout` 200px NSMenu default).
const MENU_WIDTH: f32 = 200.0;

const RED: Color = Color::rgba(0xC8, 0x32, 0x64, 0xFF);
const GREEN: Color = Color::rgba(0x22, 0xB0, 0x55, 0xFF);

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked scope so paint bodies reading the prefs signal have a live
/// handle (the `behav_menu_button_widget` helper verbatim).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Fixture: a selectable action (row 0), a SEPARATOR (row 1, not selectable), a
/// selectable action BELOW the separator (row 2), and a selectable submenu
/// trigger (row 3) — the "Insert ▸ Table" shape. The row below the separator
/// exercises the accumulated non-uniform tops.
fn fixture_def() -> MenuDef {
    MenuDef::new(
        "Insert",
        vec![
            MenuItem::item("Text", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_b7_menu_button_side_open_anchor.rs:111", openapp_signals::Event::new()),
            MenuItem::separator(),
            MenuItem::item("Image", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_b7_menu_button_side_open_anchor.rs:113", openapp_signals::Event::new()),
            MenuItem::submenu(MenuDef::new(
                "Table",
                vec![MenuItem::item("Rows…", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_b7_menu_button_side_open_anchor.rs:116", openapp_signals::Event::new())],
            )),
        ],
    )
}

/// Mount the `MenuButton` inside a column (so the trigger gets its intrinsic
/// rect and `PopupAnchor::below()` resolves against a real trigger rect) and run
/// one layout+paint tick so the trigger bounds are cached for the hit-test.
fn mount(seed: u64, mb: MenuButton) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = rt.scope_run(|| openapp_widgets::column().child(mb));
    let (id, _h) = rt.insert_dyn_scoped(Box::new(root));
    rt.set_root(id);
    let mut painter = MockPainter::new();
    rt.tick(&[], SURFACE, &mut painter);
    rt
}

// One full settle frame (tick reconcile + layout + a forced overlay paint) — a
// freshly-mounted popup can be damage-gated out of `tick`'s paint, so paint the
// overlay explicitly, mirroring `behav_menu_button_widget::settle`. Returns the
// painter so a caller can inspect the dropdown fills.
// w6-06b5: explicit low-level frame phases replace the local settle wrapper.

/// The trigger centroid (root laid out at the origin, trigger at the column top).
fn trigger_center() -> Point {
    Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

/// A window point in the vertical MIDDLE of dropdown row `row` — the popup's top
/// edge sits at the trigger bottom, then the panel inset, then the accumulated
/// per-type tops.
fn menu_row_center(row: usize) -> Point {
    // Heights of the fixture rows above `row` (action, separator, action, submenu).
    let heights: [f32; 4] = [item_h(), SEP_H, item_h(), item_h()];
    let above: f32 = heights[..row].iter().sum();
    Point::new(
        20.0,
        TRIGGER_HEIGHT + PANEL_INSET_Y + above + heights[row] / 2.0,
    )
}

/// Open the trigger's menu (click + settle) and assert the 0 → 1 popup-stack
/// transition, so the dropdown body is laid out + painted and its rows are
/// hit-testable.
fn open_menu(rt: &mut Runtime) {
    assert_eq!(
        rt.popup_stack_depth(),
        0,
        "harness: stack empty before open"
    );
    {
        let __w606_input_0 = &mut *rt;
        let __w606_input_1 = trigger_center();
        let rt: &mut Runtime = __w606_input_0;
        let p: Point = __w606_input_1;

        {
            let __w606_input_0 = &mut *(rt);
            let __w606_input_1 = p;
            let rt: &mut Runtime = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    assert_eq!(
        rt.popup_stack_depth(),
        1,
        "harness: a trigger click must mount the dropdown"
    );
    {
        let rt: &mut Runtime = &mut *(rt);
        let mut painter = MockPainter::new();
        rt.tick(&[], SURFACE, &mut painter);
        rt.layout(SURFACE);
        rt.paint(&mut painter as &mut dyn Painter);
        painter
    };
}

// ── 1 + 2 + 5 — the reactive anchor surface, hover-driven ──────────────────

#[test]
fn hovered_row_publishes_index_and_window_local_anchor() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def());
                // Grab the app-facing surface BEFORE mounting (the app wires its
                // side-popup to this handle once; it survives every rebuild).
                let anchor = mb.highlighted_row_anchor_signal();

                // Closed: nothing hot.
                assert!(
                    anchor.peek().is_none(),
                    "B7 — a closed trigger's highlighted_row_anchor_signal() must be None"
                );

                let mut rt = mount(0xB7_10, mb);
                open_menu(&mut rt);
                // Opened, no hover yet: still None (the root menu starts with no
                // highlight).
                assert!(
                    anchor.peek().is_none(),
                    "B7 — an open-but-unhovered dropdown has no hot row (None)"
                );

                // Hover the first selectable row (row 0).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                let (i0, r0) = anchor
                    .peek()
                    .expect("B7 — hovering row 0 must publish Some((0, rect))");
                let r0 = rt
                    .resolve_popup_region_for_test(&r0)
                    .expect("mounted row 0 region");
                assert_eq!(i0, 0, "B7 — the surface must name the hovered row index");
                assert_eq!(
                    r0.size.width, MENU_WIDTH,
                    "B7 — the anchor band spans the full menu width"
                );

                // Hover the selectable row BELOW the compact separator (row 2).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(2);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                let (i2, r2) = anchor
                    .peek()
                    .expect("B7 — hovering row 2 must publish Some((2, rect))");
                let r2 = rt
                    .resolve_popup_region_for_test(&r2)
                    .expect("mounted row 2 region");
                assert_eq!(
                    i2, 2,
                    "B7 — the surface re-tracks to the newly hovered row index"
                );

                // RELATIONAL invariant (band-aid-immune): row 2 sits `item_h()`+SEP_H
                // below row 0 — the accumulated NON-uniform tops, NOT 2·`item_h()`. A
                // uniform-slot regression yields 48, not 36.
                assert_eq!(
                    r2.origin.y - r0.origin.y,
                    item_h() + SEP_H,
                    "B7 — the row below the separator anchors at the accumulated \
                     top (a row + a separator), not a uniform 2 rows; got Δ{}",
                    r2.origin.y - r0.origin.y
                );
                assert_eq!(
                    r2.origin.x, r0.origin.x,
                    "B7 — every row band shares the menu's left edge"
                );
                assert_eq!(
                    r2.size.width, MENU_WIDTH,
                    "B7 — the row-2 band spans the full menu width"
                );

                // 5 — consumer end-to-end: an app mounts its OWN peer Popup<W>
                // anchored at the row's right edge / top, read straight off the
                // public signal (no arena, no downcast).
                let (_, region) = anchor.peek().expect("row 2 still hot");
                let rect = rt
                    .resolve_popup_region_for_test(&region)
                    .expect("native row band");
                let point_region = region.trailing_point();
                let point = rt
                    .resolve_popup_region_for_test(&point_region)
                    .expect("native trailing attachment");
                let picker: Popup = Popup::new(CellGridSizer)
                    .anchor_region(point_region)
                    .dismiss_on_outside_click(true);
                assert_eq!(
                    point.origin.x,
                    rect.origin.x + MENU_WIDTH,
                    "B7 — peer picker side-opens at the row's right edge"
                );
                assert_eq!(
                    point.origin.y, rect.origin.y,
                    "B7 — aligned with the hovered row's top"
                );
                let origin =
                    openapp_widget::OverlayOrigin::Node(rt.root().expect("mounted menu trigger"));
                let peer = rt.push_popup(picker, origin);
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                assert_eq!(
                    rt.popup_stack_topmost_id(),
                    Some(peer),
                    "the descriptor installs a real peer popup"
                );
            });
        });
    });
}

// ── 3 + 4 — close resets to None; the surface survives menu rebuilds ────────

#[test]
fn close_resets_and_signal_survives_menu_rebuild() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def());
                let anchor = mb.highlighted_row_anchor_signal();
                let mut rt = mount(0xB7_11, mb);

                // Open #1 → hover → Some.
                open_menu(&mut rt);
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                assert!(
                    anchor.peek().is_some(),
                    "B7 — open #1: hovering a row publishes an anchor"
                );

                // Esc closes → None (the on_dismiss reset, every route).
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "harness: Esc dismisses the dropdown"
                );
                assert!(
                    anchor.peek().is_none(),
                    "B7 — a closed dropdown resets the anchor surface to None \
                     (reverting the on_dismiss reset re-REDs this)"
                );

                // Open #2 rebuilds a FRESH Menu; the SAME button signal re-tracks
                // it — hover a DIFFERENT row and read the new anchor.
                rt.focus_mut().focus_next();
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "harness: the trigger re-opens after close"
                );
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = menu_row_center(2);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                let (idx, _rect) = anchor.peek().expect(
                    "B7 — the button-owned signal must re-track the REBUILT menu \
                     on the second open",
                );
                assert_eq!(
                    idx, 2,
                    "B7 — the re-tracked surface names the row hovered in the \
                     second, freshly-built menu"
                );
            });
        });
    });
}

// ── 6 — the B6 menu part builders reach the OPENED dropdown's paint ─────────

/// All solid fills painted this frame, as colors.
fn solid_fill_colors(mock: &MockPainter) -> Vec<Color> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            openapp_paint::test_support::mock::PaintCall::FillRect { paint, .. }
            | openapp_paint::test_support::mock::PaintCall::FillRrect { paint, .. } => {
                paint_solid_color(paint)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn menu_part_builders_reach_the_dropdown_paint() {
    on_main(|| {
        with_primed_prefs(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let scope = SignalScope::new();
            scope.run(|| {
                // Default trigger — the dropdown paints neither override color.
                let mut default_rt = mount(0xB7_12, menu_button(fixture_def()));
                open_menu(&mut default_rt);
                let default_paint = {
                    let rt: &mut Runtime = &mut default_rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                let default_colors = solid_fill_colors(&default_paint);
                assert!(
                    !default_colors.contains(&RED),
                    "harness: the un-styled dropdown paints no RED panel"
                );
                assert!(
                    !default_colors.contains(&GREEN),
                    "harness: the un-styled dropdown paints no GREEN separator"
                );

                // Styled trigger — panel SURFACE (RED) + separator HAIRLINE (GREEN)
                // threaded THROUGH the MenuButton into the privately-built menu.
                let styled = menu_button(fixture_def())
                    .menu_panel_style(SurfaceStyle::new().background(Paint::Solid(RED)))
                    .menu_separator_style(HairlineStyle::new().color(GREEN).thickness(3.0));
                let mut styled_rt = mount(0xB7_13, styled);
                open_menu(&mut styled_rt);
                let styled_paint = {
                    let rt: &mut Runtime = &mut styled_rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                    painter
                };
                let styled_colors = solid_fill_colors(&styled_paint);
                assert!(
                    styled_colors.contains(&RED),
                    "B7 — MenuButton::menu_panel_style must reach the opened \
                     dropdown's panel paint (RED fill absent; reverting the \
                     panel_style threading in build_menu_popup re-REDs this)"
                );
                assert!(
                    styled_colors.contains(&GREEN),
                    "B7 — MenuButton::menu_separator_style must reach the opened \
                     dropdown's separator paint (GREEN hairline absent)"
                );
            });
        });
    });
}

/// A trivial custom-content widget standing in for the app's cell-grid sizer.
struct CellGridSizer;
impl Renderable for CellGridSizer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CellGridSizer {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 160.0,
            height: 120.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CellGridSizer"
    }
}
