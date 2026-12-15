//! P4.4 PLAN §8.5 #50 — `ax_dirty_set` per-window accumulation contract.
//!
//! # What this pins
//!
//! Per PLAN §8.5 #50 + ARCH §12.6:4808 + the P4.4 card § Binding
//! contract #6, each window's `Runtime.ax_state.ax_dirty_set`
//! accumulates dirty WidgetIds INDEPENDENTLY of other windows. Two
//! windows: A and B. Mark widget 1 dirty in A's runtime; mark widget 2
//! dirty in B's runtime. Asserts:
//!
//! 1. A's `ax_dirty_set` contains widget 1, NOT widget 2.
//! 2. B's `ax_dirty_set` contains widget 2, NOT widget 1.
//! 3. After A's `publish_ax`, A's `ax_dirty_set` is empty; B's stays
//!    populated (per-window drain).
//!
//! # R2-INV9 full-state isolation guard (P4.4 fix)
//!
//! The three assertions above exercise ONLY the `ax_dirty_set` HashSet
//! field. They never read `ax_published_nodes`, so making
//! `ax_published_nodes` a process-global static would leave them all
//! green — the broader per-window-state isolation invariant (the FULL
//! `WindowAxState` lives on a per-`Runtime` `RefCell<WindowAxState>` per
//! runtime.rs:622 / ARCH §12.6:4989-4991) would be unprobed. The
//! `published_nodes_*` test below drives a REAL `publish_ax` that mints
//! `ax_published_nodes` entries and asserts window A's publish does NOT
//! mutate window B's `ax_published_nodes` map.
//!
//! NOTE: cross-window NodeId collision is a DOCUMENTED v0.1 limitation
//! (per-arena WidgetId counters can collide across windows — ARCH
//! §12.3:4808-4816), so uniqueness across windows is NOT asserted. The
//! isolation guard instead uses DISTINCT WidgetIds (a filler widget in
//! window B bumps its real widget past window A's id) so the
//! cross-window `contains_key` probe is sound.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_widget::{AccessibilityNode, AxRole, PaintCtx, Renderable, Runtime, Widget};
use std::num::NonZeroU64;

// ── Single-thread worker shim ────────────────────────────────────────
// The signal runtime is thread-affine (openapp-signals/src/runtime.rs:47
// asserts every access happens on the thread that first touched it).
// Inserting widgets into the arena touches the per-runtime signal
// machinery, so BOTH test bodies must run on the SAME thread; libtest
// otherwise schedules each `#[test]` on a distinct worker. Route every
// body through a singleton worker thread — the same shim
// `dirty_per_window_sets_are_independent.rs` uses.

use openapp_test_worker::on_main;

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}

fn make_runtime(window_raw: u64) -> Runtime {
    let window_id = WindowId::from_raw(NonZeroU64::new(window_raw).expect("non-zero"));

    Runtime::new(window_id)
}

/// A leaf widget whose `accessibility()` returns `Some(_)`, so that a
/// `publish_ax` over an `ax_dirty_set` containing its WidgetId mints an
/// `ax_published_nodes` entry (the lookup `arena.get(id).accessibility()`
/// resolves to `Some` per runtime.rs:6301 / accessibility_publish.rs:483).
struct PublishableLeaf;

impl Renderable for PublishableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PublishableLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some("publishable leaf".to_string())))
    }
}

/// No-subscription filler used to bump window B's per-arena WidgetId
/// counter past window A's, so the real publishable widgets have
/// DISTINCT WidgetIds (the per-arena minting collision is a documented
/// v0.1 limitation — see file rustdoc).
struct PlainLeaf;

impl Renderable for PlainLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 1.0,
            height: 1.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=ship-gate; mechanism=Runtime.ax_state.ax_dirty_set accumulates dirty WidgetIds per-window — Runtime A's dirty set never leaks into Runtime B's set, and publish_ax drains only A's set (PLAN §8.5 #50 + ARCH §12.6:4808)
#[test]
fn ax_dirty_set_accumulates_per_window_independently() {
    on_main(|| {
        let mut runtime_a = make_runtime(1);
        let runtime_b = make_runtime(2);
        let widget_in_a = wid(100);
        let widget_in_b = wid(200);

        // Manually insert WidgetIds into each runtime's ax_dirty_set —
        // mirrors the propagation path from the focus-transition arm or
        // the LayoutAffecting signal-write path that P4.4 Sub-deliverable
        // E wires.
        runtime_a
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(widget_in_a);
        runtime_b
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(widget_in_b);

        // Per-window independence #1: A's set has widget_in_a, not
        // widget_in_b.
        assert!(runtime_a
            .ax_state_for_test()
            .ax_dirty_set()
            .contains(&widget_in_a));
        assert!(
            !runtime_a
                .ax_state_for_test()
                .ax_dirty_set()
                .contains(&widget_in_b),
            "Runtime A's ax_dirty_set must NOT contain Runtime B's widget"
        );
        // Per-window independence #2: B's set has widget_in_b, not
        // widget_in_a.
        assert!(runtime_b
            .ax_state_for_test()
            .ax_dirty_set()
            .contains(&widget_in_b));
        assert!(
            !runtime_b
                .ax_state_for_test()
                .ax_dirty_set()
                .contains(&widget_in_a),
            "Runtime B's ax_dirty_set must NOT contain Runtime A's widget"
        );

        // Publish on A drains A's set; B's stays populated.
        let _ = runtime_a.publish_ax().into_accesskit();
        assert!(
            runtime_a.ax_state_for_test().ax_dirty_set().is_empty(),
            "Runtime A's ax_dirty_set must be empty after Runtime A's publish_ax"
        );
        assert!(
            runtime_b
                .ax_state_for_test()
                .ax_dirty_set()
                .contains(&widget_in_b),
            "Runtime B's ax_dirty_set must NOT be affected by Runtime A's publish"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=ship-gate; mechanism=ax_published_nodes lives on a per-Runtime RefCell<WindowAxState> (runtime.rs:622) — Runtime A's publish_ax mints/mutates ONLY A's ax_published_nodes map; Runtime B's map is untouched (full per-window WindowAxState isolation, R2-INV9 / ARCH §12.6:4989-4991). FAILS if ax_published_nodes becomes a process-global static.
#[test]
fn published_nodes_are_per_window_isolated() {
    on_main(|| {
        let mut runtime_a = make_runtime(1);
        let mut runtime_b = make_runtime(2);

        // Window B gets a filler FIRST so its real publishable widget
        // receives a WidgetId distinct from window A's. Per-arena WidgetId
        // counters both start at 1, so without the filler both real widgets
        // would mint WidgetId(1) and the cross-window `!contains_key`
        // assertion below would false-fail on correct per-window code (B's
        // own widget would sit at the same key as A's). The collision is a
        // documented v0.1 limitation (ARCH §12.3:4808-4816); the filler is
        // the same shim used by dirty_per_window_sets_are_independent.rs.
        let (_filler_id, _) = runtime_b.arena_mut().insert(Box::new(PlainLeaf));

        // A publishable widget in each arena. publish_ax mints an
        // ax_published_nodes entry for a WidgetId that is BOTH in
        // ax_dirty_set AND whose accessibility() returns Some — both hold
        // for PublishableLeaf.
        let (a_widget, _) = runtime_a.arena_mut().insert(Box::new(PublishableLeaf));
        let (b_widget, _) = runtime_b.arena_mut().insert(Box::new(PublishableLeaf));

        // The cross-window probe is only sound with distinct ids — see the
        // filler-widget rationale above.
        assert_ne!(
            a_widget, b_widget,
            "setup: window A and window B publishable widgets must have \
             DISTINCT WidgetIds (the filler in B bumps its counter past A's); \
             see file rustdoc for the v0.1 per-arena minting limitation"
        );

        // Seed each runtime's ax_dirty_set with its OWN widget, then drive a
        // real publish so each arena mints its own ax_published_nodes entry.
        runtime_a
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(a_widget);
        runtime_b
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(b_widget);

        let _ = runtime_a.publish_ax().into_accesskit();
        let _ = runtime_b.publish_ax().into_accesskit();

        // Baseline: each window's publish minted exactly its own node.
        assert!(
            runtime_a
                .ax_state_for_test()
                .ax_published_nodes()
                .contains_key(&a_widget),
            "window A's publish_ax must mint an ax_published_nodes entry for \
             A's publishable widget"
        );
        assert!(
            runtime_b
                .ax_state_for_test()
                .ax_published_nodes()
                .contains_key(&b_widget),
            "window B's publish_ax must mint an ax_published_nodes entry for \
             B's publishable widget"
        );

        // Record B's published-node count and re-publish A (re-seed +
        // publish) so A mutates its own map again. B's map must be
        // untouched.
        let b_before = runtime_b.ax_state_for_test().ax_published_nodes().len();
        runtime_a
            .ax_state_for_test()
            .ax_dirty_set_mut()
            .insert(a_widget);
        let _ = runtime_a.publish_ax().into_accesskit();

        // ── R2-INV9 full-state isolation guard ───────────────────────────
        // FAILS if ax_published_nodes is hoisted to a process-global static:
        // A's publish would insert A's widget into the shared map visible to
        // B, so B's count would grow and B's map would contain A's widget.
        assert_eq!(
            runtime_b.ax_state_for_test().ax_published_nodes().len(),
            b_before,
            "window B's ax_published_nodes len must be unchanged by window A's \
             re-publish — per-window RefCell<WindowAxState> per ARCH \
             §12.6:4989-4991 / runtime.rs:622. If this grows, ax_published_nodes \
             has become a process-global static and window A's publish corrupted \
             window B's published set."
        );
        assert!(
            !runtime_b
                .ax_state_for_test()
                .ax_published_nodes()
                .contains_key(&a_widget),
            "window B's ax_published_nodes must NOT be mutated by window A's \
             publish — A's widget (id {a_widget:?}) must never appear in B's \
             per-window map (per-window RefCell<WindowAxState> per ARCH \
             §12.6:4989-4991 / runtime.rs:622)"
        );
    });
}
