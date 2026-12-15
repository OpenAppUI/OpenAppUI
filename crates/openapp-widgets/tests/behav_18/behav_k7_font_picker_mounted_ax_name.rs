//! WITNESS — **K7: a MOUNTED (drained) `FontPicker` must publish a NAMED
//! combobox.**
//!
//! `FontPicker` wraps a `Combobox<String>` by value and, at its own arena
//! insert, DRAINS that combobox into the arena under its own id
//! (`register_children`, `font_picker.rs`). Post-drain the wrapper's
//! `Widget::accessibility` returns `None` (`self.combobox` is `None`) — the
//! arena-resident combobox publishes its OWN node via the arena a11y walk.
//!
//! THE BUG (shipped consumer defect): the `.accessibility_label(name)` override
//! is stored on the FontPicker wrapper and applied ONLY in the wrapper's
//! `accessibility()` (the pre-drain arm). Once the FontPicker is mounted the
//! override is lost — the drained combobox was configured with
//! `.accessibility_role(AxRole::ComboBox)` and never receives the label, so the
//! font well ships with NO accessible name. The pre-drain unit test
//! (`behav_g14h_b1::font_picker_accessibility_label_names_the_combobox`) never
//! catches this because it reads the wrapper directly, never mounts it.
//!
//! Band-aid-immune observable = the REAL `openapp_widget::AccessibilityNode`
//! read off the LIVE arena node the runtime's a11y walk actually publishes
//! (`arena.get(combobox_id).accessibility()`), NOT the wrapper proxy. Fix site:
//! push the override onto the drained child AT DRAIN TIME (mirroring how the
//! Combobox's own `.accessibility_label` names its node), so the pre-drain path
//! keeps working AND the mounted child is named.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::font_picker;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}
#[test]
fn mounted_font_picker_child_publishes_configured_name() {
    let (name, role, value) = on_main(|| {
        let mut runtime = Runtime::new(wid(9421));
        let fp = font_picker(Signal::new("Menlo".to_string())).accessibility_label("Font family");
        let (fp_id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(fp_id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });

        let cb_id = runtime
            .find(openapp_platform::query::Query::type_name("Combobox").in_subtree(fp_id))
            .first()
            .copied()
            .expect("mounted FontPicker drains its inner Combobox into the arena (HOOK 2)");
        // The node AS PUBLISHED (w5-160: the picker's declared name reaches the
        // combobox's arena record and is folded in by the runtime).
        let node = crate::common::published_node(&runtime, cb_id)
            .expect("a mounted combobox publishes its own AxRole::ComboBox node");
        (node.name.clone(), node.role, node.value.clone())
    });

    assert_eq!(
        name.as_deref(),
        Some("Font family"),
        "MOUNTED FontPicker: the `.accessibility_label(..)` override must reach \
         the arena-resident combobox node — the wrapper is None post-drain, so \
         the override MUST be applied to the drained child at drain time. Without \
         it the font well ships with no accessible name (the shipped consumer bug)."
    );
    assert_eq!(
        role,
        AxRole::ComboBox,
        "role unchanged — a font picker IS a combobox"
    );
    assert_eq!(
        value.as_deref(),
        Some("Menlo"),
        "the selection value stays intact on the named node"
    );
}

/// GUARD — with NO override, a MOUNTED FontPicker's arena child stays UNNAMED
/// (the widget-default-name policy: pickers publish by default, but unnamed —
/// no phantom label injected by the drain path). EXPECTED GREEN at HEAD + after
/// the fix.
#[test]
fn mounted_font_picker_child_unnamed_without_override() {
    let (name, role) = on_main(|| {
        let mut runtime = Runtime::new(wid(9422));
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (fp_id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(fp_id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });

        let arena = runtime.arena();
        let cb_id = runtime
            .find(openapp_platform::query::Query::type_name("Combobox").in_subtree(fp_id))
            .first()
            .copied()
            .expect("mounted FontPicker drains its inner Combobox into the arena");
        let node = arena
            .get(cb_id)
            .expect("combobox node resident")
            .accessibility()
            .expect("a mounted combobox publishes its own node");
        (node.name.clone(), node.role)
    });

    assert_eq!(
        name, None,
        "no `.accessibility_label` → the drained child stays UNNAMED (no phantom \
         default injected by the drain path — the pickers-publish-by-default \
         policy publishes an unnamed node, and the a11y audit flags it)"
    );
    assert_eq!(role, AxRole::ComboBox, "role unchanged without a name");
}

/// PRE-DRAIN readback — reading the wrapper directly (never mounted) still
/// delegates the combobox's node: its role and its value. Since
/// w5-160 a declared name lives in the arena record and is folded into the
/// PUBLISHED node only (one read path — the mounted witness above pins it); a
/// direct read carries the widget's own name, here none.
#[test]
fn pre_drain_wrapper_readback_unchanged() {
    on_main(|| {
        let fp = font_picker(Signal::new("Menlo".to_string())).accessibility_label("Font family");
        let node =
            Widget::accessibility(&fp).expect("pre-drain wrapper republishes the combobox node");
        assert_eq!(
            node.name, None,
            "a direct read carries no declared name — the published tree is the contract (w5-160)"
        );
        assert_eq!(node.role, AxRole::ComboBox, "role unchanged");
        assert_eq!(
            node.value.as_deref(),
            Some("Menlo"),
            "value intact on the wrapper node"
        );

        // no override → wrapper node stays unnamed pre-drain, unchanged.
        let plain = font_picker(Signal::new("Menlo".to_string()));
        let pnode = Widget::accessibility(&plain).expect("node");
        assert_eq!(pnode.name, None, "None name fallback preserved pre-drain");
        assert_eq!(pnode.role, AxRole::ComboBox, "role unchanged");
    });
}
