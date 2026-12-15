//! **Over-damage NARROWING RED witness — a `LayoutAffecting` content
//! change that does NOT move any widget's measured bounds must produce a
//! LOCALIZED `DamageSet`, NOT a full-window repaint.**
//!
//! # The bug this pins (root-caused, high confidence)
//!
//! `Text` status labels are bound to derived signals and read their
//! content DURING the layout reconcile under the per-widget
//! `LayoutAffecting` tracking guard — so a content change takes the
//! `LayoutAffecting` arm. On each write, `ancestor_walk_for_layout`
//! TODAY calls `mark_layout` (which flips `paint_dirty`) on EVERY
//! intrinsic-sized ancestor up to the window-sized ROOT (an all-`Auto`
//! tree never hits the fixed-`Px×Px` fence). `compute_damage_set` then
//! contributes the ROOT's bounds (~the whole window) → the
//! `DamageSet::add` Limit-3 area sum trips the 80% `FULL_REPAINT_THRESHOLD`
//! → `is_full_repaint()` → partial repaint NEVER engages → every widget
//! repaints every keystroke.
//!
//! The defect: the content change did NOT change ANY widget's measured
//! size, so NOTHING actually moved — yet the whole window is invalidated.
//!
//! # The scene
//!
//! An all-`Auto` chain (`Root[Auto] > Mid[Auto] > leaf`) inside a
//! window-sized viewport. The leaf reads a `LayoutAffecting` `Signal<u32>`
//! on its measure surfaces but returns a CONSTANT size regardless of the
//! value — so a write triggers the full `LayoutAffecting` cascade
//! (`mark_layout` on the leaf + `ancestor_walk_for_layout` to the root)
//! WITHOUT changing any bounds. This is the canonical "content changed,
//! size did not" keystroke shape (the playground's "Length N" label that
//! happens not to change width).
//!
//! # The observable
//!
//! After the write + `layout` + `paint`, the `DamageSet`:
//!   (1) is NOT `is_full_repaint()` (read via the trace `full_repaint`
//!       flag captured from the `paint::damage_rect` event), AND
//!   (2) its bounding box is FAR smaller than the window (localized to
//!       the small leaf subtree, well under, say, 25% of either axis).
//!
//! RED today: the ancestor cascade paints the window-sized root →
//! full-window damage. GREEN after the paint-cascade decouple
//! (`mark_layout_only` for ancestors) + the commit-walk paint-on-bounds-
//! change (which re-marks NO ancestor because nothing moved).
//!
//! # SEAM-TEST-TAXONOMY kind: mechanism-witness (no-size-change content
//! edit → localized damage, not full-window collapse).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A small leaf that SUBSCRIBES to a `LayoutAffecting` `Signal<u32>` on
/// its measure surfaces (so a write fires the full `LayoutAffecting`
/// ancestor cascade) but returns a CONSTANT size regardless of the value
/// — modelling a status label whose text changed without changing its
/// measured width.
const LEAF_W: f32 = 80.0;
const LEAF_H: f32 = 20.0;
struct ConstSizeReader {
    n: Signal<u32>,
}
impl Renderable for ConstSizeReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ConstSizeReader {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ConstSizeReader"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let _ = self.n.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: LEAF_H,
        }))
    }
}

/// An all-`Auto` container (no style override → Auto×Auto → the
/// ancestor-walk intrinsic-dep check CONTINUES through it). Mirrors the
/// playground's all-Auto tree where the cascade reaches the window root.
struct AutoContainer {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl AutoContainer {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for AutoContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AutoContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "AutoContainer"
    }
    // No `layout_style()` override → Auto×Auto → intrinsic-dep = true → the
    // ancestor-walk continues through this node (today marking it
    // paint_dirty; after the fix marking it layout-only).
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
}

const VIEWPORT: Size = Size {
    width: 1200.0,
    height: 800.0,
};

/// Pull the `full_repaint` flag + `w`/`h` from the last
/// `paint::damage_rect` trace event.
fn last_damage(records: &[openapp_trace::TraceRecord]) -> Option<(f64, f64, bool)> {
    let ev = records
        .iter()
        .rev()
        .find(|r| r.name == "paint::damage_rect")?;
    let mut w = None;
    let mut h = None;
    let mut full = None;
    for (k, v) in &ev.fields {
        match (k.as_str(), v) {
            ("w", OwnedFieldValue::F64(n)) => w = Some(*n),
            ("h", OwnedFieldValue::F64(n)) => h = Some(*n),
            ("full_repaint", OwnedFieldValue::U64(n)) => full = Some(*n != 0),
            _ => {}
        }
    }
    Some((w?, h?, full?))
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=no-size-change-content-edit-yields-localized-damage
#[test]
fn no_size_change_edit_yields_localized_not_full_window_damage() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let n = Signal::new(0u32);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Root[Auto] > Mid[Auto] > leaf(ConstSizeReader).
            let leaf = ConstSizeReader { n: n.clone() };
            let mid = AutoContainer::new(vec![Box::new(leaf)]);
            let root = AutoContainer::new(vec![Box::new(mid)]);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Resolve ids.
            let mut buf: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut buf);
            let mid_id = buf[0];
            buf.clear();
            runtime.arena().get(mid_id).unwrap().children(&mut buf);
            let leaf_id = buf[0];

            // ── Frame 1: layout + paint.
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let leaf_bounds_1 = runtime
                .bounds_for_test_support()
                .get(leaf_id)
                .expect("leaf bounds frame 1");

            // ── Frame 2: a LayoutAffecting write that does NOT change the
            //    leaf's measured size (the canonical "label text changed,
            //    width didn't" keystroke).
            n.set(1u32);
            let _ = runtime.flush_signals();
            runtime.layout(VIEWPORT);

            // Premise: nothing moved.
            let leaf_bounds_2 = runtime
                .bounds_for_test_support()
                .get(leaf_id)
                .expect("leaf bounds frame 2");
            assert!(
                (leaf_bounds_2.origin.x - leaf_bounds_1.origin.x).abs() < 0.5
                    && (leaf_bounds_2.origin.y - leaf_bounds_1.origin.y).abs() < 0.5
                    && (leaf_bounds_2.size.width - leaf_bounds_1.size.width).abs() < 0.5
                    && (leaf_bounds_2.size.height - leaf_bounds_1.size.height).abs() < 0.5,
                "premise: the no-size-change write must leave the leaf's bounds UNCHANGED. \
                 frame1 = {leaf_bounds_1:?}, frame2 = {leaf_bounds_2:?}."
            );

            // Paint with the trace subscriber so we observe the damage set.
            let trace = TestSubscriber::install();
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let records = trace.subscriber().records();
            drop(trace);

            let (got_w, got_h, full) =
                last_damage(&records).expect("a paint::damage_rect trace event must fire");

            // ── (1) NOT a full-window repaint.
            assert!(
                !full,
                "OVER-DAMAGE: a content edit that moved NOTHING must NOT collapse to a \
                 full-window repaint. The damage set tripped is_full_repaint() ({got_w}×{got_h}, \
                 window {}×{}). The ancestor cascade is painting the window-sized root.",
                VIEWPORT.width, VIEWPORT.height
            );

            // ── (2) Damage bbox is FAR smaller than the window — localized
            //        to the edited subtree. The leaf is 80×20; even with
            //        generous slack the damage must stay well under a
            //        quarter of each window axis.
            let w_limit = VIEWPORT.width as f64 * 0.25;
            let h_limit = VIEWPORT.height as f64 * 0.25;
            assert!(
                got_w < w_limit && got_h < h_limit,
                "OVER-DAMAGE: the damage bbox ({got_w}×{got_h}) must be FAR smaller than the \
                 window ({}×{}) — localized to the edited leaf subtree (well under 25% of each \
                 axis: {w_limit:.0}×{h_limit:.0}). A window-spanning bbox means the ancestor \
                 cascade marked the root paint_dirty.",
                VIEWPORT.width,
                VIEWPORT.height
            );
        });
    });
}
