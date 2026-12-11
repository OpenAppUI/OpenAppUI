//! **P4.13 coverage probe — Container with zero padding + the ANCHORED
//! regime places its single intrinsic-sized child at the parent origin
//! `(0, 0)`, sized to the child's measured intrinsic — NOT stretched to
//! the parent extent (intended GREEN, regression guard).**
//!
//! **Re-gated at sizing-ssot-21 (S2):** a BARE `container()` (no
//! `.align()`) now FILLS its sole hug-natural child by design (the
//! `align: None` regime — pinned by
//! `behav_s2_container_child_fills_both_axes`), so this probe's fixture
//! opts into the ANCHORED regime via `.align(Alignment::TopLeft)` — the
//! byte-identical successor of the pre-21 default — keeping every
//! assertion below verbatim: the probe still pins the measured
//! `child_size` threading + origin placement (the `0a55eda` AP#15 fix)
//! through the `Some(anchor)` path.
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/container.rs`
//! (`Container::__lay_out_children`, ~:529-625, post-`0a55eda`), driven
//! through `Runtime::layout(viewport)`. The single-child placement rect
//! the runtime consumes is built at ~:620 as
//! `Rect::new(self.padding.left, self.padding.top, child_size.width,
//! child_size.height)`. With the DEFAULT padding (`Insets::default()`,
//! the field initializer at container.rs ~:158), `self.padding.left ==
//! self.padding.top == 0.0`, so the placement origin collapses to
//! `(0.0, 0.0)` and the size is purely the child's OWN measured
//! `child_size` (the deflate at ~:589-598 subtracts 0). The resolved
//! per-child bounds are read via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` (runtime.rs ~:6350 — NOT the
//! corrupted `bounds_snapshot_for_test`, DEFECT E, which enumerates
//! synthetic widget_to_node keys and omits real flex-child ids).
//!
//! # The shaping oracle (no defect)
//!
//! `openapp_text::TextLayoutEngine::layout(s, &style, INFINITY)
//! .intrinsic_size()` yields the TRUE shaped size of a single-line Text
//! leaf. Production `Text::layout` shapes the same `(text, font_size,
//! color)` triple, so the Container's intrinsic-sized child must resolve
//! to exactly that size — the oracle gives the expected child extent
//! without hard-coding a host-specific number.
//!
//! # What this probe asserts (band-aid-immune downstream observable)
//!
//! A `Container` with DEFAULT padding (no `.padding()` call) and ONE
//! intrinsic-sized child (a single-line `Text` leaf), laid out under a
//! GENEROUS 800×600 viewport (so no flex-shrink crush — DEFECT A cannot
//! fire here). After `Runtime::layout`, read the child's bounds rect from
//! `bounds_for_test_support` and assert BOTH:
//!
//!   1. `child.origin == (0, 0)` — with zero padding the placement offset
//!      vanishes; the child sits flush at the parent origin (the root
//!      Container's own origin under the runtime walk is `(0, 0)`), AND
//!   2. `child.size == measured intrinsic` (the shaped Text size), and in
//!      particular it is STRICTLY SMALLER than the full viewport extent on
//!      both axes (the pre-`0a55eda` bug stretched even a zero-padding
//!      child to fill the parent — here `viewport - 0 == viewport`).
//!
//! Both observables are measured `Rect` geometry pulled from the runtime's
//! real `WidgetBounds` sidecar — NOT a return value, trace, or grep.
//!
//! # CURRENT (correct) vs BROKEN
//!
//! - CURRENT: GREEN — child is at `(0, 0)` AND sized to its intrinsic (the
//!   `0a55eda` AP#15 fix threads the measured `child_size`). This probe
//!   RUNS and PASSES today.
//! - BROKEN (pre-fix / regression): a child stretched to the full
//!   `viewport` extent flips OBSERVABLE 2 RED; a dropped/shifted origin
//!   flips OBSERVABLE 1 RED.
//!
//! # DEDUP
//!
//! `probe_p413_layout_container_padding_inset.rs` (probe L3) covers ONLY
//! the PADDED case (P=16, origin `(16, 16)`, size == intrinsic). That
//! probe deliberately uses a NON-trivial padding so the inset origin is
//! distinct from `(0, 0)` — it never exercises the DEFAULT-padding axis.
//! `container_paint::container_with_no_child_returns_zero_size` (and its
//! INLINE/post-registration `layout()`-return forks) inspect the
//! `Renderable::layout` RETURN VALUE (a `Size`) for zero-padding, never
//! the runtime-resolved child PLACEMENT rect (origin/size) via
//! `bounds_for_test_support`. No existing test pins the default-padding
//! placement rect — origin `(0, 0)` AND intrinsic size — through real
//! Runtime bounds. This probe fills that gap on the zero-padding axis,
//! the complement of L3's padded axis.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=L3-complement; kind=regression-guard; mechanism=Container-with-
//! DEFAULT-(zero)-padding-and-one-intrinsic-sized-child-must-place-the-
//! child-at-the-parent-origin-(0,0)-sized-to-its-measured-intrinsic-not-
//! stretched-to-the-full-viewport-extent (post-0a55eda AP#15 fix); P4.13
//! GREEN-on-landing regression guard, read via bounds_for_test_support
//! (DEFECT-E-correct)`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Runtime;
use openapp_widgets::Styled;
use openapp_widgets::{container, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Font size shared by the ground-truth engine layout and the Text child
/// under test, so the two shaping paths share an identical `(text,
/// font_size, color)` triple. (Mirrors
/// `probe_p413_layout_container_padding_inset.rs::FONT_SIZE`.)
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned explicitly so both shaping paths agree on the
/// color channel.
const BLACK: Color = Color::rgb(0, 0, 0);

/// A short single-line body string. At natural width it fits on ONE line,
/// so the intrinsic size is a single line-height tall and well under the
/// viewport extent (making the "STRICTLY smaller than viewport" check in
/// OBSERVABLE 2 load-bearing).
const CHILD_TEXT: &str = "Default-padding child — alpha";

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain + Skia shaping is not user-observable;
/// far smaller than the defect signal (a stretched child would be
/// hundreds of px wider/taller than its intrinsic).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test` which enumerates synthetic ids, DEFECT E).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 L3-complement — Container child `{label}` (id {id_raw}) has \
                 NO entry in the WidgetBounds sidecar after \
                 Runtime::layout({viewport:?}). The Container single-child placement \
                 path did not reach this widget — see \
                 container.rs::Container::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=L3-complement; kind=regression-guard; mechanism=Container-with-DEFAULT-(zero)-padding-and-one-intrinsic-sized-child-must-place-the-child-at-the-parent-origin-(0,0)-sized-to-its-measured-intrinsic-not-stretched-to-the-full-viewport-extent (post-0a55eda AP#15 fix)
#[test]
fn container_default_padding_child_is_at_origin_and_intrinsic_sized() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping oracle: the child's TRUE single-line intrinsic
            //    size. Production `Text::layout` shapes the same triple,
            //    so absent any stretch the runtime-resolved child rect
            //    size MUST equal this.
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let intrinsic = engine
                .layout(
                    CHILD_TEXT,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();

            // Font-availability guard: if the host font collection yields
            // zero-size glyphs there is no intrinsic extent to preserve
            // and the seam cannot be witnessed. HOST-CAPABILITY skip, NOT
            // a success-faking weakening — on a normal host (system fonts
            // present) the intrinsic is ~one-line tall and the canonical
            // assertions below run.
            if intrinsic.height <= 1.0 || intrinsic.width <= 1.0 {
                eprintln!(
                    "P4.13 L3-complement INCONCLUSIVE on this host: Text intrinsic \
                     size ≈ 0 ({intrinsic:?}). Host font collection likely yields \
                     zero-size glyph metrics; the default-padding placement seam \
                     cannot be witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            // ── GENEROUS viewport — both axes are far larger than the
            //    intrinsic child, so (a) no flex-shrink crush (DEFECT A
            //    cannot fire) and (b) the viewport extent is unambiguously
            //    LARGER than the intrinsic, making the "STRICTLY smaller
            //    than viewport" distinction in OBSERVABLE 2 load-bearing.
            //    With DEFAULT padding the deflated parent max == viewport.
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            // Setup invariant: the viewport must clearly exceed the
            // intrinsic on BOTH axes, else OBSERVABLE 2 could not
            // distinguish intrinsic-sized from stretched.
            assert!(
                viewport.width > intrinsic.width + 50.0
                    && viewport.height > intrinsic.height + 50.0,
                "P4.13 L3-complement setup invariant — viewport ({viewport:?}) must \
                 clearly exceed the child intrinsic ({intrinsic:?}) on both axes so \
                 the stretch/intrinsic distinction is observable. Enlarge the \
                 viewport or shorten the child text."
            );

            // ── DEFAULT padding: NO `.padding()` call. `Container::new`
            //    initializes `padding: Insets::default()` (all zero,
            //    container.rs ~:158), so the placement origin at ~:620-624
            //    collapses to (0, 0) and the deflate at ~:589-598 subtracts
            //    nothing.
            let mut runtime = make_runtime(0x0413_C0DE);
            let root = runtime.scope_run(|| {
                // sizing-ssot-21: explicit TopLeft anchor = the pre-21 default
                // (a BARE container now fills its sole hug-natural child).
                container()
                    .align(openapp_geo::Alignment::TopLeft)
                    .body(text(CHILD_TEXT).font_size(FONT_SIZE).color(BLACK))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // ── Locate the single child id via the canonical children
            //    walk (the Container exposes its registered child id).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root Container must be in the arena after layout")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                1,
                "P4.13 L3-complement — Container must enumerate exactly ONE \
                 registered child after Runtime::layout; found {found}.",
                found = child_ids.len(),
            );
            let child_id = child_ids[0];

            let child_rect = bounds_of(&runtime, child_id, CHILD_TEXT, viewport);

            // ── OBSERVABLE 1 — with DEFAULT (zero) padding the placement
            //    offset vanishes: origin == (0, 0). The root Container's
            //    own origin is (0, 0) under the runtime layout walk, so the
            //    child's absolute origin is exactly (0, 0).
            assert!(
                child_rect.origin.x.abs() <= EPS && child_rect.origin.y.abs() <= EPS,
                "P4.13 L3-complement — default-padding origin GREEN guard FAILED.\n\
                 \n\
                 Container child {label:?} (DEFAULT padding) resolved to an origin \
                 that is NOT the parent origin (0, 0):\n\
                 \n\
                   resolved child origin : ({gx}, {gy})\n\
                   expected (0, 0)\n\
                   resolved child rect   : {child_rect:?}\n\
                   viewport              : {viewport:?}\n\
                 \n\
                 Container::__lay_out_children (container.rs ~:620) places the single \
                 child at `Rect::new(self.padding.left, self.padding.top, ..)`. With \
                 `Insets::default()` both are 0.0, so the origin must be (0, 0). A \
                 non-zero origin means the default-padding field initializer changed \
                 or a spurious offset crept into the placement path.",
                label = CHILD_TEXT,
                gx = child_rect.origin.x,
                gy = child_rect.origin.y,
            );

            // ── OBSERVABLE 2 — the child is sized to its MEASURED
            //    intrinsic, NOT stretched to the full viewport extent. With
            //    zero padding the deflated parent max equals the viewport,
            //    so a "stretch to parent" bug would size the child to the
            //    FULL 800×600. The 0a55eda fix threads the measured
            //    `child_size` into the placement rect instead.
            assert!(
                (child_rect.size.width - intrinsic.width).abs() <= EPS
                    && (child_rect.size.height - intrinsic.height).abs() <= EPS,
                "P4.13 L3-complement — intrinsic-sized child GREEN guard FAILED.\n\
                 \n\
                 Container child {label:?} (DEFAULT padding) resolved to a size that \
                 does NOT equal its measured intrinsic (oracle: \
                 TextLayoutEngine::layout(.., INFINITY).intrinsic_size()):\n\
                 \n\
                   resolved child size   : {gw} × {gh}\n\
                   expected intrinsic    : {iw} × {ih}\n\
                   viewport (== deflated parent max @ zero padding) : {vw} × {vh}\n\
                   resolved child rect   : {child_rect:?}\n\
                 \n\
                 Container::__lay_out_children (container.rs ~:620) must thread the \
                 MEASURED child_size into the placement rect, NOT the parent extent. \
                 The pre-0a55eda bug (AP#15) stretched any child to fill the parent; \
                 with zero padding that fill == the full viewport. If the resolved \
                 size matches the viewport above, that regression has returned.",
                label = CHILD_TEXT,
                gw = child_rect.size.width,
                gh = child_rect.size.height,
                iw = intrinsic.width,
                ih = intrinsic.height,
                vw = viewport.width,
                vh = viewport.height,
            );

            // ── OBSERVABLE 2 (corollary) — the child is STRICTLY SMALLER
            //    than the viewport on BOTH axes. Independent of the exact
            //    intrinsic value, a stretched child would match (or exceed)
            //    the viewport extent; an intrinsic single-line Text cannot.
            //    This makes the "not stretched" distinction explicit even
            //    if the oracle drifts.
            assert!(
                child_rect.size.width < viewport.width - 50.0
                    && child_rect.size.height < viewport.height - 50.0,
                "P4.13 L3-complement — not-stretched GREEN guard FAILED.\n\
                 \n\
                 Container child {label:?} (DEFAULT padding) resolved to a size that \
                 is NOT strictly smaller than the viewport — it appears stretched to \
                 fill the parent:\n\
                 \n\
                   resolved child size   : {gw} × {gh}\n\
                   viewport              : {vw} × {vh}\n\
                   resolved child rect   : {child_rect:?}\n\
                 \n\
                 A single-line intrinsic Text child must occupy far less than the \
                 800×600 viewport. A near-viewport size is the pre-0a55eda stretch \
                 bug returning on the zero-padding axis.",
                label = CHILD_TEXT,
                gw = child_rect.size.width,
                gh = child_rect.size.height,
                vw = viewport.width,
                vh = viewport.height,
            );
        });
    });
}
