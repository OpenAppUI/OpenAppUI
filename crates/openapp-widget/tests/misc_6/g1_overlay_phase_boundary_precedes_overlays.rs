//! INTENTIONAL RED — Phase 7.2 Liquid-Glass Material & Overlay Compositing,
//! entry **G1** ("Runtime overlay phase: split the paint body at the composite
//! boundary").
//!
//! ════════════════════════════════════════════════════════════════════════
//!  LANDED (phase7.2-glass card G1): `Runtime::paint` now wires the overlay-
//!  phase boundary CALL (a `openapp_paint::__private::prepare_overlay_target(&mut ctx.painter)` invocation
//!  positioned AFTER the damage multi-clip restore and BEFORE the first overlay
//!  pass). This witness is now the GREEN regression fence guarding that
//!  placement — it must never regress to a boundary outside those two anchors.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # What this witness pins (the G1 observable)
//!
//! G1 is the RUNTIME half of the two-phase paint split: `Runtime::paint` walks
//! the widget tree into the persistence store (damage-clipped partial repaint,
//! untouched), then — at the composite boundary, right after the damage
//! multi-clip `restore()` and BEFORE any overlay pass runs — it must CALL the
//! new `openapp_paint::__private::prepare_overlay_target()` seam so every overlay pass (FindBar
//! popup, popups, menu-bar strip, `with_overlay`, DevTools) paints onto the
//! composite destination instead of baking into the store. The genuine
//! spec-mandated observable is the OP-STREAM ORDERING that boundary produces:
//! every tree-walk op precedes the boundary marker; every overlay op follows
//! it.
//!
//! This file drives the REAL production `Runtime::paint` (never a direct
//! `bar.paint(...)` / overlay-body call) through the canonical recording
//! `MockPainter`, with a Root leaf mounted as the tree AND a real `Popup<_>`
//! mounted on the per-window popup stack as the overlay (the exact production
//! shape the arena-mounted `Popup` find bar uses — p6-7-10 /
//! p6-7-12, ENTRIES.md §G1). It then asserts:
//!
//!   * (GREEN, setup sanity) the recorded stream contains the ROOT leaf's tree
//!     op AND the POPUP overlay's op, with the tree op BEFORE the overlay op —
//!     proving the production two-region op stream is reachable end-to-end
//!     (this is the exact stream the G1 boundary marker must bisect; it stays
//!     green as a regression fence for the 11ab4d1bc overlay-after-tree order);
//!   * (the G1 gate, now GREEN) the `Runtime::paint` body CALLS
//!     `begin_overlay_phase` at the composite boundary — strictly AFTER the `if
//!     multi_clip_applied { ctx.painter.restore(); }` restore and strictly
//!     BEFORE the first overlay pass (the MODAL overlay paint pass, anchored on
//!     its `dialog::overlay_paint` trace span). GREEN since card G1 landed the
//!     boundary call; the fence prevents it drifting to a boundary that would
//!     bake an overlay into the same store the tree walk did (the FB3
//!     opaque-self-background era, 11ab4d1bc). ORDER (b) originally anchored on
//!     `self.bounds.clear_overlay_z()`, which b46801d00 (geometry unification)
//!     relocated OUT of the paint body into the pre-paint anchor step
//!     `prepare_overlay_geometry`; the anchor is re-pointed to the modal paint
//!     span, which the behaviour it pins is unchanged by.
//!
//! # Why the RED half is source-presence-of-the-CALL, not an op-stream marker
//!
//! The clean band-aid-immune behavioral form of G1 is "drive `Runtime::paint`
//! through a split-target double whose `begin_overlay_phase()` records a
//! `PaintCall::BeginOverlayPhase` marker, then assert the marker appears once,
//! after every tree op and before every overlay op". That form is
//! COMPILE-INFEASIBLE on the current tree: the seam is dispatched through
//! `&mut dyn Painter` (`Runtime::paint`'s param, runtime.rs:8799), so the
//! recording double MUST OVERRIDE a `Painter::begin_overlay_phase` TRAIT method
//! — but that trait method does not exist yet (`grep -rn begin_overlay_phase
//! crates/src` = 0 in production source), and a `PaintCall::BeginOverlayPhase`
//! variant does not exist on the canonical `MockPainter`
//! (`crates/openapp-paint/src/test_support/mock.rs`). Naming either symbol
//! today is a stray compile error — the WRONG-reason RED the doctrine forbids
//! (the exact reasoning in the sibling
//! `crates/openapp-paint/tests/spec/spec_red_p72_begin_overlay_phase_seam.rs` and
//! `crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs`). An
//! inherent (non-trait) `begin_overlay_phase` on a local double is unreachable
//! through `&mut dyn Painter` (dyn dispatch uses the vtable = trait methods
//! only), so a local double cannot green through the production dispatch either.
//!
//! Therefore the RED half pins the SEAM CALL at its exact composite-boundary
//! POSITION in the production `Runtime::paint` body (source-presence, comment-
//! stripped so this planning-era rustdoc cannot false-green it). This is
//! DISTINCT from the sibling G2 witness, which pins the seam's DECLARATION on
//! the `Painter` trait + the `MetalSkiaPainter` backend OVERRIDE — neither of
//! which says anything about WHERE `Runtime::paint` calls it. The behavioral
//! op-stream-marker witness (naming `PaintCall::BeginOverlayPhase` on an
//! extended `MockPainter`) is authored by the EXECUTION maker once card G1/G2
//! land the trait method + the __test-support recording variant; this witness
//! guards that the RUNTIME actually invokes the boundary, in the right place,
//! so a maker cannot land the trait method + the Metal override yet forget to
//! WIRE the call (leaving the two-phase split inert). The GREEN behavioral half
//! above proves the real op stream the marker will bisect is reachable now, so
//! that follow-on witness has a live production path to assert against.
//!
//! # Band-aid immunity of the RED half
//!
//! The ordering assertions pin the CALL relative to BOTH the damage restore AND
//! the first overlay pass, so a maker cannot green it by dropping a
//! `begin_overlay_phase()` call in the wrong place (before the restore = still
//! inside the tree clip; after an overlay pass = overlays already baked). The
//! search is bounded to the `Runtime::paint` body only (between the `pub fn
//! paint(&mut self, painter: &mut dyn Painter)` signature and the next public
//! item, `pub fn bounds_for_test_support`), so a same-named call in some other
//! method (e.g. a backend impl elsewhere) cannot false-green it. Comments are
//! stripped first (AP#15 idiom) so a doc-comment mention — including this
//! banner or the code comment the card will add at the boundary — cannot
//! satisfy the check.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **G1** (with **G2**) greened this by inserting, in `Runtime::paint`
//! immediately after the `if multi_clip_applied { ctx.painter.restore(); }`
//! block and before the first overlay pass (the modal overlay paint pass,
//! anchored on its `dialog::overlay_paint` trace span), a
//! `let overlay_split = openapp_paint::__private::prepare_overlay_target(&mut ctx.painter);` call (the G2
//! `openapp_paint::__private::prepare_overlay_target(&mut self) -> bool` seam). On a split-target
//! painter (Metal drawable / softbuffer post-blit) that returns `true` and
//! retargets subsequent ops onto the composite destination; on a painter with
//! no split target it returns `false` (no-op = today's behavior). Reverting
//! that inserted call re-REDs this witness (the boundary CALL disappears from
//! the `Runtime::paint` body), so it is a falsifiable acceptance gate for the
//! runtime wiring, not a proxy.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//! Its RED status on `main` is the entire mechanism (a falsifiable, executable
//! acceptance gate tracking the G1 runtime-boundary gap). It flips GREEN ONLY
//! when the real `Runtime::paint` boundary call lands — never by editing,
//! ignoring, weakening, or inverting the assertions. See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point".
//!
//! # Registry
//! `docs/build/phase7.2-glass/INDEX.md` (RED-test registry, entry G1). Binding
//! spec: `docs/build/phase7.2-glass/ENTRIES.md` §G1. Sibling G2 seam-presence
//! witnesses: `crates/openapp-paint/tests/spec/spec_red_p72_begin_overlay_phase_seam.rs`,
//! `crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs`.

#![forbid(unsafe_code)]

use std::fs;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ───────────
//
// The Runtime + arena + popup machinery is `!Send`/thread-affine, so every
// body runs on ONE dedicated worker thread (same shape as
// `probe_p413_cov_layout_popup_overlay_wins_hit_test_over_content.rs` and
// `p58_group_opacity_push_pop_balance.rs`).

use openapp_test_worker::on_main;

// ── Marker colors — make the tree op and the overlay op identifiable in the
//    recorded paint stream by their solid fill color, independent of geometry
//    or declaration order. ───────────────────────────────────────────────────

/// The ROOT tree leaf's body fill color (the "tree walk" op — stands in for
/// the find bar's host TextField root under the bar).
const ROOT_FILL: u32 = 0xFF_00_00_FF; // opaque red
/// The mounted POPUP overlay's body fill color (the overlay op — stands in for
/// the arena-mounted `Popup` find bar + any popup backdrop).
const POPUP_FILL: u32 = 0x00_FF_00_FF; // opaque green

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};
const POPUP_ANCHOR: Point = Point::new(40.0, 40.0);
const POPUP_W: f32 = 160.0;
const POPUP_H: f32 = 44.0;

// ── Fixtures (inline so the assertions stay inside `openapp-widget`'s own
//    dependency graph — mirrors p58_group_opacity_push_pop_balance.rs). ────────

/// The ROOT of the widget tree — fixed viewport size so the layout stops here.
/// Paints ONE `fill_rect` in `ROOT_FILL` as the "tree walk" op the runtime
/// records during the arena walk (before the composite boundary).
struct RootLeaf {
    sizing: LayoutStyle,
}
impl RootLeaf {
    fn new() -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
        }
    }
}
impl Renderable for RootLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(ROOT_FILL)));
    }
}
impl Widget for RootLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootLeaf"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
}

/// The mounted popup's content leaf — a fixed-size widget painting ONE
/// `fill_rect` in `POPUP_FILL`. Fixed size so the resolved `AtPoint` rect is
/// host-independent (no font shaping). This is the overlay op the runtime
/// records in the popup overlay pass (AFTER the composite boundary).
struct PopupLeaf;
impl Renderable for PopupLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(POPUP_FILL)));
    }
}
impl Widget for PopupLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PopupLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: POPUP_W,
            height: POPUP_H,
        }))
    }
}

// ── Stream helper — read the REAL recorded paint-op stream. ────────────────

/// First index in `calls` of a `FillRect`/`FillRrect` whose solid color is
/// `want`.
fn fill_index(calls: &[PaintCall], want: u32) -> Option<usize> {
    calls.iter().position(|c| {
        c.fill_paint()
            .and_then(|p| match p {
                Paint::Solid(col) => Some(col.to_rgba_u32() == want),
                _ => None,
            })
            .unwrap_or(false)
    })
}

// ── Source-presence helpers (AP#15 idiom) for the RED half. ────────────────

/// Read a crate-relative source file, returning `""` if it does not exist
/// (mapped, not `.expect()`-ed, so a failure lands at its genuine
/// source-presence claim, never a file-not-found panic).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line (`//`, `///`, `//!`) and block (`/* … */`) comments so a
/// signature/call that appears ONLY inside a comment (this banner, or the code
/// comment the card will add at the boundary) cannot false-green the guard.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The comment-stripped body of `Runtime::paint` ONLY — bounded between its
/// `pub fn paint(&mut self, painter: &mut dyn Painter)` signature and the next
/// public item (`pub fn bounds_for_test_support`). Returns `""` if either
/// landmark is absent (re-derive the citation then). Bounding to the method
/// body is load-bearing: it stops a `begin_overlay_phase` call in some OTHER
/// method (a backend impl, a helper) from false-greening the runtime-wiring
/// claim.
fn runtime_paint_body() -> String {
    let src = strip_comments(&read_crate_src("src/runtime.rs"));
    let start_needle = "pub fn paint(&mut self, painter: &mut dyn Painter)";
    let Some(start) = src.find(start_needle) else {
        return String::new();
    };
    let after = &src[start..];
    // The method after `Runtime::paint` on the current tree is
    // `pub fn bounds_for_test_support` (runtime.rs:10261); bound the body there
    // so we never scan past the method under test.
    match after.find("pub fn bounds_for_test_support") {
        Some(end) => after[..end].to_string(),
        None => after.to_string(),
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// GREEN (setup sanity / regression fence): the production two-region op stream
// the G1 boundary must bisect is reachable end-to-end — tree op BEFORE overlay
// op — when driving the REAL `Runtime::paint` (no direct overlay-body call).
// This is NOT the RED gap; it proves the RED assertions below fail because the
// BOUNDARY CALL is missing, not because the fixture never painted, and it
// fences the 11ab4d1bc "overlays paint after the tree walk" order.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn production_paint_records_tree_op_before_overlay_op() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Root tree.
            let (root_id, _rh) = runtime
                .arena_mut()
                .insert_dyn(Box::new(RootLeaf::new()) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // A real `Popup` as a STANDALONE arena widget (detached
            // overlay — the production shape the arena-mounted find bar uses).
            // RE-ANCHORED at the phase-7.1/popup-unification merge: `push_popup`
            // now takes the whole `Popup<W>` value (PU-1 mount wrapper — it
            // performs the arena insert itself and derives the dismiss policy
            // from the popup's own builder fields).
            let popup: Popup = Popup::new(PopupLeaf)
                .anchor(PopupAnchor::AtPoint(POPUP_ANCHOR))
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true);
            let _popup_id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);

            runtime.layout(VIEWPORT);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "setup: popup registered on the stack (depth 1). Fix SETUP, not the assertion."
            );

            // Drive the REAL production paint path.
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);
            let calls = &spy.calls;

            let tree_op = fill_index(calls, ROOT_FILL).unwrap_or_else(|| {
                panic!(
                    "setup: the Root leaf tree op (color {ROOT_FILL:#010x}) must be recorded — the \
                     production arena walk must reach the root. Recorded calls: {calls:?}"
                )
            });
            let overlay_op = fill_index(calls, POPUP_FILL).unwrap_or_else(|| {
                panic!(
                    "setup: the popup overlay op (color {POPUP_FILL:#010x}) must be recorded — the \
                     production popup overlay pass must reach the mounted popup. Recorded calls: \
                     {calls:?}"
                )
            });

            // The overlay op follows the tree op in the recorded stream (the
            // 11ab4d1bc order). This is the exact two-region stream the G1
            // boundary marker must bisect.
            assert!(
                tree_op < overlay_op,
                "the tree-walk op (Root leaf fill, idx {tree_op}) must precede the overlay op \
                 (popup fill, idx {overlay_op}) in the recorded stream — overlays paint AFTER the \
                 arena walk. This is the two-region op stream the G1 composite boundary must \
                 bisect. Recorded calls: {calls:?}"
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// RED (the G1 gap): `Runtime::paint` must CALL the overlay-phase boundary seam
// `begin_overlay_phase` at the composite boundary — AFTER the damage multi-clip
// restore and BEFORE the first overlay pass. RED today because that call does
// not exist anywhere in `Runtime::paint`.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn runtime_paint_calls_begin_overlay_phase_at_the_composite_boundary_per_g1() {
    let body = runtime_paint_body();
    assert!(
        !body.is_empty(),
        "SETUP: could not locate the `Runtime::paint` body in \
         crates/openapp-widget/src/runtime.rs (looked for `pub fn paint(&mut self, painter: &mut \
         dyn Painter)` .. `pub fn bounds_for_test_support`). Re-derive the citation \
         (runtime.rs:8799) — do NOT weaken the assertion."
    );

    // The phase switch is framework-owned now. Keep pinning the actual call
    // and its ordering after damage restoration and before overlay painting.
    let call_pos = body.find("openapp_paint::__private::prepare_overlay_target(");
    assert!(
        call_pos.is_some(),
        "phase7.2-glass G1 (ENTRIES.md §G1) requires `Runtime::paint` \
         (crates/openapp-widget/src/runtime.rs:8799) to CALL the overlay-phase boundary seam \
         `prepare_overlay_target()` at the composite boundary — right after the damage multi-clip \
         restore (`if multi_clip_applied {{ ctx.painter.restore(); }}`, runtime.rs:9315-9317) and \
         before the first overlay pass — so every overlay (FindBar popup, popups, menu strip, \
         with_overlay, DevTools) paints onto the composite destination instead of baking into the \
         persistence store. ABSENT today (checked comment-stripped inside the `Runtime::paint` \
         body): there is no boundary between the tree walk and the overlay passes; overlays bake \
         into the same store the tree walk did (the FB3 opaque-self-background era, 11ab4d1bc). \
         The boundary must call `openapp_paint::__private::prepare_overlay_target(ctx.painter)`."
    );
    let call_pos = call_pos.expect("checked Some above");

    // ORDER (a): the boundary call is AFTER the damage multi-clip restore. A
    // call BEFORE the restore would run inside the narrowed tree damage clip —
    // wrong: the boundary must sit on the balanced-restore side (the pre-
    // partial-repaint full-canvas region). We anchor on the restore's own
    // `if multi_clip_applied {` guard (unique in the body).
    let restore_guard = body.find("if multi_clip_applied {").unwrap_or_else(|| {
        panic!(
            "SETUP: the damage multi-clip restore guard `if multi_clip_applied {{` is absent from \
             the `Runtime::paint` body — re-derive the citation (runtime.rs:9315). Do NOT weaken \
             the assertion."
        )
    });
    assert!(
        call_pos > restore_guard,
        "phase7.2-glass G1: the `begin_overlay_phase()` boundary call (body offset {call_pos}) \
         must come AFTER the damage multi-clip restore `if multi_clip_applied {{ \
         ctx.painter.restore(); }}` (body offset {restore_guard}, runtime.rs:9315-9317). A call \
         before the restore would sit inside the narrowed per-frame tree damage clip; the overlay \
         boundary must sit on the balanced-restore (full-canvas) side. Land card G1 — place the \
         call after the restore block."
    );

    // ORDER (b): the boundary call is BEFORE the first overlay pass. The MODAL
    // overlay paint pass is the first overlay pass after the restore; its paint
    // is wrapped in the `dialog::overlay_paint` trace span — a comment-
    // survivable, non-reorderable anchor genuinely inside that pass (moving the
    // span changes the modal paint's tracing). A boundary call placed AFTER an
    // overlay pass would leave that overlay baked into the store — the exact bug
    // the split exists to prevent.
    //
    // RE-ANCHORED (b46801d00, the geometry unification): the former anchor
    // `self.bounds.clear_overlay_z()` was relocated OUT of the `Runtime::paint`
    // overlay passes and INTO the pre-paint anchor/reconcile step
    // `prepare_overlay_geometry` (which now OWNS the overlay-z + overlay-managed
    // channels), so it no longer marks the first overlay PAINT pass and is
    // absent from the paint body. The behaviour this ORDER (b) assertion pins is
    // unchanged — `begin_overlay_phase()` sits before the first overlay paint —
    // only the proxy statement moved; we re-point it to the modal paint span.
    let first_overlay_pass = body.find("dialog::overlay_paint").unwrap_or_else(|| {
        panic!(
            "SETUP: the modal overlay paint pass anchor (the `dialog::overlay_paint` trace span) \
             is absent from the `Runtime::paint` body — re-derive the citation. (The former \
             `clear_overlay_z()` anchor was relocated to the pre-paint `prepare_overlay_geometry` \
             step by b46801d00; the first overlay PAINT pass is now anchored on this span.) Do NOT \
             weaken the assertion."
        )
    });
    assert!(
        call_pos < first_overlay_pass,
        "phase7.2-glass G1: the `begin_overlay_phase()` boundary call (body offset {call_pos}) \
         must come BEFORE the first overlay pass — the modal overlay paint pass, anchored on its \
         `dialog::overlay_paint` trace span (body offset {first_overlay_pass}). A boundary placed \
         AFTER an overlay pass would leave that overlay's pixels baked into the persistence store \
         instead of the composite destination — the ghost/feedback-loop bug the two-phase split \
         exists to prevent (ENTRIES.md §G1). Land card G1 — place the call between the multi-clip \
         restore and the first overlay pass."
    );
}
