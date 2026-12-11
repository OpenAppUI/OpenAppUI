//! w7-09: capacity zero builds usable values every time but retains none.
use openapp_paint::{
    Color, EffectCache, EffectKey, GradientCache, GradientKey, LinearGradient, Shadow, ShadowCache,
    ShadowKey, ShadowRaster,
};
fn gradient() -> LinearGradient {
    LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(10.0, 0.0),
        vec![(0.0, Color::rgb(255, 0, 0)), (1.0, Color::rgb(0, 0, 255))],
    )
}
fn shader() -> Option<skia_safe::Shader> {
    use skia_safe::{gradient, Color4f, Point, TileMode};
    let colors = [
        Color4f::new(1.0, 0.0, 0.0, 1.0),
        Color4f::new(0.0, 0.0, 1.0, 1.0),
    ];
    let colors = gradient::Colors::new(&colors[..], None, TileMode::Clamp, None);
    let gradient = gradient::Gradient::new(colors, gradient::Interpolation::default());
    gradient::shaders::linear_gradient(
        (Point::new(0.0, 0.0), Point::new(10.0, 0.0)),
        &gradient,
        None,
    )
}
fn raster() -> ShadowRaster {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    ShadowRaster::for_test(surface.image_snapshot(), 0.0, 0.0, 1.0, 1.0)
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the actual gradient cache builds a usable shader twice at capacity zero with no retained entry or hit
#[test]
fn gradient_capacity_zero_never_retains_a_shader() {
    let mut cache = GradientCache::new(0);
    let mut builds = 0;
    for _ in 0..2 {
        assert!(cache
            .get_or_build_for_test(GradientKey::from_linear(&gradient()), || {
                builds += 1;
                shader()
            })
            .is_some());
    }
    assert_eq!(
        (builds, cache.len(), cache.hit_count(), cache.miss_count()),
        (2, 0, 0, 2)
    );
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the actual effect cache compiles usable effects twice at capacity zero with no retained entry or hit
#[test]
fn effect_capacity_zero_never_retains_a_compiled_effect() {
    const SOURCE: &str = "half4 main(float2 p) { return half4(1.0, 0.0, 0.0, 1.0); }";
    let mut cache = EffectCache::new(0);
    let mut builds = 0;
    for _ in 0..2 {
        assert!(cache
            .get_or_compile_for_test(EffectKey::from_source(SOURCE), || {
                builds += 1;
                skia_safe::RuntimeEffect::make_for_shader(SOURCE, None)
            })
            .is_some());
    }
    assert_eq!(
        (builds, cache.len(), cache.hit_count(), cache.miss_count()),
        (2, 0, 0, 2)
    );
}
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the actual shadow cache builds usable rasters twice at capacity zero with no retained entry or hit
#[test]
fn shadow_capacity_zero_never_retains_a_raster() {
    let mut cache = ShadowCache::new(0);
    let mut builds = 0;
    for _ in 0..2 {
        assert!(cache
            .get_or_build(ShadowKey::build(&Shadow::NONE, 1.0, 1, [0.0, 0.0]), || {
                builds += 1;
                Some(raster())
            })
            .is_some());
    }
    assert_eq!(
        (builds, cache.len(), cache.hit_count(), cache.miss_count()),
        (2, 0, 0, 2)
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=the canonical byte math pins midpoint rounding, alpha/transparent compositing, WCAG reference values and the higher-contrast pole
#[test]
fn canonical_color_value_table() {
    let black = Color::rgb(0, 0, 0);
    let white = Color::rgb(255, 255, 255);
    assert_eq!(black.mix(white, 0.5), Color::rgb(128, 128, 128));
    assert_eq!(
        Color::rgba(10, 20, 30, 0).mix(Color::rgba(11, 21, 31, 255), 0.5),
        Color::rgba(11, 21, 31, 128)
    );
    assert_eq!(black.mix(white, -1.0), black);
    assert_eq!(black.mix(white, 2.0), white);
    assert_eq!(black.mix(white, f32::NAN), black);
    let first = Color::rgba(100, 110, 120, 130);
    let last = Color::rgba(150, 160, 170, 180);
    assert_eq!(first.mix(last, -1.0), first);
    assert_eq!(first.mix(last, 2.0), last);
    assert_eq!(first.mix(last, f32::NAN), first);
    assert_eq!(
        Color::rgba(255, 0, 0, 128).over(Color::rgb(0, 0, 255)),
        Color::rgb(128, 0, 127)
    );
    assert_eq!(Color::rgba(1, 2, 3, 0).over(white), white);
    assert_eq!(
        Color::rgba(12, 24, 48, 128).over(Color::rgba(99, 88, 77, 0)),
        Color::rgba(12, 24, 48, 128)
    );
    assert!((black.luminance() - 0.0).abs() < 1e-12);
    assert!((white.luminance() - 1.0).abs() < 1e-12);
    assert!((black.contrast_against(white) - 21.0).abs() < 1e-12);
    assert!((Color::rgb(128, 128, 128).luminance() - 0.21586050011389926).abs() < 1e-12);
    assert_eq!(Color::rgb(128, 128, 128).pole(), black);
    assert_eq!(Color::rgb(119, 119, 119).pole(), black);
    assert_eq!(
        (Color::AA_TEXT_CONTRAST, Color::AA_GRAPHIC_CONTRAST),
        (4.5, 3.0)
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=equal hashes do not alias distinct keys, new-key capacity eviction is bounded, replacement does not evict unrelated work, and zero stores nothing
#[test]
fn generic_soft_cache_uses_exact_equality_and_one_capacity_rule() {
    use openapp_paint::cache::SoftCache;
    #[derive(PartialEq, Eq)]
    struct Collision(u8);
    impl std::hash::Hash for Collision {
        fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
            std::hash::Hash::hash(&0_u8, h);
        }
    }
    let mut cache = SoftCache::new(2);
    cache.insert(Collision(1), "one");
    cache.insert(Collision(2), "two");
    assert_eq!(cache.get(&Collision(1)), Some(&"one"));
    assert_eq!(cache.get(&Collision(2)), Some(&"two"));
    cache.insert(Collision(1), "new one");
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(&Collision(2)), Some(&"two"));
    cache.insert(Collision(3), "three");
    assert_eq!(cache.len(), 1);
    assert!(cache.get(&Collision(1)).is_none());
    assert_eq!(cache.get(&Collision(3)), Some(&"three"));
    let mut disabled = SoftCache::new(0);
    disabled.insert(Collision(1), "uncached");
    assert!(disabled.is_empty());
    assert!(disabled.get(&Collision(1)).is_none());
    assert_eq!(disabled.capacity(), 0);
}

// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=regression-oracle; mechanism=frozen retired equations compare the eight mixing/compositing sites and three luminance copies in lockstep, attributing only FindBar truncation and source-over expression-order byte drift
#[test]
fn retired_color_equations_run_in_lockstep_with_the_one_home() {
    // Frozen from f6f32397d, before the production migration. These equations
    // are reference oracles only. Animation and Switch had the same rounded
    // RGBA equation; FindBar truncated and forced opaque; contrast's 5% step
    // rounded RGB and forced opaque. Normalized animation inputs are retained.
    let old_mix = |a: Color, b: Color, t: f32, rounded: bool, opaque: bool| {
        let ch = |a: u8, b: u8| {
            let v = f32::from(a) + (f32::from(b) - f32::from(a)) * t;
            if rounded {
                v.round().clamp(0.0, 255.0) as u8
            } else {
                v as u8
            }
        };
        Color::rgba(
            ch(a.r(), b.r()),
            ch(a.g(), b.g()),
            ch(a.b(), b.b()),
            if opaque { 255 } else { ch(a.a(), b.a()) },
        )
    };
    let old_porter_duff = |src: Color, ground: Color| {
        let sa = f32::from(src.a()) / 255.0;
        let ga = f32::from(ground.a()) / 255.0;
        let alpha = sa + ga * (1.0 - sa);
        if alpha <= 0.0 {
            return ground;
        }
        let ch = |s: u8, g: u8| {
            ((f32::from(s) * sa + f32::from(g) * ga * (1.0 - sa)) / alpha).round() as u8
        };
        Color::rgba(
            ch(src.r(), ground.r()),
            ch(src.g(), ground.g()),
            ch(src.b(), ground.b()),
            (alpha * 255.0).round() as u8,
        )
    };
    let old_opaque = |src: Color, ground: Color, difference_form: bool| {
        let a = f32::from(src.a()) / 255.0;
        let ch = |s: u8, g: u8| {
            if difference_form {
                (f32::from(g) + (f32::from(s) - f32::from(g)) * f32::from(src.a()) / 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8
            } else {
                (f32::from(s) * a + f32::from(g) * (1.0 - a))
                    .round()
                    .clamp(0.0, 255.0) as u8
            }
        };
        Color::rgb(
            ch(src.r(), ground.r()),
            ch(src.g(), ground.g()),
            ch(src.b(), ground.b()),
        )
    };
    let old_luminance = |c: Color| {
        let linear = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    };
    let rgb_distance = |a: Color, b: Color| {
        [
            a.r().abs_diff(b.r()),
            a.g().abs_diff(b.g()),
            a.b().abs_diff(b.b()),
        ]
        .into_iter()
        .max()
        .unwrap()
    };
    let mut state = 0x5A17_C3D2_u32;
    for _ in 0..512 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let a = Color::from_rgba_u32(state);
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let b = Color::from_rgba_u32(state);
        for t in [0.0, 0.05, 0.07, 0.10, 0.17, 0.261, 0.5, 1.0] {
            for site in ["animation::Lerp<Color>", "switch::mix_color"] {
                assert_eq!(a.mix(b, t), old_mix(a, b, t, true, false), "{site} at {t}");
            }
            assert!(
                rgb_distance(a.mix(b, t).with_alpha(255), old_mix(a, b, t, false, true)) <= 1,
                "FindBar truncation differs by at most one byte"
            );
        }
        assert_eq!(
            a.mix(b, 0.05).with_alpha(255),
            old_mix(a, b, 0.05, true, true),
            "contrast::blend_step_toward"
        );
        assert_eq!(a.over(b), old_porter_duff(a, b), "defaults::over");
        for site in ["defaults::composite_on", "devtools_palette::composite_over"] {
            assert_eq!(a.over(b.with_alpha(255)), old_opaque(a, b, false), "{site}");
        }
        assert!(
            rgb_distance(a.over(b.with_alpha(255)), old_opaque(a, b, true)) <= 1,
            "contrast::composite_at expression-order drift"
        );
        for site in [
            "style::relative_luminance",
            "paint::test_support::srgb_relative_luminance",
            "style::accessibility_adapt",
        ] {
            assert!(
                (a.luminance() - old_luminance(a)).abs() < 1e-12,
                "{site}: the 8-bit cutoff is identical"
            );
        }
    }
}
