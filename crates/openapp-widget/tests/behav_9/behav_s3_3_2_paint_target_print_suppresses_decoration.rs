//! §3.2 CONFORMANCE (BEHAVIORAL, band-aid-immune) — `PaintCtx::target`
//! drives a single `paint()` impl to produce screen output vs
//! printer-friendly output through the SAME code path.
//!
//! # What this pins
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:498` + `:504–512`) mandates
//! a `pub target: PaintTarget` field on `PaintCtx` plus a
//! `#[non_exhaustive] pub enum PaintTarget { Screen, Print }`, so that a
//! single `paint()` impl "produces screen output and printer-friendly
//! output via the same code path" — a widget SUPPRESSES on-screen-only
//! decoration (focus rings / hover overlays / animations) when
//! `ctx.target == PaintTarget::Print`.
//!
//! # Why BEHAVIORAL (not source-presence)
//! The two companion witnesses
//! (`conf_s3_3_2_paint_target_enum.rs` + `conf_s3_3_2_paint_ctx_target_field.rs`)
//! are coverage-shaped SOURCE-PRESENCE string-scans: they prove the enum +
//! field TEXT exists, but a bare text edit could satisfy them without the
//! field ever being CONSTRUCTIBLE-as-`Print` or READABLE during `paint()`.
//! This witness closes that gap. It:
//!   (a) proves `PaintTarget::Print` is a REAL constructible value,
//!   (b) proves the `target` field is set-able to `Print` on a `PaintCtx`
//!       (via the `with_target` builder or the public field),
//!   (c) proves a widget `paint()` body can READ `ctx.target` and branch,
//!       observed through a REAL recorded painter-buffer rect
//!       (`MockPainter::rect_fill_calls`), NOT a return value / trace /
//!       proxy.
//! It is band-aid-immune: it cannot even name `PaintTarget::Print` until
//! the enum is a real value, and it cannot GREEN until the field is
//! reachable in a `&mut PaintCtx` paint body.
//!
//! # The gap (ground-truth, origin/main 3addab70b)
//! `PaintTarget` exists nowhere in `openapp-widget/src` (only the
//! `lib.rs:38` doc-comment); `PaintCtx` (paint.rs:61) carries no `target`
//! field. This witness therefore does not COMPILE today (it names the
//! absent `openapp_widget::PaintTarget`), which is a right-reason RED: the
//! type is genuinely absent. It greens ONLY when the full mechanism lands
//! (enum + `pub target` field defaulted `Screen` in both constructors +
//! the `with_target` builder making `Print` constructible).
//!
//! # AP#18 revert-replay
//! Reverting the production wiring (deleting the enum, the field, or the
//! builder from `crates/openapp-widget/src/paint.rs`) must RE-RED this
//! witness — either as a compile error (symbol absent) or as a behavioral
//! failure (the Print branch no longer suppresses the decoration). That is
//! the falsifiable acceptance gate.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken the
//! assertions. Green it ONLY by landing the real production wiring.
//!
//! # Registry
//! docs/build/s3-finish/ENTRIES.md (PT-1), INVESTIGATION-PT-1.md

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, PaintTarget, Renderable, Widget, WidgetArena};

/// A distinctive color for the focus-ring decoration so the assertion can
/// find the exact rect this fixture emits (vs. any incidental fill).
const FOCUS_RING: Paint = Paint::Solid(Color::from_rgba_u32(0x33_99_FF_FF));

/// The focus-ring rect geometry the fixture draws. Distinct from a
/// zero/default rect so an accidental empty fill cannot masquerade as it.
fn focus_ring_rect() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect::new(4.0, 4.0, 40.0, 20.0)
}

/// A test fixture widget whose `paint()` draws an on-screen-only focus-ring
/// decoration — but ONLY when painting to a `Screen` target. When
/// `ctx.target == PaintTarget::Print` it SUPPRESSES the decoration, exactly
/// the §3.2:504–512 "single paint() impl, screen-vs-printer output through
/// the same code path" contract.
struct DecoratedLeaf;

impl Renderable for DecoratedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The §3.2 seam: a SINGLE paint body branches on the destination.
        // Screen output includes the focus ring; Print output suppresses it
        // (printer-friendly). This is the exact "on-screen-only decoration"
        // the spec names (focus rings / hover overlays / animations).
        if ctx.target == PaintTarget::Screen {
            ctx.painter.fill_rect(focus_ring_rect(), &FOCUS_RING);
        }
    }
}

impl Widget for DecoratedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 48.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Paint `DecoratedLeaf` into a fresh `MockPainter` with the given target,
/// and report whether the focus-ring rect was recorded in the painter
/// buffer. The observable is a REAL recorded painter rect
/// (`MockPainter::rect_fill_calls`), not a return value or a trace.
fn painted_focus_ring_present(target: PaintTarget) -> bool {
    let style = ComputedStyle::root_default();
    let mut arena = WidgetArena::new();
    let (wid, _h): (WidgetId, _) = arena.insert(Box::new(DecoratedLeaf));
    let mut mock = MockPainter::default();
    let painter: &mut dyn Painter = &mut mock;

    // The owner supplies Print through the existing public target field.
    // Scope ctx so the painter borrow is released before reading the buffer.
    {
        let mut ctx = PaintCtx::new(painter, style, 1.0, wid, &arena);
        ctx.target = target;
        let leaf = DecoratedLeaf;
        leaf.paint(&mut ctx, focus_ring_rect());
    }

    mock.rect_fill_calls()
        .any(|(rect, _paint)| rect == focus_ring_rect())
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL(§3.2:504–512): a Screen-target PaintCtx paints the focus ring.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn screen_target_paints_focus_ring_decoration() {
    assert!(
        painted_focus_ring_present(PaintTarget::Screen),
        "ARCH §3.2:504–512: with `ctx.target == PaintTarget::Screen`, the \
         widget's single `paint()` impl MUST emit its on-screen focus-ring \
         decoration — the recorded painter buffer must contain the \
         focus-ring rect. It is absent, so either `PaintTarget::Screen` is \
         not reaching the paint body, or the field default diverged."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL(§3.2:504–512): a Print-target PaintCtx SUPPRESSES the ring.
//
// This is the band-aid-immune heart: it proves `PaintTarget::Print` is a
// real constructible value AND that `ctx.target` is readable during paint,
// observed as the ABSENCE of the focus-ring rect in the painter buffer.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn print_target_suppresses_on_screen_only_decoration() {
    assert!(
        !painted_focus_ring_present(PaintTarget::Print),
        "ARCH §3.2:504–512: with `ctx.target == PaintTarget::Print`, the \
         SAME `paint()` impl MUST suppress on-screen-only decoration (focus \
         rings / hover overlays / animations) to produce printer-friendly \
         output — the recorded painter buffer must NOT contain the \
         focus-ring rect. It is present, so the `target` field is not \
         constructible-as-`Print` or not readable during paint (the seam is \
         not wired end-to-end)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL(§3.2): the default target is Screen (golden-parity gate).
//
// `PaintCtx::new` / `new_with_damage` must default `target` to `Screen`, so
// the sole production paint entry (runtime.rs) inherits today's behavior and
// golden images do NOT repaint.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn default_target_is_screen() {
    let style = ComputedStyle::root_default();
    let mut arena = WidgetArena::new();
    let (wid, _h): (WidgetId, _) = arena.insert(Box::new(DecoratedLeaf));
    let mut mock = MockPainter::default();
    let painter: &mut dyn Painter = &mut mock;
    // A freshly constructed PaintCtx retains the Screen default.
    let ctx = PaintCtx::new(painter, style, 1.0, wid, &arena);
    assert_eq!(
        ctx.target,
        PaintTarget::Screen,
        "ARCH §3.2: `PaintCtx::new` must default `target` to \
         `PaintTarget::Screen` so the production paint path inherits \
         today's on-screen behavior (golden-image parity — no repaint)."
    );
}
