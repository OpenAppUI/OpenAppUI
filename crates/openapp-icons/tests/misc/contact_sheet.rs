//! Contact-sheet harness — the LOOK-at-the-pixels loop for glyph authors.
//!
//! Env-gated (the house pattern for artifact-dumping tests): set
//! `OPENAPP_ICONS_SHEET_DIR` to an output directory and run
//!
//! ```sh
//! OPENAPP_ICONS_SHEET_DIR=/tmp/openapp-icon-sheets \
//!   cargo test -p openapp-icons --test contact_sheet
//! ```
//!
//! For EVERY non-placeholder glyph it writes one labeled composite PNG at
//! `<dir>/<category>/<glyph-name>.png` (the filename is the label): a 2-row
//! by 4-column grid —
//!
//! - rows: 16px, 24px (both rendered at scale_factor 1.0);
//! - columns: light-untinted, light-tinted, dark-untinted, dark-tinted.
//!
//! Untinted renders black (usvg resolves `currentColor` at parse time —
//! DESIGN.md #5), so the dark-untinted cell is deliberately near-invisible;
//! the tinted cells are the theme-realistic view. `<dir>/README.txt`
//! documents the layout and `<dir>/MANIFEST.txt` lists what was rendered
//! and which placeholders were skipped. Without the env var the test is a
//! green no-op.

use std::fs;
use std::path::Path;

use openapp_paint::Color;

use openapp_icons::{owned_icon, shared_icon, svg_source, IconCategory, OpenIcon};

/// Theme-ish accent used for the tinted columns.
const TINT: Color = Color::rgba(0x3B, 0x82, 0xF6, 0xFF);
/// Light-background cell fill.
const LIGHT_BG: [u8; 3] = [0xF5, 0xF5, 0xF5];
/// Dark-background cell fill.
const DARK_BG: [u8; 3] = [0x1E, 0x1E, 0x1E];
/// Square cell edge (fits the 24px raster with breathing room).
const CELL: u32 = 40;
/// Rendered logical sizes, one per sheet row.
const SIZES: [f32; 2] = [16.0, 24.0];

fn category_dir(cat: IconCategory) -> &'static str {
    match cat {
        IconCategory::TextFormat => "text_format",
        IconCategory::Navigation => "navigation",
        IconCategory::Objects => "objects",
        IconCategory::UiChrome => "ui_chrome",
        IconCategory::MediaMisc => "media_misc",
    }
}

/// Alpha-blend an unpremultiplied RGBA raster onto an opaque RGB sheet cell.
fn blit_over(
    sheet: &mut [u8],
    sheet_w: u32,
    dst_x: u32,
    dst_y: u32,
    src: &[u8],
    src_w: u32,
    src_h: u32,
) {
    for sy in 0..src_h {
        for sx in 0..src_w {
            let s = ((sy * src_w + sx) * 4) as usize;
            let a = u32::from(src[s + 3]);
            if a == 0 {
                continue;
            }
            let d = (((dst_y + sy) * sheet_w + dst_x + sx) * 4) as usize;
            for c in 0..3 {
                let fg = u32::from(src[s + c]);
                let bg = u32::from(sheet[d + c]);
                sheet[d + c] = ((fg * a + bg * (255 - a) + 127) / 255) as u8;
            }
            // Sheet stays opaque.
            sheet[d + 3] = 0xFF;
        }
    }
}

#[test]
fn dump_contact_sheets() {
    let Some(dir) = std::env::var_os("OPENAPP_ICONS_SHEET_DIR") else {
        println!("contact_sheet: OPENAPP_ICONS_SHEET_DIR unset — skipping (green no-op)");
        return;
    };
    let root = std::path::PathBuf::from(dir);
    fs::create_dir_all(&root)
        .unwrap_or_else(|e| panic!("contact_sheet: cannot create {}: {e}", root.display()));

    // OPENAPP_ICONS_SHEET_SCALE (default 1.0) — the hi-DPI scale factor the
    // cells are rasterized at. 2.0 is the Retina-realistic view: the PNGs
    // carry 2x physical pixels for the same logical 16/24px glyph, exactly
    // what the framework renders on a 2x display.
    let scale: f32 = std::env::var("OPENAPP_ICONS_SHEET_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|s: &f32| s.is_finite() && *s >= 1.0 && *s <= 4.0)
        .unwrap_or(1.0);
    let cell: u32 = (f64::from(CELL) * f64::from(scale)).round() as u32;

    // Columns: (background, tinted?). Filename is the glyph label.
    let columns: [([u8; 3], bool); 4] = [
        (LIGHT_BG, false),
        (LIGHT_BG, true),
        (DARK_BG, false),
        (DARK_BG, true),
    ];
    let sheet_w = cell * columns.len() as u32;
    let sheet_h = cell * SIZES.len() as u32;

    let mut rendered: Vec<String> = Vec::new();
    let mut skipped: Vec<&str> = Vec::new();

    for &glyph in OpenIcon::ALL {
        if svg_source(glyph).is_empty() {
            skipped.push(glyph.name());
            continue;
        }

        // Shared parse-once resource for the untinted cells; `tint` is a
        // consuming builder, so the tinted cells use a fresh owned instance.
        let untinted = shared_icon(glyph);
        let tinted = owned_icon(glyph).tint(TINT);

        let mut sheet = vec![0u8; (sheet_w * sheet_h * 4) as usize];
        for (col, &(bg, use_tint)) in columns.iter().enumerate() {
            for (row, &size) in SIZES.iter().enumerate() {
                let x0 = col as u32 * cell;
                let y0 = row as u32 * cell;
                // Fill the cell background (opaque).
                for y in y0..y0 + cell {
                    for x in x0..x0 + cell {
                        let d = ((y * sheet_w + x) * 4) as usize;
                        sheet[d..d + 3].copy_from_slice(&bg);
                        sheet[d + 3] = 0xFF;
                    }
                }
                let resource: &openapp_paint::Icon = if use_tint { &tinted } else { &untinted };
                let (w, h, rgba) = resource
                    .rasterize_to_rgba_for_test(size, size, scale)
                    .unwrap_or_else(|| {
                        panic!(
                            "glyph `{}` failed to rasterize at {size}px @{scale}x",
                            glyph.name()
                        )
                    });
                blit_over(
                    &mut sheet,
                    sheet_w,
                    x0 + (cell - w) / 2,
                    y0 + (cell - h) / 2,
                    &rgba,
                    w,
                    h,
                );
            }
        }

        let cat_dir = root.join(category_dir(glyph.category()));
        fs::create_dir_all(&cat_dir)
            .unwrap_or_else(|e| panic!("contact_sheet: cannot create {}: {e}", cat_dir.display()));
        let out = cat_dir.join(format!("{}.png", glyph.name()));
        {
            let __w606_input_0 = &out;
            let __w606_input_1 = sheet_w;
            let __w606_input_2 = sheet_h;
            let __w606_input_3 = &sheet;
            let path: &Path = __w606_input_0;
            let w: u32 = __w606_input_1;
            let h: u32 = __w606_input_2;
            let rgba: &[u8] = __w606_input_3;
            openapp_paint::test_support::golden::write_png(path, w, h, rgba)
                .expect("contact sheet png");
        };
        rendered.push(format!(
            "{}/{}",
            category_dir(glyph.category()),
            glyph.name()
        ));
    }

    fs::write(
        root.join("README.txt"),
        "openapp-icons contact sheets\n\
         ============================\n\
         One PNG per authored glyph at <category>/<glyph-name>.png (the filename is the\n\
         label). Grid layout per PNG:\n\
         \n\
         rows    : 16px (top), 24px (bottom), at OPENAPP_ICONS_SHEET_SCALE (default 1.0)\n\
         columns : light-untinted | light-tinted | dark-untinted | dark-tinted\n\
         \n\
         Untinted renders BLACK (usvg resolves currentColor at parse time), so the\n\
         dark-untinted cell is expected to be near-invisible; judge dark-mode looks by\n\
         the tinted column. Tint is #3B82F6.\n",
    )
    .expect("contact_sheet: write README.txt");

    fs::write(
        root.join("MANIFEST.txt"),
        format!(
            "rendered {} glyph sheet(s):\n{}\n\nskipped {} unauthored placeholder(s):\n{}\n",
            rendered.len(),
            rendered.join("\n"),
            skipped.len(),
            skipped.join("\n"),
        ),
    )
    .expect("contact_sheet: write MANIFEST.txt");

    println!(
        "contact_sheet: wrote {} sheet(s) to {} ({} placeholder(s) skipped)",
        rendered.len(),
        root.display(),
        skipped.len()
    );
}
