//! PROVE-IT bug #07 [P3] — Incremental AX publish picks an ARBITRARY node
//! for `TreeUpdate.focus` when the focused widget has no published a11y node.
//!
//! # The defect (crates/openapp-widget/src/accessibility_publish.rs:644)
//!
//! `publish_ax_incremental_with_lookup` computes the published focus as:
//!
//! ```text
//! let focus = focused_widget
//!     .and_then(|id| state.ax_published_nodes.get(&id).copied())
//!     .or_else(|| nodes.first().map(|(id, _)| *id))   // <-- BUG
//!     .unwrap_or(accesskit::NodeId(0));
//! ```
//!
//! When the focused widget's `accessibility()` returns `None`, it is never
//! in `ax_published_nodes`, so `.and_then(...)` is `None`. The
//! `.or_else(|| nodes.first())` arm then falls back to the FIRST entry of the
//! per-frame dirty/overlay node list — an UNRELATED widget the user is not
//! focused on (whichever AX-publishing widget happened to be dirty that
//! frame; with `HashSet`-ordered `ax_dirty_set` iteration the identity is
//! effectively arbitrary). AccessKit (and the screen reader) is then told the
//! focus is on a node the user never focused.
//!
//! Note the module rustdoc for this fn (step 3) DESCRIBES the intended,
//! correct behavior — "if `focus_changed_this_frame` AND `focused_widget` is
//! `Some(id)` AND `id` is in `state.ax_published_nodes`, set `update.focus`
//! to that NodeId; else fall back ..." — but the code at :644 dropped the
//! "focused widget must actually have a published node" guard and silently
//! grabs `nodes.first()` instead. The doc and the code disagree; this test
//! pins the doc/correct side.
//!
//! # Realistic trigger (how a real app hits it)
//!
//! Focus (click / tab) a focusable widget whose `accessibility()` returns
//! `None` — a perfectly legal shape: `is_focusable() == true` does NOT imply
//! the widget publishes an AX node (the framework's own `ImeTestWidget` is
//! exactly this shape; a custom canvas / drawing surface / focusable
//! container is the production analogue). On that same frame at least one
//! OTHER AX-publishing widget is dirty (e.g. a label whose text just
//! updated). The focus transition itself seeds the newly-focused widget into
//! `ax_dirty_set` and sets `focus_changed_this_frame` (runtime.rs:6546-6560),
//! so the publish recomputes focus — and lands on the wrong node.
//!
//! This test reproduces that with the lower-level `Runtime` publish harness
//! (the same idiom as `ax_dirty_set_per_window.rs`): focus is set through the
//! REAL `FocusManager::focus(handle)` API — the exact call a click handler
//! makes via `EventCtx::request_focus(self_handle)` — and the dirty set is
//! seeded exactly as the runtime's focus-transition arm seeds it.
//!
//! # What is asserted (Style A RED witness — assert the CORRECT behavior)
//!
//! After the incremental publish, `TreeUpdate.focus` must NOT point at the
//! unrelated AX-publishing widget (`node_id_for(ax_id) = NodeId(ax_id.raw())`).
//! The user is focused on a non-publishing widget; the published focus must
//! be the neutral window-root sentinel `NodeId(0)` (no focusable node to
//! report) or the focused widget's own id — never a random co-dirty node.
//!
//! # Predicted origin/main outcome: RED
//!
//! On buggy origin/main `update.focus == NodeId(ax_id.raw())` (the dirty
//! AX-publishing widget), so the `assert_ne!` FAILS. The test asserts the
//! post-fix behavior, so it goes GREEN only once the `nodes.first()` arm is
//! removed / guarded.
//!
//! # Why this is not a tautology
//!
//! The assertion is computed against an INDEPENDENTLY-derived expected value:
//! the AX widget's NodeId is the deterministic `NodeId(ax_id.raw())`
//! (`WindowAxState::node_id_for`, accessibility_publish.rs), obtained from the
//! widget id the arena minted — not read back from the `TreeUpdate`. A test
//! that merely re-published and compared focus to itself would pass on the
//! buggy code; this one fails on it precisely because it knows what the WRONG
//! node's id is and forbids it.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_widget::{AccessibilityNode, AxRole, EventCtx, PaintCtx, Renderable, Runtime, Widget};
use std::num::NonZeroU64;

// ── Single-thread worker shim ────────────────────────────────────────
// The signal runtime is thread-affine (openapp-signals asserts every access
// happens on the thread that first touched it). Inserting widgets / driving
// the focus signal touches that machinery, so the whole body must run on ONE
// thread. Route it through a singleton worker — the same shim
// `ax_dirty_set_per_window.rs` uses.

use openapp_test_worker::on_main;

fn make_runtime(window_raw: u64) -> Runtime {
    let window_id = WindowId::from_raw(NonZeroU64::new(window_raw).expect("non-zero"));
    Runtime::new(window_id)
}

// ── The focused widget under test: focusable, but publishes NO a11y node.
// This is the EXACT shape of the framework's own `ImeTestWidget`
// (is_focusable == true, accessibility() == None) and of any production
// focusable canvas / drawing surface / focusable container that draws its own
// focus ring rather than exposing an AT node. ─────────────────────────────
struct FocusableNoAxWidget;

impl Renderable for FocusableNoAxWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableNoAxWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 20.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "FocusableNoAxWidget"
    }
    // The crux: a focusable widget whose accessibility() is None — it never
    // appears in `ax_published_nodes`, so the focus lookup at
    // accessibility_publish.rs:644 misses for it.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

// ── A co-dirty AX-PUBLISHING widget (the "unrelated" node the buggy fallback
// grabs). Models e.g. a label whose text updated on the same frame as the
// focus change. ───────────────────────────────────────────────────────────
struct AxButtonLeaf;

impl Renderable for AxButtonLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxButtonLeaf {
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

    fn type_name(&self) -> &'static str {
        "AxButtonLeaf"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(AxRole::Button)
                .with_name(Some("co-dirty unrelated button".to_string())),
        )
    }
}

/// **PROVE-IT #07.** Focus a focusable widget whose `accessibility()` is
/// `None` while a separate AX-publishing widget is dirty the same frame; the
/// incremental publish must NOT report focus on that unrelated dirty node.
///
/// Run: `cargo test -p openapp-widget --test prove_07_ax_focus_fallback_wrong_node`
#[test]
fn focus_on_non_ax_widget_does_not_publish_arbitrary_dirty_node_as_focus() {
    on_main(|| {
        let mut runtime = make_runtime(1);

        // Insert the focusable non-AX widget (the genuine focus target) and a
        // co-dirty AX-publishing widget. The arena mints distinct WidgetIds.
        let (focus_id, focus_handle) = runtime.arena_mut().insert(Box::new(FocusableNoAxWidget));
        let (ax_id, _ax_handle) = runtime.arena_mut().insert(Box::new(AxButtonLeaf));
        assert_ne!(
            focus_id, ax_id,
            "setup: the focused non-AX widget and the co-dirty AX widget must \
             have distinct WidgetIds"
        );

        // REAL focus path: set focus on the non-AX widget through the public
        // FocusManager::focus(handle) API — the exact call a click handler
        // makes via EventCtx::request_focus(self_handle). publish_ax() reads
        // self.focus.focused(), so this is what production feeds the publisher.
        runtime.focus_mut().focus(focus_handle);
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(focus_id),
            "setup: focus must be on the non-AX widget before publish"
        );

        // Seed the per-frame AX dirty state EXACTLY as the runtime's
        // focus-transition arm does (runtime.rs:6546-6560): the newly-focused
        // widget is marked accessibility-dirty AND focus_changed_this_frame is
        // set; additionally the AX-publishing widget updated this frame, so it
        // is dirty too. (We seed directly rather than replaying a full
        // dispatch_event so the publish harness stays deterministic — the dirty
        // set + focus signal are identical to the real frame's state.)
        {
            let mut ax = runtime.ax_state_for_test();
            ax.ax_dirty_set_mut().insert(focus_id); // focused widget (no a11y node)
            ax.ax_dirty_set_mut().insert(ax_id); // co-dirty publishing widget
            *ax.focus_changed_this_frame_mut() = true;
        }

        // Drive the genuine publish path.
        let update = runtime.publish_ax().into_accesskit();

        // The co-dirty AX widget DID publish a node — sanity-check the
        // precondition so a future refactor that stops publishing it can't
        // silently turn this into a vacuous pass.
        let ax_node_id = accesskit::NodeId(ax_id.raw().get());
        assert!(
            update.nodes.iter().any(|(id, _)| *id == ax_node_id),
            "precondition: the co-dirty AX-publishing widget must have produced \
             a node in the TreeUpdate (NodeId {:?}); got node ids {:?}",
            ax_node_id,
            update.nodes.iter().map(|(id, _)| *id).collect::<Vec<_>>()
        );

        // The focused widget is non-publishing, so it has NO node — confirm it
        // never entered ax_published_nodes (the lookup at :644 misses for it).
        assert!(
            !runtime
                .ax_state_for_test()
                .ax_published_nodes()
                .contains_key(&focus_id),
            "precondition: the focused non-AX widget must NOT have a published \
             node (accessibility() is None)"
        );

        // ── THE BUG ASSERTION (Style A — assert correct post-fix behavior) ──
        // Focus is on a NON-publishing widget. The published focus must NOT be
        // the unrelated co-dirty AX widget. On buggy origin/main the
        // `.or_else(|| nodes.first())` arm picks exactly that node, so this
        // FAILS (RED). Post-fix the focus is the neutral NodeId(0) window-root
        // sentinel (or the focused widget's own id) — never a random dirty node.
        assert_ne!(
            update.focus, ax_node_id,
            "bug #07: focus is on a NON-AX-publishing widget (id {:?}), yet the \
             incremental publish reported focus on the UNRELATED co-dirty \
             AX-publishing widget (NodeId {:?}). \
             accessibility_publish.rs:644 falls back to `nodes.first()` when \
             the focused widget has no published node, pointing the screen \
             reader at a node the user never focused. Correct behavior: focus \
             must be the neutral NodeId(0) sentinel or the focused widget's \
             own node — never an arbitrary dirty node. Got focus = {:?}.",
            focus_id, ax_node_id, update.focus
        );
    });
}
