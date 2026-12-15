//! **GAPS G14 follow-on (e) — Chip: native accessible name from an in-house glyph.**
//!
//! The G14d "hide it like the web, but better" tier, extended to [`Chip`]. A
//! first-party `OpenIcon` carries a known identity, so an icon-only chip built
//! from one can name ITSELF for assistive tech with no `.accessibility_label`
//! call — something the web cannot do for an opaque `<svg>`. The
//! name-resolution priority the chip uses:
//!
//!   1. `.accessibility_label("…")`  — explicit override, always wins
//!   2. the icon's `semantic_name()` — the in-house glyph's baked-in name  ← NEW
//!   3. None                         — raw user SVG stays opaque (needs #1)
//!
//! # The gap this witness pins
//!
//! At the current base (`crates/openapp-widgets/src/chip/chip_widget.rs`,
//! `impl Widget for Chip { fn accessibility(&self) … }`, ~line 659) the chip
//! already carries `.accessibility_label` + `.icon(openapp_paint::Icon)` (from
//! G14b + the Phase-6.2 icon-sweep), but its AT node is BLIND to the icon:
//!
//!   * the publish GATE (`if self.accessibility_role.is_none() &&
//!     self.accessibility_name.is_none() { return None }`) fires ONLY on a role
//!     or an explicit name — a named in-house glyph does NOT open it, so
//!     `chip("").icon(owned_icon(OpenIcon::Bold))` publishes NOTHING; and
//!   * the name is resolved as `name: self.accessibility_name.clone()` (~line
//!     677) — there is NO icon-name tier, so even when the gate is otherwise
//!     open the glyph never supplies a name.
//!
//! The maker closes BOTH halves, mirroring the LANDED G14d template in
//! `crates/openapp-widgets/src/button.rs` (`Button::accessibility`, ~line 2911):
//!
//! ```ignore
//! let icon_name = self.icon.as_ref().and_then(|i| i.semantic_name());
//! if self.accessibility_role.is_none()
//!     && self.accessibility_name.is_none()
//!     && icon_name.is_none()
//! {
//!     return None;
//! }
//! // …role defaults to AxRole::Button (chips are dismissible buttons per HIG)…
//! let name = self
//!     .accessibility_name
//!     .clone()
//!     .or_else(|| icon_name.map(str::to_owned));
//! ```
//!
//! A RAW user SVG (`openapp_paint::Icon::template`) carries no
//! `semantic_name`, so `icon_name` is `None`: the gate stays shut and an
//! unlabeled raw-icon chip publishes nothing (opaque, exactly like an `<svg>`
//! on the web). This is the load-bearing band-aid guard — a naive "publish
//! whenever `icon.is_some()`" would wrongly name the opaque chip and FAILS
//! `raw_svg_icon_chip_without_a_label_is_opaque` below.
//!
//! # AP#18 revert → re-RED
//!
//! Reverting EITHER half re-REDs this witness: drop `icon_name.is_none()` from
//! the gate and the icon-only chip publishes `None` again
//! (`icon_only_chip_names_itself_from_the_glyph` panics on the absent node);
//! drop the `.or_else(|| icon_name…)` name tier and the published node's
//! `name` is `None` (the same test's name assertion fails). Gate the publish on
//! `icon.is_some()` instead of `icon_name.is_some()` and the opaque-raw-SVG
//! test fails.
//!
//! # What the witness reads
//!
//! The REAL `openapp_widget::AccessibilityNode` returned by
//! `<Chip as openapp_widget::Widget>::accessibility(&chip)` — never a proxy.
//! Authored RED-first. DO NOT delete or `#[ignore]`. Registry pointer:
//! `docs/GAPS.md` §G14.
//!
//! ## Maker API (implement verbatim — behavior change, no new public fn)
//!
//! The witness calls the EXISTING trait method whose BEHAVIOR the maker
//! changes inside `impl Widget for Chip`:
//!
//! ```ignore
//! fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode>
//! ```
//!
//! reusing the already-shipped surface it composes over:
//!   * `openapp_widgets::chip(label: impl Into<MaybeSignal<String>>) -> Chip`
//!   * `Chip::icon(self, icon: openapp_paint::Icon) -> Chip`
//!   * `Chip::accessibility_label(self, name: impl Into<String>) -> Chip`
//!   * `openapp_paint::Icon::semantic_name(&self) -> Option<&str>`
//!   * `openapp_icons::owned_icon(OpenIcon) -> openapp_paint::Icon`
//!
//! No NEW public signature is introduced.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{chip, Chip};

/// A renderable raw SVG (has a path) that did NOT come from the in-house
/// registry — the "outside glyph" case; it carries no semantic name.
const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

// ── precondition: the plumbing this witness stands on is sound ─────────────
// Pins that the RED below is the CHIP gap, not a stale glyph-name/parse setup.
#[test]
fn preconditions_glyph_names_and_raw_svg_are_as_expected() {
    // In-house glyph threads its baked name onto the paint resource…
    assert_eq!(owned_icon(OpenIcon::Bold).semantic_name(), Some("Bold"));
    // …and a raw user SVG parses but is opaque (no name).
    let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
    assert_eq!(raw.semantic_name(), None);
}

// ── the magic: an icon-only chip names itself, zero a11y calls ─────────────
#[test]
fn icon_only_chip_names_itself_from_the_glyph() {
    on_main(|| {
        // No label text, no .accessibility_label — a bare glyph chip, made
        // operable (its click minted) so its natural role is Button (w3-19: the
        // default role follows operability).
        let c: Chip = chip("").icon(owned_icon(OpenIcon::Bold));
        let _ = c.clicked();
        let node = <Chip as Widget>::accessibility(&c).expect(
            "an icon-only chip built from an in-house glyph must opt into AT \
             publishing and name itself — no .accessibility_label needed",
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Bold"),
            "an icon-only chip built from OpenIcon::Bold must announce \"Bold\" \
             with no .accessibility_label call — the glyph names it."
        );
        // Role stays the operable chip's natural default.
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::Button,
            "an icon-named clickable chip publishes with the chip's default AxRole::Button."
        );
    });
}

// ── override: the explicit label wins over the glyph's generic name ────────
#[test]
fn explicit_label_overrides_the_glyph_name() {
    on_main(|| {
        let c: Chip = chip("")
            .icon(owned_icon(OpenIcon::Bold))
            .accessibility_label("Urgent");
        let node = crate::common::published_root_node(|| c).expect("labeled chip publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Urgent"),
            "the call site's .accessibility_label must win over the glyph's \
             generic name."
        );
    });
}

// ── outside glyph stays opaque — exactly like an <svg> on the web ──────────
#[test]
fn raw_svg_icon_chip_without_a_label_is_opaque() {
    on_main(|| {
        // Icon-only chip with a RAW svg + no label: nothing to name it → no node.
        let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let c: Chip = chip("").icon(raw);
        assert!(
            <Chip as Widget>::accessibility(&c).is_none(),
            "a raw user SVG carries no semantic name; an icon-only chip with one \
             and no .accessibility_label publishes nothing (opaque, like web) — \
             the dev must name it explicitly. Gating on icon.is_some() instead of \
             the glyph's semantic_name would wrongly name this chip."
        );
        // …and .accessibility_label is exactly how they name it.
        let raw2 = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let named: Chip = chip("").icon(raw2).accessibility_label("Company tag");
        let node = crate::common::published_root_node(|| named).expect("named now publishes");
        assert_eq!(node.name.as_deref(), Some("Company tag"));
    });
}
