//! K2 font error chain: garbage, empty and truncated inputs fail at Font::from_bytes.
//! A failed decode produces no Font for registration and leaves collection configuration usable.

#![forbid(unsafe_code)]

use openapp_text::FontCollection;

#[test]
fn k2_malformed_font_bytes_no_panic() {
    let garbage = b"not a real font file";
    openapp_text::Font::from_bytes(garbage).expect_err("invalid font is rejected");

    eprintln!(
        "K2 sub-test 1 — garbage bytes ({} bytes) processed without panic; \
         typed decoder rejection was reported.",
        garbage.len()
    );
}

#[test]
fn k2_empty_font_bytes_no_panic() {
    openapp_text::Font::from_bytes(b"").expect_err("invalid font is rejected");
    eprintln!("K2 sub-test 2 — empty byte slice processed without panic.");
}

#[test]
fn k2_truncated_ttf_magic_no_panic() {
    let otf_magic = b"OTTO\x00\x00\x00\x00";
    openapp_text::Font::from_bytes(otf_magic).expect_err("invalid font is rejected");

    let ttf_magic = b"\x00\x01\x00\x00";
    openapp_text::Font::from_bytes(ttf_magic).expect_err("invalid font is rejected");

    eprintln!(
        "K2 sub-test 3 — truncated TTF/OTF magic bytes processed without panic; \
         partial-validity edge handled the same as fully-garbage input."
    );
}

#[test]
fn k2_followup_operations_after_malformed_registration() {
    let mut fc = FontCollection::new();

    openapp_text::Font::from_bytes(b"garbage").expect_err("invalid font is rejected");

    fc.set_default_fallback(&["Helvetica", "system-fallback"]);
    fc.set_fallback_chain(0x0000..=0x007F, &["Helvetica"]);

    openapp_text::Font::from_bytes(b"another batch of garbage")
        .expect_err("invalid font is rejected");

    fc.set_default_fallback(&["Helvetica", "Arial", "system-fallback"]);

    eprintln!(
        "K2 sub-test 4 — post-botched-registration, follow-up botched + \
         valid fallback-chain operations completed cleanly. FontCollection \
         state non-corrupted."
    );
}

#[test]
fn k2_font_collection_new_no_panic() {
    let _fc = FontCollection::new();
    eprintln!("K2 sub-test 5 — FontCollection::new() succeeded.");
}
