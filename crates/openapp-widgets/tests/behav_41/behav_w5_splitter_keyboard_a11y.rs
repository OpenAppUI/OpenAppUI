//! **CARD W5 / A3-21 — the Splitter divider is focusable, keyboard-operable,
//! and published to AT.**
//!
//! `Splitter` is an interactive drag control that, before this fix, was
//! `is_focusable() == false`, had NO `KeyDown` arm, and published NO
//! accessibility node — so keyboard-only users could not resize it (WCAG 2.1.1)
//! and VoiceOver saw nothing (macOS exposes a native AXSplitter).
//!
//! # Band-aid-immune observables
//!
//!   * **Focusable when interactive:** `is_focusable()` is `true` for a
//!     resizable multi-pane Splitter, `false` for a single-pane or
//!     non-resizable one (nothing to resize).
//!   * **Keyboard-operable (through the REAL dispatch path):** a Tab-focused
//!     Splitter that receives `ArrowRight` moves the focused seam — the
//!     PRODUCTION-stamped region rects (`bounds_for_test_support`, the same
//!     observable the conserved-drag witness reads) show the leading pane grow
//!     and the trailing pane shrink, the total axis extent conserved. Both axes.
//!   * **Published AXSplitter:** `Widget::accessibility()` returns an
//!     `AxRole::Splitter` (→ `accesskit::Role::Splitter`) node carrying a
//!     navigable `AxNumeric { value ∈ [0,1], min 0, max 1 }` seam position,
//!     and an AT is offered Focus + the adjust gesture on it (w3-19: under the
//!     old `Separator` role it was offered nothing).
//!
//! AP#18 revert-replay (each REDs an arm):
//!   * revert `is_focusable` → `false`: the runtime never tab-focuses the
//!     Splitter, `ArrowRight` never arrives, the rects do not move.
//!   * revert the `nudge_focused_seam` `sizes.set(new)` write: the ArrowRight is
//!     consumed but the rects stay put.
//!   * revert the `accessibility()` override: no Splitter node is published.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{Orientation, Splitter};

use common::{on_main, test_box, TestBox};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const SURFACE_W: f32 = 1000.0;
const SURFACE_H: f32 = 400.0;

fn n_panes(n: usize) -> Vec<TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// Mount a `Splitter` root, lay out + paint once (caches the seam-band bounds),
/// build the tab ring. Returns the runtime + root id.
fn mount(seed: u64, split: impl FnOnce() -> Splitter, viewport: Size) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let split = rt.scope_run(split);
    let (root_id, _h) = rt.insert_dyn_scoped(Box::new(split));
    rt.set_root(root_id);
    rt.layout(viewport);
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);
    rt.rebuild_focus_tab_ring_for_test_support();
    (rt, root_id)
}

fn region_rects(rt: &Runtime, root_id: WidgetId) -> Vec<Rect> {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("Splitter root present")
        .children(&mut child_ids);
    let bounds = rt.bounds_for_test_support();
    child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect()
}

fn focused_id(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

// ════════════════════════════════════════════════════════════════════════
// FOCUSABILITY
// ════════════════════════════════════════════════════════════════════════
#[test]
fn splitter_focusable_only_when_interactive() {
    on_main(|| {
        let rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5F0C_0001).unwrap()));
        rt.scope_run(|| {
            let two = Splitter::new(n_panes(2));
            assert!(
                Widget::is_focusable(&two),
                "A3-21: a resizable 2-pane Splitter (1 gutter) must be focusable."
            );

            let one = Splitter::new(n_panes(1));
            assert!(
                !Widget::is_focusable(&one),
                "a single-pane Splitter (no gutter) has nothing to resize → not focusable."
            );

            let fixed = Splitter::new(n_panes(2)).resizable(false);
            assert!(
                !Widget::is_focusable(&fixed),
                "a non-resizable Splitter is not keyboard-operable → not focusable."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// KEYBOARD — ArrowRight moves the focused seam (Horizontal)
// ════════════════════════════════════════════════════════════════════════
#[test]
fn splitter_horizontal_arrow_moves_focused_seam() {
    let (before, after, focused) = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0]);
        let split = move || {
            Splitter::new(n_panes(2))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut rt, root_id) = mount(0x5F0C_0002, split, viewport);

        let before = region_rects(&rt, root_id);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        let focused = focused_id(&rt) == Some(root_id);
        {
            let __w606_input_0 = &mut rt;
            let __w606_input_1 = Key::ArrowRight;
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
        rt.layout(viewport);
        let after = region_rects(&rt, root_id);
        (before, after, focused)
    });

    assert!(
        focused,
        "A3-21: Tab must land keyboard focus on the (now-focusable) Splitter."
    );
    assert_eq!(before.len(), 2);
    assert_eq!(after.len(), 2);
    // ArrowRight nudges seam 0 to the RIGHT: pane 0 grows, pane 1 shrinks.
    assert!(
        after[0].size.width > before[0].size.width + 5.0,
        "A3-21: ArrowRight must GROW the leading pane 0 (before {}, after {}). \
         Pre-fix the Splitter has no KeyDown arm → the rects do not move.",
        before[0].size.width,
        after[0].size.width
    );
    assert!(
        after[1].size.width < before[1].size.width - 5.0,
        "A3-21: ArrowRight must SHRINK the trailing pane 1 (before {}, after {}).",
        before[1].size.width,
        after[1].size.width
    );
    // Total axis extent conserved (the adjacent-only conserved nudge).
    let total_before = before[0].size.width + before[1].size.width;
    let total_after = after[0].size.width + after[1].size.width;
    assert!(
        (total_before - total_after).abs() <= 3.0,
        "A3-21: the total axis extent is conserved ({total_before} vs {total_after})."
    );
}

// ════════════════════════════════════════════════════════════════════════
// KEYBOARD — ArrowUp/ArrowDown move the seam on a Vertical splitter
// ════════════════════════════════════════════════════════════════════════
#[test]
fn splitter_vertical_arrow_moves_focused_seam() {
    let (before, after) = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0]);
        let split = move || {
            Splitter::new(n_panes(2))
                .orientation(Orientation::Vertical)
                .sizes(sizes)
        };
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (mut rt, root_id) = mount(0x5F0C_0003, split, viewport);

        let before = region_rects(&rt, root_id);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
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
        rt.layout(viewport);
        let after = region_rects(&rt, root_id);
        (before, after)
    });

    // ArrowDown nudges seam 0 DOWN: pane 0 (top) grows, pane 1 (bottom) shrinks.
    assert!(
        after[0].size.height > before[0].size.height + 5.0,
        "A3-21 (Vertical): ArrowDown must GROW the top pane 0 (before {}, after {}).",
        before[0].size.height,
        after[0].size.height
    );
    assert!(
        after[1].size.height < before[1].size.height - 5.0,
        "A3-21 (Vertical): ArrowDown must SHRINK the bottom pane 1 (before {}, after {}).",
        before[1].size.height,
        after[1].size.height
    );
}

// ════════════════════════════════════════════════════════════════════════
// A11Y — the divider publishes an AXSplitter (AxRole::Splitter) with a numeric position
// ════════════════════════════════════════════════════════════════════════
#[test]
fn splitter_publishes_axsplitter_node_with_numeric_position() {
    on_main(|| {
        let rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x5F0C_0004).unwrap()));
        rt.scope_run(|| {
            let mut split = Splitter::new(n_panes(2));
            let mut split_geometry = common::FixtureGeometry::default();
            split_geometry.prepare(
                &mut split,
                openapp_geo::space::Rect::new(0.0, 0.0, 1000.0, 400.0),
            );
            let node = Widget::accessibility(&split)
                .expect("A3-21: an interactive Splitter must publish an AX node");
            assert_eq!(
                node.role,
                openapp_a11y::AxRole::Splitter,
                "A3-21 / w3-19: the Splitter publishes the operable AxRole::Splitter \
                 (→ accesskit Role::Splitter)."
            );
            let numeric = node
                .state
                .numeric
                .expect("A3-21: the Splitter node must carry an AxNumeric position");
            assert_eq!(numeric.min, Some(0.0), "position min is 0");
            assert_eq!(numeric.max, Some(1.0), "position max is 1");
            let v = numeric.value.expect("position value present");
            assert!(
                (v - 0.5).abs() < 0.05,
                "A3-21: two equal panes put the seam at the midpoint (~0.5); got {v}."
            );

            // Non-interactive Splitters publish nothing.
            let one = Splitter::new(n_panes(1));
            assert!(
                Widget::accessibility(&one).is_none(),
                "a single-pane Splitter (no gutter) publishes no interactive AXSplitter."
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// A11Y (w3-19) — an AT is OFFERED Focus and the adjust gesture on the divider
// ════════════════════════════════════════════════════════════════════════

/// The actions the platform adapter offers an AT for `node`: the real
/// translator's `supports_action` bitmask, the one the macOS adapter gates
/// every `NSAccessibility` action on.
// Read the production publisher.
fn offered<W: Widget + 'static>(build: impl FnOnce() -> W + 'static) -> Vec<accesskit::Action> {
    let mut h = {
        let __w606_mount_app =
            openapp_widget::WidgetApp::new_once(move || openapp_widget::WidgetApp::root(build()));
        let __w606_mount_size = Size {
            width: 1000.0,
            height: 400.0,
        };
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
    let rt = h.app().runtime(h.window_id()).unwrap();
    let root = rt.root().unwrap();
    let ak = rt
        .publish_full_ax_tree()
        .into_accesskit()
        .nodes
        .into_iter()
        .find(|(id, _)| id.0 == root.raw().get())
        .expect("published divider")
        .1;
    [
        accesskit::Action::Focus,
        accesskit::Action::Increment,
        accesskit::Action::Decrement,
        accesskit::Action::SetValue,
        accesskit::Action::Click,
    ]
    .into_iter()
    .filter(|action| ak.supports_action(*action))
    .collect()
}

/// RED before w3-19: the divider published `AxRole::Separator`, which is
/// neither focusable nor adjustable, so the translator offered NO action and
/// `set_accessibility_value_action` was unreachable from a real AT (the A3-21
/// claim above was never true on the platform). The operable separator is
/// `AxRole::Splitter`: Focus + Increment / Decrement / SetValue, no Click.
#[test]
fn an_at_is_offered_focus_and_adjust_on_the_divider() {
    use accesskit::Action as A;
    on_main(|| {
        // Construct the dividers' children in this app's live installation
        // scope.
        for (name, actions) in [
            ("Splitter", offered(|| Splitter::new(n_panes(2)))),
            (
                "SplitView",
                offered(|| {
                    openapp_widgets::Splitter::new_boxed(vec![
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                    ])
                }),
            ),
        ] {
            assert_eq!(
                actions,
                vec![A::Focus, A::Increment, A::Decrement, A::SetValue],
                "{name}: actual divider publication must offer focus and adjustment"
            );
        }
    });
}

#[test]
fn split_view_endpoint_focus_ink_stays_inside_declared_reach_even_in_tiny_allocations() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_geo::{LayoutDirection, Size};
        use openapp_widget::{Sizable, Styled, WidgetApp};

        struct EmptyPane;
        impl openapp_widget::Renderable for EmptyPane {
            fn paint(
                &self,
                _: &mut openapp_widget::PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl openapp_widget::Widget for EmptyPane {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size {
                    width: 0.0,
                    height: 0.0,
                }))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for orientation in [
                openapp_widgets::Orientation::Horizontal,
                openapp_widgets::Orientation::Vertical,
            ] {
                for extent in [80.0, 2.0] {
                    for fraction in [0.0, 1.0] {
                        let size = match orientation {
                            openapp_widgets::Orientation::Horizontal => Size {
                                width: extent,
                                height: 60.0,
                            },
                            openapp_widgets::Orientation::Vertical => Size {
                                width: 60.0,
                                height: extent,
                            },
                        };
                        let app = WidgetApp::new_once(move || {
                            let split = openapp_widgets::Splitter::new_boxed(vec![
                                (EmptyPane).into_boxed_widget(),
                                (EmptyPane).into_boxed_widget(),
                            ])
                            .orientation(orientation)
                            .sizes(openapp_signals::Signal::new(vec![
                                fraction,
                                1.0 - (fraction),
                            ]))
                            .width(size.width)
                            .height(size.height);
                            WidgetApp::root(openapp_widgets::container().body(split).padding(30.0))
                        });
                        let mut h = {
                            let __w606_mount_app = app;
                            let __w606_mount_size = Size {
                                width: 200.0,
                                height: 160.0,
                            };
                            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                                .unpainted()
                                .install(__w606_mount_app)
                        };
                        let window = h.window_id();
                        h.app_mut().set_layout_direction(window, direction);
                        {
                            let __w606_frame_count: u64 = 3;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let id = {
                            let ids = h
                                .app()
                                .runtime(window)
                                .unwrap()
                                .find(openapp_platform::query::Query::type_name("Splitter"));
                            assert_eq!(ids.len(), 1);
                            ids[0]
                        };
                        let bounds = h
                            .app()
                            .runtime(window)
                            .unwrap()
                            .native_allocation_for_test(id)
                            .unwrap();
                        assert_eq!(
                            bounds.size, size,
                            "fixture must actually allocate the requested endpoint/tiny viewport"
                        );
                        assert!(
                            bounds.origin.x >= 20.0 && bounds.origin.y >= 20.0,
                            "window edges cannot mask escaping focus ink"
                        );
                        let unfocused = h.framebuffer_rgba();
                        {
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::KeyDown {
                                    key: openapp_platform::Key::Tab,
                                    modifiers: openapp_platform::Modifiers::default(),
                                    repeat: false,
                                }
                                .build(),
                            );
                            h.tick()
                        };
                        assert_eq!(h.focused_widget(), Some(id));
                        let partial = h.framebuffer_rgba();
                        let reach = h
                            .app()
                            .runtime(window)
                            .unwrap()
                            .arena()
                            .get(id)
                            .unwrap()
                            .paint_overflow();
                        h.app()
                            .runtime(window)
                            .unwrap()
                            .mark_root_paint_dirty_window_scoped();
                        h.tick();
                        let full = h.framebuffer_rgba();
                        assert_eq!(full.len(), 200 * 160 * 4);
                        let left = (bounds.origin.x - reach.left - 1.0).floor();
                        let right =
                            (bounds.origin.x + bounds.size.width + reach.right + 1.0).ceil();
                        let top = (bounds.origin.y - reach.top - 1.0).floor();
                        let bottom =
                            (bounds.origin.y + bounds.size.height + reach.bottom + 1.0).ceil();
                        let mut changed = 0;
                        for y in 0..160 {
                            for x in 0..200 {
                                let index = (y * 200 + x) * 4;
                                if full[index..index + 4] != unfocused[index..index + 4] {
                                    changed += 1;
                                    assert!((x as f32)>=left && (x as f32)<right && (y as f32)>=top && (y as f32)<bottom,
                                    "{direction:?}/{orientation:?}/extent{extent}/fraction{fraction}: focus ink at{x},{y} exceeds actual owner{bounds:?} reach{reach:?}");
                                }
                            }
                        }
                        assert!(
                            changed > 0,
                            "actual keyboard focus must paint a visible ring"
                        );
                        assert_eq!(partial,full,"declared damage must cover the same endpoint focus ink as a full paint");
                    }
                }
            }
        }
    });
}
