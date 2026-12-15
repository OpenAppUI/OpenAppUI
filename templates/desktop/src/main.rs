#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use openapp::prelude::*;

const LOGO: AppAsset = openapp::app_asset!("app.logo", "assets/logo.svg");

fn main() -> Result<(), openapp::PlatformError> {
    let app = WidgetApp::new(|| {
        let count = Signal::new(0_i32);
        let label = {
            let count = count.clone();
            openapp::text!("Count: {}", count.get())
        };
        // Decoding stays fallible (the bytes are embedded, not validated): a
        // logo that fails to decode leaves a plain text button.
        let mut increment = button("Increment");
        if let Ok(icon) = LOGO.icon() {
            increment = increment.icon(icon);
        }
        increment
            .clicked()
            .listen(move |_| count.update(|n| *n += 1));
        WidgetApp::root(column().child(label).child(increment))
    })
    .with_app_id("APP_ID")?;
    let config = WindowConfig::default().title("APP_NAME").app_id("APP_ID");
    openapp::run_app(config, app)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_logo_decodes_in_an_independent_application() {
        assert!(LOGO.icon().is_ok());
        #[cfg(debug_assertions)]
        assert!(matches!(LOGO.image_source(), openapp::ImageSource::Path(_)));
        #[cfg(not(debug_assertions))]
        assert!(matches!(
            LOGO.image_source(),
            openapp::ImageSource::Bytes(_)
        ));
    }
}
