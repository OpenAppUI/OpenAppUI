//! Card `w7-01` stage a — the control arm of the builder → reader census.
//!
//! The census runs over a small synthetic workspace (written under
//! `target/style-axes-evidence/w7-01a/control/`) that carries the shapes the
//! class was found in. Each must be red: a label read only as `is_some()`
//! (pre-w7-01b1 `Toast::action`), a `pub` field set by its builder and consumed
//! by nothing (pre-w7-01b2a `DragPreview`), a field only another builder reads,
//! a field only a `cfg(test)` module reads, and an underscore-named `String`
//! (the keep-alive class is the field's TYPE, never its name). The census must
//! see the readers: a paint read through `self`, a value bound from a generic
//! closure's return type (`AxRelations`), a value a builder forwards into a field
//! that paint reads (`WizardPage::valid`), and the lifetime anchors
//! (`Vec<EffectHandle>`, `Option<..::EffectHandle>`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use super::w701a_builder_reader_census as census;

const WIDGET_LIB: &str = r#"
pub trait Widget { fn paint(&self); }
pub struct DragPreview { pub opacity: f32 }
impl DragPreview {
    pub fn with_opacity(mut self, opacity: f32) -> Self { self.opacity = opacity; self }
}
pub struct AxRelations { labelled_by: Option<u32> }
impl AxRelations {
    pub fn with_labelled_by(mut self, id: u32) -> Self { self.labelled_by = Some(id); self }
}
pub fn attach_relations<L>(labelled_of: &mut L) -> u32 where L: FnMut() -> AxRelations {
    let relations = labelled_of();
    relations.labelled_by.unwrap_or(0)
}
"#;

const WIDGETS_LIB: &str = r#"
#[derive(PartialEq)]
enum Choice { Custom }
pub struct GuardedChoice { mode: Choice, value: bool }
impl GuardedChoice {
    pub fn custom(mut self, value: bool) -> Self { self.mode = Choice::Custom; self.value = value; self }
    pub fn appearance(mut self) -> Self { if self.mode == Choice::Custom { panic!("conflicting builder choice"); } self }
}
impl Widget for GuardedChoice { fn paint(&self) { let _ = self.value; } }
pub struct PrivateGuardChoice { mode: Choice }
impl PrivateGuardChoice {
    pub fn custom(mut self) -> Self { self.mode = Choice::Custom; self }
    pub fn appearance(mut self) -> Self { self.check(); self }
    fn check(&self) { if self.mode == Choice::Custom { panic!("conflicting choice"); } }
}
impl Widget for PrivateGuardChoice { fn paint(&self) {} }
pub struct ClosureGuardChoice { mode: Choice }
impl ClosureGuardChoice {
    pub fn custom(mut self) -> Self { self.mode = Choice::Custom; self }
    pub fn appearance(mut self) -> Self { let _ = || self.check(); self }
    fn check(&self) { if self.mode == Choice::Custom { panic!("uncalled closure"); } }
}
impl Widget for ClosureGuardChoice { fn paint(&self) {} }
pub struct FakeGuardChoice { mode: Choice }
impl FakeGuardChoice {
    pub fn custom(mut self) -> Self { self.mode = Choice::Custom; self }
    pub fn appearance(mut self) -> Self { if self.mode == Choice::Custom { let _ = 1; } self }
}
impl Widget for FakeGuardChoice { fn paint(&self) {} }
pub struct Toast { action_label: Option<String>, title: String, probe: u8 }
impl Toast {
    pub fn action(mut self, label: &str) -> Self { self.action_label = Some(label.into()); self }
    pub fn title(mut self, title: &str) -> Self { self.title = title.into(); self }
    pub fn probe(mut self, probe: u8) -> Self { self.probe = probe; self }
}
impl Widget for Toast {
    fn paint(&self) {
        if self.action_label.is_some() {
            let _ = self.title.len();
        }
        let _ = attach_relations(&mut || AxRelations::default());
    }
}
pub struct Chip { size: f32 }
impl Chip {
    pub fn size(mut self, size: f32) -> Self { self.size = size; self }
    pub fn doubled(mut self) -> Self { self.size *= 2.0; self }
}
impl Widget for Chip { fn paint(&self) {} }
pub struct WizardPage { valid: bool }
impl WizardPage {
    pub fn valid(mut self, valid: bool) -> Self { self.valid = valid; self }
}
pub struct Wizard { validators: Vec<bool> }
impl Wizard {
    pub fn page(mut self, page: WizardPage) -> Self { self.validators.push(page.valid); self }
}
impl Widget for Wizard { fn paint(&self) { let _ = self.validators.len(); } }
pub struct Picker { families: Vec<String>, _source_effects: Vec<EffectHandle>, menu: Option<openapp_signals::EffectHandle>, _keep: String }
impl Picker {
    pub fn families(mut self, source: Signal<Vec<String>>) -> Self {
        self._source_effects.push(root_effect(move || drop(source.get())));
        self
    }
    pub fn menu(mut self) -> Self { self.menu = Some(root_effect(|| {})); self }
    pub fn keep(mut self, keep: &str) -> Self { self._keep = keep.into(); self }
}
impl Widget for Picker { fn paint(&self) { let _ = self.families.len(); } }
// Build-time forwarding may lower through private same-type helpers.
pub struct Projection { choice: bool, output: bool }
impl Projection {
    pub fn choice(mut self, choice: bool) -> Self { self.choice = choice; self.refresh() }
    fn refresh(mut self) -> Self { let value = self.choice; self.output(value) }
    pub fn output(mut self, output: bool) -> Self { self.output = output; self }
}
impl Widget for Projection { fn paint(&self) { let _ = self.output; } }
pub struct DeadHelper { choice: bool, output: bool }
impl DeadHelper {
    pub fn choice(mut self, choice: bool) -> Self { self.choice = choice; self.refresh() }
    fn refresh(mut self) -> Self { let value = self.choice; self.output(value) }
    pub fn output(mut self, output: bool) -> Self { self.output = output; self }
}
impl Widget for DeadHelper { fn paint(&self) {} }
pub struct UncalledHelper { choice: bool, output: bool }
impl UncalledHelper {
    pub fn choice(mut self, choice: bool) -> Self { self.choice = choice; self }
    fn refresh(mut self) -> Self { let value = self.choice; self.output(value) }
    pub fn output(mut self, output: bool) -> Self { self.output = output; self }
}
impl Widget for UncalledHelper { fn paint(&self) { let _ = self.output; } }
pub struct CyclicHelper { choice: bool }
impl CyclicHelper {
    pub fn choice(mut self, choice: bool) -> Self { self.choice = choice; self.refresh() }
    fn refresh(mut self) -> Self { self.again() }
    fn again(mut self) -> Self { let _ = self.choice; self.refresh() }
}
impl Widget for CyclicHelper { fn paint(&self) {} }
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod tests {
    fn peek(toast: &super::Toast) -> u8 { toast.probe }
}
"#;

const WIDGETS_FIXTURE: &str = r#"
impl crate::Toast {
    pub fn into_probe(self) -> u8 { self.probe }
}
"#;

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=guard; mechanism=w7-01a — the census reports exactly the unread stores of a synthetic workspace: a presence-only read, a pub field nothing consumes, a field only a builder reads, a field only cfg(test) code reads, an underscore-named String; and sees a self read, a generic-closure-bound read, a forwarded read and the two lifetime anchors
#[test]
fn the_census_finds_the_shapes_the_class_was_found_in() {
    let root = census::root().join("target/style-axes-evidence/w7-01a/control");
    let widget = root.join("crates/openapp-widget/src");
    let widgets = root.join("crates/openapp-widgets/src");
    std::fs::create_dir_all(&widget).unwrap();
    std::fs::create_dir_all(&widgets).unwrap();
    std::fs::write(widget.join("lib.rs"), WIDGET_LIB).unwrap();
    std::fs::write(widgets.join("lib.rs"), WIDGETS_LIB).unwrap();
    std::fs::write(widgets.join("fixture.rs"), WIDGETS_FIXTURE).unwrap();

    let run = census::run_at(&root);
    let mut unread: Vec<String> = run
        .unread()
        .iter()
        .map(|s| format!("{}::{} stores {}", s.ty, s.builder, s.field))
        .collect();
    unread.sort();
    assert_eq!(
        unread,
        [
            "Chip::doubled stores size",
            "Chip::size stores size",
            "ClosureGuardChoice::custom stores mode",
            "CyclicHelper::choice stores choice",
            "DeadHelper::choice stores choice",
            "DeadHelper::output stores output",
            "DragPreview::with_opacity stores opacity",
            "FakeGuardChoice::custom stores mode",
            "Picker::keep stores _keep",
            "Toast::action stores action_label",
            "Toast::probe stores probe",
            "UncalledHelper::choice stores choice",
        ],
        "the census's unread stores of the control workspace"
    );
    let reader = |ty: &str, field: &str| {
        run.stores
            .iter()
            .find(|(s, _)| s.ty == ty && s.field == field)
            .and_then(|(_, r)| r.as_ref().map(census::Reader::kind))
    };
    assert_eq!(
        reader("PrivateGuardChoice", "mode"),
        Some("builder-guard"),
        "an immediately called private admission guard is observed"
    );
    assert_eq!(
        reader("GuardedChoice", "mode"),
        Some("builder-guard"),
        "a stored choice enforces another public builder admission"
    );
    assert_eq!(
        reader("Toast", "title"),
        Some("surface"),
        "a paint read through self"
    );
    assert_eq!(
        reader("AxRelations", "labelled_by"),
        Some("surface-by-name"),
        "a value bound from a generic closure's return type"
    );
    assert_eq!(
        reader("WizardPage", "valid"),
        Some("forwarded"),
        "a value a builder forwards into a read field"
    );
    assert_eq!(
        reader("Projection", "choice"),
        Some("forwarded"),
        "the called private helper lowers the choice into the paint-read output"
    );
    assert_eq!(
        reader("Picker", "_source_effects"),
        Some("keep-alive"),
        "a Vec<EffectHandle> anchors the effect"
    );
    assert_eq!(
        reader("Picker", "menu"),
        Some("keep-alive"),
        "an Option<path::EffectHandle> anchors the effect"
    );
}
