//! Integration test for [`openapp_widgets::ScrollController::ensure_visible`].
//!
//! Maps directly to PLAN §8.2 widgets-block #4 — the load-bearing test
//! for P1.11. Four cases:
//! 1. Off-screen rect is brought into the viewport (the canonical case).
//! 2. Already-visible rect leaves offset unchanged.
//! 3. Rect above the current offset scrolls the offset upward.
//! 4. Rect at the trailing content edge is clamped to a valid offset.
//!
//! Tests live at file root (no `mod tests { }` wrapper) so each test
//! name appears verbatim in the `cargo test` output (e.g.
//! `ensure_visible_brings_offscreen_rect_into_viewport`).
//!
//! ## Singleton-worker pattern
//!
//! `openapp-signals` enforces single-threaded access via a process-global
//! `OnceLock<ThreadId>` (see the lengthier note in
//! `tests/scroll_methods.rs`). We mirror the singleton-worker pattern
//! here so all four `#[test]`s in this binary run on one shared thread
//! inside a fresh [`SignalScope`].

use openapp_geo::space::{Content, Point as SpacePoint};
use openapp_geo::Size;
type Point = SpacePoint<Content>;
use openapp_signals::SignalScope;
use openapp_widgets::ScrollController;

/// Run `body` on the singleton worker thread inside a fresh
/// [`SignalScope`]. Panics from `body` propagate back to the caller.
fn run_in_scope<F>(body: F)
where
    F: FnOnce(&ScrollController) + Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let c = ScrollController::new();
            body(&c);
        });
    })
}

#[test]
fn ensure_visible_brings_offscreen_rect_into_viewport() {
    run_in_scope(|c| {
        // 10000×10000 content (per PLAN §8.2 #4); 800×600 viewport.
        c.set_content_size_for_test(Size {
            width: 10000.0,
            height: 10000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 800.0,
            height: 600.0,
        });

        // Rect at (5000, 7000), size (50, 50) — currently offscreen at
        // the initial offset (0, 0).
        let target = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(5000.0, 7000.0),
            size: Size {
                width: 50.0,
                height: 50.0,
            },
        };
        c.ensure_visible(target);

        let off = c.offset_signal().get();
        let view = c.viewport_size_signal().get();
        // Target's leading edges must be within the viewport's leading edges.
        assert!(
            off.x <= target.origin.x,
            "offset.x = {} is past target.x = {}",
            off.x,
            target.origin.x
        );
        assert!(
            off.y <= target.origin.y,
            "offset.y = {} is past target.y = {}",
            off.y,
            target.origin.y
        );
        // Target's trailing edges must be within the viewport's trailing edges.
        assert!(
            off.x + view.width >= target.origin.x + target.size.width,
            "viewport right ({}) < target right ({})",
            off.x + view.width,
            target.origin.x + target.size.width
        );
        assert!(
            off.y + view.height >= target.origin.y + target.size.height,
            "viewport bottom ({}) < target bottom ({})",
            off.y + view.height,
            target.origin.y + target.size.height
        );
    });
}

#[test]
fn ensure_visible_no_op_when_rect_already_visible() {
    run_in_scope(|c| {
        c.set_content_size_for_test(Size {
            width: 10000.0,
            height: 10000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 800.0,
            height: 600.0,
        });
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0));
        let target = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(100.0, 100.0),
            size: Size {
                width: 50.0,
                height: 50.0,
            },
        };
        c.ensure_visible(target);
        let off = c.offset_signal().get();
        assert_eq!(off, Point::new(0.0, 0.0));
    });
}

#[test]
fn ensure_visible_scrolls_up_when_rect_above_offset() {
    run_in_scope(|c| {
        c.set_content_size_for_test(Size {
            width: 10000.0,
            height: 10000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 800.0,
            height: 600.0,
        });
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 5000.0));
        let target = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(100.0, 200.0),
            size: Size {
                width: 50.0,
                height: 50.0,
            },
        };
        c.ensure_visible(target);
        // The rect's top is above the current offset; the leading-edge
        // case wins and offset.y snaps to the rect's top.
        assert_eq!(c.offset_signal().get().y, 200.0);
    });
}

#[test]
fn ensure_visible_clamps_when_target_exceeds_content() {
    run_in_scope(|c| {
        c.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 800.0,
            height: 600.0,
        });
        let target = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(950.0, 950.0),
            size: Size {
                width: 50.0,
                height: 50.0,
            },
        };
        c.ensure_visible(target);
        let off = c.offset_signal().get();
        // Maximum valid offset is (content - viewport) = (200, 400).
        assert!(
            off.x <= 200.0,
            "offset.x = {} exceeds max valid offset.x = 200",
            off.x
        );
        assert!(
            off.y <= 400.0,
            "offset.y = {} exceeds max valid offset.y = 400",
            off.y
        );
    });
}
