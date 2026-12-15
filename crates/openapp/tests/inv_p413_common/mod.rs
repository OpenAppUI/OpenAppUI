//! Shared harness + random-tree generator for the Phase 4.13
//! `layout-no-overlap` invariant cluster (L-INV1 / L-INV2 / L-INV3).
//!
//! Lives in a `tests/inv_p413_common/` SUBDIRECTORY so cargo does NOT
//! compile it as its own test binary; each `inv_p413_*` integration test
//! pulls it via `#[path = "inv_p413_common/mod.rs"] mod inv_p413_common;`.
//!
//! # What it provides
//!
//! - the singleton main-thread worker (`on_main`) — the `!Send` `Runtime`
//!   stays on one thread; proptest cases ship a `Send` builder closure in
//!   and return only `Send` data;
//! - a recursive `Spec` generator producing nested **Column** containers
//!   plus leaf-level **Row** containers, whose leaves are a MIX of fixed
//!   `TestBox` boxes and real wrapping `Text`;
//! - `lay_out_and_snapshot` — builds the tree, runs the production
//!   `Runtime::layout`, recursively walks `Widget::children` from
//!   `Runtime::root()`, and reads every rect via the canonical
//!   `bounds_for_test_support().get(id)` (NEVER `bounds_snapshot_for_test`,
//!   Defect E). Returns a `Send` `Snapshot`.
//!
//! Row vs Column split rationale: `Column` exposes `child_boxed` so it can
//! hold arbitrary nested-container children; `Row` exposes only
//! `child(impl Widget)`, so Rows in the generator carry CONCRETE leaves
//! only (TestBox / Text, each a distinct concrete type passed by value).
//! This exercises BOTH production flex directions without introducing any

//! wrapper arena node that would corrupt the sibling geometry.

use std::num::NonZeroU64;

use openapp_geo::{Insets, Rect, Size, WidgetId};
use openapp_layout::{AlignItems, GridTrack, JustifyContent};
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Styled;
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget};
use openapp_widgets::{column, grid, row, text, Column, Grid, Row, Text};
use proptest::prelude::*; // CARD A7

// ── Fixed-size leaf (test-only) ───────────────────────────────────────
//
// P4.15.14-a2 — `TestBox` carries a FIRST-CLASS `IntrinsicLeaf` style
// source (`taffy_style_contribution`, the P4.15.14-a0 Mechanism A family for fixed,
// theme- and width-independent leaves: Avatar/Badge/ProgressSpinner) —
// the test-fixture twin of the a0 production-leaf treatment, so the
// connected solve sizes it to its EXACT declared intrinsic in BOTH
// worlds: the still-bridged one AND under the P4.15.14-a deletion (where
// the capture-from-bridge `live_bounds` fallback is retired and a
// hook-less leaf would collapse to `Size::ZERO`). The reconciler stamps
// `Length(w)×Length(h) + flex_grow 0 + flex_shrink 0` — the exact
// fractional extents the L-INV6 justify oracle's declared-width prefix
// sums and the L-INV8 not-crushed floor pin (a measured Mechanism-B
// closure would route through `measure_node`'s whole-pixel "fits" ceil
// and shift the analytic anchors — maker-proven, recorded in the a2
// impl doc). The one behavior a frozen `Length × Length` CANNOT express
// is the bridge's forced cross-axis stretch under an
// `AlignItems::Stretch` parent — that single regime is carried by the
// sibling `StretchBox` fixture below (Mechanism B), which
// `lay_out_flex_oracle` substitutes for fixed leaves ONLY under
// `AlignItems::Stretch` (the L-INV6 Stretch leg). The
// `Renderable::layout` body is UNCHANGED (a0 discipline: add a SOURCE,
// never change the leaf's layout/paint/event behavior).

pub struct TestBox {
    pub w: f32,
    pub h: f32,
}

impl Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}
impl Widget for TestBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "TestBox"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

// ── Stretchable fixed-size leaf (test-only, P4.15.14-a2) ──────────────
//
// The Mechanism-B sibling of `TestBox`: a fixed `(w, h)` leaf whose
// first-class source is a width-INDEPENDENT `measure_context` closure
// (an `Auto × Auto` measured leaf). Its `Auto` axes follow the parent's
// flex law — in particular `AlignItems::Stretch` stretches its cross
// axis to the line's content box, the bridge-era behavior the L-INV6
// Stretch leg pins for fixed children (a frozen `IntrinsicLeaf`
// `Length × Length` cross extent cannot stretch — CSS stretch applies
// to auto-cross items only). `lay_out_flex_oracle` maps
// `OracleLeaf::Fixed` onto THIS fixture exactly when the leg under test
// is `AlignItems::Stretch`; every other consumer keeps the exact-extent
// `TestBox`. (Measured leaves route through `measure_node`'s
// whole-pixel "fits" ceil; the Stretch leg's declared extents are whole
// pixels, so the ceil is a no-op there — recorded in the a2 impl doc.)

pub struct StretchBox {
    pub w: f32,
    pub h: f32,
}

impl Renderable for StretchBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
    }
}
impl Widget for StretchBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StretchBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let intrinsic = Size {
            width: self.w,
            height: self.h,
        };
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _width = input.width;
            let size = { intrinsic };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ── Singleton main-thread worker (Runtime is !Send, thread-affine) ────

pub use openapp_test_worker::on_main;

// ── Random tree spec (generated on the proptest thread; Send) ─────────

/// Leaf content: a fixed box, a short single-word Text, or a long
/// multi-word Text (wraps at narrow assigned widths).
#[derive(Clone, Debug)]
pub enum LeafSpec {
    Fixed { w: f32, h: f32 },
    Text { content: String, font_size: f32 },
}

/// A tree node: a leaf, a nestable Column (children may be any node), or a
/// leaf-only Row (children are concrete leaves).
#[derive(Clone, Debug)]
pub enum Spec {
    Leaf(LeafSpec),
    Col {
        gap: f32,
        padding: f32,
        children: Vec<Spec>,
    },
    Row {
        gap: f32,
        padding: f32,
        leaves: Vec<LeafSpec>,
    },
}

/// Short single-word strings (no wrap) and long multi-word strings (wrap
/// when the assigned width is narrower than their max-content width).
const SHORT_WORDS: &[&str] = &["ok", "Hi", "go", "Tab", "Save"];
const LONG_SENTENCES: &[&str] = &[
    "the quick brown fox jumps over the lazy sleeping dog again and again today",
    "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike",
    "wrapping multi word body content that should reflow across several distinct lines",
];
/// Strings with EMBEDDED hard line breaks. These ALWAYS lay out to
/// `>= 2` lines through the real widget layout path, regardless of the
/// width the flex pass assigns the leaf (confirmed: a 3-line `\n` string
/// resolves to a 3×line-height stored bounds height). They guarantee the
/// suite exercises multi-line / variable-height Text leaves even when a
/// container happens to assign a leaf enough width to keep a single-word
/// sentence on one line.
/// Each has `>= 4` hard line breaks (>= 5 lines) so that EVEN AT THE
/// SMALLEST font size the stored bounds height clears `WRAP_FACTOR ×` the
/// LARGEST-font single-line height — making the association-free wrap
/// detector (below) unambiguous regardless of the leaf's own font size.
const MULTILINE_PARAGRAPHS: &[&str] = &[
    "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line",
    "header text\nsub header text\nbody copy line\nfooter line\nextra line\nlast line",
    "alpha line one\nbravo line two\ncharlie line three\ndelta line four\necho line five",
];

/// The font-size band used for all generated Text leaves. The wrapped-leaf
/// detector keys off the max of this band (`FONT_SIZE_MAX`).
pub const FONT_SIZE_MIN: f32 = 12.0;
pub const FONT_SIZE_MAX: f32 = 22.0;

fn leaf_strategy() -> impl Strategy<Value = LeafSpec> {
    prop_oneof![
        // Fixed-size box.
        3 => (10.0f32..70.0, 10.0f32..70.0).prop_map(|(w, h)| LeafSpec::Fixed { w, h }),
        // Short single-word Text.
        1 => (prop::sample::select(SHORT_WORDS), FONT_SIZE_MIN..FONT_SIZE_MAX)
            .prop_map(|(s, fs)| LeafSpec::Text { content: s.to_string(), font_size: fs }),
        // Long multi-word Text (soft-wraps where the assigned width is narrow).
        2 => (prop::sample::select(LONG_SENTENCES), FONT_SIZE_MIN..FONT_SIZE_MAX)
            .prop_map(|(s, fs)| LeafSpec::Text { content: s.to_string(), font_size: fs }),
        // Multi-line (hard-break) Text — always >= 2 lines.
        2 => multiline_leaf_strategy(),
    ]
}

/// A Text leaf with embedded hard line breaks — ALWAYS multi-line.
fn multiline_leaf_strategy() -> impl Strategy<Value = LeafSpec> {
    (
        prop::sample::select(MULTILINE_PARAGRAPHS),
        FONT_SIZE_MIN..FONT_SIZE_MAX,
    )
        .prop_map(|(s, fs)| LeafSpec::Text {
            content: s.to_string(),
            font_size: fs,
        })
}

/// A leaf-only Row strategy (children are concrete leaves).
fn row_strategy() -> impl Strategy<Value = Spec> {
    (
        0.0f32..12.0,
        0.0f32..10.0,
        prop::collection::vec(leaf_strategy(), 2..=4),
    )
        .prop_map(|(gap, padding, leaves)| Spec::Row {
            gap,
            padding,
            leaves,
        })
}

/// Inner recursive nesting strategy: a node that may be a leaf, a
/// leaf-only Row, or a nested Column. Used as the CHILD strategy; the root
/// is always a multi-child Column (see `spec_strategy`).
fn node_strategy() -> impl Strategy<Value = Spec> {
    // Base case: a leaf OR a leaf-only Row (so even a shallow tree mixes
    // both Row and Column flex directions).
    let base = prop_oneof![leaf_strategy().prop_map(Spec::Leaf), row_strategy()];
    base.prop_recursive(
        3,  // max nesting depth
        20, // max total nodes
        4,  // max children per Column
        |inner| {
            (
                0.0f32..12.0,
                0.0f32..10.0,
                prop::collection::vec(inner, 2..=4),
            )
                .prop_map(|(gap, padding, children)| Spec::Col {
                    gap,
                    padding,
                    children,
                })
        },
    )
}

/// Top-level strategy: the ROOT is ALWAYS a Column whose FIRST child is a
/// guaranteed multi-line (hard-break) Text leaf, followed by `1..=3`
/// random `node_strategy` children. This guarantees, structurally (not by
/// chance), that EVERY generated tree:
///   - has at least one sibling group with `>= 2` members (keystone
///     non-vacuity precondition), and
///   - contains at least one Text leaf that lays out to `>= 2` lines —
///     so the no-overlap / containment / height laws are ALWAYS exercised
///     against real variable-height multi-line text, never only toy boxes.
pub fn spec_strategy() -> impl Strategy<Value = Spec> {
    (
        0.0f32..12.0,
        0.0f32..10.0,
        multiline_leaf_strategy(),
        prop::collection::vec(node_strategy(), 1..=3),
    )
        .prop_map(|(gap, padding, first, mut rest)| {
            let mut children = vec![Spec::Leaf(first)];
            children.append(&mut rest);
            Spec::Col {
                gap,
                padding,
                children,
            }
        })
}

fn insets(p: f32) -> Insets {
    Insets {
        top: p,
        right: p,
        bottom: p,
        left: p,
    }
}

/// When `Some(p)`, every container is forced to uniform padding `p`
/// (so L-INV2 can deflate each parent rect to an EXACT content box keyed
/// only by the constant). When `None`, the per-spec random padding is
/// used (L-INV1 / L-INV3 do not need the exact content box).
type PadOverride = Option<f32>;

fn build_leaf(spec: &LeafSpec) -> Box<dyn Widget> {
    match spec {
        LeafSpec::Fixed { w, h } => Box::new(TestBox { w: *w, h: *h }),
        LeafSpec::Text { content, font_size } => {
            Box::new(text(content.clone()).font_size(*font_size))
        }
    }
}

/// Materialize a `Spec` into a real boxed widget tree. Containers are
/// start-packing flex (`AlignItems::Start` / `JustifyContent::Start`) so
/// long Text leaves are assigned a finite width and WRAP. `pad` forces a
/// uniform padding on every container when `Some`.
fn build(spec: &Spec, pad: PadOverride) -> Box<dyn Widget> {
    match spec {
        Spec::Leaf(l) => build_leaf(l),
        Spec::Col {
            gap,
            padding,
            children,
        } => {
            let p = pad.unwrap_or(*padding);
            let mut c: Column = column()
                .align(AlignItems::Start)
                .justify(JustifyContent::Start)
                .gap(*gap)
                .padding(insets(p));
            for ch in children {
                c = c.child_boxed(build(ch, pad));
            }
            Box::new(c)
        }
        Spec::Row {
            gap,
            padding,
            leaves,
        } => {
            let p = pad.unwrap_or(*padding);
            let mut r: Row = row()
                .align(AlignItems::Start)
                .justify(JustifyContent::Start)
                .gap(*gap)
                .padding(insets(p));
            // Row exposes only `child(impl Widget)` — add each concrete
            // leaf by value (heterogeneous concrete types, each call
            // monomorphized).
            for l in leaves {
                match l {
                    LeafSpec::Fixed { w, h } => {
                        r = r.child(TestBox { w: *w, h: *h });
                    }
                    LeafSpec::Text { content, font_size } => {
                        let t: Text = text(content.clone()).font_size(*font_size);
                        r = r.child(t);
                    }
                }
            }
            Box::new(r)
        }
    }
}

/// A laid-out tree's `Send` snapshot.
pub struct Snapshot {
    /// `(raw_id, [x, y, w, h])` for every children-walked id with a rect.
    pub rects: Vec<(u64, [f32; 4])>,
    /// Each internal node's ordered child id list (one sibling group).
    pub sibling_groups: Vec<Vec<u64>>,
    /// `(parent_raw_id, content_padding)` for every container, so L-INV2
    /// can deflate the parent rect to its content box.
    pub container_padding: Vec<(u64, f32)>,
    /// Direct parent->children edges (raw ids) for the containment law.
    pub parent_edges: Vec<(u64, Vec<u64>)>,
    /// Count of `Text` leaves that demonstrably WRAPPED (stored height
    /// exceeds the single-line oracle for the largest font size by the
    /// wrap factor) — the wrapping-coverage non-vacuity signal.
    pub wrapped_text_leaves: usize,
    /// Total `Text` leaves observed (sanity / coverage reporting).
    pub text_leaves: usize,
    /// Whether every walked id resolved to a present, all-finite rect
    /// (the L-INV3 observable, computed centrally).
    pub all_present_and_finite: bool,
    /// Ids walked but MISSING a rect (L-INV3 honest-witness payload).
    pub missing_ids: Vec<u64>,
    /// Ids whose rect had a non-finite field (L-INV3 honest-witness).
    pub nonfinite_ids: Vec<u64>,
    /// Every `TestBox` (intrinsic-sized) leaf observed during the walk,
    /// as `(raw_id, declared_w, declared_h, [x, y, w, h])`. The declared
    /// `(w, h)` IS the leaf's intrinsic size (its `layout` constrains to
    /// exactly that), so L-INV8 can assert the stored extent is never
    /// crushed below it. Tagged by DOWNCASTING the walked `&dyn Widget`
    /// to the test-local `TestBox` — robust, no positional correlation.
    pub fixed_leaves: Vec<(u64, f32, f32, [f32; 4])>,
}

/// Single-line shaped height for `font_size` (content-independent: driven
/// by font metrics). Used to detect wrapping.
fn single_line_height(font_size: f32) -> f32 {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
    // A short single word never wraps at INFINITY → exactly one line.
    engine
        .layout(
            "Mg",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .height
}

/// A Text leaf counts as "wrapped / multi-line" when its stored height
/// exceeds `WRAP_FACTOR ×` the single-line height of the LARGEST font size
/// in the band. Because single-line height is monotonic in font size, a
/// leaf taller than `1.8 × single_line_height(FONT_SIZE_MAX)` cannot be a
/// single line at ANY font in the band — so this is a conservative,
/// association-free multi-line detector (no need to know the leaf's own
/// font). The guaranteed root leaf (>= 5 hard-break lines) clears it at
/// every font size; a single-line leaf never does.
const WRAP_FACTOR: f32 = 1.8;

/// Build the tree from `spec`, lay it out at `viewport` via the production
/// `Runtime::layout`, then recursively walk `Widget::children` from the
/// root, recording rects + sibling groups + containment edges. Runs on the
/// worker thread (Runtime is `!Send`).
pub fn lay_out_and_snapshot(spec: Spec, viewport: Size) -> Snapshot {
    lay_out_and_snapshot_with_padding(spec, viewport, None)
}

/// Variant that forces a uniform `pad` on every container (so L-INV2 can
/// deflate each parent rect to an EXACT content box). `pad = None` keeps
/// the per-spec random padding. Layout uses the fixed `viewport`.
pub fn lay_out_and_snapshot_with_padding(spec: Spec, viewport: Size, pad: PadOverride) -> Snapshot {
    snapshot_inner(spec, viewport, pad, false)
}

/// FIT-SIZED variant (L-INV2 containment). Lays out twice: first at an
/// effectively-infinite viewport to read the root's INTRINSIC footprint,
/// then re-lays out at `root_footprint + margin`. This guarantees the root
/// is NEVER clamped, so no container runs out of space — the only regime in
/// which "child ⊆ parent content box" is a TRUE law (an over-stuffed,
/// space-clamped container legitimately overflows post-Defect-A, which is
/// not a containment bug). `viewport` is ignored except as a floor.
pub fn lay_out_and_snapshot_fit(spec: Spec, pad: PadOverride) -> Snapshot {
    snapshot_inner(
        spec,
        Size {
            width: 0.0,
            height: 0.0,
        },
        pad,
        true,
    )
}

fn snapshot_inner(spec: Spec, viewport: Size, pad: PadOverride, fit: bool) -> Snapshot {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0001).unwrap()));
        let root_widget = runtime.scope_run(|| build(&spec, pad));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
        runtime.set_root(root_id);

        if fit {
            // Pass 1: lay out at an effectively-infinite viewport and read
            // the root's resolved intrinsic footprint.
            runtime.layout(Size {
                width: 60_000.0,
                height: 60_000.0,
            });
            let root_rect = runtime
                .bounds_for_test_support()
                .get(root_id)
                .expect("root rect present after pass-1 layout");
            // Pass 2: re-lay out at the footprint + a comfortable margin so
            // the root is never clamped (no container runs out of space).
            let fit_view = Size {
                width: root_rect.size.width + 64.0,
                height: root_rect.size.height + 64.0,
            };
            runtime.layout(fit_view);
        } else {
            runtime.layout(viewport);
        }

        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();

        let wrap_threshold = WRAP_FACTOR * single_line_height(FONT_SIZE_MAX);

        let mut rects: Vec<(u64, [f32; 4])> = Vec::new();
        let mut sibling_groups: Vec<Vec<u64>> = Vec::new();
        let mut container_padding: Vec<(u64, f32)> = Vec::new();
        let mut parent_edges: Vec<(u64, Vec<u64>)> = Vec::new();
        let mut wrapped_text_leaves = 0usize;
        let mut text_leaves = 0usize;
        let mut missing_ids: Vec<u64> = Vec::new();
        let mut nonfinite_ids: Vec<u64> = Vec::new();
        let mut fixed_leaves: Vec<(u64, f32, f32, [f32; 4])> = Vec::new();

        // Recursive walk from root.
        let mut stack: Vec<WidgetId> = vec![root_id];
        while let Some(id) = stack.pop() {
            let raw = id.raw().get();
            match bounds.get(id) {
                Some(r) => {
                    let arr = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                    if !arr.iter().all(|v| v.is_finite()) {
                        nonfinite_ids.push(raw);
                    }
                    rects.push((raw, arr));
                }
                None => missing_ids.push(raw),
            }

            let Some(w) = arena.get(id) else { continue };
            let tname = w.type_name();
            if tname == "Text" {
                text_leaves += 1;
                if let Some(r) = bounds.get(id) {
                    if r.size.height >= wrap_threshold {
                        wrapped_text_leaves += 1;
                    }
                }
            }
            // Tag intrinsic-sized `TestBox` leaves by DOWNCAST (not by
            // positional correlation) so L-INV8 can compare the stored
            // extent against the leaf's declared intrinsic (w, h).
            if let Some(tb) = (w as &dyn ::std::any::Any).downcast_ref::<TestBox>() {
                if let Some(r) = bounds.get(id) {
                    fixed_leaves.push((
                        raw,
                        tb.w,
                        tb.h,
                        [r.origin.x, r.origin.y, r.size.width, r.size.height],
                    ));
                }
            }

            let mut kids: Vec<WidgetId> = Vec::new();
            w.children(&mut kids);
            if !kids.is_empty() {
                let kid_raws: Vec<u64> = kids.iter().map(|k| k.raw().get()).collect();
                sibling_groups.push(kid_raws.clone());
                parent_edges.push((raw, kid_raws));
                // Under the `pad = Some(P)` regime (L-INV2) EVERY container
                // carries the identical uniform padding `P`, so we can key
                // the content-box deflate off that constant without needing
                // a per-id spec lookup. Under `pad = None` the value is
                // unused (L-INV1 / L-INV3 ignore it).
                container_padding.push((raw, pad.unwrap_or(0.0)));
            }
            for k in kids {
                stack.push(k);
            }
        }

        let all_present_and_finite = missing_ids.is_empty() && nonfinite_ids.is_empty();

        Snapshot {
            rects,
            sibling_groups,
            container_padding,
            parent_edges,
            wrapped_text_leaves,
            text_leaves,
            all_present_and_finite,
            missing_ids,
            nonfinite_ids,
            fixed_leaves,
        }
    })
}

// ── L-INV4: re-layout determinism ─────────────────────────────────────

/// Lay out `spec` at `viewport` TWICE through the production
/// `Runtime::layout` (no signal writes between the two calls), reading the
/// full children-walked id→rect set after each pass. Returns
/// `(pass1, pass2)`, each a `Vec<(raw_id, [x, y, w, h])>` sorted by raw id
/// so the caller can zip them pairwise. Runs on the worker thread (Runtime
/// is `!Send`); returns only `Send` data.
///
/// One layout pass's worth of `(raw_id, [x, y, w, h])` rects, sorted by raw id.
pub type LayoutPass = Vec<(u64, [f32; 4])>;

/// Used by L-INV4 to assert bit-identical rects across the two passes.
pub fn lay_out_twice(spec: Spec, viewport: Size) -> (LayoutPass, LayoutPass) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0004).unwrap()));
        let root_widget = runtime.scope_run(|| build(&spec, None));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
        runtime.set_root(root_id);

        runtime.layout(viewport);
        let pass1 = walk_rects(&runtime, root_id);
        runtime.layout(viewport);
        let pass2 = walk_rects(&runtime, root_id);
        (pass1, pass2)
    })
}

/// Recursive children-walk from `root_id`, collecting every reachable id's
/// rect (raw_id, [x,y,w,h]), sorted by raw id. Used by `lay_out_twice`.
fn walk_rects(runtime: &Runtime, root_id: WidgetId) -> Vec<(u64, [f32; 4])> {
    let bounds = runtime.bounds_for_test_support();
    let arena = runtime.arena();
    let mut out: Vec<(u64, [f32; 4])> = Vec::new();
    let mut stack: Vec<WidgetId> = vec![root_id];
    while let Some(id) = stack.pop() {
        if let Some(r) = bounds.get(id) {
            out.push((
                id.raw().get(),
                [r.origin.x, r.origin.y, r.size.width, r.size.height],
            ));
        }
        if let Some(w) = arena.get(id) {
            let mut kids: Vec<WidgetId> = Vec::new();
            w.children(&mut kids);
            for k in kids {
                stack.push(k);
            }
        }
    }
    out.sort_by_key(|(raw, _)| *raw);
    out
}

// ── P4.15 E7: force-dirty relayout determinism harness ────────────────

/// `Send` result of [`lay_out_force_dirty_twice`] — everything the
/// P4.15 force-dirty determinism witness
/// (`inv_p415_layout_relayout_determinism_force_dirty.rs`) needs,
/// computed on the worker thread (the `Runtime` is `!Send`).
pub struct ForceDirtyPasses {
    /// Children-walked `(raw_id, [x, y, w, h])` after pass 1, sorted by id.
    pub pass1: Vec<(u64, [f32; 4])>,
    /// Same walk after the forced-dirty pass 2, sorted by id.
    pub pass2: Vec<(u64, [f32; 4])>,
    /// Every id reachable by the recursive `Widget::children` walk from
    /// the root after pass 1, with `true` when the widget is a LEAF
    /// (its `children` walk pushed nothing).
    pub reachable: Vec<(u64, bool)>,
    /// Reachable ids for which `Arena::mark_layout_dirty_for_test`
    /// returned `false` (no live `DirtyBits` sidecar entry). Must be
    /// empty — every laid-out widget owns a sidecar entry.
    pub unmarked: Vec<u64>,
    /// Per-node dirty reads `(raw_id, is_leaf, taffy_dirty)` for every
    /// reachable id that holds a node in the CONNECTED per-window tree
    /// (`taffy_node_dirty_for_test == Some(_)` — P4.15.14-a2 re-pointed
    /// the accessor to the connected `shadow_tree`, the tree that
    /// survives the P4.15.14-a deletion), at three probe points: after
    /// pass 1 (baseline), after the force-dirty marks + the
    /// bits-to-node propagation shim, and after pass 2 (consumption).
    pub taffy_after_pass1: Vec<(u64, bool, bool)>,
    pub taffy_after_mark: Vec<(u64, bool, bool)>,
    pub taffy_after_pass2: Vec<(u64, bool, bool)>,
}

/// Children-walk from `root_id` collecting `(id, is_leaf)` pairs,
/// sorted by raw id. `is_leaf` = the widget's `children` walk pushed
/// no ids (TestBox / Text leaves; containers are `false`).
fn walk_ids_with_leafness(runtime: &Runtime, root_id: WidgetId) -> Vec<(WidgetId, bool)> {
    let arena = runtime.arena();
    let mut out: Vec<(WidgetId, bool)> = Vec::new();
    let mut stack: Vec<WidgetId> = vec![root_id];
    while let Some(id) = stack.pop() {
        let mut kids: Vec<WidgetId> = Vec::new();
        if let Some(w) = arena.get(id) {
            w.children(&mut kids);
        }
        out.push((id, kids.is_empty()));
        for k in kids {
            stack.push(k);
        }
    }
    out.sort_by_key(|(id, _)| id.raw().get());
    out
}

/// Probe the per-node dirty flag for every id in `ids` that holds a
/// node in the CONNECTED per-window tree (P4.15.14-a2: the accessor
/// reads the connected `shadow_tree`). Ids with no node
/// (`taffy_node_dirty_for_test == None`) are skipped — the witness gates
/// on the noded subset being non-trivially populated.
fn probe_taffy_dirty(runtime: &Runtime, ids: &[(WidgetId, bool)]) -> Vec<(u64, bool, bool)> {
    ids.iter()
        .filter_map(|(id, is_leaf)| {
            runtime
                .taffy_node_dirty_for_test(*id)
                .map(|dirty| (id.raw().get(), *is_leaf, dirty))
        })
        .collect()
}

/// P4.15 E7 — lay out `spec` at `viewport`, then FORCE every reachable
/// widget's `layout_dirty` bit via the arena dirty-bit seam
/// (`Arena::mark_layout_dirty_for_test` — the SAME `DirtyBits::mark_layout`
/// production signal-writes flip), run the production-mirroring selective
/// taffy `mark_dirty` loop (`Runtime::run_selective_mark_dirty_for_test`),
/// and lay out a second time. Unlike [`lay_out_twice`], pass 2 recomputes
/// BY CONSTRUCTION — the forced bits defeat the C61 `!layout_dirty`
/// cache key and the selective loop defeats Taffy's per-node cache — so
/// the determinism property cannot go vacuous under any future
/// nothing-dirty skip gate (P112.12) or taffy cache readback.
///
/// Deliberately NOT a viewport bounce: a bounce defeats only the C61
/// constraints key while taffy's multi-slot per-node cache could still
/// serve a later pass from pass 1's slot.
pub fn lay_out_force_dirty_twice(spec: Spec, viewport: Size) -> ForceDirtyPasses {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_0007).unwrap()));
        let root_widget = runtime.scope_run(|| build(&spec, None));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
        runtime.set_root(root_id);

        // Pass 1 — first ever layout (populates bounds + the
        // connected per-window tree's nodes).
        runtime.layout(viewport);
        let pass1 = walk_rects(&runtime, root_id);
        let ids = walk_ids_with_leafness(&runtime, root_id);
        let taffy_after_pass1 = probe_taffy_dirty(&runtime, &ids);

        // Force-dirty EVERY reachable id through the arena dirty-bit
        // seam — the same `DirtyBits` production signal-writes flip.
        let mut unmarked: Vec<u64> = Vec::new();
        for (id, _) in &ids {
            if !runtime.arena().mark_layout_dirty_for_test(*id) {
                unmarked.push(id.raw().get());
            }
        }
        // Propagate bits → taffy nodes via the shim that mirrors the
        // production selective loop in `Runtime::layout` verbatim, so
        // the witness can OBSERVE `Some(true)` before pass 2's
        // `compute_layout` consumes the marks. (Pass 2 re-runs the
        // same loop internally — the bits are still set because the
        // end-of-paint clear never runs in this paint-free harness.)
        runtime.run_selective_mark_dirty_for_test();
        let taffy_after_mark = probe_taffy_dirty(&runtime, &ids);

        // Pass 2 — MUST genuinely recompute (forced bits defeat C61's
        // `!layout_dirty`; marked taffy nodes defeat the per-node cache).
        runtime.layout(viewport);
        let taffy_after_pass2 = probe_taffy_dirty(&runtime, &ids);
        let pass2 = walk_rects(&runtime, root_id);

        ForceDirtyPasses {
            pass1,
            pass2,
            reachable: ids
                .iter()
                .map(|(id, is_leaf)| (id.raw().get(), *is_leaf))
                .collect(),
            unmarked,
            taffy_after_pass1,
            taffy_after_mark,
            taffy_after_pass2,
        }
    })
}

// ── P4.15 E7: warm-cache-vs-cold-tree equality harness ────────────────

/// Which reachable ids the warm runtime force-dirties between its two
/// layout passes (see [`lay_out_warm_cold`]).
#[derive(Clone, Copy, Debug)]
pub enum WarmMarkPlan {
    /// Mark EVERY children-walked id (maximal force — pass 2 recomputes
    /// the whole tree against warm caches).
    All,
    /// Mark one seed-picked reachable id PLUS its full ancestor chain to
    /// the root (the upward closure production signal-write propagation
    /// produces), leaving every other subtree clean — pass 2 MIXES
    /// genuine recompute with cache-served geometry, the regime where a
    /// stale or key-collided cache entry bites.
    SubtreeSeed(u64),
}

/// `Send` result of [`lay_out_warm_cold`] — everything the P4.15
/// warm-vs-cold witness (`inv_p415_layout_warm_cold_equality.rs`) needs,
/// computed on the worker thread (the `Runtime` is `!Send`).
pub struct WarmColdRun {
    /// WARM runtime, pass 1 (first-ever solve): children-walked
    /// `(raw_id, [x, y, w, h])`, sorted by id.
    pub warm_pass1: Vec<(u64, [f32; 4])>,
    /// WARM runtime, pass 2 (post paint-clear + force-dirty recompute),
    /// same walk, sorted by id. THE warm-side observable.
    pub warm_pass2: Vec<(u64, [f32; 4])>,
    /// FRESH runtime, first COLD solve of the identical `Spec` at the
    /// same viewport, same walk, sorted by id. THE cold-side oracle —
    /// it ALWAYS computes (no cache to consult), so no skip gate can
    /// ever vacuate this side.
    pub cold: Vec<(u64, [f32; 4])>,
    /// The raw ids force-dirtied between warm pass 1 and pass 2.
    pub marked: Vec<u64>,
    /// Marked ids for which `Arena::mark_layout_dirty_for_test` returned
    /// `false` (no live `DirtyBits` sidecar entry). Must be empty.
    pub mark_failed: Vec<u64>,
    /// `(raw_id, taffy_dirty)` for every MARKED id holding a node in
    /// the connected per-window tree, read AFTER warm pass 1's
    /// end-of-frame paint but BEFORE the forced marks — the steady
    /// end-of-pass state. Keys reading `true` here are Defect-B bridge
    /// noise (synthetic-id-collided entries re-dirtied by `set_children`
    /// reparent propagation AFTER their final compute); the witness's
    /// consumption gate only attributes to keys that read `false` here.
    pub taffy_marked_baseline: Vec<(u64, bool)>,
    /// Same probe read AFTER the production-mirroring selective
    /// `mark_dirty` loop and BEFORE pass 2 — the `Some(true)` half of
    /// the non-vacuity gate (the forced bits genuinely reached taffy
    /// nodes).
    pub taffy_marked_after_gate: Vec<(u64, bool)>,
    /// Same probe AFTER pass 2 — the consumption half. NOTE: the
    /// witness reads this EXISTENTIALLY (≥ 1 id flips clean/gone), NOT
    /// universally: under the Defect-B bridge the sidecar's
    /// synthetic-id-collided entries are legitimately re-dirtied by
    /// `set_children` reparent dirt propagation after their compute
    /// (see the `inv_p415_layout_warm_cold_equality.rs` header;
    /// P112.14 ratchets the gate to universal).
    pub taffy_marked_after_pass2: Vec<(u64, bool)>,
    /// Total `Text` leaves observed on the cold walk.
    pub text_leaves: usize,
    /// Cold-walk `Text` leaves whose stored height clears the
    /// association-free multi-line threshold (`WRAP_FACTOR ×
    /// single_line_height(FONT_SIZE_MAX)`) — the variable-height
    /// measure-path coverage signal.
    pub wrapped_text_leaves: usize,
}

/// Children-walk from `root_id` collecting the direct child→parent edge
/// map (raw ids). Used to close a seed-picked id upward to the root —
/// the same upward closure production signal-write propagation flips.
fn walk_parent_edges(runtime: &Runtime, root_id: WidgetId) -> std::collections::HashMap<u64, u64> {
    let arena = runtime.arena();
    let mut parent_of: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
    let mut stack: Vec<WidgetId> = vec![root_id];
    while let Some(id) = stack.pop() {
        let mut kids: Vec<WidgetId> = Vec::new();
        if let Some(w) = arena.get(id) {
            w.children(&mut kids);
        }
        for k in kids {
            parent_of.insert(k.raw().get(), id.raw().get());
            stack.push(k);
        }
    }
    parent_of
}

/// Count Text leaves (total, multi-line) on a children walk — the
/// wrapped-coverage non-vacuity signal for the warm-vs-cold witness.
fn count_text_leaves(runtime: &Runtime, root_id: WidgetId) -> (usize, usize) {
    let arena = runtime.arena();
    let bounds = runtime.bounds_for_test_support();
    let threshold = WRAP_FACTOR * single_line_height(FONT_SIZE_MAX);
    let mut text = 0usize;
    let mut wrapped = 0usize;
    let mut stack: Vec<WidgetId> = vec![root_id];
    while let Some(id) = stack.pop() {
        let mut kids: Vec<WidgetId> = Vec::new();
        if let Some(w) = arena.get(id) {
            if w.type_name() == "Text" {
                text += 1;
                if let Some(r) = bounds.get(id) {
                    if r.size.height >= threshold {
                        wrapped += 1;
                    }
                }
            }
            w.children(&mut kids);
        }
        for k in kids {
            stack.push(k);
        }
    }
    (text, wrapped)
}

/// P4.15 E7 — the warm-cache-vs-cold-tree run.
///
/// WARM runtime: build `spec`, `Runtime::layout(viewport)` (pass 1 —
/// populates bounds, the connected per-window tree, and every layout
/// cache), `Runtime::paint(MockPainter)` (the end-of-frame
/// `clear_all_dirty_bits` settles every `DirtyBits` to clean — the
/// production steady-state a real frame reaches), then force-dirty the
/// `plan`-selected ids through the arena dirty-bit seam
/// (`Arena::mark_layout_dirty_for_test` — the SAME `DirtyBits::mark_layout`
/// production signal-writes flip), run the production-mirroring selective
/// taffy `mark_dirty` loop so the `Some(true)` state is observable, and
/// `Runtime::layout(viewport)` again (pass 2 — recomputes the dirtied
/// subtrees against WARM caches, serves clean subtrees from cache).
///
/// COLD runtime: a FRESH `Runtime` (fresh arena → identical id
/// allocation, fresh taffy tree → nothing cached), the identical `Spec`,
/// ONE `Runtime::layout(viewport)`.
///
/// Deliberately NOT a viewport bounce: a bounce defeats only the C61
/// constraints key while taffy's multi-slot per-node cache could still
/// serve pass 2 from pass 1's slot; the arena dirty-bit seam forces the
/// same bits production signal-writes flip, so the recompute survives
/// any future nothing-dirty skip gate (P112.12) by construction.
pub fn lay_out_warm_cold(spec: Spec, viewport: Size, plan: WarmMarkPlan) -> WarmColdRun {
    // ── WARM runtime ──────────────────────────────────────────────
    let (
        warm_pass1,
        warm_pass2,
        marked,
        mark_failed,
        taffy_marked_baseline,
        taffy_marked_after_gate,
        taffy_marked_after_pass2,
    ) = {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_000A).unwrap()));
            let root_widget = runtime.scope_run(|| build(&spec, None));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
            runtime.set_root(root_id);

            // Pass 1 — first-ever solve. Populates bounds + sidecars +
            // every layout cache.
            runtime.layout(viewport);
            let warm_pass1 = walk_rects(&runtime, root_id);
            let ids = walk_ids_with_leafness(&runtime, root_id);
            let parent_of = walk_parent_edges(&runtime, root_id);

            // End-of-frame paint → `clear_all_dirty_bits` settles every
            // DirtyBits to CLEAN. The force-dirty marks below are then
            // the ONLY dirt — exactly the production frame state after
            // a signal write.
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // Select the marked set per `plan`.
            let marked_ids: Vec<WidgetId> = match plan {
                WarmMarkPlan::All => ids.iter().map(|(id, _)| *id).collect(),
                WarmMarkPlan::SubtreeSeed(seed) => {
                    // Seed-pick one reachable id (ids are sorted by raw
                    // id → deterministic for a given seed + tree), then
                    // close upward to the root — the ancestor chain
                    // production signal-write propagation would flip.
                    let pick = ids[(seed % ids.len() as u64) as usize].0;
                    let mut chain: Vec<WidgetId> = vec![pick];
                    let mut cursor = pick.raw().get();
                    while let Some(parent_raw) = parent_of.get(&cursor) {
                        let parent = ids
                            .iter()
                            .map(|(id, _)| *id)
                            .find(|id| id.raw().get() == *parent_raw)
                            .expect("parent edge target is itself reachable");
                        chain.push(parent);
                        cursor = *parent_raw;
                    }
                    chain
                }
            };

            let probe = |runtime: &Runtime| -> Vec<(u64, bool)> {
                marked_ids
                    .iter()
                    .filter_map(|id| {
                        runtime
                            .taffy_node_dirty_for_test(*id)
                            .map(|dirty| (id.raw().get(), dirty))
                    })
                    .collect()
            };
            // BASELINE probe — the marked keys' taffy-dirty state BEFORE
            // the forced marks (the steady end-of-pass-1 state). The
            // witness uses it to ATTRIBUTE after-gate dirt to OUR marks:
            // under the Defect-B bridge some synthetic-id-collided
            // sidecar entries are steady-dirty at EVERY pass end
            // (`set_children` reparent dirt lands after their final
            // compute), so consumption is only provable on keys that
            // were CLEAN here and read TRUE after the gate.
            let taffy_marked_baseline = probe(&runtime);

            // Force-dirty through the arena dirty-bit seam.
            let mut mark_failed: Vec<u64> = Vec::new();
            for id in &marked_ids {
                if !runtime.arena().mark_layout_dirty_for_test(*id) {
                    mark_failed.push(id.raw().get());
                }
            }

            // Propagate bits → taffy nodes via the shim mirroring the
            // production selective loop verbatim, so `Some(true)` is
            // observable BEFORE pass 2's compute consumes the marks.
            // (Pass 2 re-runs the same loop internally; the bits stay
            // set until the next end-of-paint clear.)
            runtime.run_selective_mark_dirty_for_test();
            let taffy_marked_after_gate = probe(&runtime);

            // Pass 2 — the warm recompute under test.
            runtime.layout(viewport);
            let taffy_marked_after_pass2 = probe(&runtime);
            let warm_pass2 = walk_rects(&runtime, root_id);

            (
                warm_pass1,
                warm_pass2,
                marked_ids
                    .iter()
                    .map(|id| id.raw().get())
                    .collect::<Vec<u64>>(),
                mark_failed,
                taffy_marked_baseline,
                taffy_marked_after_gate,
                taffy_marked_after_pass2,
            )
        })
    };

    // ── COLD runtime — fresh arena (identical id allocation), fresh
    //    taffy tree (nothing cached), ONE first solve. ─────────────
    let (cold, text_leaves, wrapped_text_leaves) = {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_000B).unwrap()));
            let root_widget = runtime.scope_run(|| build(&spec, None));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
            runtime.set_root(root_id);
            runtime.layout(viewport);
            let cold = walk_rects(&runtime, root_id);
            let (text, wrapped) = count_text_leaves(&runtime, root_id);
            (cold, text, wrapped)
        })
    };

    WarmColdRun {
        warm_pass1,
        warm_pass2,
        cold,
        marked,
        mark_failed,
        taffy_marked_baseline,
        taffy_marked_after_gate,
        taffy_marked_after_pass2,
        text_leaves,
        wrapped_text_leaves,
    }
}

// ── L-INV10: single-Text-leaf height-not-crushed snapshot ─────────────

/// The result of laying out ONE `Text` leaf inside a container at a given
/// viewport: the Text's stored bounds plus the engine oracle inputs so the
/// caller can compute `line_count(measure_width) × line_height` and compare.
pub struct TextLeafSnapshot {
    /// The Text leaf's stored bounds `[x, y, w, h]` (canonical seam).
    pub text_rect: [f32; 4],
    /// Number of `Text`-typed leaves found (must be exactly 1 — non-vacuity).
    pub text_leaf_count: usize,
    /// The width (logical px) the Column made available to the Text during
    /// MEASUREMENT (= viewport content width). This — NOT the content-shrunk
    /// final `text_rect[2]` — is the width the widget's `measure_text`
    /// callback shaped at, so it is the width the engine ORACLE must use.
    /// (A `Column` with `AlignItems::Start` shrinks the child's final rect
    /// width to its content, so `text_rect[2]` under-states the measure
    /// width and would make the line-count oracle over-count.)
    pub measure_width: f32,
    /// The engine line_count of `content` shaped at `measure_width`, using
    /// the same `plain(font_size)` style the widget's no-override path uses.
    /// Computed on the worker thread (the engine is built there).
    pub engine_line_count: usize,
    /// Single-line shaped height for `font_size` (the per-line height the
    /// oracle multiplies by `engine_line_count`).
    pub single_line_height: f32,
    /// The engine's full intrinsic height of `content` at `measure_width` —
    /// a SECOND, independent oracle (the exact reflowed height the widget's
    /// measure pass consumes), so the caller can cross-check.
    pub engine_intrinsic_height: f32,
}

/// Build a Column holding exactly ONE `Text(content @ font_size)` leaf
/// (plus a small fixed sibling so the tree is a real multi-child container,
/// never a degenerate single node), lay it out at `viewport`, find the Text
/// leaf by `type_name`, and read its bounds + the engine oracle at the
/// Text's MEASURE width (= viewport content width, padding 0).
///
/// The Text widget's `Renderable::layout` shapes at the Taffy-resolved
/// width via `engine.layout(content, plain(font_size), width)
/// .intrinsic_size()`. In this padding-0 Column that resolved width is the
/// viewport width, so the engine oracle is computed against `viewport.width`
/// — the SAME width the widget measured at — yielding a faithful,
/// font-robust `line_count × line_height` lower bound on the stored height.
///
/// NOTE: the leaf's FINAL `text_rect[2]` is smaller (the Column Start-aligns
/// and shrinks the child to its content width); callers must use
/// `measure_width`, not `text_rect[2]`, for the oracle. To keep the height
/// law honest (no LEGITIMATE vertical space-clamp), pass a viewport whose
/// HEIGHT comfortably exceeds the content's multi-line height — multi-line
/// is driven by WIDTH (hard newlines / narrow width), never by starving the
/// vertical axis (which would be a legitimate overflow, not a crush bug —
/// see L-INV2 fits-sizing caveat).
pub fn lay_out_one_text(content: String, font_size: f32, viewport: Size) -> TextLeafSnapshot {
    let scope = SignalScope::new();
    scope.run(|| {
        // Padding 0 / gap 0 Column → the Text is measured at the full
        // viewport width (= `measure_width`).
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0010).unwrap()));
        let col: Column = runtime.scope_run(|| {
            column()
                .align(AlignItems::Start)
                .justify(JustifyContent::Start)
                .gap(0.0)
                .padding(insets(0.0))
                .child(text(content.clone()).font_size(font_size))
                .child(TestBox { w: 8.0, h: 8.0 })
        });

        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(col));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();

        // Walk for the single Text leaf.
        let mut text_rect = [0.0f32; 4];
        let mut text_leaf_count = 0usize;
        let mut stack: Vec<WidgetId> = vec![root_id];
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == "Text" {
                    text_leaf_count += 1;
                    if let Some(r) = bounds.get(id) {
                        text_rect = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                    }
                }
                let mut kids: Vec<WidgetId> = Vec::new();
                w.children(&mut kids);
                for k in kids {
                    stack.push(k);
                }
            }
        }

        // Engine oracle at the Text's MEASURE width (viewport content width,
        // padding 0), matching the widget's no-override `plain(font_size)`
        // style and the width its `measure_text` callback shaped at.
        let measure_width = viewport.width;
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
        let para = engine.layout(
            &content,
            &style,
            measure_width,
            openapp_geo::LayoutDirection::Ltr,
        );
        let engine_line_count = para.line_count();
        // `Paragraph` trait is imported at module top → `intrinsic_size()`.
        let engine_intrinsic_height = para.intrinsic_size().height;
        let single_line_height = single_line_height(font_size);

        TextLeafSnapshot {
            text_rect,
            text_leaf_count,
            measure_width,
            engine_line_count,
            single_line_height,
            engine_intrinsic_height,
        }
    })
}

/// Generous root viewport. Bounded content (depth <= 3, fan-out <= 4,
/// small leaves, no Spacer) fits comfortably so no genuine overflow is
/// forced — a positive-area sibling overlap is then a true violation, and
/// a child escaping its parent's content box is a true containment bug.
pub const VIEW_W: f32 = 1600.0;
pub const VIEW_H: f32 = 2200.0;

// ═══════════════════════════════════════════════════════════════════════
// Oracle-diff cluster (L-INV5 / L-INV6 / L-INV7).
//
// These build SINGLE-LEVEL controlled containers (one flex Row/Column, or
// one Px-track Grid) so the production geometry can be diffed against a
// CLOSED-FORM analytic oracle (declared padding + gap exactly honored;
// justify/align distribution; grid track sums + cell non-overlap). The
// leaves are a MIX of fixed `TestBox` boxes AND real `Text` leaves whose
// content varies (short single-word and long multi-word strings) and which
// WRAP to multiple lines at the assigned width — the comprehensive-coverage
// mandate. The oracle for the wrapping Text uses the SAME production-resolved
// main-axis extent as the prefix-sum input (L-INV5/L-INV6 assert the PACKING
// geometry — exact leading padding + exact inter-child gap + analytic
// justify/align distribution — not the intrinsic text height, which is the
// separate L-INV8/L-INV10 law); the Grid oracle (L-INV7) is fully
// independent (Px tracks are content-agnostic).
// ═══════════════════════════════════════════════════════════════════════

/// Main-axis orientation of a single-level flex container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// `Column` — main axis = Y (vertical), cross axis = X.
    Col,
    /// `Row` — main axis = X (horizontal), cross axis = Y.
    Row,
}

/// Asymmetric padding (distinct on each side) — catches a t/b↔l/r swap or a
/// single-side padding bug that a uniform inset would mask.
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Pad {
    fn insets(&self) -> Insets {
        Insets {
            top: self.top,
            right: self.right,
            bottom: self.bottom,
            left: self.left,
        }
    }
    /// Leading padding on the MAIN axis (top for Col, left for Row).
    pub fn main_leading(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Col => self.top,
            Axis::Row => self.left,
        }
    }
    /// Leading padding on the CROSS axis (left for Col, top for Row).
    pub fn cross_leading(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Col => self.left,
            Axis::Row => self.top,
        }
    }
    /// Total padding consumed on the MAIN axis (top+bottom for Col,
    /// left+right for Row).
    pub fn main_total(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Col => self.top + self.bottom,
            Axis::Row => self.left + self.right,
        }
    }
    /// Total padding consumed on the CROSS axis.
    pub fn cross_total(&self, axis: Axis) -> f32 {
        match axis {
            Axis::Col => self.left + self.right,
            Axis::Row => self.top + self.bottom,
        }
    }
}

/// One leaf in an oracle container: a fixed box (exact intrinsic main+cross
/// size) or a real Text leaf (content varies; wraps at narrow widths).
#[derive(Clone, Debug)]
pub enum OracleLeaf {
    Fixed { w: f32, h: f32 },
    Text { content: String, font_size: f32 },
}

impl OracleLeaf {
    fn is_text(&self) -> bool {
        matches!(self, OracleLeaf::Text { .. })
    }
}

/// Strategy for an oracle leaf — biased toward fixed boxes (exact oracle)
/// but with real Text (short single-word AND long multi-word that wraps).
pub fn oracle_leaf_strategy() -> impl Strategy<Value = OracleLeaf> {
    prop_oneof![
        3 => (10.0f32..70.0, 10.0f32..60.0).prop_map(|(w, h)| OracleLeaf::Fixed { w, h }),
        1 => (prop::sample::select(SHORT_WORDS), FONT_SIZE_MIN..FONT_SIZE_MAX)
            .prop_map(|(s, fs)| OracleLeaf::Text { content: s.to_string(), font_size: fs }),
        2 => (prop::sample::select(LONG_SENTENCES), FONT_SIZE_MIN..FONT_SIZE_MAX)
            .prop_map(|(s, fs)| OracleLeaf::Text { content: s.to_string(), font_size: fs }),
    ]
}

/// A single laid-out leaf's rect + whether it is a Text leaf + (for Text)
/// whether it demonstrably WRAPPED to `>= 2` lines.
#[derive(Clone, Debug)]
pub struct OracleChild {
    pub rect: [f32; 4],
    pub is_text: bool,
    pub wrapped: bool,
}

/// `Send` snapshot of a single-level oracle FLEX container (L-INV5/L-INV6).
pub struct FlexOracleSnapshot {
    /// The container's own rect `[x, y, w, h]`.
    pub container_rect: [f32; 4],
    /// Per-child rects in declaration order (= sibling order).
    pub children: Vec<OracleChild>,
    /// Count of Text leaves that wrapped to `>= 2` lines (non-vacuity for
    /// the wrapping-Text coverage mandate).
    pub wrapped_text_leaves: usize,
    /// Count of Text leaves observed.
    pub text_leaves: usize,
}

/// Build a SINGLE-LEVEL flex container (`axis`) of `leaves` with the given
/// `justify` / `align` / `gap` / asymmetric `pad`, lay it out at `viewport`
/// through the production `Runtime::layout`, and read every child rect via
/// the canonical `bounds_for_test_support().get(id)` seam. Runs on the
/// worker thread (Runtime is `!Send`); returns only `Send` data.
///
/// P4.15.14-a2 — fixed-leaf fixture kind per align mode: under
/// `AlignItems::Stretch` an `OracleLeaf::Fixed` maps onto the
/// measured-kind [`StretchBox`] (auto-cross — the kind whose cross axis
/// the post-a0 first-class system stretches); under every other align it
/// maps onto the exact-extent [`TestBox`] (`IntrinsicLeaf` — the kind
/// whose declared fractional extents the justify/align anchors are
/// computed from). See the fixture rustdoc above for the full rationale.
pub fn lay_out_flex_oracle(
    axis: Axis,
    leaves: Vec<OracleLeaf>,
    justify: JustifyContent,
    align: AlignItems,
    gap: f32,
    pad: Pad,
    viewport: Size,
) -> FlexOracleSnapshot {
    let scope = SignalScope::new();
    scope.run(|| {
        // Build the container, adding each concrete leaf by value (Row/Column
        // both expose `child(impl Widget)`).
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0056).unwrap()));
        let (root_widget, child_is_text): (Box<dyn Widget>, Vec<bool>) =
            runtime.scope_run(|| match axis {
                Axis::Col => {
                    let mut c: Column = column()
                        .align(align)
                        .justify(justify)
                        .gap(gap)
                        .padding(pad.insets());
                    let mut flags = Vec::with_capacity(leaves.len());
                    for l in &leaves {
                        flags.push(l.is_text());
                        match l {
                            OracleLeaf::Fixed { w, h } if matches!(align, AlignItems::Stretch) => {
                                c = c.child(StretchBox { w: *w, h: *h })
                            }
                            OracleLeaf::Fixed { w, h } => c = c.child(TestBox { w: *w, h: *h }),
                            OracleLeaf::Text { content, font_size } => {
                                c = c.child(text(content.clone()).font_size(*font_size))
                            }
                        }
                    }
                    (Box::new(c) as Box<dyn Widget>, flags)
                }
                Axis::Row => {
                    let mut r: Row = row()
                        .align(align)
                        .justify(justify)
                        .gap(gap)
                        .padding(pad.insets());
                    let mut flags = Vec::with_capacity(leaves.len());
                    for l in &leaves {
                        flags.push(l.is_text());
                        match l {
                            OracleLeaf::Fixed { w, h } if matches!(align, AlignItems::Stretch) => {
                                r = r.child(StretchBox { w: *w, h: *h })
                            }
                            OracleLeaf::Fixed { w, h } => r = r.child(TestBox { w: *w, h: *h }),
                            OracleLeaf::Text { content, font_size } => {
                                r = r.child(text(content.clone()).font_size(*font_size))
                            }
                        }
                    }
                    (Box::new(r) as Box<dyn Widget>, flags)
                }
            });
        let _ = leaves; // consumed above

        let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();
        let container_r = bounds.get(root_id).expect("container rect present");
        let container_rect = [
            container_r.origin.x,
            container_r.origin.y,
            container_r.size.width,
            container_r.size.height,
        ];

        let wrap_threshold = WRAP_FACTOR * single_line_height(FONT_SIZE_MAX);

        let mut kids: Vec<WidgetId> = Vec::new();
        arena
            .get(root_id)
            .expect("root present")
            .children(&mut kids);

        let mut children = Vec::with_capacity(kids.len());
        let mut wrapped_text_leaves = 0usize;
        let mut text_leaves = 0usize;
        for (idx, k) in kids.iter().enumerate() {
            let r = bounds.get(*k).expect("child rect present");
            let rect = [r.origin.x, r.origin.y, r.size.width, r.size.height];
            let is_text = child_is_text.get(idx).copied().unwrap_or(false);
            let wrapped = is_text && r.size.height >= wrap_threshold;
            if is_text {
                text_leaves += 1;
                if wrapped {
                    wrapped_text_leaves += 1;
                }
            }
            children.push(OracleChild {
                rect,
                is_text,
                wrapped,
            });
        }

        FlexOracleSnapshot {
            container_rect,
            children,
            wrapped_text_leaves,
            text_leaves,
        }
    })
}

// ── L-INV7: single-level Px-track Grid oracle ─────────────────────────

/// A placed grid cell: `(col, row)` and the leaf to put there.
#[derive(Clone, Debug)]
pub struct GridCell {
    pub col: usize,
    pub row: usize,
    pub leaf: OracleLeaf,
}

/// `Send` snapshot of a single-level Px-track Grid (L-INV7).
pub struct GridOracleSnapshot {
    /// The grid container's own rect `[x, y, w, h]`.
    pub container_rect: [f32; 4],
    /// Per-placed-child `(col, row, [x, y, w, h])` in declaration order.
    pub cells: Vec<(usize, usize, [f32; 4])>,
}

/// Build a single-level Grid with the given Px column/row tracks, `gap`, and
/// children placed at explicit `(col, row)` cells; lay it out at `viewport`
/// through the production `Runtime::layout`; read every cell rect via the
/// canonical seam. `viewport` must be `>=` total track extent so no track is
/// space-clamped (the regime where the Px oracle is exact). Runs on the
/// worker thread.
pub fn lay_out_grid_oracle(
    cols: Vec<f32>,
    rows: Vec<f32>,
    gap: f32,
    cells: Vec<GridCell>,
    viewport: Size,
) -> GridOracleSnapshot {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0057).unwrap()));
        let (g, placements): (Grid, Vec<(usize, usize)>) = runtime.scope_run(|| {
            let mut g: Grid = grid()
                .columns(cols.iter().map(|w| GridTrack::Px(*w)).collect())
                .rows(rows.iter().map(|h| GridTrack::Px(*h)).collect())
                .gap(gap);
            // Place each child at its explicit cell. A `GridTrack::Px` cell
            // clamps the child to the track size, so the cell — not the content
            // — determines the rect. Pass each concrete leaf by value (Grid
            // exposes only `child_at(.., impl Widget)`).
            let placements: Vec<(usize, usize)> = cells.iter().map(|c| (c.col, c.row)).collect();
            for c in &cells {
                match &c.leaf {
                    OracleLeaf::Fixed { w, h } => {
                        g = g.child_at(c.col, c.row, TestBox { w: *w, h: *h });
                    }
                    OracleLeaf::Text { content, font_size } => {
                        g = g.child_at(c.col, c.row, text(content.clone()).font_size(*font_size));
                    }
                }
            }
            (g, placements)
        });

        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(g));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let bounds = runtime.bounds_for_test_support();
        let arena = runtime.arena();
        let container_r = bounds.get(root_id).expect("grid rect present");
        let container_rect = [
            container_r.origin.x,
            container_r.origin.y,
            container_r.size.width,
            container_r.size.height,
        ];

        let mut kids: Vec<WidgetId> = Vec::new();
        arena
            .get(root_id)
            .expect("root present")
            .children(&mut kids);

        // `Grid::children` returns child ids in declaration order — parallel
        // to `placements` — so zip lands each rect on its declared cell.
        let mut out_cells = Vec::with_capacity(kids.len());
        for (idx, k) in kids.iter().enumerate() {
            let r = bounds.get(*k).expect("grid child rect present");
            let (col, row) = placements[idx];
            out_cells.push((
                col,
                row,
                [r.origin.x, r.origin.y, r.size.width, r.size.height],
            ));
        }

        GridOracleSnapshot {
            container_rect,
            cells: out_cells,
        }
    })
}
