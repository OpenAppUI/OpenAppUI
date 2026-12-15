//! **`SplitButton` behavioral witnesses — the two-action toolbar control
//! (`split_button.rs`): a latching primary + a caret that opens a command
//! menu.**
//!
//! Every test drives a REAL production path (the live `Runtime` arena →
//! hit-test / focus / key dispatch → popup stack) and asserts band-aid-immune
//! downstream observables: the registered child ids + types, the per-child
//! `accessibility()` nodes, the bound state signal, the fired-action counter,
//! and the `popup_stack_depth()` / recorded-paint transitions.
//!
//! Grouped: **structure**, **accessibility** (incl. the forgotten-label
//! never-unnamed guarantee), **pointer behavior**, **keyboard behavior**,
//! **reactive**, and **paint**.
//!
//! Run (single named target; the crate's own `__test-support` feature is auto-on
//! via the self dev-dep, so no `--features` flag is needed):
//! ```text
//! cargo test -p openapp-widgets --test behav_split_button_widget
//! ```

#![forbid(unsafe_code)]

use crate::menu_recorder::MenuRecorder;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Icon, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AccessibilityNode, Runtime};
use openapp_widgets::Accessible as _;
use openapp_widgets::{split_button, SplitButton};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A surface comfortably fitting the control + its dropdown.
const SURFACE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The menu row height (`menu_widget.rs` `MENU_ITEM_ROW_HEIGHT`).
const MENU_ROW_HEIGHT: f32 = 24.0;

// ─────────────────────────────── fixtures ───────────────────────────────

/// Prime the process-global accessibility-preferences signal inside a leaked
/// scope (the `behav_menu_button_widget` helper verbatim) so paint bodies that
/// read the prefs signal have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// A minimal REAL icon (carrying NO baked `semantic_name` — a raw user SVG) so
/// the primary `ToggleButton` reserves a non-zero content box (a hit target)
/// even under the mock painter, and the forgotten-label a11y tests exercise the
/// worst case (no icon name to fall back on).
fn raw_icon() -> Icon {
    Icon::template(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#,
    )
    .expect("fixture: the test SVG must parse into a renderable icon")
}

/// A List-style fixture menu labeled "List style"; the first action bumps
/// `fired`.
fn fixture_menu(fired: Rc<MenuRecorder>) -> MenuDef {
    openapp_signals::SignalRuntime::flush();
    MenuDef::new(
        "List style",
        vec![
            MenuItem::item(
                "Bulleted",
                None,
                "test.split-button.bulleted",
                fired.event(),
            ),
            MenuItem::item(
                "Numbered",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_36.behav_split_button_widget.rs:83",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

/// A fixture menu with an EMPTY label — the genuinely-contentless edge.
fn menu_no_label() -> MenuDef {
    MenuDef::new(
        "",
        vec![MenuItem::item(
            "Bulleted",
            None,
            "u48.fixture.crates.openapp-widgets.tests.behav_36.behav_split_button_widget.rs:90",
            openapp_signals::Event::new(),
        )],
    )
}

// ─────────────────────────────── harness ───────────────────────────────

/// Mount the SplitButton inside a column (the realistic toolbar shape — the
/// control gets its INTRINSIC rect, not the whole-viewport root) and drive one
/// layout+paint tick so the child bounds commit into the sidecar.
fn mount(seed: u64, sb: SplitButton) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = runtime.scope_run(|| openapp_widgets::column().child(sb));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
    runtime
}

// One full settle frame (tick reconcile + layout + a forced overlay paint) so
// a freshly-mounted popup body is laid out + painted and its rows become
// hit-testable (the `behav_menu_button_widget` `settle` idiom).
// w6-06b5: explicit low-level frame phases replace the local settle wrapper.

/// Mount + capture a full frame's paint calls. A warm-up `tick` commits the
/// child bounds into the sidecar (the divider reads the disclosure's committed
/// left edge, which is a frame behind), THEN a root-paint-dirty forces an
/// un-gated whole-window repaint — so the wrapper's pill + divider AND both
/// children's content all land in the returned mock.
fn mount_capturing(seed: u64, sb: SplitButton) -> Vec<PaintCall> {
    mount_capturing_painter(seed, sb).calls
}

fn mount_capturing_painter(seed: u64, sb: SplitButton) -> MockPainter {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = runtime.scope_run(|| openapp_widgets::column().child(sb));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut warm = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut warm);
    runtime.layout(SURFACE);
    runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter
}

/// Recover `(split_id, primary_id, disclosure_id)`: the column root's single
/// child is the SplitButton; its three children are the primary (index 0), the
/// separator Divider (index 1), then the disclosure (index 2).
fn ids(rt: &Runtime) -> (WidgetId, WidgetId, WidgetId) {
    let (split, kids) = split_children(rt);
    (split, kids[0], kids[2])
}

/// `(split_id, [primary, divider, disclosure])`.
fn split_children(rt: &Runtime) -> (WidgetId, Vec<WidgetId>) {
    let arena = rt.arena();
    let root = rt.root().expect("runtime root must be set");
    let mut roots = Vec::new();
    arena.get(root).unwrap().children(&mut roots);
    let split = *roots.first().expect("the column must own the SplitButton");
    let mut kids = Vec::new();
    arena.get(split).unwrap().children(&mut kids);
    assert_eq!(
        kids.len(),
        3,
        "SplitButton must register THREE arena children (primary + divider + \
         disclosure); got {}",
        kids.len()
    );
    (split, kids)
}

/// The `type_name()` of an arena node.
fn type_name_of(rt: &Runtime, id: WidgetId) -> &'static str {
    rt.arena().get(id).unwrap().type_name()
}

/// The `accessibility()` node of an arena node (panics if absent).
fn a11y_of(rt: &Runtime, id: WidgetId) -> AccessibilityNode {
    // The node AS PUBLISHED (w5-160: the halves' names are declared through
    // `Accessible` and folded in by the runtime).
    crate::common::published_node(rt, id).expect("node must publish an accessibility node")
}

/// The committed rect of `id` from the runtime's bounds sidecar.
fn rect_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("id {id:?} must have a committed rect in the sidecar"))
}

fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Cycle Tab focus until `target` is the focused widget (bounded), so a
/// keyboard test drives the intended half regardless of focus-order drift.
fn focus_on(rt: &mut Runtime, target: WidgetId) {
    for _ in 0..8 {
        if rt.focus().focused().map(|h| h.id()) == Some(target) {
            return;
        }
        rt.focus_mut().focus_next();
    }
    panic!("could not focus {target:?} within the focus ring");
}

// ═══════════════════════════════ structure ═══════════════════════════════

/// The composite registers three arena children, in flex order: a
/// `ToggleButton` primary, a `Divider` separator, then a `MenuButton`
/// disclosure — and the middle `Divider` is a11y-transparent (adds no AT node),
/// so the accessible surface is still exactly the two interactive halves.
#[test]
fn registers_toggle_divider_menu_button_children() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B01,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_split, kids) = split_children(&rt);
                assert_eq!(
                    type_name_of(&rt, kids[0]),
                    "ToggleButton",
                    "child 0 must be the chromeless ToggleButton primary"
                );
                assert_eq!(
                    type_name_of(&rt, kids[1]),
                    "Divider",
                    "child 1 must be the separator Divider"
                );
                assert_eq!(
                    type_name_of(&rt, kids[2]),
                    "MenuButton",
                    "child 2 must be the chromeless caret MenuButton"
                );
                assert!(
                    rt.arena().get(kids[1]).unwrap().accessibility().is_none(),
                    "the separator Divider must be a11y-transparent (no AT node)"
                );
            });
        });
    });
}

/// The wrapper publishes NO node of its own — the two children are the
/// accessible surface (a hard-coded `Some(_)` re-REDs).
#[test]
fn wrapper_is_a11y_transparent() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B02,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (split, _p, _d) = ids(&rt);
                assert!(
                    rt.arena().get(split).unwrap().accessibility().is_none(),
                    "SplitButton wrapper must be a11y-transparent (None)."
                );
            });
        });
    });
}

// ═══════════════════════════ accessibility ═══════════════════════════

/// Primary → checkable Button; disclosure → Button carrying `expanded`.
#[test]
fn children_announce_button_roles_with_checked_and_expanded() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B03,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_s, primary, disclosure) = ids(&rt);
                let p = a11y_of(&rt, primary);
                assert_eq!(p.role, AxRole::Button, "primary announces as a Button");
                assert_eq!(
                    p.state.checked,
                    Some(openapp_widget::AxToggle::Off),
                    "primary exposes its latch as `checked` (Some(false) off)"
                );
                let d = a11y_of(&rt, disclosure);
                assert_eq!(d.role, AxRole::Button, "disclosure announces as a Button");
                assert_eq!(
                    d.state.expanded,
                    Some(false),
                    "disclosure exposes `expanded` (Some(false) when closed)"
                );
            });
        });
    });
}

/// The primary's `checked` tracks the bound state (true when on).
#[test]
fn primary_checked_reflects_state_on() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B04,
                    split_button(Signal::new(true), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_s, primary, _d) = ids(&rt);
                assert_eq!(
                    a11y_of(&rt, primary).state.checked,
                    Some(openapp_widget::AxToggle::On),
                    "a `state = true` primary must announce `checked = Some(true)`"
                );
            });
        });
    });
}

/// The disclosure's `expanded` flips to `Some(true)` once the menu is open.
#[test]
fn disclosure_expanded_flips_true_when_menu_open() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let mut rt = mount(
                    0x5B05,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_s, _p, disclosure) = ids(&rt);
                assert_eq!(a11y_of(&rt, disclosure).state.expanded, Some(false));
                let d = center(rect_of(&rt, disclosure));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = d;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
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
                    a11y_of(&rt, disclosure).state.expanded,
                    Some(true),
                    "opening the menu must flip the disclosure's `expanded` to \
                     Some(true) (has-popup live state)."
                );
            });
        });
    });
}

/// `.disabled(true)` is carried into BOTH children's a11y state.
#[test]
fn disabled_carried_into_both_a11y_nodes() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B06,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .disabled(true),
                );
                let (_s, primary, disclosure) = ids(&rt);
                assert!(
                    a11y_of(&rt, primary).state.disabled,
                    "a disabled SplitButton must mark the primary node disabled"
                );
                assert!(
                    a11y_of(&rt, disclosure).state.disabled,
                    "a disabled SplitButton must mark the disclosure node disabled"
                );
            });
        });
    });
}

/// **Forgotten primary label:** with NO `.accessibility_label(..)` and a raw
/// SVG icon (no baked name), the primary still announces the MenuDef label —
/// never an empty name.
#[test]
fn primary_named_from_menu_label_when_label_forgotten() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B07,
                    // No .accessibility_label; raw icon carries no semantic_name.
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_s, primary, _d) = ids(&rt);
                assert_eq!(
                    a11y_of(&rt, primary).name.as_deref(),
                    Some("List style"),
                    "a forgotten primary label must fall back to the MenuDef \
                     label — the primary is NEVER unnamed."
                );
            });
        });
    });
}

/// **Forgotten caret label:** with NO `.menu_accessibility_label(..)` the caret
/// announces "Show options" — never the raw "▾" glyph.
#[test]
fn disclosure_named_show_options_when_label_forgotten() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B08,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_s, _p, disclosure) = ids(&rt);
                let name = a11y_of(&rt, disclosure).name;
                assert_eq!(
                    name.as_deref(),
                    Some("Show options"),
                    "a forgotten caret label must default to \"Show options\""
                );
                assert_ne!(
                    name.as_deref(),
                    Some("\u{25BE}"),
                    "the caret must NEVER announce its raw glyph"
                );
            });
        });
    });
}

/// An explicit `.accessibility_label(..)` overrides the menu-label default.
#[test]
fn explicit_primary_label_overrides_menu_default() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B09,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .accessibility_label("List"),
                );
                let (_s, primary, _d) = ids(&rt);
                assert_eq!(
                    a11y_of(&rt, primary).name.as_deref(),
                    Some("List"),
                    "an explicit primary label must win over the menu-label default"
                );
            });
        });
    });
}

/// An explicit `.menu_accessibility_label(..)` overrides the "Show options"
/// default.
#[test]
fn explicit_menu_label_overrides_default() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B0A,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .menu_accessibility_label("More list styles"),
                );
                let (_s, _p, disclosure) = ids(&rt);
                assert_eq!(
                    a11y_of(&rt, disclosure).name.as_deref(),
                    Some("More list styles"),
                    "an explicit caret label must win over the default"
                );
            });
        });
    });
}

/// The genuinely-contentless edge: an EMPTY MenuDef label + forgotten primary
/// label leaves the primary unnamed — but the caret is STILL "Show options"
/// (independent default), so the control is never fully silent.
#[test]
fn empty_menu_label_leaves_primary_unnamed_but_caret_named() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let rt = mount(
                    0x5B0B,
                    split_button(Signal::new(false), menu_no_label()).icon(raw_icon()),
                );
                let (_s, primary, disclosure) = ids(&rt);
                // The primary falls through to ToggleButton's `Some("")` (a
                // truly-contentless control the a11y audit flags) — documented,
                // not a crash.
                let pname = a11y_of(&rt, primary).name;
                assert!(
                    pname.as_deref().unwrap_or("").is_empty(),
                    "with BOTH the menu label and the a11y label omitted the \
                     primary is unnamed (documented contentless edge); got {pname:?}"
                );
                assert_eq!(
                    a11y_of(&rt, disclosure).name.as_deref(),
                    Some("Show options"),
                    "the caret's default is independent of the menu label"
                );
            });
        });
    });
}

// ═══════════════════════════ pointer behavior ═══════════════════════════

/// A click in the PRIMARY half flips the bound state and does NOT open the menu.
#[test]
fn primary_click_toggles_and_does_not_open_menu() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let mut rt = mount(
                    0x5B10,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new())).icon(raw_icon()),
                );
                let (_s, primary, _d) = ids(&rt);
                let c = center(rect_of(&rt, primary));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = c;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert!(state.peek(), "a primary click must flip the bound latch");
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "clicking the PRIMARY half must NOT open the menu"
                );
            });
        });
    });
}

/// A click in the DISCLOSURE half opens the menu and does NOT toggle.
#[test]
fn disclosure_click_opens_menu_and_does_not_toggle() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let mut rt = mount(
                    0x5B11,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new())).icon(raw_icon()),
                );
                let (_s, _p, disclosure) = ids(&rt);
                let d = center(rect_of(&rt, disclosure));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = d;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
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
                    "clicking the caret must mount the MenuDef popup (0 → 1)"
                );
                assert!(!state.peek(), "clicking the caret must NOT toggle");
            });
        });
    });
}

/// `on_toggle` fires with the POST-toggle value on each primary activation.
#[test]
fn on_toggle_fires_with_post_toggle_value() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let (seen, _watch) = common::watch_changes(&state);
                let mut rt = mount(
                    0x5B12,
                    split_button(state, fixture_menu(MenuRecorder::new())).icon(raw_icon()),
                );
                let (_s, primary, _d) = ids(&rt);
                let c = center(rect_of(&rt, primary));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = c;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = c;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    &*seen.borrow(),
                    &[true, false],
                    "on_toggle must fire with the post-toggle value on each click"
                );
            });
        });
    });
}

/// Opening via the caret then clicking an enabled row fires the action once AND
/// closes the menu (the MenuButton close-on-activate substrate).
#[test]
fn menu_action_fires_and_closes_on_activate() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let fired = MenuRecorder::new();
                let mut rt = mount(
                    0x5B13,
                    split_button(Signal::new(false), fixture_menu(fired.clone())).icon(raw_icon()),
                );
                let (_s, _p, disclosure) = ids(&rt);
                let d = rect_of(&rt, disclosure);
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = center(d);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert_eq!(rt.popup_stack_depth(), 1, "harness: menu opened");
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                // Row 0 ("Bulleted") sits below the disclosure (the popup
                // auto-anchors below the caret's own rect).
                let row0 = openapp_geo::space::Point::new(
                    d.origin.x + 12.0,
                    d.origin.y + d.size.height + MENU_ROW_HEIGHT * 0.5,
                );
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = row0;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();
                assert_eq!(fired.get(), 1, "the enabled row must fire its action once");
                assert_eq!(
                    fired.ids(),
                    [openapp_platform_services::ActionId::from(
                        "test.split-button.bulleted"
                    )]
                );
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "close-on-activate: the menu must dismiss after a selection"
                );
            });
        });
    });
}

/// A `.disabled(true)` SplitButton neither toggles nor opens.
#[test]
fn disabled_split_button_neither_toggles_nor_opens() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let mut rt = mount(
                    0x5B14,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .disabled(true),
                );
                let (_s, primary, disclosure) = ids(&rt);
                let pc = center(rect_of(&rt, primary));
                let dc = center(rect_of(&rt, disclosure));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = pc;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert!(!state.peek(), "a disabled primary must not toggle");
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = dc;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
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
                    0,
                    "a disabled disclosure must not open the menu"
                );
            });
        });
    });
}

// ═══════════════════════════ keyboard behavior ═══════════════════════════

/// Space on the focused PRIMARY toggles the latch and does NOT open the menu.
#[test]
fn space_on_focused_primary_toggles_without_opening() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let mut rt = mount(
                    0x5B20,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new())).icon(raw_icon()),
                );
                let (_s, primary, _d) = ids(&rt);
                focus_on(&mut rt, primary);
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = Key::Space;
                    let rt: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert!(state.peek(), "Space on the focused primary must toggle");
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "Space on the primary must not open the menu"
                );
            });
        });
    });
}

/// ArrowDown on the focused DISCLOSURE opens the menu (the MenuButton keyboard
/// open arm) — without toggling the primary.
#[test]
fn arrowdown_on_focused_disclosure_opens_menu() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let mut rt = mount(
                    0x5B21,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new())).icon(raw_icon()),
                );
                let (_s, _p, disclosure) = ids(&rt);
                focus_on(&mut rt, disclosure);
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = Key::ArrowDown;
                    let rt: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                // The caret uses the shared Signal popup host; its receiving
                // frame realizes the open flag.
                rt.tick(&[], SURFACE, &mut MockPainter::new());
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "ArrowDown on the focused caret must open the menu"
                );
                assert!(!state.peek(), "opening via the caret must not toggle");
            });
        });
    });
}

// ═══════════════════════════════ reactive ═══════════════════════════════

/// A reactive `.disabled(Signal)` re-gates live: enabled → toggles; after the
/// signal flips true → the same click is inert.
#[test]
fn reactive_disabled_regates_the_primary_live() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let state = Signal::new(false);
                let disabled = Signal::new(false);
                let mut rt = mount(
                    0x5B30,
                    split_button(state.clone(), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .disabled(disabled.clone()),
                );
                let (_s, primary, _d) = ids(&rt);
                let c = center(rect_of(&rt, primary));
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = c;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert!(state.peek(), "enabled: the primary click toggles on");
                disabled.set(true);
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = c;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                assert!(
                    state.peek(),
                    "after `disabled.set(true)` the primary click must be inert \
                     (the latch stays on, not flipped back off)"
                );
            });
        });
    });
}

// ═══════════════════════════════ paint ═══════════════════════════════

/// Whether any recorded call is a `FillRect` (not rrect) with ~1px width — the
/// wrapper's divider stripe at the disclosure's left edge.
fn has_thin_divider(calls: &[PaintCall]) -> bool {
    calls.iter().any(|c| {
        matches!(c, PaintCall::FillRect { rect, .. } if (rect.size.width - 1.0).abs() < 0.6 && rect.size.height > 4.0)
    })
}

/// The default chrome paints a filled pill (rrect) AND the thin divider AND the
/// bundled vector caret.
#[test]
fn default_chrome_paints_pill_divider_and_caret() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let capture = mount_capturing_painter(
                    0x5B40,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let calls = &capture.calls;
                assert!(
                    calls
                        .iter()
                        .any(|c| matches!(c, PaintCall::FillRrect { .. })),
                    "the wrapper must fill a rounded-rect pill"
                );
                assert!(
                    has_thin_divider(calls),
                    "the wrapper must paint the ~1px divider stripe at the \
                     disclosure's left edge"
                );
                assert_eq!(
                    capture.image_rects.len(),
                    2,
                    "primary and disclosure must each paint one bundled icon"
                );
                // The primary ToggleButton records its empty label paragraph.
                // No shaped glyphs may remain on either icon-only half.
                assert!(
                    capture.paragraph_records.iter().all(|p| p.glyph_count == 0),
                    "the two icon-only halves must not paint fallback-font symbols"
                );
            });
        });
    });
}

/// The pill background tracks a `.style(..)` override — a flat in-chrome pill.
#[test]
fn styled_pill_fills_the_override_background() {
    use openapp_paint::{Color, Paint};
    use openapp_style::{Style, Styleable};
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let magenta = Color::rgba(0xFF, 0x00, 0xFF, 0xFF);
                let calls = mount_capturing(
                    0x5B41,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .style(
                            Style::default()
                                .with_background(magenta)
                                .with_corner_radius(6.0),
                        ),
                );
                let painted_magenta_pill = calls.iter().any(|c| {
                    matches!(
                        c,
                        PaintCall::FillRrect {
                            paint: Paint::Solid(col),
                            radius,
                            ..
                        } if *col == magenta && (*radius - 6.0).abs() < 0.01
                    )
                });
                assert!(
                    painted_magenta_pill,
                    "a `.style(background)` pill must fill the override paint + radius"
                );
            });
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=all four forwarded menu styles reach the live popup paint on each open
#[test]
fn dropdown_part_styles_reach_the_live_menu_on_reopen() {
    use openapp_paint::{Color, Paint};
    use openapp_widget::{HairlineStyle, InkSurfaceStyle, SurfaceStyle};
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let panel = Color::rgba(17, 33, 55, 255);
                let row = Color::rgba(44, 66, 88, 255);
                let hot = Color::rgba(111, 133, 155, 255);
                let rule = Color::rgba(177, 199, 211, 255);
                let state = Signal::new(false);
                let menu = MenuDef::new("Options", vec![
                    MenuItem::item("First", None, "u48.fixture.crates.openapp-widgets.tests.behav_36.behav_split_button_widget.rs:1064", openapp_signals::Event::new()),
                    MenuItem::Separator,
                    MenuItem::item("Second", None, "u48.fixture.crates.openapp-widgets.tests.behav_36.behav_split_button_widget.rs:1066", openapp_signals::Event::new()),
                ]);
                let split = split_button(state.clone(), menu).icon(raw_icon())
                    .menu_panel_style(SurfaceStyle::new().background(Paint::Solid(panel)))
                    .menu_row_style(InkSurfaceStyle::new().background(Paint::Solid(row)))
                    .menu_row_highlighted_style(openapp_widget::InkStateStyle::new().background(Paint::Solid(hot)))
                    .menu_separator_style(HairlineStyle::new().color(rule).thickness(3.0));
                let mut rt = mount(9936, split);
                let (_, _, disclosure) = ids(&rt);
                for _ in 0..2 {
                    let disclosure_center = center(rect_of(&rt, disclosure));
                    { let __w606_input_0 = &mut rt; let __w606_input_1 = disclosure_center; let rt: &mut Runtime = __w606_input_0; let p: Point = __w606_input_1;

    let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
        pos: p,
        modifiers: Modifiers::NONE,
    }.build());
    openapp_signals::SignalRuntime::flush();
    let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build());
    openapp_signals::SignalRuntime::flush();
    let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build());

};
                    { let rt: &mut Runtime = &mut rt; let mut painter = MockPainter::new(); rt.tick(&[], SURFACE, &mut painter); rt.layout(SURFACE); rt.paint(&mut painter as &mut dyn Painter); };
                    {
    let __w606_input_0 = &mut rt; let __w606_input_1 = Key::ArrowDown; let rt: &mut Runtime = __w606_input_0; let k: Key = __w606_input_1;
    let _ = rt.dispatch_event(&openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build());
};
                    { let rt: &mut Runtime = &mut rt; let mut painter = MockPainter::new(); rt.tick(&[], SURFACE, &mut painter); rt.layout(SURFACE); rt.paint(&mut painter as &mut dyn Painter); };
                    rt.mark_root_paint_dirty_window_scoped();
                    let mut painter = MockPainter::new();
                    rt.paint(&mut painter);
                    for expected in [panel, row, hot, rule] {
                        assert!(painter.calls.iter().any(|call| matches!(call,
                            PaintCall::FillRect { paint: Paint::Solid(c), .. }
                            | PaintCall::FillRrect { paint: Paint::Solid(c), .. } if *c == expected)),
                            "forwarded menu color {expected:?} must reach live popup paint");
                    }
                    assert!(!state.peek(), "opening and styling the dropdown does not toggle primary");
                    {
    let __w606_input_0 = &mut rt; let __w606_input_1 = Key::Escape; let rt: &mut Runtime = __w606_input_0; let k: Key = __w606_input_1;
    let _ = rt.dispatch_event(&openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build());
};
                    { let rt: &mut Runtime = &mut rt; let mut painter = MockPainter::new(); rt.tick(&[], SURFACE, &mut painter); rt.layout(SURFACE); rt.paint(&mut painter as &mut dyn Painter); };
                    assert_eq!(rt.popup_stack_depth(), 0);
                }
            });
        });
    });
}

fn outer_pill_fill(rt: &mut Runtime, split: WidgetId) -> openapp_paint::Color {
    let bounds = rect_of(rt, split);
    rt.mark_root_paint_dirty_window_scoped();
    let mut painter = MockPainter::new();
    rt.paint(&mut painter);
    painter
        .calls
        .iter()
        .find_map(|call| match call {
            PaintCall::FillRrect {
                rect,
                paint: openapp_paint::Paint::Solid(color),
                ..
            } if *rect == bounds => Some(*color),
            _ => None,
        })
        .expect("the outer SplitButton pill must paint at the wrapper's exact bounds")
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=disabled state must resolve the wrapper disabled_style rather than retain its base fill
#[test]
fn split_pill_disabled_style_changes_outer_background() {
    use openapp_paint::Color;
    use openapp_style::{Style, Styleable};
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let base = Color::rgba(255, 0, 0, 255);
                let disabled = Color::rgba(0, 255, 0, 255);
                let mut rt = mount(
                    0x5B61,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .style(Style::default().with_background(base))
                        .disabled_style(Style::default().with_background(disabled))
                        .disabled(true),
                );
                let (split, primary, disclosure) = ids(&rt);
                assert!(a11y_of(&rt, primary).state.disabled);
                assert!(a11y_of(&rt, disclosure).state.disabled);
                assert_eq!(
                    outer_pill_fill(&mut rt, split),
                    disabled,
                    "disabled_style must affect the OUTER pill, not just its children"
                );
            })
        })
    });
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=pointer entry over a half must resolve the compound wrapper hover_style
#[test]
fn split_pill_hover_style_changes_outer_background() {
    use openapp_paint::Color;
    use openapp_style::{Style, Styleable};
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let base = Color::rgba(255, 0, 0, 255);
                let hover = Color::rgba(0, 255, 0, 255);
                let mut rt = mount(
                    0x5B62,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon())
                        .style(Style::default().with_background(base))
                        .hover_style(Style::default().with_background(hover)),
                );
                let (split, primary, _) = ids(&rt);
                assert_eq!(
                    outer_pill_fill(&mut rt, split),
                    base,
                    "base works before pointer entry"
                );
                let point = center(rect_of(&rt, primary));
                // Identity standalone fixture: keep the same half-open interior predicate.
                assert!(
                    rect_of(&rt, split).contains(openapp_geo::space::Point::new(point.x, point.y))
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: point,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                assert_eq!(outer_pill_fill(&mut rt, split), hover,
            "hover_style must affect the OUTER pill when the pointer is over its primary half");
            })
        })
    });
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=child state transitions damage the complete compound pill with disabled over active over focus over hover precedence
#[test]
fn compound_pill_states_repaint_the_other_half_without_a_forced_redraw() {
    use openapp_paint::Color;
    use openapp_style::{Style, Styleable};
    on_main(|| {
        let color = |r, g, b| {
            Style::default()
                .with_background(Color::rgba(r, g, b, 255))
                .with_corner_radius(0.0)
        };
        let disabled = Signal::new(false);
        let widget = split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
            .icon(raw_icon())
            .disabled(disabled.clone())
            .style(color(255, 0, 0))
            .hover_style(color(0, 255, 0))
            .focus_style(color(0, 0, 255))
            .active_style(color(255, 255, 0))
            .disabled_style(color(255, 0, 255));
        let mut h = common::mount(SURFACE, move || openapp_widgets::column().child(widget));
        let (split, primary, disclosure) = ids(common::main_runtime(&h));
        let original_size = rect_of(common::main_runtime(&h), split).size;
        let p = center(rect_of(common::main_runtime(&h), primary));
        let d = rect_of(common::main_runtime(&h), disclosure);
        // Observe the OTHER half, away from its caret ink. Repainting only
        // the changed primary half would leave this pixel stale.
        let sample: openapp_geo::space::Point<openapp_geo::space::Committed> =
            openapp_geo::space::Point::new(d.origin.x + d.size.width / 2.0, d.origin.y + 2.0);
        assert_eq!(h.pixel_at_logical(sample.x, sample.y), [255, 0, 0, 255]);
        h.mouse_move(p);
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [0, 255, 0, 255],
            "hover repaints both halves"
        );
        assert!(
            !h.last_frame_was_full_clear(),
            "hover was an incremental repaint"
        );
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(Some(primary));
        h.tick_until_idle();
        assert_eq!(
            h.focused_widget(),
            Some(primary),
            "wrapper does not become a third focus target"
        );
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [0, 0, 255, 255],
            "focus-within beats hover"
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Space,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [255, 255, 0, 255],
            "keyboard pressed uses active style too"
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyUp {
                key: Key::Space,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [0, 0, 255, 255],
            "releasing key restores focus style"
        );
        h.mouse_down(p);
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [255, 255, 0, 255],
            "active beats focus and hover"
        );
        disabled.set(true);
        h.tick_until_idle();
        // Card `w3-03`: the disabled rung wins the fill (magenta), and the whole
        // split button composites ONCE at the theme's `disabled_opacity` over
        // the window backdrop (its pill pack's disabled rung is THE token; the
        // per-field `.disabled_style(background)` keeps it).
        let theme = openapp_style::Theme::light();
        let token = openapp_style::defaults::disabled_opacity(&theme);
        let mix = |c: u8, b: u8| (f32::from(c) * token + f32::from(b) * (1.0 - token)).round();
        let bg = theme.background;
        let want = [mix(255, bg.r()), mix(0, bg.g()), mix(255, bg.b()), 255.0];
        let got = h.pixel_at_logical(sample.x, sample.y);
        assert!(
            got.iter()
                .zip(want)
                .all(|(g, w)| (f32::from(*g) - w).abs() <= 2.0),
            "disabled beats held press, dimmed once by the token: got {got:?}, want {want:?}"
        );
        assert_eq!(
            rect_of(common::main_runtime(&h), split).size,
            original_size,
            "state styling does not change geometry"
        );
        h.mouse_up(p);
        disabled.set(false);
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(None);
        h.mouse_move(openapp_geo::space::Point::new(
            SURFACE.width - 2.0,
            SURFACE.height - 2.0,
        ));
        h.tick_until_idle();
        assert_eq!(
            h.pixel_at_logical(sample.x, sample.y),
            [255, 0, 0, 255],
            "leaving and unfocusing restores base across both halves"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=an unset-at-rest hover slot preserves the default pill and hairline
#[test]
fn hover_slot_preserves_default_pill_at_rest() {
    use openapp_paint::Color;
    use openapp_style::{Style, Styleable};
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
        let make = || split_button(Signal::new(false), fixture_menu(MenuRecorder::new())).icon(raw_icon());
        let stock = mount_capturing(0x5B63, make());
        let hover_only = mount_capturing(0x5B64, make().hover_style(Style::default().with_background(Color::rgba(0,255,0,255))));
        assert_eq!(format!("{stock:?}"), format!("{hover_only:?}"),
            "adding only a hover style must preserve every resting paint call, including the border");
    })
        })
    });
}

// R17: the live disclosure uses bundled vector artwork and preserves its hit target.
#[path = "../style_support/glyph_capture.rs"]
mod r17_glyph_capture;

// Read the actual arena child's intrinsic contract against this mounted Runtime's
// resolved root theme. This fixture has no inherited/local typography overrides:
// SplitButton's chromeless slots change only background and radius. Pointer probes
// below independently establish that this measured row is the live hit region.
fn r17_disclosure_trigger_rect(rt: &Runtime, disclosure: WidgetId) -> Rect {
    let bounds = rect_of(rt, disclosure);
    let arena = rt.arena();
    let child = arena.get(disclosure).expect("mounted disclosure child");
    assert_eq!(child.type_name(), "MenuButton");
    let intrinsic = child
        .intrinsic_size(&openapp_widget::MeasureCtx::new(
            &rt.theme_for_test(),
            openapp_geo::LayoutDirection::Ltr,
            1.0,
        ))
        .map(|i| i.size())
        .expect("live MenuButton declares its trigger intrinsic size");
    assert!(
        intrinsic.height > 0.0 && intrinsic.height <= bounds.size.height,
        "fixture must contain its natural trigger row: intrinsic={intrinsic:?}, arena={bounds:?}"
    );
    Rect {
        origin: bounds.origin,
        size: Size {
            width: bounds.size.width,
            height: intrinsic.height,
        },
    }
}

// SEAM-TEST-TAXONOMY: cell=SplitButton × L8; kind=mechanism-witness; mechanism=the actual disclosure child paints canonical bundled ChevronDown without a text paragraph
#[test]
fn disclosure_is_the_bundled_down_chevron_and_not_font_fallback() {
    on_main(|| {
        with_primed_prefs(|| {
            SignalScope::new().run(|| {
                let mut rt = mount(
                    0x1717,
                    split_button(Signal::new(false), fixture_menu(MenuRecorder::new()))
                        .icon(raw_icon()),
                );
                let (_, _, disclosure) = ids(&rt);
                let bounds = rect_of(&rt, disclosure);
                let trigger = r17_disclosure_trigger_rect(&rt, disclosure);
                rt.mark_root_paint_dirty_window_scoped();
                let mut capture = r17_glyph_capture::GlyphCapture::new();
                rt.paint(&mut capture);
                assert_eq!(capture.images.len(), 2,
                    "the primary and disclosure must each paint one icon");
                assert!(capture.mock.paragraph_records.iter().all(|p| p.glyph_count == 0),
                    "both halves are icon-only; no shaped fallback-font symbol may remain");
                let actual = &capture.images[1];
                let alpha = |rgba: &[u8]| rgba.chunks_exact(4).map(|p| p[3]).collect::<Vec<_>>();
                let side = actual.rect.size.width;
                let down = r17_glyph_capture::canonical_bytes(
                    openapp_icons::OpenIcon::ChevronDown, side, 1.0, openapp_paint::Color::rgb(255, 255, 255),
                );
                let up = r17_glyph_capture::canonical_bytes(
                    openapp_icons::OpenIcon::ChevronUp, side, 1.0, openapp_paint::Color::rgb(255, 255, 255),
                );
                assert_ne!(alpha(&down), alpha(&up), "wrong-direction control must discriminate");
                assert_eq!(alpha(&actual.rgba), alpha(&down),
                    "the live disclosure must paint canonical ChevronDown artwork");
                assert!((side - actual.rect.size.height).abs() < 0.001);
                eprintln!("R17 disclosure geometry: arena={bounds:?}, trigger={trigger:?}, glyph={:?}", actual.rect);
                assert!((actual.rect.origin.y + side * 0.5
                    - (trigger.origin.y + trigger.size.height * 0.5)).abs() < 0.001,
                    "glyph must center in the actual trigger: arena={bounds:?}, trigger={trigger:?}, glyph={:?}", actual.rect);
                assert!(actual.rect.origin.y >= trigger.origin.y
                    && actual.rect.origin.y + side <= trigger.origin.y + trigger.size.height,
                    "glyph must remain vertically inside the independently hit-probed trigger");
                assert!(actual.rect.origin.x >= bounds.origin.x
                    && actual.rect.origin.x + side <= bounds.origin.x + bounds.size.width,
                    "the glyph box must remain inside its real hit target");
                assert!(actual.rect.origin.y >= bounds.origin.y
                    && actual.rect.origin.y + side <= bounds.origin.y + bounds.size.height,
                    "the glyph must also remain inside the full stretched arena allocation");
                assert!(!a11y_of(&rt, disclosure).name.unwrap_or_default().is_empty(),
                    "the visual-only replacement must retain the disclosure accessible name");

                // Fresh mounts prevent an already-open popup from consuming the
                // outside control. Real production dispatch, not a copied hit formula.
                for (seed, delta, expected_depth) in [(0x1718, -0.25, 1), (0x1719, 0.25, 0)] {
                    let state = Signal::new(false);
                    let mut probe = mount(seed,
                        split_button(state.clone(), fixture_menu(MenuRecorder::new()))
                            .icon(raw_icon()));
                    let (_, _, disclosure) = ids(&probe);
                    let arena = rect_of(&probe, disclosure);
                    let trigger = r17_disclosure_trigger_rect(&probe, disclosure);
                    let point = Point::new(trigger.origin.x + trigger.size.width * 0.5,
                        trigger.origin.y + trigger.size.height + delta);
                    eprintln!("R17 trigger edge: arena={arena:?}, trigger={trigger:?}, point={point:?}, expected_depth={expected_depth}");
                    let _ = probe.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(point).build());
                    openapp_signals::SignalRuntime::flush();
                    let _ = probe.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(point).build());
                    openapp_signals::SignalRuntime::flush();
                    let _ = probe.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
                    assert_eq!(probe.popup_stack_depth(), expected_depth,
                        "actual disclosure hit edge must match its measured trigger: point={point:?}, trigger={trigger:?}, arena={arena:?}");
                    assert!(!state.peek(), "disclosure edge controls must never toggle primary");
                }
            });
        });
    });
}
