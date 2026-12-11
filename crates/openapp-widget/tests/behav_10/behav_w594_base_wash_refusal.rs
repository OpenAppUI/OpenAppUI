//! w5-94: property and state-slot washes ask the same surface permission.
use openapp_style::{ColorRole, Style, StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::Styled;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
struct SurfaceProbe {
    slots: StyleSlots<StyleProps>,
    surface: bool,
}
impl Styleable for SurfaceProbe {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: StyleTarget) -> bool {
        target != StyleTarget::Background || self.surface
    }
}
fn refusal(build: impl FnOnce() -> SurfaceProbe) -> String {
    let payload = match catch_unwind(AssertUnwindSafe(build)) {
        Err(p) => p,
        Ok(_) => panic!("a surface-less probe accepted a wash"),
    };
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .expect("named refusal")
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=base property wash and whole/state declarations refuse an unsupported surface with identical production diagnostics
#[test]
fn base_wash_refuses_the_same_target_with_the_same_message() {
    let state = refusal(|| {
        SurfaceProbe::default().hover_style(Style::default().with_wash(ColorRole::Primary))
    });
    let whole =
        refusal(|| SurfaceProbe::default().style(Style::default().with_wash(ColorRole::Primary)));
    let property = refusal(|| SurfaceProbe::default().wash(ColorRole::Primary));
    assert_eq!(property, state);
    assert_eq!(property, whole);
    assert!(property.contains("SurfaceProbe") && property.contains("background"));
}
// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=behavioural; mechanism=a supporting surface accepts and stores a base wash while an inheritable ink remains legal without a surface
#[test]
fn supported_wash_and_inherited_ink_still_accept_their_values() {
    let surface = SurfaceProbe {
        surface: true,
        ..Default::default()
    }
    .wash(ColorRole::Primary);
    assert!(surface.slots.base.unwrap().wash.is_some());
    let inherited = SurfaceProbe::default().color(ColorRole::Primary);
    assert!(inherited.slots.base.unwrap().color.is_some());
}
