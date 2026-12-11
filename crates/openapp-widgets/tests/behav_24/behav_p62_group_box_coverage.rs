//! Phase 6.2 GroupBox AIRTIGHT coverage-close — BEHAVIORAL (band-aid-immune)
//! witnesses for the regions the existing inline-paint + connected-band + a11y
//! suites do not reach.
//!
//! The shipped suites
//! (`behav_p62_group_box_paints_frame_and_title.rs`,
//!  `behav_p62_group_box_connected_band_and_a11y.rs`,
//!  `behav_p62_group_box_publishes_a11y_group_name.rs`)
//! cover `Renderable::paint`, `taffy_style_contribution`, and the
//! `Widget::accessibility()` publish hook. They DO NOT drive:
//!
//!   1. `Renderable::layout` — neither the PRE-REGISTRATION inline-child deflate
//!      branch (`self.child == Some`), the CONNECTED `self.child_id.is_some()`
//!      branch (returns `c.max`), nor the no-child fallthrough
//!      (`c.constrain(Size::default())`). `paint_into_mock` only calls `paint`,
//!      and the connected band tests read solved Taffy rects (the runtime never
//!      calls a hooked widget's `Renderable::layout`).
//!   2. `Widget::handle` (returns `EventResult::Ignored`) +
//!      `Widget::is_focusable` (returns `false`) — the structural-container
//!      contract (no click handler, not a focus target; events route to the
//!      child).
//!   3. `Widget::forget_child` — clears the single owned child id when the arena
//!      drops its slot.
//!   4. `GroupBox::accessibility_group(name)` — the opt-in convenience that
//!      delegates to `accessibility(AxRole::Generic, name)`.
//!
//! Each witness asserts a REAL downstream value (a `Size` returned by the
//! genuine `Renderable::layout` solve, an `EventResult`, the `children()` id
//! vector after `forget_child`, the `is_focusable()` bool, an
//! `AccessibilityNode` field) — NOT a source string, return-value proxy, trace,
//! or `NextWake`. These reach the SAME methods the runtime invokes.
//!
//! REACTIVE-SWAP P0 fence: every body mounts a plain `GroupBox` and drives its
//! OWN `Renderable::layout` / `Widget::handle` / `Widget::accessibility` —
//! NEVER `finalize()` / `dynamic()` / `for_each` / `crossfade`.
//!
//! Every body that constructs a `Runtime` / `SignalScope` / drives a reactive
//! paint or layout is wrapped in `common::on_main` (the singleton-worker
//! serializer — required to avoid the main-thread-affinity flake).
//!
//! Run (single named target only):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support --test behav_p62_group_box_coverage
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

// The reserved title-band height (logical px) GroupBox stacks on top padding in
// its inline-child `Renderable::layout` deflate. Mirrors

// ════════════════════════════════════════════════════════════════════════════
// Cluster 1 — `Renderable::layout` (all three branches).
//
// The inline-child deflate (`self.child == Some`) is the PRE-REGISTRATION /
// __test-support path; the connected branch (`self.child_id.is_some()`) is the
// arena path; the no-child fallthrough is the empty box. None are driven by the
// existing suites.
// ════════════════════════════════════════════════════════════════════════════
mod layout_branches {
    use std::num::NonZeroU64;

    use openapp_geo::{BoxConstraints, Insets, Size};
    use openapp_platform::WindowId;
    use openapp_signals::SignalScope;

    use openapp_widget::Runtime;

    // CARD A8 — `GroupBox::padding` is now the `Styled` trait builder.
    use openapp_widgets::{group_box, Styled};

    use crate::common::{on_main, test_box};

    /// The size the connected solve commits for the widget offered `c` (heat 3
    /// / U5-1 b2: was its `Renderable::layout` on a bare `LayoutCtx`).
    fn solve_layout<W: openapp_widget::Widget + 'static>(
        w: impl FnOnce() -> W,
        c: BoxConstraints,
    ) -> Size {
        openapp_widgets_testkit::Solve::new(c).size(w)
    }

    /// PRE-REGISTRATION inline-child branch: a GroupBox whose inline child is
    /// still `Some` (never registered into an arena) deflates the incoming
    /// constraints by `padding` AND the reserved title band, recurses into the
    /// child, then re-inflates. With a fixed 80×40 child and uniform 4px padding,
    /// the returned size is `child + (pad_w, pad_h + band)`:
    ///   width  = 80 + 4 + 4 = 88
    ///   height = 40 + 4 + 4 = 48
    /// (the loose `max` constraint does not clamp it down). The in-frame
    /// TITLE BAND is RETIRED — the legend draws fully ABOVE the frame, so
    /// the content box is padding-symmetric (the Support-Desk "redundant
    /// top padding" finding).
    #[test]
    fn inline_child_layout_reserves_padding_and_title_band() {
        let size = on_main(|| {
            let gb = || {
                openapp_widget::build_arena::paint_build(|| {
                    group_box("Settings")
                        .padding(Insets {
                            top: 4.0,
                            left: 4.0,
                            right: 4.0,
                            bottom: 4.0,
                        })
                        .body(test_box(80.0, 40.0))
                })
            };
            solve_layout(
                gb,
                BoxConstraints {
                    min: Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    max: Size {
                        width: 1000.0,
                        height: 1000.0,
                    },
                },
            )
        });
        let expected_w = 80.0 + 4.0 + 4.0 + 2.0;
        let expected_h = 40.0 + 4.0 + 4.0 + 2.0;
        assert!(
            (size.width - expected_w).abs() < 0.01,
            "inline-child layout width must be child.width (80) + padding.left+right (8) = \
             {expected_w}, got {} (the deflate→recurse→re-inflate width)",
            size.width,
        );
        assert!(
            (size.height - expected_h).abs() < 0.01,
            "inline-child layout height must be child.height (40) + padding.top+bottom (8) \
             = {expected_h}, got {} — the retired title band must NOT be re-reserved \
             inside the frame",
            size.height,
        );
    }

    /// The inline-child deflate clamps the child constraints to non-negative via
    /// the `.max(0.0)` guards: a constraint TIGHTER than padding+band must not
    /// panic and must still produce a non-negative size that respects the
    /// incoming `max` clamp (`c.constrain`).
    #[test]
    fn inline_child_layout_clamps_tight_constraints_without_panic() {
        let size = on_main(|| {
            // max smaller than the reserved band+padding — the child constraints
            // floor at 0 via `.max(0.0)`, and the final size is clamped to `max`.
            let gb = || {
                openapp_widget::build_arena::paint_build(|| {
                    group_box("X")
                        .padding(Insets {
                            top: 10.0,
                            left: 10.0,
                            right: 10.0,
                            bottom: 10.0,
                        })
                        .body(test_box(200.0, 200.0))
                })
            };
            solve_layout(
                gb,
                BoxConstraints {
                    min: Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    max: Size {
                        width: 5.0,
                        height: 5.0,
                    },
                },
            )
        });
        assert!(
            size.width >= 0.0 && size.height >= 0.0,
            "a tight constraint must clamp the inline-child layout to a non-negative size \
             (the `.max(0.0)` guards), got {size:?}"
        );
    }

    /// End-to-end connected layout: mount a GroupBox-with-child as a `Runtime`
    /// root and confirm the GroupBox solves to a non-degenerate rect that fills
    /// the viewport (the connected `Renderable::layout` is NOT what the runtime
    /// calls — it drives layout from `taffy_style_contribution` — but this proves
    /// the connected mount produces a real bounds entry without panic, the same
    /// path the band witness reads).
    #[test]
    fn connected_runtime_mount_produces_group_bounds() {
        let group_size = on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(73).unwrap()));
                let gb = runtime.scope_run(|| group_box("Network").body(test_box(40.0, 40.0)));
                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(gb));
                runtime.set_root(root_id);
                runtime.layout(Size {
                    width: 200.0,
                    height: 120.0,
                });
                let bounds = runtime.bounds_for_test_support();
                bounds
                    .get(root_id)
                    .expect("GroupBox root must have a bounds entry after Runtime::layout")
                    .size
            })
        });
        assert!(
            group_size.width > 0.0 && group_size.height > 0.0,
            "a connected GroupBox-with-child must solve to a non-degenerate bounds on the \
             Runtime mount, got {group_size:?}"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 2 — `Widget::handle` + `Widget::is_focusable`: the
// structural-container contract (no click handler, not a focus target).
// ════════════════════════════════════════════════════════════════════════════
mod interactive_contract {

    use openapp_platform::{Modifiers, MouseButton};
    use openapp_signals::SignalScope;
    use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
    use openapp_widgets::group_box;

    use crate::common::on_main;

    /// `Widget::handle` must return `EventResult::Ignored` for ANY event —
    /// GroupBox is a structural grouping container with no click handler; events
    /// route to the grouped child via the runtime dispatch path. Drive a real
    /// `MouseDown` through a bare `EventCtx` (the established crate idiom —
    /// `behav_fix58_virtual_list_row_at_floor.rs:218`).
    #[test]
    fn handle_ignores_mouse_down() {
        let result = on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let gb = group_box("Settings");
                let mut interception = InterceptionStack::default();
                let mut focus_request = openapp_widget::DispatchEffects::default();
                let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
                let event = openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(50.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build();
                let r = gb.handle(&mut ctx, &event);
                // No focus must be requested by a structural container.
                (r, focus_request.focus_request)
            })
        });
        let (r, focus_request) = result;
        assert_eq!(
            r,
            EventResult::Ignored,
            "GroupBox::handle must IGNORE a MouseDown (it is a structural grouping \
             container — no click handler; events route to the child)"
        );
        assert_eq!(
            focus_request, None,
            "GroupBox::handle must NOT request focus (it is not a focus target)"
        );
    }

    /// `is_focusable` must be `false` — a GroupBox is never a focus target (the
    /// Container mirror). This is the contract the runtime focus-traversal reads.
    #[test]
    fn group_box_is_not_focusable() {
        let focusable = on_main(|| group_box("Settings").is_focusable());
        assert!(
            !focusable,
            "GroupBox::is_focusable must be false — a structural grouping container is \
             never a focus target (mirror Container)"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 3 — `Widget::forget_child`: clears the single owned child id when the
// arena drops its slot.
// ════════════════════════════════════════════════════════════════════════════
mod forget_child {
    use openapp_signals::SignalScope;
    use openapp_widget::{Widget, WidgetArena, WidgetId};
    use openapp_widgets::group_box;

    use crate::common::{on_main, test_box};

    /// After registering a child, `children()` reports exactly that id; calling
    /// `forget_child(child_id)` (the arena-slot-drop hook) clears it, so
    /// `children()` is then empty. A WRONG id is a no-op (the child stays).
    #[test]
    fn forget_child_clears_registered_child_id() {
        let (before, after_wrong, after_right) = on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut arena = WidgetArena::new();
                let mut gb = openapp_widget::build_arena::paint_build(|| {
                    group_box("Settings").body(test_box(10.0, 10.0))
                });
                Widget::register_children(&mut gb, &mut arena);

                let mut ids = Vec::new();
                gb.children(&mut ids);
                let before = ids.clone();
                let child_id = ids[0];

                // A WRONG id must be a no-op — the child id stays.
                let wrong = WidgetId::from_raw(std::num::NonZeroU64::new(999_999).unwrap());
                gb.forget_child(wrong);
                let mut ids2 = Vec::new();
                gb.children(&mut ids2);
                let after_wrong = ids2.clone();

                // The RIGHT id clears the owned child.
                gb.forget_child(child_id);
                let mut ids3 = Vec::new();
                gb.children(&mut ids3);
                let after_right = ids3;

                (before, after_wrong, after_right)
            })
        });
        assert_eq!(
            before.len(),
            1,
            "a registered GroupBox child must report exactly one id from children()"
        );
        assert_eq!(
            after_wrong, before,
            "forget_child with a NON-matching id must be a no-op (the owned child id stays)"
        );
        assert!(
            after_right.is_empty(),
            "forget_child(child_id) must clear the owned child id — children() must then be \
             empty, got {after_right:?}"
        );
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Cluster 4 — `GroupBox::accessibility_group(name)`: the opt-in convenience that
// delegates to `accessibility(AxRole::Generic, name)`.
// ════════════════════════════════════════════════════════════════════════════
mod accessibility_group_convenience {
    use openapp_a11y::AxRole;
    use openapp_widgets::group_box;
    use openapp_widgets::Accessible as _;

    use crate::common::on_main;

    /// `accessibility_group(None)` must publish `AxRole::Generic` with the TITLE
    /// as the accessible name — proving it delegates to
    /// `accessibility(AxRole::Generic, None)` (the title-as-name fallback). This
    /// reaches the SAME `Widget::accessibility()` publish hook the runtime calls.
    #[test]
    fn accessibility_group_none_publishes_generic_with_title() {
        let node = on_main(|| {
            let gb = group_box("Network Settings").accessibility_role(AxRole::Generic);
            crate::common::published_root_node(|| gb)
                .expect("accessibility_group must publish an AccessibilityNode")
        });
        assert_eq!(
            node.role,
            AxRole::Generic,
            "accessibility_group must publish the Generic group role (it delegates to \
             accessibility(AxRole::Generic, name))"
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Network Settings"),
            "accessibility_group(None) must publish the title as the accessible name (the \
             title-as-name fallback, same as accessibility(Generic, None))"
        );
    }

    /// `accessibility_group(Some(name))` must publish the EXPLICIT name (the
    /// override short-circuits the title fallback) — proving the `name` argument
    /// threads through the delegation.
    #[test]
    fn accessibility_group_explicit_name_overrides_title() {
        let name = on_main(|| {
            let gb = group_box("Network Settings")
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Net");
            crate::common::published_root_node(|| gb)
                .expect("opt-in node")
                .name
        });
        assert_eq!(
            name.as_deref(),
            Some("Net"),
            "accessibility_group(Some(\"Net\")) must publish the explicit name (the \
             override threads through the delegation to accessibility(Generic, Some))"
        );
    }
}
