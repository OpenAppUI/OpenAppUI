//! [`FaultPane`], the Environment workspace's RIGHT pane: live
//! fault-injection knobs.
//!
//! # What it answers
//!
//! "Does my UI recover from a dropped frame / a swallowed damage set / a stalled
//! paint / a delayed completion / a stale scale?" — the questions the harness
//! answers in tests via `HeadlessHarness::faults()`, surfaced LIVE. Two
//! [`pane_kit::section`] groups — RENDER (Drop N frames, Force full clear,
//! Swallow damage, Slow paint) and TIMING (Stale scale, Delay async) — of real
//! interactive controls, each bound to a pane-owned [`Signal`]; a scope-local
//! effect turns each change into ONE [`devtools_bridge`] `Fault` request applied
//! to the LIVE inspected window (the SAME runtime seams the harness knobs now
//! share a vantage with). A `WARN` ARMED banner with a "Disarm all" control
//! spans the pane top while [`devtools_bridge::armed_faults`] is non-default;
//! each armed knob shows a [`dp::DANGER`] dot. Disarmed, the banner reads the
//! empty state.
//!
//! # No feedback loop
//!
//! The pane never subscribes to an inspected-window signal. It owns its control
//! Signals; the effects READ them and PUSH bridge requests, and the ARMED
//! banner + DANGER dots read [`devtools_bridge::armed_faults`] (a `Copy`
//! snapshot of the bridge state), never the inspected reactive graph.
//!
//! # One-shot vs persistent knobs (reactive-by-design)
//!
//! `Slider`s bind PERSISTENT knobs (Drop N / Slow paint / Delay async): a change
//! emits the current value (`0` disarms). The one-shot knobs (Force full clear /
//! Swallow damage / Stale scale) + "Disarm all" are MOMENTARY: a `switch` bound
//! to a pane-owned `bool` whose effect emits the request on the rising edge and
//! resets the bool (so the affordance is a press, not a sticky toggle, and the
//! ARMED truth stays the bridge's `armed_faults()`, not a control's own state).

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::Paint;
use openapp_platform::WindowId;
use openapp_signals::{EffectHandle, Signal};
use openapp_widget::devtools_bridge::{self, FaultRequest, InspectRequest};
use openapp_widget::Accessible as _;
use openapp_widget::{
    AccessibilityNode, PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};
use openapp_widgets::{switch, Slider};

use super::environment::{pane_extent, pane_offset, pane_viewport};
use crate::inner::devtools_palette as dp;
use crate::inner::pane_kit;

/// Per-row pitch (matches [`pane_kit::TOGGLE_ROW_HEIGHT`]).
const ROW_H: f32 = pane_kit::TOGGLE_ROW_HEIGHT;
/// Section band pitch.
const SEC_H: f32 = pane_kit::SECTION_HEIGHT;
/// Header band pitch.
const HEADER_H: f32 = pane_kit::HEADER_HEIGHT;
/// The STATUS / ARMED banner band pitch.
const BANNER_H: f32 = 24.0;
/// Right inset the controls align to.
const INSET: f32 = pane_kit::INSET;
/// The per-knob DANGER dot radius.
const DOT_R: f32 = 3.0;

/// The stale-scale multiplier the one-shot pin applies (× the real scale).
const STALE_SCALE_FACTOR: f32 = 1.5;

/// Child control indices (declaration order == `child_ids` order).
const N_CHILDREN: usize = 7;
const C_DROP: usize = 0;
const C_FULLCLEAR: usize = 1;
const C_SWALLOW: usize = 2;
const C_SLOW: usize = 3;
const C_STALE: usize = 4;
const C_DELAY: usize = 5;
const C_DISARM: usize = 6;

/// The y-offset (from the pane top) of each control's ROW, in child-index order.
fn row_top(child: usize) -> f32 {
    // banner · header · section RENDER · 4 rows · section TIMING · 2 rows.
    let render = BANNER_H + HEADER_H + SEC_H;
    let timing = render + 4.0 * ROW_H + SEC_H;
    match child {
        C_DROP => render,
        C_FULLCLEAR => render + ROW_H,
        C_SWALLOW => render + 2.0 * ROW_H,
        C_SLOW => render + 3.0 * ROW_H,
        C_STALE => timing,
        C_DELAY => timing + ROW_H,
        // The Disarm-all control lives in the STATUS banner, right-aligned.
        C_DISARM => 0.0,
        _ => 0.0,
    }
}

/// DevTools Fault pane — live fault-injection knobs.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct FaultPane {
    scroll: openapp_widgets::ScrollController,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,
    /// Child control widgets before arena registration (declaration order ==
    /// `C_*`). Drained in [`Self::register_children`].
    pending: Option<Vec<Box<dyn Widget>>>,
    /// Registered child ids (same order).
    child_ids: Vec<WidgetId>,
    /// Last-painted bounds (window-local logical px), unused for hit-testing
    /// (the controls own their hit areas) but kept for parity + future chips.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Scope-local request-emitting effects (kept alive for the pane's life).
    _effects: Vec<EffectHandle>,
}

impl FaultPane {
    /// Construct a Fault pane targeting [`WindowId::MAIN`].
    pub fn new(target: WindowId) -> Self {
        Self::for_window(target)
    }

    /// Construct a Fault pane whose `Fault` requests target `target`.
    fn for_window(target: WindowId) -> Self {
        let scroll = openapp_widgets::ScrollController::new();
        // Persistent ranged knobs (Slider-bound).
        let drop_n = Signal::new(0.0_f32);
        let slow_ms = Signal::new(0.0_f32);
        let delay_ms = Signal::new(0.0_f32);
        // Momentary one-shot knobs (switch-bound, effect resets on the rising
        // edge).
        let fullclear = Signal::new(false);
        let swallow = Signal::new(false);
        let stale = Signal::new(false);
        let disarm = Signal::new(false);

        let drop_slider = Slider::new(drop_n.clone())
            .range(0.0, 8.0)
            .step(1.0)
            .accessibility_label("Drop N frames");
        let fullclear_sw = switch(fullclear.clone()).accessibility_label("Force full clear");
        let swallow_sw = switch(swallow.clone()).accessibility_label("Swallow damage");
        let slow_slider = Slider::new(slow_ms.clone())
            .range(0.0, 50.0)
            .step(1.0)
            .accessibility_label("Slow paint");
        let stale_sw = switch(stale.clone()).accessibility_label("Stale scale");
        let delay_slider = Slider::new(delay_ms.clone())
            .range(0.0, 500.0)
            .step(10.0)
            .accessibility_label("Delay async");
        let disarm_sw = switch(disarm.clone()).accessibility_label("Disarm all");

        // Declaration order == the `C_*` indices.
        let pending: Vec<Box<dyn Widget>> = vec![
            Box::new(drop_slider),
            Box::new(fullclear_sw),
            Box::new(swallow_sw),
            Box::new(slow_slider),
            Box::new(stale_sw),
            Box::new(delay_slider),
            Box::new(disarm_sw),
        ];

        let mut effects = Vec::new();

        // Drop N frames → DropFrames(n) (0 disarms the drop).
        {
            let s = drop_n.clone();
            effects.push(openapp_signals::guarded_root_effect(move || {
                let n = s.get().round().max(0.0) as u32;
                devtools_bridge::request(InspectRequest::Fault {
                    window: target,
                    fault: FaultRequest::DropFrames(n),
                });
            }));
        }
        // Slow paint (ms) → SlowPaint(Some(ms)) while > 0, None at 0.
        {
            let s = slow_ms.clone();
            effects.push(openapp_signals::guarded_root_effect(move || {
                let ms = s.get().max(0.0);
                let fault = if ms > 0.0 {
                    FaultRequest::SlowPaint(Some(std::time::Duration::from_millis(ms as u64)))
                } else {
                    FaultRequest::SlowPaint(None)
                };
                devtools_bridge::request(InspectRequest::Fault {
                    window: target,
                    fault,
                });
            }));
        }
        // Delay async (ms) → DelayAsync(Some(ms)) while > 0, None at 0.
        {
            let s = delay_ms.clone();
            effects.push(openapp_signals::guarded_root_effect(move || {
                let ms = s.get().max(0.0);
                let fault = if ms > 0.0 {
                    FaultRequest::DelayAsync(Some(std::time::Duration::from_millis(ms as u64)))
                } else {
                    FaultRequest::DelayAsync(None)
                };
                devtools_bridge::request(InspectRequest::Fault {
                    window: target,
                    fault,
                });
            }));
        }
        // Force full clear (momentary): emit on the rising edge, then reset.
        effects.push(momentary(
            &fullclear,
            target,
            FaultRequest::ForceFullClearNext,
        ));
        // Swallow damage (momentary).
        effects.push(momentary(&swallow, target, FaultRequest::SwallowDamageNext));
        // Stale scale (momentary): pin the current scale × 1.5 for one frame.
        {
            let sig = stale.clone();
            effects.push(openapp_signals::guarded_root_effect(move || {
                if sig.get() {
                    devtools_bridge::request(InspectRequest::Fault {
                        window: target,
                        fault: FaultRequest::StaleScaleNext(STALE_SCALE_FACTOR),
                    });
                    sig.set(false);
                }
            }));
        }
        // Disarm all (momentary).
        effects.push(momentary(&disarm, target, FaultRequest::DisarmAll));

        Self {
            scroll,
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
            pending: Some(pending),
            child_ids: Vec::new(),
            geometry_bounds: Default::default(),
            _effects: effects,
        }
    }
}

/// A momentary one-shot effect: emit `fault` on `sig`'s rising edge, then reset
/// `sig` (so the switch is a press, not a sticky toggle). The reset re-runs the
/// effect once with `false` (a no-op), so it terminates.
fn momentary(sig: &Signal<bool>, target: WindowId, fault: FaultRequest) -> EffectHandle {
    let sig = sig.clone();
    openapp_signals::guarded_root_effect(move || {
        if sig.get() {
            devtools_bridge::request(InspectRequest::Fault {
                window: target,
                fault,
            });
            sig.set(false);
        }
    })
}

impl Renderable for FaultPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let armed = devtools_bridge::armed_faults();

        // Card surface.
        pane_kit::paint_pane_surface(ctx, bounds);
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        ctx.painter.translate(0.0, -pane_offset(&self.scroll).y);

        // ── STATUS / ARMED banner (top band) ──
        let banner = Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: BANNER_H,
            },
        };
        // The banner's words end before the Disarm-all switch at its trailing
        // end (a narrow pane elides them rather than painting under it).
        let text_x = banner.origin.x + INSET;
        let text_end = self
            .child_ids
            .get(C_DISARM)
            .and_then(|disarm| ctx.child_bounds(*disarm))
            .map_or(banner.origin.x + banner.size.width - INSET, |disarm| {
                disarm.origin.x - INSET
            });
        let fit = |text: &str| pane_kit::elide_to_width(text, 12.0, (text_end - text_x).max(0.0));
        if armed.is_armed() {
            ctx.painter.fill_rect(banner, &Paint::Solid(dp::WARN));
            let n = armed.armed_count();
            let label = format!(
                "ARMED — {n} fault{} perturbing the inspected app",
                if n == 1 { "" } else { "s" }
            );
            draw_text(
                ctx,
                Point::new(text_x, banner.origin.y + 6.0),
                &fit(&label),
                12.0,
                dp::BG,
            );
        } else {
            draw_text(
                ctx,
                Point::new(text_x, banner.origin.y + 6.0),
                &fit("No faults armed — the inspected app runs unperturbed"),
                12.0,
                dp::TEXT_SECONDARY,
            );
        }

        // ── Header ──
        let header = Rect {
            origin: Point::new(bounds.origin.x, bounds.origin.y + BANNER_H),
            size: Size {
                width: bounds.size.width,
                height: HEADER_H,
            },
        };
        pane_kit::header(
            ctx,
            header,
            "Fault injection",
            Some("live render + timing faults"),
        );

        // ── Section bands ──
        let sec = |ctx: &mut PaintCtx<'_>, top: f32, label: &str| {
            pane_kit::section(
                ctx,
                Rect {
                    origin: Point::new(bounds.origin.x, bounds.origin.y + top),
                    size: Size {
                        width: bounds.size.width,
                        height: SEC_H,
                    },
                },
                label,
            );
        };
        sec(ctx, BANNER_H + HEADER_H, "Render");
        sec(ctx, BANNER_H + HEADER_H + SEC_H + 4.0 * ROW_H, "Timing");

        // ── Row labels + per-knob DANGER dots (read from armed_faults) ──
        let rows = [
            (C_DROP, "Drop N frames", armed.drop_frames > 0),
            (C_FULLCLEAR, "Force full clear", armed.force_full_clear_next),
            (C_SWALLOW, "Swallow damage", armed.swallow_damage_next),
            (C_SLOW, "Slow paint", armed.slow_paint.is_some()),
            (C_STALE, "Stale scale", armed.stale_scale_next.is_some()),
            (C_DELAY, "Delay async", armed.delay_async.is_some()),
        ];
        for (child, label, knob_armed) in rows {
            let top = row_top(child);
            let row = Rect {
                origin: Point::new(bounds.origin.x, bounds.origin.y + top),
                size: Size {
                    width: bounds.size.width,
                    height: ROW_H,
                },
            };
            pane_kit::toggle_row(ctx, row, label);
            if knob_armed {
                ctx.painter.fill_circle(
                    Point::new(
                        row.origin.x + INSET + DANGER_DOT_X,
                        row.origin.y + ROW_H * 0.5,
                    ),
                    DOT_R,
                    &Paint::Solid(dp::DANGER),
                );
            }
        }
        ctx.painter.restore();
    }
}

/// The x-offset (past the row label) of the per-knob DANGER dot.
const DANGER_DOT_X: f32 = 120.0;

impl Widget for FaultPane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FaultPane"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(super::environment::pane_bar(
            pane_viewport(&self.scroll, openapp_widget::ScrollAxes::Vertical)
                .children()
                .extent(|_: &Self, _ctx, bounds| {
                    pane_extent(bounds, row_top(C_DELAY) + ROW_H + INSET)
                }),
            openapp_widget::ScrollbarMode::Always,
            |pane: &Self| &pane.bar_parts,
        ));
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.child_ids);
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child_ids.is_empty() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if self.child_ids.is_empty() {
            return None;
        }
        let size_of = |i: usize| -> Size {
            solved_children
                .get(i)
                .map(|child| child.size)
                .unwrap_or(Size {
                    width: 0.0,
                    height: 0.0,
                })
        };
        let right = own_solved_size.width;
        let mut children: Vec<StructuralChildPlacement> = Vec::with_capacity(N_CHILDREN);
        for (i, id) in self.child_ids.iter().enumerate() {
            let cs = size_of(i);
            // Each control is right-aligned in its row, height clamped to the
            // row pitch (the in-flow reconcile stretches children to the
            // container's cross-axis extent; clamp so the hit area + AX bounds
            // don't span the whole pane — the EnvironmentPane discipline). The
            // Disarm control sits in the STATUS banner (row_top == 0).
            let band = if i == C_DISARM { BANNER_H } else { ROW_H };
            let top = row_top(i);
            let h = cs.height.min(band);
            let x = right - INSET - cs.width;
            let y = top + (band - h) * 0.5;
            children.push(StructuralChildPlacement::new(
                *id,
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
                    size: Size {
                        width: cs.width,
                        height: h,
                    },
                },
            ));
        }
        // du-10 (V3) — defer OWN size to the parent SplitView's placement slot
        // (like SplitView itself) instead of pinning own_size to the full-window
        // layout result, so a narrow vertical split does not let this pane run
        // past the window bottom.
        Some(StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(pending) = self.pending.take() {
            for w in pending {
                let (id, _) = arena.insert_dyn(w);
                self.child_ids.push(id);
            }
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // The controls publish their own AX; the pane is a plain container.
        None
    }
}

/// Draw `text` at `origin` in the DevTools chrome palette (theme-independent:
/// the inspector paints its own palette, never the inspected app's
/// theme).
fn draw_text(
    ctx: &mut PaintCtx<'_>,
    origin: Point<Committed>,
    text: &str,
    size: f32,
    color: openapp_paint::Color,
) {
    let para = openapp_text::LaidOutParagraph::from_simple_string(
        text,
        size,
        color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(&para, origin);
}
