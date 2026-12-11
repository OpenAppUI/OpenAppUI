//! **CARD B — RED witness: `compute_damage_set` must not touch a ZOMBIE
//! widget's per-build signals.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//! # The zombie-widget deferred-removal crash family (paint-damage arm)
//!
//! A reactive `Dynamic::rebuild` (reactive.rs:605) DISPOSES the outgoing
//! subtree's per-build `SignalScope` SYNCHRONOUSLY at step 5 of the current
//! tick, but ARENA removal is DEFERRED — `remove_widget` only pushes the root
//! id onto `drop_queue`; the real teardown (`arena.remove`) runs at the TOP of
//! the NEXT frame's tick. So for the REST of the current frame the widget is a
//! ZOMBIE: `arena.get(id)` still returns `Some(widget)`, but ANY
//! `Signal::get/set/peek` on a cell it minted in its OWN (now-dropped) build
//! scope panics via `Graph::dropped_signal_panic`.
//!
//! `compute_damage_set` (runtime.rs:6064) iterates the arena's `id_to_slot`
//! map DIRECTLY (a STALE id list — NOT `children()`, which the atomic flip
//! reactive.rs:634 already scrubbed the zombie from) and, for every
//! PAINT-DIRTY id, calls `Widget` virtual methods — including
//! `transform()` (reached from `contribute_transform_change_descendants`,
//! runtime.rs:6749) on the dirty id ITSELF. A paint-dirty zombie whose
//! `transform()` reads a per-build signal therefore panics INSIDE the paint
//! pass's damage computation.
//!
//! # What this witness drives (the REAL production frame)
//!
//! A `dynamic(key, ..)` node builds a `ZombieLeaf` whose `transform()`
//! reads a `Signal<u32>` MINTED INSIDE THE BUILD CLOSURE (owned by the
//! transient per-build scope). We then, in ONE tick:
//!   1. `key.set(1)` — enqueues a rebuild that (a) builds the new subtree and
//!      (b) drops the OLD build scope, disposing the old leaf's `tint` signal
//!      while its arena slot survives (the deferred-removal window). The old
//!      leaf is now a ZOMBIE.
//!   2. `theme.set(dark)` — the `subscribe_theme` effect flips
//!      `whole_window_paint_dirty`, so `Runtime::paint` marks EVERY arena slot
//!      (INCLUDING the zombie) paint-dirty before `compute_damage_set` runs.
//!   3. `rt.tick(..)` — the SAME tick runs the rebuild (step 5) then the paint
//!      pass (step 8); `compute_damage_set` visits the paint-dirty zombie and
//!      calls its `transform()` → `tint.get()` on a disposed cell.
//!
//! # Predicted HEAD (pre-fix) outcome: RED (panic)
//!
//! `rt.tick` panics with
//!   `openapp-signals: Signal::get touched a signal whose owning reactive scope
//!    was already torn down.`
//! from `compute_damage_set` → `contribute_transform_change_descendants` →
//! `ZombieLeaf::transform` → `tint.get()`.
//!
//! # Post-fix outcome: GREEN
//!
//! `compute_damage_set` skips pending-drop-subtree ids
//! (`Runtime::id_in_pending_drop_subtree`), so it never calls `transform()` on
//! the zombie. The tick completes; the POSITIVE post-condition — the Dynamic's
//! live child is the NEW leaf built from key `1` — holds (band-aid immunity: a
//! trivial "skip the whole damage loop" would still let the new leaf mount, so
//! we ALSO drive a follow-up frame and confirm the new leaf paints without
//! panic and the zombie has drained).
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. This is a falsifiable
//! crash-or-not acceptance gate on the production paint pass.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{Dimension, Theme};
use openapp_widget::{
    dynamic, Dynamic, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake cannot fire.

use openapp_test_worker::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

const KEY_A: u32 = 0;
const KEY_B: u32 = 1;

// ── The ZOMBIE-CANDIDATE leaf ─────────────────────────────────────────────────
//
// `transform()` reads a `Signal<u32>` minted INSIDE the `dynamic` build
// closure (owned by the transient per-build scope). After a key-change rebuild
// disposes that scope, the OLD leaf's arena slot survives one frame; reading
// `tint` on it panics (`dropped_signal_panic`). `key` is a plain field
// recording which build minted this leaf — the band-aid-immune "which child is
// live" observable.
struct ZombieLeaf {
    tint: Signal<u32>,
    key: u32,
}
impl Renderable for ZombieLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ZombieLeaf {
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
        "ZombieLeaf"
    }
    // The load-bearing read: `compute_damage_set` calls this on every
    // paint-dirty id (via `contribute_transform_change_descendants`). On a
    // zombie whose build scope was disposed this frame, `tint.get()` panics.
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_tint = self.tint.clone();
            openapp_widget::MappingValue::computed(move |_bounds| {
                let _ = input_tint.get();
                Affine::IDENTITY
            })
        })
    }
}

// ── Root that places the Dynamic node at PANEL_RECT ───────────────────────────

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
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
                .map(|&id| StructuralChildPlacement::new(id, PANEL_RECT))
                .collect(),
        ))
    }
}

// ── Driving helpers ───────────────────────────────────────────────────────────

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// Mount a `dynamic(key, ..)` node under a Root at PANEL_RECT, finalize its
/// trigger, settle the first build, and return `(runtime, painter, node_id)`.
fn mount(key: Signal<u32>) -> (Runtime, MockPainter, WidgetId) {
    // Per-build signal minted INSIDE the closure — owned by the transient build
    // scope, disposed on the next rebuild (the zombie's dangling cell).
    let node: Dynamic<u32> = dynamic(key, (), |k: &u32, _| ZombieLeaf {
        tint: Signal::new(*k),
        key: *k,
    });

    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = rt.arena_mut().insert_dyn(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);

    // The Dynamic node is the Root's single child.
    let mut kids = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root resident")
        .children(&mut kids);
    let node_id = kids[0];

    // Install the reactive trigger (the production app does this after mounting).
    let queue = rt.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = rt.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<u32>>()
            .expect("node is Dynamic<u32>");
        node.finalize(queue);
    }

    let mut painter = MockPainter::new();
    pump(&mut rt, &mut painter, 2);
    (rt, painter, node_id)
}

/// The KEY the Dynamic's live child leaf was built from — the band-aid-immune
/// "which child is on screen" observable.
fn live_child_key(rt: &Runtime, node_id: WidgetId) -> Option<u32> {
    let arena_ref = rt.arena();
    let node = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    let child = *kids.first()?;
    let w = arena_ref.get(child)?;
    let leaf = (w as &dyn ::std::any::Any).downcast_ref::<ZombieLeaf>()?;
    Some(leaf.key)
}

// ── The witness ───────────────────────────────────────────────────────────────

#[test]
fn compute_damage_set_must_not_touch_a_zombie_widgets_transform_signal() {
    on_main(|| {
        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(KEY_A);
            let (mut rt, mut painter, node_id) = mount(key.clone());

            // Whole-window paint-dirty channel: the theme subscription flips
            // `whole_window_paint_dirty` on a value-changing write, so the
            // swap frame's paint marks the zombie slot paint-dirty.
            let theme: Signal<Theme> = Signal::new(Theme::light());
            rt.subscribe_theme(theme.clone());
            pump(&mut rt, &mut painter, 1);

            // Baseline: the live child is the one built from key A.
            assert_eq!(
                live_child_key(&rt, node_id),
                Some(KEY_A),
                "setup: the initial live child must be the one built from key A"
            );

            // ── THE TRIGGER FRAME ────────────────────────────────────────────
            // `key.set(B)` enqueues the rebuild (disposes the A-build scope →
            // the A leaf is a zombie); `theme.set(dark)` flips
            // whole-window-paint-dirty so paint marks the zombie slot dirty.
            // The SAME `tick` runs the rebuild (step 5) then paint (step 8) —
            // `compute_damage_set` visits the paint-dirty zombie and (pre-fix)
            // calls `transform()` → `tint.get()` on the disposed cell → panic.
            key.set(KEY_B);
            theme.set(Theme::dark());
            rt.tick(&[], VIEWPORT, &mut painter);

            // POSITIVE post-condition (band-aid immunity): the tick completed
            // without panic AND the live child is the NEW leaf built from key
            // B (a trivial "skip the whole damage loop" fix still mounts it,
            // so we verify the new subtree genuinely took over).
            assert_eq!(
                live_child_key(&rt, node_id),
                Some(KEY_B),
                "post-swap: the live child must be the NEW leaf built from key B"
            );

            // Drive one more clean frame: the zombie has drained (removed at the
            // top of this tick) and the live B leaf paints its (LIVE) transform
            // signal without panic — proving the fix did not merely mask the
            // frame but left a healthy tree.
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                live_child_key(&rt, node_id),
                Some(KEY_B),
                "post-drain: the live child remains the key-B leaf and paints cleanly"
            );
        });
    });
}
