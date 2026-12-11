//! INTENTIONAL RED — group-opacity "damage as a unit" promotion pixel witness.
//! ====================================================================
//! EXPECTED TO FAIL until phase5.8-StyleCascade `damage-as-a-unit`
//! (group-opacity ancestor promotion), which itself DEPENDS on the
//! phase5.8-StyleCascade `node-opacity-channel` card (the `<1.0` opacity
//! reader + the `push_layer`/`pop_layer` group bracket in `paint_subtree`).
//!
//! GAP (two co-required production wirings, both in `impl Runtime`,
//! `crates/openapp-widget/src/runtime.rs`):
//!   1. NODE-OPACITY CHANNEL (dependency card `node-opacity-channel`):
//!      a group-opacity bracket in `paint_subtree`
//!      (`crates/openapp-widget/src/runtime.rs:9305`) — `push_layer(op)`
//!      BEFORE the body paint and `pop_layer()` AFTER the child-recursion
//!      loop, gated on a node's resolved `opacity < 1.0`, nesting strictly
//!      OUTSIDE the scroll bracket (`runtime.rs:9436-9466`). Skia maps
//!      `push_layer` → `save_layer_alpha_f(None, opacity)`
//!      (`crates/openapp-paint/src/skia/painter.rs:1638`), `pop_layer` →
//!      `restore()` (`:1645`). TODAY NO such bracket exists — `grep -n
//!      push_layer crates/openapp-widget/src/runtime.rs` is EMPTY — so a
//!      `Style::opacity` of `0.5` is NEVER composited at the group level
//!      (the legacy `paint_with_opacity` fold only dims a button/field
//!      BACKGROUND alpha, not an arbitrary subtree).
//!   2. GROUP-OPACITY UNIT PROMOTION (this card `damage-as-a-unit`):
//!      `compute_damage_set` (`crates/openapp-widget/src/runtime.rs:2788`,
//!      dirty loop `:2829-2852`) must, for each dirty id, walk
//!      `self.arena.parent_of(id)` (`crates/openapp-widget/src/arena.rs:1561`)
//!      upward — mirroring the cycle-safe `ancestor_walk_for_layout`
//!      template (`runtime.rs:2589-2618`) — and for EVERY ancestor whose
//!      resolved `opacity < 1.0` push `bounds_prev(ancestor) ∪
//!      bounds(ancestor)` into the existing `contributions: Vec<Rect>`
//!      (`runtime.rs:2817`). Opacity is a RESET field
//!      (`crates/openapp-style/src/cascade.rs:86`), so a node's group
//!      opacity is its OWN `Style::opacity` — read via
//!      `self.arena.get(ancestor)` (`arena.rs:1292`); NO cascade run is
//!      needed.
//!
//! WHY THIS IS RED (band-aid-immune, real Skia pixels via `read_pixels`):
//!   The fixture is a GROUP-OPACITY ancestor (`StyleProps { opacity: 0.5 }`)
//!   containing a DIRTY descendant whose recolored region is INSIDE the
//!   group. Two arms over their own persistent Skia surfaces drive the
//!   SAME post-change state; one with partial repaint ENGAGED
//!   (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`) and one FULL (`=0`). The
//!   witness asserts:
//!     (A) NON-VACUITY — the group region in the FULL frame shows a real
//!         BLEND (neither the undimmed leaf color NOR the bare white
//!         background): proof the group opacity was actually composited
//!         via `push_layer`/`pop_layer`. RED TODAY because no bracket
//!         exists → the leaf paints UNDIMMED → the pixel equals the raw
//!         leaf color, failing (A).
//!     (B) PARTIAL == FULL byte-for-byte over the whole framebuffer. Even
//!         once the node-opacity bracket lands (greening (A)), this stays
//!         RED until group-opacity PROMOTION lands: `skip_self`
//!         (`runtime.rs:9335-9337`) self-skips the CLEAN group ancestor's
//!         body but the child loop ALWAYS recurses (`runtime.rs:9461-9463`);
//!         the descendant's `push_layer`/`pop_layer` then composites the
//!         group layer (`save_layer_alpha_f(None, …)` sizes to the active
//!         damage multi-clip) against a STALE/empty backing for the
//!         un-promoted group region → a TORN partial-layer frame → the
//!         partial buffer diverges from the full buffer → (B) fails. With
//!         promotion the group's bounds enter the damage set, the
//!         multi-clip covers the whole group region, the layer composites
//!         against the correctly-repainted backing → partial == full.
//!
//! GREENS ON: wiring #1 (greens (A)) AND wiring #2 (greens (B)) above —
//!   both co-required; this witness is the executable acceptance gate for
//!   the pair.
//!
//! AP#18 REVERT-REPLAY: with both wirings landed and this GREEN, reverting
//!   the `compute_damage_set` group-ancestor promotion alone MUST re-RED
//!   assertion (B) (the descendant's layer re-tears against the stale
//!   un-promoted backing); reverting the `node-opacity-channel` bracket
//!   MUST re-RED assertion (A) (opacity un-composited again).
//!
//! Re-pointed by card `container-opacity`: the fixture declares its group
//! opacity as `StyleProps.opacity` (the `Styled::opacity` property), the one
//! channel the runtime reads; the `Widget::style_override` overlay is retired.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken or invert
//!   its assertions. It is committed UN-`#[ignore]`'d and STAYS RED until
//!   the execution phase lands the real production wiring. Its RED status
//!   is the point — it is a falsifiable, on-`main`, executable acceptance
//!   gate, NOT a CI failure to be "fixed" by editing the test (see
//!   docs/build/WORKFLOW_PLANNING_GUIDE.md, "RED tests on main are the
//!   point").
//!
//! REGISTRY: docs/build/phase5.8-StyleCascade/INDEX.md
//! ====================================================================
//!
//! # macOS-gated real-Skia readback
//!
//! Reads back real Skia pixels via `read_pixels`. v0.1 is macOS; CI is
//! macos-14. The whole file is `#![cfg(target_os = "macos")]`. Mirrors the
//! sibling in-process witness
//! `partial_repaint_changed_state_matches_full_repaint_inprocess.rs`.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
//
// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and `cargo
// test`/nextest run a binary's test fns as concurrent threads. Both arms
// run inside ONE `#[test]` fn (sequential w.r.t. each other) AND the whole
// set→drive→restore window is guarded by this file-local lock; the prior
// process value is captured and RESTORED (unset is the engaged default, so
// we never blindly unset). Mirrors
// `partial_repaint_changed_state_matches_full_repaint_inprocess.rs`.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────
//
// A leaf that paints a solid color across its runtime-assigned bounds. The
// color is signal-driven (read in paint → PaintOnly edge) so a write both
// (a) dirties the leaf (PaintOnly) and (b) changes the pixels it paints.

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

/// A GROUP-OPACITY ancestor: a structural container that (a) declares a
/// `StyleProps { opacity: 0.5 }` so the `node-opacity-channel` reader resolves
/// it as a `<1.0` group node, and (b) places its single child (the dirty
/// `ColorLeaf`) at a parent-LOCAL rect fully INSIDE the group's box.
///
/// Its `paint()` body fills the WHOLE group box with `GROUP_FILL` — a SOLID
/// group-level background that exists OUTSIDE the dirty leaf's damage rect.
/// This is load-bearing for the promotion gate (assertion B's group-only
/// probe): a CLEAN group whose box still intersects the dirty leaf's damage
/// does NOT self-skip its paint body, so it re-fills — but WITHOUT the
/// `compute_damage_set` group-ancestor promotion the partial-repaint MULTI-
/// CLIP only covers the leaf's damage rect, so the group's re-fill is CLIPPED
/// to the leaf region and the group-fill area OUTSIDE the leaf retains the
/// STALE previous-frame composite → partial diverges from full there. WITH
/// promotion the group's bounds enter the damage set, the multi-clip covers
/// the whole group box, the group re-fill + the layer composite land over the
/// freshly-cleared backing → partial == full. An EMPTY group `paint()` (the
/// pre-fix fixture) had NO content outside the leaf rect, so the promotion's
/// clip-widening was unobservable and the witness could not gate it (the
/// `damage-as-a-unit` wiring was not load-bearing) — see the `p58-07`-fixer
/// AP#18 diagnostic.
///
/// It MUST pin `own_size: Some(GROUP_SIZE)` in `structural_placement`: a
/// nested structural container whose child is re-stamped `position:
/// Absolute` (out-of-flow) would collapse to 0×0 on the post-restamp
/// re-solve if left at the ADR §(a) non-root `Auto` (the Toolbar self-pin
/// rule, `crates/openapp-widget/src/layout.rs:270-287`).
struct GroupOpacity {
    props: openapp_widget::StyleProps,
    sizing: LayoutStyle,
    child_local_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl GroupOpacity {
    fn new(
        child: Box<dyn Widget>,
        child_local_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            props: openapp_widget::StyleProps::default()
                // The group's resolved opacity. Opacity is a RESET field,
                // so this OWN value IS the node's group opacity — exactly
                // what the planned damage-promotion walk reads.
                .with_opacity(GROUP_OPACITY),
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(GROUP_RECT.size.width))
                .with_height(Dimension::Px(GROUP_RECT.size.height)),
            child_local_rect,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for GroupOpacity {
    // GROUP-LEVEL background fill across the WHOLE box. The portion OUTSIDE
    // the dirty leaf's damage rect is the load-bearing observable for the
    // promotion gate (assertion B's group-only probe) — see the struct doc.
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(b, &Paint::Solid(GROUP_FILL));
    }
}
impl Widget for GroupOpacity {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "GroupOpacity"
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
            // Self-pin the group's box so the out-of-flow child re-stamp
            // does not collapse it on the re-solve.
            openapp_widget::OwnSize::Fixed(GROUP_RECT.size),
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
        Some(
            StructuralPlacement::new(
                self.ids
                    .iter()
                    .map(|&id| StructuralChildPlacement::new(id, self.child_local_rect))
                    .collect(),
            )
            .with_own_size(GROUP_RECT.size),
        )
    }
}

/// Root that places its single direct child (the GROUP ancestor) at an
/// explicit absolute rect via the post-solve `structural_placement` hook.
/// Carries a fixed Px/Px Style so the ancestor dirty-cascade stops here.
struct Root {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(
        child: Box<dyn Widget>,
        child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            child_rect,
            inline: vec![child],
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
                .map(|&id| StructuralChildPlacement::new(id, self.child_rect))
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

/// The group ancestor's ABSOLUTE box (placed by `Root`). The dirty leaf is
/// nested INSIDE this rect, so the leaf's damage rect lies wholly within
/// the group — the case the promotion fix targets.
const GROUP_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};
/// Group opacity (`<1.0`) — the value the reader resolves and the promotion
/// walk gates on.
const GROUP_OPACITY: f32 = 0.5;

/// The group ancestor's OWN background fill, painted across its whole box.
/// The region of this fill OUTSIDE the leaf's damage rect is the load-bearing
/// observable for the promotion gate (assertion B's group-only probe).
const GROUP_FILL: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

// The dirty leaf, inside the group, recolored as the localized change.
const A_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // leaf (initial)
const A_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // leaf (after recolor)

/// A point inside the leaf's region (it is inside the group). With group
/// opacity composited this pixel is a BLEND of the leaf color over the
/// window background.
const LEAF_PROBE: (u32, u32) = (90, 90);

/// A point inside the GROUP box but OUTSIDE the leaf's damage rect — the
/// group is `(40,40)..(160,160)`, the leaf abs rect `(70,70)..(130,130)`, so
/// `(50,50)` lies in the group-fill-only band. This is the pixel the
/// `compute_damage_set` group-ancestor PROMOTION makes correct: without
/// promotion the partial multi-clip excludes it (the group re-fill is clipped
/// to the leaf rect) so it diverges from the full repaint; with promotion the
/// clip covers the whole group box and partial == full here.
const GROUP_ONLY_PROBE: (u32, u32) = (50, 50);

/// Read a full RGBA snapshot from a SkiaPainter surface by draining,
/// reading, and rebuilding the painter over the SAME surface (NOT cleared)
/// so cross-frame persistence holds.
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

/// Index of the first differing byte between two equal-length buffers, plus
/// the decoded pixel on each side, for diagnostics.
fn first_diff(a: &[u8], b: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    debug_assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        if a[i] != b[i] {
            let pixel_start = (i / 4) * 4;
            let pa = [
                a[pixel_start],
                a[pixel_start + 1],
                a[pixel_start + 2],
                a[pixel_start + 3],
            ];
            let pb = [
                b[pixel_start],
                b[pixel_start + 1],
                b[pixel_start + 2],
                b[pixel_start + 3],
            ];
            return Some((i, pa, pb));
        }
    }
    None
}

/// Build the runtime: Root → GroupOpacity(opacity 0.5) → ColorLeaf (dirty).
/// `parent_of(leaf) == group` (the group lists the leaf in `children()`),
/// `parent_of(group) == root` — so the planned `parent_of` walk from the
/// dirty leaf reaches the group ancestor. Returns `(runtime, leaf_color)`.
fn build() -> (Runtime, Signal<Color>) {
    let leaf = ColorLeaf::new(A_COLOR, 60.0, 60.0);
    let leaf_color = leaf.color.clone();
    // Leaf at group-local (30,30) 60×60 → absolute (70,70)..(130,130),
    // fully inside the group's (40,40)..(160,160) box.
    let group = GroupOpacity::new(
        Box::new(leaf),
        openapp_geo::space::Rect::new(30.0, 30.0, 60.0, 60.0),
    );
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    // Root places the group at its absolute box.
    let root = Root::new(
        Box::new(group),
        openapp_geo::space::Rect::new(
            GROUP_RECT.origin.x,
            GROUP_RECT.origin.y,
            GROUP_RECT.size.width,
            GROUP_RECT.size.height,
        ),
    );
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, leaf_color)
}

/// Drive one arm to completion over its OWN persistent surface:
///  - Frame 1: layout + paint, gate DISABLED in BOTH arms (full repaint) so
///    the pre-change baseline is byte-identical across arms.
///  - Recolor the leaf ONLY (localized change), flush signals.
///  - Frame 2: layout + paint with the gate set per `engaged` — the ONLY
///    frame whose gate differs between the arms.
///
/// # Production-faithful per-frame clear (the `begin_frame_into` contract)
///
/// The Skia `RasterSurface` IS persistent across frames in the real event
/// loop — that persistence is exactly what the PARTIAL-repaint path exploits
/// (it clears only the damage region and lets the rest of the previous frame
/// survive). But a FULL-repaint frame is NOT clear-free: the platform redraw
/// path calls `SkiaPainter::begin_frame_into(... App::clear_color ...)` which
/// clears the WHOLE canvas to the per-window clear color
/// (`Runtime::clear_color()`) on EVERY frame BEFORE `Runtime::paint` runs.
/// `Runtime::paint` then re-clears only the damage region when the partial
/// gate is engaged; in the full path it relies on that prior whole-canvas
/// clear. This harness must replicate that contract or a `<1.0`-opacity group
/// double-blends on the full arm (re-compositing its own previous 0.5 output
/// over itself) and no correct partial-repaint output can match it.
///
/// So: BEFORE each FULL-repaint frame (gate OFF — frame 1 in both arms, and
/// frame 2 of the full arm) we clear the whole canvas to the runtime's
/// `clear_color()` — the SAME accessor `begin_frame_into` is fed in
/// production. BEFORE a PARTIAL frame (gate ON — frame 2 of the partial arm)
/// we do NOT clear; the runtime's `clear_active_clip` clears the damage
/// region (now sourced from the same `clear_color()` accessor after the
/// `p58-07` clear-color fix), and persisted pixels elsewhere survive. The two
/// arms therefore share a byte-identical frame-1 baseline AND a faithful
/// frame-2 comparison. Returns the post-change (frame 2) RGBA framebuffer.
#[allow(unsafe_code)]
fn drive_arm(engaged: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, leaf_color) = build();

        // The per-window clear color the production redraw path feeds to
        // `begin_frame_into` (= `App::clear_color` → `Runtime::clear_color`).
        // For this no-theme runtime it is the `root_default` legacy-light
        // `#F5F5F7` fallback — the SAME value the runtime's partial-repaint
        // `clear_active_clip` now uses.
        let clear = runtime.clear_color();
        let clear_whole = |painter: openapp_paint::SkiaPainter<'static>| {
            let mut surface =
                openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
            surface.canvas().clear(skia_safe::Color::from_argb(
                clear.a(),
                clear.r(),
                clear.g(),
                clear.b(),
            ));
            openapp_paint::test_support::build_test_painter(surface)
        };

        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — gate DISABLED in BOTH arms so the baseline is
        // byte-identical across arms before the change. Full repaint →
        // whole-canvas clear first (the `begin_frame_into` contract).
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        painter = clear_whole(painter);
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Localized change: recolor the leaf. Dirties the leaf (PaintOnly
        // edge from its paint() body) and leaves the group ancestor clean.
        leaf_color.set(A_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — the post-change frame, the ONLY frame whose gate
        // differs between arms. FULL arm (gate OFF) does the production
        // whole-canvas clear; PARTIAL arm (gate ON) does NOT — the runtime's
        // `clear_active_clip` handles the damage region and persisted pixels
        // survive.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, if engaged { "1" } else { "0" }) };
        if !engaged {
            painter = clear_whole(painter);
        }
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f2, p) = snapshot_and_keep(painter);
        painter = p;
        drop(painter);
        f2
    })
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=group-opacity-ancestor-promotion-makes-partial-repaint-byte-equal-full-repaint-for-a-dirty-descendant-inside-a-clean-opacity-group
/// The group-opacity "damage as a unit" invariant: a partial-repaint frame
/// produced after a localized change to a descendant INSIDE a `<1.0`-opacity
/// group ancestor is byte-identical to a FULL repaint of the same
/// post-change state — which requires (1) the group opacity to be
/// composited at all (`node-opacity-channel`) AND (2) the clean group
/// ancestor's bounds to be PROMOTED into the damage set (`damage-as-a-unit`).
#[test]
#[allow(unsafe_code)]
fn group_opacity_dirty_descendant_partial_matches_full_repaint() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            // Arm P — partial repaint ENGAGED (default-ON path).
            let p = drive_arm(/* engaged = */ true);
            // Arm F — full repaint (gate DISABLED).
            let f = drive_arm(/* engaged = */ false);

            let leaf_raw = [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF];
            let white = [0xFFu8, 0xFF, 0xFF, 0xFF];
            let probe_full = px(&f, LEAF_PROBE.0, LEAF_PROBE.1);

            // ── Assertion (A): NON-VACUITY via real opacity compositing. ──
            // The group region in the FULL frame must show a genuine BLEND
            // of the (new) leaf color over the white background — NOT the
            // raw undimmed leaf color, and NOT the bare background. This is
            // the band-aid-immune proof that group opacity was actually
            // composited (`push_layer(0.5)`/`pop_layer`). RED TODAY: no
            // such bracket exists in `paint_subtree`, so the leaf paints
            // UNDIMMED and `probe_full == leaf_raw`, failing here. Greens
            // on the `node-opacity-channel` card.
            assert!(
                !rgb_within(probe_full, leaf_raw, 3),
                "non-vacuity (group opacity NOT composited): the FULL-repaint group region shows \
                 the UNDIMMED leaf color {leaf_raw:?} (got {probe_full:?}) — the planned \
                 `push_layer(opacity)`/`pop_layer` group bracket (node-opacity-channel) is not \
                 wired, so `Style::opacity=0.5` is never composited at the group level."
            );
            assert!(
                !rgb_within(probe_full, white, 3),
                "non-vacuity: the FULL-repaint group region must not be the bare white background \
                 (got {probe_full:?}) — the leaf must paint inside the group."
            );

            // The PARTIAL frame's group region must ALSO be the same blend
            // (so the equality below cannot pass by both arms agreeing on a
            // STALE/uncomposited region).
            let probe_partial = px(&p, LEAF_PROBE.0, LEAF_PROBE.1);
            assert!(
                rgb_within(probe_partial, probe_full, 3),
                "non-vacuity: the PARTIAL-repaint group region must show the SAME composited blend \
                 as the full repaint at the probe; got partial={probe_partial:?} full={probe_full:?}"
            );

            // ── Assertion (B-promotion): the GROUP-ONLY band is correct. ──
            // The load-bearing gate for `compute_damage_set`'s group-ancestor
            // PROMOTION. `GROUP_ONLY_PROBE` lies inside the group box but
            // OUTSIDE the dirty leaf's damage rect, in the group's own
            // `GROUP_FILL` band. The clean group's box still intersects the
            // leaf's damage so it does NOT self-skip and re-fills — but
            // WITHOUT promotion the partial multi-clip covers only the leaf's
            // rect, so that re-fill (and the layer composite) is CLIPPED to
            // the leaf and this band retains the STALE previous-frame
            // composite → partial diverges from full HERE. WITH promotion the
            // group's bounds enter the damage set, the clip covers the whole
            // group box, the band re-composites over the freshly-cleared
            // backing → partial == full. AP#18: reverting the
            // `contribute_group_opacity_ancestors` call (runtime.rs) alone
            // re-REDs THIS assertion (the clip narrows back to the leaf).
            let group_only_full = px(&f, GROUP_ONLY_PROBE.0, GROUP_ONLY_PROBE.1);
            let group_only_partial = px(&p, GROUP_ONLY_PROBE.0, GROUP_ONLY_PROBE.1);
            let group_fill_raw = [GROUP_FILL.r(), GROUP_FILL.g(), GROUP_FILL.b(), 0xFF];
            // Non-vacuity: the full-repaint group-only band is a real BLEND of
            // GROUP_FILL over the window background (group opacity composited),
            // not the undimmed fill.
            assert!(
                !rgb_within(group_only_full, group_fill_raw, 3),
                "non-vacuity: the FULL-repaint group-only band must be a composited blend of \
                 GROUP_FILL {group_fill_raw:?} (got {group_only_full:?}), not the undimmed fill — \
                 the group layer must be composited at {GROUP_OPACITY} over the band."
            );
            assert!(
                rgb_within(group_only_partial, group_only_full, 3),
                "promotion gate: the PARTIAL-repaint group-only band (inside the group, OUTSIDE the \
                 dirty leaf's damage rect) must match the full repaint; got \
                 partial={group_only_partial:?} full={group_only_full:?}. WITHOUT the \
                 `compute_damage_set` group-ancestor promotion the partial multi-clip excludes this \
                 band, so the clean group's re-fill is clipped to the leaf rect and the band retains \
                 the stale previous-frame composite. Fix: `compute_damage_set` must walk `parent_of` \
                 and contribute each `<1.0`-opacity ancestor's `bounds_prev ∪ bounds`."
            );

            // ── Assertion (B): PARTIAL == FULL byte-for-byte. ──
            // Even once (A) greens, this stays RED until the group ancestor's
            // bounds are PROMOTED into the damage set: the clean group
            // re-fills under a leaf-only clip (un-promoted) so the group-fill
            // band OUTSIDE the leaf retains the stale previous-frame composite
            // → a torn partial frame → the buffers diverge there.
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
                    "PARTIAL != FULL for the post-change state — first diff at byte {byte_idx} = \
                     pixel ({x},{y}): partial={pp:?} full={ff:?}. A localized change to a \
                     descendant INSIDE a clean 0.5-opacity GROUP ancestor produced a partial \
                     repaint that is NOT byte-identical to a full repaint of the same state. The \
                     clean group ancestor self-skipped but its bounds were NOT promoted into the \
                     damage set, so the descendant's `push_layer`/`pop_layer` composited the group \
                     layer against a stale/empty backing — a torn partial-layer frame. Fix: \
                     `compute_damage_set` (runtime.rs:2788) must walk `parent_of` and contribute \
                     each `<1.0`-opacity ancestor's `bounds_prev ∪ bounds` (damage-as-a-unit)."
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
