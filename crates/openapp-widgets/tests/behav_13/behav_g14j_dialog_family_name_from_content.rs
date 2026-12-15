//! **GAPS G14j (batch B1) — name-from-content by default across the dialog
//! family: `Dialog`, `ModalDialog`, `FormDialog`, `CommandPalette` (+ the
//! `AboutDialog` already-default-published pin).**
//!
//! The G14i flip (Button/ToggleButton/Chip/Text) extended to the dialog
//! family: a titled dialog must name + publish its own AccessKit node with
//! ZERO a11y calls — exactly like a web `<dialog>` named from its heading.
//! Before this change every dialog was opt-in-silent: `dialog(x).title("T")`
//! published NO node at all until `.accessibility(..)` /
//! `.accessibility_label(..)` was called.
//!
//! The new gate (canonical G14 shape, per widget): return `None` ONLY when
//! no role was set AND no explicit name was set AND the natural content is
//! empty. Natural content per widget: `title` (Dialog / ModalDialog /
//! FormDialog), the search-input `placeholder` hint (CommandPalette — which
//! ALSO keeps its `!visibility → None` gate: a closed overlay stays
//! AT-invisible regardless of any name source). Natural default role:
//! `AxRole::Dialog`; `state.is_modal` is `true` for the modal members
//! (ModalDialog / FormDialog / CommandPalette / AboutDialog) and `false` for a
//! base non-modal `Dialog`.
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! returned by `Widget::accessibility()` (the method the framework's
//! `publish_ax` step invokes), NOT a proxy/trace/grep.
//!
//! # RED-first accounting (AP#15) — why each arm is RED pre-flip
//!
//! - `*_names_itself_from_*` arms (Dialog/ModalDialog/FormDialog titled,
//!   CommandPalette default-placeholder): RED at base — the pre-flip
//!   opt-in gate (`if accessibility_role.is_none() &&
//!   accessibility_name.is_none() { return None }`) returns `None` for a
//!   builder-less widget, so the `.expect(..)` panics.
//! - `*_publishes_nothing` empty arms: invariant-2 CONTROL arms (green at
//!   base AND after the flip) — they pin that the flip re-gates on
//!   content-empty instead of publishing unconditionally.
//! - override-wins / explicit-role-preserved / visibility-gate /
//!   AboutDialog arms: invariant-preservation pins (green at base) — they
//!   forbid the flip from demoting the explicit override, the explicit
//!   role, the modal flag, or the palette's closed-overlay gate.
//!
//! # AP#18 — what re-REDs on revert
//!
//! Revert any widget's NAME-FROM-CONTENT gate back to the opt-in shape
//! (i.e. delete the `&& content.is_empty()` term's content leg so a
//! builder-less widget early-returns `None` again) → that widget's
//! `*_names_itself_from_*` arm re-REDs on the `.expect`. Inverting the
//! gate the other way (publish unconditionally) → the empty control arm
//! re-REDs. Dropping the palette's `!visibility` gate → the
//! `hidden_command_palette_stays_none` arm re-REDs.
//!
//! DO NOT delete or `#[ignore]`. Registry pointer: `docs/GAPS.md` §G14 +
//! `docs/build/G14_NAME_FROM_CONTENT_SWEEP.md` §3 Bucket A (batch 1).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{
    about_dialog, command_palette, dialog, modal_dialog, spacer, AboutDialog, CommandPalette,
    Dialog, FormDialog, FormError, FormField, FormFieldKind, FormFields, ModalDialog,
};

/// Minimal `FormFields` impl for the FormDialog arms — the
/// `AccessibilityNode` shape is a property of the wrapper, so a single text
/// field with a trivial validator is sufficient (mirrors `behav_g14h_b2`).
struct G14jFields {
    title: Signal<String>,
}

impl FormFields for G14jFields {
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

// ── Dialog ──────────────────────────────────────────────────────────────────

#[test]
fn titled_dialog_names_itself_with_no_a11y_call() {
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let d: Dialog = dialog(spacer()).title("Preferences");
            let node = <Dialog as Widget>::accessibility(&d).expect(
                "a titled Dialog must publish a named node with no a11y call \
                 (name-from-content, like a web <dialog> named by its heading)",
            );
            assert_eq!(node.name.as_deref(), Some("Preferences"));
            assert_eq!(node.role, AxRole::Dialog, "natural default role");
            assert!(
                !node.state.is_modal,
                "a base Dialog is non-modal (no scrim, no focus trap) → is_modal = false"
            );
            assert!(node.value.is_none(), "Dialog publishes no value");
        });
    });
}

#[test]
fn untitled_dialog_with_no_builder_publishes_nothing() {
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let d: Dialog = dialog(spacer());
            assert!(
                <Dialog as Widget>::accessibility(&d).is_none(),
                "an untitled Dialog with no a11y builder has nothing to \
                 name — it publishes None (a11y_audit flags it)"
            );
        });
    });
}

#[test]
fn dialog_explicit_label_wins_over_title_and_explicit_role_is_preserved() {
    on_main(|| {
        // explicit override beats the visible title.
        let node = crate::common::published_root_node(|| {
            dialog(spacer())
                .title("Preferences")
                .accessibility_label("Settings")
        })
        .expect("node");
        assert_eq!(node.name.as_deref(), Some("Settings"), "override wins");
        // explicit role beats the natural Dialog default.
        let rnode = crate::common::published_root_node(|| {
            dialog(spacer())
                .title("Preferences")
                .accessibility_role(AxRole::Generic)
        })
        .expect("node");
        assert_eq!(rnode.role, AxRole::Generic, "explicit role preserved");
        assert_eq!(
            rnode.name.as_deref(),
            Some("Preferences"),
            "content name still resolves under a role-only opt-in"
        );
    });
}

// ── ModalDialog ─────────────────────────────────────────────────────────────

#[test]
fn titled_modal_dialog_names_itself_with_no_a11y_call() {
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let md: ModalDialog = modal_dialog(Signal::new(true), spacer()).title("Save changes?");
            let node = <ModalDialog as Widget>::accessibility(&md)
                .expect("a titled ModalDialog must publish a named node with no a11y call");
            assert_eq!(node.name.as_deref(), Some("Save changes?"));
            assert_eq!(node.role, AxRole::Dialog, "natural default role");
            assert!(node.state.is_modal, "modal-flag carry unchanged");
        });
    });
}

#[test]
fn untitled_modal_dialog_with_no_builder_publishes_nothing() {
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let md: ModalDialog = modal_dialog(Signal::new(true), spacer());
            assert!(
                <ModalDialog as Widget>::accessibility(&md).is_none(),
                "an untitled ModalDialog with no a11y builder publishes None"
            );
        });
    });
}

#[test]
fn modal_dialog_explicit_label_wins_and_explicit_role_is_preserved() {
    on_main(|| {
        let node = crate::common::published_root_node(|| {
            modal_dialog(Signal::new(true), spacer())
                .title("Save changes?")
                .accessibility_label("Confirm save")
        })
        .expect("node");
        assert_eq!(node.name.as_deref(), Some("Confirm save"), "override wins");
        let rnode = crate::common::published_root_node(|| {
            modal_dialog(Signal::new(true), spacer())
                .title("Save changes?")
                .accessibility_role(AxRole::Generic)
        })
        .expect("node");
        assert_eq!(rnode.role, AxRole::Generic, "explicit role preserved");
    });
}

// ── FormDialog ──────────────────────────────────────────────────────────────

#[test]
fn titled_form_dialog_names_itself_with_no_a11y_call() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widget::build_arena::detached_build(|| {
            let fd = FormDialog::new(
                Signal::new(false),
                G14jFields {
                    title: Signal::new(String::new()),
                },
            )
            .title("New Contact");
            let node = <FormDialog<G14jFields> as Widget>::accessibility(&fd)
                .expect("a titled FormDialog must publish a named node with no a11y call");
            assert_eq!(node.name.as_deref(), Some("New Contact"));
            assert_eq!(node.role, AxRole::Dialog, "natural default role");
            assert!(node.state.is_modal, "modal-flag carry unchanged");
        });
    });
}

#[test]
fn untitled_form_dialog_with_no_builder_publishes_nothing() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widget::build_arena::detached_build(|| {
            let fd = FormDialog::new(
                Signal::new(false),
                G14jFields {
                    title: Signal::new(String::new()),
                },
            );
            assert!(
                <FormDialog<G14jFields> as Widget>::accessibility(&fd).is_none(),
                "an untitled FormDialog with no a11y builder publishes None"
            );
        });
    });
}

#[test]
fn form_dialog_explicit_label_wins_and_explicit_role_is_preserved() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let node = crate::common::published_root_node(|| {
            FormDialog::new(
                // Open: a closed modal is an inactive detached subtree (w4-07) and
                // publishes no node; the declared name / role fold is what is pinned.
                Signal::new(true),
                G14jFields {
                    title: Signal::new(String::new()),
                },
            )
            .title("New Contact")
            .accessibility_label("Add a contact")
        })
        .expect("node");
        assert_eq!(node.name.as_deref(), Some("Add a contact"), "override wins");
        let rnode = crate::common::published_root_node(|| {
            FormDialog::new(
                // Open: a closed modal is an inactive detached subtree (w4-07) and
                // publishes no node; the declared name / role fold is what is pinned.
                Signal::new(true),
                G14jFields {
                    title: Signal::new(String::new()),
                },
            )
            .title("New Contact")
            .accessibility_role(AxRole::Generic)
        })
        .expect("node");
        assert_eq!(rnode.role, AxRole::Generic, "explicit role preserved");
    });
}

// ── CommandPalette (keeps its !visibility gate) ─────────────────────────────

#[test]
fn visible_command_palette_names_itself_from_its_default_placeholder() {
    on_main(|| {
        // The ctor pre-wires the placeholder hint "Type a command…" —
        // that IS the palette's natural content, so a plain visible
        // palette names itself with zero a11y calls.
        let p: CommandPalette<String> = command_palette(Signal::new(true));
        let node = <CommandPalette<String> as Widget>::accessibility(&p).expect(
            "a visible CommandPalette must publish a node named from its \
             placeholder hint with no a11y call",
        );
        // w5-155: the default is the catalog's `command-palette-placeholder` (one
        // key for both palettes, the typographic ellipsis).
        assert_eq!(node.name.as_deref(), Some("Type a command…"));
        assert_eq!(node.role, AxRole::Dialog, "natural default role");
        assert!(node.state.is_modal, "modal-flag carry unchanged");
    });
}

#[test]
fn placeholderless_visible_command_palette_publishes_nothing() {
    on_main(|| {
        let p: CommandPalette<String> = command_palette(Signal::new(true)).placeholder("");
        assert!(
            <CommandPalette<String> as Widget>::accessibility(&p).is_none(),
            "a visible palette with an empty placeholder and no a11y \
             builder has nothing to name — it publishes None"
        );
    });
}

#[test]
fn hidden_command_palette_stays_none_regardless_of_name_source() {
    on_main(|| {
        // The pre-existing visibility gate is UNCHANGED by the flip: a
        // closed overlay is AT-invisible even when it has a placeholder
        // hint AND an explicit label.
        let p: CommandPalette<String> =
            command_palette(Signal::new(false)).accessibility_label("Command palette");
        assert!(
            crate::common::published_root_node(|| p).is_none(),
            "hidden palette publishes no node regardless of any name source"
        );
    });
}

#[test]
fn command_palette_explicit_label_wins_over_placeholder() {
    on_main(|| {
        let p: CommandPalette<String> = command_palette(Signal::new(true))
            .placeholder("Search commands")
            .accessibility_label("Command palette");
        let node = crate::common::published_root_node(|| p).expect("node");
        assert_eq!(
            node.name.as_deref(),
            Some("Command palette"),
            "override wins over the placeholder hint"
        );
    });
}

// ── AboutDialog (already default-published; delegation sanity pin) ─────────

#[test]
fn about_dialog_still_default_publishes_and_override_still_wins() {
    on_main(|| {
        // AboutDialog owns its own pre-wired Dialog node (role Dialog +
        // name "About" by default) — it was ALREADY in the G14 end
        // state before this sweep. Its held inner ModalDialog carries
        // an EMPTY title, so the ModalDialog flip must NOT conjure a
        // second dialog node out of it (empty content + no builder →
        // None, pinned by `untitled_modal_dialog_..` above). This arm
        // pins the AboutDialog surface itself against regression.
        let ad: AboutDialog =
            openapp_widget::build_arena::detached_build(|| about_dialog(Signal::new(true)));
        let node = <AboutDialog as Widget>::accessibility(&ad)
            .expect("AboutDialog publishes its pre-wired Dialog node by default");
        assert_eq!(node.name.as_deref(), Some("About"), "pre-wired name");
        assert_eq!(node.role, AxRole::Dialog);
        assert!(node.state.is_modal, "modal-flag carry unchanged");
        // explicit override still wins.
        let nnode = crate::common::published_root_node(|| {
            about_dialog(Signal::new(true)).accessibility_label("Info")
        })
        .expect("node");
        assert_eq!(nnode.name.as_deref(), Some("Info"), "override wins");
    });
}
