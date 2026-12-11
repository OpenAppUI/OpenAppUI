//! ╔══════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — EXPECTED TO FAIL until phase5.8-StyleCascade    ║
//! ║  card `p58-damage-as-a-unit` (the inherited-downward-union slice). ║
//! ║                                                                    ║
//! ║  DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or ║
//! ║  invert its assertions. A RED here is a *falsifiable executable    ║
//! ║  acceptance gate*, not a CI failure to be "fixed" by editing the   ║
//! ║  test — it flips GREEN only when the real production wiring lands.  ║
//! ║                                                                    ║
//! ║  Registry: docs/build/phase5.8-StyleCascade/INDEX.md               ║
//! ║  (RED-test registry + card breakdown). Investigation:              ║
//! ║  docs/build/phase5.8-StyleCascade/INVESTIGATION.md §2.4.           ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Re-pointed by card `container-opacity`: the parent declares its inherited
//! override as `StyleProps.color` (the `Styled::color` property, surfaced by
//! `Widget::style_properties`); the `Widget::style_override` overlay the
//! narrative below describes is retired. The contract is unchanged.
//!
//! # What this witnesses — "damage-as-a-unit", DOWNWARD (inherited case)
//!
//! ARCH §8.3 promises a top-down cascade where a parent's inherited
//! `ComputedStyle` flows into its descendants. Today the runtime threads
//! exactly ONE root `ComputedStyle` and `paint_dirty` is strictly
//! per-widget (`dirty.rs::mark_paint`); there is NO subtree propagation.
//! `compute_damage_set` (`runtime.rs:2788`, dirty loop `runtime.rs:2829-2852`)
//! contributes ONLY a dirty node's own `bounds_prev ∪ bounds_current`. A
//! parent whose inherited override (color / font / …) changed is marked
//! dirty, but a descendant that paints OUTSIDE the parent's bounds
//! (popup / overflow-ellipsized label / shadow / scroll content) is NOT
//! in the damage set. Under engaged partial repaint that descendant
//! `skip_self`-skips (`runtime.rs:9335-9337`; children always recurse,
//! `runtime.rs:9461-9463`) and renders the STALE inherited value — its
//! pixels stay at the prior frame's color.
//!
//! The fix this RED gates is the INHERITED DOWNWARD UNION in
//! `compute_damage_set`: when a dirty node carries a real inherited-field
//! override AND has descendants, contribute the UNION of the node's bounds
//! with all DESCENDANT bounds (a bounded per-dirty-node downward arena
//! walk over `arena.parent_of` / children, mirroring the cycle-safe
//! `ancestor_walk_for_layout` template at `runtime.rs:2589-2618`). With
//! the descendant's bounds in the damage set, the partial-repaint
//! multi-clip covers it, `skip_self` does not skip it, and it repaints
//! with the NEW cascaded value — byte-identical to a full repaint.
//!
//! # The observable (band-aid-immune)
//!
//! Real composited pixels, read back from a persistent Skia raster
//! surface via `read_pixels` (the canonical macOS in-process witness path,
//! e.g. `damage_engaged_removal_erases_vacated_region.rs` /
//! `partial_repaint_changed_state_matches_full_repaint_inprocess.rs`):
//!
//!   PRIMARY — after mutating the parent's inherited-color signal, the
//!   OUT-OF-PARENT-BOUNDS descendant's region in the RGBA buffer, painted
//!   under ENGAGED partial repaint, equals the NEW cascaded color (the
//!   value the descendant reads through `ctx.theme.color`).
//!
//!   CROSS-CHECK — that engaged-partial descendant region is byte-equal to
//!   a FULL repaint of the same post-mutation state (the divergence
//!   detector that pins the damage union once the cascade resolves the
//!   inherited value).
//!
//! These assert a real framebuffer, never a return value / trace /
//! NextWake proxy.
//!
//! # Why RED at HEAD (right reason) + the two-card dependency
//!
//! This witness greens on the `compute_damage_set` inherited-downward-
//! union mechanism, but that mechanism only produces the observable when
//! the descendant actually consumes the parent's cascaded inherited value
//! through `ctx.theme`. That consumption is the job of the DEPENDED-ON
//! cascade-sole-resolver card (the per-node `cascade()` in `paint_subtree`
//! threaded via `ctx.theme`). So this is a multi-card-dependency witness:
//!
//!   * At HEAD there is NO per-node cascade, so the descendant's
//!     `ctx.theme.color` is always the ROOT color — never the parent's
//!     override. The PRIMARY assertion ("descendant region == the NEW
//!     parent override color") fails because the descendant paints the
//!     ROOT color. This is a genuine downstream PIXEL failure, not a
//!     compile/setup/proxy error: the descendant DID paint (vacuity guard
//!     confirms it covered its region with SOME color), it just painted
//!     the wrong (uncascaded) value.
//!
//!   * Once the cascade card lands but the damage union does NOT: a FULL
//!     repaint shows the NEW value at the descendant (the cascade flows
//!     the parent's override), but the ENGAGED-PARTIAL frame leaves the
//!     descendant STALE because it `skip_self`-skips (its bounds are
//!     outside the dirty parent's damage rect). The PRIMARY assertion
//!     (partial shows NEW) AND the CROSS-CHECK (partial == full) both stay
//!     RED. This is the AP#18 revert-replay contract: reverting the
//!     downward union in `compute_damage_set` MUST re-RED this — the
//!     descendant drops back out of the damage set and self-skips.
//!
//!   * Only when BOTH land — cascade resolves the inherited value into the
//!     descendant's `ctx.theme.color`, AND the downward union puts the
//!     descendant's bounds in the damage set so it repaints under partial
//!     repaint — does the descendant show the NEW value, byte-equal to a
//!     full repaint. GREEN.
//!
//! The ROOT color, the parent's FRAME-1 color, and the parent's NEW
//! (FRAME-2) color are three distinct opaque solids, so every failure mode
//! is discriminable: ROOT-color → cascade missing; FRAME-1-color → cascade
//! present but damage union missing (stale); NEW-color → both present.
//!
//! # Fixture (3-level tree; descendant OUTSIDE the parent's bounds)
//!
//! ```text
//!   Root (PlacingRoot, fixed Px/Px — dirty cascade stops here)
//!     └── Parent (InheritParent)  abs rect [20,60]  80×80   (LEFT)
//!           reactive `style().color = Some(parent_color.get())` — the
//!           inherited override; reading the signal in style() dirties the
//!           Parent on a write. Paints a marker in its own bounds.
//!           └── Descendant (InheritLeaf)  abs rect [320,60] 80×80 (FAR RIGHT)
//!                 placed by the Parent at a LARGE local offset so its
//!                 absolute rect lies entirely OUTSIDE the Parent's bounds
//!                 (the popup / overflow case). Paints a solid fill of
//!                 `ctx.theme.color` across its bounds — i.e. it consumes
//!                 the cascaded inherited color and nothing else.
//! ```
//!
//! Parent at x∈[20,100] and Descendant at x∈[320,400] are DISJOINT, so
//! when the Parent is dirtied its damage rect ([20,60,80,80]) never reaches
//! the Descendant ([320,60,80,80]) — the Descendant `skip_self`-skips under
//! partial repaint unless the downward union adds it.
//!
//! # Env-var hygiene (RULE 4)
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and read per
//! frame at the paint call site; the partial-repaint default is now ON
//! (unset == engaged; `=0` disables). A file-local `static ENV_LOCK` is
//! held across the whole set→drive→restore window so a parallel test fn in
//! this binary never observes the var mid-frame, and the prior value is
//! captured + restored (not blindly unset). Every body runs through ONE
//! singleton worker thread for signal-runtime thread affinity. Mirrors the
//! sibling in-process damage witnesses.
//!
//! # macOS-gated real-Skia readback
//!
//! Reads back real Skia pixels via `read_pixels`. v0.1 is macOS; CI is
//! macos-14. The whole file is `#![cfg(target_os = "macos")]`.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widget \
//!   --test damage_inherited_change_repaints_out_of_bounds_descendant_pixel
//! ```

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";
static ENV_LOCK: Mutex<()> = Mutex::new(());

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ══════════════════════════════════════════════════════════════════════
// Geometry / colors.
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

/// Parent (the dirty node carrying the inherited override) — LEFT.
const PARENT_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 60.0),
    size: Size {
        width: 80.0,
        height: 80.0,
    },
};
/// Descendant absolute rect — FAR RIGHT, DISJOINT from the Parent. The
/// Parent places it at a large local offset so its absolute rect lies
/// entirely OUTSIDE the Parent's bounds (the popup / overflow case).
const DESC_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(320.0, 60.0),
    size: Size {
        width: 80.0,
        height: 80.0,
    },
};
/// Descendant local origin within the Parent (DESC_RECT.origin −
/// PARENT_RECT.origin = (300, 0)) — placed by the Parent's
/// `structural_placement`. `absolute_rects` composes parent-origin +
/// local, landing the descendant at `DESC_RECT`.
const DESC_LOCAL_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Local> =
    openapp_geo::space::Point::new(300.0, 0.0);

/// ROOT cascade color — what the descendant reads through `ctx.theme.color`
/// when there is NO per-node cascade (HEAD). Distinct opaque solid.
const ROOT_COLOR: Color = Color::rgba(0x10, 0x10, 0x10, 0xFF);
/// The Parent's inherited-color override on FRAME 1 (the "stale" value a
/// `skip_self`-skipping descendant would retain). Distinct opaque solid.
const PARENT_COLOR_1: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
/// The Parent's inherited-color override after the FRAME-2 mutation (the
/// "NEW" value the descendant MUST show). Distinct opaque solid.
const PARENT_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

// ══════════════════════════════════════════════════════════════════════
// Fixtures.
// ══════════════════════════════════════════════════════════════════════

/// The descendant. Paints a SOLID fill of `ctx.theme.color` across its
/// runtime-assigned bounds — i.e. it consumes the cascaded inherited color
/// and NOTHING else. It does NOT read any signal, so a parent-color write
/// never directly dirties it; it changes pixels ONLY when (a) the cascade
/// flows the parent's override into its `ctx.theme.color` AND (b) it is
/// actually painted (not `skip_self`-skipped).
struct InheritLeaf;
impl Renderable for InheritLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let inherited = ctx.theme.ink(ctx.app_theme());
        ctx.painter.fill_rect(bounds, &Paint::Solid(inherited));
    }
}
impl Widget for InheritLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(DESC_RECT.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InheritLeaf"
    }
}

/// The parent. Carries a REACTIVE inherited-color override: its `StyleProps`
/// `color` is bound to `parent_color` (the `Styled::color` property), which the
/// per-node cascade reads under THIS node's tracking guard, so a write dirties
/// the Parent. (Re-pointed by card `container-opacity`: the retired
/// `style_override` overlay needed a leaked `&'static Style` cache here.)
/// Holds one child (the out-of-bounds descendant) and places it via
/// `structural_placement` at a large local offset.
struct InheritParent {
    parent_color: Signal<Color>,
    props: openapp_widget::StyleProps,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl InheritParent {
    fn new(parent_color: Signal<Color>, child: Box<dyn Widget>) -> Self {
        Self {
            props: openapp_widget::StyleProps::default().with_color(
                openapp_style::IntoThemeColor::into_theme_color(parent_color.clone()),
            ),
            parent_color,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for InheritParent {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the signal here TOO so the Parent is reliably dirtied on a
        // write whichever path sources the override. Paint a marker so the Parent's own
        // region is non-blank (keeps its damage contribution real).
        let c = self.parent_color.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(c));
    }
}
impl Widget for InheritParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "InheritParent"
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
            openapp_widget::OwnSize::Fixed(PARENT_RECT.size),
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
        // Place the descendant at a LARGE local offset so its absolute
        // rect (parent-origin + local) lands at `DESC_RECT`, entirely
        // OUTSIDE the Parent's bounds.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| {
                    StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local> {
                            origin: DESC_LOCAL_ORIGIN,
                            size: DESC_RECT.size,
                        },
                    )
                })
                .collect(),
        ))
    }
}

/// Root that places the Parent at an EXPLICIT fixed rect and carries a
/// fixed Px/Px Style so a child dirty does NOT cascade `layout_dirty` to
/// the whole-viewport root (which would drown the Parent's damage signal).
struct PlacingRoot {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl PlacingRoot {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for PlacingRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlacingRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlacingRoot"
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
                .map(|&id| StructuralChildPlacement::new(id, PARENT_RECT))
                .collect(),
        ))
    }
}

/// A cascade-root `ComputedStyle` carrying an OPAQUE solid background (so
/// the Premul `read_pixels` round-trip is undistorted) and `ROOT_COLOR` as
/// the inherited `color` seed. The descendant reads `ctx.theme.color`; at
/// HEAD (no per-node cascade) that is exactly this root value.
fn theme_root() -> ComputedStyle {
    openapp_style::cascade_inherited(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_color(ROOT_COLOR)
            .with_background(Color::rgba(0xF5, 0xF5, 0xF7, 0xFF)),
    )
}

/// Build the runtime + the 3-level tree. Returns `(runtime, parent_color)`.
fn build(raw: u64) -> (Runtime, Signal<Color>) {
    let parent_color = Signal::new(PARENT_COLOR_1);
    let descendant = InheritLeaf;
    let parent = InheritParent::new(
        parent_color.clone(),
        Box::new(descendant) as Box<dyn Widget>,
    );
    let root = PlacingRoot::new(Box::new(parent) as Box<dyn Widget>);

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_root());
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, parent_color)
}

// ── Skia surface helpers (the canonical in-process readback path) ─────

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

fn rgba_of(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

fn first_diff(a: &[u8], b: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    debug_assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        if a[i] != b[i] {
            let s = (i / 4) * 4;
            return Some((
                i,
                [a[s], a[s + 1], a[s + 2], a[s + 3]],
                [b[s], b[s + 1], b[s + 2], b[s + 3]],
            ));
        }
    }
    None
}

/// A point INSIDE the descendant's region (centre of DESC_RECT).
const DESC_PROBE: (u32, u32) = (360, 100);
/// A point INSIDE the parent's region (centre of PARENT_RECT).
const PARENT_PROBE: (u32, u32) = (60, 100);

/// Drive one arm to completion over its OWN persistent Skia surface:
///   Frame 1 (gate OFF in BOTH arms): full paint of the pre-mutation state
///     — an identical baseline. Parent + descendant both rendered.
///   Mutation: `parent_color.set(PARENT_COLOR_2)` + flush — dirties the
///     Parent (PaintOnly edge from its `style()`/`paint()` signal read);
///     the descendant is NOT dirtied (it reads no signal).
///   Frame 2 (gate per `engaged`): the post-mutation frame, the ONLY frame
///     whose gate differs between arms.
///
/// The surface is cleared to white ONCE before frame 1 and NOT cleared
/// between frames (cross-frame persistence — the production RasterSurface
/// is persistent), so the engaged-partial path leaves any `skip_self`-
/// skipped region's frame-1 pixels in place.
///
/// Returns the post-mutation (frame 2) RGBA framebuffer.
#[allow(unsafe_code)]
fn drive_arm(raw: u64, engaged: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, parent_color) = build(raw);

        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — gate OFF in BOTH arms (full paint) so the baseline is
        // byte-identical across arms before the mutation.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Mutate the Parent's inherited-color signal. Dirties ONLY the
        // Parent (the descendant reads no signal directly).
        parent_color.set(PARENT_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — the post-mutation frame (the only gate-divergent frame).
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, if engaged { "1" } else { "0" }) };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let (f2, p) = snapshot_and_keep(painter);
        painter = p;
        drop(painter);
        f2
    })
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness;
// mechanism=inherited-change-downward-union-repaints-out-of-bounds-descendant-pixel
/// THE damage-as-a-unit (downward) invariant: after a parent's inherited
/// color changes, an out-of-parent-bounds descendant — painted under
/// ENGAGED partial repaint — shows the NEW cascaded color and is
/// byte-identical to a FULL repaint of the same post-mutation state.
#[test]
#[allow(unsafe_code)]
fn inherited_change_repaints_out_of_bounds_descendant_to_new_cascaded_value() {
    on_main(|| {
        // Hold the env lock across BOTH arms (each set_vars the flag);
        // capture + restore the prior process value so nothing leaks to
        // sibling tests in this binary.
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            // Arm P — partial repaint ENGAGED (default-ON path).
            let p = drive_arm(1, /* engaged = */ true);
            // Arm F — full repaint (gate DISABLED).
            let f = drive_arm(2, /* engaged = */ false);

            // ── Vacuity #1 — the descendant ACTUALLY PAINTED its region.
            // It must show SOME opaque color (not the white surface
            // background) in BOTH arms, so a later "wrong color" RED is
            // genuinely "painted the wrong value", never "never painted".
            let white = [0xFFu8, 0xFF, 0xFF, 0xFF];
            assert!(
                !rgb_within(px(&p, DESC_PROBE.0, DESC_PROBE.1), white, 4),
                "vacuity: the descendant's region must be PAINTED (not the white \
                 surface backdrop) in the engaged-partial frame — got {:?} at the \
                 descendant probe {:?}. If white, the descendant never reached the \
                 arena paint path and the PRIMARY assertion below would be vacuous.",
                px(&p, DESC_PROBE.0, DESC_PROBE.1),
                DESC_PROBE
            );
            assert!(
                !rgb_within(px(&f, DESC_PROBE.0, DESC_PROBE.1), white, 4),
                "vacuity: the descendant's region must be PAINTED in the full-repaint \
                 frame — got {:?} at {:?}.",
                px(&f, DESC_PROBE.0, DESC_PROBE.1),
                DESC_PROBE
            );

            // ── Vacuity #2 — the PARENT (the dirty node, inside its own
            // damage rect) shows the NEW color in BOTH arms. This confirms
            // the mutation took effect and the dirty node itself repaints
            // (so the descendant staying stale is specifically the
            // downward-union gap, not a dead signal).
            assert!(
                rgb_within(
                    px(&p, PARENT_PROBE.0, PARENT_PROBE.1),
                    rgba_of(PARENT_COLOR_2),
                    3
                ),
                "vacuity: the dirty Parent must show the NEW color {:?} in the \
                 engaged-partial frame (it is inside its own damage rect); got {:?}.",
                rgba_of(PARENT_COLOR_2),
                px(&p, PARENT_PROBE.0, PARENT_PROBE.1)
            );

            let desc_p = px(&p, DESC_PROBE.0, DESC_PROBE.1);
            let desc_f = px(&f, DESC_PROBE.0, DESC_PROBE.1);

            // ── PRIMARY — the out-of-bounds descendant, under ENGAGED
            //    partial repaint, shows the NEW cascaded inherited color.
            //
            // RED at HEAD: with no per-node cascade the descendant reads the
            // ROOT color through `ctx.theme.color`, so `desc_p` ==
            // ROOT_COLOR, not PARENT_COLOR_2 → this fails (a genuine pixel
            // failure — the descendant DID paint, per the vacuity guard, it
            // painted the uncascaded value).
            //
            // RED after cascade-only (no damage union): the descendant
            // `skip_self`-skips and retains its FRAME-1 value
            // (PARENT_COLOR_1, the cascaded frame-1 override) → still !=
            // PARENT_COLOR_2.
            //
            // GREEN only when the cascade flows PARENT_COLOR_2 into the
            // descendant's `ctx.theme.color` AND the downward union puts the
            // descendant's bounds in the damage set so it repaints.
            assert!(
                rgb_within(desc_p, rgba_of(PARENT_COLOR_2), 6),
                "DAMAGE-AS-A-UNIT (downward): the OUT-OF-PARENT-BOUNDS descendant must \
                 show the NEW cascaded inherited color {new:?} after the Parent's \
                 inherited-color change, under ENGAGED partial repaint. Got {got:?}.\n\
                 Diagnosis by color:\n\
                   - {root:?} (ROOT_COLOR)  → the per-node CASCADE is missing: the \
                     descendant read the root `ctx.theme.color`, never the Parent's \
                     override (depends on phase5.8-StyleCascade cascade-sole-resolver \
                     card).\n\
                   - {stale:?} (PARENT_COLOR_1) → the cascade resolved the frame-1 \
                     value but the descendant `skip_self`-skipped on frame 2 and kept \
                     STALE pixels: the INHERITED DOWNWARD UNION in compute_damage_set \
                     (runtime.rs:2829-2852) is missing, so the descendant's bounds \
                     ({desc_rect:?}) never entered the damage set (the Parent's damage \
                     rect {parent_rect:?} does not reach it).\n\
                   - {new:?} (PARENT_COLOR_2) → CORRECT (both cards landed).",
                new = rgba_of(PARENT_COLOR_2),
                got = desc_p,
                root = rgba_of(ROOT_COLOR),
                stale = rgba_of(PARENT_COLOR_1),
                desc_rect = DESC_RECT,
                parent_rect = PARENT_RECT,
            );

            // ── PRIMARY corollary — the full-repaint arm shows the NEW
            //    value too (it always repaints the descendant). Once the
            //    cascade lands this holds; at HEAD it also shows ROOT_COLOR.
            //    Stated as part of the divergence narrative below.
            assert!(
                rgb_within(desc_f, rgba_of(PARENT_COLOR_2), 6),
                "the FULL-repaint descendant must show the NEW cascaded color {:?} \
                 (the cascade flows the Parent's override on every repaint). Got {:?}. \
                 (At HEAD this is ROOT_COLOR because the per-node cascade is missing.)",
                rgba_of(PARENT_COLOR_2),
                desc_f
            );

            // ── CROSS-CHECK — the engaged-partial frame is BYTE-IDENTICAL
            //    to the full repaint of the same post-mutation state. This
            //    is the band-aid-immune divergence detector: any stale
            //    off-damage descendant pixel where the full path paints the
            //    new value diverges here. (AP#18: reverting the downward
            //    union re-introduces the divergence → re-RED.)
            assert_eq!(
                p.len(),
                f.len(),
                "framebuffer length mismatch ({} vs {})",
                p.len(),
                f.len()
            );
            if let Some((byte_idx, pp, ff)) = first_diff(&p, &f) {
                let pixel_idx = byte_idx / 4;
                let x = pixel_idx % (W as usize);
                let y = pixel_idx / (W as usize);
                panic!(
                    "PARTIAL != FULL for the post-mutation state — first diff at byte \
                     {byte_idx} = pixel ({x},{y}): partial={pp:?} full={ff:?}. After the \
                     Parent's inherited-color change, the engaged-partial frame is NOT \
                     byte-identical to a full repaint: an out-of-parent-bounds descendant \
                     `skip_self`-skipped and kept a STALE inherited value where the full \
                     path repainted the NEW cascaded value. The INHERITED DOWNWARD UNION \
                     in compute_damage_set (runtime.rs:2829-2852) is missing."
                );
            }
        });

        // Restore the prior process env BEFORE re-raising any panic.
        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
}
