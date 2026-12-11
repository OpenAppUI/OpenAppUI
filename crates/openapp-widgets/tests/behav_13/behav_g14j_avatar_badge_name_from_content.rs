//! **GAPS G14j (batch B3) — Avatar + Badge name-from-content by default.**
//!
//! Extends the G14i name-from-content flip (Button/ToggleButton/Chip/Text) to
//! the Avatar + Badge display widgets: each names + publishes its own AccessKit
//! node from its natural content with ZERO a11y calls, exactly like the web
//! exposes `<button>Save</button>`.
//!
//! - **Avatar** — the rendered `name` field (e.g. "Alice Cooper") is the AT
//!   name; natural default role [`AxRole::Image`] (an avatar IS imagery —
//!   live-VO follow-up; was `Generic` riding the named-Generic → Group
//!   promotion, which made VoiceOver announce "…, group").
//! - **Badge (OWNER RULING)** — count badges name themselves from the visible
//!   formatted count pill text ("5" / "99+"); label badges from the label
//!   text; **Dot badges stay `None` ALWAYS** (nothing to say) — even with an
//!   explicit role — unless an explicit name was given. Natural default role
//!   [`AxRole::Generic`]. A `hide_when_zero` count badge at 0 renders nothing
//!   and therefore contributes no content name.
//!
//! Resolution priority (unchanged order, content added as the final source):
//!   1. explicit `.accessibility_label(..)` / `.accessibility_role(role).accessibility_label(..)`
//!   2. the natural visible content — NAME-FROM-CONTENT  ← this change
//!   3. nothing → `None` (a truly-contentless widget has no name)
//!
//! # Why each arm is RED pre-flip
//!
//! At base both widgets are OPT-IN-SILENT: their `accessibility()` gate is
//! `if accessibility_role.is_none() && accessibility_name.is_none() { return
//! None }`, so every plain-widget-with-content arm below (`avatar("Alice
//! Cooper")`, `Badge::count(5)`, `Badge::label("NEW")`, the overflow "99+"
//! arm, the visible-zero "0" arm) panics at its `.expect(..)` — the widget
//! returns `None` with no builder. The Badge role-only-Dot arm is ALSO red at
//! base for the opposite reason: pre-flip a `Badge::dot().accessibility(role,
//! None)` publishes an unnamed node, so the `is_none()` assertion fires (the
//! owner ruling makes role-only dots silent). The override / explicit-role /
//! empty→None arms pin the invariants that must SURVIVE the flip.
//!
//! # AP#18 revert-replay
//!
//! - Revert either widget's gate back to the opt-in shape (drop the
//!   `&& content.is_empty()` term / the content read) → every
//!   name-from-content `.expect(..)` arm re-REDs.
//! - Revert the content name-tier (`.or_else(|| Some(content..))` /
//!   `(!content.is_empty()).then(..)`) → the name `assert_eq!`s re-RED while
//!   the node still publishes.
//! - Revert the Badge Dot-kind early `return None` (publish role-only dots
//!   again) → the role-only-dot `is_none()` arm re-REDs.
//! - Revert the Badge `is_hidden()` empty-content arm → the
//!   hidden-zero-count `is_none()` arm re-REDs.
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `<T as Widget>::accessibility()` (the method the framework's
//! step-10 `publish_ax` invokes) — no internal-field proxies.
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::{AxRole, AxState};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{avatar, Avatar, Badge};

// ─── Avatar ─────────────────────────────────────────────────────────────────

// (a) plain avatar WITH content → Some(node), natural role, name-from-content.
#[test]
fn named_avatar_names_itself_from_its_rendered_name() {
    on_main(|| {
        let av: Avatar = avatar("Alice Cooper");
        let node = <Avatar as Widget>::accessibility(&av)
            .expect("a named avatar must publish a named node with no a11y call");
        assert_eq!(node.name.as_deref(), Some("Alice Cooper"));
        assert_eq!(node.role, AxRole::Image, "natural default role is Image");
        assert!(
            node.value.is_none(),
            "avatars carry no AT value (unchanged)"
        );
        // Invariant 3 — state stays the untouched default.
        let d = AxState::default();
        assert_eq!(node.state.disabled, d.disabled);
        assert_eq!(node.state.focused, d.focused);
        assert_eq!(node.state.selected, d.selected);
        assert_eq!(node.state.checked, d.checked);
        assert!(node.state.expanded.is_none());
    });
}

// (b) empty avatar, no builder → None (nothing to name).
#[test]
fn empty_avatar_with_no_builder_publishes_nothing() {
    on_main(|| {
        let av: Avatar = avatar("");
        assert!(
            <Avatar as Widget>::accessibility(&av).is_none(),
            "an avatar with an empty rendered name and no a11y builder has \
             nothing to name → None"
        );
    });
}

// (c) explicit `.accessibility_label` override WINS over the rendered name.
#[test]
fn avatar_explicit_label_wins_over_rendered_name() {
    on_main(|| {
        let av: Avatar = avatar("Alice Cooper").accessibility_label("Alice's avatar");
        let node = crate::common::published_root_node(|| av).expect("node");
        assert_eq!(node.name.as_deref(), Some("Alice's avatar"));
    });
}

// (d) an explicit role is preserved (name still falls back to content).
#[test]
fn avatar_explicit_role_is_preserved() {
    on_main(|| {
        let av: Avatar = avatar("Bob").accessibility_role(AxRole::Button);
        let node = crate::common::published_root_node(|| av).expect("node");
        assert_eq!(node.role, AxRole::Button, "explicit role preserved");
        assert_eq!(
            node.name.as_deref(),
            Some("Bob"),
            "content name-tier still applies under an explicit role"
        );
    });
}

// ─── Badge ──────────────────────────────────────────────────────────────────

// (a) count/label badges WITH content → Some(node), Generic, kind text as name.
#[test]
fn count_and_label_badges_name_themselves_from_kind_text() {
    on_main(|| {
        let b: Badge = Badge::count(5u32);
        let node = <Badge as Widget>::accessibility(&b)
            .expect("a count badge must publish a named node with no a11y call");
        assert_eq!(node.name.as_deref(), Some("5"));
        assert_eq!(node.role, AxRole::Generic, "natural default role");
        assert!(node.value.is_none(), "badges carry no AT value (unchanged)");

        // The name is the VISIBLE pill text — the overflow formatter applies.
        let overflow: Badge = Badge::count(150u32).max_count(99);
        let onode = <Badge as Widget>::accessibility(&overflow).expect("node");
        assert_eq!(
            onode.name.as_deref(),
            Some("99+"),
            "the formatted (overflow-suffixed) count text is the AT name"
        );

        let l: Badge = Badge::label("NEW");
        let lnode = <Badge as Widget>::accessibility(&l)
            .expect("a label badge must publish a named node with no a11y call");
        assert_eq!(lnode.name.as_deref(), Some("NEW"));
        assert_eq!(lnode.role, AxRole::Generic);
    });
}

// (b) contentless badges → None: Dot always; hidden zero-count; empty label.
#[test]
fn contentless_badges_publish_nothing() {
    on_main(|| {
        // Dot — pure decoration, nothing to say.
        assert!(
            <Badge as Widget>::accessibility(&Badge::dot()).is_none(),
            "a Dot badge with no explicit name publishes None"
        );
        // Hidden count (hide_when_zero default true at 0) renders nothing.
        assert!(
            <Badge as Widget>::accessibility(&Badge::count(0u32)).is_none(),
            "a hidden zero-count badge renders nothing → nothing to name → None"
        );
        // A VISIBLE zero (hide_when_zero(false)) names itself "0".
        let visible_zero: Badge = Badge::count(0u32).hide_when_zero(false);
        let znode = <Badge as Widget>::accessibility(&visible_zero)
            .expect("a visible zero-count badge names itself");
        assert_eq!(znode.name.as_deref(), Some("0"));
        // Empty label text has nothing to name.
        assert!(
            <Badge as Widget>::accessibility(&Badge::label("")).is_none(),
            "an empty-text label badge publishes None"
        );
    });
}

// (c) explicit `.accessibility_label` override WINS over the kind text.
#[test]
fn badge_explicit_label_wins_over_kind_text() {
    on_main(|| {
        let b: Badge = Badge::count(5u32).accessibility_label("5 unread");
        let node = crate::common::published_root_node(|| b).expect("node");
        assert_eq!(node.name.as_deref(), Some("5 unread"));
        assert_eq!(node.role, AxRole::Generic);
    });
}

// (d) an explicit role is preserved (name still falls back to kind text).
#[test]
fn badge_explicit_role_is_preserved() {
    on_main(|| {
        let b: Badge = Badge::label("NEW").accessibility_role(AxRole::Paragraph);
        let node = crate::common::published_root_node(|| b).expect("node");
        assert_eq!(node.role, AxRole::Paragraph, "explicit role preserved");
        assert_eq!(
            node.name.as_deref(),
            Some("NEW"),
            "content name-tier still applies under an explicit role"
        );
    });
}

// Batch-specific OWNER RULING arms — Dot badges are silent unless NAMED.
#[test]
fn dot_badge_stays_none_even_with_a_role_unless_explicitly_named() {
    on_main(|| {
        // Role-only dot: pre-flip this published an unnamed node; the owner
        // ruling makes it silent (an unnamed dot announces nothing).
        let role_only: Badge = Badge::dot().accessibility_role(AxRole::Generic);
        assert!(
            crate::common::published_root_node(|| role_only).is_none(),
            "owner ruling — a role-only Dot badge publishes None"
        );
        // An explicit name opts the dot in (explicit always wins).
        let named: Badge = Badge::dot().accessibility_label("Unread");
        let node = crate::common::published_root_node(|| named)
            .expect("an explicitly-named Dot badge publishes");
        assert_eq!(node.name.as_deref(), Some("Unread"));
        assert_eq!(node.role, AxRole::Generic);
        // Explicit role + explicit name both preserved on a dot.
        let both: Badge = Badge::dot()
            .accessibility_role(AxRole::Paragraph)
            .accessibility_label("Alert");
        let bnode = crate::common::published_root_node(|| both).expect("node");
        assert_eq!(bnode.role, AxRole::Paragraph);
        assert_eq!(bnode.name.as_deref(), Some("Alert"));
    });
}
