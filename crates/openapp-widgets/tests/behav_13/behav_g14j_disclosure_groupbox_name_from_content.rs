//! **GAPS G14j (batch B2) — name-from-content by default for DisclosureGroup +
//! GroupBox (the G14i flip extended past the button family).**
//!
//! The G14i landing made Button/ToggleButton/Chip/Text name + publish
//! themselves from their visible content with ZERO a11y calls. This batch
//! extends the same canonical flip to:
//!
//!   * [`DisclosureGroup`] — the header `label` is the content name (a
//!     disclosure header is `<button>Advanced</button>` on the web); natural
//!     default role `AxRole::Button` (an expandable button — the load-bearing
//!     `state.expanded` flag is preserved unchanged). Pre-flip the header
//!     `label` field was NOT read by `accessibility()` at all (the gate was
//!     role/name/icon-only), so every labeled-plain arm here was RED at base.
//!   * [`GroupBox`] — the `title` is the content name (`<fieldset><legend>`
//!     parity); natural default role `AxRole::Group`. The deliberate
//!     `Some("") → None` name guard is KEPT: an empty title never publishes an
//!     empty accessible name.
//!
//! Name priority (the G14i canonical order, unchanged): explicit
//! `.accessibility_label(..)` / `.accessibility(..)` override > an in-house
//! icon's `semantic_name()` (DisclosureGroup only) > the visible content
//! (header label / title) > `None` (truly-empty widget publishes nothing;
//! `a11y_audit` flags it).
//!
//! # Why each arm is RED pre-flip
//!
//! At base both widgets gate `accessibility()` on
//! `role.is_none() && name.is_none()` (+ `icon_name.is_none()` for the
//! disclosure) with NO content term:
//!
//!   * `titled_disclosure_names_itself_from_its_header_label` /
//!     `collapsed_disclosure_publishes_expanded_false_by_default` — a plain
//!     labeled disclosure returned `None` at base → the `.expect(..)` panics.
//!   * `named_icon_outranks_the_header_label` — publishes at base too (icon
//!     opt-in), but the arm pins the icon-vs-label ORDER that only exists once
//!     the label tier is wired.
//!   * `titled_group_box_names_itself_from_its_title` — a plain titled group
//!     box returned `None` at base → the `.expect(..)` panics.
//!   * The empty→`None`, explicit-override, explicit-role, and
//!     `Some("")→None`-guard arms are the invariant guards: they are GREEN at
//!     base AND after the flip — they exist so a botched flip (publish-always,
//!     hard-coded role, content-over-override) goes RED.
//!
//! # AP#18 revert → re-RED
//!
//! * DisclosureGroup: drop the `&& label.is_empty()` gate term + the
//!   `.or_else(|| (!label.is_empty()).then(..))` name tier
//!   (`disclosure_group.rs`, `fn accessibility`) → the labeled-plain arms
//!   panic at `.expect(..)` again; alternatively flip the gate to
//!   publish-always → `empty_disclosure_publishes_nothing` fails.
//! * GroupBox: drop the `&& self.title.get().is_empty()` gate term
//!   (`group_box.rs`, `fn accessibility`) → the titled-plain arm panics;
//!   replace the name's empty-title guard with `Some(self.title.get())`
//!   unconditionally → `group_box_empty_title_guard_keeps_name_none` fails.
//! * Hard-code either role (instead of `unwrap_or`) → the explicit-role
//!   preservation arms fail.
//!
//! Observable: the REAL `openapp_widget::AccessibilityNode` returned by
//! `<T as Widget>::accessibility(&w)` — the SAME method the runtime's publish
//! path invokes (`arena.get(id).and_then(|w| w.accessibility())`) — never an
//! internal-field proxy. DO NOT delete or `#[ignore]`. Registry pointer:
//! `docs/build/G14_NAME_FROM_CONTENT_SWEEP.md` §3 (Bucket A, batch B2).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{group_box, DisclosureGroup, GroupBox};

/// A renderable raw SVG (has a path) that did NOT come from the in-house
/// registry — it parses but carries no `semantic_name`, so it can never be a
/// name source (mirrors `behav_g14g`'s opaque-glyph fixture).
const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

// ═══════════════════════════ DisclosureGroup ═══════════════════════════

// ── (a) plain widget WITH content → natural role + name-from-content ───────
#[test]
fn titled_disclosure_names_itself_from_its_header_label() {
    on_main(|| {
        // No .accessibility / .accessibility_label, no icon — just the visible
        // header label. RED pre-flip: base returned None (the label field was
        // never read by accessibility()).
        let dg = DisclosureGroup::new("Advanced filters", Signal::new(true));
        let node = <DisclosureGroup as Widget>::accessibility(&dg).expect(
            "a labeled disclosure must publish a named node with no a11y call \
             (name-from-content, like <button>Advanced filters</button>)",
        );
        assert_eq!(node.name.as_deref(), Some("Advanced filters"));
        assert_eq!(
            node.role,
            AxRole::Button,
            "natural default role: a disclosure is an expandable button"
        );
        // Batch-specific state arm: the load-bearing expanded flag is UNCHANGED
        // by the name flip (constructed expanded=true).
        assert_eq!(
            node.state.expanded,
            Some(true),
            "the expandable-button semantic (state.expanded) must survive the flip"
        );
    });
}

// ── batch-specific state arm: collapsed flag also unchanged ────────────────
#[test]
fn collapsed_disclosure_publishes_expanded_false_by_default() {
    on_main(|| {
        let dg = DisclosureGroup::new("Advanced filters", Signal::new(false));
        let node = <DisclosureGroup as Widget>::accessibility(&dg)
            .expect("labeled disclosure publishes by default");
        assert_eq!(
            node.state.expanded,
            Some(false),
            "a collapsed default-published disclosure must announce collapsed \
             (state.expanded = Some(false)) — the flip changes WHEN we publish, \
             never the expanded state"
        );
    });
}

// ── (b) empty/contentless widget → None ─────────────────────────────────────
#[test]
fn empty_disclosure_publishes_nothing() {
    on_main(|| {
        // Empty label, no builder, no icon: nothing to name → None
        // (a publish-always AP#18 revert goes RED exactly here).
        let dg = DisclosureGroup::new("", Signal::new(false));
        assert!(
            <DisclosureGroup as Widget>::accessibility(&dg).is_none(),
            "an empty-header disclosure with no a11y builder and no named icon \
             has nothing to name — it publishes None (a11y_audit flags it)"
        );
        // A raw user SVG icon carries no semantic_name → still None.
        let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let dg2 = DisclosureGroup::new("", Signal::new(false)).icon(raw);
        assert!(
            <DisclosureGroup as Widget>::accessibility(&dg2).is_none(),
            "a raw (opaque) SVG glyph on an empty header is not a name source"
        );
    });
}

// ── (c) explicit .accessibility_label override WINS over content ───────────
#[test]
fn explicit_label_wins_over_the_disclosure_header_label() {
    on_main(|| {
        let dg = DisclosureGroup::new("Advanced filters", Signal::new(false))
            .accessibility_label("Filter options");
        let node = crate::common::published_root_node(|| dg).expect("labeled disclosure publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Filter options"),
            "the call site's .accessibility_label must always win over the \
             visible header label (invariant 1)"
        );
    });
}

// ── (d) explicit role is preserved; content still names it ─────────────────
#[test]
fn explicit_role_is_preserved_on_a_content_named_disclosure() {
    on_main(|| {
        // Two-arg builder sets an explicit role with NO explicit name: the role
        // must be preserved (unwrap_or, not hard-coded Button) while the name
        // still resolves from the header label.
        let dg =
            DisclosureGroup::new("Section", Signal::new(false)).accessibility_role(AxRole::Generic);
        let node =
            crate::common::published_root_node(|| dg).expect("explicit-role disclosure publishes");
        assert_eq!(
            node.role,
            AxRole::Generic,
            "an explicit .accessibility(Generic, ..) must NOT be overwritten by \
             the Button default"
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Section"),
            "with no explicit name, the header label still supplies the name"
        );
    });
}

// ── priority: an in-house icon's name outranks the header label ────────────
#[test]
fn named_icon_outranks_the_header_label() {
    on_main(|| {
        // The G14i canonical order: explicit > icon semantic_name > content.
        let dg = DisclosureGroup::new("Advanced filters", Signal::new(false))
            .icon(owned_icon(OpenIcon::SettingsGear));
        let node =
            <DisclosureGroup as Widget>::accessibility(&dg).expect("icon disclosure publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Settings gear"),
            "an in-house glyph's semantic_name sits ABOVE the header-label \
             content tier (the G14i priority order)"
        );
    });
}

// ═══════════════════════════════ GroupBox ═══════════════════════════════

// ── (a) plain widget WITH content → natural role + name-from-content ───────
#[test]
fn titled_group_box_names_itself_from_its_title() {
    on_main(|| {
        // No a11y builder — just the visible title. RED pre-flip: base gated on
        // role/name only, so a plain titled box returned None.
        let gb: GroupBox = group_box("Network Settings");
        let node = <GroupBox as Widget>::accessibility(&gb).expect(
            "a titled group box must publish a named node with no a11y call \
             (name-from-content, like <fieldset><legend>Network Settings</legend>)",
        );
        assert_eq!(node.name.as_deref(), Some("Network Settings"));
        assert_eq!(
            node.role,
            AxRole::Group,
            "natural default role: the Group role"
        );
    });
}

// ── (b) empty/contentless widget → None ─────────────────────────────────────
#[test]
fn untitled_group_box_publishes_nothing() {
    on_main(|| {
        let gb: GroupBox = group_box(String::new());
        assert!(
            <GroupBox as Widget>::accessibility(&gb).is_none(),
            "an untitled group box with no a11y builder has nothing to name — \
             it publishes None (a publish-always revert goes RED here)"
        );
    });
}

// ── (c) explicit .accessibility_label override WINS over content ───────────
#[test]
fn explicit_label_wins_over_the_group_box_title() {
    on_main(|| {
        let gb: GroupBox = group_box("Network Settings").accessibility_label("Wireless");
        let node = crate::common::published_root_node(|| gb).expect("named group box publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Wireless"),
            "the call site's .accessibility_label must always win over the title \
             (invariant 1)"
        );
        assert_eq!(node.role, AxRole::Group);
    });
}

// ── (d) explicit role is preserved; title still names it ───────────────────
#[test]
fn explicit_role_is_preserved_on_a_titled_group_box() {
    on_main(|| {
        let gb: GroupBox = group_box("Site links").accessibility_role(AxRole::Navigation);
        let node =
            crate::common::published_root_node(|| gb).expect("explicit-role group box publishes");
        assert_eq!(
            node.role,
            AxRole::Navigation,
            "an explicit .accessibility(Navigation, ..) must NOT be overwritten \
             by the Generic default"
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Site links"),
            "with no explicit name, the title still supplies the name"
        );
    });
}

// ── batch-specific: the deliberate Some("") → None name guard is KEPT ──────
#[test]
fn group_box_empty_title_guard_keeps_name_none() {
    on_main(|| {
        // The gate opens via the EXPLICIT role, but the empty title must fall
        // back to name None — never Some("") (the a11y translator calls
        // set_label("") for Some("") and skips set_label for None; a
        // named-but-blank group is worse than an unnamed one).
        let gb: GroupBox = group_box(String::new()).accessibility_role(AxRole::Generic);
        let node = crate::common::published_root_node(|| gb)
            .expect("explicit role opts in even with an empty title");
        assert_eq!(
            node.name, None,
            "an empty title must publish NO name (the deliberate Some(\"\") → \
             None guard survives the G14j flip)"
        );
    });
}
