//! a11y-default-names Card B — B1 text inputs PUBLISH BY DEFAULT, with the
//! placeholder on the AX PLACEHOLDER channel (a11y-airtight NS-tier).
//!
//! # What this pins
//!
//! Web parity: an `<input>` is always in the a11y tree. Every B1 input
//! (`TextField` / `TextArea` / `RichTextField` / `RichTextArea` /
//! `NumberField`) now publishes its AX node with ZERO a11y calls. The NAME
//! ladder is: explicit `.accessibility_label` > `labelled_by` relation
//! (consumer-resolved, Card A) > unnamed (a11y_audit flags it).
//!
//! **a11y-airtight NS-tier — the placeholder is NOT the name.** A placeholder
//! is a HINT; folding it into `name` made VoiceOver announce a field's LABEL as
//! its placeholder (and keep doing so once other, properly-labelled fields had
//! content). The placeholder now rides `state.placeholder` (the accesskit
//! Placeholder channel, `ax_node_to_accesskit` → `set_placeholder`), leaving
//! `name` to carry ONLY an explicit label / relation (or `None`).
//!
//! Arms:
//!   (a) plain `text_field()` → `Some(TextField)` node, name `None`,
//!       value = content;
//!   (b) PLACEHOLDER CHANNEL: `.placeholder("Email")` → name `None`,
//!       `state.placeholder == Some("Email")`;
//!   (c) explicit `.accessibility_label` names the field; the placeholder
//!       coexists on its own channel;
//!   (d) password field's VALUE stays MASKED (glyphs, never plaintext);
//!   (e) `TextArea` / `RichTextField` / `RichTextArea` publish by default with
//!       the same placeholder-channel behavior (name `None`, placeholder set);
//!   (f) `NumberField` publishes a `SpinButton` by default (placeholder on the
//!       placeholder channel, name `None`) and its EMBEDDED substrate
//!       `TextField` is AX-SUPPRESSED — the composite is the ONLY node.
//!
//! ## Why RED pre-Card-B / pre-NS-tier
//!
//! All five widgets gated `None` unless `.accessibility(..)` /
//! `.accessibility_label(..)` was called — (a)/(b)/(e)/(f) fail on
//! `expect("publishes by default")`; (c)/(d) are ladder/masking regression
//! guards. Pre-NS-tier the placeholder was the `name`; (b)/(e)/(f) now assert
//! `name == None` + `state.placeholder == Some(..)` — restoring the
//! placeholder-into-`name` rung re-REDs them.
//!
//! ## AP#18 revert-replay
//!
//! Restoring any widget's opt-in early-return re-REDs its arm; restoring the
//! placeholder-as-`name` rung (`.or_else(|| placeholder)`) re-REDs (b)/(e)/(f);
//! dropping `.ax_suppressed()` on the NumberField substrate re-REDs (f)'s
//! single-node assertion.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::Accessible as _;
use openapp_widgets::{number_field, rich_text_area, rich_text_field, text_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Install the real text-model registry once — the NumberField §34
/// substrate SKIPS its TextField embed on a noop registry (the
/// degenerate-harness fallback), and arm (f) needs the embed mounted.
fn install_defaults() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// (a) plain TextField publishes by default: unnamed, value = content.
#[test]
fn plain_text_field_publishes_unnamed_with_content_value() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )))
        .build();
        let node = tf
            .accessibility()
            .expect("plain TextField publishes by default (Card B)");
        assert_eq!(node.role, openapp_a11y::AxRole::TextField);
        assert!(node.name.is_none(), "no label source → unnamed");
        assert_eq!(node.value.as_deref(), Some("hello"), "value = content");
    });
}

/// (b) the placeholder rides the AX Placeholder channel — NOT the name —
/// with zero a11y calls (a11y-airtight NS-tier).
#[test]
fn placeholder_is_the_zero_api_name_floor() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .placeholder("Email")
            .build();
        let node = tf.accessibility().expect("publishes by default");
        assert!(
            node.name.is_none(),
            "a placeholder is a HINT, NOT the accessible NAME — with no explicit \
             label the field stays unnamed (got {:?}). Folding the placeholder \
             back into `name` (the old zero-API name floor) is the NS-tier bug \
             that made VoiceOver announce the placeholder as the field's label.",
            node.name
        );
        assert_eq!(
            node.state.placeholder.as_deref(),
            Some("Email"),
            "the placeholder publishes on the dedicated AX Placeholder channel \
             (state.placeholder → set_placeholder), the zero-API hint floor"
        );
    });
}

/// (c) an explicit label names the field; the placeholder coexists on its own
/// channel (neither suppresses the other).
#[test]
fn explicit_label_outranks_placeholder() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .placeholder("Search…")
            .accessibility_label("Filter list")
            .build();
        let node = crate::common::published_root_node(|| tf).expect("publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Filter list"),
            "explicit .accessibility_label names the field"
        );
        assert_eq!(
            node.state.placeholder.as_deref(),
            Some("Search…"),
            "the placeholder still publishes on the placeholder channel — an \
             explicit name and a placeholder are INDEPENDENT channels"
        );
    });
}

/// (d) password value stays masked in the default-published node.
#[test]
fn password_value_stays_masked() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hunter2".to_string(),
        )))
        .password(true)
        .build();
        let node = tf.accessibility().expect("publishes by default");
        let value = node.value.unwrap_or_default();
        assert!(
            !value.contains("hunter2"),
            "the default-published node must NEVER carry password plaintext \
             as its value (got {value:?})"
        );
    });
}

/// (d2) a SECURE field STILL publishes its placeholder — a placeholder is
/// authored HINT text, never user content, so it is not redacted (only the
/// value is masked and the browse-mode text runs are withheld elsewhere).
#[test]
fn secure_field_still_publishes_placeholder_hint() {
    on_main(|| {
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hunter2".to_string(),
        )))
        .password(true)
        .placeholder("Password")
        .build();
        let node = tf.accessibility().expect("publishes by default");
        assert!(
            node.name.is_none(),
            "no explicit label → unnamed even for a secure field"
        );
        assert_eq!(
            node.state.placeholder.as_deref(),
            Some("Password"),
            "the placeholder is authored HINT text, not user content — a secure \
             field still exposes it on the AX Placeholder channel"
        );
        let value = node.value.clone().unwrap_or_default();
        assert!(
            !value.contains("hunter2"),
            "the value stays masked (got {value:?}) — only the placeholder hint \
             is exposed, never the secret"
        );
    });
}

/// (e) the other text inputs publish by default with the placeholder on the
/// AX Placeholder channel (name stays `None` — a11y-airtight NS-tier).
#[test]
fn text_area_and_rich_inputs_publish_by_default_with_placeholder_floor() {
    on_main(|| {
        let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
            .placeholder("Notes")
            .build();
        let node = ta.accessibility().expect("TextArea publishes by default");
        assert_eq!(node.role, openapp_a11y::AxRole::MultilineTextField);
        assert!(node.name.is_none(), "placeholder is not the name");
        assert_eq!(node.state.placeholder.as_deref(), Some("Notes"));

        let rtf = rich_text_field(StyledString::with_text("", RichStyle::default()))
            .placeholder("Title")
            .build();
        let node = rtf
            .accessibility()
            .expect("RichTextField publishes by default");
        assert!(node.name.is_none(), "placeholder is not the name");
        assert_eq!(node.state.placeholder.as_deref(), Some("Title"));

        let rta = rich_text_area(StyledString::with_text("", RichStyle::default()))
            .placeholder("Body")
            .build();
        let node = rta
            .accessibility()
            .expect("RichTextArea publishes by default");
        assert!(node.name.is_none(), "placeholder is not the name");
        assert_eq!(node.state.placeholder.as_deref(), Some("Body"));
    });
}

/// (f) NumberField: SpinButton by default; the embedded substrate TextField
/// is AX-SUPPRESSED so the composite is the ONLY node.
#[test]
fn number_field_publishes_spin_button_and_suppresses_embedded_field() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(4201));
        // p7-3-06a construct-then-MOUNT: the substrate TextField is built +
        // inserted during the NumberField's own insert_dyn.
        let nf =
            runtime.scope_run(|| number_field(Signal::new(Some(5_i32))).placeholder("Quantity"));
        let (nf_id, _h) = runtime.insert_dyn_scoped(Box::new(nf));
        runtime.set_root(nf_id);
        runtime.layout(Size {
            width: 200.0,
            height: 40.0,
        });

        let arena = runtime.arena();
        let nf_widget = arena.get(nf_id).expect("NumberField in arena");
        let node = nf_widget
            .accessibility()
            .expect("NumberField publishes by default (Card B)");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::SpinButton,
            "default role is the HIG numeric-stepper role"
        );
        assert!(
            node.name.is_none(),
            "a placeholder is a HINT, not the composite's NAME (got {:?})",
            node.name
        );
        assert_eq!(
            node.state.placeholder.as_deref(),
            Some("Quantity"),
            "the placeholder rides the composite's AX Placeholder channel"
        );

        // The embedded substrate TextField must NOT publish (no
        // double-announce; the composite carries value/numeric).
        let mut kids = Vec::new();
        nf_widget.children(&mut kids);
        assert_eq!(kids.len(), 1, "the substrate TextField is mounted");
        assert!(arena.get(kids[0]).is_some(), "substrate field in arena");
        // Card `w5-08`: the opt-out is a node capability in the arena.
        assert!(
            arena.is_ax_suppressed(kids[0]),
            "the embedded substrate TextField is ax-suppressed — the \
             SpinButton composite must be the ONLY published node"
        );
    });
}
