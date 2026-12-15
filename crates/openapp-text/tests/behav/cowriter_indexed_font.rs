//! G163: encoded font member identity survives the public text/recording path.
#![cfg(feature = "skia")]
use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Font, Paragraph};
use openapp_text::{FontCollection, TextLayoutEngine, TextStyle};

// Construct a real OpenType collection from two existing licensed test faces.
// TTC table offsets are file-relative, unlike the standalone source offsets.
fn collection() -> Vec<u8> {
    let faces: [&[u8]; 2] = [
        include_bytes!("../../test_fonts/NotoSansMono-Regular.ttf"),
        include_bytes!("../../test_fonts/NotoSerif-Regular.ttf"),
    ];
    let mut out = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
    out.resize(20, 0);
    for (member, face) in faces.into_iter().enumerate() {
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let base = out.len();
        out[12 + member * 4..16 + member * 4].copy_from_slice(&(base as u32).to_be_bytes());
        out.extend_from_slice(face);
        let tables = u16::from_be_bytes([face[4], face[5]]) as usize;
        for table in 0..tables {
            let at = 12 + table * 16 + 8;
            let old = u32::from_be_bytes(face[at..at + 4].try_into().unwrap());
            out[base + at..base + at + 4].copy_from_slice(&(old + base as u32).to_be_bytes());
        }
    }
    out
}
fn shaped(font: &Font) -> openapp_text::LaidOutParagraph {
    let mut fonts = FontCollection::new();
    fonts.register_font(font, "G163ExactMember");
    let mut style = TextStyle::plain(24.0, Color::rgb(12, 30, 40));
    style.font_family = "G163ExactMember".into();
    TextLayoutEngine::with_font_collection(fonts).layout(
        "iiiiiiii",
        &style,
        f32::INFINITY,
        LayoutDirection::Ltr,
    )
}
#[test]
fn cowriter_collection_member_selects_distinct_native_faces() {
    let bytes = collection();
    let mono = Font::from_bytes_at_index(&bytes, 0).unwrap();
    let serif = Font::from_bytes_at_index(&bytes, 1).unwrap();
    assert_eq!(mono.family_name(), "Noto Sans Mono");
    assert_eq!(serif.family_name(), "Noto Serif");
    let (a, b) = (shaped(&mono), shaped(&serif));
    assert!((a.intrinsic_size().width - b.intrinsic_size().width).abs() > 10.0);
    assert!(a.first_baseline().is_some());
    assert!(b.first_baseline().is_some());
    let _immutable = b.recorded();
}
#[test]
fn cowriter_collection_member_invalid_indices_never_panic_or_fallback() {
    let bytes = collection();
    for index in [2, 3, i32::MAX as usize, usize::MAX] {
        let decoded = std::panic::catch_unwind(|| Font::from_bytes_at_index(&bytes, index));
        assert!(decoded.is_ok(), "index {index} must not panic");
        assert!(
            decoded.unwrap().is_err(),
            "index {index} must not choose another face"
        );
    }
    assert!(Font::from_bytes_at_index(b"invalid", 0).is_err());
}
#[test]
fn cowriter_default_decode_retains_first_member_and_single_font_behavior() {
    let bytes = collection();
    let ordinary = Font::from_bytes(&bytes).unwrap();
    let indexed = Font::from_bytes_at_index(&bytes, 0).unwrap();
    assert_eq!(ordinary.family_name(), indexed.family_name());
    assert_eq!(
        shaped(&ordinary).intrinsic_size(),
        shaped(&indexed).intrinsic_size()
    );
    let single = include_bytes!("../../test_fonts/NotoSerif-Regular.ttf");
    assert!(Font::from_bytes_at_index(single, 0).is_ok());
    assert!(Font::from_bytes_at_index(single, 1).is_err());
}

#[test]
fn cowriter_collection_member_rejects_truncated_or_invalid_table_data() {
    let bytes = collection();
    for end in [0, 4, 12, 19, 20, 64, bytes.len() / 2] {
        assert!(Font::from_bytes_at_index(&bytes[..end], 1).is_err());
    }
    let mut bad = bytes.clone();
    let member = u32::from_be_bytes(bad[16..20].try_into().unwrap()) as usize;
    bad[member + 20..member + 24].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(Font::from_bytes_at_index(&bad, 1).is_err());
}
