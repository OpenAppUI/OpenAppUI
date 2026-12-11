//! Test-local capture of the exact existing golden surface. Comparison
//! failures are collected so every frame is captured, then enforced together.
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::Painter;

#[derive(Default)]
pub(super) struct GoldenBatch {
    errors: Vec<String>,
}

impl GoldenBatch {
    /// Compare `paint`'s render of a transparent `width`×`height` canvas with
    /// its goldens (the CPU golden and, where the build has the compositor, its
    /// GPU twin). `paint` runs once per renderer, plus once more for the CPU
    /// capture under `OPENAPP_W405_CAPTURE_DIR`.
    pub(super) fn check(
        &mut self,
        name: &str,
        (width, height): (u32, u32),
        mode: GoldenMode,
        mut paint: impl FnMut(&mut dyn Painter),
    ) {
        if let Some(root) = std::env::var_os("OPENAPP_W405_CAPTURE_DIR") {
            let info = skia_safe::ImageInfo::new_n32_premul((width as i32, height as i32), None);
            let surface =
                skia_safe::surfaces::raster(&info, None, None).expect("golden capture surface");
            let mut painter = build_test_painter(surface);
            paint(&mut painter);
            let mut surface = drain_test_painter(painter).expect("golden capture surface");
            dump(&root, name, &mut surface);
        }
        if let Err(error) = assert_painted_goldens(name, (width, height), mode, paint) {
            self.errors.push(format!("{name}: {error}"));
        }
    }

    pub(super) fn finish(self) {
        assert!(
            self.errors.is_empty(),
            "golden verdicts failed:\n{}",
            self.errors.join("\n")
        );
    }
}

fn dump(root: &std::ffi::OsStr, name: &str, surface: &mut skia_safe::Surface) {
    let (width, height) = (surface.width(), surface.height());
    assert!(
        width > 0 && height > 0,
        "golden capture must have positive dimensions"
    );
    let row_bytes = width as usize * 4;
    let mut rgba = vec![0; height as usize * row_bytes];
    // Match golden::surface_to_rgba exactly, including its explicit alpha mode.
    let info = skia_safe::ImageInfo::new(
        (width, height),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "golden capture read_pixels"
    );
    let path = std::path::PathBuf::from(root)
        .join("goldens")
        .join(format!("{name}.png"));
    std::fs::create_dir_all(path.parent().expect("capture parent"))
        .expect("create capture directory");
    let file = std::fs::File::create(&path).expect("create golden capture");
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("capture PNG header");
    writer.write_image_data(&rgba).expect("capture PNG pixels");
    writer.finish().expect("finish capture PNG");
    let metadata = serde_json::json!({
        "golden": name, "width": width, "height": height,
        "color_type": "RGBA8888", "alpha_type": "Premul",
    });
    std::fs::write(
        path.with_extension("json"),
        serde_json::to_vec_pretty(&metadata).expect("capture metadata"),
    )
    .expect("write capture metadata");
    eprintln!(
        "[w4-05 capture] {} ({width}x{height}, RGBA8888 Premul)",
        path.display()
    );
}
