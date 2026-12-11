//! **GAPS G14 — name-from-content by default (the opt-in-silent fix).**
//!
//! The last real gap: a labeled button-family control must name + publish itself
//! for assistive tech with NO a11y call, exactly like `<button>Save</button>` on
//! the web. Before this change `button("Save")` / `chip("urgent")` published NO
//! AccessKit node at all (opt-in-silent) — invisible to a screen reader.
//!
//! The resolution priority (unchanged order, `label` added as the final source):
//!   1. explicit `.accessibility_label(..)`  — override
//!   2. an in-house icon's `semantic_name()`  — glyph name
//!   3. the visible text label                — NAME-FROM-CONTENT  ← this change
//!   4. nothing → `None` (a truly-empty control has no name; `a11y_audit` flags it)
//!
//! Text inputs / value controls are deliberately NOT here: their visible content
//! is a *value*, not a name (a text field's name is a label, not its typed text).
//!
//! Authored RED-first: `button("Save").accessibility()` returns `None` at base,
//! so the `.expect()` panics. AP#18: revert the `(!label.is_empty()).then(..)`
//! name tier + the gate's `base_name.is_none()` term → re-REDs. DO NOT #[ignore].

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_icons::{owned_icon, OpenIcon};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, chip, Button, Chip};

const RAW_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#;

// ── the fix: a labeled button names + publishes itself, zero a11y calls ────
#[test]
fn labeled_button_names_itself_from_its_label() {
    on_main(|| {
        let b: Button = button("Save");
        let node = <Button as Widget>::accessibility(&b)
            .expect("a labeled button must publish a named node with no a11y call (like <button>Save</button>)");
        assert_eq!(node.name.as_deref(), Some("Save"));
        assert_eq!(node.role, openapp_a11y::AxRole::Button);
    });
}

#[test]
fn labeled_chip_names_itself_from_its_label() {
    on_main(|| {
        let c: Chip = chip("urgent");
        let node = <Chip as Widget>::accessibility(&c)
            .expect("a labeled chip must publish a named node with no a11y call");
        assert_eq!(node.name.as_deref(), Some("urgent"));
    });
}

// ── truly-empty control stays None (nothing to name; audit flags it) ───────
#[test]
fn empty_button_with_no_name_source_still_publishes_nothing() {
    on_main(|| {
        let b: Button = button("");
        assert!(
            <Button as Widget>::accessibility(&b).is_none(),
            "a button with no text, no named icon, and no explicit a11y has \
             nothing to name — it publishes None (a11y_audit flags it)."
        );
        // raw-SVG icon carries no name either → still None.
        let raw = openapp_paint::Icon::template(RAW_SVG).expect("svg");
        let b2: Button = button("").icon(raw);
        assert!(<Button as Widget>::accessibility(&b2).is_none());
    });
}

// ── override + icon still take precedence over the label ───────────────────
#[test]
fn explicit_label_and_icon_still_win_over_the_content_label() {
    on_main(|| {
        // explicit override beats the visible label
        let b: Button = button("Save").accessibility_label("Save document");
        let node = crate::common::published_root_node(|| b).expect("node");
        assert_eq!(node.name.as_deref(), Some("Save document"));

        // an in-house icon name beats the (empty) label; a named icon on a
        // labeled button still defers to the explicit label priority order.
        let icon_only: Button = button("").icon(owned_icon(OpenIcon::Save));
        let inode = <Button as Widget>::accessibility(&icon_only).expect("node");
        assert_eq!(inode.name.as_deref(), Some("Save"));
    });
}
