//! ===========================================================================
//! **A part kind's plumbing accepts every field the kind offers.**
//! ===========================================================================
//!
//! The three PART kinds (`SurfaceStyle`, `InkSurfaceStyle`, `HairlineStyle`)
//! are the styling vocabulary WIDGETS.md gives an app: a `.padding(..)` on a
//! `SurfaceStyle` is part of the type's public surface, so every `*_style(..)`
//! builder that takes the kind must accept it. `SurfaceChrome::new` instead
//! PANICKED on a set `padding` — reachable from ~17 public builders in 15
//! files (`Dialog::card_style(SurfaceStyle::new().padding(..))` aborts the
//! process), while the resolver it forwards to (`SurfaceStyle::resolve_padding`
//! through `SurfaceChrome::box_insets`) implemented the field all along.
//!
//! A type that offers a field must honour it or not offer it. A widget part
//! that cannot mean a field takes a narrower kind that does not offer it
//! (api-h3 lane P, A31: `ProgressSpinner`'s rings take a `RingStyle` with no
//! `inset`; the runtime refusals the widgets used to carry are gone, and the
//! workspace census `no_part_style_builder_rejects_a_field_at_runtime` keeps
//! them gone) — never a refusal in the kind's own plumbing, which every
//! widget shares.
//!
//! # Detector
//!
//! Source-presence (AP#15) over PRODUCTION lines of `openapp-widget/src`: a
//! `panic!` / `assert!` / `debug_assert!` in the part-kind plumbing
//! (`parts.rs`, `surface_chrome.rs`) that keys on a part field being set.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// The part-kind plumbing every widget shares.
const PLUMBING: &[&str] = &["src/parts.rs", "src/surface_chrome.rs"];

/// Every field the three kinds offer (the names their builders set).
const PART_FIELDS: &[&str] = &[
    "background",
    "border",
    "corner_radius",
    "shadow",
    "padding",
    "color",
    "thickness",
    "inset",
];

fn widget_crate_src(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-widget")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// `file:line` for every panic in `text` that keys on a part field being set.
fn field_rejections(rel: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, line) in xtask::walk::lex(text)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
    {
        let code = line;
        let panics = code.contains("assert!(")
            || code.contains("debug_assert!(")
            || code.contains("panic!(");
        if !panics {
            continue;
        }
        for field in PART_FIELDS {
            // `assert!(style.padding.is_none(), …)` — a field the caller set.
            if code.contains(&format!(".{field}.is_none()"))
                || code.contains(&format!(".{field}.is_some()"))
            {
                out.push(format!("{rel}:{} rejects `{field}`", i + 1));
                break;
            }
        }
    }
    out
}

#[test]
fn no_part_kind_plumbing_rejects_a_field_of_its_own_type() {
    let mut offenders: Vec<String> = Vec::new();
    for rel in PLUMBING {
        offenders.extend(field_rejections(rel, &widget_crate_src(rel)));
    }
    assert!(
        offenders.is_empty(),
        "{} part-kind field rejection(s) in the shared plumbing — a kind that \
         offers a field must honour it (its resolver already does), or not \
         offer it. A widget that cannot mean a field documents its own \
         rejection; the plumbing every widget shares must not panic on a legal \
         value:\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The detector flags a field rejection and passes the panics that are not
/// one: an invariant on a RESOLVED value, and a mention inside a comment.
#[test]
fn detector_flags_field_rejections_and_passes_the_other_panics() {
    let src = r#"
        assert!(style.padding.is_none(), "padding is layout-owned");
        assert!(resolved.width.is_finite(), "a resolved width is finite");
        // assert!(style.shadow.is_none(), "a comment, not code");
        debug_assert!(style.inset.is_some(), "a ring has no inset");
"#;
    let found = field_rejections("probe.rs", src);
    assert_eq!(
        found.len(),
        2,
        "the two field rejections are flagged, the resolved-value invariant and \
         the comment are not; got {found:?}"
    );
    assert!(found[0].contains("rejects `padding`"));
    assert!(found[1].contains("rejects `inset`"));
}
