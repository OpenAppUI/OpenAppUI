//! INTENTIONAL RED → GREEN — Phase 5.0-i18n C6/B2b (`p5i18n-20`, logical
//! layout padding) acceptance witness. The RTL **companion** to the
//! always-GREEN LTR padding seam
//! `tests/probe_p5i18n_rtl_padding_start_insets_right_edge.rs`: the PIXEL
//! observable that a LOGICAL `padding_start` resolves to the **RIGHT**
//! edge under `LayoutDirection::Rtl` (the MIRROR of the LTR case, where
//! start == left).
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n `p5i18n-20` lands the
//! `Container` logical-padding surface (`padding_start`/`padding_end`) +
//! the ctx-direction resolution at the ARENA placement path
//! (`crates/openapp-widgets/src/container.rs:630-635`).**
//!
//! # is_red classification — `is_red = false` (greenfield→behavioral gate)
//!
//! Authored IN-CARD at `p5i18n-20` (the LTR seam's banner documents this
//! companion as owed by card 20). Before the API exists this file is
//! **compile-RED** (`Container::padding_start` and
//! `App::set_layout_direction` / `openapp_geo::LayoutDirection` are absent
//! on `main`); once `p5i18n-19` (per-window direction →
//! `LayoutCtx::direction`) and `p5i18n-20` (the logical-padding resolution)
//! land it COMPILES and the pixel assertions either GREEN (correct
//! ctx-direction wiring) or stay RED (band-aid / wrong wiring). It is
//! committed un-`#[ignore]`'d so the maker has an executable, painted-pixel
//! target; the maker greens it by landing the real production wiring, not
//! by editing the test.
//!
//! # Gap (file:line, re-derived on this worktree)
//!
//! - `Container::padding_start(f32)` / `padding_end(f32)` — the LOGICAL
//!   start/end padding surface. `p5i18n-20` adds them beside the physical
//!   `padding(Insets)` (`container.rs:248`); `geo::Insets` stays physical
//!   (RD4).
//! - The ctx-direction resolution at the ARENA placement path
//!   (`Container::__lay_out_children`, `container.rs:630-635`) — maps a
//!   logical start→LEFT origin under `Ltr` and start→RIGHT inset under
//!   `Rtl`, reading the resolved direction `p5i18n-19` threaded into
//!   `LayoutCtx::direction`. Direction-blind today.
//! - `App::set_layout_direction(window, dir)` + `openapp_geo::LayoutDirection`
//!   — the per-window base direction (`p5i18n-19` / `p5i18n-02`).
//!
//! # What it pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! A root `container().padding_start(24).child(solid_leaf)` under
//! `set_layout_direction(MAIN, Rtl)`, rendered through `HeadlessHarness`.
//! On the vertical-center scan line, classifying each pixel as INK (the
//! inner solid leaf) vs CLEAR (the window-clear showing through the
//! padding strip):
//!
//!   1. **The logical-start padding insets the RIGHT edge under Rtl.** The
//!      inner solid ink's last painted x is inset `≥ 24·scale − EPS` from
//!      the container's right edge — the start-padding strip lands on the
//!      RIGHT (the MIRROR of the LTR seam, where it lands on the left).
//!   2. **The LEFT edge is flush (≈0 left gap) under Rtl.** With no
//!      logical-end / physical-left padding the inner ink reaches x≈0 — the
//!      START strip moved to the right, not the left.
//!   3. **The inset is caused by the padding (asymmetric Δ).** A zero-
//!      `padding_start` CONTROL (same solid leaf, same Rtl direction) inks
//!      flush to the RIGHT edge: its last-ink x reaches within EPS of
//!      `pw−1`. So the right inset in the padded case is genuinely the
//!      logical-start padding resolved to the right edge under Rtl, not a
//!      phantom offset — `(right_gap_padded − right_gap_control) ≈ 24·scale`.
//!
//! None is trivially true: prong 1 fails if the start padding resolves to
//! the LEFT under Rtl (the LTR mapping, not mirrored), or is dropped; prong
//! 2 fails if it leaks onto the left edge; prong 3 fails if a right inset
//! appears with NO configured padding (the control pins the inset TO the
//! padding).
//!
//! # Band-aid-immunity / non-vacuity
//!
//! - Solid-fill containers (NO font rasterization): the observable is
//!   host-INDEPENDENT (which EDGE carries the inset), never glyph bytes.
//! - The zero-padding CONTROL renders the SAME tree under the SAME Rtl
//!   direction. A change that hardcodes "right inset" (instead of resolving
//!   the start padding against direction) would inset the control too and
//!   break prong 3 — the contrast pins that the inset is CAUSED BY the
//!   `padding_start`, not by a constant.
//! - The assertion is on the EDGE-level inset (a ≥24px structural
//!   displacement), never on sub-pixel edges, so AA / rounding can never
//!   flip it.
//!
//! # AP#18 revert-replay
//!
//! Once `p5i18n-20` greens this: reverting the start→right mapping at the
//! ARENA placement path (`container.rs:630-635`, i.e. dropping the
//! direction read from `resolved_horizontal_padding` so the start padding
//! always insets the LEFT) re-REDs prongs 1+2 (the inner ink falls back to
//! flush-RIGHT with a LEFT inset under Rtl). The witness is falsifiable
//! against the ctx-direction resolution sub-step.
//!
//! # DEDUP
//!
//! - `tests/probe_p5i18n_rtl_padding_start_insets_right_edge.rs` — the LTR
//!   MIRROR of THIS witness (physical-left padding insets the LEFT edge
//!   under Ltr). This companion is its always-RTL behavioral twin: same
//!   solid-leaf tree, same pixel readback, the opposite edge under `Rtl`
//!   via the LOGICAL `padding_start` surface.
//! - `tests/probe_p5i18n_rtl_row_reverses_flex_order_pixels.rs` — RTL flex
//!   MAIN-AXIS order (taffy `RowReverse`), not container PADDING placement.
//! - `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` — RTL TEXT
//!   base-direction at the glyph centroid, not container logical padding.
//! NO existing test pins logical-start container padding resolving to the
//! RIGHT edge under Rtl. Unique.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `phase5.0-i18n`. Its
//! does-not-compile-then-RED-then-GREEN status is the entire mechanism (RED
//! witnesses are greened by production wiring, never by editing the test —
//! see `docs/build/WORKFLOW_PLANNING_GUIDE.md`).
//!
//! # Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` — card `p5i18n-20` (logical layout
//! padding), Wave B2 (BiDi/RTL). Design inputs:
//! `docs/build/Phase5.0-i18n/DECISIONS.md` Q7;
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C6 (RD4 — logical
//! insets carrier; `Insets` stays physical).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_geo::LayoutDirection;
use openapp_widgets::spacer;

/// Window viewport (logical px). WIDE so the inner solid leaf fills most of
/// the row and the right padding strip is unambiguous. TALL enough that the
/// vertical-center scan line lands squarely inside the inner leaf.
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 200.0;

/// Logical-START padding under test. Under `Rtl` the start edge IS the
/// RIGHT edge, so the inner ink's RIGHT edge must be inset ≈ this × scale.
const PAD: f32 = 24.0;

/// Inner solid-leaf fill — opaque BLUE (B dominant). Distinct from the
/// (light) window-clear so the INK/CLEAR classification is unambiguous.
const INK: (u8, u8, u8) = (0x10, 0x10, 0xE0);

/// Per-channel tolerance for "is this pixel the inner INK?".
const COLOR_TOL: i32 = 40;

/// Sub-pixel tolerance for the measured inset (physical px). AA edges +
/// sub-pixel layout rounding move the detected boundary by at most a pixel
/// or two; far below the smallest defect signal (a dropped right inset
/// collapses it from `PAD*scale` to ≈0).
const EPS_PX: f32 = 4.0;

/// Is framebuffer pixel `px` the inner solid INK?
fn is_ink(px: [u8; 4]) -> bool {
    (px[0] as i32 - INK.0 as i32).abs() <= COLOR_TOL
        && (px[1] as i32 - INK.1 as i32).abs() <= COLOR_TOL
        && (px[2] as i32 - INK.2 as i32).abs() <= COLOR_TOL
}

/// `(first_ink_x, last_ink_x)` on physical row `y`, or `None` if the row
/// carries no INK pixel.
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
fn container_logical_start_padding_insets_right_edge_under_rtl() {
    on_main(|| {
        // ── PADDED case: a root container with LOGICAL-START padding
        //    wrapping a solid-fill leaf, under an RTL base direction. Under
        //    Rtl the logical start IS the RIGHT edge, so `padding_start(24)`
        //    must inset the inner child's RIGHT edge while the LEFT edge is
        //    flush. ─────────────────────────────────────────────────────
        let solid_leaf = openapp_widget::build_arena::paint_build(|| {
            container()
                .background(Paint::Solid(Color::rgb(INK.0, INK.1, INK.2)))
                .body(spacer())
        });
        let padded = || WidgetApp::root(container().padding_start(PAD).body(solid_leaf));
        let app = WidgetApp::new_once(padded);
        // The witnessed production subject: a per-window RTL base direction, set at
        // open (api-deref-removal).

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIN_W,
                height: WIN_H,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .window_config(
                    openapp::WindowConfig::default().layout_direction(LayoutDirection::Rtl),
                )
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
        // it rather than assume so the inset math holds if it ever changes.
        let scale = pw as f32 / WIN_W;
        let scan_y = ph / 2;
        let rgba = harness.framebuffer_rgba();

        let (first_ink, last_ink) = ink_span_on_row(&rgba, pw, scan_y).unwrap_or_else(|| {
            panic!(
                "[probe p5i18n C6 companion PRECONDITION] no inner INK on the center scan line \
                 y={scan_y}; the solid leaf must paint under Rtl. window {pw}x{ph}, scale {scale}."
            )
        });

        let expected_inset = PAD * scale;
        let right_edge = (pw - 1) as f32;
        let right_gap = right_edge - last_ink as f32;

        // ── PRONG 1: the logical-start padding insets the RIGHT edge. ────
        //
        // Under Rtl the start edge IS the right edge: the inner ink's last
        // painted x is inset ≥ PAD*scale − EPS from the container's right
        // edge. This is the MIRROR of the LTR seam's left inset.
        assert!(
            right_gap >= expected_inset - EPS_PX,
            "[probe p5i18n C6 companion — logical-start padding produced NO RIGHT inset under Rtl] \
             the inner solid leaf's last painted x ({last_ink}px) must be inset ≥ \
             PAD*scale − EPS = {lo:.1}px from the container's right edge (pw−1 = {right}px); \
             measured right gap {right_gap:.1}px.\n\
             \n\
               configured start padding : {PAD} logical px  (× scale {scale} = {expected_inset} physical px)\n\
               measured right gap        : {right_gap:.1} physical px\n\
             \n\
             A right gap ≈0 means the logical-start padding resolved to the LEFT edge under Rtl \
             (the LTR mapping, NOT mirrored) or was dropped at the ARENA placement seam \
             (`Container::__lay_out_children`, container.rs:630-635, must read `ctx.direction` and \
             map start→RIGHT under Rtl). window {pw}x{ph}.",
            lo = expected_inset - EPS_PX,
            right = pw - 1,
        );

        // ── PRONG 2: the LEFT edge is flush (≈0 left gap) under Rtl. ─────
        //
        // With no logical-end / physical-left padding the inner ink reaches
        // x≈0 — the START strip moved to the RIGHT, not the left. (The
        // MIRROR of the LTR seam's "right edge flush".)
        assert!(
            (first_ink as f32) <= EPS_PX,
            "[probe p5i18n C6 companion — left edge NOT flush under Rtl] the inner solid leaf's \
             first painted x ({first_ink}px) must reach within EPS ({EPS_PX}px) of the container's \
             LEFT edge (x=0). With the logical-start padding on the RIGHT under Rtl, the LEFT edge \
             carries no padding and the child must fill to it. A left gap ≈ PAD means the start \
             padding insets the LEFT (the LTR mapping), not the RIGHT. window {pw}x{ph}, scale {scale}.",
        );

        // ── ZERO-PADDING CONTROL — the SAME solid leaf with NO start
        //    padding, SAME Rtl direction, inks flush to the RIGHT edge.
        //    Proves the padded right-inset is caused by `padding_start`, not
        //    an unrelated inner-box offset. ─────────────────────────────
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
                .window_config(
                    openapp::WindowConfig::default().layout_direction(LayoutDirection::Rtl),
                )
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
        let (_first_ctrl, last_ink_ctrl) = ink_span_on_row(&rgba2, pw2, scan_y2).expect(
            "[probe p5i18n C6 companion CONTROL] zero-padding container must paint the solid leaf \
             to the right edge on the center scan line under Rtl",
        );

        // Control inks to the right edge: its last-ink x is within EPS of
        // pw2−1 (right gap ≈0).
        let right_gap_ctrl = (pw2 - 1) as f32 - last_ink_ctrl as f32;
        assert!(
            right_gap_ctrl <= EPS_PX,
            "[probe p5i18n C6 companion CONTROL — phantom right inset] the ZERO-padding container's \
             inner ink must reach the right edge (right gap ≤ EPS {EPS_PX}px); got right gap \
             {right_gap_ctrl:.1}px (last-ink {last_ink_ctrl}, pw−1 {right}). If a padding-sized \
             right inset appears with NO configured padding, the inset in the padded case is NOT \
             caused by `padding_start` and prong 1 is vacuous. window {pw2}x{ph2}.",
            right = pw2 - 1,
        );

        // ── PRONG 3: the right inset is ASYMMETRIC and caused by the
        //    padding. (right_gap_padded − right_gap_control) ≈ PAD*scale:
        //    the logical-start padding ACTUALLY moved the inner ink leftward
        //    from the right edge by the configured amount. ───────────────
        let inset_delta = right_gap - right_gap_ctrl;
        assert!(
            (inset_delta - expected_inset).abs() <= EPS_PX,
            "[probe p5i18n C6 companion — inset Δ ≠ padding] the RIGHT inset introduced by the \
             logical-start padding under Rtl (padded right-gap {right_gap:.1} − control right-gap \
             {right_gap_ctrl:.1} = {inset_delta:.1}px) must equal PAD*scale ({expected_inset}px) \
             within EPS ({EPS_PX}px). A Δ of 0 means the start padding had no effect on the right \
             edge (dropped or resolved to the LEFT); a doubled Δ means it was applied twice. \
             scale {scale}, scale_ctrl {scale2}.",
        );
    });
}
