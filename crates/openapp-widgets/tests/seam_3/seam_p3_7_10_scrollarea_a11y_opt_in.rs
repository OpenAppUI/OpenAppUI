//! **P3.7.10 — ScrollArea × A11y Matrix-1 closure (T7).**
//!
//! Audit Matrix-1 cell `ScrollArea × A11y` was `✗` pre-Phase-3.7. The
//! P3.7.10 closure (per
//! `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//! §Cell sub-axis row 2) lifts it to `✓` via this witness.
//!
//! # AP#15 disposition
//!
//! GREEN-on-landing per Phase 3.7 D1. ScrollArea gains the
//! `ScrollArea::accessibility(role, name)` builder + the
//! `Widget::accessibility()` opt-in impl in the same atomic commit
//! (Option A landing — production additive). Opt-in shape mirrors
//! `Button::accessibility` per the Wave C precedent (C1, C2, C5).
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `ScrollArea::accessibility(...)` → builder field stays
//! `None` → `Widget::accessibility` returns `None` → the positive test
//! flips RED. Revert the impl body to unconditional `None` → negative
//! test stays GREEN, positive flips RED. Together pin BOTH halves of
//! the opt-in shape.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::scroll_area;
use openapp_widgets::Accessible as _;

/// Minimal leaf widget so the ScrollArea has a non-trivial child to
/// host. Mirrors the `FixedSize` pattern in `scroll.rs`'s inline tests.
struct FixedChild;

impl Renderable for FixedChild {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 1000.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedChild"
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ScrollArea::accessibility() returns AccessibilityNode { role, name, value: None, state: default } when ScrollArea::accessibility(role, name) was called — per crates/openapp-widgets/src/scroll.rs Widget::accessibility impl
#[test]
fn scroll_area_publishes_accesskit_node_when_opted_in() {
    crate::common::on_main(|| {
        let area = || {
            scroll_area(FixedChild)
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Document scroll region")
        };
        let node = crate::common::published_root_node(area)
            .expect("ScrollArea::accessibility(...) was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "P3.7.10 — ScrollArea accessibility node must carry the \
             builder-supplied role. Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Document scroll region"),
            "P3.7.10 — ScrollArea accessibility node must carry the \
             builder-supplied name. Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.10 — ScrollArea accessibility node has no semantic value \
             (no text content; scroll-position is conveyed via AccessKit \
             scrollbar properties on the bar widget, not on the area). \
             Got value = {value:?}.",
            value = node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ScrollArea::accessibility() returns None when accessibility builder NOT called (opt-in negative; mirrors Button + Divider + TextField)
#[test]
fn scroll_area_publishes_no_accesskit_node_when_not_opted_in() {
    let area = openapp_widget::build_arena::detached_build(|| scroll_area(FixedChild));
    let node = <_ as Widget>::accessibility(&area);
    assert!(
        node.is_none(),
        "P3.7.10 — Default ScrollArea (no .accessibility() call) must \
         skip AT publishing per Button-mirror opt-in shape. Got \
         Some({:?}).",
        node,
    );
}

/// Smoke verifier — guard against the FixedChild rustdoc-only warning
/// trip: ensure the painter API path still constructs cleanly when
/// the ScrollArea is materialized with an opted-in role. The actual
/// paint behaviour is exercised in the ROI thumb test.
// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=ScrollArea with accessibility builder + Paint smoke; materialization + role propagation compile-witness
#[test]
fn scroll_area_with_accessibility_compiles_and_paints_smoke() {
    crate::common::on_main(|| {
        let area = || scroll_area(FixedChild).accessibility_role(AxRole::Generic);
        // Just verify role propagation in the smoke path.
        let node = crate::common::published_root_node(area).expect("opted-in");
        assert_eq!(node.role, AxRole::Generic);
        // Suppress unused-warning chain.
        let _paint: Paint = Paint::Solid(Color::rgba(0, 0, 0, 255));
    });
}
