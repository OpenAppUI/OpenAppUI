//! **GAPS G14 follow-on (g) — DisclosureGroup: one-arg `.accessibility_label`
//! shorthand + native accessible name from an in-house glyph.**
//!
//! The G14d "hide it like the web, but better" tier, extended to
//! [`DisclosureGroup`]. A disclosure is, in AccessKit terms, an *expandable
//! button* (the load-bearing semantic is the published `state.expanded` flag).
//! A first-party `OpenIcon` carries a known identity, so an icon-only
//! disclosure built from one can name ITSELF for assistive tech with no
//! `.accessibility_label` call — something the web cannot do for an opaque
//! `<svg>`. The name-resolution priority the disclosure uses:
//!
//!   1. `.accessibility_label("…")`  — explicit override, always wins
//!   2. the icon's `semantic_name()` — the in-house glyph's baked-in name  ← NEW
//!   3. None                         — raw user SVG stays opaque (needs #1)
//!
//! (G14j UPDATE — the "separate, out-of-scope concern" this parenthetical once
//! deferred has since LANDED: the header `label` is now folded in as the final
//! NAME-FROM-CONTENT tier, below the icon's `semantic_name`. The former
//! `plain → None` pin is re-derived to the new contract in
//! `plain_disclosure_names_itself_from_the_header_label` below; the full
//! name-from-content matrix lives in
//! `behav_g14j_disclosure_groupbox_name_from_content.rs`.)
//!
//! # The gap this witness pins
//!
//! At the current base
//! (`crates/openapp-widgets/src/disclosure_group.rs`,
//! `impl Widget for DisclosureGroup { fn accessibility(&self) … }`, ~line 900)
//! the disclosure is OPT-IN on a role ALONE and is BLIND to both the one-arg
//! shorthand and the icon:
//!
//!   * there is NO `.accessibility_label(name)` one-arg builder — the only way
//!     to name a disclosure is the two-arg `.accessibility_role(role).accessibility_label(name)`,
//!     so the ergonomic icon-only path does not exist (this is the COMPILE-gap
//!     that RED-flags the whole file at base — the method is absent);
//!   * the publish GATE is `let role = self.accessibility_role?;` — it fires
//!     ONLY when a role was supplied, so a named-glyph disclosure
//!     (`DisclosureGroup::new("", sig).icon(owned_icon(OpenIcon::SettingsGear))`)
//!     publishes NOTHING; and
//!   * the name is resolved as `name: self.accessibility_name.clone()` (~line
//!     908) — there is NO icon-name tier, so even when the gate is otherwise
//!     open the glyph never supplies a name.
//!
//! The maker closes ALL THREE halves, mirroring the LANDED G14d template in
//! `crates/openapp-widgets/src/button.rs` (`ToggleButton::accessibility`,
//! ~line 2911, the opt-in gate template):
//!
//! ```ignore
//! let icon_name = self.icon.as_ref().and_then(|i| i.semantic_name());
//! if self.accessibility_role.is_none()
//!     && self.accessibility_name.is_none()
//!     && icon_name.is_none()
//! {
//!     return None;
//! }
//! // a disclosure is an expandable button — default the role to Button when
//! // only a name / icon supplied it; an explicit `.accessibility(role, …)`
//! // still wins.
//! let role = self.accessibility_role.unwrap_or(openapp_a11y::AxRole::Button);
//! let name = self
//!     .accessibility_name
//!     .clone()
//!     .or_else(|| icon_name.map(str::to_owned));
//! ```
//!
//! A RAW user SVG (`openapp_paint::Icon::template`) carries no
//! `semantic_name`, so `icon_name` is `None`: the gate stays shut and an
//! unlabeled raw-icon disclosure publishes nothing (opaque, exactly like an
//! `<svg>` on the web). This is the load-bearing band-aid guard — a naive
//! "publish whenever `icon.is_some()`" would wrongly name the opaque disclosure
//! and FAILS `raw_svg_icon_disclosure_without_a_label_is_opaque` below. Likewise
//! `unwrap_or(AxRole::Button)` (NOT a hard-coded `AxRole::Button`) is pinned by
//! `explicit_accessibility_role_is_preserved` — a `.accessibility(Generic, …)`
//! caller must keep `Generic`.
//!
//! # AP#18 revert → re-RED
//!
//! Reverting ANY half re-REDs this witness:
//!   * delete the `pub fn accessibility_label` builder and the whole file fails
//!     to COMPILE again (the method is absent) — every test goes RED;
//!   * drop `icon_name.is_none()` from the gate and the icon-only disclosure
//!     publishes `None` again (`icon_only_disclosure_names_itself_from_the_glyph`
//!     panics on the absent node);
//!   * drop the `.or_else(|| icon_name…)` name tier and the published node's
//!     `name` is `None` (the same test's name assertion fails);
//!   * gate the publish on `icon.is_some()` instead of `icon_name.is_some()` and
//!     `raw_svg_icon_disclosure_without_a_label_is_opaque` fails;
//!   * hard-code the role to `AxRole::Button` instead of `unwrap_or` and
//!     `explicit_accessibility_role_is_preserved` fails.
//!
//! # What the witness reads
//!
//! The REAL `openapp_widget::AccessibilityNode` returned by
//! `<DisclosureGroup as openapp_widget::Widget>::accessibility(&dg)` — never a
//! proxy. The disclosure-specific `state.expanded` flag is asserted so the
//! maker cannot regress the load-bearing expandable-button semantic while
//! wiring the name. Authored RED-first. DO NOT delete or `#[ignore]`. Registry
//! pointer: `docs/GAPS.md` §G14.
//!
//! ## Maker API — implement this EXACT public signature verbatim
//!
//! One NEW public builder on `impl DisclosureGroup` (mirrors
//! `Button::accessibility_label` / `Chip::accessibility_label` verbatim):
//!
//! ```ignore
//! pub fn accessibility_label(mut self, name: impl Into<String>) -> Self {
//!     self.accessibility_name = Some(name.into());
//!     self
//! }
//! ```
//!
//! plus the BEHAVIOR change inside the existing trait method (no new public
//! signature): `fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode>`.
//!
//! It reuses the already-shipped surface it composes over:
//!   * `openapp_widgets::DisclosureGroup::new(label: impl Into<MaybeSignal<String>>, expanded: Signal<bool>) -> DisclosureGroup`
//!   * `DisclosureGroup::icon(self, icon: openapp_paint::Icon) -> DisclosureGroup`
//!   * `DisclosureGroup::accessibility(self, role: openapp_a11y::AxRole, name: Option<&str>) -> DisclosureGroup`
//!   * `openapp_paint::Icon::semantic_name(&self) -> Option<&str>`
//!   * `openapp_icons::owned_icon(OpenIcon) -> openapp_paint::Icon`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::DisclosureGroup;

/// A renderable raw SVG (has a path) that did NOT come from the in-house
/// registry — the "outside glyph" case; it carries no semantic name.
const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

// ── precondition: the plumbing this witness stands on is sound ─────────────
// Pins that the RED below is the DisclosureGroup gap, not a stale
// glyph-name/parse setup. No `Signal` here → no `on_main` needed.
#[test]
fn preconditions_glyph_names_and_raw_svg_are_as_expected() {
    // In-house glyphs thread their baked name onto the paint resource —
    // single word AND the multi-word sentence-cased de-kebab path.
    assert_eq!(owned_icon(OpenIcon::Bold).semantic_name(), Some("Bold"));
    assert_eq!(
        owned_icon(OpenIcon::SettingsGear).semantic_name(),
        Some("Settings gear"),
    );
    // …and a raw user SVG parses but is opaque (no name).
    let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
    assert_eq!(raw.semantic_name(), None);
}

// ── the shorthand: `.accessibility_label(..)` names + publishes ────────────
#[test]
fn accessibility_label_names_and_publishes() {
    on_main(|| {
        // The one-arg shorthand: no role argument required.
        let dg: DisclosureGroup = DisclosureGroup::new("Advanced filters", Signal::new(true))
            .accessibility_label("Advanced filters");
        let node = crate::common::published_root_node(|| dg).expect(
            "a `.accessibility_label(..)` disclosure opts into AT publishing \
             with no role argument — the one-arg shorthand.",
        );
        assert_eq!(node.name.as_deref(), Some("Advanced filters"));
        // A disclosure is an expandable button: role defaults to Button when
        // only a name supplied it.
        assert_eq!(node.role, openapp_a11y::AxRole::Button);
        // The load-bearing disclosure semantic must survive the name wiring:
        // the expanded flag is published (constructed expanded=true).
        assert_eq!(
            node.state.expanded,
            Some(true),
            "the expandable-button semantic (state.expanded) must still publish."
        );
    });
}

// ── the magic: an icon-only disclosure names itself, zero a11y calls ───────
#[test]
fn icon_only_disclosure_names_itself_from_the_glyph() {
    on_main(|| {
        // No label-derived AT name, no .accessibility_label — a bare glyph
        // disclosure header (the settings-section shape).
        let dg: DisclosureGroup =
            DisclosureGroup::new("", Signal::new(false)).icon(owned_icon(OpenIcon::SettingsGear));
        let node = <DisclosureGroup as Widget>::accessibility(&dg).expect(
            "an icon-only disclosure built from an in-house glyph must opt into \
             AT publishing and name itself — no .accessibility_label needed",
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Settings gear"),
            "an icon-only disclosure built from OpenIcon::SettingsGear must \
             announce \"Settings gear\" with no .accessibility_label call — the \
             glyph names it (via the real semantic_name, not a hard-coded value)."
        );
        // Role stays the disclosure's natural default (expandable button).
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Button,
            "an icon-named disclosure publishes with the default AxRole::Button."
        );
    });
}

// ── override: the explicit label wins over the glyph's generic name ────────
#[test]
fn explicit_label_overrides_the_glyph_name() {
    on_main(|| {
        let dg: DisclosureGroup = DisclosureGroup::new("", Signal::new(false))
            .icon(owned_icon(OpenIcon::SettingsGear))
            .accessibility_label("Network options");
        let node = crate::common::published_root_node(|| dg).expect("labeled disclosure publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Network options"),
            "the call site's .accessibility_label must win over the glyph's \
             generic name (a gear that means \"Network options\")."
        );
    });
}

// ── the two-arg builder's explicit ROLE is preserved (unwrap_or, not hard) ──
#[test]
fn explicit_accessibility_role_is_preserved() {
    on_main(|| {
        // A caller who names the role via the existing two-arg builder must
        // keep it — the maker's default-to-Button applies ONLY when no explicit
        // role was supplied (`unwrap_or(AxRole::Button)`, not a hard-coded one).
        let dg: DisclosureGroup = DisclosureGroup::new("Section", Signal::new(false))
            .accessibility_role(openapp_a11y::AxRole::Generic)
            .accessibility_label("Section");
        let node =
            crate::common::published_root_node(|| dg).expect("explicit-role disclosure publishes");
        assert_eq!(node.name.as_deref(), Some("Section"));
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Generic,
            "an explicit .accessibility(Generic, ..) must NOT be overwritten by \
             the Button default — the default only fills a missing role."
        );
    });
}

// ── G14j re-derivation of the retired `plain → None` pin: a labeled plain
//    disclosure now NAMES ITSELF from its header label (name-from-content);
//    only a truly-EMPTY disclosure stays None ─────────────────────────────────
#[test]
fn plain_disclosure_names_itself_from_the_header_label() {
    on_main(|| {
        // No .accessibility / .accessibility_label, no icon: the G14j
        // name-from-content default publishes the header label as the name.
        // (Pre-G14j this arm was the opt-in `plain → None` pin; re-derived —
        // not deleted — to the new contract per the sweep's fallout rule.)
        let dg: DisclosureGroup = DisclosureGroup::new("Just a header", Signal::new(false));
        let node = <DisclosureGroup as Widget>::accessibility(&dg).expect(
            "a labeled plain disclosure must publish a named node with no a11y \
             call (G14j name-from-content).",
        );
        assert_eq!(node.name.as_deref(), Some("Just a header"));
        assert_eq!(node.role, openapp_a11y::AxRole::Button);
        // The opt-out survives where there is genuinely nothing to name: an
        // empty header, no builder, no named icon → None (a11y_audit flags it).
        let empty: DisclosureGroup = DisclosureGroup::new("", Signal::new(false));
        assert!(
            <DisclosureGroup as Widget>::accessibility(&empty).is_none(),
            "an empty-header disclosure with no a11y builder and no named icon \
             still publishes nothing — the None gate moved to truly-empty, it \
             did not vanish."
        );
    });
}

// ── outside glyph stays opaque — exactly like an <svg> on the web ──────────
#[test]
fn raw_svg_icon_disclosure_without_a_label_is_opaque() {
    on_main(|| {
        // Icon-only disclosure with a RAW svg + no label: nothing to name it → no node.
        let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let dg: DisclosureGroup = DisclosureGroup::new("", Signal::new(false)).icon(raw);
        assert!(
            <DisclosureGroup as Widget>::accessibility(&dg).is_none(),
            "a raw user SVG carries no semantic name; an icon-only disclosure \
             with one and no .accessibility_label publishes nothing (opaque, like \
             web). Gating on icon.is_some() instead of the glyph's semantic_name \
             would wrongly name this disclosure."
        );
        // …and .accessibility_label is exactly how they name it.
        let raw2 = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let named: DisclosureGroup = DisclosureGroup::new("", Signal::new(false))
            .icon(raw2)
            .accessibility_label("Company section");
        let node = crate::common::published_root_node(|| named).expect("named now publishes");
        assert_eq!(node.name.as_deref(), Some("Company section"));
    });
}
