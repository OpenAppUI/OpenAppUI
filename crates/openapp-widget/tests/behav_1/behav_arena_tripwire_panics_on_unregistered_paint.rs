//! **BEHAVIORAL TRIPWIRE WITNESS (GREEN at `p7-3-04d`) — the arena-sole-owner
//! runtime `debug_assert` tripwire fires on unregistered paint outside a
//! sanctioned detached scope, and ONLY there.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS (phase7.3-arena-ownership, entry T2-4, card `p7-3-04d` —
//!  the phase CAPSTONE)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The centralized debug tripwire requires entered mounted authority or an
//! explicit detached allocation owner. A raw PaintCtx, even with a resident
//! WidgetId, cannot grant authority. The release arm pins the debug-only
//! diagnostic; detached and actual Runtime controls record real paint ink.
//!
//! Every mounted leaf enters the same runtime paint door.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ─── CountingPainter — records fill_rect calls (ink non-vacuity) ─────────────

/// No-op painter that counts `fill_rect` calls so the whitelist arms can
/// assert the fixture's paint body genuinely RAN (not merely "did not panic").
#[derive(Default)]
struct CountingPainter {
    fills: u32,
}
impl openapp_paint::PainterSealForTest for CountingPainter {}
impl Painter for CountingPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
        self.fills += 1;
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ─── UnboundSinkProbe — the seeded severance-signature fixture ───────────────

/// Fixture with the same read-only identity publication as production handles.
struct UnboundSinkProbe {
    own_id: openapp_widget::IdPublication,
}
impl Renderable for UnboundSinkProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Real ink so the whitelist arms are non-vacuous.
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(0xff00_40ff)));
    }
}
impl Widget for UnboundSinkProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "UnboundSinkProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.own_id);
    }
}

// ─── NoSinkLeaf — the trait-default leaf (no id to be missing) ───────────────

struct NoSinkLeaf;
impl Renderable for NoSinkLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(0xffff_8800)));
    }
}
impl Widget for NoSinkLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NoSinkLeaf"
    }
    // A leaf needs no outside identity reader; runtime authority still applies.
}

// ─── shared harness plumbing ─────────────────────────────────────────────────

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 10.0,
        height: 10.0,
    },
};

/// Dummy ctx id for a PaintCtx whose subject widget never entered an arena
/// (the direct-dispatch harness shape, mirroring
/// `openapp-widgets/tests/common::paint_detached_into_mock`).
fn dummy_ctx_id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(1).unwrap())
}

// ─── arm 1: POSITIVE — unbound sink at depth 0 TRIPS the tripwire ────────────

/// The severance signature: an opt-in-sink widget painted with its sink
/// UNBOUND outside any detached scope. The genuine
/// `PaintCtx::dispatch_paint` — the same centralized helper the runtime's
/// arena walk and popup pass invoke — must PANIC via the `p7-3-04d`
/// `debug_assert` (matched on the real tripwire message, never a flag).
///
/// # `#[cfg(debug_assertions)]` — the observable is a debug-only diagnostic
///
/// The tripwire is a `debug_assert!` (`paint.rs`, `PaintCtx::dispatch_paint`),
/// so in the RELEASE profile it compiles to nothing and this
/// `#[should_panic]` body runs to completion — the test fails with "test did
/// not panic as expected". That is not a defect: a `debug_assert` is *defined*
/// to be absent in release, and the class this witness guards is closed there
/// by the STATIC AP#11 source guard
/// (`guard_arena_sole_owner_no_inline_paint.rs`, `p7-3-04c`), which is
/// profile-independent. This arm is therefore gated to the profile that
/// carries its observable, and the RELEASE side of the same divergence is
/// pinned from the other direction by
/// [`tripwire_is_absent_by_design_in_release_and_the_paint_still_runs`] below —
/// so neither half can rot silently.
///
/// Found by `cargo xtask audit-release-profile` on the run that first enrolled
/// `openapp-widget`: the crate had release-only arms and had never been
/// compiled or run in the release profile by any gate, and this whole-test
/// profile mismatch is what that enrolment surfaced first.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "arena-sole-owner tripwire: `UnboundSinkProbe`")]
fn tripwire_panics_on_unbound_sink_paint_outside_detached_scope() {
    let probe = UnboundSinkProbe {
        own_id: openapp_widget::IdPublication::new(),
    };
    let arena = WidgetArena::new();
    let mut painter = CountingPainter::default();
    let mut ctx = PaintCtx::new(
        &mut painter as &mut dyn Painter,
        ComputedStyle::root_default(),
        1.0,
        dummy_ctx_id(),
        &arena,
    );
    assert!(
        ctx.detached_frame().is_none(),
        "control: the positive arm must run at detached-depth 0"
    );
    ctx.dispatch_paint(&probe, BOUNDS); // ← must panic HERE
}

// ─── arm 1r: the RELEASE side of the same divergence ─────────────────────────

/// The release half of arm 1, pinned rather than assumed: the byte-identical
/// severance signature dispatched in a RELEASE build does **not** panic, and
/// the widget's paint body still RUNS.
///
/// Two things this is for, neither of them "arm 1 but weaker":
///
/// 1. **The absence is by DESIGN and is now stated in a test.** A `debug_assert`
///    costs nothing in release on purpose. Before this arm, "the tripwire is
///    gone in release" was an unwritten assumption; gating arm 1 to debug
///    without pinning the other side would have converted a loud release
///    failure into silence.
/// 2. **The tripwire must not become a release-visible BEHAVIOUR change.** If
///    someone ever promotes the `debug_assert!` to an `assert!` (or adds a
///    release-side early-return "for safety"), a widget that paints one frame
///    with an unbound id would start aborting — or silently skipping its
///    paint — in shipped builds. The `fills == 1` assertion is what makes that
///    second failure mode visible: it is not enough that we did not panic, the
///    paint has to have actually happened.
#[cfg(not(debug_assertions))]
#[test]
fn tripwire_is_absent_by_design_in_release_and_the_paint_still_runs() {
    let probe = UnboundSinkProbe {
        own_id: openapp_widget::IdPublication::new(),
    };
    let arena = WidgetArena::new();
    let mut painter = CountingPainter::default();
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::root_default(),
            1.0,
            dummy_ctx_id(),
            &arena,
        );
        assert!(
            ctx.detached_frame().is_none(),
            "control: this arm must run at detached-depth 0 — the SAME \
             severance signature arm 1 panics on in debug"
        );
        // The exact call arm 1 expects to panic on. In release it must return.
        ctx.dispatch_paint(&probe, BOUNDS);
    }
    assert_eq!(
        painter.fills, 1,
        "RELEASE-SIDE TRIPWIRE DIVERGENCE. `dispatch_paint` on an unbound-sink \
         widget at detached-depth 0 must, in a release build, be an ordinary \
         paint: no panic (the `debug_assert` is compiled out by design) AND the \
         widget's paint body genuinely runs. Measured {} fill_rect call(s), \
         expected 1. If this arm fails while arm 1 still passes in debug, the \
         tripwire has grown a RELEASE-visible effect — check whether the \
         `debug_assert!` in `PaintCtx::dispatch_paint` was promoted to an \
         `assert!`, or whether a release-side guard now skips the paint.",
        painter.fills
    );
}

// ─── arm 2: WHITELIST — the SAME fixture inside paint_detached does NOT ──────

/// The ONE sanctioned unregistered paint: the same unbound fixture routed
/// through `ctx.paint_detached` (depth > 0) completes AND genuinely paints —
/// the tripwire is scoped to UNSANCTIONED unregistered paint only.
#[test]
fn paint_detached_scope_whitelists_unbound_sink_paint() {
    let probe = UnboundSinkProbe {
        own_id: openapp_widget::IdPublication::new(),
    };
    let arena = WidgetArena::new();
    let mut painter = CountingPainter::default();
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::root_default(),
            1.0,
            dummy_ctx_id(),
            &arena,
        );
        // A standalone recursive paint needs its explicit allocation owner;
        // depth alone cannot manufacture geometry authority.
        let owner =
            openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
                openapp_signals::Signal::new(Some(BOUNDS)).read_only(),
                openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
        owner.paint(&mut ctx, &probe);
        // Depth balanced back to 0 after the sanctioned delegation (the
        // RAII restore) — a stranded positive depth would spuriously
        // whitelist a LATER real severer.
        assert!(
            ctx.detached_frame().is_none(),
            "detached-scope depth must return to 0 after paint_detached"
        );
    }
    assert_eq!(
        painter.fills, 1,
        "non-vacuity: the whitelisted detached paint must genuinely run the \
         fixture's paint body (1 fill_rect recorded)"
    );
}

// ─── arm 3: NO-SINK LEAF — nothing to bind, cannot trip ──────────────────────

/// A leaf with the trait-default `widget_id_sink() == None` has no arena id
/// to be missing: dispatched at depth 0 it completes and paints (the
/// `is_none_or` leaf clause — the tripwire must NOT over-fire on every
/// direct-painted leaf).
#[test]
fn no_sink_leaf_paints_at_depth_zero_without_tripping() {
    openapp_test_worker::on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let probe = NoSinkLeaf;
        let (id, _) = runtime.arena_mut().insert_dyn(Box::new(probe));

        runtime.set_root(id);
        let mut painter = CountingPainter::default();
        runtime.layout(BOUNDS.size);
        runtime.paint(&mut painter);
        assert_eq!(
            painter.fills, 1,
            "real mounted dispatch must execute the paint body"
        );
    });
}

// ─── arm 4: BOUND SINK — the registered (arena-walk) case ────────────────────

/// The everyday runtime shape: the SAME opt-in-sink fixture inserted through
/// the real `WidgetArena::insert_dyn` funnel — which binds the sink at the
/// post-slot `widget_id_sink` hook — then dispatched at depth 0. Bound id ⇒
/// no severance signature ⇒ no panic.
#[test]
fn insert_dyn_bound_sink_paints_at_depth_zero_without_tripping() {
    openapp_test_worker::on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        let own_id = openapp_widget::IdPublication::new();
        let probe = UnboundSinkProbe {
            own_id: own_id.clone(),
        };
        let (id, _) = runtime.arena_mut().insert_dyn(Box::new(probe));
        assert_eq!(
            own_id.read_only().peek(),
            Some(id),
            "mount publishes the minted identity"
        );
        runtime.set_root(id);
        let mut painter = CountingPainter::default();
        runtime.layout(BOUNDS.size);
        runtime.paint(&mut painter);
        assert_eq!(
            painter.fills, 1,
            "real mounted dispatch must execute the paint body"
        );
    });
}
