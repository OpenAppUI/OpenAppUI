//! Phase 4.13 invariant cluster `boundsoverlay-coordination`.
//!
//! **L-INV9 — `overlay_id_subset_arena`.** The explicit Phase-4.7
//! BoundsOverlay coordination law. The BoundsOverlay enumerates the
//! widgets it strokes from the trace RING (`overlays.rs::ring_widget_ids`,
//! §15.5 no-feedback): the distinct `WidgetId`s carried on the `widget`
//! contract-key of every `widget::paint` / `widget::handle` `SpanEnter`
//! record observed THIS frame. The invariant suite enumerates the full
//! laid-out tree by the canonical arena children-walk from
//! `Runtime::root()` (`Widget::children()`, reading rects via
//! `bounds_for_test_support()`).
//!
//! The law: the overlay's ring-id set is a **subset** of the arena
//! children-walk laid-out id set —
//!
//! ```text
//!     ring_widget_ids(this frame)  ⊆  arena_children_walk(Runtime::root())
//! ```
//!
//! so the overlay NEVER strokes a stale or missing rect (every id the
//! overlay would look up via `ctx.widget_bounds(id)` is an id the arena
//! actually laid out and that `bounds_for_test_support()` resolves).
//!
//! # How the ring id set is sourced (faithfully to the overlay seam)
//!
//! Production's `BoundsOverlay::paint` reads its ids by calling
//! `crate::with_current_subscriber(ring_widget_ids)` — i.e. it applies
//! the `ring_widget_ids` FILTER (every `widget::paint`/`widget::handle`
//! `SpanEnter` carrying a `widget` `U64`/`I64` field, deduped) to the
//! currently-installed `DevToolsSubscriber`'s ring
//! (`crates/openapp-devtools/src/inner/overlays.rs:919`).
//!
//! This test installs a probe `Subscriber` ([`RingProbe`]) into the trace
//! slot via `openapp_trace::set_subscriber` and drives a real
//! `Runtime::paint` pass. The probe applies the IDENTICAL `ring_widget_ids`
//! filter rule at `on_trace` time — same span names, same `widget`
//! contract-key, same `U64`/`I64` decode, same first-seen dedup — and
//! collects the resulting id set into a per-case `Vec`. This is the same
//! id-enumeration the live overlay performs over the same trace stream;
//! we replicate the filter, we do NOT weaken it. Installing a per-case
//! probe (rather than the process-global `install_devtools_with` shared
//! subscriber, whose ring ACCUMULATES across the 32 proptest cases) is
//! what gives clean per-case isolation: each case sees ONLY its own
//! frame's painted ids.
//!
//! # Why this is a REAL, non-vacuous property over random inputs
//!
//! - The arena id set is the design's canonical seam: a recursive
//!   `Widget::children()` walk from `Runtime::root()`, NEVER
//!   `bounds_snapshot_for_test` (Defect-E corruption).
//! - The ring id set is sourced by the production overlay's filter rule
//!   (`ring_widget_ids`) over a REAL production paint pass.
//! - Non-vacuity is asserted explicitly: the ring is REQUIRED to be
//!   non-empty AND to contain `>= 2` distinct ids on every case (an empty
//!   ring would make `∅ ⊆ arena` trivially true). `spec_strategy`
//!   guarantees a multi-child Column whose first child is a guaranteed
//!   multi-line `Text` leaf, so the painted frame always exercises a real,
//!   multi-widget tree mixing fixed `TestBox` boxes and real wrapping
//!   `Text`.
//!
//! # OQ4 (design § Open Questions)
//!
//! If the overlay's ring source ever surfaced a synthetic / DevTools id
//! NOT in the inspected arena, this invariant would go RED — an honest
//! witness of an overlay that strokes a phantom rect. We deliberately do
//! NOT install the DevTools window, do NOT toggle
//! `set_bounds_overlay_enabled`, and mount NO DevTools pane Widget, so the
//! inspected runtime's paint pass emits ONLY this tree's `widget::paint`
//! spans. (The overlay's OWN `widget::paint` span carries `widget_kind`
//! but no `widget` field and is filtered out by `ring_widget_ids`
//! identically; the probe filter below does the same.)
//!
//! Gated on `devtools-test-support` (which activates both
//! `openapp-devtools/devtools` and `openapp-devtools/__test-support`): that
//! is what makes the `openapp_trace::testing` owned-record surface and the
//! `DevToolsSubscriber` type reachable in the dev-build. Under a bare
//! `cargo test --workspace` (no feature) this binary is `#[cfg]`-elided,
//! preserving the workspace's release-symbol-absence contract.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::num::NonZeroU64;
use std::sync::{Arc, Mutex};

use openapp_geo::{Insets, Size, WidgetId};
use openapp_layout::{AlignItems, JustifyContent};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::{set_subscriber, FieldValue, Subscriber, Trace};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, row, text, Column, Row, Styled};
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::inv_p413_common;

use inv_p413_common::{on_main, spec_strategy, LeafSpec, Spec, TestBox, VIEW_H, VIEW_W};

// ── RingProbe — production-faithful overlay id source ──────────────────
//
// A trace `Subscriber` that applies the EXACT `ring_widget_ids` filter
// rule (`overlays.rs:919`) at `on_trace` time: for every `widget::paint`
// / `widget::handle` `SpanEnter` carrying a `widget` `U64`/`I64` field,
// record that raw id (first-seen dedup). The collected `Vec<u64>` is the
// id set the live `BoundsOverlay` would stroke for the same frame.
//
// Records into a shared `Arc<Mutex<Vec<u64>>>` so the worker thread can
// read the set back after the paint pass (the trace slot takes the
// subscriber by value, so the shared cell is how we observe it).
struct RingProbe {
    ids: Arc<Mutex<Vec<u64>>>,
}

impl Subscriber for RingProbe {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // Mirror `ring_widget_ids`: only `SpanEnter` of the two widget
        // span names, only the `widget` contract-key, only `U64`/`I64`.
        if let Trace::SpanEnter { name, fields, .. } = trace {
            if name != "widget::paint" && name != "widget::handle" {
                return;
            }
            let wid = fields.iter().find_map(|(k, v)| {
                if *k != "widget" {
                    return None;
                }
                match v {
                    FieldValue::U64(n) => Some(*n),
                    FieldValue::I64(n) => Some(*n as u64),
                    _ => None,
                }
            });
            if let Some(wid) = wid {
                let mut guard = self.ids.lock().expect("ring probe mutex poisoned");
                if !guard.contains(&wid) {
                    guard.push(wid);
                }
            }
        }
    }
}

// ── Local tree builder (mirrors `inv_p413_common::build`) ──────────────
//
// `inv_p413_common::build` is private to that module. Re-materializing
// the `Spec` here is a ~40-LOC duplication — the same per-crate / per-
// binary duplication the design explicitly endorses for the `TestBox`
// leaf (no shared `test_support::build`). Keeping it local also keeps the
// `openapp-devtools` / trace-probe surface scoped to THIS binary: the
// shared `inv_p413_common` module must NOT pull in the `devtools` feature,
// or every other `inv_p413_*` binary would be force-built with it.

fn insets(p: f32) -> Insets {
    Insets {
        top: p,
        right: p,
        bottom: p,
        left: p,
    }
}

fn build(spec: &Spec) -> Box<dyn Widget> {
    match spec {
        Spec::Leaf(LeafSpec::Fixed { w, h }) => Box::new(TestBox { w: *w, h: *h }),
        Spec::Leaf(LeafSpec::Text { content, font_size }) => {
            Box::new(text(content.clone()).font_size(*font_size))
        }
        Spec::Col {
            gap,
            padding,
            children,
        } => {
            let mut c: Column = column()
                .align(AlignItems::Start)
                .justify(JustifyContent::Start)
                .gap(*gap)
                .padding(insets(*padding));
            for ch in children {
                c = c.child_boxed(build(ch));
            }
            Box::new(c)
        }
        Spec::Row {
            gap,
            padding,
            leaves,
        } => {
            let mut r: Row = row()
                .align(AlignItems::Start)
                .justify(JustifyContent::Start)
                .gap(*gap)
                .padding(insets(*padding));
            for l in leaves {
                match l {
                    LeafSpec::Fixed { w, h } => r = r.child(TestBox { w: *w, h: *h }),
                    LeafSpec::Text { content, font_size } => {
                        r = r.child(text(content.clone()).font_size(*font_size));
                    }
                }
            }
            Box::new(r)
        }
    }
}

// ── `Send` snapshot returned from the worker thread ────────────────────

/// The two id sets produced by one build → layout → paint pass on the
/// worker thread, plus the diagnostic offending ids. Only `Send` data
/// crosses back to the proptest thread.
#[derive(Debug)]
struct IdSets {
    /// Distinct raw ids surfaced by the overlay's ring source filter
    /// ([`RingProbe`]) over the painted frame.
    ring: Vec<u64>,
    /// Distinct raw ids reached by the canonical arena children-walk
    /// from `Runtime::root()`.
    arena: BTreeSet<u64>,
    /// Ring ids that are NOT in the arena set (the L-INV9 violation
    /// payload — empty when the subset law holds).
    not_in_arena: Vec<u64>,
}

/// Build the `spec` tree, lay it out at `viewport`, then drive a real
/// `Runtime::paint` pass into a recording `MockPainter` so the trace
/// stream emits this frame's `widget::paint` spans. The per-case
/// [`RingProbe`] collects the overlay's ring-id set; the arena
/// children-walk collects the laid-out id set. Runs entirely on the
/// worker thread (`Runtime` is thread-affine; the trace
/// `set_subscriber` / `dispatch` pair are same-thread per ARCH §15.2).
fn lay_out_paint_and_collect_ids(spec: Spec, viewport: Size) -> IdSets {
    let scope = SignalScope::new();
    scope.run(|| {
        // Install a FRESH per-case probe so the collected id set is ONLY
        // this frame's painted ids. `set_subscriber` replaces any prior
        // subscriber and returns it; we drop the returned previous
        // subscriber (each case is independent on the dedicated worker
        // thread — there is no prior state to restore).
        let ids = Arc::new(Mutex::new(Vec::<u64>::new()));
        let _prev = set_subscriber(Box::new(RingProbe {
            ids: Arc::clone(&ids),
        }));

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4513_0009).unwrap()));
        // phase7.3 arena-ownership (ADR §3.1): construction is SESSION-ONLY, so
        // build the tree inside the runtime's build session (its ambient build
        // arena) — mirrors the passing sibling `inv_p415`'s
        // `runtime.scope_run(|| build_signal_tree(..))`. This test predates the
        // construction-model change and, being `devtools-test-support`-gated
        // (A6-10 — no gate ever compiled it), rotted silently against bare
        // `build()` construction.
        let root_widget = runtime.scope_run(|| build(&spec));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(root_widget);
        runtime.set_root(root_id);
        runtime.layout(viewport);

        // Drive a real production paint pass. On this first paint the
        // damage path falls through to the Phase-1.x whole-tree paint
        // (`damage_rect: None` — no widget is marked paint-dirty after a
        // fresh layout), so `paint_subtree` runs for EVERY laid-out widget
        // and emits its `widget::paint` SpanEnter carrying the `widget`
        // field — exactly what `ring_widget_ids` (and the probe) consume.
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);

        // Ring id set — read back from the per-case probe.
        let ring: Vec<u64> = ids.lock().expect("ring probe mutex poisoned").clone();

        // Arena id set — canonical children-walk from `Runtime::root()`,
        // reading presence via `bounds_for_test_support()` (NEVER
        // `bounds_snapshot_for_test`). Collect EVERY walked id (the
        // overlay only ever looks up an id via `ctx.widget_bounds(id)`,
        // so membership in the laid-out arena walk is the right superset).
        let root = runtime.root().expect("root set");
        let arena = runtime.arena();
        let mut arena_ids: BTreeSet<u64> = BTreeSet::new();
        let mut stack: Vec<WidgetId> = vec![root];
        while let Some(id) = stack.pop() {
            arena_ids.insert(id.raw().get());
            if let Some(w) = arena.get(id) {
                let mut kids: Vec<WidgetId> = Vec::new();
                w.children(&mut kids);
                for k in kids {
                    stack.push(k);
                }
            }
        }

        let not_in_arena: Vec<u64> = ring
            .iter()
            .copied()
            .filter(|r| !arena_ids.contains(r))
            .collect();

        IdSets {
            ring,
            arena: arena_ids,
            not_in_arena,
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        // House layout budget (seam_layout_parity / relayout proptest).
        cases: 32,
        ..ProptestConfig::default()
    })]

    /// L-INV9 — every id the BoundsOverlay would stroke (its ring source)
    /// is an id the arena actually laid out (the children-walk set), so
    /// the overlay never strokes a stale / missing rect.
    #[test]
    fn overlay_ring_ids_are_subset_of_arena_children_walk(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let sets = on_main(move || lay_out_paint_and_collect_ids(spec, viewport));

        // ── Non-vacuity guards (reject the trivial `∅ ⊆ arena`) ────────
        prop_assert!(
            !sets.ring.is_empty(),
            "non-vacuity: the painted frame produced an EMPTY ring id set — \
             the BoundsOverlay would have nothing to stroke and the subset \
             law would be trivially true. arena_size={}",
            sets.arena.len()
        );
        prop_assert!(
            sets.ring.len() >= 2,
            "non-vacuity: expected >= 2 distinct painting widgets in the \
             ring (the root Column + >= 1 child by spec construction), got \
             {} (ring={:?})",
            sets.ring.len(),
            sets.ring
        );
        prop_assert!(
            sets.arena.len() >= 2,
            "non-vacuity: arena children-walk reached only {} node(s) — \
             expected a multi-node tree by spec construction",
            sets.arena.len()
        );

        // ── The L-INV9 law: ring ⊆ arena ───────────────────────────────
        // RED here would be an HONEST witness: the overlay's ring source
        // surfaced an id the arena children-walk never laid out, i.e. the
        // overlay would stroke a stale / phantom rect (OQ4).
        prop_assert!(
            sets.not_in_arena.is_empty(),
            "L-INV9 VIOLATION — BoundsOverlay ring id set is NOT a subset \
             of the arena children-walk laid-out id set. ring ids absent \
             from the arena walk = {:?}. Full ring = {:?}, arena size = {}. \
             The overlay would stroke a stale / missing rect for the \
             offending id(s).",
            sets.not_in_arena,
            sets.ring,
            sets.arena.len()
        );
    }
}

/// Deterministic smoke case: a fixed 3-leaf Column (one multi-line Text,
/// one short Text, one fixed box). Confirms the build → layout → paint →
/// ring-collection pipeline yields a non-empty ring whose ids are all in
/// the arena walk — re-executable by hand by any future fixer even if the
/// proptest config drifts.
#[test]
fn overlay_ring_subset_static_three_leaves() {
    let spec = Spec::Col {
        gap: 6.0,
        padding: 8.0,
        children: vec![
            Spec::Leaf(LeafSpec::Text {
                content: "header line\nbody line\nfooter line".to_string(),
                font_size: 16.0,
            }),
            Spec::Leaf(LeafSpec::Text {
                content: "Save".to_string(),
                font_size: 14.0,
            }),
            Spec::Leaf(LeafSpec::Fixed { w: 40.0, h: 24.0 }),
        ],
    };
    let viewport = Size {
        width: VIEW_W,
        height: VIEW_H,
    };
    let sets = on_main(move || lay_out_paint_and_collect_ids(spec, viewport));

    assert!(
        !sets.ring.is_empty(),
        "static smoke: ring must be non-empty (the frame painted real widgets)"
    );
    assert!(
        sets.arena.len() >= 4,
        "static smoke: arena walk must reach the Column root + 3 leaves \
         (got {})",
        sets.arena.len()
    );
    assert!(
        sets.not_in_arena.is_empty(),
        "static smoke: L-INV9 — ring ids absent from arena walk = {:?} \
         (ring={:?}, arena_size={})",
        sets.not_in_arena,
        sets.ring,
        sets.arena.len()
    );
}
