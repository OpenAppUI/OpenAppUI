//! INTENTIONAL RED — DAMAGE-COMPLETENESS pixel witness (bugs #14 + #16).
//! ====================================================================
//! EXPECTED TO FAIL until the `[fix-all-58][DAMAGE-COMPLETE]` production
//! wiring lands in `crates/openapp-widget/src/runtime.rs` (+ the new
//! `Widget::paint_overflow()` trait method in `widget.rs`). It pins TWO
//! distinct damage-completeness gaps the partial-repaint multi-clip leaves
//! open; both are observed here as a PARTIAL-repaint framebuffer that is
//! NOT byte-identical to a FULL repaint of the same post-change state (the
//! house damage-parity invariant — same harness as
//! `damage_group_opacity_promotes_to_ancestor_pixel.rs` /
//! `damage_scroll_offset_partial_repaint_matches_full_repaint_inprocess.rs`).
//!
//! # Gap #14 — CrossFade per-CHILD group-opacity has NO damage promotion
//!
//! `paint_subtree` composites an INDIVIDUAL child subtree at a parent-chosen
//! opacity via the `WidgetInternals::child_group_opacity(child)` channel
//! (`runtime.rs:10445-10451` — `push_layer(opacity)` / `pop_layer` around the
//! named child's recursion). The canonical producer is `CrossFade`, whose
//! mid-fade returns each subtree's animated track value. But the damage walk's
//! group-opacity promotion (`contribute_group_opacity_ancestors`) consults ONLY
//! an ancestor's DECLARED `Style::opacity < 1.0` — it NEVER consults the
//! separate `child_group_opacity` channel. So a dirty descendant INSIDE a
//! fading subtree composites its layer (`save_layer_alpha_f`, sized to the
//! active damage multi-clip) against a STALE backing for the un-promoted region
//! → a torn partial-opacity frame. FIX: extend the ancestor walk to ALSO
//! promote an ancestor's group region when `ancestor.child_group_opacity(
//! child_on_path) < 1.0`, mirroring the `Style::opacity` promotion.
//!
//! Test `child_group_opacity_dirty_descendant_partial_matches_full` drives a
//! `CrossFadeLike` parent that returns a FIXED mid-fade `0.5` from
//! `child_group_opacity()` for its single child (the exact shape CrossFade
//! returns mid-fade). A dirty leaf nested INSIDE that faded child paints a
//! recolor; the parent fills a GROUP_FILL band OUTSIDE the leaf's damage rect
//! (the load-bearing observable). Without the promotion the partial multi-clip
//! covers only the leaf rect, the parent's clean re-fill is clipped to the leaf,
//! and the GROUP_ONLY band retains the stale previous-frame composite.
//!
//! # Gap #16 — focus-ring / box-shadow / status-dot HALOS are left stale
//!
//! A widget paints OUTSIDE `self.bounds` (a focus-ring stroke ~1px outside
//! `box_rect`; a Dialog drop shadow `SHADOW_INSET`=8 px out; an Avatar status
//! dot `dot_radius + 1.5` past the bottom-right corner) but
//! `compute_damage_set` contributes the RAW un-inflated `bounds`. Under partial
//! repaint the dirty widget's damage rect therefore EXCLUDES its halo band, so
//! the halo is left as a STALE ghost (focus lost → ring not erased; shadow/dot
//! change → outer ring not repainted). FIX: add `Widget::paint_overflow() ->
//! f32` (an outset margin defaulting to a small GLOBAL focus-ring constant so
//! the common focus-ring case needs NO per-widget edit; overridden only in the
//! large-outlier widgets `dialog.rs` / `avatar.rs`), and INFLATE each dirty
//! widget's contributed damage rect by its `paint_overflow()` outset in
//! `compute_damage_set` (in the widget's own coordinate frame, BEFORE the
//! scroll-offset window map).
//!
//! Test `focus_ring_lost_outer_band_partial_matches_full` toggles a focus ring
//! OFF on a `paint_overflow`-declaring leaf and asserts the ring band OUTSIDE
//! `bounds` is byte-identical between partial and full (no stale ghost ring).
//! Test `halo_change_outer_band_partial_matches_full` recolors a leaf whose
//! halo (shadow/dot analogue) paints well outside `bounds` and asserts the
//! outer halo band repaints.
//!
//! # WHY RED (band-aid-immune, real Skia pixels via `read_pixels`)
//!
//! Each test renders the SAME post-change state twice over its OWN persistent
//! Skia surface — once with partial repaint ENGAGED
//! (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`) and once FULL (`=0`) — and asserts
//! PARTIAL == FULL byte-for-byte over the whole framebuffer, plus a non-vacuity
//! probe that the halo / faded-group band actually shows real ink in the full
//! reference. At HEAD the partial frame diverges from the full reference in the
//! un-covered band → RED.
//!
//! # AP#18 REVERT-REPLAY
//!
//! With the fix landed and these GREEN, reverting the
//! `contribute_group_opacity_ancestors` `child_group_opacity` arm alone
//! re-REDs `child_group_opacity_dirty_descendant_partial_matches_full`;
//! reverting the `compute_damage_set` `paint_overflow` inflate alone re-REDs
//! `focus_ring_lost_outer_band_partial_matches_full` +
//! `halo_change_outer_band_partial_matches_full`.
//!
//! DO NOT delete, `#[ignore]`, weaken, or invert these assertions while RED.
//!
//! # macOS-gated real-Skia readback
//!
//! Reads back real Skia pixels via `read_pixels`. v0.1 is macOS; CI is
//! macos-14. The whole file is `#![cfg(target_os = "macos")]`. Mirrors the
//! sibling witness `damage_group_opacity_promotes_to_ancestor_pixel.rs`.

#![deny(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Insets, Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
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
// test`/nextest run a binary's test fns as concurrent threads. Each test
// runs both arms inside ONE `#[test]` fn (sequential w.r.t. each other) AND
// the whole set→drive→restore window is guarded by this file-local lock; the
// prior process value is captured + RESTORED. Mirrors
// `damage_group_opacity_promotes_to_ancestor_pixel.rs`.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Geometry ───────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

// ── Skia surface helpers (identical contract to the p58-07 witness) ────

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

// ── Shared Root: places its single direct child at an absolute rect ────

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

// ── Generic color leaf (paints a solid signal-driven color) ────────────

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

// ====================================================================
// Gap #14 fixtures — CrossFade-like per-child group-opacity parent.
// ====================================================================

/// The faded ancestor's ABSOLUTE box (placed by `Root` + `CrossFadeLike`).
const CF_GROUP_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};
/// The dirty leaf's ABSOLUTE box: faded-group-local `(30,30)` 60×60 →
/// `(70,70)..(130,130)`, strictly INSIDE `CF_GROUP_RECT`.
const CF_LEAF_ABS_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(70.0, 70.0),
    size: Size {
        width: 60.0,
        height: 60.0,
    },
};
/// The fixed mid-fade opacity a `CrossFade` returns from
/// `child_group_opacity()` mid-animation (the exact channel + value shape).
const CF_OPACITY: f32 = 0.5;
const CF_GROUP_FILL: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);
const CF_LEAF_1: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const CF_LEAF_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

/// The FADED subtree the `CrossFadeLike` parent composites at `CF_OPACITY`.
/// It declares NO `Style::opacity` of its own (the fade arrives ONLY through
/// the parent's `child_group_opacity()` channel) and fills its WHOLE box with
/// `CF_GROUP_FILL`. The band of that fill OUTSIDE the dirty leaf's damage rect
/// is the load-bearing promotion observable: the parent's `push_layer(0.5)`
/// wraps THIS whole subtree, so the band is composited at 0.5 against the
/// backing. Without promoting the parent's faded region into the damage set
/// the partial multi-clip covers only the dirty leaf, the layer composites the
/// band against the STALE frame-1 backing, and the band diverges from a full
/// repaint. Mirrors the p58-07 `GroupOpacity` fixture, but the opacity is
/// supplied via the per-CHILD channel instead of `Style::opacity`.
struct FadedGroup {
    sizing: LayoutStyle,
    child_local_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl FadedGroup {
    fn new(
        child: Box<dyn Widget>,
        child_local_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(CF_GROUP_RECT.size.width))
                // NOTE: NO `opacity` here — the fade is supplied ONLY through
                // the PARENT's `child_group_opacity()` channel. (Opacity lives on
                // `Style`, not `LayoutStyle`; this fixture declares neither.)
                .with_height(Dimension::Px(CF_GROUP_RECT.size.height)),
            child_local_rect,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for FadedGroup {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(b, &Paint::Solid(CF_GROUP_FILL));
    }
}
impl Widget for FadedGroup {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FadedGroup"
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
            openapp_widget::OwnSize::Fixed(CF_GROUP_RECT.size),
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
            .with_own_size(CF_GROUP_RECT.size),
        )
    }
}

/// A CrossFade-like parent that composites its SINGLE child subtree
/// (`FadedGroup`) at a fixed mid-fade `CF_OPACITY` via the
/// `child_group_opacity()` channel — the exact shape `CrossFade` returns
/// mid-animation. It declares NO `Style::opacity` (so the damage walk's
/// `Style::opacity` arm NEVER sees the fade), paints nothing itself, and is a
/// full-bleed pass-through over its child.
struct CrossFadeLike {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl CrossFadeLike {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for CrossFadeLike {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CrossFadeLike {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CrossFadeLike"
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
            // Self-pin the box so the out-of-flow child re-stamp does not
            // collapse it on the re-solve.
            openapp_widget::OwnSize::Fixed(CF_GROUP_RECT.size),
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
        // Place the FadedGroup child at the parent-LOCAL origin (the parent is
        // itself placed at CF_GROUP_RECT by Root), filling the whole box.
        Some(
            StructuralPlacement::new(
                self.ids
                    .iter()
                    .map(|&id| {
                        StructuralChildPlacement::new(
                            id,
                            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                                    0.0, 0.0,
                                ),
                                size: CF_GROUP_RECT.size,
                            },
                        )
                    })
                    .collect(),
            )
            .with_own_size(CF_GROUP_RECT.size),
        )
    }
}

impl openapp_widget::__private::WidgetProbes for CrossFadeLike {
    /// The CrossFade channel: composite the single child subtree at the fixed
    /// mid-fade opacity. Returns `Some(CF_OPACITY)` for the registered child.
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32> {
        if self.ids.first().copied() == Some(child) {
            Some(CF_OPACITY)
        } else {
            None
        }
    }
}

fn build_child_group_opacity() -> (Runtime, Signal<Color>) {
    let leaf = ColorLeaf::new(CF_LEAF_1, 60.0, 60.0);
    let leaf_color = leaf.color.clone();
    // Leaf at FadedGroup-local (30,30) 60×60 → absolute (70,70)..(130,130),
    // inside the FadedGroup's (40,40)..(160,160) box.
    let faded = FadedGroup::new(
        Box::new(leaf),
        openapp_geo::space::Rect::new(30.0, 30.0, 60.0, 60.0),
    );
    // The CrossFadeLike parent wraps the FadedGroup and applies the fade to it.
    let parent = CrossFadeLike::new(Box::new(faded));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = Root::new(
        Box::new(parent),
        openapp_geo::space::Rect::new(
            CF_GROUP_RECT.origin.x,
            CF_GROUP_RECT.origin.y,
            CF_GROUP_RECT.size.width,
            CF_GROUP_RECT.size.height,
        ),
    );
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, leaf_color)
}

// ====================================================================
// Gap #16 fixtures — a leaf that paints a HALO outside `self.bounds` and
// declares its outset via `paint_overflow()`.
// ====================================================================

const HALO_LEAF_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(100.0, 70.0),
    size: Size {
        width: 80.0,
        height: 50.0,
    },
};
/// How far the halo paints OUTSIDE `bounds` (the focus-ring/shadow/dot
/// analogue). Larger than 1 so the un-inflated damage rect demonstrably
/// excludes it.
const HALO_OUTSET: f32 = 6.0;
const HALO_COLOR_1: Color = Color::rgba(0xE0, 0x10, 0x80, 0xFF);
const HALO_COLOR_2: Color = Color::rgba(0x10, 0xE0, 0x40, 0xFF);
const HALO_BODY: Color = Color::rgba(0x20, 0x80, 0xE0, 0xFF);
/// A pixel in the halo band OUTSIDE `bounds` (3px left of the left edge,
/// inside the 6px halo). Left edge x=100 → x=97 is in the band, y mid-leaf.
const HALO_OUTER_PROBE: (u32, u32) = (97, 95);

/// A leaf that paints (1) a solid `HALO_BODY` body across `bounds` and (2) a
/// halo ring (color `halo_color`) in the `HALO_OUTSET`-wide band OUTSIDE
/// `bounds` whenever `halo_on` is true. The halo is the focus-ring /
/// drop-shadow / status-dot analogue. It declares its overflow via
/// `paint_overflow()` — the production reader the `compute_damage_set` inflate
/// consults.
struct HaloLeaf {
    halo_color: Signal<Color>,
    halo_on: Signal<bool>,
    overflow: f32,
    size: Size,
}
impl HaloLeaf {
    fn new(halo_color: Color, halo_on: bool, overflow: f32) -> Self {
        Self {
            halo_color: Signal::new(halo_color),
            halo_on: Signal::new(halo_on),
            overflow,
            size: HALO_LEAF_RECT.size,
        }
    }
}
impl Renderable for HaloLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The halo: fill the OUTSET-inflated rect with the halo color first (so
        // the halo band lies OUTSIDE `bounds`), then overwrite the interior with
        // the fixed body — leaving only the `HALO_OUTSET`-wide ring visible.
        // Subscribe to both signals so a toggle/recolor dirties the leaf
        // (PaintOnly edge).
        if self.halo_on.get() {
            let outer = bounds.inset(-self.overflow);
            ctx.painter
                .fill_rect(outer, &Paint::Solid(self.halo_color.get()));
        }
        ctx.painter.fill_rect(bounds, &Paint::Solid(HALO_BODY));
    }
}
impl Widget for HaloLeaf {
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
        "HaloLeaf"
    }
    /// The production reader the fix adds + `compute_damage_set` inflates by.
    fn paint_overflow(&self) -> Insets {
        Insets::uniform(self.overflow)
    }
}

fn build_halo(
    halo_color: Color,
    halo_on: bool,
    overflow: f32,
) -> (Runtime, Signal<Color>, Signal<bool>) {
    let leaf = HaloLeaf::new(halo_color, halo_on, overflow);
    let color_sig = leaf.halo_color.clone();
    let halo_sig = leaf.halo_on.clone();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = Root::new(
        Box::new(leaf),
        openapp_geo::space::Rect::new(
            HALO_LEAF_RECT.origin.x,
            HALO_LEAF_RECT.origin.y,
            HALO_LEAF_RECT.size.width,
            HALO_LEAF_RECT.size.height,
        ),
    );
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, color_sig, halo_sig)
}

fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Drive a single arm to the post-change framebuffer. The PARTIAL arm renders
/// the post-change state via a baseline frame + a partial-repaint update over a
/// persistent surface (so the un-damaged region keeps its baseline pixels); the
/// FULL arm renders the post-change state in a single full frame. `mutate`
/// applies the localized change. Returns the post-change framebuffer.
#[allow(unsafe_code)]
fn drive_arm<B, M>(engaged: bool, build: B, mutate: M) -> Vec<u8>
where
    B: FnOnce() -> Runtime,
    M: FnOnce(),
{
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = build();
        let mut painter = fresh_painter();

        if engaged {
            // ── PARTIAL arm — faithful cross-frame persistence. ──
            //
            // Frame 1 (BASELINE warm-up): paint the INITIAL state with the
            // partial gate ENGAGED. This replicates the production reality that
            // the FIRST frame on a fresh surface is a full frame: the surface's
            // one-shot `needs_full_clear` arm (set by `with_existing` on every
            // `build_test_painter`) is consumed by this frame's
            // `clear_active_clip`, which fills the whole surface with the
            // baseline render. CRUCIAL: there is NO `snapshot_and_keep` /
            // `clear_whole` drain+build between this warm-up and frame 2 — a
            // drain+build re-arms `needs_full_clear`, and a re-armed flag makes
            // the next `clear_active_clip` DROP the damage clip (the first-frame
            // DstOver branch), so the widget walk would paint UN-clipped and the
            // partial-vs-full divergence this witness pins would be invisible.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            // Localized change (signals only — no painter touch, so the surface
            // is NOT rebuilt and `needs_full_clear` stays consumed).
            mutate();
            let _ = runtime.flush_signals();

            // Frame 2 (CHANGE, partial): the damage clip is now intact (the flag
            // was consumed by the warm-up), so a dirty widget's damage rect
            // confines the re-clear + repaint. The region OUTSIDE that rect
            // retains the baseline pixels from frame 1.
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            let (f2, p) = snapshot_and_keep(painter);
            drop(p);
            f2
        } else {
            // ── FULL reference arm. ──
            //
            // The full reference is "render the post-change state in ONE full
            // frame" — it needs no cross-frame persistence. Apply the change,
            // clear the whole surface to the SAME backdrop the partial arm's
            // warm-up DstOver-fills (`runtime.clear_color()` — the production
            // `begin_frame_into` whole-canvas clear contract), then paint once
            // with the gate DISABLED. Clearing the backdrop here is REQUIRED: a
            // gate-OFF frame never calls `clear_active_clip`, so without it the
            // off-widget background would stay transparent and mismatch the
            // partial arm's backdrop everywhere.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            mutate();
            let _ = runtime.flush_signals();
            let clear = runtime.clear_color();
            {
                let mut surface =
                    openapp_paint::test_support::drain_test_painter(painter).expect("drain");
                surface.canvas().clear(skia_safe::Color::from_argb(
                    clear.a(),
                    clear.r(),
                    clear.g(),
                    clear.b(),
                ));
                painter = openapp_paint::test_support::build_test_painter(surface);
            }
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);
            let (f2, p) = snapshot_and_keep(painter);
            drop(p);
            f2
        }
    })
}

#[allow(unsafe_code)]
fn run_locked<F: FnOnce() + std::panic::UnwindSafe>(body: F) {
    // Recover from a poisoned lock: each critical section RESTORES the env at
    // its end (below), so a prior test's panic-while-holding-the-lock leaves no
    // corrupt shared state — only the poison flag, which we deliberately clear.
    let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved = std::env::var(ENV_FLAG).ok();
    let result = std::panic::catch_unwind(body);
    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    // Drop the guard BEFORE re-raising so the unwind does not pass through the
    // held `MutexGuard` and poison the lock for the next test in this binary.
    drop(guard);
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

fn assert_byte_parity(p: &[u8], f: &[u8], ctx: &str) {
    assert_eq!(
        p.len(),
        f.len(),
        "framebuffer length mismatch ({} vs {})",
        p.len(),
        f.len()
    );
    if let Some((byte_idx, pp, ff)) = first_diff(p, f) {
        let pixel_idx = byte_idx / 4;
        let x = pixel_idx % (W as usize);
        let y = pixel_idx / (W as usize);
        panic!(
            "{ctx}: PARTIAL != FULL for the post-change state — first diff at byte {byte_idx} = \
             pixel ({x},{y}): partial={pp:?} full={ff:?}."
        );
    }
}

/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn clip_union_covers(&self, r: Rect) -> bool;
}
impl ClipReads for MockPainter {
    /// True iff the UNION of the recorded clip rects fully CONTAINS `r` (the
    /// runtime feeds DISJOINT rects to `clip_to_damage_rects`, so the promoted
    /// ancestor region may arrive as one coalesced rect or several pieces).
    fn clip_union_covers(&self, r: Rect) -> bool {
        // Single-rect fast path covers the coalesced case (the promoted
        // ancestor rect overlaps the leaf rect → DamageSet coalesces them into
        // one). A multi-rect union check is unnecessary for this fixture (the
        // leaf is strictly inside the ancestor, so promotion yields one rect ⊇
        // ancestor), but we still scan every rect for robustness.
        self.damage_rects().iter().any(|c| {
            c.origin.x <= r.origin.x + 0.5
                && c.origin.y <= r.origin.y + 0.5
                && c.origin.x + c.size.width >= r.origin.x + r.size.width - 0.5
                && c.origin.y + c.size.height >= r.origin.y + r.size.height - 0.5
        })
    }
}
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=child-group-opacity-channel-ancestor-promotion-enters-the-partial-repaint-damage-clip-for-a-dirty-descendant-inside-a-crossfade-faded-subtree
/// Gap #14: a dirty descendant INSIDE a subtree faded via the
/// `child_group_opacity()` channel (a mid-fade CrossFade) must promote the
/// faded ancestor's WHOLE region into the partial-repaint damage clip — so the
/// group layer (`save_layer_alpha_f`, sized to the active clip) composites
/// against the correctly-repainted backing rather than a stale one. Today the
/// damage walk's group-opacity promotion (`contribute_group_opacity_ancestors`)
/// consults ONLY a `Style::opacity < 1.0` ancestor, never the separate
/// `child_group_opacity` channel — so the multi-clip covers only the dirty
/// leaf. Observed band-aid-immune via a `MockPainter` capturing the rects fed
/// to `clip_to_damage_rects`: the recorded clip must COVER the faded ancestor's
/// `(40,40)..(160,160)` box, not just the leaf's `(70,70)..(130,130)`.
#[test]
#[allow(unsafe_code)]
fn child_group_opacity_dirty_descendant_promotes_ancestor_into_damage_clip() {
    on_main(|| {
        run_locked(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut runtime, leaf) = build_child_group_opacity();

                // Frame 1 (full, flag OFF) — registers bounds. Default is ON, so
                // OFF must be EXPLICIT.
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
                runtime.layout(VIEWPORT);
                {
                    let mut warmup = MockPainter::new();
                    runtime.paint(&mut warmup);
                }

                // Localized change: recolor the dirty leaf (PaintOnly edge).
                leaf.set(CF_LEAF_2);
                let _ = runtime.flush_signals();

                // Frame 2 (partial, flag ON) — capture the damage multi-clip.
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
                runtime.layout(VIEWPORT);
                let mut rec = MockPainter::new();
                runtime.paint(&mut rec);

                // Sanity: a clip WAS applied (partial repaint engaged — the dirty
                // leaf produced a non-empty, non-full damage set). Without this
                // the COVER assertion below could pass vacuously on a frame that
                // never clipped.
                assert!(
                    !rec.damage_rects().is_empty(),
                    "partial repaint did not engage: `clip_to_damage_rects` was never called for \
                     the dirty-leaf frame, so the damage-promotion gate cannot be observed."
                );

                // Sanity: the LEAF's own bounds are covered (the own-bounds
                // contribution always lands).
                assert!(
                    rec.clip_union_covers(CF_LEAF_ABS_RECT),
                    "the dirty leaf's own bounds {CF_LEAF_ABS_RECT:?} must be in the damage clip; \
                     recorded clip rects = {:?}",
                    rec.damage_rects()
                );

                // THE GATE: the faded ANCESTOR's whole region must be promoted
                // into the damage clip. RED today — `contribute_group_opacity_
                // ancestors` only promotes a `Style::opacity < 1.0` ancestor, and
                // the `CrossFadeLike` parent supplies its fade ONLY through
                // `child_group_opacity()`, so the ancestor is NOT promoted and the
                // clip covers only the leaf. Fix: extend the ancestor walk to ALSO
                // promote an ancestor whose `child_group_opacity(child_on_path) <
                // 1.0`.
                assert!(
                    rec.clip_union_covers(CF_GROUP_RECT),
                    "gap #14: the CrossFade-faded ANCESTOR's region {CF_GROUP_RECT:?} was NOT \
                     promoted into the partial-repaint damage clip (recorded clip rects = {:?}). A \
                     dirty descendant inside a `child_group_opacity < 1.0` subtree composites its \
                     group layer against a STALE backing for the un-promoted region — a torn \
                     partial-opacity frame. Fix: `contribute_group_opacity_ancestors` must ALSO \
                     promote an ancestor whose `child_group_opacity(child_on_path) < 1.0`, \
                     mirroring the `Style::opacity` promotion.",
                    rec.damage_rects()
                );
            });
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=paint_overflow-inflated-damage-rect-erases-a-focus-ring-halo-on-focus-loss-partial-equals-full
/// Gap #16 (focus-ring): a widget paints a ring OUTSIDE `bounds`; toggling it
/// OFF (focus lost) must repaint (erase) the ring band under partial repaint —
/// which requires `compute_damage_set` to inflate the dirty widget's damage
/// rect by `paint_overflow()`. Without it the ring band outside `bounds` stays
/// a STALE ghost.
#[test]
fn focus_ring_lost_outer_band_partial_matches_full() {
    on_main(|| {
        run_locked(|| {
            let halo_slot: RefCell<Option<Signal<bool>>> = RefCell::new(None);

            let run = |engaged: bool| -> Vec<u8> {
                drive_arm(
                    engaged,
                    || {
                        // Frame 1 paints the body WITH the ring ON.
                        let (rt, _color, halo) = build_halo(HALO_COLOR_1, true, HALO_OUTSET);
                        *halo_slot.borrow_mut() = Some(halo);
                        rt
                    },
                    || {
                        // Focus LOST → ring OFF. Dirties the leaf; the ring band
                        // outside `bounds` must be erased.
                        if let Some(halo) = halo_slot.borrow().clone() {
                            halo.set(false);
                        }
                    },
                )
            };

            let p = run(true);
            let f = run(false);

            // Non-vacuity: in the FULL reference the outer band is now the bare
            // background (ring erased), NOT still the ring color.
            let halo_raw = [HALO_COLOR_1.r(), HALO_COLOR_1.g(), HALO_COLOR_1.b(), 0xFF];
            let outer_full = px(&f, HALO_OUTER_PROBE.0, HALO_OUTER_PROBE.1);
            assert!(
                !rgb_within(outer_full, halo_raw, 3),
                "non-vacuity: the FULL-repaint outer band must be the erased background after \
                 focus loss, not still the ring color {halo_raw:?} (got {outer_full:?})."
            );

            // Stale-ghost gate: the partial band must match the full band.
            let outer_partial = px(&p, HALO_OUTER_PROBE.0, HALO_OUTER_PROBE.1);
            assert!(
                rgb_within(outer_partial, outer_full, 3),
                "stale-ghost gate (gap #16): the PARTIAL outer band (in the focus-ring band OUTSIDE \
                 `bounds`) must match the full repaint after focus loss; got \
                 partial={outer_partial:?} full={outer_full:?}. Without inflating the dirty \
                 widget's damage rect by `paint_overflow()` the ring band is excluded from the \
                 damage clip and the stale ghost ring survives."
            );

            assert_byte_parity(&p, &f, "gap #16 (focus-ring loss)");
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=paint_overflow-inflated-damage-rect-repaints-a-shadow-or-dot-halo-on-body-change-partial-equals-full
/// Gap #16 (shadow / status-dot analogue): a widget paints a halo OUTSIDE
/// `bounds`; RECOLORING the halo (e.g. an Avatar status dot changing presence
/// color, or a Dialog shadow re-tinting) must repaint the outer halo band under
/// partial repaint — which requires the `paint_overflow()` damage-rect inflate.
/// The halo stays ON across the change (it is present before + after), but its
/// COLOR changes, so the outer band's correct value genuinely differs between
/// frames and only a damage clip that covers the halo band reproduces it.
#[test]
fn halo_change_outer_band_partial_matches_full() {
    on_main(|| {
        run_locked(|| {
            let color_slot: RefCell<Option<Signal<Color>>> = RefCell::new(None);

            let run = |engaged: bool| -> Vec<u8> {
                drive_arm(
                    engaged,
                    || {
                        let (rt, color, _halo) = build_halo(HALO_COLOR_1, true, HALO_OUTSET);
                        *color_slot.borrow_mut() = Some(color);
                        rt
                    },
                    || {
                        if let Some(color) = color_slot.borrow().clone() {
                            color.set(HALO_COLOR_2);
                        }
                    },
                )
            };

            let p = run(true);
            let f = run(false);

            // Non-vacuity: in the FULL reference the outer band shows the NEW
            // halo color (the recolor took effect), NOT the old one.
            let new_raw = [HALO_COLOR_2.r(), HALO_COLOR_2.g(), HALO_COLOR_2.b(), 0xFF];
            let outer_full = px(&f, HALO_OUTER_PROBE.0, HALO_OUTER_PROBE.1);
            assert!(
                rgb_within(outer_full, new_raw, 3),
                "non-vacuity: the FULL-repaint outer halo band must show the NEW halo color \
                 {new_raw:?} (got {outer_full:?})."
            );

            let outer_partial = px(&p, HALO_OUTER_PROBE.0, HALO_OUTER_PROBE.1);
            assert!(
                rgb_within(outer_partial, outer_full, 3),
                "stale-ghost gate (gap #16): the PARTIAL outer halo band must match the full \
                 repaint after a halo recolor; got partial={outer_partial:?} full={outer_full:?}. \
                 Without the `paint_overflow()` damage-rect inflate the halo band is excluded from \
                 the damage clip and retains the stale previous halo color."
            );

            assert_byte_parity(&p, &f, "gap #16 (halo change)");
        });
    });
}
