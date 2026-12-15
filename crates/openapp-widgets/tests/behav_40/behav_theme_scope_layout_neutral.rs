//! **w12 — an IDENTITY `with_theme` scope is LAYOUT-NEUTRAL
//! (`docs/build/with_theme/SPEC.md` §Witness plan w12 + §Q5 + G11).**
//!
//! sizing-ssot-32: the `stack().fill()` arm's outer `column()` scaffold (both
//! the scoped and control legs) carries an EXPLICIT `.align(AlignItems::Start)`
//! opt-out so the S3 bare-`column()` Stretch default does not stretch the
//! `own_size: None` wrapper and re-centre the frame (the separate C6
//! wrapper-under-stretch concern this test scopes out) — an anchor keeping the
//! `to_bits` neutrality equality byte-identical.
//!
//! Wrapping a subtree in `with_theme(window_spec, …)` — a spec that resolves to
//! the WINDOW theme — must not disturb ANY committed geometry: every widget
//! inside the scope commits a box `to_bits`-equal to the same widget laid out
//! WITHOUT the scope. This pins two things at once:
//!
//! 1. the C6 `ThemeScope` wrapper is a transparent `StructuralContainer`
//!    (`own_size: None`) that is EXCLUDED from the CSZ-1 main-axis flex-collapse
//!    arms (the G11 trap) — including around a `stack().fill()` child, whose
//!    grow-fill must survive the wrapper;
//! 2. the C7 reconcile scope-carry, when the covering scope's root is
//!    byte-identical to the window root (an identity spec), stamps every
//!    `measure_context` site with a root that produces the SAME measured sizes —
//!    i.e. the coverage machinery adds NO geometric drift.
//!
//! # Observable (band-aid-immune)
//!
//! A `BoundsProbe` leaf records the COMMITTED `Rect` its real `Runtime::paint`
//! pass hands it. Two renders — one with the scope wrapper, one without — must
//! record `f32::to_bits`-equal rects. Real committed geometry, not a proxy.
//!
//! # Not RED-first (a NEUTRALITY / regression guard)
//!
//! An identity scope is layout-neutral BEFORE C7 too (the wrapper does nothing
//! and there is no coverage machinery), so this witness is GREEN pre- and
//! post-C7 by construction — it is a REGRESSION guard, not a behavior-adding
//! witness. Its AP#18 arm: corrupt the C7 coverage to measure a covered leaf
//! against a DIFFERENT (non-identity) root, or let the wrapper collapse the
//! `stack().fill()` child, and the `to_bits` equality breaks → RED.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{column, container, stack, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 220.0,
};

/// A spec that resolves to the WINDOW theme (an identity scope).
fn window_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light())
}

/// A leaf that records the committed `Rect` its paint pass receives.
struct BoundsProbe {
    bounds: Rc<Cell<Option<Rect>>>,
}

impl Renderable for BoundsProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bounds.set(Some(bounds));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for BoundsProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W12BoundsProbe"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: 40.0,
                    height: 24.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn bits(r: Rect) -> (u32, u32, u32, u32) {
    (
        r.origin.x.to_bits(),
        r.origin.y.to_bits(),
        r.size.width.to_bits(),
        r.size.height.to_bits(),
    )
}

/// Lay out + paint `root_widget`, return the probe's committed rect.
fn probe_rect(
    seed: u64,
    build: impl FnOnce() -> Box<dyn Widget>,
    cell: Rc<Cell<Option<Rect>>>,
) -> Rect {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
    let root_widget = runtime.scope_run(build);
    let (root, _h) = runtime.insert_dyn_scoped(root_widget);
    runtime.set_root(root);
    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    cell.get().expect("probe painted")
}

// ─────────────────────────────────────────────────────────────────────────
// Plain flex subtree: probe in a column, scoped vs unscoped.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn identity_scope_is_layout_neutral_plain_flex() {
    let (scoped, control) = on_main(|| {
        let scoped_cell = Rc::new(Cell::new(None));
        let control_cell = Rc::new(Cell::new(None));

        let scoped_rect = probe_rect(
            0x71201,
            || {
                Box::new(column().child(with_theme(
                    window_spec(),
                    column().child(BoundsProbe {
                        bounds: Rc::clone(&scoped_cell),
                    }),
                )))
            },
            Rc::clone(&scoped_cell),
        );
        let control_rect = probe_rect(
            0x71202,
            || {
                Box::new(column().child(column().child(BoundsProbe {
                    bounds: Rc::clone(&control_cell),
                })))
            },
            Rc::clone(&control_cell),
        );
        SignalRuntime::flush();
        (scoped_rect, control_rect)
    });

    assert_eq!(
        bits(scoped),
        bits(control),
        "w12 (plain flex): a leaf inside an IDENTITY `with_theme` scope must \
         commit a `to_bits`-equal box to the same leaf laid out without the scope. \
         scoped={scoped:?} control={control:?}. A divergence means the scope \
         wrapper or the C7 coverage machinery disturbed layout."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// stack().fill() inside the scope, against a DEFINITE-size frame that ALSO
// sits inside the scope: the grow-fill must resolve identically with and
// without the wrapper (G11 CSZ-1 exclusion — the wrapper must not collapse the
// fill child). The definite frame keeps the fill INTERNAL to the scoped subtree
// (no reliance on parent stretch/fill propagating THROUGH an `own_size: None`
// wrapper — a separate C6 wrapper transparency concern, out of C7's scope).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn identity_scope_is_layout_neutral_stack_fill() {
    const FRAME_W: f32 = 200.0;
    const FRAME_H: f32 = 180.0;
    let (scoped, control) = on_main(|| {
        let scoped_cell = Rc::new(Cell::new(None));
        let control_cell = Rc::new(Cell::new(None));

        let scoped_rect = probe_rect(
            0x71203,
            || {
                Box::new(
                    // sizing-ssot-32 re-bless: the outer column is scaffolding
                    // for a with_theme-neutrality check against a DEFINITE frame;
                    // its cross (width) axis must not stretch the child (else the
                    // `own_size: None` wrapper stretches and re-centres the frame,
                    // shifting the probe x-origin — the separate C6 wrapper-under-
                    // stretch concern this test explicitly scopes out). Pre-S3 the
                    // bare `column()` anchored implicitly (default Start); post-S3
                    // the Start opt-out is made EXPLICIT on BOTH the scoped and the
                    // control arm so the neutrality equality stays byte-identical.
                    column().align(AlignItems::Start).child(with_theme(
                        window_spec(),
                        container()
                            .width(FRAME_W)
                            .height(FRAME_H)
                            .body(stack().fill().child(BoundsProbe {
                                bounds: Rc::clone(&scoped_cell),
                            })),
                    )),
                )
            },
            Rc::clone(&scoped_cell),
        );
        let control_rect = probe_rect(
            0x71204,
            || {
                Box::new(
                    // sizing-ssot-32: control arm anchored to explicit Start to
                    // match the scoped arm (see the scoped arm's note above).
                    column().align(AlignItems::Start).child(
                        container()
                            .width(FRAME_W)
                            .height(FRAME_H)
                            .body(stack().fill().child(BoundsProbe {
                                bounds: Rc::clone(&control_cell),
                            })),
                    ),
                )
            },
            Rc::clone(&control_cell),
        );
        SignalRuntime::flush();
        (scoped_rect, control_rect)
    });

    // Non-vacuity: the fill actually grew the probe past its 24px intrinsic.
    assert!(
        scoped.size.height > 100.0,
        "w12 (stack fill) non-vacuity: the fill must have grown the probe toward \
         the {FRAME_H}px frame (got height {}). If it collapsed to the 24px \
         intrinsic the equality below would be vacuous.",
        scoped.size.height
    );
    assert_eq!(
        bits(scoped),
        bits(control),
        "w12 (stack fill): a `stack().fill()` inside an IDENTITY `with_theme` \
         scope must commit a `to_bits`-equal box to the same `stack().fill()` \
         without the scope — the wrapper is CSZ-1-excluded (G11) so the grow-fill \
         resolves identically. scoped={scoped:?} control={control:?}."
    );
}
