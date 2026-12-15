//! **Scroll-offset partial-repaint correctness witness — a dirty widget
//! INSIDE a scrolled scroll-viewport (offset != 0) must repaint correctly
//! under partial repaint: the partial-repaint framebuffer is BYTE-IDENTICAL
//! to a FULL repaint of the same post-change state.**
//!
//! Re-pointed by card `container-opacity`: the fixture declares its group
//! opacity as `StyleProps.opacity` (the `Styled::opacity` property), the one
//! channel the runtime reads; the `Widget::style_override` overlay is retired.
//!
//! # The coverage gap this closes (bugs #2 + #15)
//!
//! `compute_damage_set` (`runtime.rs`) feeds RAW `self.bounds` /
//! `bounds_prev` into the partial-repaint multi-clip. For content under a
//! SCROLL VIEWPORT those bounds are committed OFFSET-FREE (anchored at the
//! viewport's top-left, the `shadow.rs::absolute_rects` contract), but
//! `paint_subtree` paints that content under `translate(-offset)` (the
//! `scroll_offset()` reader at the recursion site). So the damage clip is
//! built in WINDOW coords at the un-scrolled (ghost) band while the ink
//! lands at `bounds - offset` — clip and ink diverge by EXACTLY the scroll
//! offset. A dirty widget inside a scrolled `ScrollArea` then never
//! repaints / leaves stale pixels / the clip lands off-screen.
//!
//! D1 fixed the SYMMETRIC hit-test (`hit_test.rs` adds `+off` to the
//! pointer); the damage path was left UNMIRRORED. This witness pins the
//! damage-side mirror.
//!
//! The existing partial-vs-full witnesses
//! (`partial_repaint_changed_state_matches_full_repaint_inprocess.rs`,
//! `damage_group_opacity_promotes_to_ancestor_pixel.rs`,
//! `damage_inherited_change_repaints_out_of_bounds_descendant_pixel.rs`)
//! use STATIC `structural_placement` and NEVER place anything inside a
//! scroll viewport, so this regime is untested. This witness adds the
//! ScrollArea arm those omit.
//!
//! # The fixture (faithful to the production paint/damage contract)
//!
//! A `ScrollViewport` widget returns `Some(offset)` from the SAME
//! `scroll_offset()` trait method the real `ScrollArea` uses, and places
//! its single content child OFFSET-FREE at the content-space rect (the
//! `absolute_rects` anchoring). So `paint_subtree` clips to the viewport
//! and translates the content by `(-offset)` — exactly the production
//! scroll scope — and the content child's committed bounds carry NO offset.
//!
//! Two arms:
//!  - ARM A (own-bounds, bug #2): the dirty content child is a plain
//!    `ColorLeaf`. Its own `bounds_prev ∪ bounds_current` must map to
//!    window space (`bounds - offset`, clipped to the viewport) so the
//!    damage clip covers where the ink actually lands. A clean Sentinel leaf
//!    is parked at the leaf's RAW (un-mapped) ghost band — at HEAD the
//!    mis-located damage clip leaves the VISIBLE leaf band STALE (and would
//!    clear the wrong band).
//!  - ARM B (promoted node, bug #15): the dirty content child is wrapped in
//!    a group-opacity ancestor (`Style::opacity < 1.0`) ALSO inside the
//!    scroll viewport. The `contribute_group_opacity_ancestors` promotion
//!    helper must map the promoted ancestor's offset-free bounds to window
//!    space too, or the promoted rect lands at the un-scrolled ghost band.
//!
//! # The assertion
//!
//! For each arm: a PARTIAL-repaint render of the post-change state ==
//! a FULL-repaint reference of the same post-change state, BYTE-FOR-BYTE
//! over the whole framebuffer — with non-vacuity guards that the VISIBLE
//! (scrolled-into-view) leaf band actually shows the leaf and the clean
//! Sentinel shows its own color in the full reference. If the damage clip
//! ignores the scroll offset, the partial frame leaves the visible leaf
//! band STALE and the buffers diverge.
//!
//! # Persistent-surface contract (the multi-clip must BITE)
//!
//! `build_test_painter` arms the surface's one-shot `needs_full_clear` flag;
//! the runtime's engaged `clear_active_clip` consumes it on the FIRST frame,
//! escaping the damage clip to seed an opaque backdrop. To exercise the
//! partial-repaint clip RESTRICTING ink (not just persistence), the partial
//! render keeps ONE painter across both frames (NO drain/rebuild between
//! frames) and drives frame 1 ENGAGED so the flag is consumed there — so
//! frame 2's partial multi-clip genuinely bites, exactly as production
//! (`begin_frame_into` consumes the flag on frame 1). The FULL reference is
//! a single all-dirty engaged frame of a runtime whose leaf STARTS at the
//! post-change color.
//!
//! # Env-var hygiene (RULE 4) + macOS-gated real-Skia readback
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is captured + restored under a
//! file-local `ENV_LOCK`; each `#[test]` runs on the singleton main-thread
//! worker; pixels are read back from a real Skia raster surface via
//! `read_pixels`. v0.1 is macOS.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Content>;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf that paints a solid signal-driven color across its bounds.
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

/// A group-opacity wrapper: declares `Style::opacity < 1.0` so it brackets
/// its subtree (the p58-06 group layer) AND is promoted by
/// `contribute_group_opacity_ancestors`. Places its single child filling
/// its own bounds. Used by ARM B.
struct OpacityGroup {
    props: openapp_widget::StyleProps,
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl OpacityGroup {
    fn new(child: Box<dyn Widget>, opacity: f32, w: f32, h: f32) -> Self {
        Self {
            props: openapp_widget::StyleProps::default().with_opacity(opacity),
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(w))
                .with_height(Dimension::Px(h)),
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for OpacityGroup {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OpacityGroup {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "OpacityGroup"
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
        // Single child fills the group's own bounds (group placed at its
        // own rect by the viewport above; child placed RELATIVE to the
        // window-absolute group rect, which the viewport committed
        // offset-free — so the child is ALSO offset-free, like the group).
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, GROUP_CHILD_RECT))
                .collect(),
        ))
    }
}

/// A scroll viewport: returns `Some(offset)` from `scroll_offset()` (the
/// EXACT trait method the real `ScrollArea` uses), and places its single
/// content child OFFSET-FREE at the content-space rect (the
/// `absolute_rects` anchoring). `paint_subtree` then clips to the viewport
/// and translates the content by `(-offset)`.
struct ScrollViewport {
    sizing: LayoutStyle,
    offset: Point,
    content_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl ScrollViewport {
    fn new(
        content: Box<dyn Widget>,
        offset: Point,
        content_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
        w: f32,
        h: f32,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(w))
                .with_height(Dimension::Px(h)),
            offset,
            content_rect,
            inline: vec![content],
            ids: Vec::new(),
        }
    }
}
impl Renderable for ScrollViewport {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ScrollViewport {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ScrollViewport"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // The declared `children` viewport: the runtime clips to this
        // viewport's bounds and translates the content subtree by
        // (-offset). Non-zero so the bug is exercised.
        declare_scroll::<Self>(mount, self.offset);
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
        // Content child committed OFFSET-FREE at the content-space rect
        // (anchored at the viewport's top-left, like `absolute_rects`).
        // The (-offset) translate is applied by `paint_subtree`, NOT here.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, self.content_rect))
                .collect(),
        ))
    }
}

/// Root that places its children at explicit, disjoint screen rects via
/// `structural_placement`. Carries a fixed Px/Px Style so the ancestor
/// dirty-cascade stops here. Holds the scroll viewport PLUS a clean
/// `Sentinel` leaf positioned at the dirty scrolled-leaf's un-mapped GHOST
/// band (below the viewport) — the witness's bug-#2 detector.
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

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

// The scroll viewport occupies the TOP-LEFT, placed by Root at relative
// (20,20) (Root is at window (0,0)) → window-absolute [20,20,160,80]
// (device y 20..100). It is SHORTER than the content so the scrolled leaf's
// ghost band falls BELOW it.
const VIEWPORT_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 20.0),
        size: Size {
            width: 160.0,
            height: 80.0,
        },
    };
// Scroll DOWN by 100px. The content child is committed LOW in the scroll
// content (window-absolute y 120..180 — BELOW the viewport) and
// `paint_subtree` translates it by (-offset) so it actually INKS at device
// y 20..80 — inside the viewport (y 20..100). So the leaf's RAW committed
// (ghost) band y 120..180 is DISJOINT from where it really paints (y 20..80)
// AND falls BELOW the viewport, exactly where the clean Sentinel sits.
const SCROLL_OFFSET: Point = openapp_geo::space::Point::new(0.0, 100.0);
// The content child placed RELATIVE to its parent (placement rects
// ACCUMULATE from the root: viewport origin (20,20) + this relative origin).
// Relative (0,100) → window-absolute (20,120), size 140×60 → committed band
// y 120..180. Under (-100) translate it inks at device y 20..80 (in-viewport).
const CONTENT_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 100.0),
        size: Size {
            width: 140.0,
            height: 60.0,
        },
    };
// ARM B: the group's child is placed relative to the group at (0,0) and
// fills it exactly, so the leaf's ink covers the group's whole promoted
// damage region (no never-painted gap band).
const GROUP_CHILD_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 140.0,
            height: 60.0,
        },
    };
// The clean Sentinel leaf — a Root sibling of the viewport — placed at the
// dirty scrolled leaf's RAW committed (ghost) band, window-absolute
// [20,120,140,60] (BELOW the viewport). Root is at window (0,0) so this
// relative rect IS the absolute rect. It is NEVER recolored (clean), so a
// correct partial frame must leave it identical to a full repaint. At HEAD
// the mis-located damage clip (ghost band) wrongly CLEARS this Sentinel; the
// scroll-offset-folding fix moves the damage to the leaf's real device band
// (y 20..80) so the Sentinel is preserved. This is the bug-#2 own-bounds
// detector.
const SENTINEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 120.0),
        size: Size {
            width: 140.0,
            height: 60.0,
        },
    };

// A probe inside where the scrolled leaf ACTUALLY inks (device y 20..80,
// x 20..160) — inside the viewport.
const VISIBLE_PROBE: (u32, u32) = (90, 45);
// A probe inside the clean Sentinel (the ghost band, device y 120..180).
// A correct partial repaint leaves it equal to the full repaint; a broken
// one (ghost-band damage clip) wrongly clears it.
const GHOST_PROBE: (u32, u32) = (90, 150);

const LEAF_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const LEAF_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);
// The clean Sentinel's opaque color (distinct from leaf + clear).
const SENTINEL_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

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

/// `with_group` selects ARM A (false: plain leaf in the viewport) vs ARM B
/// (true: leaf wrapped in a group-opacity ancestor in the viewport).
/// `leaf_color0` is the leaf's INITIAL color (so the full-reference render
/// can start already at the post-change color in a single all-dirty frame).
fn build(with_group: bool, leaf_color0: Color) -> (Runtime, Signal<Color>) {
    let leaf = ColorLeaf::new(
        leaf_color0,
        CONTENT_RECT.size.width,
        CONTENT_RECT.size.height,
    );
    let leaf_signal = leaf.color.clone();

    let content: Box<dyn Widget> = if with_group {
        Box::new(OpacityGroup::new(
            Box::new(leaf),
            0.6,
            CONTENT_RECT.size.width,
            CONTENT_RECT.size.height,
        ))
    } else {
        Box::new(leaf)
    };

    let viewport = ScrollViewport::new(
        content,
        SCROLL_OFFSET,
        CONTENT_RECT,
        VIEWPORT_RECT.size.width,
        VIEWPORT_RECT.size.height,
    );
    // The clean Sentinel sibling at the dirty leaf's ghost band (below the
    // viewport). NEVER recolored — its persistence across the partial frame
    // is the bug-#2 own-bounds detector.
    let sentinel = ColorLeaf::new(
        SENTINEL_COLOR,
        SENTINEL_RECT.size.width,
        SENTINEL_RECT.size.height,
    );
    let root = Root::new(
        vec![Box::new(viewport), Box::new(sentinel)],
        vec![VIEWPORT_RECT, SENTINEL_RECT],
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, leaf_signal)
}

// ── Surface persistence + the `needs_full_clear` contract ─────────────
//
// `build_test_painter(surface)` ARMS the surface's one-shot
// `needs_full_clear` flag (`skia/surface.rs::with_existing` → `true`,
// because a caller-supplied surface may be a fresh transparent raster). The
// runtime's engaged `clear_active_clip` consumes that flag on the FIRST
// frame it runs, escaping the damage clip to seed an opaque backdrop. If we
// drained + REBUILT the painter between frames (the older
// `snapshot_and_keep` idiom), every frame's surface would be re-armed → the
// damage clip would be escaped EVERY frame and never actually restrict ink
// — masking the very bug under test. So the partial render keeps ONE painter
// across both frames (no rebuild) and drives frame 1 ENGAGED so the flag is
// consumed there; frame 2's partial multi-clip then genuinely bites,
// exactly as production (`begin_frame_into` consumes the flag on frame 1).

/// Read back a full RGBA snapshot from the painter WITHOUT rebuilding it
/// (consumes the painter; the surface is dropped after the read).
fn snapshot_final(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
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

/// FULL-repaint reference of the POST-CHANGE state: a fresh runtime whose
/// leaf STARTS at `LEAF_COLOR_2`, rendered in ONE all-dirty engaged frame.
/// The all-dirty first frame produces a full-repaint `DamageSet` (no
/// multi-clip) and `clear_active_clip` seeds the opaque backdrop — the
/// canonical "repaint everything for the post-change state". No persistence,
/// no gate toggling.
#[allow(unsafe_code)]
fn render_full_reference(with_group: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let (mut runtime, _leaf_signal) = build(with_group, LEAF_COLOR_2);
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        snapshot_final(painter)
    })
}

/// PARTIAL-repaint render of the same post-change state: frame 1 paints the
/// OLD leaf color (engaged — consumes `needs_full_clear`), then the leaf is
/// recolored and frame 2 is a partial-repaint frame over the SAME persistent
/// surface (NO painter rebuild, so the multi-clip bites). Returns frame 2.
#[allow(unsafe_code)]
fn render_partial(with_group: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let (mut runtime, leaf_signal) = build(with_group, LEAF_COLOR);
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — engaged. All-dirty → full-repaint set → no multi-clip;
        // `clear_active_clip` seeds the opaque backdrop AND consumes the
        // surface's `needs_full_clear` flag (so frame 2's partial clip bites).
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);

        // Localized change — recolor ONLY the leaf (the sentinel stays clean).
        leaf_signal.set(LEAF_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — partial repaint over the SAME persistent surface. The
        // damage multi-clip now restricts the clear + paint to the dirty
        // region. If that region ignores the scroll offset, the visible leaf
        // band is left stale and/or the wrong band is cleared → divergence.
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        snapshot_final(painter)
    })
}

fn run_arm(with_group: bool, arm_label: &str) {
    // Partial-repaint render of the post-change state (frame1 old + recolor +
    // frame2 partial over the persistent surface).
    let p = render_partial(with_group);
    // Full-repaint reference of the same post-change state (one all-dirty frame).
    let f = render_full_reference(with_group);

    // The per-window clear color the full-repaint reference fills the canvas
    // with (where no widget paints). Read from a throwaway runtime.
    let clear = {
        let rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(99).unwrap()));
        rt.clear_color()
    };
    let clear_rgb = [clear.r(), clear.g(), clear.b(), clear.a()];

    // ── Non-vacuity #1: the VISIBLE region (where the scrolled leaf ACTUALLY
    // inks, device y 20..80, inside the viewport) shows the leaf in the
    // full-repaint reference — NOT the clear color. For ARM A it is the exact
    // new color; for ARM B it is a 0.6 blend, so we only assert it is
    // non-clear. Proves the scroll translate really moved the leaf into view.
    let vis = px(&f, VISIBLE_PROBE.0, VISIBLE_PROBE.1);
    assert!(
        !rgb_within(vis, clear_rgb, 3),
        "[{arm_label}] non-vacuity: the VISIBLE scrolled leaf band must show the leaf (not the \
         clear color) in the post-change full-repaint frame; got {vis:?} (clear={clear_rgb:?})"
    );
    if !with_group {
        assert!(
            rgb_within(
                vis,
                [LEAF_COLOR_2.r(), LEAF_COLOR_2.g(), LEAF_COLOR_2.b(), 0xFF],
                3
            ),
            "[{arm_label}] non-vacuity: the VISIBLE opaque leaf must show the NEW color in the \
             post-change full-repaint frame; got {vis:?}"
        );
    }

    // ── Geometry guard: the clean SENTINEL (at the dirty leaf's RAW un-mapped
    // ghost band, device y 120..180, BELOW the viewport) shows its OWN opaque
    // color in BOTH frames of the FULL reference (it is never recolored, so a
    // full repaint always paints it). This pins the bug-#2 detector: the
    // Sentinel occupies exactly the band a scroll-offset-IGNORING damage clip
    // would target, so a broken partial frame wrongly CLEARS it (→ clear
    // color, diverging from full).
    let sentinel_rgb = [
        SENTINEL_COLOR.r(),
        SENTINEL_COLOR.g(),
        SENTINEL_COLOR.b(),
        0xFF,
    ];
    let ghost_full = px(&f, GHOST_PROBE.0, GHOST_PROBE.1);
    assert!(
        rgb_within(ghost_full, sentinel_rgb, 3),
        "[{arm_label}] geometry guard: the clean Sentinel (ghost band) must show its own color in \
         the full-repaint frame; got {ghost_full:?} (sentinel={sentinel_rgb:?})"
    );

    // THE invariant: partial == full, byte-for-byte. If the damage clip
    // ignores the scroll offset, the partial frame leaves the visible leaf
    // band stale (clip at the wrong, un-scrolled position) and diverges.
    assert_eq!(
        p.len(),
        f.len(),
        "[{arm_label}] framebuffer length mismatch ({} vs {})",
        p.len(),
        f.len()
    );
    if let Some((byte_idx, pp, ff)) = first_diff(&p, &f) {
        let pixel_idx = byte_idx / 4;
        let x = pixel_idx % (W as usize);
        let y = pixel_idx / (W as usize);
        panic!(
            "[{arm_label}] PARTIAL != FULL for a dirty widget INSIDE a scrolled viewport — first \
             diff at byte {byte_idx} = pixel ({x},{y}): partial={pp:?} full={ff:?}. The \
             partial-repaint damage clip ignored the scroll offset: the content is committed \
             offset-free but painted under translate(-offset), so the multi-clip landed at the \
             un-scrolled ghost band while the ink lands at bounds-offset. Fold the enclosing \
             scroll-viewport offset into every contributed damage rect (the inverse of paint's \
             translate(-off), mirroring hit_test's +off)."
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-damage-folds-enclosing-scroll-offset
/// ARM A (bug #2) — a dirty plain leaf inside a scrolled viewport: partial
/// == full. Pins the own-bounds damage path's scroll-offset fold.
#[test]
#[allow(unsafe_code)]
fn damage_partial_matches_full_for_dirty_leaf_under_scroll_offset() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();
        let result =
            std::panic::catch_unwind(|| run_arm(/* with_group = */ false, "ARM A own-bounds"));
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

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-group-opacity-promotion-folds-enclosing-scroll-offset
/// ARM B (bug #15) — a dirty leaf wrapped in a group-opacity ancestor,
/// BOTH inside a scrolled viewport: partial == full. Pins the
/// `contribute_group_opacity_ancestors` promotion helper's scroll-offset
/// fold (the promoted ancestor rect must map to window space too).
#[test]
#[allow(unsafe_code)]
fn damage_partial_matches_full_for_promoted_group_under_scroll_offset() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();
        let result = std::panic::catch_unwind(|| {
            run_arm(/* with_group = */ true, "ARM B promoted-group")
        });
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

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
