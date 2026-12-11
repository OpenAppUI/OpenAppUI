#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ INTENTIONAL RED — Phase 6.6 Stream A (layout sizing / `Sizable`). ║
//! ║                                                                    ║
//! ║ EXPECTED TO FAIL until phase6.6 A2 (`LayoutStyle` width/height     ║
//! ║ fields + `dim_to_taffy` `style.size` stamp) AND A4 (Container      ║
//! ║ `.width()` / `.height()` retrofit through `Sizable`) land. This    ║
//! ║ behavioral seam is the ACCEPTANCE GATE for the DEFINITE-SIZE arm   ║
//! ║ of Stream A; it is authored against the PINNED-but-absent          ║
//! ║ interface per the margin-card COMPILE-NOTE model                   ║
//! ║ (`tests/seam_layout_margin_minmax_real_geometry.rs`).             ║
//! ║                                                                    ║
//! ║ WHY RED TODAY (compile-gate, the right reason for an absent API): ║
//! ║   * `openapp_widget::LayoutStyle` (`openapp-widget/src/layout.rs` ║
//! ║     :613) has margin/min_*/max_* but NO `width`/`height` field —   ║
//! ║     verified absent at HEAD. (gap → A2)                            ║
//! ║   * `Container` (`openapp-widgets/src/container.rs`) has           ║
//! ║     `.min_width()/.max_width()/…` but NO `.width()` / `.height()`  ║
//! ║     builder — verified absent at HEAD. (gap → A4)                  ║
//! ║   So `container().width(Px(200)).height(Px(100))` does not name a  ║
//! ║   method that exists; the crate does not compile. That is the      ║
//! ║   genuine RED: the spec-mandated DEFINITE size simply cannot be    ║
//! ║   expressed yet, so it cannot be solved.                           ║
//! ║                                                                    ║
//! ║ HOW IT GREENS (and ONLY this greens it): A2 adds `width`/`height`  ║
//! ║   `Option<Dimension>` to `LayoutStyle` + the per-axis `Some`-gated ║
//! ║   `style.size.{width,height} = dim_to_taffy(...)` stamp in the W1b ║
//! ║   overlay arm (`openapp-widget/src/shadow.rs` ~:1065-1084); A4     ║
//! ║   adds `Container::width()/.height()` that route the value into    ║
//! ║   the container's `Sizing`/`layout_style()`. With both, the        ║
//! ║   reconciler stamps a DEFINITE `style.size` on the bare root       ║
//! ║   container's node and Taffy resolves the box to that size         ║
//! ║   (clamped by min/max — preferred-size, NOT min==max).             ║
//! ║                                                                    ║
//! ║ AP#18 revert-replay teeth: after A2+A4 land, reverting EITHER the  ║
//! ║   `shadow.rs` `style.size` width/height stamp (the box reverts to  ║
//! ║   its FILL-the-viewport rect) OR the `Container::width/.height`    ║
//! ║   routing (the declared 200×100 never reaches `layout_style()`)    ║
//! ║   re-REDs these assertions. The observable is a SOLVED absolute    ║
//! ║   `Rect` pulled from the production `WidgetBounds` sidecar — never  ║
//! ║   a return value, trace, `NextWake`, or source grep.               ║
//! ║                                                                    ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken EPS / fixtures /  ║
//! ║   assertions. Flip GREEN only by landing A2 + A4.                  ║
//! ║                                                                    ║
//! ║ Registry: docs/build/phase6.6/INDEX.md (Stream A — Layout sizing; ║
//! ║   card-able units A2 + A4; acceptance-gate cluster A8).            ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # What these witnesses pin (SOLVED rects, never source strings)
//!
//! Two behavioural `#[test]`s drive the PRODUCTION connected solve
//! (`Runtime::layout(viewport)` → `crate::shadow::ShadowTree::reconcile`
//! reads each widget's `Widget::layout_style()` → the connected
//! `compute_layout_with_measure`) and read back the resolved per-`WidgetId`
//! absolute rect via `Runtime::bounds_for_test_support()` — the very
//! `WidgetBounds` sidecar the paint / hit-test passes consume, NOT a helper
//! return value, a trace, or a grep. Both assertions are measured `Rect`
//! geometry under EPS 0.5 over even-integral fixtures, so taffy's
//! whole-pixel rounding is the identity on the fixtures and any genuine
//! divergence is ≥ 1 px.
//!
//! - **DEFINITE SIZE** — a bare `container().width(Px(200)).height(Px(100))`
//!   mounted as the `Runtime` root at a viewport STRICTLY LARGER than the
//!   declared box (`600×400`) must solve to `200×100` — NOT the
//!   viewport-filling rect a definite-size-less root container resolves to
//!   today (the bare Container emits a `FillContainer` contribution and
//!   GROW-fills the tight root viewport, `container.rs::taffy_style_contribution`).
//!   The witness pins BOTH width≈200 AND height≈100, and (band-aid-immunity)
//!   asserts each is STRICTLY below the viewport extent so a regression that
//!   dropped the `style.size` stamp (box reverts to FILL) is caught: a filled
//!   box would be 600×400, not 200×100. The neuter is the AP#18 revert of the
//!   A2 `style.size` stamp.
//! - **DEFINITE CLAMPED BY MAX** — the sibling. A
//!   `container().width(Px(200)).max_width(Px(150))` declares a definite
//!   width of 200 but caps it at `max_width(Px(150))`; Taffy clamps the
//!   PREFERRED size by max (preferred-size semantics, NOT min==max), so the
//!   solved width must be ≈150 — strictly below BOTH the requested 200 AND
//!   the viewport. This pins that A2 stamps `style.size.width` as a
//!   *preferred* size (clamped), not an unclamped hard pin; the `max_width`
//!   builder + stamp already exist at HEAD (the margin-card W2/W3 cell), so
//!   ONLY the new definite-`width` stamp + routing are under test here.
//!
//! # COMPILE NOTE
//!
//! This file COMPILES only after A2 + A4 land — it names the PINNED
//! interface (`Container::width()` / `Container::height()` taking
//! `Dimension`, surfaced through the new `Sizing`/`Widget::layout_style()`
//! path). That is BY DESIGN: it is authored against the pinned interface and
//! is the acceptance gate for it (the margin-card precedent's own
//! COMPILE-NOTE model). Until then the RED is a compile failure on the
//! absent API — the genuine, band-aid-immune signal that the DEFINITE-size
//! feature does not exist yet.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --test seam_p66_definite_size_real_geometry
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable};
use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Tolerance for floating-point `Rect` comparisons (logical px). Every
/// fixture is even-integral by construction (taffy's whole-pixel rounding is
/// the identity on these values), so a 0.5 px window never admits a real
/// regression: a dropped definite-size stamp diverges by ≥ 50 px on these
/// fixtures (200/100 vs the 600/400 viewport-fill, or 150 vs 200).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a distinct window seed (isolation under the
/// shared signals singleton scope). Mirrors the margin-card precedent.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar (`bounds_for_test_support`) — the same sidecar paint / hit-test
/// consume. A missing entry is a PRECONDITION failure (the solve never
/// reached the node), not the size observable this witness pins.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 definite-size seam — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget (precondition failure, not the size \
             observable).",
            raw = id.raw().get(),
        )
    })
}

// ─────────────────────────────────────────────────────────────────────────
// DEFINITE SIZE — a bare definite-sized root container solves to its declared
// box, NOT the viewport.
// ─────────────────────────────────────────────────────────────────────────

/// `container().width(Px(200)).height(Px(100))` mounted as the `Runtime` root
/// at a viewport STRICTLY larger than the box (`600×400`) must solve to
/// `200×100`.
///
/// Band-aid-immunity: the assertions pin BOTH that the solved width≈200 /
/// height≈100 AND that EACH is strictly below the viewport extent. A
/// regression that dropped the A2 `style.size` stamp leaves the bare
/// `FillContainer` root GROW-filling the tight viewport → `600×400`, which
/// fails both "≈200/≈100" and "strictly below the viewport". The only thing
/// that produces a `200×100` box at a `600×400` viewport is the definite
/// `style.size` stamp routed from `Container::width()/.height()`.
#[test]
fn definite_width_height_solves_to_declared_box_not_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_W: f32 = 200.0;
            const DEF_H: f32 = 100.0;
            // Viewport STRICTLY larger than the declared box on BOTH axes, so
            // a definite-size MISS (box reverts to FILL) is unmistakable: a
            // filled box would be 600×400, an order of magnitude off the 0.5
            // px EPS.
            const VIEW: Size = Size {
                width: 600.0,
                height: 400.0,
            };

            // Bare root container carrying a DEFINITE width + height via the
            // pinned `Sizing` builders (`A4` routes them into
            // `Widget::layout_style()`; `A2` stamps them onto `style.size`).
            let view = container()
                .width(Dimension::Px(DEF_W))
                .height(Dimension::Px(DEF_H));

            let mut rt = make_runtime(0x66_00_01);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "definite-root");

            // ── OBSERVABLE — the SOLVED box equals the DECLARED size.
            assert!(
                (rect.size.width - DEF_W).abs() <= EPS,
                "p66 DEFINITE width — the solved root width ({w}) must be the \
                 declared {DEF_W} px, NOT the {vw} px viewport-fill. A measured \
                 ~{vw} means the A2 `style.size.width` stamp was dropped (the bare \
                 FillContainer root grew to fill the tight viewport). rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );
            assert!(
                (rect.size.height - DEF_H).abs() <= EPS,
                "p66 DEFINITE height — the solved root height ({h}) must be the \
                 declared {DEF_H} px, NOT the {vh} px viewport-fill. A measured \
                 ~{vh} means the A2 `style.size.height` stamp was dropped. rect = {rect:?}",
                h = rect.size.height,
                vh = VIEW.height,
            );

            // ── BAND-AID-IMMUNITY — each axis is STRICTLY below the viewport
            //    extent, so the witness cannot be vacuously satisfied by a
            //    box that merely filled the viewport (the today behavior).
            assert!(
                rect.size.width + EPS < VIEW.width,
                "p66 DEFINITE width (non-vacuous) — solved width ({w}) must be \
                 strictly below the viewport width ({vw}); equal-to-viewport means \
                 the definite size never took effect. rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );
            assert!(
                rect.size.height + EPS < VIEW.height,
                "p66 DEFINITE height (non-vacuous) — solved height ({h}) must be \
                 strictly below the viewport height ({vh}). rect = {rect:?}",
                h = rect.size.height,
                vh = VIEW.height,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// DEFINITE CLAMPED BY MAX — a definite width above its max_width resolves to
// the max (preferred-size clamp, NOT a hard min==max pin).
// ─────────────────────────────────────────────────────────────────────────

/// `container().width(Px(200)).max_width(Px(150))` declares a definite width
/// of 200 but caps it at `max_width(Px(150))`. Taffy clamps the PREFERRED
/// size by max (the maintainer-locked preferred-size semantics — NOT
/// min==max), so the solved width must be ≈150.
///
/// This is the sibling that proves A2 stamps `style.size.width` as a
/// *preferred* size that min/max still clamp — not an unclamped hard pin. The
/// `max_width` builder + its `shadow.rs` max stamp already exist at HEAD (the
/// margin-card W3 cell), so the ONLY new machinery under test is the definite
/// `width` stamp + its `Container::width()` routing. Reverting the A2
/// `style.size.width` stamp drops the box back to the FILL/`max_width`-only
/// behavior; reverting the routing means the 200 never reaches
/// `layout_style()`. Either way the clamped-definite signal moves off 150.
#[test]
fn definite_width_clamps_to_max_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DEF_W: f32 = 200.0;
            const MAX_W: f32 = 150.0;
            const VIEW: Size = Size {
                width: 600.0,
                height: 400.0,
            };

            // Sanity-pin the budget invariant: the declared definite width is
            // ABOVE the max (so the clamp is observable) and the max is below
            // the viewport (so a measured 150 cannot be a viewport-fill).
            assert!(
                MAX_W + EPS < DEF_W,
                "p66 PRECONDITION — declared width ({DEF_W}) must be strictly above \
                 the max ({MAX_W}) so the clamp is observable.",
            );
            assert!(
                MAX_W + EPS < VIEW.width,
                "p66 PRECONDITION — max ({MAX_W}) must be strictly below the viewport \
                 width ({vw}) so a measured {MAX_W} cannot be a viewport-fill artefact.",
                vw = VIEW.width,
            );

            let view = container()
                .width(Dimension::Px(DEF_W))
                .max_width(Dimension::Px(MAX_W));

            let mut rt = make_runtime(0x66_00_02);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "definite-clamped-root");

            // ── OBSERVABLE — the definite 200 is CLAMPED DOWN to the 150 max
            //    (preferred-size clamp). NOT 200 (would mean max ignored) and
            //    NOT 600 (would mean the definite size never applied).
            assert!(
                (rect.size.width - MAX_W).abs() <= EPS,
                "p66 DEFINITE clamped-by-max — the solved width ({w}) must be the \
                 declared max ({MAX_W}), NOT the requested definite {DEF_W} (max \
                 ignored) and NOT the {vw} px viewport-fill (definite size never \
                 applied). The maintainer-locked semantics make `style.size` a \
                 PREFERRED size that `max_size` clamps. rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );

            // ── BAND-AID-IMMUNITY — strictly below BOTH the requested 200 and
            //    the viewport, so neither an unclamped definite pin nor a FILL
            //    can vacuously satisfy the witness.
            assert!(
                rect.size.width + EPS < DEF_W,
                "p66 DEFINITE clamped-by-max (non-vacuous) — solved width ({w}) must \
                 be strictly below the requested definite {DEF_W} (else the max clamp \
                 did nothing). rect = {rect:?}",
                w = rect.size.width,
            );
            assert!(
                rect.size.width + EPS < VIEW.width,
                "p66 DEFINITE clamped-by-max (non-vacuous) — solved width ({w}) must \
                 be strictly below the viewport width ({vw}). rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );
        });
    });
}
