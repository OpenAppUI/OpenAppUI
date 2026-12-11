//! **P3.7.30a — Badge × A11y Matrix-1 closure (Phase-4-widget fold).**
//!
//! Pins the AccessKit opt-in shape for the `Badge` widget. Matrix 1 row
//! 79 (Badge × A11y) was `✗ [P3.7-PHASE4-FOLD-GAP-B]` pre-P3.7.30a;
//! this card lifts it to `✓` via this witness per
//! `docs/build/phase3.7/p3-7-30-phase4-widget-a11y-backfill.md` §2.1.
//!
//! # Production A11y disposition
//!
//! Badges are **decorative annotation by default** — the user opts in
//! to AT publication when the badge content carries semantic meaning
//! (e.g., an unread-count badge announces "5 unread"). Per
//! `crates/openapp-widgets/src/badge.rs:287-300`, the
//! `Badge::accessibility(role, name)` builder accepts any
//! `openapp_a11y::AxRole`; the module rustdoc recommends
//! `AxRole::Generic` for the decorative-annotation use case.
//!
//! # Maker-honesty disclosure (AxRole enum deviation)
//!
//! The P3.7.30a spec § "Expected AxRole" column for Badge said
//! `AxRole::Label (decorative) — opt-in`. The framework's `AxRole`
//! enum (`openapp-a11y/src/lib.rs:91-154`) does NOT have a `Label`
//! variant. The closest analogues are:
//!
//! - `AxRole::Generic` — "A widget with no semantic role; used for
//!   layout-only containers" (line 116). The Badge production rustdoc
//!   at `badge.rs:287-291` explicitly recommends this variant
//!   ("badges are decorative annotation; the name communicates the
//!   semantic count to AT clients").
//! - `AxRole::Decorative` — "Ignored by the accessibility tree
//!   (decorative imagery, etc.)" (line 118). This would HIDE the
//!   badge from AT entirely — wrong for an unread-count badge.
//!
//! **Decision:** use `AxRole::Generic` (per the Badge module rustdoc's
//! own recommendation) + document the deviation here. The audit
//! footnote `[P3.7.30a-B]` cites this disposition.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Production state on main HEAD `d7626a1` — `crates/openapp-widgets/src/badge.rs`
//! already houses both
//!
//! - the `Badge::accessibility(role, name)` opt-in builder (lines
//!   287-300), AND
//! - the `Widget::accessibility()` impl (lines 587-595) that returns
//!   `Some(AccessibilityNode { role, name, value: None, state:
//!   AxState::default() })` IFF the builder was previously called.
//!
//! Design intent matches production exactly; this witness lands
//! GREEN-on-landing per the Phase 3.7 D1 BINDING.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `badge.rs:588` (`let role = self.accessibility_role?;`)
//!   → `return None;` flips
//!   `badge_publishes_accesskit_node_when_accessibility_builder_called`
//!   RED at the `.expect("accessibility builder was called → Some(node)")`
//!   call site.
//! - Revert the GAPS G14 name-from-content gate (back to the opt-in
//!   `if role.is_none() && name.is_none() { return None }`) flips
//!   `badge_names_itself_from_kind_text_and_dot_stays_none` RED at the
//!   count-badge `.expect(..)` call site; revert the Dot-kind early
//!   `return None` (publish role-only dots again) flips its role-only-dot
//!   `assert!(..is_none())` arm RED.

#![forbid(unsafe_code)]

use openapp_a11y::{AxRole, AxState};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Badge;

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Badge; kind=mechanism-witness; mechanism=Badge::accessibility() returns AccessibilityNode { role: AxRole::Generic, name, value: None, state: AxState::default() } when accessibility(role, name) builder was called — per crates/openapp-widgets/src/badge.rs:587-595
#[test]
fn badge_publishes_accesskit_node_when_accessibility_builder_called() {
    crate::common::on_main(|| {
        // Count Badge with explicit a11y opt-in — recommended role per the
        // Badge module rustdoc is AxRole::Generic + a human-readable name
        // that announces the badge content (e.g., "5 unread").
        let b = Badge::count(5u32)
            .accessibility_role(AxRole::Generic)
            .accessibility_label("5 unread");
        let node = crate::common::published_root_node(|| b)
            .expect("accessibility builder was called → Some(node)");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "P3.7.30a — Badge::accessibility(AxRole::Generic, ...) must \
             publish AccessibilityNode with role = AxRole::Generic (the \
             canonical decorative-annotation role per Badge module rustdoc \
             at badge.rs:287-291; AxRole::Generic maps to \
             accesskit::Role::GenericContainer per openapp-a11y/src/lib.rs:259). \
             Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("5 unread"),
            "P3.7.30a — Some(name) must propagate verbatim onto \
             AccessibilityNode.name (this is how a count Badge announces \
             its semantic content to AT clients — the visual '5' is \
             decorative, the name 'X unread' is load-bearing). Got name = {name:?}.",
            name = node.name,
        );
        assert!(
            node.value.is_none(),
            "P3.7.30a — Badge AccessibilityNode.value is None per the \
             production impl at badge.rs:592 (Badge does not publish its \
             numeric count as AT value in v0.1; the name field carries \
             the semantic announcement). Got value = {value:?}.",
            value = node.value,
        );
        let default_state = AxState::default();
        assert_eq!(
            node.state.disabled, default_state.disabled,
            "P3.7.30a — Badge publishes state == AxState::default() \
             (Badge is non-interactive per badge.rs:556-562 — \
             Widget::handle returns Ignored unconditionally; no \
             disabled / focused / selected semantic)."
        );
        assert_eq!(node.state.focused, default_state.focused);
        assert_eq!(node.state.selected, default_state.selected);
        assert_eq!(node.state.checked, default_state.checked);
        assert!(node.state.expanded.is_none());
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Badge; kind=mechanism-witness; mechanism=Badge::accessibility() names + publishes count/label badges from their visible kind text with NO builder (GAPS G14 name-from-content, owner ruling); Dot badges stay None always unless an explicit name was given
// RE-DERIVED for the GAPS G14 name-from-content flip. The old opt-in-silent
// pin (`Badge::count(5)` → `None`) is the deliberate contract the flip
// changes (OWNER RULING): count/label badges now announce their visible
// kind text to AT with ZERO a11y calls; a Dot badge has nothing to say and
// stays `None` — even with an explicit role — unless an explicit name was
// supplied.
#[test]
fn badge_names_itself_from_kind_text_and_dot_stays_none() {
    crate::common::on_main(|| {
        // Count badge — the formatted count pill text is the AT name.
        let b = Badge::count(5u32);
        let node = <Badge as Widget>::accessibility(&b)
            .expect("GAPS G14 — a count Badge publishes itself with no a11y call");
        assert_eq!(
            node.name.as_deref(),
            Some("5"),
            "name-from-content: the visible count text drives the AT label"
        );
        assert_eq!(node.role, AxRole::Generic, "natural default role");
        // Label badge — the label text is the AT name.
        let l = Badge::label("NEW");
        let lnode = <Badge as Widget>::accessibility(&l)
            .expect("GAPS G14 — a label Badge publishes itself with no a11y call");
        assert_eq!(lnode.name.as_deref(), Some("NEW"));
        assert_eq!(lnode.role, AxRole::Generic);
        // Dot badge — pure decoration: None ALWAYS, even with an explicit
        // role, unless an explicit name was given (owner ruling).
        assert!(
            <Badge as Widget>::accessibility(&Badge::dot()).is_none(),
            "GAPS G14 — a Dot badge has nothing to say → None"
        );
        assert!(
            <Badge as Widget>::accessibility(&Badge::dot().accessibility_role(AxRole::Generic))
                .is_none(),
            "GAPS G14 owner ruling — a role-only Dot badge still publishes None \
             (an unnamed dot node announces nothing)"
        );
        let named_dot = Badge::dot().accessibility_label("Unread");
        let dnode = crate::common::published_root_node(|| named_dot)
            .expect("an explicitly-named Dot badge publishes");
        assert_eq!(dnode.name.as_deref(), Some("Unread"));
    });
}
