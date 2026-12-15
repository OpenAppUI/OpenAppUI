//! **w14 `[AMEND-6]` — a settled `with_theme` scope does NOT re-measure its
//! subtree on later reconciles that carry NO rev bump
//! (`docs/build/with_theme/SPEC.md` §Witness plan w14 + §Q5 + [N2]).**
//!
//! After a scoped LayoutAffecting change settles (frame N re-measured the
//! subtree), the frames N+1..N+2 — forced to actually RECONCILE by dirtying an
//! UNRELATED sibling leaf — must NOT re-measure the scoped subtree again. The
//! reconcile's per-scope change detection compares `scope_layout_rev` against
//! the last pass's value, so a pass with NO new bump extends NOTHING and flips
//! NO descendant `layout_dirty` bit.
//!
//! # Observable (band-aid-immune, the p7-1-10 channel)
//!
//! A scoped `SpyLeaf` bumps a per-widget read counter in `measure_context`
//! (real state). After the settle, the counter for each measured N+1/N+2
//! reconcile is ZERO — while an unrelated control leaf (whose own signal was
//! set to FORCE the reconcile) re-measures `> 0` (non-vacuity: the pass really
//! ran, so a zero on the scoped leaves is a genuine skip, not a skipped pass).
//!
//! # Kills the over-dirty band-aid
//!
//! An impl that extends the visit set / flips descendant `layout_dirty` on
//! EVERY reconcile (rather than only on a real `scope_layout_rev` bump) is
//! invisible to w1–w13 (w4's color arm asserts bounds equality, which an
//! over-dirtied re-measure reproduces; w8 counts resolves, not visits). Here it
//! re-REDs: the scoped counters read `> 0` on the settled frames.
//!
//! # Not RED-first (a NO-OVER-DIRTY guard)
//!
//! Pre-C7 there is no extension machinery at all, so nothing over-dirties — the
//! witness is GREEN both pre-C7 (no-op) and post-C7 (correct rev-keyed
//! detection). Its AP#18 arm is against the BAND-AID: change the reconcile's
//! per-scope `changed` discriminant to unconditional `true` (extend every pass)
//! and the scoped counters go `> 0` on N+1/N+2 → RED.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 260.0,
    height: 400.0,
};

fn font_spec(font: f32) -> ThemeSpec {
    let mut t = Theme::light();
    t.type_scale.body = font;
    ThemeSpec::from(t)
}

/// Scoped leaf: measures the cascade-root font (so a scoped font change
/// re-measures it) + bumps a read counter. NO own signal — it re-measures ONLY
/// via the reconcile's scope-driven visit-set extension.
struct ScopedSpy {
    reads: Rc<Cell<u32>>,
}
impl Renderable for ScopedSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ScopedSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W14ScopedSpy"
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.reads.set(self.reads.get() + 1);
        let f = theme.font_size;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: f,
                    height: f,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Control leaf OUTSIDE the scope: its intrinsic size tracks its OWN signal, so
/// a `set` + `flush` marks it `layout_dirty` and FORCES a real reconcile pass
/// (un-skipping the nothing-dirty gate) without touching the scope.
struct ControlSpy {
    reads: Rc<Cell<u32>>,
    side: Signal<f32>,
}
impl Renderable for ControlSpy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ControlSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W14ControlSpy"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.reads.set(self.reads.get() + 1);
        let s = self.side.get();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: s,
                    height: s,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn kids(runtime: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = runtime.arena().get(id) {
        w.children(&mut out);
    }
    out
}

fn paint_once(runtime: &mut Runtime) {
    let mut p = MockPainter::new();
    runtime.paint(&mut p as &mut dyn Painter);
}

#[test]
fn settled_scope_does_not_over_dirty_on_unrelated_reconciles() {
    let report = on_main(|| {
        let scoped_reads = Rc::new(Cell::new(0u32));
        let control_reads = Rc::new(Cell::new(0u32));
        let payload: Signal<ThemeSpec> = Signal::new(font_spec(14.0));
        let control_side: Signal<f32> = Signal::new(30.0);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x71400).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
        let tree = runtime.scope_run(|| {
            column()
                .child(with_theme(
                    payload.clone(),
                    ScopedSpy {
                        reads: Rc::clone(&scoped_reads),
                    },
                ))
                .child(ControlSpy {
                    reads: Rc::clone(&control_reads),
                    side: control_side.clone(),
                })
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        let scope_id = kids(&runtime, root)[0];

        // Warm + the settling change (frame N — scoped re-measures 14→28).
        runtime.layout(VIEWPORT);
        paint_once(&mut runtime);
        payload.set(font_spec(28.0));
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);
        paint_once(&mut runtime);

        // ── Frame N+1: FORCE a reconcile by dirtying the control leaf; measure
        //    the scoped subtree's re-stamp count over exactly this pass. ──
        scoped_reads.set(0);
        control_reads.set(0);
        control_side.set(31.0);
        let _ = runtime.flush_signals();
        // The scope carried NO rev bump this frame, so it must be clean.
        let scope_dirty_n1 = runtime
            .arena()
            .dirty_bits_for(scope_id)
            .map(|b| (b.layout_dirty(), b.paint_dirty()));
        runtime.layout(VIEWPORT);
        paint_once(&mut runtime);
        let scoped_n1 = scoped_reads.get();
        let control_n1 = control_reads.get();

        // ── Frame N+2: same, once more. ──
        scoped_reads.set(0);
        control_reads.set(0);
        control_side.set(32.0);
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);
        paint_once(&mut runtime);
        let scoped_n2 = scoped_reads.get();
        let control_n2 = control_reads.get();

        drop(runtime);
        SignalRuntime::flush();
        (scoped_n1, control_n1, scoped_n2, control_n2, scope_dirty_n1)
    });

    let (scoped_n1, control_n1, scoped_n2, control_n2, scope_dirty_n1) = report;

    // Non-vacuity: the forcing reconciles really ran (the control re-measured).
    assert!(
        control_n1 > 0 && control_n2 > 0,
        "w14 non-vacuity: the control leaf must re-measure on the forced frames \
         (N+1={control_n1}, N+2={control_n2}) — otherwise the reconcile was \
         skipped and the scoped zero below is vacuous."
    );
    // No paint/layout flip on the settled scope absent a rev bump.
    assert_eq!(
        scope_dirty_n1,
        Some((false, false)),
        "w14: after the settle, an unrelated reconcile must leave the scope node \
         neither layout- nor paint-dirty (no rev bump). Got {scope_dirty_n1:?}."
    );
    // LOAD-BEARING: the settled scope re-measured ZERO times on N+1 and N+2.
    assert_eq!(
        scoped_n1, 0,
        "w14: the SETTLED scoped subtree re-measured {scoped_n1} time(s) on frame \
         N+1 — it must be 0. A non-zero means the reconcile extends the scope's \
         visit set / flips descendant layout_dirty on EVERY pass rather than only \
         on a real `scope_layout_rev` bump (the over-dirty band-aid)."
    );
    assert_eq!(
        scoped_n2, 0,
        "w14: the SETTLED scoped subtree re-measured {scoped_n2} time(s) on frame \
         N+2 — it must be 0 (steady-state, no rev bump)."
    );
}
