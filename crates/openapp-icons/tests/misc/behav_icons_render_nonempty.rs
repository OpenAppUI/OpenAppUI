//! Behavioral floor for every AUTHORED glyph: it must construct through the
//! public `shared_icon()` accessor (i.e. its embedded SVG parses) and rasterize
//! with actual ink (not fully transparent) at both 16px and 24px.
//!
//! Unauthored placeholders (empty-string SVG source) are SKIPPED with a
//! count — this test is green on the all-placeholder skeleton and stays
//! green as glyphs land one by one. The zero-placeholder merge gate is the
//! separate `redx_icons_complete.rs`.

use openapp_icons::{shared_icon, svg_source, OpenIcon};

#[test]
fn every_authored_glyph_parses_and_rasterizes_with_ink() {
    let mut skipped_placeholders: Vec<&str> = Vec::new();
    let mut checked = 0usize;

    for &glyph in OpenIcon::ALL {
        if svg_source(glyph).is_empty() {
            skipped_placeholders.push(glyph.name());
            continue;
        }

        // Constructing through the PUBLIC cached accessor (not a bypass)
        // proves the parse; a second call must hit the cache (same Rc).
        let resource = shared_icon(glyph);
        assert!(
            std::rc::Rc::ptr_eq(&resource, &shared_icon(glyph)),
            "glyph `{}`: second shared_icon() call re-parsed instead of hitting the cache",
            glyph.name()
        );

        for size in [16.0f32, 24.0f32] {
            let (w, h, rgba) = resource
                .rasterize_to_rgba_for_test(size, size, 1.0)
                .unwrap_or_else(|| {
                    panic!("glyph `{}` failed to rasterize at {size}px", glyph.name())
                });
            assert_eq!(
                (w, h),
                (size as u32, size as u32),
                "glyph `{}`: unexpected raster extent at {size}px",
                glyph.name()
            );
            let ink_pixels = rgba.chunks_exact(4).filter(|px| px[3] > 0).count();
            assert!(
                ink_pixels > 0,
                "glyph `{}` rasterized fully transparent at {size}px — the SVG parses but \
                 draws nothing the v0.1 walker supports (gradient/pattern paint? clip-path? \
                 see DESIGN.md)",
                glyph.name()
            );
        }
        checked += 1;
    }

    println!(
        "behav_icons_render_nonempty: checked {checked} authored glyphs; skipped {} \
         unauthored placeholders{}",
        skipped_placeholders.len(),
        if skipped_placeholders.is_empty() {
            String::new()
        } else {
            format!(" ({})", skipped_placeholders.join(", "))
        }
    );
}
