//! A toolbar centres its children in the band on whole pixel rows: a child
//! shorter than the band by an odd number of pixels starts on a whole pixel
//! too, so its borders and icons are drawn as rasterised, not smeared across
//! two rows.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::{button, number_field, text, toolbar};
use openapp_widgets_testkit::MountSpec;

/// The y origin of every direct child of the mounted toolbar, with its type.
fn child_rows(bar_height: Option<f32>) -> Vec<(String, f32, f32)> {
    let app = WidgetApp::new(move || {
        let bar = toolbar()
            .child(button("Run"))
            .child(text("Label"))
            .child(number_field(openapp_signals::Signal::new(Some(1_i64))).width(120.));
        // In a column the band keeps its own height (the stock pitch, or
        // the declared one) instead of filling the window.
        WidgetApp::root(openapp_widgets::column().child(match bar_height {
            Some(height) => bar.bar_height(height),
            None => bar,
        }))
    });
    let mut h = MountSpec::new(Size {
        width: 500.0,
        height: 200.0,
    })
    .install(app);
    h.tick_until_presented();
    let runtime = h.app().runtime(WindowId::MAIN).expect("main window");
    let root = runtime
        .descendants(runtime.root().expect("a mounted root"))
        .into_iter()
        .find(|id| {
            runtime
                .arena()
                .get(*id)
                .is_some_and(|widget| widget.type_name() == "Toolbar")
        })
        .expect("the toolbar is mounted");
    let band = h.widget_bounds(root).expect("the toolbar is laid out");
    let mut children = Vec::new();
    if let Some(bar) = runtime.arena().get(root) {
        bar.children(&mut children);
    }
    children
        .into_iter()
        .filter_map(|id| {
            let name = runtime.arena().get(id)?.type_name().to_owned();
            let rect = h.widget_bounds(id)?;
            (rect.size.height > 0.0).then_some((
                name,
                rect.origin.y,
                band.size.height - rect.size.height,
            ))
        })
        .collect()
}

#[test]
fn a_child_shorter_than_the_band_starts_on_a_whole_pixel_row() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        // The stock band and two declared ones (an odd and an even height):
        // whatever the slack, no child starts between two pixel rows.
        for bar_height in [None, Some(41.0), Some(48.0)] {
            let rows = child_rows(bar_height);
            assert!(
                rows.iter().any(|(_, _, slack)| *slack > 0.0),
                "the fixture needs a child shorter than its band ({bar_height:?}): {rows:?}"
            );
            let between: Vec<_> = rows.iter().filter(|(_, y, _)| y.fract() != 0.0).collect();
            assert!(
                between.is_empty(),
                "toolbar children between two pixel rows (bar height {bar_height:?}): {between:?}"
            );
        }
    });
}
