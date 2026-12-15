//! P2.7 — §8.3 #13 password-field redaction integration test.
//!
//! **The most embarrassing AT bug class.** Password TextFields must NOT
//! expose plaintext to AccessKit (`accesskit_macos::Adapter` reads the
//! widget's `value` field for screen readers). The redaction is
//! grapheme-cluster-aware: a 2-codepoint regional-indicator emoji
//! (Finnish flag `🇫🇮`) becomes ONE bullet, not two; a ZWJ family
//! emoji becomes one bullet; a combining-mark sequence becomes one
//! bullet.
//!
//! This test consumes [`openapp_widgets::TextField::ax_value_for_test`]
//! directly — the `#[doc(hidden)] pub fn` __test-support shim that
//! delegates to the `pub(crate) ax_value()` function. The Phase-4
//! `accesskit_macos::Adapter` will read from the same `pub(crate)`
//! function via the `openapp-a11y` crate (cross-phase follow-on per
//! the P2.7 card's reachability map).
//!
//! # Counting test double
//!
//! No real AccessKit `Node`/`Tree` traversal — that machinery lands in
//! Phase 4. The test directly inspects the `ax_value()` return string
//! for:
//! 1. Bullet count == grapheme count of the original plaintext.
//! 2. The plaintext substring NEVER appears anywhere in the returned
//!    string (`"secret"` is the canonical regression target).
//! 3. Multibyte-grapheme inputs produce the correct bullet count
//!    (Finnish-flag emoji ⇒ exactly 1 bullet).

use openapp_text::EditHistory;
use openapp_widgets::text_field;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// PLAN §8.3 #13 — basic redaction.
///
/// Construct `text_field(EditHistory::new(openapp_text::GapBuffer::from("secret"))).password(true).build()`,
/// call `ax_value_for_test()`, assert returned string is `"••••••"` (6
/// bullets — the grapheme count of "secret").
#[test]
fn password_field_redacts_ax_value_with_grapheme_count() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from("secret")))
            .password(true)
            .build();

        let ax = field.ax_value_for_test();
        // 6 bullets, U+2022 each.
        let expected = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
        assert_eq!(
            ax, expected,
            "password redaction must produce 6 bullets for 'secret' (got {:?})",
            ax
        );
        // Cross-check via grapheme count.
        let bullet_count = ax.chars().filter(|&c| c == '\u{2022}').count();
        assert_eq!(
            bullet_count, 6,
            "expected 6 bullet chars, got {}",
            bullet_count
        );
    });
}

/// PLAN §8.3 #13 — explicit anti-leak. The plaintext content must
/// NEVER appear anywhere in the AccessKit `value` string.
///
/// Tests three different plaintext strings to guard against pathological
/// substring leaks (a buggy bullet substitution that left ASCII chars
/// in the output for, say, byte positions ≥ 4 would pass the basic
/// length check but leak the suffix).
#[test]
fn password_field_does_not_leak_plaintext_via_ax_value() {
    on_main(|| {
        for plaintext in &["secret", "P@ssw0rd!", "hunter2"] {
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(*plaintext)))
                .password(true)
                .build();
            let ax = field.ax_value_for_test();

            assert!(
                !ax.contains(plaintext),
                "ax_value leaked plaintext: {:?} ⊂ {:?}",
                plaintext,
                ax
            );
            // Also assert each individual plaintext char is absent
            // (more robust than substring check — a buggy
            // codepoint-based redaction could expose chars without
            // exposing the full substring).
            for ch in plaintext.chars() {
                assert!(
                    !ax.contains(ch),
                    "ax_value leaked plaintext char {:?} from {:?}",
                    ch,
                    plaintext
                );
            }
        }
    });
}

/// PLAN §8.3 #13 — multibyte grapheme handling.
///
/// The Finnish-flag emoji `🇫🇮` is 2 codepoints (regional indicator
/// F + I = 8 UTF-8 bytes total) but **1 grapheme cluster**. A
/// codepoint-based redaction would emit 2 bullets; a byte-based
/// redaction would emit 8 bullets; the correct grapheme-cluster
/// redaction emits exactly 1 bullet.
///
/// Per Pitfall 5: walk via [`openapp_text::TextModel::next_boundary`]
/// — wraps `unicode-segmentation`'s grapheme cursor. A bug in this
/// path would surface here.
#[test]
fn password_field_handles_multibyte_grapheme_correctly() {
    on_main(|| {
        // Regional-indicator F + I = 1 grapheme = Finnish flag.
        // U+1F1EB (4 bytes UTF-8) + U+1F1EE (4 bytes UTF-8).
        let plaintext = "\u{1F1EB}\u{1F1EE}";
        assert_eq!(plaintext.len(), 8, "Finnish flag is 8 UTF-8 bytes");

        let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(plaintext)))
            .password(true)
            .build();
        let ax = field.ax_value_for_test();

        // Exactly ONE bullet, not 2 (codepoints) or 8 (bytes).
        assert_eq!(
            ax,
            "\u{2022}",
            "Finnish flag must redact to exactly 1 bullet (got {:?} with {} bytes)",
            ax,
            ax.len()
        );

        // Mixed input: ASCII + emoji ⇒ 6 bullets ("hello" 5 + flag 1).
        let mixed = "hello\u{1F1EB}\u{1F1EE}";
        let field2 = text_field(EditHistory::new(openapp_text::GapBuffer::from(mixed)))
            .password(true)
            .build();
        let ax2 = field2.ax_value_for_test();
        let bullets2 = ax2.chars().filter(|&c| c == '\u{2022}').count();
        assert_eq!(
            bullets2, 6,
            "mixed ASCII + emoji must redact to 6 bullets (got {:?} with {} bullets)",
            ax2, bullets2
        );
        // And no plaintext leak.
        assert!(
            !ax2.contains("hello"),
            "mixed input leaked 'hello' substring"
        );
        assert!(
            !ax2.contains('\u{1F1EB}'),
            "mixed input leaked regional-indicator codepoint"
        );
    });
}
