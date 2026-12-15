//! **GAPS G14 — published AX nodes must carry on-screen geometry (bounds).**
//!
//! The bug this pins: our AccessKit publish path names every control correctly
//! (Accessibility Inspector shows all of them), yet VoiceOver refuses to
//! *navigate* into the window — the user lands on the top-level group and
//! cannot move the VO cursor onto any control ("you are on a window", no
//! descent).
//!
//! ROOT CAUSE: a published `accesskit::Node` with no `bounds` reports an
//! `NSRect::ZERO` accessibility frame on macOS (`accesskit_macos` node.rs
//! `accessibilityFrame` → `node.bounding_box().map_or(ZERO, ..)` for any
//! non-root node). Accessibility Inspector walks the tree *structurally* and so
//! shows zero-frame nodes; VoiceOver, which navigates by geometry, will not
//! place its cursor on a zero-frame element. So the control is *exposed* but
//! not *reachable*. The framework never attached geometry to any node — the
//! translator (`openapp_a11y::ax_node_to_accesskit`) copies role/name/state but
//! there is no `set_bounds`, and neither publish builder supplied one.
//!
//! THE CONTRACT (this witness): every published INTERACTIVE node carries a
//! `bounds` rect equal to the widget's committed layout rect, converted to the
//! space AccessKit expects — **physical pixels, top-left origin, relative to
//! the window container** (accesskit `Node::bounds` doc + `accesskit_macos`
//! `to_ns_rect`, which divides by `backingScaleFactor`). Our `WidgetBounds`
//! map holds window-local *logical* pixels, so the published rect is the
//! committed rect scaled by `Runtime::scale_factor()`, with no node transform.
//!
//! # Why RED at the current base (AP#15 source-presence idiom)
//!
//! At base, `build_full_ax_tree_with_lookup` emits each node via
//! `ax_node_to_accesskit` and never calls `set_bounds`, so every Button node's
//! `bounds()` is `None`. Assertion (1) then fails: `expect("… bounds …")`
//! panics on the first `None`. The tree is otherwise fully populated (name +
//! role are correct), so the SOLE reason this is RED is the missing geometry.
//!
//! # AP#18 revert that re-REDs this
//!
//! Deleting the `set_bounds` wiring in either publish builder (or the
//! `bounds_of` closure in `Runtime::publish_full_ax_tree`) drops `bounds` back
//! to `None` and re-REDs assertion (1). Dropping the `× scale_factor()`
//! conversion (publishing logical px) re-REDs assertion (3) whenever the scale
//! factor is not 1.0. DO NOT delete or `#[ignore]` this file.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::Size;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column};

/// Drive a REAL headless publish over a column of two labeled buttons and
/// assert every published Button node carries a non-empty `bounds` rect that
/// matches its committed layout rect scaled into physical pixels.
#[test]
fn published_interactive_nodes_carry_committed_bounds_in_physical_px() {
    on_main(|| {
        let _theme_guard = force_system_theme_for_test(Theme::light());

        // Two labeled buttons (name-from-content ⇒ both publish `Role::Button`).
        let mut app = WidgetApp::new(|| {
            WidgetApp::root(column().child(button("Save")).child(button("Cancel")))
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-bounds-witness");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        // Two ticks settle the theme-signal effect flush + layout so the
        // `WidgetBounds` sidecar is populated before we publish.
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime exists after window_created");

        let scale = runtime.scale_factor() as f64;

        // Ground truth: the committed layout rects of the two buttons, scaled
        // into the physical-px / top-left space AccessKit publishes in. Keyed
        // by role from the arena so the witness is independent of the audit's
        // own node-id mapping.
        let root_id = runtime.root().expect("runtime root is the column");
        let mut child_ids = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("column root is in the arena")
            .children(&mut child_ids);
        assert_eq!(child_ids.len(), 2, "the column registered its two buttons");

        let committed = runtime.bounds_for_test_support();
        let mut expected: Vec<accesskit::Rect> = Vec::new();
        for &cid in &child_ids {
            let r = committed
                .get(cid)
                .unwrap_or_else(|| panic!("button {cid:?} has committed layout bounds"));
            assert!(
                r.size.width > 0.0 && r.size.height > 0.0,
                "precondition: button {cid:?} laid out to a non-empty rect (got {r:?})"
            );
            expected.push(accesskit::Rect {
                x0: r.origin.x as f64 * scale,
                y0: r.origin.y as f64 * scale,
                x1: (r.origin.x as f64 + r.size.width as f64) * scale,
                y1: (r.origin.y as f64 + r.size.height as f64) * scale,
            });
        }

        // The full activation tree — exactly what `request_initial_tree` hands
        // VoiceOver on attach.
        let update = runtime.publish_full_ax_tree().into_accesskit();

        // Collect every published Button node's bounds.
        let mut button_bounds: Vec<accesskit::Rect> = Vec::new();
        for (_id, node) in &update.nodes {
            if node.role() == accesskit::Role::Button {
                // (1) the geometry is present at all — the load-bearing fix.
                let b = node.bounds().expect(
                    "a published INTERACTIVE node must carry `bounds`; without it \
                     accesskit_macos reports NSRect::ZERO and VoiceOver cannot \
                     navigate onto the control (Inspector still shows it)",
                );
                // (2) the rect is non-empty — a degenerate/zero rect is as
                // unreachable as a missing one.
                assert!(
                    b.x1 > b.x0 && b.y1 > b.y0,
                    "published bounds must be a non-empty rect, got {b:?}"
                );
                button_bounds.push(b);
            }
        }

        // Non-vacuity: both labeled buttons published Button nodes.
        assert_eq!(
            button_bounds.len(),
            2,
            "both labeled buttons publish a Button node (name-from-content). \
             nodes = {:?}",
            update
                .nodes
                .iter()
                .map(|(_, n)| n.role())
                .collect::<Vec<_>>()
        );

        // (3) each published rect matches a committed rect × scale (pins the
        // logical→physical conversion + window-relative top-left space). A
        // regression that forgets `× scale_factor()` fails here whenever the
        // scale factor ≠ 1.0; a wrong coordinate space fails the match.
        for b in &button_bounds {
            let matched = expected.iter().any(|e| {
                (e.x0 - b.x0).abs() < 1.0
                    && (e.y0 - b.y0).abs() < 1.0
                    && (e.x1 - b.x1).abs() < 1.0
                    && (e.y1 - b.y1).abs() < 1.0
            });
            assert!(
                matched,
                "published Button bounds {b:?} must equal a committed rect × \
                 scale ({scale}); expected one of {expected:?}"
            );
        }
    });
}
