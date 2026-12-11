//! §3.2 CONFORMANCE — `PaintCtx` documented PUBLIC fields.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:475–482`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! pub struct PaintCtx<'a> {
//!     pub painter: &'a mut dyn Painter,
//!     pub theme: &'a ComputedStyle,
//!     pub scale_factor: f32,
//!     pub damage_rect: Option<Rect>,
//!     pub target: PaintTarget,   // <- DIVERGENT: see conf_s3_3_2_paint_ctx_target_field.rs
//!     /* internal fields hidden */
//! }
//! ```
//!
//! GREEN conformance tests for the FOUR fields the code DOES provide as
//! public (`painter`, `theme`, `scale_factor`, `damage_rect` —
//! `crates/openapp-widget/src/paint.rs:63–71`). This integration test is a
//! separate crate, so direct field access proves each is `pub`. (The
//! divergent `target` field is pinned RED separately.)

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// §3.2:476–479 — `painter`, `theme`, `scale_factor`, `damage_rect` are
/// PUBLIC fields, readable directly from an external crate.
#[test]
fn paint_ctx_public_fields_are_directly_accessible() {
    let style = ComputedStyle::root_default();
    let mut arena = WidgetArena::new();
    let (wid, _h): (WidgetId, _) = arena.insert(Box::new(Leaf));
    let mut mock = MockPainter::default();
    let painter: &mut dyn Painter = &mut mock;
    // Phase 5.8 `p58-02` — `PaintCtx.theme` is an OWNED `ComputedStyle`; the
    // constructor takes it by value. The public-field assertion
    // semantics below are PRESERVED — `theme` is still `pub`, now read by ref
    // off the owned value.
    let ctx = PaintCtx::new(painter, style.clone(), 2.5, wid, &arena);

    // §3.2:478 — scale_factor: public f32.
    assert_eq!(
        ctx.scale_factor, 2.5,
        "ARCH §3.2:478 — PaintCtx::scale_factor is a public f32 field"
    );
    // §3.2:479 — damage_rect: public Option<Rect>, None at construction.
    assert_eq!(
        ctx.damage_rect, None,
        "ARCH §3.2:479 — PaintCtx::damage_rect is a public Option<Rect> \
         (None until Phase-3 damage tracking populates it)"
    );
    // §3.2:477 — theme: public ComputedStyle (Phase 5.8 `p58-02` — owned by
    // value). Still a PUBLIC field; take `&` to bind it to a `&ComputedStyle`.
    let _theme: &ComputedStyle = &ctx.theme;
    // §3.2:476 — painter: public &mut dyn Painter (call a Painter method
    // directly through the public field).
    ctx.painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 1.0, 1.0),
        &openapp_paint::Paint::TRANSPARENT,
    );
}
