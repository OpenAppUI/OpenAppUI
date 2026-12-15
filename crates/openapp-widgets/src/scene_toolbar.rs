//! Optional standard controls for the existing SceneView command owner.
use crate::Accessible;
use openapp_scene::{ScenePixelUnit, SceneViewHandle, SceneViewMode, Zoom};
use openapp_signals::MaybeSignal;
use openapp_signals::Signal;
use openapp_widget::Sizable;

/// Compose standard viewing commands with the existing Toolbar and its native
/// overflow/keyboard behavior. Camera commands share the scene's retained handle.
/// Current logical zoom is shown live; the numeric command field accepts a new
/// percentage on Enter or blur, then clears. It never overwrites provisional
/// spelling or IME in response to an external camera update.
/// Canvas viewing keys are enabled by `scene_view` / `ImageWidget::into_scene`;
/// ordinary native toolbar buttons also remain keyboard-operable.
pub fn scene_toolbar(handle: SceneViewHandle) -> crate::Toolbar {
    let mut buttons = Vec::new();
    for (key, command) in [
        ("scene-fit", 0),
        ("scene-logical-size", 1),
        ("scene-device-size", 2),
        ("editor-zoom-in", 3),
        ("editor-zoom-out", 4),
        ("scene-rotate-left", 5),
        ("scene-rotate-right", 6),
        ("scene-reset-rotation", 7),
    ] {
        let button =
            crate::button(crate::canvas_editor::tr(key)).variant(crate::ButtonVariant::Toolbar);
        let h = handle.clone();
        button.clicked().listen(move |_| {
            let center = h.viewport_center();
            match command {
                0 => {
                    h.fit_content(16.);
                }
                1 => {
                    h.actual_size(ScenePixelUnit::Logical);
                }
                2 => {
                    h.actual_size(ScenePixelUnit::Device);
                }
                3 => h.zoom_at(center, 1.25),
                4 => h.zoom_at(center, 0.8),
                5 => h.rotate_at(center, -std::f32::consts::FRAC_PI_2),
                6 => h.rotate_at(center, std::f32::consts::FRAC_PI_2),
                _ => h.reset_rotation(),
            }
        });
        buttons.push(button);
    }
    let mut bar = crate::toolbar().child(buttons.remove(0));
    let status = handle.clone();
    bar = bar.child(crate::text(MaybeSignal::computed(move || {
        let percent =
            (f64::from(status.viewport_signal().get().zoom().get()) * 10000.).round() / 100.;
        let mode = match status.view_mode_signal().get() {
            SceneViewMode::FitContent => crate::bundled_i18n::tr!("scene-mode-fit").into_owned(),
            SceneViewMode::FitWidth => crate::bundled_i18n::tr!("preview-fit-width").into_owned(),
            SceneViewMode::Manual => crate::bundled_i18n::tr!("scene-mode-manual").into_owned(),
            SceneViewMode::ActualSize(ScenePixelUnit::Logical) => {
                crate::bundled_i18n::tr!("scene-logical-size").into_owned()
            }
            SceneViewMode::ActualSize(ScenePixelUnit::Device) => {
                crate::bundled_i18n::tr!("scene-device-size").into_owned()
            }
        };
        crate::bundled_i18n::tr!("scene-zoom-status", mode = mode, percent = percent).into_owned()
    })));
    let requested = Signal::new(None::<f32>);
    let number = crate::number_field(requested.clone())
        .min(handle.zoom_bounds().min() * 100.)
        .max(handle.zoom_bounds().max() * 100.)
        .step(10.)
        .precision(2)
        .scroll_to_step(false)
        .placeholder(crate::bundled_i18n::tr!("scene-set-zoom").into_owned())
        .accessibility_label(crate::bundled_i18n::tr!("scene-set-zoom").into_owned())
        .width(140.);
    number.submitted().listen(move |value| {
        if let Some(percent) = value {
            handle.set_zoom(
                handle.viewport_center(),
                Zoom::clamped(*percent / 100., handle.zoom_bounds()),
            );
            requested.set_if_changed(None);
        }
    });
    bar = bar.child(number);
    for button in buttons {
        bar = bar.child(button);
    }
    bar
}
