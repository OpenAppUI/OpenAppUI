//! **Card api-tuning-consts — the palette's results viewport cap is a builder
//! door.** `MAX_VISIBLE_RESULT_ROWS` (a published `usize` 10) is gone;
//! `CommandPalette::visible_rows(n)` sets how many result rows show before the
//! list scrolls, default 10. The cap is read off the PUBLISHED results list box:
//! with twelve matches it shows ten rows by default and three under
//! `visible_rows(3)` — seven row pitches shorter — and `0` reads as `1`.

#![forbid(unsafe_code)]

use crate::common::on_main;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::CommandPalette;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};

fn items() -> Vec<String> {
    (0..12).map(|i| format!("command {i}")).collect()
}

fn listbox_height(configure: fn(CommandPalette<String>) -> CommandPalette<String>) -> f32 {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            openapp_widgets::column().child(configure(
                openapp_widgets::command_palette::<String>(Signal::new(true))
                    .items(Signal::new(items())),
            )),
        )
    });
    let mut h: HeadlessHarness<WidgetApp> = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..4 {
        let _ = h.tick();
    }
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.node.role == AxRole::ListBox)
        .and_then(|hit| hit.bounds)
        .map(|b| b.size.height)
        .expect("the results list box is published with bounds")
}

#[test]
fn visible_rows_caps_the_results_viewport() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let pitch = openapp_style::defaults::row_pitch(
            openapp_style::TypeScale::baseline().body,
            &openapp_style::Density::regular(),
        );
        let stock = listbox_height(|p| p);
        let ten = listbox_height(|p| p.visible_rows(10));
        let three = listbox_height(|p| p.visible_rows(3));
        assert_eq!(stock, ten, "the default cap is 10 rows");
        assert!(
            (stock - three - 7.0 * pitch).abs() < 0.01,
            "visible_rows(3) shows seven fewer rows: {stock} - {three} != 7 × {pitch}"
        );
        assert_eq!(
            listbox_height(|p| p.visible_rows(0)),
            listbox_height(|p| p.visible_rows(1)),
            "0 reads as 1"
        );
        assert!(
            listbox_height(|p| p.visible_rows(20)) > stock,
            "a cap above the stock 10 shows all twelve matches"
        );
    });
}
