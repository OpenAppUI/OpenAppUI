//! BEHAVIORAL witness — `Icon: Clone` has SHARED-handle semantics.
//!
//! `Icon` clones share the parsed `usvg::Tree` and the raster LRU via `Rc`
//! (the `MapTreeModel: Clone` precedent), while the per-icon values (the
//! rendering intent via `tint`, `semantic_name`) stay per-clone values. Consumers rely on
//! both halves: a per-cell template (`ColumnView::cell_template`) captures
//! pre-built icons and hands out one clone per cell, expecting (a) NO re-parse
//! per cell and (b) the raster minted through any handle to be hit by every
//! other handle — while (c) restyling one clone must never restyle a sibling.
//!
//! Band-aid-immune: (a)/(b) read the REAL shared production cache through
//! `raster_cache_len_for_test` on BOTH handles after rasterizing through ONE;
//! a value-cloned (unshared) cache re-REDs the sibling-side assertion because
//! its count stays 0. (c) reads the effective-tint outcome through the real
//! rasterize path: if `tint` leaked through the shared handle, the original's
//! pixels would change colour with the clone's.

use openapp_paint::{Color, Icon};

const SVG: &str = r##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect x="4" y="4" width="16" height="16" fill="#000"/></svg>"##;

/// (a) + (b): a raster minted through one handle is resident through the other.
#[test]
fn clone_shares_the_raster_cache() {
    let original = Icon::template(SVG).expect("fixture SVG parses");
    let clone = original.clone();

    assert_eq!(original.raster_cache_len_for_test(), 0);
    assert_eq!(clone.raster_cache_len_for_test(), 0);

    // Rasterize through the CLONE only.
    let px = clone.rasterize_to_rgba_for_test(16.0, 16.0, 1.0);
    assert!(px.is_some(), "fixture must rasterize");

    // The ORIGINAL handle sees the minted raster — the cache is shared, not
    // value-copied at clone time.
    assert_eq!(
        original.raster_cache_len_for_test(),
        1,
        "Icon::clone must SHARE the raster cache (Rc), not copy it — a \
         value-cloned cache leaves the sibling handle at 0 entries and every \
         clone re-rasterizes from scratch"
    );
}

/// (c): tinting a clone never restyles the original (knobs are per-clone).
#[test]
fn clone_tint_does_not_leak_into_the_original() {
    let original = Icon::template(SVG).expect("fixture SVG parses");
    let tinted = original.clone().tint(Color::rgb(0xFF, 0x00, 0x00));

    let (ow, _oh, orig_px) = original
        .rasterize_to_rgba_for_test(16.0, 16.0, 1.0)
        .expect("original rasterizes");
    let (tw, _th, tinted_px) = tinted
        .rasterize_to_rgba_for_test(16.0, 16.0, 1.0)
        .expect("tinted clone rasterizes");

    // Center pixel of the filled rect: authored black on the original, red on
    // the tinted clone. RGBA stride 4, row-major.
    let center = ((ow / 2) * ow + ow / 2) as usize * 4;
    assert_eq!(ow, tw, "both rasters share the requested device size");
    let orig_rgb = &orig_px[center..center + 3];
    let tinted_rgb = &tinted_px[center..center + 3];
    assert_eq!(
        orig_rgb,
        &[0x00, 0x00, 0x00][..],
        "the original must keep its authored (untinted) ink — a shared tint \
         knob would repaint it with the clone's tint"
    );
    assert_eq!(
        tinted_rgb,
        &[0xFF, 0x00, 0x00][..],
        "the tinted clone must apply its own tint"
    );
}

/// (d): tinting a clone never EVICTS its siblings' rasters. The cache key
/// already carries the effective ink, so a tinted clone's rasters coexist with
/// the untinted ones in the shared cache; clearing the shared cache on `tint`
/// threw away every sibling's work (a shared `openapp_icons::shared_icon(g)` handle,
/// a per-cell template's clones).
#[test]
fn tinting_a_clone_keeps_the_siblings_rasters() {
    let original = Icon::template(SVG).expect("fixture SVG parses");
    let _ = original
        .rasterize_to_rgba_for_test(16.0, 16.0, 1.0)
        .expect("original rasterizes");
    assert_eq!(original.raster_cache_len_for_test(), 1);

    let tinted = original.clone().tint(Color::rgb(0xFF, 0x00, 0x00));
    assert!(
        original.raster_cache_contains_for_test(16.0, 16.0, 1.0),
        "tinting a clone evicted the original's raster from the shared cache"
    );

    // The tinted clone mints its own raster beside it; both stay resident.
    let _ = tinted
        .rasterize_to_rgba_for_test(16.0, 16.0, 1.0)
        .expect("tinted clone rasterizes");
    assert_eq!(
        original.raster_cache_len_for_test(),
        2,
        "the shared cache holds the untinted and the tinted raster side by side"
    );
    assert!(original.raster_cache_contains_for_test(16.0, 16.0, 1.0));
    assert!(tinted.raster_cache_contains_for_test(16.0, 16.0, 1.0));
}
