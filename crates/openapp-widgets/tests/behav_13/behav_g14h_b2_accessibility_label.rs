//! **GAPS G14h (batch b2) — `.accessibility_label` across dialogs & overlays.**
//!
//! Sweeps the AT-name override onto the dialog / overlay family so a caller can
//! name (or re-name for a screen reader) every modal surface consistently:
//!
//!   - **opt-in dialogs** (`.accessibility_label` publishes a named node with
//!     the natural `AxRole::Dialog`; `is_modal` is `true` for the modal members
//!     and `false` for a base non-modal `Dialog`; the name resolves as the
//!     explicit override FIRST, else the widget's `title` fallback, else
//!     `None`): `Dialog`, `ModalDialog`, `FormDialog`, `CommandPalette`
//!     (visibility-gated), and `AboutDialog` (which overrides its pre-wired
//!     `"About"` name on the held `ModalDialog`).
//!   - **opt-in tree overlay** (`.accessibility_label` forwards a named node
//!     onto the inner `Tree`, default `AxRole::Tree`): `InlineFilePicker`.
//!   - **opt-in text overlay** (`.accessibility_label` publishes a named node
//!     with the natural `AxRole::Generic`, query carried as the value):
//!     `FindBar`.
//!   - **always-published overlays** (override wins over the existing content
//!     name; role + state carry unchanged): `Wizard` (`AxRole::Generic`, the
//!     override wins over the "Step N of M" fallback, `live_region` intact) and
//!     `NotificationBanner` (`AxRole::Alert`, the override wins over the
//!     message, severity `live_region` intact).
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` (the method the framework's step-10
//! `publish_ax` invokes), NOT a proxy/trace/grep.
//!
//! Authored RED-first (the builders are absent → the file fails to COMPILE with
//! `no method named accessibility_label` on each type). Greened by the G14h b2
//! wiring in the same change; lands GREEN-by-execution. AP#18 per widget: revert
//! its name resolution back to the hard-wired title/message/None → the override
//! `assert_eq!` fires RED.
//!
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use std::path::PathBuf;

use common::on_main;
use openapp_a11y::{AxLiveRegion, AxRole};
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{
    about_dialog, command_palette, dialog, find_bar, inline_file_picker, modal_dialog,
    notification_banner, spacer, wizard, AboutDialog, CommandPalette, Dialog, FindBar, FormDialog,
    FormError, FormField, FormFieldKind, FormFields, InlineFilePicker, ModalDialog,
    NotificationBanner, Wizard, WizardPage,
};

/// Minimal `FormFields` impl for the FormDialog name witness — the
/// `AccessibilityNode` shape is a property of the wrapper, so a single text
/// field with a trivial validator is sufficient.
struct B2Fields {
    title: Signal<String>,
}

impl FormFields for B2Fields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Title",
            FormFieldKind::text(self.title.clone()),
            true,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

// ── opt-in dialogs: `.accessibility_label` publishes with the default role ──

#[test]
fn dialog_accessibility_label_publishes_named_dialog() {
    // w5-160 — a widget whose subject is its DECLARED name is read from the
    // published tree (mounted); a widget read directly is constructed in
    // its own `detached_build` (phase7.3 06c §3).
    on_main(|| {
        // name-only opt-in → publishes with the natural AxRole::Dialog.
        let node =
            crate::common::published_root_node(|| dialog(spacer()).accessibility_label("Settings"))
                .expect("a named Dialog opts into publishing (default AxRole::Dialog)");
        assert_eq!(node.name.as_deref(), Some("Settings"));
        assert_eq!(node.role, AxRole::Dialog, "default role is Dialog");
        assert!(
            !node.state.is_modal,
            "a base Dialog is non-modal → is_modal = false"
        );
        // content-name fallback: the title names a role-only opt-in dialog.
        let tnode = crate::common::published_root_node(|| {
            dialog(spacer())
                .title("Preferences")
                .accessibility_role(AxRole::Dialog)
        })
        .expect("node");
        assert_eq!(
            tnode.name.as_deref(),
            Some("Preferences"),
            "title fallback preserved"
        );
        // G14j name-from-content: a titled plain Dialog names itself.
        let plain: Dialog =
            openapp_widget::build_arena::detached_build(|| dialog(spacer()).title("Preferences"));
        let pnode = <Dialog as Widget>::accessibility(&plain)
            .expect("a titled plain Dialog default-publishes (name-from-content)");
        assert_eq!(pnode.name.as_deref(), Some("Preferences"));
        assert_eq!(pnode.role, AxRole::Dialog, "natural default role");
        assert!(
            !pnode.state.is_modal,
            "a base Dialog is non-modal → is_modal = false"
        );
        // truly-empty contract: untitled + no builder → None.
        let untitled: Dialog = openapp_widget::build_arena::detached_build(|| dialog(spacer()));
        assert!(
            <Dialog as Widget>::accessibility(&untitled).is_none(),
            "untitled plain Dialog (no role, no label, no content) → None"
        );
    });
}

#[test]
fn modal_dialog_accessibility_label_publishes_named_dialog() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            modal_dialog(Signal::new(true), spacer()).accessibility_label("Confirm delete")
        })
        .expect("a named ModalDialog opts into publishing (default AxRole::Dialog)");
        assert_eq!(node.name.as_deref(), Some("Confirm delete"));
        assert_eq!(node.role, AxRole::Dialog, "default role is Dialog");
        assert!(node.state.is_modal, "modal-flag carry intact");
        // title fallback under a role-only opt-in.
        let tnode = crate::common::published_root_node(|| {
            modal_dialog(Signal::new(true), spacer())
                .title("Save changes?")
                .accessibility_role(AxRole::Dialog)
        })
        .expect("node");
        assert_eq!(
            tnode.name.as_deref(),
            Some("Save changes?"),
            "title fallback preserved"
        );
        // truly-empty contract: untitled + no builder → None.
        let plain: ModalDialog = openapp_widget::build_arena::detached_build(|| {
            modal_dialog(Signal::new(true), spacer())
        });
        assert!(
            <ModalDialog as Widget>::accessibility(&plain).is_none(),
            "untitled plain ModalDialog (no content to name) → None"
        );
    });
}

#[test]
fn form_dialog_accessibility_label_publishes_named_dialog() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`. The
    // FormDialog's inner Grid builds real text fields at cx-live construction,
    // so the text-model registry factory must be installed first (06c §4).
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let node = crate::common::published_root_node(|| {
            FormDialog::new(
                // Open: a closed modal is an inactive detached subtree (w4-07) and
                // publishes no node; the declared name / role fold is what is pinned.
                Signal::new(true),
                B2Fields {
                    title: Signal::new(String::new()),
                },
            )
            .accessibility_label("New Contact")
        })
        .expect("a named FormDialog opts into publishing (default AxRole::Dialog)");
        assert_eq!(node.name.as_deref(), Some("New Contact"));
        assert_eq!(node.role, AxRole::Dialog, "default role is Dialog");
        assert!(node.state.is_modal, "modal-flag carry intact");
        // title fallback under a role-only opt-in.
        let tnode = crate::common::published_root_node(|| {
            FormDialog::new(
                // Open: a closed modal is an inactive detached subtree (w4-07) and
                // publishes no node; the declared name / role fold is what is pinned.
                Signal::new(true),
                B2Fields {
                    title: Signal::new(String::new()),
                },
            )
            .title("Add Item")
            .accessibility_role(AxRole::Dialog)
        })
        .expect("node");
        assert_eq!(
            tnode.name.as_deref(),
            Some("Add Item"),
            "title fallback preserved"
        );
        // truly-empty contract: untitled + no builder → None.
        let plain = openapp_widget::build_arena::detached_build(|| {
            FormDialog::new(
                Signal::new(false),
                B2Fields {
                    title: Signal::new(String::new()),
                },
            )
        });
        assert!(
            <FormDialog<B2Fields> as Widget>::accessibility(&plain).is_none(),
            "untitled plain FormDialog (no content to name) → None"
        );
    });
}

#[test]
fn about_dialog_accessibility_label_overrides_default_name() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        // Override the pre-wired "About" name on the held ModalDialog.
        let node = crate::common::published_root_node(|| {
            about_dialog(Signal::new(true)).accessibility_label("Info")
        })
        .expect("AboutDialog inherits the pre-wired Dialog node");
        assert_eq!(
            node.name.as_deref(),
            Some("Info"),
            "override wins over the default 'About'"
        );
        assert_eq!(node.role, AxRole::Dialog, "role unchanged");
        assert!(node.state.is_modal, "modal-flag carry intact");
        // default (no override) → the pre-wired "About" name.
        let plain: AboutDialog =
            openapp_widget::build_arena::detached_build(|| about_dialog(Signal::new(true)));
        let pnode = <AboutDialog as Widget>::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name.as_deref(),
            Some("About"),
            "default name preserved"
        );
    });
}

#[test]
fn command_palette_accessibility_label_publishes_named_dialog_when_visible() {
    on_main(|| {
        let p: CommandPalette<String> =
            command_palette(Signal::new(true)).accessibility_label("Command palette");
        let node = crate::common::published_root_node(|| p).expect(
            "a named, visible CommandPalette opts into publishing (default AxRole::Dialog)",
        );
        assert_eq!(node.name.as_deref(), Some("Command palette"));
        assert_eq!(node.role, AxRole::Dialog, "default role is Dialog");
        assert!(node.state.is_modal, "modal-flag carry intact");
        // placeholder fallback under a role-only opt-in.
        let hinted: CommandPalette<String> = command_palette(Signal::new(true))
            .placeholder("Search commands")
            .accessibility_role(AxRole::Dialog);
        let hnode = crate::common::published_root_node(|| hinted).expect("node");
        assert_eq!(
            hnode.name.as_deref(),
            Some("Search commands"),
            "placeholder fallback preserved"
        );
        // G14j name-from-content: a plain VISIBLE palette names itself from the
        // ctor's default placeholder hint.
        let plain: CommandPalette<String> = command_palette(Signal::new(true));
        let pnode = <CommandPalette<String> as Widget>::accessibility(&plain)
            .expect("a plain visible CommandPalette default-publishes (placeholder content)");
        assert_eq!(
            pnode.name.as_deref(),
            // w5-155: the default is the catalog's `command-palette-placeholder` (one
            // key for both palettes, the typographic ellipsis).
            Some("Type a command…"),
            "default placeholder is the content name"
        );
        assert_eq!(pnode.role, AxRole::Dialog, "natural default role");
        // truly-empty contract: visible + empty placeholder + no builder → None.
        let hintless: CommandPalette<String> = command_palette(Signal::new(true)).placeholder("");
        assert!(
            <CommandPalette<String> as Widget>::accessibility(&hintless).is_none(),
            "visible palette with empty placeholder and no builder → None"
        );
        // visibility gate intact: hidden + labelled → still None.
        let hidden: CommandPalette<String> =
            command_palette(Signal::new(false)).accessibility_label("X");
        assert!(
            crate::common::published_root_node(|| hidden).is_none(),
            "hidden palette publishes no node regardless of label"
        );
    });
}

// ── always-published overlays: override wins over the content name ──────────

#[test]
fn wizard_accessibility_label_overrides_step_name() {
    // w5-160 — declared names read from the published tree (mounted);
    // direct reads construct in their own `detached_build`.
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            wizard(Signal::new(0usize))
                .page(WizardPage::new("Welcome", spacer()))
                .accessibility_label("Setup wizard")
        })
        .expect("a Wizard with pages publishes a node");
        assert_eq!(
            node.name.as_deref(),
            Some("Setup wizard"),
            "override wins over the 'Step N of M' fallback"
        );
        assert_eq!(node.role, AxRole::Generic, "role unchanged");
        assert_eq!(
            node.state.live_region,
            Some(AxLiveRegion::Polite),
            "live-region carry intact"
        );
        // default (no override) → the synthesized "Step N of M".
        let plain: Wizard = openapp_widget::build_arena::detached_build(|| {
            wizard(Signal::new(0usize))
                .page(WizardPage::new("Welcome", spacer()))
                .page(WizardPage::new("Finish", spacer()))
        });
        let pnode = <Wizard as Widget>::accessibility(&plain).expect("node");
        // The catalog's `wizard-step-of` (w5-160): bidi-isolated numbers, compared bare.
        assert_eq!(
            pnode
                .name
                .map(|name| name.replace(['\u{2068}', '\u{2069}'], ""))
                .as_deref(),
            // The name carries the active page's title.
            Some("Step 1 of 2: Welcome"),
            "step-count fallback preserved"
        );
    });
}

#[test]
fn notification_banner_accessibility_label_overrides_message_name() {
    on_main(|| {
        let b: NotificationBanner =
            notification_banner("Disk almost full").accessibility_label("Storage warning");
        let node = crate::common::published_root_node(|| b)
            .expect("a visible banner publishes an Alert node");
        assert_eq!(
            node.name.as_deref(),
            Some("Storage warning"),
            "override wins over the message"
        );
        assert_eq!(node.role, AxRole::Alert, "role unchanged");
        assert_eq!(
            node.state.live_region,
            Some(AxLiveRegion::Polite),
            "Info-severity live-region carry intact"
        );
        // default (no override) → the message verbatim.
        let plain: NotificationBanner = notification_banner("Disk almost full");
        let pnode = <NotificationBanner as Widget>::accessibility(&plain).expect("node");
        assert_eq!(
            pnode.name.as_deref(),
            Some("Disk almost full"),
            "message fallback preserved"
        );
    });
}

// ── opt-in text / tree overlays ─────────────────────────────────────────────

#[test]
fn find_bar_accessibility_label_publishes_named_node() {
    on_main(|| {
        let fb: FindBar = find_bar().build().accessibility_label("Find in page");
        let node = crate::common::published_root_node(|| fb)
            .expect("a named FindBar opts into publishing (default AxRole::Generic)");
        assert_eq!(node.name.as_deref(), Some("Find in page"));
        assert_eq!(node.role, AxRole::Generic, "default role is Generic");
        assert_eq!(
            node.value.as_deref(),
            Some(""),
            "the query SSOT is still carried as the node value"
        );
        // opt-out contract: no a11y builder → None.
        let plain: FindBar = find_bar().build();
        assert!(
            <FindBar as Widget>::accessibility(&plain).is_none(),
            "plain FindBar stays opt-out"
        );
    });
}

#[test]
fn inline_file_picker_accessibility_label_publishes_named_tree() {
    on_main(|| {
        // The picker's node IS its Tree's: mounted, the wrapper publishes
        // nothing and the Tree carries the picker's declared name (w5-160).
        let node = crate::common::published_tree(|| {
            inline_file_picker(PathBuf::from("/tmp")).accessibility_label("Project files")
        })
        .into_iter()
        .find(|node| node.role == AxRole::Tree)
        .expect("a named picker forwards a named Tree node (default AxRole::Tree)");
        assert_eq!(node.name.as_deref(), Some("Project files"));
        assert_eq!(node.role, AxRole::Tree, "default role is Tree");
        // container-default flip: the picker forwards to its inner Tree, which
        // now publishes its structural Tree node BY DEFAULT — so a plain picker
        // is enumerable (name None until labeled).
        let plain: InlineFilePicker = inline_file_picker(PathBuf::from("/tmp"));
        let pnode = <InlineFilePicker as Widget>::accessibility(&plain)
            .expect("plain picker forwards the inner Tree's default node (flip)");
        assert_eq!(pnode.role, AxRole::Tree);
        assert!(
            pnode.name.is_none(),
            "unnamed until labeled — structural default"
        );
    });
}
