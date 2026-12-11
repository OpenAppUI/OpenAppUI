//! **placeholder-transform — a placeholder shapes through the SAME display
//! fold as the content.**
//!
//! `text_transform` and `text_decoration` are INHERITED `Styled` properties: a
//! parent's value reaches every label in its subtree, and an editor already
//! shows its CONTENT through the display fold (`DisplayFold::Case`). Its
//! placeholder is a label too, so under a parent `.text_transform(Uppercase)` a
//! placeholder `"straße"` must paint exactly as a placeholder `"STRASSE"` does
//! (`ß` folds to `SS`, so the fold is the real case fold, not a per-char map),
//! and a parent `.text_decoration(Underline)` must underline it.
//!
//! A SECURE (password) field masks its content, but its placeholder is a hint,
//! not a secret: it is transformed like any label and never bulleted.
//!
//! Every arm compares WHOLE framebuffers of two mounts that differ only in the
//! placeholder string, so a placeholder measured under one string and painted
//! under another (measure ≠ paint) moves the widget's box and fails too.
//!
//! The case list is `placeholder_support` (shared with the placeholder-ink
//! witness); [`every_placeholder_builder_has_a_case`] keeps it complete against
//! the production source. No exemption list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_style::{TextDecoration, TextTransform, Theme};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, container, spacer_of, Styled};

use crate::common::on_main;
use crate::placeholder_support::{covered_sources, placeholder_cases, PlaceholderCase};

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};

/// The model placeholder and its display under `Uppercase`.
const LOWER: &str = "straße";
const UPPER: &str = "STRASSE";
/// One bullet per grapheme of [`UPPER`]: what a MASKED placeholder would show.
const BULLETS: &str = "•••••••";

/// The inherited text properties a parent container carries.
#[derive(Clone, Copy)]
struct Parent {
    transform: TextTransform,
    decoration: TextDecoration,
}

const PLAIN: Parent = Parent {
    transform: TextTransform::None,
    decoration: TextDecoration::None,
};
const UPPER_ONLY: Parent = Parent {
    transform: TextTransform::Uppercase,
    decoration: TextDecoration::None,
};
const UPPER_UNDERLINED: Parent = Parent {
    transform: TextTransform::Uppercase,
    decoration: TextDecoration::Underline,
};

/// Mount `case` EMPTY with `placeholder` under a parent carrying `parent`,
/// drive it to its placeholder state, and return the framebuffer.
fn frame(
    case: &PlaceholderCase,
    placeholder: &'static str,
    secure: bool,
    parent: Parent,
) -> Vec<u8> {
    let build = case.build;
    let app = WidgetApp::new(move || {
        let child: Box<dyn Widget> = build(placeholder, secure);
        WidgetApp::root(
            column().child(spacer_of(24.0)).child(
                openapp_widgets::row().child(spacer_of(24.0)).child(
                    container()
                        .text_transform(parent.transform)
                        .text_decoration(parent.decoration)
                        .body(child),
                ),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (case.prepare)(&mut h);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

#[test]
fn placeholder_shapes_through_the_display_fold() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in placeholder_cases() {
            let name = case.name;
            // Harness control: the probe SEES the placeholder, and case.
            if frame(&case, LOWER, false, PLAIN) == frame(&case, UPPER, false, PLAIN) {
                offenders.push(format!(
                    "{name}: harness control — placeholders {LOWER:?} and {UPPER:?} paint \
                     identically without a transform, so the probe cannot see the placeholder"
                ));
                continue;
            }
            let shown = frame(&case, UPPER, false, UPPER_UNDERLINED);
            if frame(&case, LOWER, false, UPPER_UNDERLINED) != shown {
                offenders.push(format!(
                    "{name}: placeholder {LOWER:?} is not shaped as {UPPER:?} under a parent \
                     `.text_transform(Uppercase)`"
                ));
            }
            if frame(&case, UPPER, false, UPPER_ONLY) == shown {
                offenders.push(format!(
                    "{name}: placeholder {UPPER:?} is not underlined under a parent \
                     `.text_decoration(Underline)`"
                ));
            }
            if case.secure {
                let secure = frame(&case, UPPER, true, UPPER_UNDERLINED);
                if frame(&case, LOWER, true, UPPER_UNDERLINED) != secure {
                    offenders.push(format!(
                        "{name} (secure): placeholder {LOWER:?} is not shaped as {UPPER:?} \
                         under a parent `.text_transform(Uppercase)`"
                    ));
                }
                if frame(&case, BULLETS, true, UPPER_UNDERLINED) == secure {
                    offenders.push(format!(
                        "{name} (secure): placeholder {UPPER:?} paints as bullets — a \
                         placeholder is a hint, not a secret; it is never masked"
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} placeholder(s) bypass the display fold:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The case list names every production file with a `pub fn placeholder(`
/// builder, and nothing else.
#[test]
fn every_placeholder_builder_has_a_case() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&src, &mut files);
    let builders: Vec<String> = files
        .iter()
        .filter(|f| {
            fs::read_to_string(f)
                .expect("read source")
                .contains("pub fn placeholder(")
        })
        .map(|f| {
            f.strip_prefix(&src)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    let covered = covered_sources();
    assert!(
        builders.len() >= 9,
        "harness control: found only {builders:?}"
    );
    let missing: Vec<_> = builders
        .iter()
        .filter(|b| !covered.contains(&b.as_str()))
        .collect();
    let stale: Vec<_> = covered
        .iter()
        .filter(|c| !builders.iter().any(|b| b == *c))
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "placeholder_support must list every `pub fn placeholder(` builder: \
         missing {missing:?}, stale {stale:?}"
    );
}
