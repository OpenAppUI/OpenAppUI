use super::Color;

fn reference(c: Color) -> f64 {
    let linear = |byte: u8| {
        let s = f64::from(byte) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}

#[test]
fn all_channel_bytes_and_mixed_colors_keep_exact_reference_luminance() {
    for byte in 0..=255 {
        for c in [
            Color::rgb(byte, 0, 0),
            Color::rgb(0, byte, 0),
            Color::rgb(0, 0, byte),
            Color::rgb(byte, byte, byte),
        ] {
            assert_eq!(c.luminance().to_bits(), reference(c).to_bits(), "{c:?}");
        }
    }
    let mut seed = 0x1234_5678_u32;
    for _ in 0..65_536 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let c = Color::from_rgba_u32(seed);
        assert_eq!(c.luminance().to_bits(), reference(c).to_bits(), "{c:?}");
    }
}

#[test]
fn pole_preserves_the_reference_choice_and_normal_text_floor() {
    let black = Color::rgb(0, 0, 0);
    let white = Color::rgb(255, 255, 255);
    for r in (0..=255).step_by(5) {
        for g in (0..=255).step_by(5) {
            for b in (0..=255).step_by(5) {
                let c = Color::rgb(r, g, b);
                let lum = reference(c);
                let expected = if (lum + 0.05) / 0.05 >= 1.05 / (lum + 0.05) {
                    black
                } else {
                    white
                };
                assert_eq!(c.pole(), expected, "{c:?}");
                assert!(c.pole().contrast_against(c) >= Color::AA_TEXT_CONTRAST);
            }
        }
    }
}

#[test]
fn alpha_and_parallel_queries_keep_the_existing_opaque_channel_contract() {
    std::thread::scope(|scope| {
        for channel in [0, 10, 11, 32, 64, 128, 200, 255] {
            scope.spawn(move || {
                for alpha in 0..=255 {
                    let c = Color::rgba(channel, 255 - channel, 96, alpha);
                    let opaque = c.with_alpha(255);
                    assert_eq!(c.luminance().to_bits(), reference(c).to_bits());
                    assert_eq!(c.luminance().to_bits(), opaque.luminance().to_bits());
                    assert_eq!(c.pole(), opaque.pole());
                    assert_eq!(c.contrast_against(opaque), 1.0);
                }
            });
        }
    });
}
