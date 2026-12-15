//! **a11y coverage (Wave 3) — `CommandPalette` / `PaletteBody` visibility &
//! name-from-content gates.**
//!
//! The palette is a composition pair; both halves gate their AX node on
//! visibility (a closed overlay is AT-invisible):
//!
//! - `PaletteBody::accessibility()` (command_palette.rs:1549) returns `None`
//!   while `!visible` (the DARK early-return, ~:1551) and a `ListBox` node
//!   carrying the live query while visible.
//! - `CommandPalette::accessibility()` (command_palette.rs:1782) returns `None`
//!   while `!visibility` (the state early-return, ~:1784) AND — even when
//!   visible — returns `None` through the NAME-FROM-CONTENT gate when no role,
//!   name, or placeholder hint names it (the g14 floor).
//!
//! This pins the CLOSED early-returns and the placeholder-floor `None` via a
//! real visibility flip (invisible → visible republish proves the gate is
//! live, not a hardcoded `None`). Band-aid-immune: asserts the presence/absence
//! and role/value of the emitted `AccessibilityNode`. AP#18: deleting either
//! `if !visible { return None }` makes an invisible palette leak a node and
//! REDs the closed assertions; deleting the name-from-content gate makes a bare
//! visible palette publish an anonymous node and REDs the floor assertion.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{command_palette, CommandPalette, PaletteBody};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[derive(Clone)]
struct CmdStub(&'static str);

impl std::fmt::Display for CmdStub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// An invisible palette body publishes NO node; flipping visible republishes
/// a ListBox carrying the query — the CLOSED early-return + the live gate.
#[test]
fn palette_body_gates_its_node_on_visibility() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub("Save")]);
        let visible: Signal<bool> = Signal::new(false);
        let palette = command_palette(visible.clone())
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Commands");
        palette.set_query_for_test("sa".into());

        // Closed → the body's `!visible` early-return.
        assert!(
            <PaletteBody<CmdStub> as Widget>::accessibility(palette.body()).is_none(),
            "an invisible PaletteBody must publish NO node (closed overlay is AT-invisible)"
        );

        // Flip visible → the body now publishes a ListBox with the live query.
        visible.set(true);
        let node = <PaletteBody<CmdStub> as Widget>::accessibility(palette.body())
            .expect("a visible PaletteBody publishes its ListBox node");
        assert_eq!(node.role, AxRole::ListBox);
        assert_eq!(
            node.value.as_deref(),
            Some("sa"),
            "the visible body carries the live query as its value (a hardcoded None cannot \
             follow the visibility flip)"
        );
    });
}

/// An invisible outer palette publishes NO node regardless of an explicit
/// name; flipping visible republishes the Dialog node — the state early-return.
#[test]
fn outer_palette_gates_its_node_on_visibility() {
    on_main(|| {
        let items: Signal<Vec<CmdStub>> = Signal::new(vec![CmdStub("Save")]);
        let visible: Signal<bool> = Signal::new(false);
        let palette = command_palette(visible.clone())
            .items(items)
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Commands");
        let h_palette = crate::common::mount(
            openapp_geo::Size {
                width: 640.0,
                height: 480.0,
            },
            move || palette,
        );

        assert!(
            crate::common::published_root(&h_palette).is_none(),
            "an invisible CommandPalette must publish NO node even when opted-in + named"
        );

        visible.set(true);
        let node = crate::common::published_root(&h_palette)
            .expect("a visible, opted-in CommandPalette publishes its Dialog node");
        assert_eq!(node.role, AxRole::Dialog);
        assert_eq!(node.name.as_deref(), Some("Commands"));
    });
}

/// A VISIBLE but unnamed palette (no role, no name, EMPTIED placeholder) still
/// publishes `None` through the name-from-content gate — the g14 floor. The
/// default placeholder ("Type a command…") is the zero-API name source, so a
/// default-placeholder palette DOES publish (named by that hint).
#[test]
fn visible_unnamed_palette_returns_none_but_placeholder_names_it() {
    on_main(|| {
        // Visible, NO accessibility builder, placeholder EMPTIED → the
        // name-from-content gate returns None.
        let bare = command_palette(Signal::new(true))
            .items(Signal::new(vec![CmdStub("Save")]))
            .placeholder("");
        assert!(
            <CommandPalette<CmdStub> as Widget>::accessibility(&bare).is_none(),
            "a visible palette with no role/name and an empty placeholder must NOT publish an \
             anonymous node (the g14 name-from-content floor)"
        );

        // The default placeholder is a non-empty name source → publishes,
        // named by that hint.
        let hinted = command_palette(Signal::new(true)).items(Signal::new(vec![CmdStub("Save")]));
        let node = <CommandPalette<CmdStub> as Widget>::accessibility(&hinted)
            .expect("the default placeholder hint lifts the palette above the name floor");
        // w5-155: the default is the catalog's `command-palette-placeholder` (one
        // key for both palettes, the typographic ellipsis).
        assert_eq!(
            node.name.as_deref(),
            Some("Type a command…"),
            "the placeholder hint names the visible palette"
        );
    });
}
