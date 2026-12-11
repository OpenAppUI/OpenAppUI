//! **A `Styleable` widget hands the runtime the SAME storage it styles** (card
//! `styleable-adoption`, family 1).
//!
//! Card `style-one-storage` left one way for a widget to be quietly wrong. The
//! two readers of a widget's declaration are different methods on different
//! traits:
//!
//! * `Styleable::style_slots` — what the BUILDERS write (`.background(..)`,
//!   `.hover_style(..)`, `.cursor(..)`, `.opacity(..)`), and what the widget's
//!   own paint resolves;
//! * `Widget::style_properties` — what the RUNTIME reads: the node's group
//!   opacity, its declared cursor, and the inherited declarations it feeds to
//!   the structural cascade.
//!
//! A widget whose `style_properties` returns a DIFFERENT field (or `None`)
//! compiles, paints correctly, and passes every pixel sweep — while
//! `.opacity(0.5)` dims nothing, `.cursor(..)` never reaches the pointer, and
//! its `.color(..)` never reaches its children. Nothing else in the suite asks
//! this question: the sweeps mount a widget and look at ITS pixels, which the
//! widget resolves from the storage it does know about.
//!
//! # Why an arm and not a mechanism
//!
//! The mismatch cannot be made unrepresentable in stable Rust. `Widget` is a
//! `dyn` trait and cannot ask "does `Self` implement `Styleable`"; `Styleable`
//! is not object-safe (its builders take `self` by value), so there is no
//! upcast to route a default through; specialization is unstable. A
//! method-position macro (`styleable_storage!(slots)`) would make the right
//! thing shorter, but a widget could still hand-write the method, so THIS arm
//! would still be the thing that forbids it. The arm is the mechanism.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use crate::style_support::scan::{all_source_files, impl_blocks, storage_field, widgets_src};

/// Which SHAPE a `Styleable` type is, and therefore what it owes.
///
/// Three shapes are legitimate, and each has an obligation this arm checks.
/// Anything else is a widget whose declaration reaches no runtime.
#[derive(Debug)]
enum Shape {
    /// A mounted widget: it declares `Widget::style_properties` and must hand
    /// over the BASE of the very storage its `Styleable` accessors style.
    Node,
    /// A pre-mount BUILDER (`TextFieldBuilder`, …): the runtime never sees it,
    /// so it must MOVE its storage into the widget `build()` produces.
    Builder,
    /// A wrapper whose `Styleable` surface IS an inner widget's storage
    /// (`FontPicker` over its `Combobox`): the inner NODE hands it to the
    /// runtime, so the wrapper itself has nothing to hand over.
    Delegating,
}

#[test]
fn every_styleable_widget_hands_the_runtime_the_same_storage() {
    let mut counts = (0usize, 0usize, 0usize);
    let mut offenders = Vec::new();
    for file in all_source_files() {
        let text = fs::read_to_string(widgets_src().join(&file)).expect("read source");
        let blocks = impl_blocks(&text);
        for block in blocks.iter().filter(|b| b.trait_name == "Styleable") {
            let accessor = block
                .body
                .split_once("fn style_slots(")
                .map(|(_, rest)| rest.split("fn ").next().unwrap_or(rest).to_string())
                .unwrap_or_default();
            let declares_props = blocks
                .iter()
                .find(|b| b.ty == block.ty && b.body.contains("fn style_properties("));
            let shape = if accessor.contains(".style_slots()") {
                Shape::Delegating
            } else if declares_props.is_some() {
                Shape::Node
            } else {
                Shape::Builder
            };
            let styled_field = storage_field(&block.body, "fn style_slots(");
            match shape {
                Shape::Node => {
                    counts.0 += 1;
                    let (Some(styled_field), Some(props)) = (styled_field, declares_props) else {
                        offenders.push(format!(
                            "{file}: `impl Styleable for {}` — its `style_slots` body names \
                             no `self.<field>`, so this arm cannot tell which storage it \
                             styles",
                            block.ty
                        ));
                        continue;
                    };
                    match storage_field(&props.body, "fn style_properties(") {
                        Some(runtime_field) if runtime_field == styled_field => {}
                        Some(runtime_field) => offenders.push(format!(
                            "{file}: `{}` styles `self.{styled_field}` but hands the runtime \
                             `self.{runtime_field}` — `.opacity(..)`, `.cursor(..)` and its \
                             inherited declarations would reach nothing, with every pixel \
                             sweep still green",
                            block.ty
                        )),
                        None => offenders.push(format!(
                            "{file}: `{}` styles `self.{styled_field}` but its \
                             `style_properties` hands the runtime no storage at all",
                            block.ty
                        )),
                    }
                }
                Shape::Builder => {
                    counts.1 += 1;
                    let Some(styled_field) = styled_field else {
                        offenders.push(format!(
                            "{file}: `impl Styleable for {}` names no `self.<field>`",
                            block.ty
                        ));
                        continue;
                    };
                    // The built widget must carry the builder's storage over.
                    let built = blocks
                        .iter()
                        .find(|b| b.ty == block.ty && b.body.contains("fn build("));
                    let carried = built.is_some_and(|b| {
                        b.body
                            .split_once("fn build(")
                            .is_some_and(|(_, rest)| rest.contains(&format!("self.{styled_field}")))
                    });
                    if !carried {
                        offenders.push(format!(
                            "{file}: `{}` is a pre-mount builder whose `build()` does not move \
                             `self.{styled_field}` into the widget — everything declared on the \
                             builder would be dropped at mount",
                            block.ty
                        ));
                    }
                }
                Shape::Delegating => {
                    counts.2 += 1;
                    // Its own `style_properties`, if it has one, must not hand
                    // over a DIFFERENT storage: the inner node owns this one.
                    if let Some(props) = declares_props {
                        if let Some(runtime_field) =
                            storage_field(&props.body, "fn style_properties(")
                        {
                            offenders.push(format!(
                                "{file}: `{}` delegates its `Styleable` surface to an inner \
                                 widget but hands the runtime `self.{runtime_field}` of its own \
                                 — two storages, one of them unreachable",
                                block.ty
                            ));
                        }
                    }
                }
            }
        }
    }
    let (nodes, builders, delegating) = counts;
    assert!(
        nodes > 20 && builders > 0 && delegating > 0,
        "harness control: the impl scanner read {nodes} node(s), {builders} builder(s) and \
         {delegating} delegating wrapper(s) — all three shapes exist in this crate, so a \
         zero means the scanner is broken, not the widgets"
    );
    assert!(
        offenders.is_empty(),
        "{} widget(s) style a storage the runtime never reads:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control: the scanner reads a mismatch when there IS one, and
/// reads the matching shape as matching.
#[test]
fn control_the_scanner_sees_a_mismatch() {
    const SOUND: &str = "impl Styleable for Probe {\n    fn style_slots(&self) -> &StyleSlots<StyleProps> {\n        &self.slots\n    }\n}\nimpl Widget for Probe {\n    fn style_properties(&self) -> Option<&StyleProps> {\n        self.slots.base.as_ref()\n    }\n}\n";
    const BROKEN: &str = "impl Styleable for Probe {\n    fn style_slots(&self) -> &StyleSlots<StyleProps> {\n        &self.slots\n    }\n}\nimpl Widget for Probe {\n    fn style_properties(&self) -> Option<&StyleProps> {\n        self.other.base.as_ref()\n    }\n}\n";
    for (src, expect_same) in [(SOUND, true), (BROKEN, false)] {
        let blocks = impl_blocks(src);
        let styleable = blocks
            .iter()
            .find(|b| b.trait_name == "Styleable")
            .expect("control: the Styleable block is found");
        let props = blocks
            .iter()
            .find(|b| b.body.contains("fn style_properties("))
            .expect("control: the Widget block is found");
        let a = storage_field(&styleable.body, "fn style_slots(").expect("control: styled field");
        let b = storage_field(&props.body, "fn style_properties(").expect("control: runtime field");
        assert_eq!(a == b, expect_same, "control: {src}");
    }
}
