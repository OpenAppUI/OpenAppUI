//! Container paint-call assertions (P1.8).
//!
//! Phase-1 paint coverage uses a recording `MockPainter` (in
//! `tests/common/mod.rs`) and asserts on the *call sequence*, not on
//! rasterized pixels — Phase 1 has no Container goldens because
//! Container's only visible state in Phase 1 is the background fill,
//! and the proptest in `column_row_layout.rs` already covers layout
//! correctness.
//!
//! Tests:
//! - `container_paints_background_when_set`
//! - `container_paints_shadow_before_background`
//! - `container_with_no_child_returns_zero_size`

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Shadow};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{container, Container};

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock, solved_size, PaintCall};

/// Count `FillRrect` calls recorded by a `MockPainter`.
fn fill_rrect_count(painter: &common::MockPainter) -> usize {
    painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
        .count()
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

/// `Container::paint` calls `fill_rrect` with the configured background
/// when one is set; no `fill_rrect` call appears when no background is
/// configured.
#[test]
fn container_paints_background_when_set() {
    let painter = on_main(|| {
        let with_bg: Container =
            container().background(Paint::Solid(Color::rgba(0xFF, 0x00, 0x00, 0xFF)));
        paint_into_mock(&with_bg, BOUNDS)
    });
    let bg_calls = painter
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
        .count();
    assert_eq!(bg_calls, 1, "expected 1 fill_rrect call, got {}", bg_calls);

    // Sanity: no background → no fill_rrect call.
    let painter2 = on_main(|| {
        let no_bg: Container = container();
        paint_into_mock(&no_bg, BOUNDS)
    });
    let bg_calls_2 = painter2
        .calls
        .iter()
        .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
        .count();
    assert_eq!(
        bg_calls_2, 0,
        "container with no background should not call fill_rrect"
    );

    // Own-body painting leaves pending children inert. Mounted frame painting
    // includes the child once; painting the registered owner's body alone
    // still draws only the owner. Keep all three observable counts.
    let bare_inline_count = on_main(|| {
        let outer: Container = openapp_widget::build_arena::paint_build(|| {
            container()
                .background(Paint::Solid(Color::rgba(0x11, 0x22, 0x33, 0xFF)))
                .body(container().background(Paint::Solid(Color::rgba(0x44, 0x55, 0x66, 0xFF))))
        });
        fill_rrect_count(&paint_into_mock(&outer, BOUNDS))
    });
    assert_eq!(
        bare_inline_count, 1,
        "own-body painting must not draw an unregistered child"
    );

    let mounted_count = on_main(|| {
        let mut harness = common::mount(BOUNDS.size, || {
            container()
                .background(Paint::Solid(Color::rgba(0x11, 0x22, 0x33, 0xFF)))
                .body(container().background(Paint::Solid(Color::rgba(0x44, 0x55, 0x66, 0xFF))))
        });
        let mut painter = common::MockPainter::new();
        common::paint_frame_into(&mut harness, &mut painter);
        fill_rrect_count(&painter)
    });
    assert_eq!(
        mounted_count, 2,
        "the mounted frame paints owner and child exactly once"
    );

    let post_reg_count = on_main(|| {
        let mut outer: Container = openapp_widget::build_arena::paint_build(|| {
            container()
                .background(Paint::Solid(Color::rgba(0x11, 0x22, 0x33, 0xFF)))
                .body(container().background(Paint::Solid(Color::rgba(0x44, 0x55, 0x66, 0xFF))))
        });
        // Migrate the inline child into a real arena: drains
        // self.child.take() and sets child_id (container.rs:426-441).
        let mut arena = WidgetArena::new();
        outer.register_children(&mut arena);
        fill_rrect_count(&paint_into_mock(&outer, BOUNDS))
    });
    assert_eq!(
        post_reg_count, 1,
        "(dual-path POST-REGISTRATION) child_id Some, self.child None → \
         the inline `if let Some(child) = self.child` at container.rs:328 \
         is SKIPPED, so ONLY the outer background fill is recorded (1 \
         FillRrect); the runtime paints the arena child, not \
         Container::paint. Re-enabling inline child paint in the \
         post-registration case would double-paint the child and push \
         this back to 2 → RED."
    );
}

/// When both shadow and background are configured, the painter records
/// `draw_shadow` BEFORE `fill_rrect` — the canonical paint order per
/// the P1.8 card §"Container: layout + paint" item 2.
#[test]
fn container_paints_shadow_before_background() {
    let painter = on_main(|| {
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(0.0, 4.0),
            8.0,
            Color::rgba(0x00, 0x00, 0x00, 0x80),
        );
        let with_both = container()
            .shadow(shadow)
            .background(Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
        paint_into_mock(&with_both, BOUNDS)
    });

    // Find the indices of the first DrawShadow and the first FillRrect.
    let shadow_idx = painter
        .calls
        .iter()
        .position(|c| matches!(c, PaintCall::DrawShadow { .. }))
        .expect("expected at least one DrawShadow call");
    let fill_idx = painter
        .calls
        .iter()
        .position(|c| matches!(c, PaintCall::FillRrect { .. }))
        .expect("expected at least one FillRrect call");
    assert!(
        shadow_idx < fill_idx,
        "shadow at {} should precede background fill at {}",
        shadow_idx,
        fill_idx,
    );

    // ── Post-registration sibling: shadow+background record, child does NOT ──
    //
    // ARCH §6.5 L2061-2068 + container.rs:328-340. The shadow/background
    // steps (container.rs:283-314) run in BOTH the inline and the
    // post-registration paths — only Step 3 (child paint, container.rs:
    // 328) forks. After arena registration (child_id Some, self.child
    // None) the inline child-paint is skipped, so a container with a
    // shadow + background + child still records exactly ONE DrawShadow
    // and ONE FillRrect (the outer's own) and ZERO additional child
    // fills. Re-enabling inline child paint post-registration would add
    // the child's FillRrect → the count below goes to 2 → RED.
    let (shadow_count, fill_count) = on_main(|| {
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(0.0, 4.0),
            8.0,
            Color::rgba(0x00, 0x00, 0x00, 0x80),
        );
        let mut outer: Container = openapp_widget::build_arena::paint_build(|| {
            container()
                .shadow(shadow)
                .background(Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)))
                .body(container().background(Paint::Solid(Color::rgba(0x44, 0x55, 0x66, 0xFF))))
        });
        let mut arena = WidgetArena::new();
        outer.register_children(&mut arena);
        let painter = paint_into_mock(&outer, BOUNDS);
        let sc = painter
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawShadow { .. }))
            .count();
        let fc = painter
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
            .count();
        (sc, fc)
    });
    assert_eq!(
        shadow_count, 1,
        "(post-registration) outer shadow still drawn (Step 1 runs in \
         both paths)"
    );
    assert_eq!(
        fill_count, 1,
        "(post-registration) ONLY the outer background fill is recorded; \
         the child-paint fork at container.rs:328 is a no-op when \
         child_id is set (not self.child). Re-enabling inline child \
         paint post-registration would record the child's FillRrect → 2."
    );
}

/// `Container::layout` with no child returns the constraints' min size
/// (i.e. zero when the constraints permit zero). The card §"Container:
/// layout + paint" item 1 specifies "If no child: c.constrain(Size::ZERO)."
#[test]
fn container_with_no_child_returns_zero_size() {
    let constraints = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: 1000.0,
            height: 1000.0,
        },
    };
    let size = on_main(move || {
        let empty = || container().padding(Insets::default());
        solved_size(constraints, empty)
    });
    assert_eq!(size.width, 0.0, "expected zero width, got {}", size.width);
    assert_eq!(
        size.height, 0.0,
        "expected zero height, got {}",
        size.height
    );

    // ── Dual-path layout-return fork (ARCH §6.5 L2061-2068) ──
    //
    // Container::layout (container.rs:240-270) has THREE forks:
    //   - INLINE (self.child Some): returns padding+intrinsic
    //     (container.rs:254-257).
    //   - POST-REGISTRATION (child_id Some, self.child None): returns
    //     c.constrain(c.max) (container.rs:268) so the container gets a
    //     non-zero bounds rect for the runtime's arena traversal.
    //   - EMPTY (neither): returns c.constrain(Size::default()) → 0×0
    //     (asserted above).
    // The empty case can't witness the pre/post divergence. Pin it with
    // a padded container holding a 50×50 child under the SAME 1000×1000
    // max constraint.
    let pad = Insets {
        top: 20.0,
        right: 20.0,
        bottom: 20.0,
        left: 20.0,
    };

    // (a) INLINE: padding+intrinsic = 50 + 2*20 = 90 on each axis.
    let inline_size = on_main(move || {
        let inline = || {
            openapp_widget::build_arena::paint_build(|| {
                container().padding(pad).body(common::test_box(50.0, 50.0))
            })
        };
        solved_size(constraints, inline)
    });
    assert_eq!(
        inline_size,
        Size {
            width: 90.0,
            height: 90.0
        },
        "(layout INLINE) self.child Some → padding+intrinsic (50 + 2*20 = \
         90) per container.rs:254-257"
    );
}
