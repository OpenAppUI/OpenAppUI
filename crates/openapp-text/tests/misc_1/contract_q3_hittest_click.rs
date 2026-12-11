//! Q3 — close the loop from the wrapped-row geometry to the USER-OBSERVED
//! symptom: a click on the Emoji line resolves to a MODEL byte in the Japanese
//! line. This drives `hit_test_paragraph` (the exact free-fn the caret-edit path
//! calls) at the click point and asserts the CORRECT CONTRACT: a click on the
//! Emoji line's visual band must resolve to a byte in the Emoji logical line
//! [302..322), NOT the Japanese line [129..220).
//!
//! Also probes the vertical extent Skia's line metrics assign, to expose WHY the
//! click lands wrong: Korean/Emoji are unshaped on the host, so Skia grows no
//! real visual band below the Japanese line, and the paragraph's total height is
//! far shorter than the widget's 136px well — a click at the well's lower region
//! falls past `paragraph.height()` OR into the Japanese band.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{hit_test_paragraph, LaidOutParagraph, TextLayoutEngine, TextStyle};

const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";
const WRAP_W: f32 = 409.0;
// Emoji logical line is bytes [302..322); Japanese is [129..220).
const EMOJI: (usize, usize) = (302, 322);
const JAPANESE: (usize, usize) = (129, 220);

fn shape() -> LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    engine.layout(SEED, &style, WRAP_W, openapp_geo::LayoutDirection::Ltr)
}

// The user clicked at editor-local ~(250.7, 108.7) on the Emoji line and the
// resolved model byte was 187 (in the Japanese line). CONTRACT: that click must
// resolve into the Emoji logical line.
#[test]
fn q3_click_on_emoji_line_resolves_to_emoji_byte() {
    let para = shape();
    if para.intrinsic_size().width <= 0.0 {
        eprintln!("skip: fontless host");
        return;
    }
    // Diagnostic: the paragraph's own height vs the click y.
    let h = para.intrinsic_size().height;
    eprintln!(
        "paragraph.height() = {h:.2}; click y = 108.7; line_count = {}",
        para.line_count()
    );

    let click = openapp_geo::space::Point::new(250.7, 108.7);
    let byte = hit_test_paragraph(&para, click);
    eprintln!(
        "hit_test_paragraph((250.7, 108.7)) = byte {byte}  (Emoji=[{}..{}), Japanese=[{}..{}))",
        EMOJI.0, EMOJI.1, JAPANESE.0, JAPANESE.1
    );

    let in_emoji = byte >= EMOJI.0 && byte <= EMOJI.1;
    let in_japanese = byte >= JAPANESE.0 && byte < JAPANESE.1;
    assert!(
        in_emoji,
        "CLICK/MODEL DISAGREEMENT: a click at the Emoji line (250.7, 108.7) resolved to \
         MODEL byte {byte}, which is {}. The caret paints where clicked (Emoji line) but \
         the model byte is in the {} line, so backspace/typing edits the WRONG logical \
         line. A click on a visual band must map to a byte IN that band's logical line \
         [{}..{}).",
        if in_japanese {
            "in the JAPANESE line"
        } else {
            "outside the Emoji line"
        },
        if in_japanese { "Japanese" } else { "wrong" },
        EMOJI.0,
        EMOJI.1
    );
}

// A click BELOW the paragraph's real (short) rendered height must clamp to the
// document END (byte == text.len() == 322), which IS in the Emoji line, not
// snap up to a middle-of-Japanese byte. This isolates whether the wrongness is
// the below-height clamp or a mid-band mis-map.
#[test]
fn q3_click_below_short_paragraph_clamps_to_document_end() {
    let para = shape();
    if para.intrinsic_size().width <= 0.0 {
        eprintln!("skip: fontless host");
        return;
    }
    let h = para.intrinsic_size().height;
    // Click clearly below the rendered paragraph but inside the 136px well.
    let click = openapp_geo::space::Point::new(250.7, h + 20.0);
    let byte = hit_test_paragraph(&para, click);
    eprintln!(
        "click at y={:.2} (h+20) -> byte {byte}; text.len()=322",
        h + 20.0
    );
    assert_eq!(
        byte, 322,
        "a click below the paragraph's rendered height ({h:.2}px) must clamp to the \
         document END (byte 322, in the Emoji line), got byte {byte}"
    );
}
