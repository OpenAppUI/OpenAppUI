//! Phase 6.4 (p64-04) — BEHAVIORAL acceptance witness for the `DockArea`
//! layout-persistence round-trip, driven through the CONNECTED PRODUCTION solve.
//!
//! # The gap this witness drives (the band-aid-immune OBSERVABLE)
//!
//! p64-01 landed the `DockArea` core (the `DockLayout` tree + the recursive
//! N-region carve in `structural_placement` reading `self.layout.get()`); p64-02
//! added the `Tabbed { panels, active }` active-slot variant. THIS card (p64-04)
//! adds layout PERSISTENCE: `DockLayout::to_snapshot()` captures the FULL
//! arrangement into a serializable `LayoutSnapshot`, and `DockLayout::restore()`
//! reconstructs it. The observable is the **REAL resolved per-panel arena rects**,
//! NOT a byte-equality of the snapshot — a fresh `DockArea` B `restore`d from A's
//! snapshot resolves the SAME per-panel rects A does, within `EPS`.
//!
//! This is a RESOLVED-GEOMETRY round-trip (`docs/PLAN.md:1703`):
//!
//!   1. Build `DockArea` A with a NON-TRIVIAL layout — a horizontal split at
//!      NON-UNIFORM weights `[0.7, 0.3]`, the right slot a `Tabbed` pair of panels
//!      with tab #1 active. Capture `let snap = A.layout().to_snapshot()`.
//!   2. Cross a genuine serialize→bytes→deserialize boundary
//!      (`snap.to_bytes()` → `LayoutSnapshot::from_bytes(&bytes).unwrap()`), then
//!      build a FRESH `DockArea` B with the SAME panels (same ids) but a DEFAULT
//!      (even-split, tab #0) arrangement; `DockLayout::restore(&snap)` into B.
//!   3. Mount BOTH as `Runtime` roots, `runtime.layout(VIEWPORT)`, read each
//!      panel's RESOLVED arena rect via `bounds_for_test_support()`.
//!   4. ASSERT every per-panel rect in B matches A's within `EPS`.
//!
//! # Anti-cheat (why it is band-aid-immune)
//!
//! A stub `to_snapshot`/`restore` that DROPS the weights produces an even (50/50)
//! split in B → the left/right panels diverge by the `0.7 vs 0.5` weight delta
//! (» `EPS`) → RED. A stub that DROPS the `active` tab index activates tab #0 in B
//! → the visible (non-collapsed) tabbed panel's rect changes (T1 collapses to
//! zero, T0 fills the slot) → RED. The witness reads RESOLVED arena rects (NOT the
//! snapshot bytes), so re-serializing the same bytes a different way cannot
//! false-GREEN it. The bytes round-trip means the value crosses a real
//! serialize→deserialize boundary, not just a value copy.
//!
//! # Why SELF-MANAGING (the P0 trap)
//!
//! `restore` writes a value an app seeds into a fresh `DockArea`'s
//! `Signal<DockLayout>`; the `DockArea`'s `structural_placement` reads
//! `self.layout.get()` IN-PLACE (the `Splitter`/`DisclosureGroup` idiom), NEVER a
//! `dynamic()`/`show` reactive subtree-swap node (DEAD on the real prod mount;
//! MEMORY react-gap P0). Both A and B mount a REAL `Runtime` and the witness reads
//! the connected arena after a plain `runtime.layout(VIEWPORT)` — no `finalize()` —
//! so it cannot false-green a prod-dead path.
//!
//! # AP#18 revert-replay (falsifiable)
//!
//! In `restore_node` (persist.rs), DROPPING the `Split` per-child weight
//! reconstruction (rebuild an even split) re-REDs the weight assertion (B's
//! left/right rects no longer match A's `[0.7, 0.3]` carve). DROPPING the `Tabbed`
//! `active` reconstruction (always mint `Signal::new(0)`) re-REDs the active-tab
//! assertion (B activates T0, not T1). GREEN ⇔ `restore` reconstructs BOTH the
//! weights AND the active tab so B's resolved geometry equals A's. DO NOT delete or
//! `#[ignore]` this witness; do not weaken the assertions.
//! Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (card p64-04).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockLayout, DockNode, LayoutSnapshot};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Per-panel rect tolerance (the `splitter_layout.rs` EPS rationale: Taffy rounds
/// to whole pixels, a couple of rounded split boundaries compound to ~a few px).
const EPS: f32 = 2.5;

// Three stable panel ids — the `DockLayout::Leaf`/`Tabbed` keys.
const PANEL_L: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const PANEL_T0: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
const PANEL_T1: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");

/// Read a `DockPanel`'s resolved arena rect from the production
/// `bounds_for_test_support` sidecar, resolving the panel's `WidgetId` via
/// `DockArea::panel_node_id_for_test_support` (the p64-03 accessor).
fn panel_rect(runtime: &Runtime, dock_id: WidgetId, panel: openapp_widgets::DockPanelId) -> Rect {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)
        .expect("DockArea must record a WidgetId for each placed DockPanel");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed DockPanel must have a resolved arena rect")
}

/// Mount a `DockArea` (built from `tree`, with its `Signal<DockLayout>` bound to
/// `sig`, and the three panels added) as a `Runtime` root, run the connected
/// solve at `VIEWPORT`, and return `(runtime, dock_id)` for rect reads.
fn mount(tree: DockLayout, sig: Signal<DockLayout>, raw_window: u64) -> (Runtime, WidgetId) {
    let window = WindowId::from_raw(NonZeroU64::new(raw_window).unwrap());
    let mut runtime = Runtime::new(window);
    let dock = runtime.scope_run(|| {
        dock_area(tree)
            .layout(sig)
            .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
            .panel(dock_panel(PANEL_T0, test_box(50.0, 50.0)))
            .panel(dock_panel(PANEL_T1, test_box(50.0, 50.0)))
    });
    let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
    runtime.set_root(dock_id);
    runtime.layout(VIEWPORT);
    (runtime, dock_id)
}

/// A rect comparison within `EPS` on all four components.
fn rects_match(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

/// HEADLINE — a `DockArea` B reconstructed from A's `LayoutSnapshot` (crossing a
/// real `to_bytes`/`from_bytes` boundary) resolves the SAME per-panel arena rects
/// as A, within `EPS`. The snapshot genuinely reconstructed the arrangement (axis
/// + NON-UNIFORM weights + tab order + active tab).
#[test]
fn restored_dockarea_resolves_same_panel_rects_as_original() {
    on_main(|| {
        // ── A: the NON-TRIVIAL source arrangement ────────────────────────────
        // Horizontal split at NON-UNIFORM weights [0.7, 0.3]: the LEFT panel takes
        // 70% of the width; the RIGHT slot is a `Tabbed` pair (T0, T1) with tab #1
        // active (so T1 fills the right 30% slot, T0 collapses to zero).
        let active_a: Signal<usize> = Signal::new(1);
        let tree_a = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 0.7),
            DockNode::new(DockLayout::tabbed(vec![PANEL_T0, PANEL_T1], active_a), 0.3),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig_a = Signal::new_shared_payload(tree_a.clone());
        let (rt_a, dock_a) = mount(tree_a.clone(), sig_a.clone(), 0x6404_000A);

        // A's resolved per-panel rects (the geometry the round-trip must
        // reproduce).
        let a_left = panel_rect(&rt_a, dock_a, PANEL_L);
        let a_t0 = panel_rect(&rt_a, dock_a, PANEL_T0);
        let a_t1 = panel_rect(&rt_a, dock_a, PANEL_T1);

        // Premise sanity (these guard the anti-cheat): the LEFT panel is the WIDER
        // pane (≈70% of 800 = 560, materially > an even 400) and the ACTIVE tab is
        // T1 (slot-filling, non-zero) while T0 is collapsed (≈zero). A snapshot
        // that drops the weights or the active index can NOT reproduce these.
        assert!(
            a_left.size.width > VIEWPORT.width * 0.5 + EPS,
            "premise: the [0.7,0.3] split makes the LEFT panel the wider pane \
             (≈560), got width={}",
            a_left.size.width
        );
        assert!(
            a_t1.size.width > EPS && a_t1.size.height > EPS,
            "premise: tab #1 (T1) is active so it fills the right slot, got {a_t1:?}"
        );
        assert!(
            a_t0.size.width <= EPS && a_t0.size.height <= EPS,
            "premise: tab #0 (T0) is inactive so it collapses to zero, got {a_t0:?}"
        );

        // ── Snapshot → bytes → snapshot (a real serialize→deserialize boundary) ─
        let snap = sig_a.get().to_snapshot();
        let bytes = snap.to_bytes();
        let snap_rt = LayoutSnapshot::from_bytes(&bytes)
            .expect("a well-formed LayoutSnapshot blob must decode");
        // The decoded snapshot equals the captured one (value-level round-trip).
        assert_eq!(
            snap, snap_rt,
            "LayoutSnapshot must survive a to_bytes/from_bytes round-trip unchanged"
        );

        // ── B: a FRESH DockArea with a DEFAULT arrangement, then restore ─────
        // B starts EVEN-split with the tabbed slot's tab #0 active — the WRONG
        // arrangement. `restore(&snap_rt)` must overwrite it with A's arrangement.
        let active_b_default: Signal<usize> = Signal::new(0);
        let tree_b_default = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
            DockNode::new(
                DockLayout::tabbed(vec![PANEL_T0, PANEL_T1], active_b_default),
                1.0,
            ),
        ]);
        // Seed B's caller-owned Signal with the RESTORED tree (the app-side wiring
        // the card describes — `restore` is a value→value transform; the app puts
        // it in the Signal).
        let restored = DockLayout::restore(&snap_rt);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig_b = Signal::new_shared_payload(restored.clone());
        let (rt_b, dock_b) = mount(tree_b_default, sig_b, 0x6404_000B);

        let b_left = panel_rect(&rt_b, dock_b, PANEL_L);
        let b_t0 = panel_rect(&rt_b, dock_b, PANEL_T0);
        let b_t1 = panel_rect(&rt_b, dock_b, PANEL_T1);

        // ── THE WITNESS (band-aid-immune) — every per-panel rect matches A's ──
        assert!(
            rects_match(a_left, b_left),
            "p64-04 persist: the restored LEFT panel rect must match A's \
             (the [0.7,0.3] weight round-trip), A={a_left:?} B={b_left:?}. \
             A stub dropping the weights makes B an even split → diverges."
        );
        assert!(
            rects_match(a_t1, b_t1),
            "p64-04 persist: the restored ACTIVE tab (T1) rect must match A's \
             (the active-tab-index round-trip), A={a_t1:?} B={b_t1:?}. \
             A stub dropping `active` activates T0 in B → T1 collapses → diverges."
        );
        assert!(
            rects_match(a_t0, b_t0),
            "p64-04 persist: the restored INACTIVE tab (T0) rect must match A's \
             (collapsed-to-zero), A={a_t0:?} B={b_t0:?}."
        );
    });
}

/// `from_bytes` degrades a corrupt / unknown / truncated blob to `None` (graceful
/// — never a panic), so a restore of a stale/foreign blob falls back to the
/// DockArea's default arrangement.
#[test]
fn from_bytes_degrades_corrupt_blob_to_none() {
    // Empty / too-short header.
    assert!(LayoutSnapshot::from_bytes(&[]).is_err());
    assert!(LayoutSnapshot::from_bytes(&[0, 1, 2]).is_err());
    // Wrong magic.
    assert!(LayoutSnapshot::from_bytes(b"XXXX\x01").is_err());

    // A well-formed blob, then TRUNCATED mid-record — must degrade, not panic.
    on_main(|| {
        let active: Signal<usize> = Signal::new(1);
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 0.7),
            DockNode::new(DockLayout::tabbed(vec![PANEL_T0, PANEL_T1], active), 0.3),
        ]);
        let good = tree.to_snapshot().to_bytes();
        assert!(LayoutSnapshot::from_bytes(&good).is_ok());
        // Lop off the tail — a truncated body decodes to None (no panic).
        let truncated = &good[..good.len().saturating_sub(3)];
        assert!(
            LayoutSnapshot::from_bytes(truncated).is_err(),
            "a truncated snapshot blob must degrade to None, not panic"
        );
    });
}
