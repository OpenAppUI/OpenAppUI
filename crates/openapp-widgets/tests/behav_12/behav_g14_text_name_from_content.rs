//! **GAPS G14 — static text names + publishes itself by default.**
//!
//! The gap the live VoiceOver smoke surfaced: buttons became navigable once we
//! attached geometry, but standalone `text(...)` LABELS still did not appear in
//! the accessibility tree at all — `Text::accessibility()` returned `None`
//! unless a `.accessibility(role, ..)` / `.accessibility_label(..)` builder was
//! called (the old opt-in-silent contract). On the web every static text node
//! is in the a11y tree and the screen reader reads it; an OpenApp label must do
//! the same with ZERO a11y calls.
//!
//! This is the SAME name-from-content flip [[behav_g14i_name_from_content]]
//! made for the button family, now applied to `Text`. The resolution priority:
//!   1. explicit `.accessibility_label(..)`         — override
//!   2. an explicit `.accessibility(role, name)`    — role/name override
//!   3. the visible text content                    — NAME-FROM-CONTENT ← here
//!   4. truly-empty text (no content, no builder)   — `None` (nothing to name)
//!
//! The default role is `AxRole::Paragraph` (Text's read-only-text role; an
//! unnamed `Paragraph` is STRUCTURAL, so `a11y_audit` never flags it). The
//! content also stays the node `value`, unchanged from the opted-in path.
//!
//! Authored RED-first: at base `text("Hello").accessibility()` is `None`, so
//! the `.expect()` panics. AP#18: revert the `content.is_empty()` term of the
//! publish gate + the `content` name tier → re-REDs. DO NOT `#[ignore]`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{text, Text};

// ── the fix: a labeled/static text names + publishes itself, zero a11y calls ─
#[test]
fn static_text_names_itself_from_its_content() {
    on_main(|| {
        let t: Text = text("Section title");
        let node = <Text as Widget>::accessibility(&t).expect(
            "static text must publish a named node with no a11y call, like the \
             web exposes every text node to a screen reader",
        );
        assert_eq!(node.name.as_deref(), Some("Section title"));
        assert_eq!(node.role, AxRole::Paragraph, "default role is Paragraph");
        assert_eq!(
            node.value.as_deref(),
            Some("Section title"),
            "content stays the node value (unchanged from the opted-in path)"
        );
    });
}

// ── truly-empty text stays None (nothing to name) ──────────────────────────
#[test]
fn empty_text_with_no_name_source_still_publishes_nothing() {
    on_main(|| {
        let t: Text = text("");
        assert!(
            <Text as Widget>::accessibility(&t).is_none(),
            "text with no content, no explicit name, and no role has nothing to \
             name — it publishes None"
        );
    });
}

// ── override + explicit role still win over the content name ───────────────
#[test]
fn explicit_label_and_role_still_win_over_the_content() {
    on_main(|| {
        // explicit override beats the visible content
        let labeled: Text = text("Section title").accessibility_label("Overview section");
        let lnode = crate::common::published_root_node(|| labeled).expect("node");
        assert_eq!(lnode.name.as_deref(), Some("Overview section"));

        // an explicit role override (e.g. Heading) survives the default-flip;
        // name still falls back to content when no explicit name was given.
        let heading: Text = text("Chapter 1").accessibility_role(AxRole::Heading);
        let hnode = crate::common::published_root_node(|| heading).expect("node");
        assert_eq!(hnode.role, AxRole::Heading, "explicit role is preserved");
        assert_eq!(hnode.name.as_deref(), Some("Chapter 1"));
    });
}
