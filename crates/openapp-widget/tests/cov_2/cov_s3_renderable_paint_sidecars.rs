//! §3.2 — coverage tests for the [`Renderable`] layer (`paint`) and the
//! [`PaintCtx`] sidecar surface (P3.7b /
//! P4.10.15 / P4.27d): `scale_factor`, `damage_rect`, `widget_bounds()`,
//! `queue_drop()`, `window_id()`, and the arena pseudo-state reads.
//!
//! `Renderable` is read-only w.r.t. widget state (`&self` everywhere).
//! Here we pin:
//!   - PaintCtx scale-factor + damage-rect plumbing across 0.5/1/2/3/4×
//!     and None/Some/full-window damage.
//!   - `widget_bounds()` degrades to None with no sidecar attached, and
//!     resolves to Some when a sidecar IS attached (via the field).
//!   - `queue_drop()` is a no-op when no drop queue is attached, and
//!     pushes when one is.
//!   - `window_id()` falls back to `WindowId::MAIN` outside a paint scope.
//!   - `arena.pseudo_state_bits()` reads through the PaintCtx-borrowed
//!     arena.
//!
//! No signal runtime is touched (pseudo-state sidecar uses Cell storage),
//! so these run inline.

use std::cell::RefCell;

use openapp_geo::Rect;
use openapp_platform::WindowId;
use openapp_widget::{
    pseudo, test_support::WidgetBounds, PaintCtx, Renderable, Widget, WidgetArena,
};

// ─── MockPainter (mirror of the test painter in src/runtime.rs) ─────────────

use openapp_paint::test_support::mock::MockPainter;
// ─── a leaf that records its paint scale + damage observation, and reads
//     pseudo-state ───────────────────────────────────────────────────────────

struct ProbeWidget {
    /// Records the scale_factor seen at the last paint.
    seen_scale: RefCell<Option<f32>>,
    /// Records the damage_rect seen at the last paint.
    seen_damage: RefCell<Option<Option<Rect>>>,
    /// Records the pseudo-state bits read at the last paint.
    seen_bits: RefCell<Option<openapp_widget::PseudoBits>>,
}
impl ProbeWidget {
    fn new() -> Self {
        Self {
            seen_scale: RefCell::new(None),
            seen_damage: RefCell::new(None),
            seen_bits: RefCell::new(None),
        }
    }
}
impl Renderable for ProbeWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        *self.seen_scale.borrow_mut() = Some(ctx.scale_factor);
        *self.seen_damage.borrow_mut() = Some(ctx.damage_rect);
        // Read our own pseudo-state sidecar through the borrowed arena.
        *self.seen_bits.borrow_mut() = Some(ctx.arena.pseudo_state_bits(ctx.widget_id()));
    }
}
impl Widget for ProbeWidget {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// ─── PaintCtx scale-factor + damage plumbing ────────────────────────────────

fn paint_probe(scale: f32, damage: Option<Rect>) -> (Option<f32>, Option<Option<Rect>>) {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0);

    // The widget reads ctx fields during paint and records them.
    {
        let mut ctx =
            PaintCtx::new_with_damage(&mut painter, theme.clone(), scale, id, &arena, damage);
        let w = arena.get(id).unwrap();
        <dyn Widget as Renderable>::paint(w, &mut ctx, bounds);
    }
    let probe = (arena.get(id).unwrap() as &dyn ::std::any::Any)
        .downcast_ref::<ProbeWidget>()
        .unwrap();
    let scale = *probe.seen_scale.borrow();
    let damage = *probe.seen_damage.borrow();
    (scale, damage)
}

#[test]
fn paint_ctx_propagates_scale_factor_across_range() {
    for &scale in &[0.5f32, 1.0, 2.0, 3.0, 4.0] {
        let (seen_scale, _) = paint_probe(scale, None);
        assert_eq!(
            seen_scale,
            Some(scale),
            "scale_factor must reach paint body"
        );
    }
}

#[test]
fn paint_ctx_damage_none_is_distinct_from_some() {
    let (_, dmg_none) = paint_probe(2.0, None);
    assert_eq!(dmg_none, Some(None), "Phase-1 caller: damage_rect None");

    let r = openapp_geo::space::Rect::new(1.0, 2.0, 3.0, 4.0);
    let (_, dmg_some) = paint_probe(2.0, Some(r));
    assert_eq!(
        dmg_some,
        Some(Some(r)),
        "damage rect reaches the paint body"
    );
}

// ─── widget_bounds() accessor: None graceful + Some lookup ──────────────────

#[test]
fn widget_bounds_degrades_to_none_without_sidecar() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();
    let ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
    // No sidecar attached → graceful None.
    assert!(ctx.widget_bounds(id).is_none());
}

#[test]
fn widget_bounds_resolves_when_sidecar_attached() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    // A second widget id that will NOT be in the sidecar (insert before
    // the ctx immutably borrows the arena).
    let (other, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();

    let mut bounds_sidecar = WidgetBounds::new();
    let r = openapp_geo::space::Rect::new(5.0, 6.0, 30.0, 40.0);
    bounds_sidecar.insert(id, r);

    let mut ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
    ctx.widget_bounds = Some(&bounds_sidecar);
    assert_eq!(
        ctx.widget_bounds(id),
        Some(r),
        "an attached sidecar resolves the widget's rect"
    );
    // A widget id not in the sidecar still yields None.
    assert!(ctx.widget_bounds(other).is_none());
}

// ─── queue_drop(): no-op off the runtime; enqueues when the runtime queues ───

#[test]
fn queue_drop_is_noop_without_queue() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();
    let ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
    // Must not panic; nothing observable happens.
    ctx.queue_drop(id);
    drop(ctx);
    assert_eq!(arena.state(id), openapp_widget::NodeState::Live);
}

#[test]
fn queue_drop_enqueues_when_the_runtime_queues_drops() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();

    let mut ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
    ctx.queues_drops = true;
    ctx.queue_drop(id);
    drop(ctx);
    assert_eq!(
        arena.state(id),
        openapp_widget::NodeState::Dropping,
        "the drop is recorded in the arena's lifecycle"
    );
}

// ─── window_id() MAIN fallback ──────────────────────────────────────────────

#[test]
fn window_id_falls_back_to_main_outside_scope() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();
    let ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &arena);
    assert_eq!(
        ctx.window_id(),
        WindowId::MAIN,
        "outside a PaintScope, window_id() defaults to MAIN"
    );
}

// ─── pseudo-state reads through the PaintCtx-borrowed arena ──────────────────

#[test]
fn pseudo_state_bits_read_through_paint_ctx_arena() {
    let mut arena = WidgetArena::new();
    let (id, _) = arena.insert(Box::new(ProbeWidget::new()));
    // The subject is a PaintCtx read of a declared input, not runtime focus
    // routing (covered by the driver tests).
    let input = WidgetArena::for_detached_paint(id, pseudo::FOCUS);

    let theme = openapp_style::ComputedStyle::root_default();
    let mut painter = MockPainter::default();
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0);
    {
        let mut ctx = PaintCtx::new(&mut painter, theme.clone(), 1.0, id, &input);
        let w = arena.get(id).unwrap();
        <dyn Widget as Renderable>::paint(w, &mut ctx, bounds);
    }
    let probe = (arena.get(id).unwrap() as &dyn ::std::any::Any)
        .downcast_ref::<ProbeWidget>()
        .unwrap();
    let bits = probe.seen_bits.borrow().expect("paint recorded bits");
    assert!(bits & pseudo::FOCUS != 0, "paint body read the FOCUS bit");
}
