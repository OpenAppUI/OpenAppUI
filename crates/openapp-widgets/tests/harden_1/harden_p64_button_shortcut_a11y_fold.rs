//! Phase 6.4 AIRTIGHT (BUTTON-TOOLTIP #28, P3) — the a11y shortcut fold must
//! include the accelerator glyphs even when NO explicit accessibility name was
//! supplied (the `(None, Some(sc))` case).
//!
//! # The bug this pins (band-aid-immune, published AX surface)
//!
//! `Button::accessibility` folds the shortcut glyphs into the announced
//! `name` so an AT user can discover the accelerator — but ONLY when an
//! explicit `accessibility_name` was set:
//!
//! ```ignore
//! let name = match (self.accessibility_name.clone(), self.shortcut.as_ref()) {
//!     (Some(n), Some(sc)) => Some(format!("{n}  {sc}")),
//!     (other, _) => other,   // ← (None, Some(sc)) drops the shortcut!
//! };
//! ```
//!
//! The common ARIA `name-from-content` case — `Button::new("Save")
//! .accessibility_role(AxRole::Button).shortcut(⌘S)` — falls into the
//! `(None, Some(sc))` arm and SILENTLY drops the accelerator, returning
//! `name: None`. The fix synthesizes the name from the LABEL + glyphs (mirror
//! `ToggleButton::accessibility`, which publishes `Some(self.label.get())`).
//!
//! ## Observable — the published `AccessibilityNode.name`
//!
//! `<Button as Widget>::accessibility()` is exactly what `Runtime::publish_ax`
//! reads, so asserting its returned `name` contains the shortcut glyphs is the
//! genuine published AX surface — not a string proxy.
//!
//! # AP#18 revert-replay
//!
//! Revert the new `(None, Some(sc))` arm back to falling through to `other`
//! → the published name is `None` (no glyphs) → re-RED.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_p64_button_shortcut_a11y_fold
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Platform;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::SignalScope;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::Button;

use common::on_main;

const LABEL: &str = "Save";

fn cmd_s() -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character("S".into()))
}

#[test]
fn no_explicit_name_still_folds_shortcut_glyphs_from_label() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sc = cmd_s();
            // The fold carries the HOST rendering (`Display` is platform-aware
            // since plat-08); the macOS rendering pins the glyphs on every host.
            let glyphs = sc.to_string();
            assert_eq!(
                sc.display_for(Platform::MacOs),
                "⌘S",
                "sanity: ⌘S glyph string"
            );

            // No explicit accessibility name (`None`) + a shortcut: the
            // `(None, Some(sc))` arm. The published name must carry BOTH the
            // label (name-from-content fallback) AND the accelerator glyphs.
            let button = Button::new(LABEL)
                .accessibility_role(openapp_a11y::AxRole::Button)
                .shortcut(sc.clone());

            // `Button::accessibility(role, name)` is an inherent BUILDER that
            // shadows the trait method by name, so call the trait method
            // (`Widget::accessibility(&self)`) fully-qualified — this is the
            // exact entry `Runtime::publish_ax` invokes.
            let node = crate::common::published_root_node(|| button)
                .expect("a Button with an accessibility role publishes a node");
            let name = node
                .name
                .expect("the (None, Some(sc)) case must synthesize a name, not drop it");

            assert!(
                name.contains(&glyphs),
                "the published a11y name {name:?} must contain the shortcut \
                 glyphs {glyphs:?} so an AT user can discover the accelerator \
                 (the (None, Some(sc)) fold).",
            );
            assert!(
                name.contains(LABEL),
                "the synthesized name {name:?} must also carry the label \
                 {LABEL:?} (ARIA name-from-content), mirroring \
                 ToggleButton::accessibility.",
            );
        });
    });
}

#[test]
fn explicit_name_plus_shortcut_still_folds() {
    // Regression guard: the pre-existing (Some, Some) arm must keep folding.
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sc = cmd_s();
            let glyphs = sc.to_string();
            let button = Button::new(LABEL)
                .accessibility_role(openapp_a11y::AxRole::Button)
                .accessibility_label("Save document")
                .shortcut(sc.clone());
            let name = crate::common::published_root_node(|| button)
                .unwrap()
                .name
                .unwrap();
            assert!(name.contains("Save document") && name.contains(&glyphs));
        });
    });
}

#[test]
fn explicit_name_no_shortcut_unchanged() {
    // The (Some, None) arm must be byte-identical (no spurious glyphs).
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let button = Button::new(LABEL)
                .accessibility_role(openapp_a11y::AxRole::Button)
                .accessibility_label("Save document");
            let name = crate::common::published_root_node(|| button)
                .unwrap()
                .name
                .unwrap();
            assert_eq!(name, "Save document", "no shortcut → name unchanged");
        });
    });
}

#[test]
fn name_from_content_publishes_labeled_but_not_empty() {
    // GAPS G14i (name-from-content): a labeled button now publishes from its
    // VISIBLE LABEL even with no explicit `.accessibility()` call — the label is
    // its accessible name (like `<button>Save</button>`), with the shortcut
    // glyphs folded in. A truly-EMPTY button with no name source still publishes
    // nothing (there is nothing to name; `a11y_audit` flags it).
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // labeled → publishes name-from-content + the shortcut fold.
            // The node AS PUBLISHED: the shortcut glyphs ride the name as the
            // widget's name suffix, composed by the runtime (w5-160).
            let node = crate::common::published_root_node(|| Button::new(LABEL).shortcut(cmd_s()))
                .expect("a labeled button names itself from its content");
            // "Save  ⌘S" on macOS; the host rendering of the chord elsewhere.
            assert_eq!(node.name, Some(format!("Save  {}", cmd_s())));
            assert_eq!(node.role, openapp_a11y::AxRole::Button);

            // empty label + no icon/explicit name → still no node.
            let empty = Button::new("").shortcut(cmd_s());
            assert!(
                Widget::accessibility(&empty).is_none(),
                "a truly-empty button (no text, no named icon, no explicit name) \
                 has nothing to name and still publishes no node",
            );
        });
    });
}
