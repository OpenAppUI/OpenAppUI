#![allow(dead_code)]
use openapp_geo::Size;
use openapp_widget::{Runtime, Widget};

pub fn mounted<W: Widget + 'static>(build: impl FnOnce() -> W) -> Runtime {
    mounted_in(81, build)
}
pub fn mounted_in<W: Widget + 'static>(window: u64, build: impl FnOnce() -> W) -> Runtime {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(openapp_platform::WindowId::from_raw(
        std::num::NonZeroU64::new(window).unwrap(),
    ));
    let body = rt.scope_run(build);
    let (id, _) = openapp_widget::build_arena::paint_build(|| rt.insert_dyn_scoped(Box::new(body)));
    rt.set_root(id);
    rt.layout(Size {
        width: 900.,
        height: 500.,
    });
    rt
}

pub fn canvas_bounds(
    rt: &Runtime,
    name: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| {
            rt.arena().get(*id).is_some_and(|w| {
                w.accessibility()
                    .is_some_and(|a| a.name.as_deref() == Some(name))
            })
        })
        .unwrap()
        .1
}
#[cfg(feature = "skia")]
pub fn capture(rt: &mut Runtime, name: &str) -> Vec<u8> {
    let surface = skia_safe::surfaces::raster_n32_premul((900, 500)).unwrap();
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    for _ in 0..3 {
        rt.tick(
            &[],
            Size {
                width: 900.,
                height: 500.,
            },
            &mut painter,
        );
    }
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (900, 500),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0; 900 * 500 * 4];
    assert!(surface.read_pixels(&info, &mut rgba, 900 * 4, (0, 0)));
    if let Some(dir) = std::env::var_os("OPENAPP_EDITOR_CAPTURE_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let png = surface
            .image_snapshot()
            .encode(None, skia_safe::EncodedImageFormat::PNG, None)
            .unwrap();
        std::fs::write(
            std::path::PathBuf::from(dir).join(format!("{name}.png")),
            png.as_bytes(),
        )
        .unwrap();
    }
    rgba
}

pub fn object_rect(rt: &Runtime, canvas: &str, key: u64) -> [f32; 4] {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, _)| {
            let arena = rt.arena();
            let w = arena.get(id)?;
            if w.accessibility()?.name.as_deref() != Some(canvas) {
                return None;
            }
            w.accessibility_items()?
                .items
                .into_iter()
                .find(|item| item.key == key)?
                .rect
        })
        .unwrap()
}
/// Restore global preferences even if a native layout assertion fails.
pub struct PreferencesReset(openapp_style::AccessibilityPreferences);
impl PreferencesReset {
    pub fn large_text() -> Self {
        let old = openapp_style::AccessibilityPreferences::system_snapshot();
        let mut large = old;
        large.text_scale = 2.;
        openapp_style::AccessibilityPreferences::set_system_for_test(large);
        Self(old)
    }
}
impl Drop for PreferencesReset {
    fn drop(&mut self) {
        openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
    }
}
