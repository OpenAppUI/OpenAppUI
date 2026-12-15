//! **w4 — a `with_theme` scope re-measures its subtree under the SCOPED
//! cascade root (`docs/build/with_theme/SPEC.md` §Witness plan w4 + §Q5 +
//! §Mechanism item 6 + [N2]/[AMEND-1]).**
//!
//! The scope's channel-1 cascade root carries the resolved `font_size_body`.
//! A content-sized leaf INSIDE the scope must measure against THAT root, so
//! its committed layout box reflects the scoped font — not the window's. This
//! is the C7 layout integration: the reconcile carries the covering scope down
//! the topo walk and stamps every `measure_context` site with the scoped root
//! (`shadow.rs:1948` load-bearing), and — when the scope's resolved theme
//! changes LayoutAffecting (`scope_layout_rev` bumps) — it extends the visit
//! set with the scope's descendants and flips their arena `layout_dirty` bits
//! so the `:2627` re-stamp guard rebuilds their fresh (scoped) measure closure.
//!
//! # Observables (band-aid-immune, all real production-path state)
//!
//! - **Static coverage** (`scoped_font_grows_bounds_vs_control`): a leaf whose
//!   `measure_context(theme)` returns `theme.font_size` (both axes). Inside a
//!   `font=28` scope its COMMITTED bounds height (from a real
//!   `Runtime::layout`+`paint`) is 28; an out-of-scope control leaf is 14 (the
//!   window default). RED without the reconcile scope-carry: the scoped leaf is
//!   measured at the WINDOW root (14 == control) → no growth.
//! - **Reactive re-measure** (`reactive_font_change_remeasures_scoped_subtree`):
//!   a `Signal<ThemeSpec>` payload flipped 14pt→28pt. After
//!   `set`+`flush_signals`+`layout`+`paint`, the scoped leaf's committed height
//!   grows 14→28 and its `measure_context` re-ran (read counter > 0), while an
//!   out-of-scope control leaf keeps height 14 and re-ran 0 times. RED without
//!   C7: nothing consumes `scope_layout_rev`, so the scoped change never marks
//!   the scope `layout_dirty` → `Runtime::layout`'s nothing-dirty skip gate
//!   fires → no reconcile → the scoped leaf stays frozen at 14.
//! - **Color-only guard** (`color_only_change_does_not_remeasure`): a payload
//!   flip that changes ONLY the primary color (same font) is classified
//!   `PaintOnly` by `theme_diff_tag`, so `scope_layout_rev` does NOT bump: the
//!   scoped leaf's committed height stays `to_bits`-equal (NO re-measure), even
//!   though the effect genuinely re-resolved (non-vacuity via the resolve-count
//!   cell). Guards against an over-dirty impl (or a `theme_diff_tag`
//!   mis-classification) that re-measures on a PaintOnly theme change. The
//!   visible-recolor half rides the C6 `scope_paint_rev` paint bracket (pinned
//!   structurally by w1).
//!
//! # RED-first evidence (pre-C7, `scope_layout_rev` unconsumed)
//!
//! Authored + run against the C6 `ThemeScope` (paint bracket present, layout
//! integration ABSENT). `scoped_font_grows_bounds_vs_control` fails with the
//! scoped leaf committing height 14.0 (window font) instead of 28.0 — the
//! `assert!((scoped_h - 28.0).abs() < 0.5)` trips. `reactive_…` fails with the
//! scoped leaf frozen at 14.0 after the reactive 28pt write (the skip gate ate
//! the pass) and its re-measure counter reading 0.
//!
//! # AP#18 (revert-replay)
//!
//! - Revert the `shadow.rs` measure-site scope-carry (stamp `theme` not the
//!   covering `scope_of` root at `:1948`) ⇒ `scoped_font_grows_bounds_vs_control`
//!   re-REDs (scoped leaf measured at the window font).
//! - Revert the `shadow.rs` `theme_scope_layout_rev` tracked read (the
//!   reconcile-side subscription) ⇒ `reactive_…` re-REDs (the scoped change no
//!   longer marks the scope `layout_dirty`; the skip gate freezes the leaf).
//! - Revert the `shadow.rs` visit-set extension + descendant `layout_dirty`
//!   flip (the `[AMEND-1]` same-pass restamp route) ⇒ `reactive_…` re-REDs (the
//!   scope is visited but its clean leaves keep their stale 14pt closure).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 240.0,
    height: 400.0,
};

/// The window default body font (`Theme::light().font_size_body`).
const WINDOW_FONT: f32 = 14.0;
/// The scoped body font (2× the window) — the layout-affecting delta.
const SCOPED_FONT: f32 = 28.0;

/// A `ThemeSpec` whose ONLY departure from the window is `font_size_body`.
/// Built via `ThemeSpec::from(Theme)` over a mutated `font_size_body` (the
/// public From<Theme> ingestion — no private field access).
fn font_spec(font: f32) -> ThemeSpec {
    let mut t = Theme::light();
    t.type_scale.body = font;
    ThemeSpec::from(t)
}

/// A `ThemeSpec` at the window font but a DISTINCT primary color — a
/// `PaintOnly` delta relative to `font_spec(WINDOW_FONT)`.
fn recolor_spec() -> ThemeSpec {
    font_spec(WINDOW_FONT).with_primary(openapp_paint::Color::rgb(0x11, 0x99, 0x44))
}

/// A content-sized leaf whose intrinsic size == the cascade root `font_size`
/// (both axes). Its `measure_context` bumps a per-widget read counter (the
/// reconcile re-measure observable, the p7-1-10 channel) and its `paint`
/// records its COMMITTED bounds (the committed-geometry observable). No
/// children, no `taffy_style_contribution` — a pure measure leaf.
struct FontProbe {
    reads: Rc<Cell<u32>>,
    bounds: Rc<Cell<Option<Rect>>>,
}

impl Renderable for FontProbe {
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

impl Widget for FontProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W4FontProbe"
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        // Reconcile re-measure counter — the real per-widget observable.
        self.reads.set(self.reads.get() + 1);
        // Capture the cascade-root font at construction (the CASCADE-TEXTSCALE
        // shape): the closure reserves a `font × font` box.
        let font = theme.font_size;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: font,
                    height: font,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Enumerate a widget's arena children.
fn kids(runtime: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = runtime.arena().get(id) {
        w.children(&mut out);
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────
// STATIC — a leaf inside a font=28 scope commits a 28-tall box; the
// out-of-scope control commits a 14-tall box (same frame).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn scoped_font_grows_bounds_vs_control() {
    let (scoped_h, control_h) = on_main(|| {
        let scoped_reads = Rc::new(Cell::new(0u32));
        let scoped_bounds = Rc::new(Cell::new(None));
        let control_reads = Rc::new(Cell::new(0u32));
        let control_bounds = Rc::new(Cell::new(None));

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x74001).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
        let tree = runtime.scope_run(|| {
            column()
                .child(with_theme(
                    font_spec(SCOPED_FONT),
                    FontProbe {
                        reads: Rc::clone(&scoped_reads),
                        bounds: Rc::clone(&scoped_bounds),
                    },
                ))
                .child(FontProbe {
                    reads: Rc::clone(&control_reads),
                    bounds: Rc::clone(&control_bounds),
                })
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        let sh = scoped_bounds
            .get()
            .expect("scoped probe painted")
            .size
            .height;
        let ch = control_bounds
            .get()
            .expect("control probe painted")
            .size
            .height;
        drop(runtime);
        SignalRuntime::flush();
        (sh, ch)
    });

    assert!(
        (control_h - WINDOW_FONT).abs() < 0.5,
        "w4 setup — the out-of-scope control leaf must commit the WINDOW font \
         height {WINDOW_FONT}, got {control_h}."
    );
    assert!(
        (scoped_h - SCOPED_FONT).abs() < 0.5,
        "w4 (static): the leaf INSIDE the font={SCOPED_FONT} scope must commit a \
         {SCOPED_FONT}-tall box (its measure_context stamped with the SCOPED \
         cascade root). Got {scoped_h}. If it is {WINDOW_FONT}, the reconcile did \
         not carry the covering scope to the measure site (shadow.rs:1948) — the \
         C7 scope-carry is missing / reverted (AP#18)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// REACTIVE — a Signal<ThemeSpec> flipped 14pt→28pt re-measures the scoped
// subtree next tick; the out-of-scope control is untouched.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn reactive_font_change_remeasures_scoped_subtree() {
    let (warm_scoped_h, warm_reads, post_scoped_h, post_scoped_reads, post_control_reads) =
        on_main(|| {
            let scoped_reads = Rc::new(Cell::new(0u32));
            let scoped_bounds = Rc::new(Cell::new(None));
            let control_reads = Rc::new(Cell::new(0u32));
            let control_bounds = Rc::new(Cell::new(None));

            let payload: Signal<ThemeSpec> = Signal::new(font_spec(WINDOW_FONT));

            // The scoped probe is a GRANDCHILD (scope → column → probe), so it
            // is NOT reached by the `owns_children_shadow` direct-child visit
            // path — its re-measure depends on C7's RECURSIVE visit-set
            // extension + descendant `layout_dirty` flip ([AMEND-1]).
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x74002).unwrap()));
            // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
            let tree = runtime.scope_run(|| {
                column()
                    .child(with_theme(
                        payload.clone(),
                        column().child(FontProbe {
                            reads: Rc::clone(&scoped_reads),
                            bounds: Rc::clone(&scoped_bounds),
                        }),
                    ))
                    .child(FontProbe {
                        reads: Rc::clone(&control_reads),
                        bounds: Rc::clone(&control_bounds),
                    })
            });
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
            runtime.set_root(root);

            // ── Warm frame: install the scope effect + the reconcile-side
            //    scope_layout_rev subscription + the paint subscription. ──
            runtime.layout(VIEWPORT);
            {
                let mut p = MockPainter::new();
                runtime.paint(&mut p as &mut dyn Painter);
            }
            let warm_h = scoped_bounds.get().expect("warm scoped paint").size.height;
            let warm_r = scoped_reads.get();

            // Isolate the measurement window to the reactive pass.
            scoped_reads.set(0);
            control_reads.set(0);

            // ── Reactive layout-affecting change: 14pt → 28pt. ──
            payload.set(font_spec(SCOPED_FONT));
            let _ = runtime.flush_signals();

            // The C7 delivery contract: the scoped LayoutAffecting change marks
            // the scope node layout_dirty (so Runtime::layout's nothing-dirty
            // skip gate does NOT fire). Read it as a supporting law check.
            let scope_id = kids(&runtime, root)[0];
            let scope_layout_dirty = runtime
                .arena()
                .dirty_bits_for(scope_id)
                .expect("scope node has a DirtyBits sidecar")
                .layout_dirty();
            assert!(
                scope_layout_dirty,
                "w4 (reactive): a scoped LayoutAffecting theme change must mark the \
                 ThemeScope node `layout_dirty` (via the reconcile-side \
                 `scope_layout_rev` tracked read) so the layout pass is not \
                 skipped. It did NOT — the C7 subscription is missing / reverted \
                 (AP#18); the scoped subtree can never re-measure."
            );

            runtime.layout(VIEWPORT);
            {
                let mut p = MockPainter::new();
                runtime.paint(&mut p as &mut dyn Painter);
            }
            let post_h = scoped_bounds.get().expect("post scoped paint").size.height;
            let post_sr = scoped_reads.get();
            let post_cr = control_reads.get();

            drop(runtime);
            SignalRuntime::flush();
            (warm_h, warm_r, post_h, post_sr, post_cr)
        });

    assert!(
        (warm_scoped_h - WINDOW_FONT).abs() < 0.5,
        "w4 (reactive) setup — the scoped leaf must start at the 14pt payload \
         height {WINDOW_FONT}, got {warm_scoped_h}."
    );
    assert!(
        warm_reads > 0,
        "w4 (reactive) non-vacuity — the warm frame must have measured the scoped \
         leaf at least once (got {warm_reads})."
    );
    assert!(
        (post_scoped_h - SCOPED_FONT).abs() < 0.5,
        "w4 (reactive): after the 28pt payload write + flush + layout, the scoped \
         leaf must re-commit a {SCOPED_FONT}-tall box, got {post_scoped_h}. If it \
         is still {WINDOW_FONT}, the reactive scoped change did not re-measure the \
         subtree — the C7 subscription + visit-set extension + descendant \
         layout_dirty flip is missing / reverted (AP#18)."
    );
    assert!(
        post_scoped_reads > 0,
        "w4 (reactive): the scoped leaf's `measure_context` must have re-run on the \
         reactive pass (read count {post_scoped_reads}). Zero means the visit-set \
         extension never reached it."
    );
    assert_eq!(
        post_control_reads, 0,
        "w4 (reactive): the OUT-OF-SCOPE control leaf must NOT be re-measured by a \
         change confined to the scope (dirty-scoped walk). Read count \
         {post_control_reads} != 0 means the extension over-reached beyond the \
         scope's descendants."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// COLOR-ONLY GUARD — a PaintOnly payload change does NOT re-measure the
// scoped subtree (bounds `to_bits`-equal + zero re-measures), even though the
// effect genuinely re-resolved (non-vacuity via the resolve-count cell). The
// visible-recolor half rides the C6 `scope_paint_rev` paint bracket (w1's
// channel-1/2 coverage pins the recolor propagation); THIS witness pins the
// LAYOUT-neutrality of a PaintOnly change — a `theme_diff_tag` that
// mis-classified a color delta as LayoutAffecting (or an effect that bumped
// `scope_layout_rev` unconditionally) would re-measure the subtree → RED.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_only_change_does_not_remeasure() {
    let (warm_bits, post_bits, scoped_reads_after, resolves) = on_main(|| {
        let scoped_reads = Rc::new(Cell::new(0u32));
        let scoped_bounds = Rc::new(Cell::new(None));

        let payload: Signal<ThemeSpec> = Signal::new(font_spec(WINDOW_FONT));

        // Build the scope explicitly so we can grab its resolve-count cell for
        // the non-vacuity check before it moves into the arena.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x74003).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
        let (tree, resolve_cell) = runtime.scope_run(|| {
            let scope = with_theme(
                payload.clone(),
                FontProbe {
                    reads: Rc::clone(&scoped_reads),
                    bounds: Rc::clone(&scoped_bounds),
                },
            );
            let cell = scope.__resolve_count_cell();
            (column().child(scope), cell)
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);
        {
            let mut p = MockPainter::new();
            runtime.paint(&mut p as &mut dyn Painter);
        }
        let warm = scoped_bounds
            .get()
            .expect("warm scoped paint")
            .size
            .height
            .to_bits();
        let resolves_before = resolve_cell.get();

        scoped_reads.set(0);
        // A PaintOnly change: same font, distinct primary color (its
        // style-visible effect flows through the resolved buttons set —
        // classified PaintOnly by `theme_diff_tag`, never LayoutAffecting).
        payload.set(recolor_spec());
        let _ = runtime.flush_signals();

        runtime.layout(VIEWPORT);
        {
            let mut p = MockPainter::new();
            runtime.paint(&mut p as &mut dyn Painter);
        }
        let post = scoped_bounds
            .get()
            .expect("post scoped paint")
            .size
            .height
            .to_bits();
        let reads_after = scoped_reads.get();
        let resolves_after = resolve_cell.get();

        drop(runtime);
        SignalRuntime::flush();
        (warm, post, reads_after, resolves_after - resolves_before)
    });

    assert_eq!(
        resolves, 1,
        "w4 (color-only) non-vacuity — the PaintOnly payload write must have \
         genuinely re-resolved the scope exactly once (got {resolves}); otherwise \
         the no-re-measure assertions below would be vacuous."
    );
    assert_eq!(
        warm_bits, post_bits,
        "w4 (color-only): a PaintOnly scoped change must NOT re-measure — the \
         scoped leaf's committed height must be `to_bits`-equal across the change. \
         `theme_diff_tag` must classify a color-only delta as PaintOnly (no \
         `scope_layout_rev` bump → no visit-set extension)."
    );
    assert_eq!(
        scoped_reads_after, 0,
        "w4 (color-only): the scoped leaf must NOT re-measure on a PaintOnly change \
         (read count {scoped_reads_after} != 0 means the visit-set was extended \
         without a layout-rev bump — an over-dirty impl)."
    );
}
