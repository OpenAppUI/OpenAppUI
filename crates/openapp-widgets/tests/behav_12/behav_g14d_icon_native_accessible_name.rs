//! **GAPS G14 follow-on (d) — native accessible names from in-house glyphs.**
//!
//! The "hide it like the web, but better" tier. A first-party `OpenIcon` carries
//! a known identity, so an icon-only control built from one can name ITSELF for
//! assistive tech with no `.accessibility_label` call — something the web can't
//! do for an opaque `<svg>`. The name-resolution priority a control uses:
//!
//!   1. `.accessibility_label("…")`  — explicit override, always wins
//!   2. non-empty visible text label — name-from-content
//!   3. the icon's `semantic_name()` — the in-house glyph's baked-in name  ← NEW
//!   4. None / empty                 — raw user SVG stays opaque (needs #1)
//!
//! Plumbing: `OpenIcon::accessible_name()` (sentence-cased de-kebab) →
//! `owned_icon()` threads it onto `openapp_paint::Icon::semantic_name` → the
//! widget's `Widget::accessibility()` consults it. Observable = the REAL
//! `AccessibilityNode`. Raw SVG icons carry no name (exactly like `<svg>` on
//! web) and fall through to the explicit-label requirement.
//!
//! Authored RED-first (`semantic_name`/`accessible_name` + the icon tier are all
//! new). DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, toggle_button, Button, ToggleButton};

/// A renderable raw SVG (has a path) that did NOT come from the in-house
/// registry — the "outside glyph" case; it carries no semantic name.
const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

// ── the plumbing: icons carry a native name ───────────────────────────────
#[test]
fn in_house_icons_carry_a_native_accessible_name() {
    assert_eq!(OpenIcon::Bold.accessible_name(), "Bold");
    assert_eq!(OpenIcon::AlignLeft.accessible_name(), "Align left"); // sentence case
    assert_eq!(OpenIcon::ChevronDown.accessible_name(), "Chevron down");
    // owned_icon threads it onto the paint resource.
    assert_eq!(owned_icon(OpenIcon::Bold).semantic_name(), Some("Bold"));
    // a raw user SVG is opaque — no name.
    let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
    assert_eq!(raw.semantic_name(), None);
}

// ── the magic: an icon-only control names itself, zero a11y calls ──────────
#[test]
fn icon_only_toggle_names_itself_from_the_glyph() {
    on_main(|| {
        // No label, no .accessibility_label — the B/I/U header shape.
        let tb: ToggleButton =
            toggle_button("", openapp_signals::Signal::new(false)).icon(owned_icon(OpenIcon::Bold));
        let node = <ToggleButton as Widget>::accessibility(&tb).expect("toggle always publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Bold"),
            "an icon-only toggle built from OpenIcon::Bold must announce \"Bold\" \
             with no .accessibility_label call — the glyph names it."
        );
    });
}

#[test]
fn icon_only_button_auto_publishes_named_from_the_glyph() {
    on_main(|| {
        let b: Button = button("").icon(owned_icon(OpenIcon::Save));
        let node = <Button as Widget>::accessibility(&b).expect(
            "an icon-only button with an in-house glyph opts into publishing, \
             named from the glyph — no .accessibility_label needed",
        );
        assert_eq!(node.name.as_deref(), Some("Save"));
        assert_eq!(node.role, openapp_a11y::AxRole::Button);
    });
}

// ── override: the explicit label wins (the "chevron means something else") ──
#[test]
fn explicit_label_overrides_the_glyph_name() {
    on_main(|| {
        let tb: ToggleButton = toggle_button("", openapp_signals::Signal::new(false))
            .icon(owned_icon(OpenIcon::ChevronDown))
            .accessibility_label("Send it");
        let node = crate::common::published_root_node(|| tb).expect("node");
        assert_eq!(
            node.name.as_deref(),
            Some("Send it"),
            "the call site's .accessibility_label must win over the glyph's \
             generic name (a chevron that means \"Send it\", not \"Chevron down\")."
        );
    });
}

// ── a visible text label beats the icon (icon is decorative reinforcement) ──
#[test]
fn visible_text_label_beats_the_glyph_name() {
    on_main(|| {
        let tb: ToggleButton = toggle_button("Bold", openapp_signals::Signal::new(false))
            .icon(owned_icon(OpenIcon::Italic));
        let node = <ToggleButton as Widget>::accessibility(&tb).expect("node");
        assert_eq!(
            node.name.as_deref(),
            Some("Bold"),
            "when a control has BOTH visible text and an icon, the text is the \
             name and the icon is decorative."
        );
    });
}

// ── outside glyph stays opaque — exactly like an <svg> on the web ──────────
#[test]
fn outside_glyph_is_opaque_and_needs_an_explicit_label() {
    on_main(|| {
        // Icon-only button with a RAW svg + no label: nothing to name it → no node.
        let raw = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let b: Button = button("").icon(raw);
        assert!(
            <Button as Widget>::accessibility(&b).is_none(),
            "a raw user SVG carries no name; an icon-only button with one and no \
             .accessibility_label publishes nothing (opaque, like web) — the dev \
             must name it explicitly."
        );
        // …and .accessibility_label is exactly how they do it.
        let raw2 = openapp_paint::Icon::template(RAW_SVG).expect("raw svg parses");
        let named: Button = button("").icon(raw2).accessibility_label("Company logo");
        let node = crate::common::published_root_node(|| named).expect("named now publishes");
        assert_eq!(node.name.as_deref(), Some("Company logo"));
    });
}
