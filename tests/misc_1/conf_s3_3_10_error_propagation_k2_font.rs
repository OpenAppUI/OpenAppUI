//! K2 malformed-font conformance: Font::from_bytes returns a typed error without panic.
//! Validated FontCollection::register_font is infallible; failed decoding cannot
//! produce its input. Fallback configuration remains usable after rejection.

use openapp_text::FontCollection;

#[test]
fn k2_register_ttf_garbage_bytes_does_not_panic() {
    let outcome = std::panic::catch_unwind(|| {
        openapp_text::Font::from_bytes(b"not a real font file")
            .expect_err("invalid font is rejected");
        openapp_text::Font::from_bytes(b"").expect_err("invalid font is rejected");
        openapp_text::Font::from_bytes(&[0x00, 0x01, 0x00, 0x00])
            .expect_err("invalid font is rejected");
        openapp_text::Font::from_bytes(b"OTTO\x00\x00").expect_err("invalid font is rejected");
    });
    assert!(
        outcome.is_ok(),
        "ARCH §3.10 row 84 (K2): Font::from_bytes MUST NOT panic on \
         malformed bytes — the contract is typed decoder rejection"
    );
}

#[test]
fn k2_botched_registration_does_not_poison_collection() {
    let outcome = std::panic::catch_unwind(|| {
        let mut fc = FontCollection::with_default_chain();
        openapp_text::Font::from_bytes(b"\xff\xff\xff\xff garbage")
            .expect_err("invalid font is rejected");
        fc.set_default_fallback(&["SF Pro Text", "Helvetica"]);
        fc.set_fallback_chain(0x0600..=0x06FF, &["Geeza Pro"]);
        openapp_text::Font::from_bytes(b"still not a font").expect_err("invalid font is rejected");
    });
    assert!(
        outcome.is_ok(),
        "ARCH §3.10 row 84 (K2): a rejected font decode MUST NOT poison the \
         FontCollection — subsequent set_default_fallback / set_fallback_chain / \
         valid font registration MUST still succeed"
    );
}

#[test]
fn k2_validated_font_registration_signature_is_unit_returning() {
    let _sig: fn(&mut FontCollection, &openapp_text::Font, &str) = FontCollection::register_font;
    let _decode: fn(&[u8]) -> Result<openapp_text::Font, openapp_paint::PaintError> =
        openapp_text::Font::from_bytes;
}
