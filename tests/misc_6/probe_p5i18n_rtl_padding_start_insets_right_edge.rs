//! Phase 5.0-i18n C6 (p5i18n-20, logical layout padding) acceptance
//! COVERAGE seam — `Container` padding is resolved at the production
//! layout→paint seam, read back at the PIXEL.
//!
//! # is_red classification — `is_red = false` (COVERAGE-SHAPED GREEN seam)
//!
//! This witness is **GREEN today and stays GREEN** (it is NOT an
//! INTENTIONAL RED). Per the Phase-0 investigation
//! (`docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C6) there is **no
//! logical-padding API to drive a behavioral RED against**:
//! `Container::padding` takes a PHYSICAL `Insets` (`container.rs:135`,
//! builder `container.rs:248`), there is no `padding_start` / logical
//! `Padding`, and there is no way to set a base `LayoutDirection`
//! (`openapp_geo::LayoutDirection` and `App::set_layout_direction` do not
//! exist — see the sibling greenfield witness
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`).
//! A clean behavioral RTL RED is therefore infeasible *today*: you cannot
//! call a logical-start-padding API, and you cannot put the tree under RTL.
//!
//! So per the Coverage allowance (`docs/build/WORKFLOW_PLANNING_GUIDE.md`,
//! "Coverage allowance: where a clean behavioral RED is infeasible, set
//! `is_red=false` … and gate on a mutation-resistant GREEN coverage seam")
//! this file ships a **mutation-resistant GREEN seam**: it pins the
//! CURRENT physical-padding placement contract at the pixel, through the
//! real production layout→paint path, so that the C6 logical-padding
//! refactor (p5i18n-20) cannot silently break — or silently no-op — the
//! padding placement seam it must hook into. The seam is the LTR MIRROR of
//! the eventual RTL observable (start-padding insets the start edge; under
//! LTR the start edge IS the left edge, so a 24px logical-start padding and
//! today's 24px physical-left padding land the inner ink at the SAME left
//! inset). The RTL half of the observable — start-padding insetting the
//! RIGHT edge under `LayoutDirection::Rtl` — is greened + behaviorally
//! RED-tested by the B2 RTL witness once the API exists (see "The mutation
//! that flips this RED" below).
//!
//! # Dimension / level
//!
//! LAYOUT × PIXEL. Positive-path CORRECTNESS. A `Container` with 24px of
//! physical LEFT padding (and zero right padding) wrapping a SOLID-fill
//! leaf, rendered through `HeadlessHarness`. On the vertical-center scan
//! line, the inner solid ink's LEFT edge must be inset ≈24px from the
//! container's left edge while its RIGHT edge sits flush (≈0 gap) with the
//! container's right edge. This is exactly the LTR mirror of the C6 RTL
//! requirement: under `Rtl`, the SAME 24px LOGICAL-start padding must inset
//! the RIGHT edge ≈24px while the left gap goes to ≈0.
//!
//! # Seam (re-derived by grep on this worktree — `main`, 2026-06-11)
//!
//!   `WidgetApp::new_once(Box::new(
//!        container()                                  // root → fills window
//!          .padding(Insets { left: 24, right: 0, top, bottom })
//!          .child(container().background(Solid).child(spacer()))))` // solid leaf
//!     → `HeadlessHarness::new(app, size)`   (crates/openapp-platform/src/headless.rs:259)
//!       → `HeadlessHarness::tick()`         (headless.rs:486 — pre-clears to App clear color)
//!         → `App::draw(MAIN, &mut SkiaPainter, size)`
//!           → `Runtime::layout` (tight root viewport)
//!             → `Container::layout` (container.rs:288-306 — child constrained by `pad_w/pad_h`)
//!             → `Container::__lay_out_children` (container.rs:630-635 — arena
//!                placement rect at origin `self.padding.left`/`.top`)
//!           → `Runtime::paint` → `paint_subtree` recursive `children()` walk
//!             → inner `Container::paint` → `SkiaPainter::fill_rrect` (the solid leaf
//!                fill, at the padding-inset bounds the runtime stamped)
//!               → solid-color pixels on the harness's owned `skia_safe::Surface`.
//!
//! The pixel observable is read back via `pixel_at` / `framebuffer_rgba`
//! (`Surface::read_pixels`, the same path the P4.13 pixel probes use).
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! On the center scan line, classifying each pixel as INK (the inner solid
//! leaf) vs CLEAR (the window-clear showing through the padding):
//!
//!   1. **The LEFT padding produces a real left inset.** The first INK x is
//!      ≥ `PAD*scale − EPS` — the inner solid ink does NOT reach the
//!      container's left edge; the start-padding strip is unpainted by the
//!      child.
//!   2. **The RIGHT edge is flush (≈0 right gap).** The last INK x reaches
//!      within `EPS` of the container's right edge (`pw − 1`) — with zero
//!      right padding the child fills to the right edge.
//!   3. **The inset is ASYMMETRIC and caused by the padding.** A zero-padding
//!      CONTROL (same solid leaf, no padding) inks from x≈0: its first INK x
//!      is `< PAD*scale*0.5`. So the inset in the padded case is genuinely
//!      the padding, not an unrelated inner-box offset — `(first_ink_padded
//!      − first_ink_control) ≈ PAD*scale`.
//!
//! None of these is trivially true: prong 1 fails if padding is dropped at
//! the layout→paint seam (ink reaches x≈0); prong 2 fails if padding leaks
//! onto the right edge too; prong 3 fails if the inset is present without
//! the padding (a phantom offset) — the control pins the inset TO the
//! padding.
//!
//! # The mutation that flips this RED (the C6 / p5i18n-20 gate)
//!
//! p5i18n-20 makes Container padding LOGICAL: a `padding_start`/`padding_end`
//! (or a logical `Padding`) resolved against the ctx `LayoutDirection` at
//! `Container::layout` (Insets itself stays physical; the resolution maps
//! start→left under Ltr, start→right under Rtl). The two mutations this seam
//! is resistant to:
//!
//!   (a) **Refactor regresses physical placement.** If the logical-padding
//!       rewrite of the arena placement path
//!       (`Container::__lay_out_children`, container.rs:630-635, which
//!       returns the child rect at origin `self.padding.left` /
//!       `self.padding.top`) or the constraint deflation (container.rs:599-608)
//!       drops or doubles the left inset, prongs 1+3 here go RED — this seam
//!       guards the physical contract the refactor must preserve. (The
//!       pre-registration inline-child paint path at container.rs:414-425 is
//!       the analogue for the non-arena test path; this witness drives the
//!       ARENA path via `WidgetApp`/runtime.)
//!   (b) **Direction resolution lands.** Once `padding_start(24)` resolves
//!       against ctx direction, the B2 RTL witness builds the SAME tree
//!       under `App::set_layout_direction(Rtl)` and asserts the MIRROR: the
//!       inner ink's RIGHT edge is inset ≥24px while the LEFT gap is ≈0
//!       (centroid/edge flips across the box). That RTL witness is RED until
//!       p5i18n-20 lands the ctx-direction resolution, and AP#18 revert-replay
//!       holds: reverting the start→right mapping re-REDs it. This LTR seam
//!       is its always-GREEN companion — it proves the physical placement
//!       that the RTL case mirrors is correct and stays correct.
//!
//! To mechanically flip THIS file RED for a self-check (verified
//! 2026-06-11): change the arena placement rect's origin x at
//! `container.rs:631` from `self.padding.left` to `0.0` (drop the left
//! inset) — prong 1 (and prong 3) then fails because the inner ink reaches
//! x≈0 with no inset ("first painted x (0px) must be inset ≥ 20.0px").
//!
//! # DEDUP
//!
//! - `tests/probe_p413_cov_layout_row_gap_pixel_band.rs` — pixel band, but a
//!   ROW main-axis GAP between two siblings, not Container PADDING around a
//!   child; no direction/logical-padding framing.
//! - `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` — RTL paint
//!   order, but for TEXT base-direction alignment at the glyph centroid, NOT
//!   container logical padding; that is the B1 (text-rendering) slice of C6.
//! - `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`
//!   — the C1 `LayoutDirection` SIGNAL source, not its consumption by layout
//!   padding.
//! NO existing test pins Container padding placement at the pixel. Unique.
//!
//! # AP#18 / status policy
//!
//! POSITIVE-PATH GREEN coverage seam. It is committed un-`#[ignore]`'d and
//! GREEN; the C6 maker keeps it GREEN through the logical-padding refactor
//! (it guards the physical placement the refactor must preserve) and adds
//! the behavioral-RED RTL companion witness. Do NOT weaken, `#[ignore]`, or
//! delete it.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the assertions.
//!
//! Committed coverage seam on `main`. It is GREEN by design (coverage
//! allowance — there is no live RTL/logical-padding production path to
//! behaviorally RED-against yet, per `docs/build/WORKFLOW_PLANNING_GUIDE.md`).
//! Its purpose is to keep the C6 logical-padding refactor honest: do not
//! "fix" a future failure by editing the test — a RED here means the
//! refactor regressed physical padding placement (see "The mutation that
//! flips this RED").
//!
//! # Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test / coverage-seam registry) —
//! card p5i18n-20 (logical layout padding), Wave B2 (BiDi/RTL). Design
//! inputs: `docs/build/Phase5.0-i18n/DECISIONS.md` Q7 (Wave A/B split, B2 =
//! logical layout primitives); `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md`
//! entry C6.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp::Insets; // top-level umbrella re-export (not in the prelude glob)
use openapp_widgets::spacer;

/// Window viewport (logical px). WIDE so the inner solid leaf fills most of
/// the row and the left padding strip is unambiguous. TALL enough that the
/// vertical-center scan line lands squarely inside the inner leaf.
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 200.0;

/// Logical-start (physical-left) padding under test. The LOAD-BEARING
/// quantity: the inner ink's left edge must be inset ≈ this × scale.
/// Comfortably larger than the sub-pixel tolerance.
const PAD: f32 = 24.0;

/// Inner solid-leaf fill — opaque BLUE (B dominant). Distinct from the
/// (light) window-clear so the INK/CLEAR classification is unambiguous.
const INK: (u8, u8, u8) = (0x10, 0x10, 0xE0);

/// Per-channel tolerance for "is this pixel the inner INK?". Saturated
/// fills land within a couple LSBs; the INK and the light clear differ on
/// the order of 200, so 40 cleanly separates the two classes.
const COLOR_TOL: i32 = 40;

/// Sub-pixel tolerance for the measured inset (physical px). AA edges +
/// sub-pixel layout rounding move the detected boundary by at most a pixel
/// or two; far below the smallest defect signal (a dropped left inset
/// collapses it from `PAD*scale` to ≈0). An EPS-sized drift can never flip
/// the verdict.
const EPS_PX: f32 = 4.0;

/// Is framebuffer pixel `px` the inner solid INK?
fn is_ink(px: [u8; 4]) -> bool {
    (px[0] as i32 - INK.0 as i32).abs() <= COLOR_TOL
        && (px[1] as i32 - INK.1 as i32).abs() <= COLOR_TOL
        && (px[2] as i32 - INK.2 as i32).abs() <= COLOR_TOL
}

/// `(first_ink_x, last_ink_x)` on physical row `y` of `harness`, or `None`
/// if the row carries no INK pixel.
fn ink_span_on_row(rgba: &[u8], pw: u32, y: u32) -> Option<(u32, u32)> {
    let row_bytes = (pw as usize) * 4;
    let mut first: Option<u32> = None;
    let mut last: Option<u32> = None;
    for x in 0..pw {
        let off = (y as usize) * row_bytes + (x as usize) * 4;
        let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
        if is_ink(px) {
            if first.is_none() {
                first = Some(x);
            }
            last = Some(x);
        }
    }
    match (first, last) {
        (Some(f), Some(l)) => Some((f, l)),
        _ => None,
    }
}

#[test]
fn container_left_padding_insets_left_edge_of_solid_child_ink() {
    on_main(|| {
        // ── PADDED case: a root container with LEFT-only padding wrapping a
        //    solid-fill leaf. The root container fills the window; its
        //    `padding.left` insets the inner child's origin; zero right
        //    padding lets the child fill to the right edge. ───────────────
        let solid_leaf = openapp_widget::build_arena::paint_build(|| {
            container()
                .background(Paint::Solid(Color::rgb(INK.0, INK.1, INK.2)))
                .body(spacer())
        });
        let padded = || {
            WidgetApp::root(
                container()
                    .padding(Insets {
                        top: PAD,
                        right: 0.0,
                        bottom: PAD,
                        left: PAD,
                    })
                    .body(solid_leaf),
            )
        };
        let app = WidgetApp::new_once(padded);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // First frame carries registration-time side effects; the second is
        // the steady-state paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let (pw, ph) = harness.physical_size();
        // scale = physical / logical (default harness scale = 1.0); derive
        // it rather than assume so the inset math holds if the default ever
        // changes.
        let scale = pw as f32 / WIN_W;
        let scan_y = ph / 2;
        let rgba = harness.framebuffer_rgba();

        let (first_ink, last_ink) = ink_span_on_row(&rgba, pw, scan_y).unwrap_or_else(|| {
            panic!(
                "[probe p5i18n C6 PRECONDITION] no inner INK on the center scan line y={scan_y}; \
                 the solid leaf must paint. window {pw}x{ph}, scale {scale}. \
                 (Setup invariant: the padded container's solid child must render.)"
            )
        });

        let expected_inset = PAD * scale;

        // ── PRONG 1: the LEFT padding produces a real left inset. ────────
        //
        // The inner solid ink's first painted x is at LEAST `PAD*scale − EPS`
        // from the container's left edge — the start-padding strip [0, PAD)
        // is unpainted by the child.
        assert!(
            (first_ink as f32) >= expected_inset - EPS_PX,
            "[probe p5i18n C6 — left padding produced NO inset] the inner solid leaf's first \
             painted x ({first_ink}px) must be inset ≥ PAD*scale − EPS = {lo:.1}px from the \
             container's left edge (x=0).\n\
             \n\
               configured left padding : {PAD} logical px  (× scale {scale} = {expected_inset} physical px)\n\
               measured first-ink x     : {first_ink} physical px\n\
             \n\
             Ink reaching x≈0 means `Container` padding was DROPPED at the layout→paint seam: \
             the arena placement rect's origin is no longer inset by `padding.left` \
             (container.rs:630-635) or the child constraints no longer subtract `pad_w` \
             (container.rs:599-608). This seam guards the physical placement that the C6 \
             logical-padding refactor (p5i18n-20) must preserve. window {pw}x{ph}.",
            lo = expected_inset - EPS_PX,
        );

        // ── PRONG 2: the RIGHT edge is flush (≈0 right gap). ─────────────
        //
        // With zero right padding the inner ink reaches within EPS of the
        // container's right edge (pw − 1). This is the LTR mirror of "under
        // Rtl the start-padding insets the RIGHT edge while the LEFT gap is
        // ≈0": here the END edge (right under Ltr) carries NO padding, so the
        // ink is flush right.
        let right_gap = (pw as f32 - 1.0) - last_ink as f32;
        assert!(
            right_gap <= EPS_PX,
            "[probe p5i18n C6 — right edge NOT flush] the inner solid leaf's last painted x \
             ({last_ink}px) must reach within EPS ({EPS_PX}px) of the container's right edge \
             (pw−1 = {right_edge}px); measured right gap {right_gap:.1}px. With ZERO right \
             padding the child must fill to the right edge. A right gap ≈ PAD means padding \
             leaked symmetrically (or onto the wrong edge); a large gap means the child did \
             not stretch. window {pw}x{ph}, scale {scale}.",
            right_edge = pw - 1,
        );

        // ── ZERO-PADDING CONTROL — the SAME solid leaf with NO padding inks
        //    from x≈0. Proves the padded inset is caused by the padding, not
        //    an unrelated inner-box offset. ───────────────────────────────
        let control_leaf = openapp_widget::build_arena::paint_build(|| {
            container()
                .background(Paint::Solid(Color::rgb(INK.0, INK.1, INK.2)))
                .body(spacer())
        });
        let unpadded = || WidgetApp::root(container().body(control_leaf));
        let app2 = WidgetApp::new_once(unpadded);
        let mut harness2 = {
            let __w606_mount_app = app2;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness2.now();
            for _ in 0..__w606_frame_count {
                let _ = harness2.tick();
            }
        };
        let (pw2, ph2) = harness2.physical_size();
        let scale2 = pw2 as f32 / WIN_W;
        let scan_y2 = ph2 / 2;
        let rgba2 = harness2.framebuffer_rgba();
        let (first_ink_ctrl, _last_ctrl) = ink_span_on_row(&rgba2, pw2, scan_y2).expect(
            "[probe p5i18n C6 CONTROL] zero-padding container must paint the solid leaf \
                 from the left edge on the center scan line",
        );

        // Control inks at the left edge: its first-ink x is well within the
        // padding strip (< PAD*scale*0.5).
        assert!(
            (first_ink_ctrl as f32) < expected_inset * 0.5,
            "[probe p5i18n C6 CONTROL — phantom inset] the ZERO-padding container's inner ink \
             must start at x≈0 (< PAD*scale*0.5 = {half:.1}px); got first-ink x {first_ink_ctrl}px. \
             If a padding-sized inset appears with NO configured padding, the inset in the \
             padded case is NOT caused by the padding and prong 1 is vacuous. window {pw2}x{ph2}.",
            half = expected_inset * 0.5,
        );

        // ── PRONG 3: the inset is ASYMMETRIC and caused by the padding. ──
        //
        // (first_ink_padded − first_ink_control) ≈ PAD*scale: the padding
        // ACTUALLY moved the inner ink rightward by the configured amount.
        let inset_delta = first_ink as f32 - first_ink_ctrl as f32;
        assert!(
            (inset_delta - expected_inset).abs() <= EPS_PX,
            "[probe p5i18n C6 — inset Δ ≠ padding] the left inset introduced by the padding \
             (padded first-ink {first_ink} − control first-ink {first_ink_ctrl} = {inset_delta:.1}px) \
             must equal PAD*scale ({expected_inset}px) within EPS ({EPS_PX}px). A Δ of 0 means the \
             padding had no effect (dropped); a doubled Δ means it was applied twice. This is the \
             load-bearing physical-padding contract the C6 logical-padding refactor (p5i18n-20) \
             must preserve. scale {scale}, scale_ctrl {scale2}.",
        );
    });
}
