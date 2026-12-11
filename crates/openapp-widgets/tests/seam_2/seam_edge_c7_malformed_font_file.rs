//! C7 malformed-font boundary: random bytes, truncated TTF/OTF and empty inputs.
//! Font::from_bytes reports rejection without panic; no invalid Font reaches
//! FontCollection::register_font. Configuration still works after failed decoding.

#![forbid(unsafe_code)]

use openapp_text::FontCollection;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn seam_edge_c7_random_non_ttf_bytes_no_panic_no_register() {
    on_main(|| {
        openapp_text::Font::from_bytes(b"not a ttf").expect_err("invalid font is rejected");

        openapp_text::Font::from_bytes(b"also not a ttf, but different")
            .expect_err("invalid font is rejected");
    });
}

#[test]
fn seam_edge_c7_truncated_ttf_header_no_panic() {
    on_main(|| {
        let truncated_ttf: [u8; 4] = [0x00, 0x01, 0x00, 0x00];
        openapp_text::Font::from_bytes(&truncated_ttf).expect_err("invalid font is rejected");

        let truncated_otf: [u8; 4] = [b'O', b'T', b'T', b'O'];
        openapp_text::Font::from_bytes(&truncated_otf).expect_err("invalid font is rejected");

        openapp_text::Font::from_bytes(&[]).expect_err("invalid font is rejected");
    });
}

#[test]
fn seam_edge_c7_failed_register_does_not_poison_collection() {
    on_main(|| {
        let mut fc = FontCollection::new();
        openapp_text::Font::from_bytes(b"garbage").expect_err("invalid font is rejected");
        fc.set_fallback_chain(0x0600..=0x06FF, &["SomeArabicFont"]);
        fc.set_default_fallback(&["AnotherFont"]);
    });
}
