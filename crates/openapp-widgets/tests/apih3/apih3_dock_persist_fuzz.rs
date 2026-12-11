//! **public-widget-API airtight — Wave 3 COVERAGE (LayoutSnapshot persist
//! fuzz).**
//!
//! `persist.rs`'s in-module unit tests round-trip ONE fixed `sample_tree` and
//! reject a handful of hand-crafted bad headers / truncations. The hunt
//! flagged the persist surface as unwitnessed for the three fuzz properties an
//! app that stores/restores a user's dock arrangement across sessions actually
//! depends on — the decode reads UNTRUSTED bytes (a stale/foreign/corrupt
//! blob) and MUST degrade to `None`, never panic or overflow:
//!
//! - **Round-trip totality (property).** For an ARBITRARY generated
//!   `Leaf`/`Split`/`Float` tree (arbitrary axes, finite weights, finite float
//!   rects, arbitrary panel ids), `to_snapshot → to_bytes → from_bytes →
//!   restore` reconstructs an EQUAL tree, and the bytes decode to an equal
//!   snapshot bit-for-bit. Not just the one canned sample.
//! - **Arbitrary-bytes no-panic (property).** For ANY random byte vector
//!   (incl. one carrying the valid magic+version header so the fuzz reaches
//!   deep into the record decoder), `from_bytes` returns `Some`/`None` without
//!   panicking. The unit tests only truncate a KNOWN-good blob; this feeds
//!   pure garbage through every read path.
//! - **Depth-bomb bounded.** A blob encoding a `Split`/`Float` chain nested
//!   past `MAX_DECODE_DEPTH` (512) decodes to `None` (the documented DOCK-CORE
//!   #1 stack-overflow defense) — while a deep-but-legal chain (below the
//!   bound) still round-trips. No unit test exercises the depth gate at all.
//!
//! Every observable is the PUBLIC `LayoutSnapshot::{to_bytes,from_bytes}` /
//! `DockLayout::{to_snapshot,restore}` value API + the `DockLayout` `PartialEq`
//! — never a source string. `Leaf`/`Split`/`Float` construction + the byte
//! codec touch NO `Signal` (only the `Tabbed` variant holds one), so these run
//! bare — the same discipline as the `persist.rs` in-module unit tests, and
//! miri-viable for the pure byte paths.
#![forbid(unsafe_code)]

use openapp_widgets::{DockAxis, DockLayout, DockNode, DockPanelId, LayoutSnapshot};
use proptest::prelude::*;

// ── Arbitrary Leaf/Split/Float tree strategy (no Tabbed — that carries a
//    `Signal<usize>` whose ctor asserts the main thread; the Tabbed round-trip
//    is covered by the on_main `behav_p64_dock_layout_snapshot_roundtrip`). ──

fn axis_strategy() -> impl Strategy<Value = DockAxis> {
    prop_oneof![Just(DockAxis::Horizontal), Just(DockAxis::Vertical)]
}

/// Finite weight — a non-finite weight is a documented `from_bytes` REJECT
/// (decodes to `None`), so a round-trip generator uses only finite weights.
fn weight_strategy() -> impl Strategy<Value = f32> {
    prop_oneof![0.01f32..1000.0, Just(0.0f32), Just(1.0f32)]
}

fn finite_rect() -> impl Strategy<Value = openapp_geo::space::Rect<openapp_geo::space::Local>> {
    (-1e3f32..1e3, -1e3f32..1e3, 0.0f32..1e3, 0.0f32..1e3)
        .prop_map(|(x, y, w, h)| openapp_geo::space::Rect::new(x, y, w, h))
}

fn tree_strategy() -> impl Strategy<Value = DockLayout> {
    let leaf = any::<u64>()
        .prop_map(|n| DockPanelId::named(&n.to_string()))
        .prop_map(DockLayout::leaf);
    leaf.prop_recursive(6, 64, 4, |inner| {
        prop_oneof![
            // Split with 1..=4 weighted children.
            (
                axis_strategy(),
                prop::collection::vec((inner.clone(), weight_strategy()), 1..5),
            )
                .prop_map(|(axis, kids)| {
                    let children = kids
                        .into_iter()
                        .map(|(layout, weight)| DockNode::new(layout, weight))
                        .collect();
                    DockLayout::Split { axis, children }
                }),
            // Float over a base sub-tree.
            (
                any::<u64>().prop_map(|n| DockPanelId::named(&n.to_string())),
                finite_rect(),
                inner
            )
                .prop_map(|(panel, rect, base)| {
                    DockLayout::Float {
                        panel,
                        rect,
                        base: Box::new(base),
                    }
                }),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    /// Round-trip totality: an arbitrary tree survives snapshot → bytes →
    /// decode → restore as an EQUAL tree, and the bytes decode bit-exactly.
    #[test]
    fn prop_snapshot_bytes_roundtrip_arbitrary_tree(tree in tree_strategy()) {
        let snap = tree.to_snapshot();
        let bytes = snap.to_bytes();
        let decoded = LayoutSnapshot::from_bytes(&bytes)
            .expect("a well-formed snapshot blob must decode");
        // Snapshot value-stable through the byte codec.
        prop_assert_eq!(&snap, &decoded);
        // Re-encoding the decoded snapshot is byte-identical (deterministic).
        prop_assert_eq!(&bytes, &decoded.to_bytes());
        // Restore reconstructs an EQUAL DockLayout (finite weights + finite
        // float rects round-trip bit-exactly, so PartialEq is exact).
        let restored = DockLayout::restore(&decoded);
        prop_assert_eq!(&tree, &restored);
    }

    /// Arbitrary random bytes must never panic the decoder — it returns
    /// `Some`/`None` gracefully for pure garbage.
    #[test]
    fn prop_from_bytes_random_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
        // Just calling it must not panic; the value is irrelevant.
        let _ = LayoutSnapshot::from_bytes(&bytes);
    }

    /// Garbage carrying a VALID header drives the decoder deep into the record
    /// paths (past the header short-circuit) — still no panic.
    #[test]
    fn prop_from_bytes_valid_header_plus_garbage_never_panics(
        garbage in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let mut blob = b"OADK".to_vec();
        blob.push(1u8); // SNAPSHOT_VERSION
        blob.extend_from_slice(&garbage);
        let _ = LayoutSnapshot::from_bytes(&blob);
    }
}

// ── Depth-bomb: nested Split past MAX_DECODE_DEPTH (512) ⇒ None ──────────

/// Wrap `inner` in `depth` nested single-child `Split`s (a legal encoding a
/// malicious blob could carry to force unbounded recursion in a naive decoder).
fn nest_splits(depth: usize) -> DockLayout {
    let mut node = DockLayout::leaf(openapp_widgets::DockPanelId::named("1"));
    for _ in 0..depth {
        node = DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: vec![DockNode::new(node, 1.0)],
        };
    }
    node
}

#[test]
fn depth_bomb_past_max_decode_depth_degrades_to_none() {
    // 520 > MAX_DECODE_DEPTH (512): encoding is well-formed, but the decoder's
    // depth gate must bail to None BEFORE recursing to the stack-overflow point
    // (DOCK-CORE #1). Building/encoding 520 frames is safe (native recursion
    // overflows ~150k frames); the point is the DECODE side is bounded.
    let bomb = nest_splits(520);
    let bytes = bomb.to_snapshot().to_bytes();
    assert!(
        LayoutSnapshot::from_bytes(&bytes).is_err(),
        "a Split chain nested past MAX_DECODE_DEPTH must decode to None, not \
         stack-overflow the process"
    );
}

#[test]
fn deep_but_legal_chain_below_bound_still_roundtrips() {
    // 400 < 512: a deep (but legal) user arrangement must NOT be rejected by
    // the depth gate — it round-trips normally. This pins that the bound
    // rejects ONLY the pathological case, never a real deep tree.
    let deep = nest_splits(400);
    let snap = deep.to_snapshot();
    let bytes = snap.to_bytes();
    let decoded = LayoutSnapshot::from_bytes(&bytes).expect("a 400-deep legal chain must decode");
    assert_eq!(snap, decoded);
    assert_eq!(deep, DockLayout::restore(&decoded));
}

#[test]
fn depth_bomb_via_float_base_also_bounded() {
    // The Float `base` is the OTHER recursion edge — nest 520 Floats and prove
    // the same depth gate covers it (not just the Split arm).
    let mut node = DockLayout::leaf(openapp_widgets::DockPanelId::named("9"));
    for i in 0..520u64 {
        node = DockLayout::Float {
            panel: DockPanelId::named(&i.to_string()),
            rect: openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
            base: Box::new(node),
        };
    }
    let bytes = node.to_snapshot().to_bytes();
    assert!(
        LayoutSnapshot::from_bytes(&bytes).is_err(),
        "a Float base chain nested past MAX_DECODE_DEPTH must decode to None"
    );
}
