//! **Heat 1 / U6-2 — ONE "is this on" AX state, `toggled` on every role.**
//!
//! "Is this on" had two carries: `AxState.checked: Option<bool>` (Checkbox,
//! Switch, ToggleButton, the menu row) and `AxState.selected` (the RadioGroup
//! option, the Chip). The translator then gated `toggled` by role
//! (`toggled_for_role`), so a pressed Chip and a `checked_when` menu row reached
//! no `toggled` — the property every adapter reads (accesskit_macos AXValue,
//! UIA Toggle / SelectionItem, AT-SPI Checked). The door:
//! `AxState::checked: Option<AxToggle>` (`None` = not checkable), emitted as
//! `toggled` for every `Some` on every role; `toggled_for_role` is gone.
//!
//! The arms:
//! - **source (AP#15)** — no `fn toggled_for_role` in openapp-a11y; the field
//!   is `pub checked: Option<AxToggle>`; no radio `item_node_full(…RadioButton…)`
//!   call passes a selected verdict; no `selected:` in the Chip's
//!   `fn accessibility` body.
//! - **behavioural, through a real `accesskit_consumer::Tree`** — a mounted
//!   RadioGroup (second option chosen), a `Chip.value(true)`, an indeterminate
//!   Checkbox, an on Switch, an on ToggleButton and a plain Button; and a menu
//!   holding a `checked_when` command (on and off) beside a plain command row.
//!   Each node's consumer `toggled()` equals the widget state; the plain Button
//!   and the plain MenuItem report `None`. Invariant: every checkable state
//!   reaches `toggled`, every uncheckable node has none.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::num::NonZeroU64;
use std::path::PathBuf;
use std::time::Duration;

use accesskit::Toggled;
use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::{register_action, ActionDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    button, checkbox, chip, radio_group, switch, toggle_button, Column, TriState,
};

// ── The source arm ──────────────────────────────────────────────────────────

fn repo_file(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn uncommented(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The top-level comma-separated arguments of the call whose `(` opens at
/// `open` in `code`.
fn call_args(code: &str, open: usize) -> Vec<String> {
    let (mut depth, mut args, mut cur) = (0i32, Vec::new(), String::new());
    for c in code[open + 1..].chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' if depth == 0 => {
                args.push(cur.trim().to_string());
                break;
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => args.push(std::mem::take(&mut cur).trim().to_string()),
            _ => cur.push(c),
        }
    }
    args
}

/// The body of the first `fn <name>(` in `code` (brace-matched).
fn fn_body<'a>(code: &'a str, name: &str) -> Option<&'a str> {
    let at = code.find(&format!("fn {name}("))?;
    let open = at + code[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&code[open..open + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=structural; mechanism=openapp-a11y has no toggled_for_role role gate and types AxState::checked as Option<AxToggle>; RadioGroup items pass no selected verdict to item_node_full; the Chip's accessibility() sets no selected — one "is this on" carry
#[test]
fn one_is_this_on_carry_in_the_source() {
    let mut findings = Vec::new();
    let a11y = uncommented(&repo_file("openapp-a11y/src/lib.rs"));
    if a11y.contains("fn toggled_for_role") {
        findings.push(
            "crates/openapp-a11y/src/lib.rs: `fn toggled_for_role` still gates `toggled` by role"
                .to_string(),
        );
    }
    if !a11y.contains("pub checked: Option<AxToggle>") {
        findings.push("crates/openapp-a11y/src/lib.rs: `AxState::checked` is not `pub checked: Option<AxToggle>`".to_string());
    }
    let radio = uncommented(&repo_file("openapp-widgets/src/radio.rs"));
    for (at, _) in radio.match_indices("item_node_full(") {
        let args = call_args(&radio, at + "item_node_full".len());
        if args
            .first()
            .is_some_and(|r| r.ends_with("AxRole::RadioButton"))
            && args.get(2).is_some_and(|sel| sel != "false")
        {
            let line = radio[..at].matches('\n').count() + 1;
            findings.push(format!("crates/openapp-widgets/src/radio.rs:{line}: a RadioButton item passes the selected verdict `{}`", args[2]));
        }
    }
    let chip = uncommented(&repo_file("openapp-widgets/src/chip/chip_widget.rs"));
    match fn_body(&chip, "accessibility") {
        Some(body) if body.contains("selected:") => {
            findings.push("crates/openapp-widgets/src/chip/chip_widget.rs: `fn accessibility` publishes `selected:`".to_string())
        }
        Some(_) => {}
        None => findings.push("crates/openapp-widgets/src/chip/chip_widget.rs: no `fn accessibility` (fixture)".to_string()),
    }
    assert!(
        findings.is_empty(),
        "[U6-2 source]\n{}",
        findings.join("\n")
    );
}

// ── The behavioural arm (through accesskit_consumer) ─────────────────────────

const WIN: Size = Size {
    width: 480.0,
    height: 640.0,
};

/// The id of the published node with `role` and `label` in `update`.
fn node_id(
    update: &accesskit::TreeUpdate,
    role: accesskit::Role,
    label: &str,
) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == role && n.label() == Some(label))
        .map(|(id, _)| *id)
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=through a real accesskit_consumer tree, a RadioGroup option, a Chip.value(true), an indeterminate Checkbox, an on Switch and an on ToggleButton report toggled equal to their state, and a plain Button reports none
#[test]
fn every_checkable_control_reaches_toggled_and_a_plain_button_does_not() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let h = openapp_widget::build_arena::paint_build(|| {
            let app = WidgetApp::new(|| {
                let pressed = chip("Filter").value(Signal::new(true));
                let _ = pressed.clicked();
                WidgetApp::root(
                    Column::new()
                        .child(
                            radio_group(Signal::new(1usize))
                                .option(0, "One")
                                .option(1, "Two")
                                .option(2, "Three"),
                        )
                        .child(pressed)
                        .child(checkbox("Mixed box", Signal::new(TriState::Indeterminate)))
                        .child(switch(Signal::new(true)).accessibility_label("Wifi"))
                        .child(toggle_button("Bold", Signal::new(true)))
                        .child(button("Plain")),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            let _ = h.advance(Duration::from_millis(16));
            h
        });
        let seed = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .publish_full_ax_tree()
            .into_accesskit();
        let consumer = ConsumerHarness::seed(seed.clone());
        use accesskit::Role;
        let want: [(&str, Role, &str, Option<Toggled>); 8] = [
            (
                "radio option One",
                Role::RadioButton,
                "One",
                Some(Toggled::False),
            ),
            (
                "radio option Two (chosen)",
                Role::RadioButton,
                "Two",
                Some(Toggled::True),
            ),
            (
                "radio option Three",
                Role::RadioButton,
                "Three",
                Some(Toggled::False),
            ),
            (
                "Chip.value(true)",
                Role::Button,
                "Filter",
                Some(Toggled::True),
            ),
            (
                "indeterminate Checkbox",
                Role::CheckBox,
                "Mixed box",
                Some(Toggled::Mixed),
            ),
            ("on Switch", Role::Switch, "Wifi", Some(Toggled::True)),
            ("on ToggleButton", Role::Button, "Bold", Some(Toggled::True)),
            ("plain Button", Role::Button, "Plain", None),
        ];
        let mut findings = Vec::new();
        for (what, role, label, expect) in want {
            match node_id(&seed, role, label) {
                Some(id) => {
                    let got = consumer.toggled_of(id);
                    if got != expect {
                        findings.push(format!(
                            "{what}: consumer toggled() = {got:?}, want {expect:?}"
                        ));
                    }
                }
                None => findings.push(format!(
                    "{what}: no {role:?} node labelled {label:?} published"
                )),
            }
        }
        assert!(
            findings.is_empty(),
            "[U6-2 consumer]\n{}",
            findings.join("\n")
        );
    });
}

struct InertRoot;
impl openapp_widget::Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 640.0,
            height: 480.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

fn reset_actions() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        registry,
        openapp_platform_services::__test_resets(),
    )
    .expect("register reset owners");
    registry
        .reset_selected(&["openapp_platform_services::commands::actions"])
        .expect("reset actions");
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=through a real accesskit_consumer tree, a menu row whose command carries checked_when publishes toggled True / False on MenuItem (no new role), and a plain command row publishes no toggled
#[test]
fn a_checked_when_menu_row_reaches_toggled_and_a_plain_row_does_not() {
    on_main(|| {
        let scope = SignalScope::new();
        let result = scope.run(|| {
            reset_actions();
            register_action(ActionDef::new("h1.on", "Ruler on").checked_when(Signal::new(true)));
            register_action(ActionDef::new("h1.off", "Grid off").checked_when(Signal::new(false)));
            register_action(ActionDef::new("h1.plain", "Select All"));
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9402).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let menu = openapp_widgets::Menu::new(vec![
                MenuItem::command("h1.on"),
                MenuItem::command("h1.off"),
                MenuItem::command("h1.plain"),
            ]);
            let _ = rt.push_popup(Popup::new(menu), openapp_widget::OverlayOrigin::Window);
            let mut painter = MockPainter::new();
            rt.tick(
                &[],
                Size {
                    width: 640.0,
                    height: 480.0,
                },
                &mut painter as &mut dyn Painter,
            );
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let consumer = ConsumerHarness::seed(seed.clone());
            let mut findings = Vec::new();
            for (label, expect) in [
                ("Ruler on", Some(Toggled::True)),
                ("Grid off", Some(Toggled::False)),
                ("Select All", None),
            ] {
                match node_id(&seed, accesskit::Role::MenuItem, label) {
                    Some(id) => {
                        let got = consumer.toggled_of(id);
                        if got != expect {
                            findings.push(format!(
                                "menu row {label:?}: consumer toggled() = {got:?}, want {expect:?}"
                            ));
                        }
                    }
                    None => findings.push(format!("no MenuItem labelled {label:?} published")),
                }
            }
            drop(consumer);
            drop(rt);
            reset_actions();
            findings
        });
        assert!(
            result.is_empty(),
            "[U6-2 menu consumer]\n{}",
            result.join("\n")
        );
    });
}
