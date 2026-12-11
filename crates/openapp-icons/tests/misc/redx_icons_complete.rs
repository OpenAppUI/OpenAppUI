//! MERGE GATE (deliberately RED on this branch): the icon set is complete
//! only when ZERO glyphs remain empty-string placeholders.
//!
//! House policy: red witnesses live on the phase branch as the merge gate;
//! green-by-execution (glyph authors filling every source literal) earns
//! main. Do NOT `#[ignore]` this test and do NOT weaken the assertion.

use openapp_icons::{svg_source, OpenIcon};

#[test]
fn all_glyphs_authored_zero_placeholders() {
    let missing: Vec<&str> = OpenIcon::ALL
        .iter()
        .filter(|&&glyph| svg_source(glyph).is_empty())
        .map(|&glyph| glyph.name())
        .collect();

    assert!(
        missing.is_empty(),
        "{} of {} glyphs are still empty-string placeholders: {}",
        missing.len(),
        OpenIcon::ALL.len(),
        missing.join(", ")
    );
}
