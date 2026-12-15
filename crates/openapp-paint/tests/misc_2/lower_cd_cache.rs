use openapp_paint::{Image, ImageCache, ImageHash, ImageSource};
fn key(n: u8) -> ImageHash {
    ImageHash::from_source(&ImageSource::Bytes(std::sync::Arc::from([n])))
}
fn image(w: u32, h: u32) -> Image {
    Image::from_encoded_bytes(&openapp_paint::test_support::fixtures::sample_png_bytes(
        w,
        h,
        [0, 0, 0, 255],
    ))
    .unwrap()
}
#[test]
fn lower_cd_image_cache_weight_lru_zero_and_overweight() {
    let mut cache = ImageCache::new(16);
    cache.get_or_decode(key(0), || Ok(image(1, 2))).unwrap();
    cache.get_or_decode(key(1), || Ok(image(2, 1))).unwrap();
    cache
        .get_or_decode(key(0), || panic!("promotion must hit"))
        .unwrap();
    cache.get_or_decode(key(2), || Ok(image(1, 1))).unwrap();
    assert_eq!(cache.held_bytes(), 12);
    cache
        .get_or_decode(key(0), || panic!("MRU must survive"))
        .unwrap();
    cache.get_or_decode(key(1), || Ok(image(2, 1))).unwrap();
    assert_eq!(cache.miss_count(), 4);
    let held = cache.held_bytes();
    for _ in 0..2 {
        assert_eq!(
            cache
                .get_or_decode(key(9), || Ok(image(3, 2)))
                .unwrap()
                .width(),
            3
        );
    }
    assert_eq!(cache.held_bytes(), held);
    assert_eq!(cache.miss_count(), 6);
    let mut zero = ImageCache::new(0);
    for _ in 0..2 {
        zero.get_or_decode(key(0), || Ok(image(1, 1))).unwrap();
    }
    assert!(zero.is_empty());
    assert_eq!(zero.miss_count(), 2);
}
#[test]
fn lower_cd_app_budget_is_clamped_and_applies_to_new_caches() {
    use openapp_paint::*;
    // App configuration is process-wide; isolate it from concurrent painter tests.
    if !openapp_env::env_flag("OPENAPP_LOWER_CD_BUDGET_CHILD", openapp_env::Default::Off) {
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "lower_cd_cache::lower_cd_app_budget_is_clamped_and_applies_to_new_caches"
            ])
            .env("OPENAPP_LOWER_CD_BUDGET_CHILD", "1")
            .status()
            .unwrap()
            .success());
        return;
    }
    let old = ImageCache::default().budget_bytes();
    assert_eq!(
        set_image_cache_budget_bytes(usize::MAX),
        MAX_IMAGE_CACHE_BUDGET_BYTES
    );
    assert_eq!(
        ImageCache::default().budget_bytes(),
        MAX_IMAGE_CACHE_BUDGET_BYTES
    );
    assert_eq!(
        ImageCache::new(usize::MAX).budget_bytes(),
        MAX_IMAGE_CACHE_BUDGET_BYTES
    );
    set_image_cache_budget_bytes(0);
    assert_eq!(ImageCache::default().budget_bytes(), 0);
    set_image_cache_budget_bytes(old);
    assert_eq!(PaintCacheConfig::with_capacity(0).paragraph_capacity, 0);
    assert_eq!(DEFAULT_IMAGE_CACHE_BUDGET_BYTES, 256 * 1024 * 1024);
}
#[test]
fn lower_cd_hex_writer_roundtrips_all_channels() {
    for c in [
        openapp_paint::Color::rgba(0, 1, 15, 16),
        openapp_paint::Color::rgba(255, 128, 64, 32),
    ] {
        assert_eq!(openapp_paint::Color::from_hex(&c.to_hex(true)), Ok(c));
        assert_eq!(
            openapp_paint::Color::from_hex(&c.to_hex(false)),
            Ok(openapp_paint::Color::rgb(c.r(), c.g(), c.b()))
        );
    }
}

#[test]
fn lower_cd_snap_passthrough_and_fractional_widths() {
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(openapp_paint::snap::snap_edge(-2.5, scale), -2.5);
        assert_eq!(
            openapp_paint::snap::snap_fill_extent(2.5, 0.25, scale),
            (2.5, 0.25)
        );
    }
    assert_eq!(openapp_paint::snap::snap_edge(-2.5, 1.0), -3.0);
    assert_eq!(
        openapp_paint::snap::snap_fill_extent(2.5, 0.25, 2.0),
        (2.5, 0.5)
    );
}

#[test]
fn lower_cd_damage_bounds_match_geometry_fold() {
    let rects = [
        openapp_geo::Rect::new(1.0, 2.0, 3.0, 4.0),
        openapp_geo::Rect::new(20.0, 30.0, 5.0, 6.0),
    ];
    let mut damage = openapp_paint::DamageSet::new((1000, 1000));
    for rect in rects {
        damage.add(rect);
    }
    assert_eq!(damage.bounding_rect(), openapp_geo::Rect::union_all(rects));
}
