//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ INTENTIONAL RED — AP#15 witness. EXPECTED TO FAIL until the       ║
//! ║ Phase 4.15 card P4.15.9 mechanism (DisclosureGroup body intrinsic ║
//! ║ from the natural connected-tree subtree solve) becomes            ║
//! ║ AUTHORITATIVE at the P4.15.13 driver swap. The gap is owned by    ║
//! ║ P4.15.9; the committed-bounds observable this test reads flips    ║
//! ║ only when P4.15.13 makes the connected tree the bounds source —   ║
//! ║ so this witness is the P4.15.9 acceptance gate AT the swap, and   ║
//! ║ P4.15.9's own wave-3 gate is the shadow-parity harness.           ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the assertions.  ║
//! ║ Registry: docs/build/phase4.15/INDEX.md                           ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The gap (file:line, re-derived at the phase4.15-taffy merge HEAD)
//!
//! `DisclosureGroup::__lay_out_children` measures its body against a
//! synthetic 10_000-px height cap
//! (`crates/openapp-widgets/src/disclosure_group.rs:650-656`) and stores
//! the result as the body's "intrinsic" height
//! (`disclosure_group.rs:661` → `measured_body_height`), which becomes
//! the expand-animation target (`disclosure_group.rs:392`, read back at
//! `:666-668`). When the body subtree contains ANY flex-grow leaf (a
//! `spacer()`), `Column::layout`'s hand-rolled intrinsic substitutes the
//! WHOLE constraint max for the content height
//! (`crates/openapp-widgets/src/column.rs:312` `any_grow` →
//! `crates/openapp-widgets/src/column.rs:328`
//! `height: c.max.height` = the 10_000 cap). The "measured intrinsic"
//! is therefore the CAP, not the content: the fully-expanded body's
//! committed bounds are 10_000 px tall, spilling ~9,700 px below the
//! DisclosureGroup's own (clamped) bounds — a containment violation
//! that swallows hit-testing for everything below the group.
//!
//! # Why RED (the genuine downstream effect this asserts)
//!
//! The observable is the body widget's RESOLVED ABSOLUTE rect in the
//! runtime's `WidgetBounds` sidecar (`bounds_for_test_support()`) after
//! `Runtime::layout` — the real layout-engine output, not a helper
//! return value and not the `measured_body_height` Cell (a proxy).
//! Observed at authoring: body bounds height == 10_000.0 (the cap),
//! body bottom == 10_032 while the DisclosureGroup's own bounds bottom
//! is 300 (the viewport clamp).
//!
//! # What greens it (Phase 4.15 card P4.15.9 — no band-aid)
//!
//! The connected-taffy-tree migration derives the body's intrinsic
//! height from the NATURAL (content-sized) subtree solve: under a
//! height-auto solve a flex-grow leaf contributes its flex-basis (zero
//! for `spacer()`), so the body's intrinsic is the content sum
//! (2 × 20 px here) and the expanded body bounds land at content
//! height inside the group's own bounds. A clamp of the rendered
//! height to the parent (band-aid) CANNOT green leg 1, which pins the
//! exact content height, not merely "not huge".
//!
//! # AP#18 revert-replay note
//!
//! If a future change makes this witness pass without the P4.15.9
//! mechanism (natural-subtree intrinsic), re-run it against the
//! reverted production diff: it MUST return to RED with body height
//! == the 10_000 cap. A pass on the reverted tree means the witness
//! was greened by a test-side or band-aid change — investigate before
//! trusting the green.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/redx_p415_disclosure_grow_body_natural_height/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box};
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{column, spacer, DisclosureGroup};

/// Absolute tolerance for resolved geometry (f32 track math).
const EPS: f32 = 0.5;

/// The body's two content leaves: 20 px each, gap 0 ⇒ natural content
/// height 40 px.
const LEAF_H: f32 = 20.0;
const CONTENT_H: f32 = 2.0 * LEAF_H;

/// INTENTIONAL RED (P4.15.9). A `DisclosureGroup` whose body contains a
/// flex-grow `spacer()` must expand to the body's NATURAL content
/// height, not to the 10_000-px measurement cap.
#[test]
fn disclosure_grow_body_expands_to_natural_content_height_not_cap() {
    const VIEW: Size = Size {
        width: 400.0,
        height: 300.0,
    };

    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded: Signal<bool> = Signal::new(true);
            // Two intrinsic 20-px leaves + a grow spacer between them.
            // The spacer is the trip premise: `Column::layout`'s
            // `any_grow` arm substitutes the constraint max (the
            // 10_000 cap) for the content height.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(14).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(test_box(80.0, LEAF_H))
                    .child(spacer())
                    .child(test_box(80.0, LEAF_H))
            });
            let dg = runtime.scope_run(|| DisclosureGroup::new("Section", expanded).body(body));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dg));
            runtime.set_root(root_id);

            // Frame 1 — populate `measured_body_height` through the
            // production `__lay_out_children` pre-measure.
            runtime.layout(VIEW);

            // Snap the expand animation to 100% of the measured height
            // (deterministic __test-support seam; the OBSERVABLE below is
            // still the committed WidgetBounds, not this hook).
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref
                    .get(root_id)
                    .expect("DisclosureGroup root present in arena")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root widget is the DisclosureGroup");
                dg_ref.__set_animation_progress_for_test(1.0);
            }

            // Frame 2 — commit rects at the fully-expanded height.
            runtime.layout(VIEW);

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("DisclosureGroup root present in arena")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                1,
                "DisclosureGroup must expose exactly its body child, got {}",
                child_ids.len()
            );

            let bounds = runtime.bounds_for_test_support();
            let body_rect = bounds
                .get(child_ids[0])
                .expect("body must have a bounds entry after Runtime::layout");
            let group_rect = bounds
                .get(root_id)
                .expect("group must have a bounds entry after Runtime::layout");

            // Leg 1 (primary, band-aid-immune): the fully-expanded body
            // resolves to its NATURAL content height (2 × 20 px), not
            // the 10_000-px measurement cap and not a clamp of it.
            assert!(
                (body_rect.size.height - CONTENT_H).abs() <= EPS,
                "expanded body height must be the natural content height \
                 {CONTENT_H}±{EPS}, got {} (the 10_000-px cap leaking through \
                 Column's any_grow intrinsic substitute)",
                body_rect.size.height
            );

            // Leg 2 (downstream containment): the body stays inside the
            // DisclosureGroup's own committed bounds.
            let body_bottom = body_rect.origin.y + body_rect.size.height;
            let group_bottom = group_rect.origin.y + group_rect.size.height;
            assert!(
                body_bottom <= group_bottom + EPS,
                "body bottom {} must not spill below the group bottom {}",
                body_bottom,
                group_bottom
            );
        });
    });
}
