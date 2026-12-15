//! **P3.7.30c-D — Popup × A11y Matrix-1 closure (row 90) — CROSS-CRATE
//! TEST FILE LOCATION SPECIAL CASE.**
//!
//! Audit Matrix-1 cell `Popup × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-L]`
//! pre-P3.7.30c. The card § "2.3 P3.7.30c" lifts it to `✓ 1
//! [P3.7.30c-D]` via this witness.
//!
//! # Why this test lives in `crates/openapp-widget/tests/` (singular)
//!
//! `Popup<W>` is the foundation popup primitive owned by the
//! `openapp-widget` crate (singular `widget`, not the plural-`widgets`
//! sibling) at `crates/openapp-widget/src/popup.rs`. Per the P3.7.30c
//! spec § 4 Pitfall #3 (cross-crate test file location): the Popup test
//! MUST land in `crates/openapp-widget/tests/`. The wrong-crate
//! location is a test-never-runs trap; this file's discovery by
//! `cargo test -p openapp-widget --test seam_p3_7_30c_popup_accessibility`
//! is the structural proof that the test runs.
//!
//! # Mechanism
//!
//! `Popup<W>` implements `Widget::accessibility()` as a
//! **pass-through delegate** to `W::accessibility()`
//! (`crates/openapp-widget/src/popup.rs:679-685`). The delegate
//! additionally overlays `state.is_modal = true` when either
//! `dismiss_on_outside_click` or `dismiss_on_escape` is set — popups
//! with dismiss policies are effectively modal from VoiceOver's
//! focus-trap perspective.
//!
//! Per the P3.7.30c card § AxRole-enum check: the spec-suggested
//! `AxRole::Window` variant does NOT exist in v0.1
//! (`crates/openapp-a11y/src/lib.rs:91-154` closed enum). The Path A
//! v0.1 mapping for a Popup's container role is `AxRole::Dialog`. The
//! popup's `is_modal` overlay is the structural distinction from a
//! non-modal Dialog used by P3.12 ModalDialog.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert the `Popup::accessibility` body's first line `let mut inner =
//! self.content.accessibility()?;` → returns `None` even when the
//! inner publishes → the positive assertion `.expect(...)` flips RED.
//! Revert the `state.is_modal = true` overlay assignment
//! (`crates/openapp-widget/src/popup.rs:681-683`) → `node.state.is_modal`
//! reads `false` for dismissable popups → the modal assertion flips
//! RED. Each line is individually load-bearing per AP#18.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_widget::{AccessibilityNode, PaintCtx, Popup, Renderable, Widget};

// ─── Singleton main-thread worker (mirror of popup_anchor_and_dismiss.rs) ──

use openapp_test_worker::on_main;

// ─── Minimal A11y-publishing leaf widget ──────────────────────────────

/// Leaf widget whose `Widget::accessibility()` returns a fixed
/// `AccessibilityNode { role: AxRole::Dialog, name: Some("Popup body"), .. }`.
/// This is the inner `W` the `Popup<W>` test wraps.
struct DialogLeaf;

impl Renderable for DialogLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DialogLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DialogLeaf"
    }
    fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Dialog).with_name(Some("Popup body".to_string())))
    }
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Popup; kind=mechanism-witness; mechanism=Popup<W>::accessibility() publish (Widget::accessibility() pass-through delegate to W::accessibility() with is_modal overlay when dismiss-policy bits set — per popup.rs:679-685)
#[test]
fn popup_dialog_inner_delegate_publishes_dialog_role_with_name() {
    on_main(|| {
        let popup = Popup::new(DialogLeaf);
        let node = <Popup as Widget>::accessibility(&popup).expect(
            "Popup delegate returns Some when content widget publishes Some \
             — per popup.rs:679-685 pass-through delegate",
        );
        assert_eq!(
            node.role,
            AxRole::Dialog,
            "P3.7.30c-D — Popup<W> delegates the inner widget's role \
             unchanged (AxRole::Window not in v0.1 closed enum; Dialog \
             is the Path A mapping). Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Popup body"),
            "P3.7.30c-D — Popup<W> delegates the inner widget's name \
             unchanged. Got name = {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Popup; kind=mechanism-witness; mechanism=Popup<W>::accessibility() sets state.is_modal=true when dismiss_on_outside_click OR dismiss_on_escape is set (popup.rs:681-683 — popups with dismiss policies are effectively modal from VoiceOver focus-trap perspective)
#[test]
fn popup_with_default_dismiss_policy_sets_is_modal_overlay() {
    on_main(|| {
        // `Popup::new(...)` defaults to `dismiss_on_outside_click =
        // true` AND `dismiss_on_escape = true` per popup.rs:445-446;
        // the modal overlay applies.
        let popup = Popup::new(DialogLeaf);
        let node = <Popup as Widget>::accessibility(&popup)
            .expect("inner publishes Some → delegate returns Some");
        assert!(
            node.state.is_modal,
            "P3.7.30c-D — Popup<W> with default dismiss policy \
             (outside-click=true OR Escape=true) must overlay \
             state.is_modal = true on the delegated node per the \
             VoiceOver focus-trap contract documented at \
             crates/openapp-widget/src/popup.rs:675-678."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Popup; kind=mechanism-witness; mechanism=Popup<W>::accessibility() with ALL dismiss bits cleared does NOT overlay is_modal (negative leg — pins the dismiss-policy gate)
#[test]
fn popup_with_all_dismiss_bits_cleared_does_not_overlay_is_modal() {
    on_main(|| {
        let popup = Popup::new(DialogLeaf)
            .dismiss_on_outside_click(false)
            .dismiss_on_escape(false);
        let node = <Popup as Widget>::accessibility(&popup)
            .expect("inner publishes Some → delegate returns Some");
        assert!(
            !node.state.is_modal,
            "P3.7.30c-D — Popup<W> with BOTH dismiss bits cleared MUST \
             NOT overlay state.is_modal — the modal overlay is gated \
             on dismiss_on_outside_click OR dismiss_on_escape per \
             popup.rs:681."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Popup; kind=mechanism-witness; mechanism=Popup<W>::accessibility() returns None when inner W::accessibility() returns None (pure delegate; no spurious node when inner opts out)
#[test]
fn popup_returns_none_when_inner_widget_opts_out() {
    on_main(|| {
        struct OptedOutLeaf;
        impl Renderable for OptedOutLeaf {
            fn paint(
                &self,
                _ctx: &mut PaintCtx<'_>,
                _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for OptedOutLeaf {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size::default()))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }

            fn type_name(&self) -> &'static str {
                "OptedOutLeaf"
            }
            fn children(&self, _out: &mut Vec<openapp_geo::WidgetId>) {}
            // Default Widget::accessibility() returns None.
        }
        let popup = Popup::new(OptedOutLeaf);
        assert!(
            <Popup as Widget>::accessibility(&popup).is_none(),
            "P3.7.30c-D — Popup<W> is a pass-through delegate; when \
             inner W opts out (returns None), Popup MUST also return \
             None — no spurious AT-tree clutter."
        );
    });
}
