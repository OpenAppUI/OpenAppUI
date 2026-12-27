//! Card `icon-intent` — an icon's colour intent is ONE mandatory choice.
//!
//! `openapp_paint::Icon` carried its intent in two fields (`tint:
//! Option<Color>` + `keep_authored: bool`) that could express a nonsensical
//! state, and whose DEFAULT — neither set — silently meant "mask me in the
//! host's ink": a full-colour logo loaded without `.keep_authored()` was
//! flattened to a silhouette with no warning. Now one [`IconRendering`] is
//! chosen by the constructor with no default ([`Icon::template`] /
//! [`Icon::original`]), [`Icon::tint`] is the only way to `Tinted`, and the
//! colour ladder is one exhaustive match over it.
//!
//! Pinned here:
//! * each constructor states its intent; `.tint(c)` reaches `Tinted(c)` from
//!   either;
//! * the same SVG loaded as text or as bytes is the same icon (intrinsic size,
//!   rasters, errors) — `template(impl AsRef<[u8]>)` replaced the
//!   `from_svg_str` / `from_svg_bytes` pair;
//! * the ladder over every intent × {no own ink, own ink};
//! * source presence: the two-field shape, `keep_authored`, `is_tinted` and
//!   the `from_svg_*` constructors are gone.
//!
//! RED before the card: this file does not compile (`template`, `original`,
//! `rendering`, `IconRendering` do not exist).

#![forbid(unsafe_code)]

use openapp_paint::{Color, Icon, IconError, IconInk, IconRendering};

const RED: Color = Color::rgb(0xFF, 0x00, 0x00);
const BLUE: Color = Color::rgb(0x00, 0x00, 0xFF);
const WHITE: Color = Color::rgb(0xFF, 0xFF, 0xFF);

/// A solid GREEN rect (`#00C800`) — distinct from every ink used here.
const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

fn center_rgb(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8) {
    let i = (((height / 2) * width + width / 2) as usize) * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2])
}

fn ladder_center(icon: &Icon, ink: IconInk) -> (u8, u8, u8) {
    let (w, h, rgba) = icon
        .rasterize_or_tinted_to_rgba_for_test(50.0, 50.0, 1.0, ink)
        .expect("rasterize through the ladder");
    center_rgb(w, h, &rgba)
}

fn rgb(c: Color) -> (u8, u8, u8) {
    (c.r(), c.g(), c.b())
}

#[test]
fn each_constructor_states_its_intent_and_tint_reaches_tinted_from_either() {
    let template = Icon::template(GREEN_RECT_SVG).expect("parse");
    let original = Icon::original(GREEN_RECT_SVG).expect("parse");
    assert_eq!(template.rendering(), IconRendering::Template);
    assert_eq!(original.rendering(), IconRendering::Original);
    assert_eq!(template.tint(RED).rendering(), IconRendering::Tinted(RED));
    assert_eq!(original.tint(RED).rendering(), IconRendering::Tinted(RED));
}

#[test]
#[allow(
    clippy::unnecessary_to_owned,
    reason = "the owned String / Vec<u8> inputs ARE the cases under test"
)]
fn the_same_svg_as_text_or_bytes_is_the_same_icon() {
    let inputs: [(&str, Icon); 4] = [
        ("&str", Icon::template(GREEN_RECT_SVG).unwrap()),
        (
            "String",
            Icon::template(GREEN_RECT_SVG.to_string()).unwrap(),
        ),
        ("&[u8]", Icon::template(GREEN_RECT_SVG.as_bytes()).unwrap()),
        (
            "Vec<u8>",
            Icon::template(GREEN_RECT_SVG.as_bytes().to_vec()).unwrap(),
        ),
    ];
    let (_, reference) = &inputs[0];
    let reference_raster = reference.rasterize_to_rgba_for_test(40.0, 40.0, 2.0);
    let reference_ladder =
        reference.rasterize_or_tinted_to_rgba_for_test(40.0, 40.0, 2.0, IconInk::inherited(BLUE));
    for (how, icon) in &inputs[1..] {
        assert_eq!(
            icon.intrinsic_size(),
            reference.intrinsic_size(),
            "{how}: intrinsic size"
        );
        assert_eq!(icon.rendering(), reference.rendering(), "{how}: intent");
        assert_eq!(
            icon.semantic_name(),
            reference.semantic_name(),
            "{how}: name"
        );
        assert_eq!(
            icon.rasterize_to_rgba_for_test(40.0, 40.0, 2.0),
            reference_raster,
            "{how}: as-authored raster differs from the &str load"
        );
        assert_eq!(
            icon.rasterize_or_tinted_to_rgba_for_test(40.0, 40.0, 2.0, IconInk::inherited(BLUE)),
            reference_ladder,
            "{how}: ladder raster differs from the &str load"
        );
    }
}

#[test]
fn the_same_svg_as_text_or_bytes_fails_the_same_way() {
    fn describe(r: Result<Icon, IconError>) -> String {
        match r {
            Ok(_) => "Ok".to_string(),
            Err(e) => format!("{e:?} / {e}"),
        }
    }
    for bad in [
        "<svg",                                                              // malformed
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#, // nothing to draw
        "not svg at all",
    ] {
        let as_text = describe(Icon::original(bad));
        let as_bytes = describe(Icon::original(bad.as_bytes()));
        assert_ne!(as_text, "Ok", "{bad:?} must not parse");
        assert_eq!(
            as_text, as_bytes,
            "{bad:?}: text and bytes must fail identically"
        );
    }
    assert!(
        matches!(
            Icon::template(r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#),
            Err(IconError::Empty)
        ),
        "a document with nothing to draw is IconError::Empty"
    );
}

/// The ladder over every intent: own ink beats everything; with none, a
/// `Tinted` icon keeps its tint, an `Original` keeps its authored green, and a
/// `Template` takes the inherited ink.
#[test]
fn the_ladder_is_one_rule_over_every_intent() {
    let template = Icon::template(GREEN_RECT_SVG).unwrap();
    let original = Icon::original(GREEN_RECT_SVG).unwrap();
    let tinted = Icon::template(GREEN_RECT_SVG).unwrap().tint(RED);
    let inherited = IconInk::inherited(WHITE);
    let own = IconInk::inherited(WHITE).with_own(Some(BLUE));
    let green = (0x00, 0xC8, 0x00);
    let cases = [
        ("Template, inherited", &template, inherited, rgb(WHITE)),
        ("Original, inherited", &original, inherited, green),
        ("Tinted, inherited", &tinted, inherited, rgb(RED)),
        ("Template, own", &template, own, rgb(BLUE)),
        ("Original, own", &original, own, rgb(BLUE)),
        ("Tinted, own", &tinted, own, rgb(BLUE)),
    ];
    for (what, icon, ink, want) in cases {
        let (r, g, b) = ladder_center(icon, ink);
        let close = |a: u8, e: u8| a.abs_diff(e) <= 3;
        assert!(
            close(r, want.0) && close(g, want.1) && close(b, want.2),
            "{what}: centre ({r},{g},{b}), expected {want:?}"
        );
    }
}

/// The as-authored view: `Tinted` masks, `Template` and `Original` render the
/// authored colours (no consumer ink exists there).
#[test]
fn the_as_authored_view_masks_only_a_tinted_icon() {
    let green = (0x00, 0xC8, 0x00);
    for (what, icon, want) in [
        ("Template", Icon::template(GREEN_RECT_SVG).unwrap(), green),
        ("Original", Icon::original(GREEN_RECT_SVG).unwrap(), green),
        (
            "Tinted",
            Icon::original(GREEN_RECT_SVG).unwrap().tint(RED),
            rgb(RED),
        ),
    ] {
        let (w, h, rgba) = icon.rasterize_to_rgba_for_test(50.0, 50.0, 1.0).unwrap();
        let (r, g, b) = center_rgb(w, h, &rgba);
        assert!(
            r.abs_diff(want.0) <= 3 && g.abs_diff(want.1) <= 3 && b.abs_diff(want.2) <= 3,
            "{what}: as-authored centre ({r},{g},{b}), expected {want:?}"
        );
    }
}

/// Source presence (comment-stripped): the two-field shape and every path
/// that created an icon without stating its intent are gone.
#[test]
fn the_two_field_shape_and_the_intent_free_constructors_are_gone() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/icon.rs");
    let src = std::fs::read_to_string(path).expect("read src/icon.rs");
    let lexed = openapp_test_source::walk::lex(&src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    // A whole-identifier match: `effective_tint: Option<Color>` is a render
    // parameter, not the retired `tint` field.
    let has = |needle: &str| {
        code.match_indices(needle).any(|(i, _)| {
            !code[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    };
    for gone in [
        "tint: Option<Color>",
        "keep_authored",
        "fn is_tinted(",
        "fn from_svg_str(",
        "fn from_svg_bytes(",
        "fn tint_key(",
    ] {
        assert!(
            !has(gone),
            "`{gone}` is back in openapp-paint/src/icon.rs — the intent must be one \
             IconRendering chosen by Icon::template / Icon::original"
        );
    }
    for present in [
        "pub enum IconRendering",
        "pub fn template(",
        "pub fn original(",
    ] {
        assert!(
            code.contains(present),
            "`{present}` missing from src/icon.rs"
        );
    }
}
