//! **RED witness (at HEAD) — partial-repaint leaves the OFF-damage
//! background TRANSPARENT-BLACK on a fresh/never-fully-cleared surface,
//! which the present swizzle turns into OPAQUE BLACK.**
//!
//! # Banner: what this is and its expected color at HEAD
//!
//! - **macOS arm (`macos_present_contract_witness`)**: a RIGOROUS,
//!   band-aid-immune RED witness of the PRIMARY root cause. It drives a
//!   REAL `Runtime::paint` partial frame (theme background present) over a
//!   FRESH, zero-initialised Skia raster surface — NOT pre-cleared — then
//!   reproduces the production present contract (the `(r<<16)|(g<<8)|b`
//!   swizzle that DROPS alpha, `openapp-paint/src/skia/blit.rs:113-118`)
//!   and asserts the OFF-damage background pixels equal the OPAQUE theme
//!   background, NOT `0x000000`. **EXPECTED RED at HEAD**: under the
//!   shipping default (`partial_repaint_engaged() == true`, the gate at
//!   `openapp-paint/src/damage.rs:84-88` `unwrap_or(true)`),
//!   `Runtime::paint`'s `clear_active_clip` only clears the damage region
//!   (`runtime.rs:6108-6118`, under the clip applied at `:6058-6066`), so
//!   the off-damage region of the fresh surface stays `(0,0,0,0)` →
//!   swizzles to `0x000000` opaque black. It GREENS only when the
//!   begin-frame whole-surface clear is restored for fresh/just-reallocated
//!   surfaces (or the engaged path otherwise guarantees a full clear of an
//!   uncleared surface) — i.e. when the off-damage region carries the
//!   opaque theme bg.
//!
//! - **xplat arm (`xplat_clear_color_alpha_witness`)**: a portable
//!   characterization of the *amplifier*: the production present swizzle
//!   discards alpha, so a transparent-black surface region (the never-
//!   written fresh-surface backdrop) and an opaque-black one present
//!   IDENTICALLY (`0x000000`). This is a GREEN characterization (it pins
//!   today's swizzle behavior) — its job is to make the alpha-drop visible
//!   as a documented, asserted contract so the macOS arm's diagnosis is
//!   not folklore. It is NOT the bug witness; it cannot go RED on a fix to
//!   the clear path (the swizzle is unchanged by that fix).
//!
//! # Why this is NOT a duplicate of
//! `damage_default_path_no_flicker_inprocess.rs`
//!
//! That sibling test (and `damage_temporal_frame_equality_inprocess.rs`)
//! pre-clear their surface to WHITE via
//! `surface.canvas().clear(0xFF_FF_FF_FF)` BEFORE driving any frame. That
//! manual pre-clear is exactly the blind spot that masks this bug: it
//! fully whitens every pixel, so the off-damage region reads back as the
//! manual clear color and never as the never-written `(0,0,0,0)`. This
//! witness deliberately drives the observed partial frame over a surface
//! that has NOT been hand-cleared — the production fresh-surface state
//! (`surfaces::raster` is zero-initialised; a Resized realloc or the first
//! frame produces exactly this) — so the runtime's own clear is the ONLY
//! thing that can establish the backdrop. Under partial-repaint that clear
//! is restricted to the damage clip → the off-damage backdrop is left
//! `(0,0,0,0)`. This is the runtime-level bridge between the damage-set /
//! multi-clip / clear-under-clip logic and the present contract the
//! in-process flicker tests skip.
//!
//! # The reproduction (PRIMARY root cause, brief mechanism (2))
//!
//! 1. Build a runtime with an OPAQUE theme background + a small,
//!    signal-driven leaf inside a LARGE viewport (so a single-leaf damage
//!    set is far under the 80% full-repaint threshold).
//! 2. **Warm-up frame** into a THROWAWAY surface: registers the leaf's
//!    PaintOnly edge and clears every widget's dirty bits, so the next
//!    frame's damage set is sub-full (exactly the leaf).
//! 3. **Dirty exactly one leaf** via the canonical signal-write path
//!    (`signal.set` + `flush_signals`) — the only honest way to flip a
//!    single widget's `paint_dirty` from an integration test
//!    (`arena().dirty_bits_for(id)` returns a CLONE per
//!    `arena.rs:1300-1315`, so manual bit-flips don't reach the live
//!    sidecar).
//! 4. **Observed partial frame** into a FRESH, NEVER-pre-cleared
//!    `surfaces::raster` surface — the production fresh/just-reallocated
//!    surface state.
//! 5. Read the presented buffer back through the production swizzle and
//!    assert the OFF-damage background is the OPAQUE theme bg.
//!
//! # Honestly-documented remaining gate (NO faked repro)
//!
//! The genuinely NOT-headless-testable layer — and what this file does NOT
//! claim to cover — is the actual on-screen VISUAL black: softbuffer's
//! macOS CoreGraphics CALayer presents the `0x00RRGGBB` u32 buffer as XRGB
//! (top byte ignored / treated opaque), so the presented `0x000000`
//! renders as opaque black on a live window. That, plus the SECONDARY
//! amplifier (`begin_frame_into`'s present closure at `painter.rs:941-946`
//! SKIPS `buffer.copy_from_slice` when `buffer.len() != src.len()` on a
//! size/scale-factor mismatch frame, presenting softbuffer's freshly-zeroed
//! buffer as whole-window black), require a real GPU/window session. The
//! standing integration gate for that is the `#[ignore]`'d release-binary
//! e2e `tests/seam_temporal_first_frame_matches_steady_state.rs` — which
//! must be UPGRADED to read the PRESENTED softbuffer buffer (not the
//! `OPENAPP_DUMP_FRAME` `image_snapshot()`, which reads the PRE-present
//! surface and therefore never observes the alpha-drop). This file does
//! NOT reproduce that visual black; it pins the surface-state + present-
//! contract MECHANISM that causes it.
#![deny(unsafe_code)]

// ═════════════════════════════════════════════════════════════════════
// macOS PRESENT-CONTRACT WITNESS (real Skia readback + production swizzle)
// ═════════════════════════════════════════════════════════════════════
//
// The strong witness reads REAL Skia pixels off a fresh raster surface and
// runs the documented production swizzle by hand (the swizzle itself,
// `surface_to_u32_slice`, is `pub(crate)` to openapp-paint and not
// reachable from this integration crate — but its contract is fixed and
// documented at `blit.rs:30-40,113-118`, so reproducing `(r<<16)|(g<<8)|b`
// over an RGBA8888 readback is a faithful stand-in). macOS-gated like the
// sibling pixel-witness tests (`read_pixels` round-trip is the canonical
// macОС path in this workspace).
#[cfg(target_os = "macos")]
mod macos_present_contract_witness {
    use std::num::NonZeroU64;
    use std::sync::Mutex;

    use openapp_geo::{Size, WidgetId};
    use openapp_paint::{Color, Paint};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalScope};
    use openapp_style::{ComputedStyle, Dimension};
    use openapp_widget::{
        LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
        TaffyStyleContribution, Widget, WidgetArena,
    };

    // ── Env-var critical-section lock (file-local) ────────────────────
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    // ── Singleton main-thread worker (signal thread-affinity) ─────────

    use openapp_test_worker::on_main;

    // ── Fixtures ──────────────────────────────────────────────────────
    //
    // A leaf that paints a SOLID color signal across its bounds. Reading
    // the color in paint() registers a PaintOnly edge, so a `set` both
    // (a) dirties THIS leaf and (b) changes the pixels it paints. This is
    // the canonical "dirty exactly one widget" mechanism — the same one
    // `damage_default_path_no_flicker_inprocess.rs` uses.
    struct ColorLeaf {
        color: Signal<Color>,
        size: Size,
    }
    impl ColorLeaf {
        fn new(color: Color, w: f32, h: f32) -> Self {
            Self {
                color: Signal::new(color),
                size: Size {
                    width: w,
                    height: h,
                },
            }
        }
    }
    impl Renderable for ColorLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            let c = self.color.get();
            ctx.painter.fill_rect(bounds, &Paint::Solid(c));
        }
    }
    impl Widget for ColorLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(self.size))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "ColorLeaf"
        }
    }

    /// Root that places its single child at an EXPLICIT rect via the
    /// `structural_placement` post-solve hook (P4.15.14-a2 — the ADR
    /// §(e) successor to the retired `__lay_out_children` Vec). Carries a
    /// fixed Px/Px Style so the ancestor dirty-cascade stops here (the
    /// signal-write dirties ONLY the leaf, not the root).
    struct Root {
        sizing: LayoutStyle,
        child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
        inline: Vec<Box<dyn Widget>>,
        ids: Vec<WidgetId>,
    }
    impl Root {
        fn new(
            children: Vec<Box<dyn Widget>>,
            rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
        ) -> Self {
            Self {
                sizing: LayoutStyle::default()
                    .with_width(Dimension::Px(VIEWPORT.width))
                    .with_height(Dimension::Px(VIEWPORT.height)),
                child_rects: rects,
                inline: children,
                ids: Vec::new(),
            }
        }
    }
    impl Renderable for Root {
        // The root paints NOTHING itself. The window backdrop is the
        // runtime's theme clear (clear_active_clip), exactly as in
        // production — that is the surface the bug fails to fill.
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Root {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "Root"
        }
        fn layout_style(&self) -> LayoutStyle {
            self.sizing
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.ids.iter().copied());
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            let drained = std::mem::take(&mut self.inline);
            self.ids.reserve(drained.len());
            for child in drained {
                let (id, _h) = arena.insert_dyn(child);
                self.ids.push(id);
            }
        }
        fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
            Some(TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Auto,
                Vec::new(),
            ))
        }
        fn structural_placement(
            &self,
            _direction: openapp_geo::LayoutDirection,
            _cascade: &openapp_style::ComputedStyle,
            _own_solved_size: Size,
            _solved_children: &[openapp_widget::SolvedChild],
        ) -> Option<StructuralPlacement> {
            Some(StructuralPlacement::new(
                self.ids
                    .iter()
                    .zip(self.child_rects.iter())
                    .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                    .collect(),
            ))
        }
    }

    // LARGE viewport so a single small leaf's damage set is far under the
    // 80% FULL_REPAINT_THRESHOLD (damage.rs:72) → the engaged partial path
    // applies a sub-full multi-clip and the clear is restricted to it.
    const VIEWPORT: Size = Size {
        width: 400.0,
        height: 300.0,
    };
    const W: i32 = 400;
    const H: i32 = 300;

    // A small leaf in the top-left. 40×40 = 1600 px vs 400×300 = 120000 px
    // window → ~1.3% → nowhere near the 80% full-repaint fall-through.
    const LEAF_RECT: (f32, f32, f32, f32) = (10.0, 10.0, 40.0, 40.0);
    const LEAF_COLOR_1: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
    const LEAF_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

    // OPAQUE, distinctive theme background — chosen so it can NEVER be
    // confused with `0x000000` (opaque black) and so a fix that fills the
    // backdrop with it is unambiguously observable. (Light/dark theme
    // backdrops `#F5F5F7` / `#1E1E1E` are both opaque too, but a custom
    // value makes the assertion self-documenting.)
    const THEME_BG: Color = Color::rgba(0x9A, 0xC7, 0x6E, 0xFF);

    // An OFF-damage background probe — well clear of the leaf rect, in the
    // bottom-right quadrant the single-leaf damage clip cannot reach.
    const BG_PROBE: (u32, u32) = (320, 230);

    /// Read a full RGBA8888-premul snapshot from a `for_test` SkiaPainter
    /// by draining it back to the surface, reading pixels, and returning
    /// the raw bytes. (Consumes the painter — the observed frame needs no
    /// further drawing.)
    fn snapshot(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
        let mut surface =
            openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
        let row_bytes = (W as usize) * 4;
        let mut rgba = vec![0u8; (H as usize) * row_bytes];
        let info = skia_safe::ImageInfo::new(
            (W, H),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
        assert!(ok, "read_pixels failed");
        rgba
    }

    /// The RGBA8888 bytes `[R, G, B, A]` at `(x, y)`.
    fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
        let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    }

    /// Reproduce the PRODUCTION present swizzle (`blit.rs:113-118`):
    /// canonical RGBA8 `[R, G, B, A]` → softbuffer `0x00RRGGBB`. ALPHA IS
    /// DROPPED. This is the exact transform a real frame undergoes before
    /// CoreGraphics presents it; it is what turns a transparent-black
    /// surface pixel into the u32 `0x000000`.
    fn present_swizzle(p: [u8; 4]) -> u32 {
        let r = p[0] as u32;
        let g = p[1] as u32;
        let b = p[2] as u32;
        (r << 16) | (g << 8) | b
    }

    /// The expected presented u32 of the opaque theme bg.
    fn expected_bg_u32() -> u32 {
        present_swizzle([THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), THEME_BG.a()])
    }

    /// Build a fresh, zero-initialised Skia raster surface wrapped in a
    /// `for_test` painter. **Deliberately NOT cleared** — this is the
    /// production fresh/just-reallocated surface state (`surfaces::raster`
    /// zero-inits to `(0,0,0,0)`). The sibling flicker tests pre-clear to
    /// white here; we do NOT, because the runtime's own theme clear is the
    /// only thing that should establish the backdrop.
    fn fresh_uncleared_painter() -> openapp_paint::SkiaPainter<'static> {
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        // NO surface.canvas().clear(...) here — that is the whole point.
        openapp_paint::test_support::build_test_painter(surface)
    }

    /// Build the runtime with the opaque theme background + one signal-
    /// driven leaf. Returns `(runtime, leaf_color_signal)`.
    fn build() -> (Runtime, Signal<Color>) {
        let leaf = ColorLeaf::new(LEAF_COLOR_1, LEAF_RECT.2, LEAF_RECT.3);
        let leaf_signal = leaf.color.clone();
        let rects = vec![openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            LEAF_RECT.0,
            LEAF_RECT.1,
            LEAF_RECT.2,
            LEAF_RECT.3,
        )];

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        // Per-window theme with an OPAQUE solid background. `Runtime::paint`
        // sources `clear_active_clip`'s color from `theme.background`
        // (runtime.rs:6108-6118).
        let theme = openapp_style::cascade(
            &ComputedStyle::root_default(),
            &openapp_style::Style::default().with_background(THEME_BG),
        );
        runtime.set_theme(theme);

        let root = Root::new(vec![Box::new(leaf)], rects);
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        (runtime, leaf_signal)
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-fresh-surface-off-damage-background-opaque-after-partial-frame (macOS real-pixel + production swizzle: a partial frame over a never-cleared surface must leave the OFF-damage backdrop the OPAQUE theme bg, not 0x000000 opaque black)
    #[test]
    #[allow(unsafe_code)]
    fn off_damage_background_is_opaque_theme_bg_after_partial_frame_on_fresh_surface() {
        on_main(|| {
            // Hold the env lock across the whole remove→drive→restore
            // window; capture + restore the prior value (NOT a blind unset
            // — UNSET is the engaged default we want, but a sibling test in
            // this binary may have set the var, so we restore precisely).
            let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
            // REMOVE so the shipping opt-out DEFAULT (engaged) is in effect.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe {
                openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
            };

            let result = std::panic::catch_unwind(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let (mut runtime, leaf_signal) = build();

                    // ── Warm-up frame into a THROWAWAY surface. ──
                    // Registers the leaf's PaintOnly edge + clears every
                    // widget's dirty bits, so the NEXT frame's damage set
                    // is sub-full (exactly the leaf). The throwaway surface
                    // is dropped — only the runtime's dirty-bit state
                    // carries forward.
                    {
                        let mut warmup = fresh_uncleared_painter();
                        runtime.layout(VIEWPORT);
                        runtime.paint(&mut warmup);
                        // (warmup painter dropped here)
                    }

                    // ── Dirty EXACTLY one leaf via the signal-write path. ──
                    leaf_signal.set(LEAF_COLOR_2);
                    let _ = runtime.flush_signals();

                    // ── Observed PARTIAL frame into a FRESH, never-cleared
                    //    surface (the production fresh/Resized-realloc
                    //    state). The runtime's theme clear is the ONLY thing
                    //    that can fill the backdrop now.
                    let mut painter = fresh_uncleared_painter();
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    let frame = snapshot(painter);

                    // ── Non-vacuity 1: the dirtied leaf repainted its new
                    //    color (the damage region IS being painted — proves
                    //    the frame ran and the partial path is live, not a
                    //    no-op).
                    let leaf_px = px(&frame, 25, 25); // inside LEAF_RECT
                    assert!(
                        leaf_px[0].abs_diff(LEAF_COLOR_2.r()) <= 3
                            && leaf_px[1].abs_diff(LEAF_COLOR_2.g()) <= 3
                            && leaf_px[2].abs_diff(LEAF_COLOR_2.b()) <= 3,
                        "fixture/vacuity: the dirtied leaf must paint its NEW color inside the \
                         damage region (proves the partial frame actually ran); got RGBA {:?}",
                        leaf_px
                    );

                    // ── Non-vacuity 2: THEME_BG is not black, so the
                    //    assertion below is a real discriminator.
                    assert_ne!(
                        expected_bg_u32(),
                        0x000000,
                        "fixture invariant: THEME_BG must not swizzle to opaque black, else the \
                         witness could not distinguish the bug"
                    );

                    // ── THE WITNESS: the OFF-damage background, AFTER the
                    //    production present swizzle, must be the OPAQUE
                    //    theme bg — NOT 0x000000 (opaque black).
                    //
                    // At HEAD (partial_repaint_engaged()==true) the
                    // off-damage backdrop of this never-cleared surface was
                    // left (0,0,0,0): clear_active_clip only cleared the
                    // single-leaf damage region (runtime.rs:6108-6118 under
                    // the clip at :6058-6066). read_pixels returns [0,0,0,0]
                    // and the present swizzle drops alpha → 0x000000. RED.
                    let bg_rgba = px(&frame, BG_PROBE.0, BG_PROBE.1);
                    let presented = present_swizzle(bg_rgba);

                    if presented != expected_bg_u32() {
                        panic!(
                            "PARTIAL-REPAINT BACKDROP BUG: the OFF-damage background at \
                             {:?} presented as 0x{presented:06X} (raw surface RGBA {:?}), but the \
                             OPAQUE theme bg is 0x{:06X} (RGBA [{},{},{},{}]). \
                             \n\nUnder the shipping default (partial_repaint_engaged()==true), \
                             Runtime::paint's clear_active_clip (runtime.rs:6108-6118) runs UNDER \
                             the single-leaf damage clip (:6058-6066), so on a fresh / just- \
                             reallocated surface (surfaces::raster zero-inits to (0,0,0,0)) the \
                             off-damage region is never filled — it stays transparent black. The \
                             production present swizzle (blit.rs:113-118) DROPS alpha, so \
                             (0,0,0,0) becomes the u32 0x000000 = OPAQUE BLACK, which softbuffer's \
                             XRGB CoreGraphics present shows as a black window backdrop. The fix \
                             must guarantee a fresh/uncleared surface's off-damage region carries \
                             the opaque theme background (e.g. restore the whole-surface clear in \
                             begin_frame_into for the fresh-surface / non-full-repaint case).",
                            BG_PROBE,
                            bg_rgba,
                            expected_bg_u32(),
                            THEME_BG.r(),
                            THEME_BG.g(),
                            THEME_BG.b(),
                            THEME_BG.a(),
                        );
                    }

                    // Secondary explicit check: the RAW surface alpha at the
                    // off-damage probe must be opaque (0xFF). A transparent
                    // (alpha 0) backdrop is the upstream defect even before
                    // the alpha-drop swizzle; pinning it makes the diagnosis
                    // unambiguous (transparent-black surface, not a wrong
                    // opaque color).
                    assert_eq!(
                        bg_rgba[3], 0xFF,
                        "the OFF-damage backdrop surface pixel must be OPAQUE (alpha 0xFF) — got \
                         alpha 0x{:02X} at {:?}. A transparent (alpha 0) backdrop is the \
                         fresh-surface-never-cleared defect; combined with the alpha-dropping \
                         present swizzle it renders as opaque black on screen.",
                        bg_rgba[3], BG_PROBE
                    );
                });
            });

            // Restore the prior env BEFORE re-raising any panic.
            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe {
                    openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", v)
                },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe {
                    openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
                },
            }
            if let Err(p) = result {
                std::panic::resume_unwind(p);
            }
        });
    }
}

// ═════════════════════════════════════════════════════════════════════
// XPLAT ALPHA-DROP CHARACTERIZATION (portable; GREEN by design)
// ═════════════════════════════════════════════════════════════════════
//
// Portable proof of the AMPLIFIER half of the root cause: the production
// present swizzle (`blit.rs:113-118`, `(r<<16)|(g<<8)|b`) DROPS alpha, so a
// transparent-black surface pixel `(0,0,0,0)` and an opaque-black pixel
// `(0,0,0,255)` present IDENTICALLY as `0x000000`. This is the reason the
// macOS arm's off-damage `(0,0,0,0)` renders as OPAQUE black on screen.
//
// This arm is a GREEN characterization (it documents today's swizzle as an
// asserted contract, not folklore). It is NOT the bug witness: a fix to the
// clear path does not touch the swizzle, so this stays green across the fix.
// Keeping the swizzle's behavior pinned here means a future change that (for
// instance) started honoring alpha would surface as a deliberate review of
// THIS contract.
#[cfg(test)]
mod xplat_clear_color_alpha_witness {
    /// The exact production swizzle from `blit.rs:113-118`.
    fn present_swizzle(p: [u8; 4]) -> u32 {
        let r = p[0] as u32;
        let g = p[1] as u32;
        let b = p[2] as u32;
        (r << 16) | (g << 8) | b
    }

    #[test]
    fn present_swizzle_collapses_transparent_black_and_opaque_black_to_0x000000() {
        let transparent_black = present_swizzle([0, 0, 0, 0]);
        let opaque_black = present_swizzle([0, 0, 0, 0xFF]);

        // The alpha-drop: both present identically as opaque black.
        assert_eq!(
            transparent_black, 0x000000,
            "a transparent-black surface pixel (0,0,0,0) must present as 0x000000 under the \
             alpha-dropping swizzle"
        );
        assert_eq!(
            opaque_black, 0x000000,
            "an opaque-black surface pixel (0,0,0,255) must present as 0x000000 too"
        );
        assert_eq!(
            transparent_black, opaque_black,
            "ALPHA-DROP AMPLIFIER: the present swizzle cannot distinguish a NEVER-WRITTEN \
             transparent-black backdrop from a deliberately-opaque-black one — both become \
             0x000000. This is why a fresh-surface off-damage region (left (0,0,0,0) by a \
             partial-repaint frame) renders as opaque black on a live softbuffer/CoreGraphics \
             window."
        );

        // Contrast: an opaque non-black backdrop survives the swizzle (its
        // RGB is preserved). This proves the swizzle isn't trivially
        // collapsing everything — only alpha is lost.
        let opaque_bg = present_swizzle([0x9A, 0xC7, 0x6E, 0xFF]);
        assert_eq!(
            opaque_bg, 0x9A_C7_6E,
            "an opaque non-black backdrop must survive the swizzle with its RGB intact"
        );
        assert_ne!(
            opaque_bg, transparent_black,
            "a real opaque backdrop and the never-written transparent-black backdrop must present \
             DIFFERENTLY — the bug is precisely that partial-repaint leaves the latter where the \
             former should be"
        );
    }
}
