//! PR #228 review note 6: `form_field` must not change how an existing field
//! lays out or paints. Validation presentation once wrapped every control in a
//! bordered container whose "valid" colour was a raw transparent literal; the
//! wrapper itself re-placed the control (a non-root container cross-fills and
//! centres its body). The control stays a direct column child, so a field —
//! valid or invalid — paints exactly the composition `form_field` built before
//! validation presentation existed: label, control, help, error paragraph with
//! the `Sm` gap. Invalidity is the visible error paragraph plus the semantic
//! invalid state on the control (pinned by behav_2 / behav_18's AX tests).
use crate::common::mount::{mount, MountSpec};
use openapp_geo::Size;
use openapp_signals::{ReadSignal, Signal};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{SpacingStep, Theme};
use openapp_test_worker::on_main;
use openapp_widget::Widget;
use openapp_widgets::{column, form_field, text, text_field_bound, FieldValidation};

const VIEW: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn control() -> impl Widget + 'static {
    text_field_bound(Signal::new("Ada".to_owned())).build()
}

/// The composition `form_field` built before PR #228: the control is a direct
/// column child, with no wrapper container around it.
fn pre_validation_shape(error: ReadSignal<String>) -> impl Widget + 'static {
    column()
        .gap(SpacingStep::Sm)
        .child(text("Name"))
        .child(control())
        .child(text(error))
}

/// The settled framebuffer (light theme, unit scale) of the tree `build`
/// constructs inside the app's build session.
fn frame<W: Widget + 'static>(build: impl FnOnce() -> W) -> Vec<u8> {
    let _theme = force_system_theme_for_test(Theme::light());
    let mut harness = mount(MountSpec::new(VIEW), build);
    let _ = harness.now();
    for _ in 0..3 {
        let _ = harness.tick();
    }
    harness.framebuffer_rgba()
}

fn differing_pixels(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len(), "framebuffers of one viewport");
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count()
}

#[test]
fn valid_form_field_paints_exactly_the_pre_validation_composition() {
    let (reference, field) = on_main(|| {
        let reference = frame(|| pre_validation_shape(Signal::new(String::new()).read_only()));
        let field = frame(|| {
            form_field(
                "Name",
                None,
                Signal::new(String::new()).read_only(),
                control(),
            )
        });
        (reference, field)
    });
    let differing = differing_pixels(&reference, &field);
    assert_eq!(
        differing, 0,
        "a valid form_field must paint pixel-identical to the composition without \
         validation presentation (no wrapper, no inset); {differing} pixels differ"
    );
}

#[test]
fn invalid_form_field_moves_nothing_and_adds_no_wrapper_ink() {
    let (reference, field) = on_main(|| {
        let error = Signal::new("Required".to_owned()).read_only();
        let reference = frame({
            let error = error.clone();
            move || pre_validation_shape(error)
        });
        let field = frame(move || form_field("Name", None, FieldValidation::new(error), control()));
        (reference, field)
    });
    let differing = differing_pixels(&reference, &field);
    assert_eq!(
        differing, 0,
        "an invalid form_field must paint the same label, control and visible error \
         paragraph as the unwrapped composition — no re-placed control and no raw-colour \
         wrapper ink; {differing} pixels differ"
    );
}
