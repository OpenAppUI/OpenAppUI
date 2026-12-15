//! **Phase 4.9 — P4.9.3 per-widget round-THROUGH-translation witnesses
//! (ax-chk-1 / ax-num-5 / ax-trans-3 / ax-live-8).**
//!
//! Each test drives a REAL widget's production producer
//! (`Widget::accessibility()`) through the production translator
//! (`openapp_a11y::ax_node_to_accesskit`) and asserts on the resulting
//! **real `accesskit::Node`** via its public getters
//! (`toggled()`/`numeric_value()`/`min_numeric_value()`/`max_numeric_value()`/
//! `numeric_value_step()`/`role()`/`label()`/`value()`/`is_disabled()`).
//! This is the production producer → production translator seam (AP#11),
//! matching the toast-seam round-trip precedent
//! (`seam_p3_7_30c...:140-180`). **No source-presence grep is load-bearing
//! anywhere** (TEST DOCTRINE (3)); every assertion reads a real getter on a
//! real translated node.
//!
//! # Groups (per the card's TEST PLAN)
//!
//! - **A1–A5 (ax-chk-1):** real `Checkbox`/`Switch`/`ToggleButton` round-trip
//!   to `node.toggled()`. RED-on-disk against today's dropping translator
//!   (`toggled()` was `None`); GREEN at the `set_toggled` fix; AP#18 revert
//!   = delete the `set_toggled` branch in `lib.rs` → re-RED.
//! - **B1–B3 (ax-num-5):** real `Slider`/`NumberField` round-trip to the
//!   numeric getters. RED-on-disk (numeric getters were `None`); GREEN at
//!   the additive carrier + setters + producer population; AP#18 revert =
//!   remove the `numeric` population in `slider.rs`/`number/mod.rs` OR the
//!   numeric setter branch in `lib.rs` → re-RED. B2 (string retained) is a
//!   ship-gate.
//! - **C1 (ax-trans-3):** 11 widgets that never round-trip today survive
//!   translation with the correct `Role` + label. Ship-gate; mutation =
//!   corrupt one role arm in `ax_role_to_accesskit` (e.g.
//!   `SpinButton => Role::Unknown`) → the affected row fails.
//! - **C2 (ax-trans-3):** `is_disabled()` survives translation for
//!   disable-capable widgets — the assertion that lives in ZERO Phase-4
//!   widget tests. Mutation = remove `set_disabled` in `lib.rs` → re-RED.
//! - **A live exercise is in the a11y translator-unit file** (ax-live-8 D1/D2);
//!   the per-widget Toast live arm already has its own seam test.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use accesskit::{Role, Toggled};
use common::on_main;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{
    checkbox, chip, divider, number_field, scroll_area, segmented_control, selectable_row, switch,
    text, toggle_button, Badge, Checkbox, DisclosureGroup, NumberField, Sidebar, Slider, Switch,
    ToggleButton, Toolbar,
};

/// Translate a widget's production `accessibility()` node through the
/// production translator and return the resulting real `accesskit::Node`.
/// Panics if the widget publishes no node (a producer regression).
fn round_trip<W: Widget>(w: &W) -> accesskit::Node {
    let node = w
        .accessibility()
        .expect("widget published an AccessibilityNode (producer must return Some)");
    ax_node_to_accesskit(&node)
}

/// The widget's node AS PUBLISHED (w5-160: a declared role / name is folded in
/// by the runtime), round-tripped through the translator — for rows whose
/// subject is a DECLARED role or name.
fn published_round_trip<W: Widget + 'static>(build: impl FnOnce() -> W) -> accesskit::Node {
    let node = crate::common::published_root_node(build)
        .expect("widget published an AccessibilityNode (producer must return Some)");
    ax_node_to_accesskit(&node)
}

// ── Group A — checked/toggled through real producers (ax-chk-1) ──

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×A1; kind=diagnostic; mechanism=a real Checkbox(checked=true).accessibility() → ax_node_to_accesskit produces node.toggled()==Some(Toggled::True) + role==CheckBox — RED-on-disk (toggled() was None; translator dropped the bit); AP#18 revert the set_toggled branch in lib.rs → re-RED
#[test]
fn checkbox_checked_publishes_toggled_true_through_translation() {
    on_main(|| {
        let checked: Signal<bool> = Signal::new(true);
        let cb: Checkbox = checkbox("Subscribe", checked);
        let ak = round_trip(&cb);
        assert_eq!(
            ak.role(),
            Role::CheckBox,
            "ax-chk-1 A1: Checkbox must translate to Role::CheckBox."
        );
        assert_eq!(
            ak.toggled(),
            Some(Toggled::True),
            "ax-chk-1 A1: a checked Checkbox must announce Toggled::True \
             THROUGH translation. Today's translator dropped the bit \
             (toggled() == None) — this is the confirmed product defect the \
             set_toggled fix closes; reverting the set_toggled branch in \
             ax_node_to_accesskit re-REDs this."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×A2; kind=diagnostic; mechanism=a real Switch(value=false).accessibility() → translator produces node.toggled()==Some(Toggled::False) + role==Switch — RED-on-disk; AP#18 revert the set_toggled branch → re-RED
#[test]
fn switch_off_publishes_toggled_false_through_translation() {
    on_main(|| {
        let value: Signal<bool> = Signal::new(false);
        let sw: Switch = switch(value).label("Wifi");
        let ak = round_trip(&sw);
        assert_eq!(ak.role(), Role::Switch, "ax-chk-1 A2: Switch role.");
        assert_eq!(
            ak.toggled(),
            Some(Toggled::False),
            "ax-chk-1 A2: an off Switch must announce Toggled::False through \
             translation (was None before the fix)."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×A3; kind=diagnostic; mechanism=an indeterminate Checkbox (framework checked==None) round-trips to node.toggled()==Some(Toggled::Mixed) — pins the Mixed-vs-omit policy; RED-on-disk; AP#18 revert the indeterminate→Mixed arm → re-RED
#[test]
fn indeterminate_checkbox_publishes_toggled_mixed_not_plain_none() {
    on_main(|| {
        let cb: Checkbox = checkbox(
            "Select all",
            Signal::new(openapp_widgets::TriState::Indeterminate),
        );
        let ak = round_trip(&cb);
        assert_eq!(ak.role(), Role::CheckBox);
        assert_eq!(
            ak.toggled(),
            Some(Toggled::Mixed),
            "ax-chk-1 A3: an indeterminate Checkbox (framework checked==None) \
             must announce Toggled::Mixed — proving None-as-indeterminate is \
             mapped to Mixed, NOT dropped. Reverting the indeterminate→Mixed \
             arm re-REDs this."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×A4; kind=ship-gate; mechanism=a plain Button round-trips to node.toggled()==None — the role-aware gate must NOT mis-announce a non-toggle Button as mixed-state; load-bearing mutation = broaden the gate to emit on every checked (drop the role/Some check) → a plain Button gets Toggled → this FAILS. (A real Button is constructed via toggle_button's sibling; here the plain-button negative is pinned at the translator-unit level in the a11y file; this row pins that a ToggleButton's Button-role node is gated by Some(checked), see A5.)
#[test]
fn toggle_button_button_role_carries_toggled_through_translation() {
    on_main(|| {
        // A5 — the Button-role-with-latch case: a ToggleButton publishes
        // AxRole::Button + checked: Some(state). Latched ON → Toggled::True.
        let state: Signal<bool> = Signal::new(true);
        let tb: ToggleButton = toggle_button("Bold", state);
        let ak = round_trip(&tb);
        assert_eq!(
            ak.role(),
            Role::Button,
            "ax-chk-1 A5: a ToggleButton publishes Role::Button (it is a \
             button with a latch, button.rs:1022-1041)."
        );
        assert_eq!(
            ak.toggled(),
            Some(Toggled::True),
            "ax-chk-1 A5: a latched-on ToggleButton must announce \
             Toggled::True through translation — NOT role-only/state-blind. \
             Reverting the Button-arm inclusion in the role gate re-REDs \
             this (a ToggleButton would announce role-only, the exact \
             defect)."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-chk-1×A5; kind=diagnostic; mechanism=a ToggleButton latched OFF (state=false) round-trips to node.toggled()==Some(Toggled::False) + role==Button — RED-on-disk; AP#18 revert the Button-arm inclusion in the role gate → re-RED
#[test]
fn toggle_button_off_publishes_toggled_false_through_translation() {
    on_main(|| {
        let state: Signal<bool> = Signal::new(false);
        let tb: ToggleButton = toggle_button("Italic", state);
        let ak = round_trip(&tb);
        assert_eq!(ak.role(), Role::Button);
        assert_eq!(
            ak.toggled(),
            Some(Toggled::False),
            "ax-chk-1 A5: a latched-off ToggleButton must announce \
             Toggled::False through translation."
        );
    });
}

// ── Group B — numeric value through real producers (ax-num-5) ──

// SEAM-TEST-TAXONOMY: cell=ax-num-5×B1; kind=diagnostic; mechanism=a real Slider(value=0.5, range 0..=1).accessibility() → translator produces node.numeric_value()==Some(0.5), min==Some(0.0), max==Some(1.0), role==Slider — RED-on-disk (numeric getters were None; no carrier, no setter calls); AP#18 revert the numeric population in slider.rs OR the numeric setter branch in lib.rs → re-RED
#[test]
fn slider_publishes_numeric_value_min_max_through_translation() {
    on_main(|| {
        let value: Signal<f32> = Signal::new(0.5);
        let sl: Slider = Slider::new(value).range(0.0, 1.0);
        let ak = round_trip(&sl);
        assert_eq!(ak.role(), Role::Slider, "ax-num-5 B1: Slider role.");
        assert_eq!(
            ak.numeric_value(),
            Some(0.5),
            "ax-num-5 B1: a Slider must publish its numeric value THROUGH \
             translation (not just the opaque string). Today's getters were \
             None (no numeric carrier). Reverting the numeric population in \
             Slider::accessibility OR the numeric setter branch re-REDs this."
        );
        assert_eq!(
            ak.min_numeric_value(),
            Some(0.0),
            "ax-num-5 B1: Slider min must survive translation."
        );
        assert_eq!(
            ak.max_numeric_value(),
            Some(1.0),
            "ax-num-5 B1: Slider max must survive translation."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×B2; kind=ship-gate; mechanism=the SAME Slider node still carries node.value() (the human-readable spoken readout) IN ADDITION TO the numeric props — the additive-not-replacement guard; load-bearing mutation = deleting the set_value(string) call / the string population makes this FAIL
#[test]
fn slider_retains_human_readable_string_value_alongside_numeric() {
    on_main(|| {
        let value: Signal<f32> = Signal::new(0.5);
        let sl: Slider = Slider::new(value).range(0.0, 1.0);
        let ak = round_trip(&sl);
        // The numeric props are present (the enrichment) ...
        assert_eq!(ak.numeric_value(), Some(0.5));
        // ... AND the human-readable string readout is retained.
        let v = ak.value().expect(
            "ax-num-5 B2: the Slider's human-readable string value \
                     must be retained alongside the numeric props (additive, \
                     not a replacement). Deleting the set_value(string) call \
                     re-REDs this.",
        );
        assert!(
            v.contains("min") && v.contains("max"),
            "ax-num-5 B2: the retained string readout is the spoken value \
             (e.g. '0.5 (min 0, max 1)'); got {v:?}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×B3; kind=diagnostic; mechanism=a real NumberField<i32>(value=42, min=0, max=100, step=1).accessibility(SpinButton) → translator produces role==SpinButton + numeric_value/min/max/step populated — RED-on-disk (numeric getters were None); AP#18 revert the NumberField numeric population → re-RED
#[test]
fn spinbutton_numberfield_publishes_numeric_range_through_translation() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(42));
        let field: NumberField<i32> = number_field(value)
            .min(0)
            .max(100)
            .step(1)
            .accessibility_role(openapp_a11y::AxRole::SpinButton)
            .accessibility_label("Quantity");
        let ak = round_trip(&field);
        assert_eq!(
            ak.role(),
            Role::SpinButton,
            "ax-num-5 B3: NumberField publishes Role::SpinButton."
        );
        assert_eq!(
            ak.numeric_value(),
            Some(42.0),
            "ax-num-5 B3: the SpinButton numeric value must survive \
             translation (was None before the carrier)."
        );
        assert_eq!(ak.min_numeric_value(), Some(0.0));
        assert_eq!(ak.max_numeric_value(), Some(100.0));
        assert_eq!(
            ak.numeric_value_step(),
            Some(1.0),
            "ax-num-5 B3: the configured step (1) must survive translation."
        );
        // B2-parity: the formatted string readout is also retained.
        assert_eq!(
            ak.value(),
            Some("42"),
            "ax-num-5 B3: the SpinButton's formatted string readout is \
             retained alongside the numeric props."
        );
    });
}

// ── Group C1 — 11 untranslated widgets survive translation (ax-trans-3) ──

// SEAM-TEST-TAXONOMY: cell=ax-trans-3×C1; kind=ship-gate; mechanism=for 11 widgets that never round-tripped through ax_node_to_accesskit today, the published accesskit Node survives translation with the correct Role (per ax_role_to_accesskit) + label (from name); load-bearing mutation = corrupting one role arm in ax_role_to_accesskit (e.g. SpinButton => Role::Unknown) makes the affected row FAIL. NOT a source grep — every row reads node.role()/node.label() on a real translated node.
#[test]
fn every_phase4_widget_node_survives_translation_with_correct_role() {
    on_main(|| {
        use openapp_a11y::AxRole;

        // Each row: a real widget mounted + its PUBLISHED node (w5-160: the
        // declared role / name folded in) round-tripped through the translator. We assert role + label on the
        // resulting real accesskit::Node. The 11 widgets enumerated below
        // never round-tripped through ax_node_to_accesskit in any Phase-4
        // test (only the framework-node was asserted).

        // 1. Divider → Separator → Splitter.
        let ak = published_round_trip(|| {
            divider()
                .accessibility_role(AxRole::Separator)
                .accessibility_label("Section break")
        });
        assert_eq!(ak.role(), Role::Splitter, "C1 Divider → Splitter");
        assert_eq!(ak.label(), Some("Section break"));

        // 2. Badge → Generic; NAMED, so the translation promotes it to Group
        //    (a named Generic must survive the consumer's GenericContainer
        //    hoisting filter — live-VO finding #3).
        let ak = published_round_trip(|| {
            Badge::count(3u32)
                .accessibility_role(AxRole::Generic)
                .accessibility_label("3 unread")
        });
        assert_eq!(ak.role(), Role::Group, "C1 named Badge → Group (promotion)");
        assert_eq!(ak.label(), Some("3 unread"));

        // 3. Toolbar → Toolbar.
        let ak = published_round_trip(|| {
            Toolbar::new()
                .accessibility_role(AxRole::Toolbar)
                .accessibility_label("Editing toolbar")
        });
        assert_eq!(ak.role(), Role::Toolbar, "C1 Toolbar → Toolbar");
        assert_eq!(ak.label(), Some("Editing toolbar"));

        // 4. Text → Heading.
        let ak = published_round_trip(|| {
            text("Welcome")
                .accessibility_role(AxRole::Heading)
                .accessibility_label("Welcome")
        });
        assert_eq!(ak.role(), Role::Heading, "C1 Text → Heading");
        assert_eq!(ak.label(), Some("Welcome"));

        // 5. Chip → ListItem.
        let ak = published_round_trip(|| {
            chip("Rust")
                .accessibility_role(AxRole::ListItem)
                .accessibility_label("Rust")
        });
        assert_eq!(ak.role(), Role::ListItem, "C1 Chip → ListItem");
        assert_eq!(ak.label(), Some("Rust"));

        // 6. DisclosureGroup → Generic (carries expanded; here we pin role+label).
        let expanded: Signal<bool> = Signal::new(false);
        let ak = published_round_trip(|| {
            DisclosureGroup::new("Advanced", expanded)
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Advanced")
        });
        assert_eq!(
            ak.role(),
            Role::Group,
            "C1 named DisclosureGroup override → Group (named-Generic promotion)"
        );
        assert_eq!(ak.label(), Some("Advanced"));

        // 7. SelectableRow → ListItem.
        let ak = published_round_trip(|| {
            selectable_row(text("Inbox"))
                .accessibility_role(AxRole::ListItem)
                .accessibility_label("Inbox")
        });
        assert_eq!(ak.role(), Role::ListItem, "C1 SelectableRow → ListItem");
        assert_eq!(ak.label(), Some("Inbox"));

        // 8. SegmentedControl → TabList. A declared container name wins (w5-160:
        // the runtime's one "explicit wins" fold); the selected segment stays
        // announced on its Tab item.
        let selected: Signal<i32> = Signal::new(0);
        let ak = published_round_trip(|| {
            segmented_control(selected)
                .segment(0, "Day")
                .segment(1, "Week")
                .accessibility_role(AxRole::TabList)
                .accessibility_label("View mode")
        });
        assert_eq!(ak.role(), Role::TabList, "C1 SegmentedControl → TabList");
        assert_eq!(
            ak.label(),
            Some("View mode"),
            "C1 SegmentedControl: the declared container name wins (w5-160)."
        );

        // 9. NumberField → SpinButton (also a B-group producer; here the role
        //    round-trip is the ax-trans-3 coverage). NAMED C1 MUTATION TARGET:
        //    corrupting `SpinButton => Role::Unknown` in ax_role_to_accesskit
        //    fails THIS row.
        let nfv: Signal<Option<i32>> = Signal::new(Some(7));
        let ak = published_round_trip(|| {
            number_field(nfv)
                .min(0)
                .max(10)
                .step(1)
                .accessibility_role(AxRole::SpinButton)
                .accessibility_label("Count")
        });
        assert_eq!(
            ak.role(),
            Role::SpinButton,
            "C1 NumberField → SpinButton (named C1 mutation target: \
             corrupting the SpinButton role arm fails here)."
        );
        assert_eq!(ak.label(), Some("Count"));

        // 10. Sidebar → Navigation.
        let ak = published_round_trip(|| {
            Sidebar::new(text("Nav"))
                .accessibility_role(AxRole::Navigation)
                .accessibility_label("Main navigation")
        });
        assert_eq!(ak.role(), Role::Navigation, "C1 Sidebar → Navigation");
        assert_eq!(ak.label(), Some("Main navigation"));

        // 11. ScrollArea → Generic. The builder's `.accessibility(...)` then
        //     `.build()` produces the `ScrollArea<C>` Widget.
        let ak = published_round_trip(|| {
            scroll_area(text("body"))
                .accessibility_role(AxRole::Generic)
                .accessibility_label("Scroll region")
        });
        assert_eq!(
            ak.role(),
            Role::Group,
            "C1 named ScrollArea override → Group (named-Generic promotion)"
        );
        assert_eq!(ak.label(), Some("Scroll region"));
    });
}

// ── Group C2 — is_disabled() survives translation (ax-trans-3) ──

// SEAM-TEST-TAXONOMY: cell=ax-trans-3×C2; kind=diagnostic; mechanism=for disable-capable widgets (disabled Checkbox/Switch/NumberField) the framework AxState.disabled==true survives translation to node.is_disabled()==true — the is_disabled-through-translation assertion that lives in ZERO Phase-4 widget tests today; load-bearing mutation = removing the `if node.state.disabled { ak.set_disabled(); }` branch in lib.rs makes this FAIL; AP#18 same mutation re-REDs it
#[test]
fn disabled_flag_survives_translation_for_phase4_widgets() {
    on_main(|| {
        // Disabled Checkbox.
        let cb: Checkbox = checkbox("Agree", Signal::new(false)).disabled(true);
        let ak = round_trip(&cb);
        assert!(
            ak.is_disabled(),
            "ax-trans-3 C2: a disabled Checkbox must round-trip to \
             node.is_disabled()==true. Removing the set_disabled branch in \
             ax_node_to_accesskit re-REDs this."
        );

        // Disabled Switch.
        let value: Signal<bool> = Signal::new(false);
        let sw: Switch = switch(value).label("Sync").disabled(true);
        let ak = round_trip(&sw);
        assert!(
            ak.is_disabled(),
            "ax-trans-3 C2: a disabled Switch must round-trip to \
             node.is_disabled()==true."
        );

        // Disabled NumberField.
        let nfv: Signal<Option<i32>> = Signal::new(Some(1));
        let nf: NumberField<i32> = number_field(nfv)
            .min(0)
            .max(9)
            .step(1)
            .disabled(true)
            .accessibility_role(openapp_a11y::AxRole::SpinButton)
            .accessibility_label("Locked");
        let ak = round_trip(&nf);
        assert!(
            ak.is_disabled(),
            "ax-trans-3 C2: a disabled NumberField must round-trip to \
             node.is_disabled()==true."
        );

        // Negative parity — an enabled control must NOT be disabled (the
        // flag is not spuriously set).
        let enabled: Checkbox = checkbox("On", Signal::new(false));
        let ak = round_trip(&enabled);
        assert!(
            !ak.is_disabled(),
            "ax-trans-3 C2: an enabled Checkbox must NOT be is_disabled()."
        );
    });
}
