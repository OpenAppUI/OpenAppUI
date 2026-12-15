//! **CI net for the partial-repaint "flicker class" on the SHIPPING
//! DEFAULT path — in-process replacement for the `#[ignore]`'d
//! release-binary e2e `seam_temporal_first_frame_matches_steady_state`.**
//!
//! Partial repaint is now opt-OUT (default-ON): with the env var
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` UNSET, the shared gate
//! [`openapp_paint::partial_repaint_engaged`] returns `true` and BOTH
//! production gate sites engage (the painter's whole-canvas-clear
//! suppression + `Runtime::paint`'s multi-clip + per-widget `skip_self`).
//!
//! # The flicker class this catches
//!
//! The flicker we hit blanked OFF-damage pixels on a DYNAMIC frame (a
//! frame where exactly one widget went dirty and was repainted). The
//! exact failure: under the default, a regression whole-canvas-clears the
//! persistent surface, so a clean widget OUTSIDE the damage rect loses
//! the prior frame's content (it blanks) instead of persisting — visible
//! as a one-frame flash.
//!
//! # The coverage gap this closes
//!
//! No automated test drove the DEFAULT (env-unset) path's cross-frame
//! OFF-damage persistence on a DYNAMIC (dirty-then-repaint) frame:
//!  - `damage_temporal_frame_equality_inprocess.rs` only covers IDLE
//!    frames (no state change), so it cannot witness off-damage
//!    persistence while a sibling repaints.
//!  - `partial_repaint_skip_path_seam.rs` Arm B covers the engaged path
//!    only via an EXPLICIT `=1`, never the default (env-unset) opt-out.
//!  - the release-binary e2e that WOULD catch this
//!    (`tests/seam_temporal_first_frame_matches_steady_state.rs`) is
//!    `#[ignore]`'d (GUI-harness gap, not headless-fixable) — this
//!    in-process test is its replacement, NOT a touch of that file.
//!
//! # What this drives
//!
//! Production `Runtime::paint` over a PERSISTENT Skia surface across a
//! DYNAMIC change at the DEFAULT env (var REMOVED so the opt-out default
//! engages). A tree with two fixed leaves at known disjoint rects: a
//! "near" leaf driven by a `Signal<Color>` and a "far" clean leaf.
//!  - Frame 1: layout + paint (both leaves drawn).
//!  - Frame 2: change ONLY the near leaf's color, then layout + paint.
//!
//! # Assertions
//!
//! - **macOS** (real `read_pixels`): the FAR (off-damage, untouched)
//!   leaf's pixels are BYTE-IDENTICAL between frame 1 and frame 2
//!   (persisted, NOT blanked) — this is the flicker catch — AND the NEAR
//!   leaf's region reflects the new color (the damage region repainted).
//!   A regression that whole-canvas-clears under the default blanks the
//!   far leaf → its bytes differ → RED.
//! - **cross-platform** (`MockPainter`'s damage-clip channel): at the
//!   default env, `clip_to_damage_rects` fired (engaged) AND the
//!   far/off-damage leaf's `paint()` body was skipped (`skip_self`).
//!
//! # Env-var hygiene
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and `cargo
//! test`/nextest run test fns of one binary as concurrent threads. The
//! remove/restore is guarded by a file-local `static Mutex<()>` held for
//! the whole remove→drive→restore window (capture+restore the prior
//! value, restore to the captured value — NOT a blind unset, since unset
//! is the engaged default and a sibling test in this binary may have set
//! the var). The body runs through a singleton-worker `on_main` for
//! signal-runtime thread affinity.
#![deny(unsafe_code)]

#[cfg(target_os = "macos")]
mod macos_pixel_witness {
    use std::num::NonZeroU64;
    use std::sync::Mutex;

    use openapp_geo::{Size, WidgetId};
    use openapp_paint::{Color, Paint};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalScope};
    use openapp_style::Dimension;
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
    // the color in paint() registers a PaintOnly edge, so a write both
    // (a) dirties the leaf and (b) changes the pixels it paints.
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

    /// Root that places its two children at EXPLICIT, disjoint screen
    /// rects via the `structural_placement` post-solve hook
    /// (P4.15.14-a2 — the ADR §(e) successor to the retired
    /// `__lay_out_children` placement Vec).
    /// Carries a fixed Px/Px LayoutStyle so the ancestor dirty-cascade stops
    /// here (`ancestor_intrinsic_dep_check`).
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
            // P4.15.14-a2 — enroll in the post-solve structural-placement pass
            // (ADR §(e)/ruling #8: the driver-independent successor to the
            // retired `__lay_out_children` placement Vec). Children EMPTY —
            // the placement is supplied post-solve by `structural_placement`.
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
            // The SAME explicit, disjoint parent-local rects the retired
            // `__lay_out_children` override returned, re-stamped post-solve by
            // the connected structural-placement pass. The zip keeps each rect
            // paired with ITS child id; a placement whose id is no longer live
            // (post-removal) is skipped by the pass, so dead ids contribute
            // nothing — the same live-only contract the old override kept.
            Some(StructuralPlacement::new(
                self.ids
                    .iter()
                    .zip(self.child_rects.iter())
                    .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                    .collect(),
            ))
        }
    }

    const VIEWPORT: Size = Size {
        width: 400.0,
        height: 200.0,
    };
    const W: i32 = 400;
    const H: i32 = 200;

    // The NEAR leaf is dirtied (recolored); the FAR leaf stays clean.
    const NEAR_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
    const NEAR_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);
    const FAR_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

    /// Read a full RGBA snapshot from a SkiaPainter surface by draining,
    /// reading, and rebuilding the painter over the SAME surface (NOT
    /// cleared) so cross-frame persistence holds.
    fn snapshot_and_keep(
        painter: openapp_paint::SkiaPainter<'static>,
    ) -> (Vec<u8>, openapp_paint::SkiaPainter<'static>) {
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
        let painter = openapp_paint::test_support::build_test_painter(surface);
        (rgba, painter)
    }

    fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
        let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    }

    fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
        a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
    }

    // The FAR leaf occupies an explicit disjoint rect. We compare EVERY
    // byte of that rect across the two frames (byte-identical persistence)
    // — not just a probe pixel — so a partial blank inside it still fails.
    const FAR_RECT: (u32, u32, u32, u32) = (280, 60, 80, 80); // x, y, w, h

    /// Slice out the FAR leaf's rect from a full-frame RGBA buffer into a
    /// tightly-packed `w*h*4` byte vector for an exact cross-frame compare.
    fn far_rect_bytes(rgba: &[u8]) -> Vec<u8> {
        let (rx, ry, rw, rh) = FAR_RECT;
        let mut out = Vec::with_capacity((rw * rh * 4) as usize);
        for y in ry..ry + rh {
            for x in rx..rx + rw {
                out.extend_from_slice(&px(rgba, x, y));
            }
        }
        out
    }

    const NEAR_PROBE: (u32, u32) = (40, 90);
    const FAR_PROBE: (u32, u32) = (300, 90);

    /// Build the runtime + two leaves. Returns `(runtime, near_color_sig)`.
    /// NEAR leaf at the LEFT, FAR leaf at the RIGHT, disjoint, so a dirtied
    /// NEAR leaves FAR outside the damage rect.
    fn build() -> (Runtime, Signal<Color>) {
        let leaf_near = ColorLeaf::new(NEAR_COLOR, 80.0, 80.0);
        let near_signal = leaf_near.color.clone();
        let leaf_far = ColorLeaf::new(FAR_COLOR, 80.0, 80.0);
        let rects = vec![
            openapp_geo::space::Rect::new(20.0, 60.0, 80.0, 80.0),
            openapp_geo::space::Rect::new(
                FAR_RECT.0 as f32,
                FAR_RECT.1 as f32,
                FAR_RECT.2 as f32,
                FAR_RECT.3 as f32,
            ),
        ];

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let root = Root::new(vec![Box::new(leaf_near), Box::new(leaf_far)], rects);
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        (runtime, near_signal)
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-DEFAULT-path-no-flicker-dynamic-frame (macOS real-pixel: far/off-damage leaf byte-identical cross-frame; near leaf repaints — the flicker catch)
    #[test]
    #[allow(unsafe_code)]
    fn default_path_off_damage_leaf_persists_across_dynamic_frame() {
        on_main(|| {
            // Hold the env lock across the whole remove→drive→restore
            // window; capture + restore the prior value (NOT a blind unset
            // — unset IS the engaged default, so restore must put back
            // whatever a sibling test set).
            let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
            // REMOVE so the opt-out DEFAULT engages.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe {
                openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
            };

            let result = std::panic::catch_unwind(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let (mut runtime, near_signal) = build();

                    // Persistent surface (NOT cleared between frames) so
                    // we observe whether the far leaf persists vs blanks.
                    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                    let mut surface =
                        skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                    surface
                        .canvas()
                        .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
                    let mut painter = openapp_paint::test_support::build_test_painter(surface);

                    // ── Frame 1: layout + paint (both leaves drawn). ──
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    let (f1, p) = snapshot_and_keep(painter);
                    painter = p;

                    // Non-vacuity: both leaves painted their colors.
                    assert!(
                        rgb_within(
                            px(&f1, NEAR_PROBE.0, NEAR_PROBE.1),
                            [NEAR_COLOR.r(), NEAR_COLOR.g(), NEAR_COLOR.b(), 0xFF],
                            3
                        ),
                        "frame1: near leaf must paint its color; got {:?}",
                        px(&f1, NEAR_PROBE.0, NEAR_PROBE.1)
                    );
                    assert!(
                        rgb_within(
                            px(&f1, FAR_PROBE.0, FAR_PROBE.1),
                            [FAR_COLOR.r(), FAR_COLOR.g(), FAR_COLOR.b(), 0xFF],
                            3
                        ),
                        "frame1: far leaf must paint its color; got {:?}",
                        px(&f1, FAR_PROBE.0, FAR_PROBE.1)
                    );
                    let far_f1 = far_rect_bytes(&f1);

                    // ── Frame 2: change ONLY the near leaf, then repaint. ──
                    near_signal.set(NEAR_COLOR_2);
                    let _ = runtime.flush_signals();
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    let (f2, _p) = snapshot_and_keep(painter);

                    // Assertion 1 (damage repainted): the NEAR leaf's
                    // region reflects the new color — the damage region
                    // did repaint.
                    assert!(
                        rgb_within(
                            px(&f2, NEAR_PROBE.0, NEAR_PROBE.1),
                            [NEAR_COLOR_2.r(), NEAR_COLOR_2.g(), NEAR_COLOR_2.b(), 0xFF],
                            3
                        ),
                        "frame2: the dirtied near leaf must show the NEW color (damage repainted); \
                         got {:?}",
                        px(&f2, NEAR_PROBE.0, NEAR_PROBE.1)
                    );

                    // Assertion 2 (THE FLICKER CATCH): the FAR (off-damage,
                    // untouched) leaf's pixels are BYTE-IDENTICAL between
                    // frame 1 and frame 2 — persisted, NOT blanked. A
                    // regression that whole-canvas-clears under the default
                    // (the exact flicker we hit) blanks the far leaf → its
                    // bytes differ here → RED.
                    let far_f2 = far_rect_bytes(&f2);
                    if far_f1 != far_f2 {
                        // Locate the first differing pixel for diagnostics.
                        let mut diag = String::from("(no byte diff located?)");
                        for i in 0..far_f1.len() {
                            if far_f1[i] != far_f2[i] {
                                let pixel = i / 4;
                                let lx = (pixel as u32) % FAR_RECT.2 + FAR_RECT.0;
                                let ly = (pixel as u32) / FAR_RECT.2 + FAR_RECT.1;
                                diag = format!(
                                    "first diff at far-rect pixel ({lx},{ly}): \
                                     frame1={:?} frame2={:?}",
                                    px(&f1, lx, ly),
                                    px(&f2, lx, ly)
                                );
                                break;
                            }
                        }
                        panic!(
                            "FLICKER DETECTED on the SHIPPING DEFAULT path: the FAR (off-damage) \
                             leaf was NOT byte-identical across a dynamic frame — it blanked / \
                             changed when only the NEAR leaf was dirtied. {diag}. This is the \
                             partial-repaint flicker class: under the default (env-unset, \
                             partial_repaint_engaged()==true) a clean off-damage widget must \
                             retain the prior frame's pixels (cross-frame persistence on the \
                             persistent surface). A whole-canvas-clear regression under the \
                             default reproduces the exact flash we hit."
                        );
                    }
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
// XPLAT WITNESS — non-macOS DEFAULT-path assertion (recording Painter).
// ═════════════════════════════════════════════════════════════════════
//
// The macOS witness reads REAL Skia pixels to prove the far leaf persists
// byte-for-byte across the dynamic frame. That is the STRONG witness but
// macOS-only. Off-macOS, this module asserts the SAME engaged behavior
// structurally at the DEFAULT env: the runtime applies `clip_to_damage_rects`
// (engaged) AND the off-damage leaf's `paint()` body is suppressed by
// `skip_self` (its fill tag is absent) while the dirtied leaf's tag is
// present, read from `MockPainter`'s `damage_clips` side channel and its
// `fill_rect` colours.
//
// This mirrors the recording-Painter approach in
// `partial_repaint_skip_path_seam.rs`'s xplat witness — but at the DEFAULT
// (env REMOVED) instead of an explicit `=1`, so it covers the shipping path.

// Windows-port Wave 0 (build-03): this arm was `#[cfg(not(target_os = "macos"))]`
// and had NEVER compiled anywhere (missing `Stroke` import, a moved `Signal`) —
// feature-gated test rot invisible to the macOS gates. It is now unconditional:
// the recording-`Painter` witness is platform-neutral, so it runs on macOS too
// and the Windows cross-check keeps it compiling.
mod xplat_recording_witness {
    use std::num::NonZeroU64;
    use std::sync::Mutex;
    use std::sync::OnceLock;

    use openapp_geo::{Size, WidgetId};
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::{Color, Paint};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalRuntime, SignalScope};
    use openapp_widget::{
        PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
        TaffyStyleContribution, Widget, WidgetArena,
    };

    const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

    // ── Singleton worker (signal thread-affinity) ─────────────────────

    use openapp_test_worker::on_main;

    // File-local env-var serialization lock (de-flake). Held across the
    // whole remove→paint→restore critical section.
    fn env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    // Per-leaf paint tags. Each leaf fills its bounds with a uniquely-
    // colored solid paint; the recorder records the fill color so the
    // witness can tell which leaves' `paint()` bodies ran.
    const NEAR_TAG: Color = Color::rgba(0xAA, 0x00, 0x00, 0xFF);
    const FAR_TAG: Color = Color::rgba(0x00, 0x00, 0xBB, 0xFF);

    /// The read helpers over MockPainter's damage-clip side channels (U5-13).
    trait ClipReads {
        fn any_clip_intersects(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool;
        fn tag_present(&self, tag: Color) -> bool;
    }
    impl ClipReads for MockPainter {
        // Identity-only fixture: native clips versus the independent committed allocation.
        fn any_clip_intersects(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool {
            self.damage_rects().iter().any(|c| {
                if c.size.width <= 0.0
                    || c.size.height <= 0.0
                    || r.size.width <= 0.0
                    || r.size.height <= 0.0
                {
                    return false;
                }
                let ax0 = c.origin.x;
                let ay0 = c.origin.y;
                let ax1 = ax0 + c.size.width;
                let ay1 = ay0 + c.size.height;
                let bx0 = r.origin.x;
                let by0 = r.origin.y;
                let bx1 = bx0 + r.size.width;
                let by1 = by0 + r.size.height;
                ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
            })
        }
        fn tag_present(&self, tag: Color) -> bool {
            self.fill_rect_colors().contains(&tag)
        }
    }
    // ── Fixture widgets ────────────────────────────────────────────────

    /// The NEAR (dirty) leaf. Reads `color` in `paint()` ONLY (PaintOnly
    /// edge) so a later `color.set()` flips paint_dirty on THIS leaf only.
    /// Emits the [`NEAR_TAG`] fill.
    struct NearLeaf {
        color: Signal<u32>,
    }
    impl Renderable for NearLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            let _ = self.color.get();
            ctx.painter.fill_rect(bounds, &Paint::Solid(NEAR_TAG));
        }
    }
    impl Widget for NearLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 40.0,
                height: 40.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "NearLeaf"
        }
    }

    /// The FAR (off-damage) leaf. No signal subscription; never becomes
    /// paint-dirty after the first frame. Emits the [`FAR_TAG`] fill.
    /// Placed at disjoint bounds OUTSIDE the near leaf's damage region.
    struct FarLeaf;
    impl Renderable for FarLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            ctx.painter.fill_rect(bounds, &Paint::Solid(FAR_TAG));
        }
    }
    impl Widget for FarLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 40.0,
                height: 40.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "FarLeaf"
        }
    }

    const NEAR_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 40.0,
                height: 40.0,
            },
        };
    const FAR_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(120.0, 120.0),
            size: Size {
                width: 40.0,
                height: 40.0,
            },
        };

    /// Two-child root that places its leaves at FIXED, DISJOINT parent-
    /// local rects so the near leaf's damage region cannot intersect the
    /// far leaf's bounds.
    struct TwoLeafRoot {
        near: Option<Box<dyn Widget>>,
        far: Option<Box<dyn Widget>>,
        near_id: Option<WidgetId>,
        far_id: Option<WidgetId>,
    }
    impl Renderable for TwoLeafRoot {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for TwoLeafRoot {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "TwoLeafRoot"
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            if let Some(id) = self.near_id {
                out.push(id);
            }
            if let Some(id) = self.far_id {
                out.push(id);
            }
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            if let Some(child) = self.near.take() {
                let (id, _h) = arena.insert_dyn(child);
                self.near_id = Some(id);
            }
            if let Some(child) = self.far.take() {
                let (id, _h) = arena.insert_dyn(child);
                self.far_id = Some(id);
            }
        }
        fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
            // P4.15.14-a2 — enroll in the post-solve structural-placement pass
            // (ADR §(e)/ruling #8: the driver-independent successor to the
            // retired `__lay_out_children` placement Vec). Children EMPTY —
            // the placement is supplied post-solve by `structural_placement`.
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
            // The SAME fixed, disjoint NEAR/FAR parent-local rects the retired
            // `__lay_out_children` override returned, re-stamped post-solve by
            // the connected structural-placement pass.
            let mut children = Vec::new();
            if let Some(id) = self.near_id {
                children.push(StructuralChildPlacement::new(id, NEAR_RECT));
            }
            if let Some(id) = self.far_id {
                children.push(StructuralChildPlacement::new(id, FAR_RECT));
            }
            Some(StructuralPlacement::new(children))
        }
    }

    /// Outcome of the observed (frame 2) dynamic frame plus fixture-sanity
    /// data the assertions consume.
    struct FrameOutcome {
        recorder: MockPainter,
        near_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        dirty_widget_count: usize,
    }

    /// Build the fixture, drive a warm-up frame at the DEFAULT env to
    /// register the PaintOnly edge + clear dirty bits, write the near-leaf
    /// signal (the DYNAMIC change), flush, then paint a SECOND (observed)
    /// frame through a fresh `MockPainter` at the DEFAULT env (var
    /// REMOVED). The env lock is held across the whole remove→drive→restore
    /// section; the prior value is captured + restored.
    #[allow(unsafe_code)]
    fn drive_default_dynamic_frame() -> FrameOutcome {
        let _env_guard = env_lock()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Capture the prior env so we restore it (NOT a blind unset) — the
        // default IS engaged, and a sibling test may have set the var.
        let saved = std::env::var(ENV_FLAG).ok();
        // REMOVE so the opt-out DEFAULT engages for both frames.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };

        let scope = SignalScope::new();
        let outcome = scope.run(|| {
            let color = Signal::new(0xff_00_00_ffu32);

            let root = TwoLeafRoot {
                near: Some(Box::new(NearLeaf {
                    color: color.clone(),
                })),
                far: Some(Box::new(FarLeaf)),
                near_id: None,
                far_id: None,
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(92).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            // ── Warm-up frame (DEFAULT env): register the PaintOnly edge
            //    + clear dirty bits. A whole-tree paint (first frame).
            runtime.layout(viewport);
            {
                let mut warmup = MockPainter::new();
                runtime.paint(&mut warmup);
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                2,
                "fixture: TwoLeafRoot must register exactly two children"
            );
            let near_id = child_ids[0];
            let near_bounds = runtime
                .bounds_for_test_support()
                .get(near_id)
                .expect("near leaf must be bounded after layout");

            // Sanity: exactly one PaintOnly edge (the near leaf).
            assert_eq!(
                SignalRuntime::widget_subscription_count(near_id),
                1,
                "fixture: the near leaf must hold exactly one PaintOnly edge \
                 from its paint() body"
            );

            // ── DYNAMIC change: write the near-leaf signal → flips
            //    paint_dirty on the near leaf ONLY.
            color.set(0x00_ff_00_ffu32);
            let _ = runtime.flush_signals();

            let dirty_widget_count = {
                let mut n = 0usize;
                for id in [root_id, child_ids[0], child_ids[1]] {
                    let bits = runtime
                        .arena()
                        .dirty_bits_for(id)
                        .expect("widget must have a sidecar entry");
                    if bits.paint_dirty() {
                        n += 1;
                    }
                }
                n
            };

            // ── Observed (frame 2) DYNAMIC frame, at the DEFAULT env,
            //    through a fresh recorder.
            let mut recorder = MockPainter::new();
            runtime.paint(&mut recorder);

            FrameOutcome {
                recorder,
                near_bounds,
                dirty_widget_count,
            }
        });
        // Restore the prior env so no flag state leaks to sibling tests.
        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
        outcome
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-DEFAULT-path-engaged-via-recording-painter (non-macOS: at env-unset default, clip_to_damage_rects fires + off-damage far leaf skip_self-suppressed on a DYNAMIC frame)
    #[test]
    fn default_path_engaged_clips_and_skips_off_damage_leaf() {
        on_main(|| {
            let out = drive_default_dynamic_frame();
            let rec = &out.recorder;

            // Fixture-sanity: exactly one dirty widget → single-entry
            // DamageSet → the skip assertion isolates one off-damage skip.
            assert_eq!(
                out.dirty_widget_count, 1,
                "fixture: exactly one widget (the near leaf) must be \
                 paint-dirty after the PaintOnly write — got {}.",
                out.dirty_widget_count
            );

            // (1) The engaged multi-clip fired AT THE DEFAULT and
            //     intersects the near leaf. This is the load-bearing
            //     proof the SHIPPING DEFAULT engages partial repaint (no
            //     explicit `=1` was set — the var was REMOVED).
            assert!(
                !rec.damage_rects().is_empty(),
                "DEFAULT path: clip_to_damage_rects must fire with the env var REMOVED (opt-out \
                 default ON) — recorder saw ZERO clip rects. partial_repaint_engaged() should \
                 return true when unset; if this is empty, the default did NOT engage."
            );
            assert!(
                rec.any_clip_intersects(out.near_bounds),
                "DEFAULT path: the damage clip must intersect the near (dirty) leaf rect {:?}; \
                 recorded clip rects = {:?}",
                out.near_bounds,
                rec.damage_rects()
            );

            // (2) The off-damage FAR leaf's paint() body is skipped
            //     (skip_self): near tag PRESENT, far tag ABSENT. This is
            //     the structural form of "the far leaf is not redrawn /
            //     not blanked" — its pixels persist from the prior frame.
            assert!(
                rec.tag_present(NEAR_TAG),
                "DEFAULT path: the near leaf (inside damage) must paint — its tag is absent. \
                 Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
            assert!(
                !rec.tag_present(FAR_TAG),
                "DEFAULT path FLICKER GUARD: the off-damage FAR leaf must be SKIPPED by skip_self \
                 — its tag is PRESENT, meaning it was redrawn on the dynamic frame. If a \
                 regression instead whole-canvas-clears, the far leaf would be blanked then \
                 redrawn (flicker). Either way the off-damage leaf should NOT be touched by the \
                 dynamic frame. Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
        });
    }
}
