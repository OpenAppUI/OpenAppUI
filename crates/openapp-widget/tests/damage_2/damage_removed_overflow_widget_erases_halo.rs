//! **Removed-widget HALO RED witness** — a removed widget that paints
//! OUTSIDE its `bounds` (focus ring / drop shadow / status dot, declared
//! via `Widget::paint_overflow()`) must have its OVERFLOW HALO erased
//! under partial repaint, not just its `bounds` box.
//!
//! # The defect this witness pins
//!
//! `Runtime::compute_damage_set` has two damage sources:
//!   - the LIVE-dirty path inflates a dirty widget's contributed rect by
//!     `Widget::paint_overflow()` (so its halo band re-enters the damage
//!     set), and
//!   - the REMOVED-widget erasure path pushes the surviving `bounds_prev`
//!     rect for a widget that is gone from the arena.
//!
//! Pre-fix the erasure path pushed the BARE `bounds_prev` rect with NO
//! overflow inflate. A removed overflowing widget (focus ring / drop
//! shadow / status dot) therefore left its ~Npx halo band as a stale
//! ghost under engaged partial repaint: the damage clip covered the box
//! but not the halo, so `clear_active_clip` never erased the halo pixels
//! and the retained offscreen kept them.
//!
//! # The mechanism the fix greens on
//!
//! `snapshot_bounds_prev` now caches each live widget's
//! `paint_overflow()` alongside its bounds; the erasure path inflates
//! the vacated rect by that cached overflow (via the SAME
//! `inflate_by_overflow` the live-dirty path uses). A non-overflowing
//! removed widget caches nothing ⇒ identity inflate ⇒ byte-identical
//! bare rect.
//!
//! # Band-aid-immune observable (recording painter)
//!
//! `MockPainter`'s `damage_clips` channel captures the rects passed to the
//! production `clip_to_damage_rects` on the engaged removal frame. The
//! test asserts a recorded clip rect COVERS the removed widget's
//! INFLATED bounds (bounds outset by the overflow), NOT merely its bare
//! bounds. RED at HEAD: the clip covers only the bare box, so the
//! inflated-rect-cover assertion fails. GREEN after: the clip covers the
//! halo. AP#18: dropping the overflow inflate on the erasure path
//! re-REDs it.
//!
//! A complementary control proves the assertion is non-trivial: a
//! removed NON-overflowing widget's clip covers exactly its bare bounds
//! (no spurious inflate).
//!
//! DO NOT delete / DO NOT `#[ignore]`.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton main-thread worker (signal-runtime affinity) ─────────────

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn engaged_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Geometry ───────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// The removable widget's bounds box (80×80) placed at the LEFT.
const REMOVABLE_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(40.0, 60.0),
        size: Size {
            width: 80.0,
            height: 80.0,
        },
    };

/// The overflow outset the removable widget declares (a drop-shadow /
/// focus-ring scale halo). Large enough that "covers the inflated rect"
/// is a strictly stronger assertion than "covers the bare bounds".
const OVERFLOW: f32 = 12.0;

// ── Fixture widgets ─────────────────────────────────────────────────────

/// A leaf that paints a solid color AND declares a positive
/// `paint_overflow()` — modeling a focus-ring / drop-shadow widget.
struct OverflowLeaf {
    color: Color,
    size: Size,
    overflow: f32,
}
impl OverflowLeaf {
    fn new(color: Color, w: f32, h: f32, overflow: f32) -> Self {
        Self {
            color,
            size: Size {
                width: w,
                height: h,
            },
            overflow,
        }
    }
}
impl Renderable for OverflowLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for OverflowLeaf {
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
        "OverflowLeaf"
    }
    fn paint_overflow(&self) -> Insets {
        Insets::uniform(self.overflow)
    }
}

/// Root that places its single child at an explicit screen rect via the
/// post-solve structural-placement hook, with a fixed Px/Px style so a
/// child removal does not cascade layout-dirty to the whole viewport.
struct Root {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(
        child: Box<dyn Widget>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            child_rect: rect,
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

fn build_runtime(raw: u64, overflow: f32) -> (Runtime, WidgetId) {
    let leaf = OverflowLeaf::new(
        Color::rgba(0x20, 0x40, 0xE0, 0xFF),
        REMOVABLE_RECT.size.width,
        REMOVABLE_RECT.size.height,
        overflow,
    );
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let root = Root::new(Box::new(leaf), REMOVABLE_RECT);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, root_id)
}

fn child_ids(runtime: &Runtime, root_id: WidgetId) -> Vec<WidgetId> {
    let mut kids: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    kids
}

// ── Recording painter (band-aid-immune clip observer) ───────────────────

use openapp_paint::test_support::mock::MockPainter;
/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn any_clip_covers(&self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> bool;
}
impl ClipReads for MockPainter {
    /// True iff some recorded clip rect fully CONTAINS `r` (within 0.5px).
    // The root fixture has identity mapping; native clips are compared against committed expected damage.
    fn any_clip_covers(&self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> bool {
        self.damage_rects().iter().any(|c| {
            let cx0 = c.origin.x;
            let cy0 = c.origin.y;
            let cx1 = c.origin.x + c.size.width;
            let cy1 = c.origin.y + c.size.height;
            let rx0 = r.origin.x;
            let ry0 = r.origin.y;
            let rx1 = r.origin.x + r.size.width;
            let ry1 = r.origin.y + r.size.height;
            cx0 <= rx0 + 0.5 && cy0 <= ry0 + 0.5 && cx1 >= rx1 - 0.5 && cy1 >= ry1 - 0.5
        })
    }
}
/// Drive: build fixture, full paint (registers bounds + caches overflow),
/// remove the leaf + drain, lay out, then paint a SECOND frame (flag ON)
/// through a fresh `MockPainter`. Returns the recorder + the removed
/// leaf's surviving `bounds_prev` rect.
#[allow(unsafe_code)]
fn drive_removal_frame(
    raw: u64,
    overflow: f32,
) -> (
    MockPainter,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let saved = std::env::var(ENV_FLAG).ok();
    let scope = SignalScope::new();
    let out = scope.run(|| {
        let (mut runtime, root_id) = build_runtime(raw, overflow);

        // Frame 1 (flag OFF): full paint — registers bounds AND snapshots
        // the leaf's paint_overflow into overflow_prev (while live).
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        {
            let mut warmup = MockPainter::new();
            runtime.paint(&mut warmup);
        }

        let kids = child_ids(&runtime, root_id);
        assert_eq!(kids.len(), 1, "fixture: root must register one child");
        let leaf_id = kids[0];

        // Remove the leaf (deferred-drop drain) → it is gone from the
        // arena, so its paint_overflow() is unreachable at erasure time.
        runtime.remove_widget(leaf_id);
        runtime.drain_drop_queue_for_test_support();
        assert!(
            runtime.arena().get(leaf_id).is_none(),
            "post-drain: leaf must be gone from the arena"
        );

        // Frame 2: lay out, capture surviving bounds_prev BEFORE paint.
        runtime.layout(VIEWPORT);
        let bounds_prev = runtime
            .bounds_prev_for_test_support(leaf_id)
            .expect("removed leaf's bounds_prev must survive one frame post-removal");

        // Frame 2 observed through a recorder, flag ON (engaged).
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let mut recorder = MockPainter::new();
        runtime.paint(&mut recorder);

        (recorder, bounds_prev)
    });
    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    out
}

/// Inflate a rect symmetrically by `outset` (mirrors
/// `Runtime::inflate_by_overflow`: grow each edge OUT by `outset`).
fn inflate<S>(rect: openapp_geo::space::Rect<S>, outset: f32) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(rect.origin.x - outset, rect.origin.y - outset),
        size: Size {
            width: rect.size.width + 2.0 * outset,
            height: rect.size.height + 2.0 * outset,
        },
    }
}

/// **HALO RED witness.** A removed OVERFLOWING widget's erasure damage
/// clip must COVER its bounds inflated by `paint_overflow()` — not just
/// the bare bounds box — so the halo band (focus ring / shadow / dot) is
/// erased under partial repaint.
#[test]
fn removed_overflowing_widget_erasure_clip_covers_inflated_halo() {
    on_main(|| {
        let (rec, bounds_prev) = drive_removal_frame(101, OVERFLOW);

        // The engaged removal gate must have fired.
        assert!(
            !rec.damage_rects().is_empty(),
            "ENGAGED removal: clip_to_damage_rects must fire when removal is the only damage \
             source — recorder saw ZERO clip rects."
        );

        // PRE: a clip rect covers the BARE bounds (true at HEAD too — the
        // bare-rect erasure already covers the box). This guards the
        // fixture: the removal genuinely damages the box.
        assert!(
            rec.any_clip_covers(bounds_prev),
            "fixture: the damage clip must at least cover the removed leaf's bare bounds {:?}; \
             recorded clip rects = {:?}",
            bounds_prev,
            rec.damage_rects()
        );

        // BINDING: a clip rect must cover the INFLATED bounds (bounds +
        // OVERFLOW halo). RED at HEAD — the erasure path pushed the bare
        // bounds_prev rect with no overflow inflate, so the clip stops at
        // the box edge and the halo is left as a stale ghost.
        let inflated = inflate(bounds_prev, OVERFLOW);
        assert!(
            rec.any_clip_covers(inflated),
            "REMOVED-WIDGET HALO: the erasure damage clip must COVER the removed widget's \
             bounds inflated by paint_overflow() ({OVERFLOW}px) = {inflated:?}, so the \
             focus-ring / drop-shadow / status-dot halo band is erased under partial repaint. \
             Recorded clip rects = {:?}. RED at HEAD: the erasure path pushes the bare \
             bounds_prev rect with NO overflow inflate.",
            rec.damage_rects()
        );
    });
}

/// CONTROL — a removed NON-overflowing widget's clip covers exactly its
/// bare bounds and does NOT spuriously inflate. Proves the fix keys on
/// the cached overflow (a default-0.0 widget gets the identity inflate).
#[test]
fn removed_non_overflowing_widget_erasure_clip_is_not_spuriously_inflated() {
    on_main(|| {
        let (rec, bounds_prev) = drive_removal_frame(102, 0.0);

        assert!(
            !rec.damage_rects().is_empty(),
            "ENGAGED removal (control): clip_to_damage_rects must fire."
        );
        // Covers the bare bounds.
        assert!(
            rec.any_clip_covers(bounds_prev),
            "control: the clip must cover the bare bounds {bounds_prev:?}; rects = {:?}",
            rec.damage_rects()
        );
        // Does NOT cover a generously-inflated rect — a default-0.0
        // overflow must NOT enlarge the erasure rect (regression fence for
        // the static-placement / byte-parity damage suite). A clip that
        // covered bounds+12px here would mean the fix inflates
        // unconditionally instead of by the cached per-id overflow.
        let over_inflated = inflate(bounds_prev, OVERFLOW);
        assert!(
            !rec.any_clip_covers(over_inflated),
            "control: a NON-overflowing removed widget's erasure clip must NOT cover the \
             {OVERFLOW}px-inflated rect {over_inflated:?} — the inflate must be the cached \
             per-id overflow (0.0 ⇒ identity), not an unconditional outset. rects = {:?}",
            rec.damage_rects()
        );
    });
}
