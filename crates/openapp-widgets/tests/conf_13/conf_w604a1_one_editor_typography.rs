//! **w6-04a1 — the editors read ONE text-style resolver and share the hoisted
//! helpers.**
//!
//! TextField, TextArea, RichTextField and RichTextArea each carried their own
//! typography cluster: ten `resolved_*` projections of the resolved
//! `ComputedStyle`, a two-arm `resolve_text_style` picked by
//! `has_typography_override`, a `typography_key`, a `scaled_theme` resting
//! resolve and a `DEFAULT_FONT_FAMILY`. They differed in ONE policy, the shaped
//! alignment: a single-line field shapes `Start` (its alignment rides the
//! paint offset at infinite width, w5-134), an area shapes the cascade's.
//! Beside them, `truncate_to_graphemes` / `grapheme_count`, `enum
//! ContextMenuChoice` (+ its builder body), `shape_single_line` and
//! `compute_caret_scroll_offset` were copies.
//!
//! The rule: the SSOT `typography::text_style` plus ONE editor policy
//! (`typography::editor_text_style(cascade, color, EditorShape)`), ONE resting
//! resolve (`typography::editor_cascade`), ONE paragraph-cache key, ONE copy of
//! each helper. CodeArea and RichDocArea are named per-editor (w5-188 brings
//! them onto the reading scale).
//!
//! Arms:
//! 1. AP#15 source arm — no private resolver in an editor file, one copy of
//!    each helper in the crate. RED before the build.
//! 2. Lockstep oracle — every editor shapes exactly the OLD two-arm style over
//!    a cascade matrix × both windows (the reference below): the build is
//!    byte-identical in what it hands the shaper.
//! 3. The paragraph-cache key keys exactly what is shaped: over the same
//!    matrix, two inputs key equal ⇔ their shaped style and window are equal
//!    (no stale serve, no needless re-shape).
//! 4. Roster — the reading scale and an inherited decoration reach every
//!    editor's MEASURED box and PAINTED ink.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Size};
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, FontStyle, FontWeight, PseudoStates, StyleSlots,
    TextAlign, TextDecoration,
};
use openapp_text::{EditHistory, RichStyle, StyledString, TextStyle};
use openapp_widget::Styled as _;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, rich_text_area, rich_text_field, text_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const EDITOR_FILES: [&str; 4] = [
    "text_field.rs",
    "text_area.rs",
    "rich_text_field.rs",
    "rich_text_area.rs",
];
const CONTENT: &str = "Typography";

fn src_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A source file with its `//` comment lines dropped (a tombstone or a
/// `Was:` note naming a deleted item is not a definition).
fn code(path: &std::path::Path) -> String {
    xtask::walk::lex(
        &std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join("\n")
}

fn crate_sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push((path.display().to_string(), code(&path)));
            }
        }
    }
    let mut out = Vec::new();
    walk(&src_dir(), &mut out);
    out
}

// ── (1) AP#15 source arm ────────────────────────────────────────────────────

#[test]
fn the_editor_typography_has_one_resolver_and_each_helper_one_copy() {
    let mut findings = Vec::new();
    for file in EDITOR_FILES {
        let src = code(&src_dir().join(file));
        for private in [
            "fn resolved_font_",
            "fn resolved_text_",
            "fn resolved_letter_spacing",
            "fn resolved_word_spacing",
            "fn has_typography_override",
            "fn resolve_text_style(",
            "fn typography_key(",
            "fn scaled_theme(",
            "const DEFAULT_FONT_FAMILY",
            "fn truncate_to_graphemes(",
            "fn grapheme_count(",
            "enum ContextMenuChoice",
            "fn shape_single_line(",
            "fn compute_caret_scroll_offset(",
        ] {
            if src.contains(private) {
                findings.push(format!(
                    "{file}: declares its own `{private}…` — the editors share ONE copy"
                ));
            }
        }
        for shared in [
            "typography::editor_text_style(",
            "typography::editor_cascade(",
        ] {
            if !src.contains(shared) {
                findings.push(format!(
                    "{file}: never calls `{shared}…)` — the one resolver"
                ));
            }
        }
    }
    let sources = crate_sources();
    for one in [
        "fn editor_text_style(",
        "fn editor_cascade(",
        "fn typography_key(",
        "fn truncate_to_graphemes(",
        "fn grapheme_count(",
        "enum ContextMenuChoice",
        "fn shape_single_line(",
        "fn reveal_caret(",
    ] {
        let holders: Vec<&str> = sources
            .iter()
            .filter(|(_, s)| s.contains(one))
            .map(|(p, _)| p.as_str())
            .collect();
        let n: usize = sources.iter().map(|(_, s)| s.matches(one).count()).sum();
        if n != 1 {
            findings.push(format!(
                "`{one}…` is declared {n} times in openapp-widgets/src ({holders:?}) — exactly one copy \
                 (for `grapheme_count` the one is caret_edit.rs's, the editors' shared home)"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "w6-04a1 — one editor typography resolver, one copy per helper:\n  {}",
        findings.join("\n  ")
    );
}

// ── the four editors behind one probe ───────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// TextField / RichTextField: shaped at infinite width, alignment as a
    /// paint offset.
    SingleLine,
    /// TextArea / RichTextArea: wrapped, alignment shaped.
    Block,
}

trait Probe {
    fn name(&self) -> &'static str;
    fn shape(&self) -> Shape;
    fn shaped(&self, cascade: &ComputedStyle) -> TextStyle;
    fn key_eq(
        &self,
        a: (&ComputedStyle, LayoutDirection),
        b: (&ComputedStyle, LayoutDirection),
    ) -> bool;
}

macro_rules! probe {
    ($ty:ty, $name:literal, $shape:expr) => {
        impl Probe for $ty {
            fn name(&self) -> &'static str {
                $name
            }
            fn shape(&self) -> Shape {
                $shape
            }
            fn shaped(&self, cascade: &ComputedStyle) -> TextStyle {
                self.resolve_text_style_for_test(cascade)
            }
            fn key_eq(
                &self,
                a: (&ComputedStyle, LayoutDirection),
                b: (&ComputedStyle, LayoutDirection),
            ) -> bool {
                self.typography_key_eq_for_test(a, b)
            }
        }
    };
}
probe!(
    openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>>,
    "TextField",
    Shape::SingleLine
);
probe!(
    openapp_widgets::TextArea<EditHistory<openapp_text::GapBuffer>>,
    "TextArea",
    Shape::Block
);
probe!(
    openapp_widgets::RichTextField<StyledString>,
    "RichTextField",
    Shape::SingleLine
);
probe!(
    openapp_widgets::RichTextArea<StyledString>,
    "RichTextArea",
    Shape::Block
);

fn editors() -> Vec<Box<dyn Probe>> {
    vec![
        Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                CONTENT.to_owned(),
            )))
            .build(),
        ),
        Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                CONTENT.to_owned(),
            )))
            .build(),
        ),
        Box::new(rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain())).build()),
        Box::new(rich_text_area(StyledString::with_text(CONTENT, RichStyle::plain())).build()),
    ]
}

/// The cascade matrix: the root default, every typography field alone, a
/// non-finite spacing (the cascade's finitization), each alignment, a combo.
fn matrix() -> Vec<(&'static str, ComputedStyle)> {
    let base = ComputedStyle::root_default();
    let with = |f: &dyn Fn(&mut ComputedStyle)| {
        let mut c = base.clone();
        f(&mut c);
        c
    };
    vec![
        ("root default", base.clone()),
        (
            "named family",
            with(&|c| c.font_family = "Helvetica".into()),
        ),
        (
            "system-ui family",
            with(&|c| c.font_family = openapp_style::SYSTEM_UI_FAMILY.into()),
        ),
        ("bold", with(&|c| c.font_weight = FontWeight::Bold)),
        ("light", with(&|c| c.font_weight = FontWeight::Light)),
        ("italic", with(&|c| c.font_style = FontStyle::Italic)),
        ("letter_spacing 1.5", with(&|c| c.letter_spacing = 1.5)),
        ("letter_spacing -0.5", with(&|c| c.letter_spacing = -0.5)),
        ("letter_spacing NaN", with(&|c| c.letter_spacing = f32::NAN)),
        ("word_spacing 3", with(&|c| c.word_spacing = 3.0)),
        (
            "underline",
            with(&|c| c.text_decoration = TextDecoration::Underline),
        ),
        (
            "strikethrough",
            with(&|c| c.text_decoration = TextDecoration::Strikethrough),
        ),
        ("align center", with(&|c| c.text_align = TextAlign::Center)),
        ("align end", with(&|c| c.text_align = TextAlign::End)),
        (
            "align justify",
            with(&|c| c.text_align = TextAlign::Justify),
        ),
        ("font_size 22", with(&|c| c.font_size = 22.0)),
        (
            "bold + center + underline",
            with(&|c| {
                c.font_weight = FontWeight::Bold;
                c.text_align = TextAlign::Center;
                c.text_decoration = TextDecoration::Underline;
            }),
        ),
    ]
}

/// The resting resolve every editor shaped over (an undeclared editor: empty
/// slots, the empty stock text pack, the live preferences, no pseudo-state).
fn resting(cascade: &ComputedStyle) -> ComputedStyle {
    openapp_style::resolve_style_slots_for_layout(
        cascade,
        &StyleSlots::default(),
        &StyleSlots::default(),
        AccessibilityPreferences::signal().get(),
        PseudoStates::default(),
    )
}

/// **The OLD resolve, kept as the oracle's reference.**
fn was_resolve_text_style(c: &ComputedStyle, shape: Shape) -> TextStyle {
    let family = (c.font_family != openapp_style::SYSTEM_UI_FAMILY).then(|| c.font_family.clone());
    let align = match shape {
        Shape::SingleLine => TextAlign::Start,
        Shape::Block => c.text_align,
    };
    let has_override = family.is_some()
        || c.font_weight != FontWeight::default()
        || c.font_style != FontStyle::default()
        || c.letter_spacing != 0.0
        || c.word_spacing != 0.0
        || c.text_decoration != TextDecoration::None;
    if has_override {
        TextStyle::plain(c.font_size, Color::from_rgba_u32(0))
            .with_glyph_paint(Default::default())
            .with_font_family(family.unwrap_or_default())
            .with_weight(c.font_weight)
            .with_style(c.font_style)
            .with_align(align)
            .with_direction(LayoutDirection::Auto)
            .with_decoration(c.text_decoration)
            .with_letter_spacing(c.letter_spacing)
            .with_word_spacing(c.word_spacing)
            .with_content_scale(AccessibilityPreferences::signal().get().text_scale)
    } else {
        let mut s = TextStyle::plain(c.font_size, Color::from_rgba_u32(0));
        s.content_scale = AccessibilityPreferences::signal().get().text_scale;
        s.align = align;
        s
    }
}

// ── (2) the lockstep oracle ─────────────────────────────────────────────────

#[test]
fn every_editor_shapes_the_old_two_arm_style_over_the_cascade_matrix() {
    on_main(|| {
        for editor in editors() {
            for (label, cascade) in matrix() {
                let expected = was_resolve_text_style(&resting(&cascade), editor.shape());
                assert_eq!(
                    editor.shaped(&cascade),
                    expected,
                    "{} over `{label}`: the shaped style left lockstep with the two-arm resolve",
                    editor.name()
                );
            }
        }
    });
}

// ── (3) the paragraph-cache key keys exactly what is shaped ────────────────

#[test]
fn every_editor_keys_its_paragraph_cache_exactly_by_what_it_shapes() {
    on_main(|| {
        let inputs: Vec<(String, ComputedStyle, LayoutDirection)> = matrix()
            .into_iter()
            .flat_map(|(label, c)| {
                [LayoutDirection::Ltr, LayoutDirection::Rtl]
                    .map(|w| (format!("{label} / {w:?}"), c.clone(), w))
            })
            .collect();
        for editor in editors() {
            let mut checked = 0usize;
            let mut distinct = 0usize;
            for (la, ca, wa) in &inputs {
                for (lb, cb, wb) in &inputs {
                    let same_input = editor.shaped(ca) == editor.shaped(cb) && wa == wb;
                    let same_key = editor.key_eq((ca, *wa), (cb, *wb));
                    assert_eq!(
                        same_key,
                        same_input,
                        "{}: `{la}` vs `{lb}` — the key says {} but the shaped input is {}",
                        editor.name(),
                        if same_key { "EQUAL" } else { "different" },
                        if same_input { "equal" } else { "DIFFERENT" },
                    );
                    checked += 1;
                    distinct += usize::from(!same_input);
                }
            }
            assert!(
                distinct > checked / 2,
                "{}: the matrix must mostly differ to bite ({distinct}/{checked})",
                editor.name()
            );
        }
    });
}

// ── (4) roster: the reading scale + an inherited decoration reach every
//        editor's measured box and painted ink ─────────────────────────────

const WIN: Size = Size {
    width: 420.0,
    height: 220.0,
};

/// Mount editor `which` (0 TextField, 1 TextArea, 2 RichTextField,
/// 3 RichTextArea) under a column that optionally declares an INHERITED
/// underline, at reading scale `scale`. Returns the editor's MEASURED height,
/// and the PAINTED ink inside its box (dark pixels, the 4 px chrome rim
/// skipped): its pixel count and its height.
fn mount_and_read(which: usize, underline: bool, scale: f32) -> (f32, usize, u32) {
    openapp_text::install_default_text_model_registry_factory();
    type IdOf = Box<dyn Fn() -> Option<openapp_geo::WidgetId>>;
    // Construction is session-only (ADR §3.1): build inside the app's build
    // closure and hand the id reader out through a cell.
    let id_cell: std::rc::Rc<std::cell::RefCell<Option<IdOf>>> = Default::default();
    let id_out = id_cell.clone();
    let mut h = {
        let __w606_mount_app = WidgetApp::new(move || {
            let (editor, id_of): (Box<dyn Widget>, IdOf) = match which {
                0 => {
                    let b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        CONTENT.to_owned(),
                    )));
                    let h = b.handle();
                    (Box::new(b.build()), Box::new(move || h.widget_id()))
                }
                1 => {
                    let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        CONTENT.to_owned(),
                    )))
                    .min_rows(2)
                    .max_rows(Some(2));
                    let h = b.handle();
                    (Box::new(b.build()), Box::new(move || h.widget_id()))
                }
                2 => {
                    let b = rich_text_field(StyledString::with_text(CONTENT, RichStyle::plain()));
                    let h = b.handle();
                    (Box::new(b.build()), Box::new(move || h.widget_id()))
                }
                _ => {
                    let b = rich_text_area(StyledString::with_text(CONTENT, RichStyle::plain()))
                        .min_rows(2)
                        .max_rows(Some(2));
                    let h = b.handle();
                    (Box::new(b.build()), Box::new(move || h.widget_id()))
                }
            };
            *id_out.borrow_mut() = Some(id_of);
            let col = if underline {
                column().text_decoration(TextDecoration::Underline)
            } else {
                column()
            };
            WidgetApp::root(col.child_boxed(editor))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    if scale != 1.0 {
        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = scale;
        h.env().set_accessibility_prefs(prefs);
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id =
        (id_cell.borrow().as_ref().expect("the build closure ran"))().expect("the editor mounted");
    let bounds = h.widget_bounds(id).expect("the editor has bounds");
    let rgba = h.framebuffer_rgba();
    let width = WIN.width as usize;
    let (x0, x1) = (
        (bounds.origin.x + 4.0) as usize,
        ((bounds.origin.x + bounds.size.width - 4.0) as usize).min(width),
    );
    let (y0, y1) = (
        (bounds.origin.y + 4.0) as usize,
        ((bounds.origin.y + bounds.size.height - 4.0) as usize).min(WIN.height as usize),
    );
    let (mut count, mut top, mut bottom) = (0usize, u32::MAX, 0u32);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * width + x) * 4;
            let lum =
                (u32::from(rgba[i]) * 3 + u32::from(rgba[i + 1]) * 6 + u32::from(rgba[i + 2])) / 10;
            if lum < 110 {
                count += 1;
                top = top.min(y as u32);
                bottom = bottom.max(y as u32);
            }
        }
    }
    assert!(
        count > 0,
        "editor #{which}: no painted ink inside its box {bounds:?} — the probe would be vacuous"
    );
    let _ = WindowId::MAIN;
    (bounds.size.height, count, bottom - top + 1)
}

const NAMES: [&str; 4] = ["TextField", "TextArea", "RichTextField", "RichTextArea"];

#[test]
fn the_reading_scale_and_an_inherited_decoration_reach_every_editors_painted_ink() {
    on_main(|| {
        let mut findings = Vec::new();
        for (which, name) in NAMES.iter().enumerate() {
            let (_, ink1, ink_h1) = mount_and_read(which, false, 1.0);
            let (_, _, ink_h15) = mount_and_read(which, false, 1.5);
            let (_, ink_u, _) = mount_and_read(which, true, 1.0);
            if ink_h15 as f32 <= ink_h1 as f32 * 1.2 {
                findings.push(format!("{name}: the reading scale 1.5 does not grow the PAINTED ink ({ink_h1} -> {ink_h15} px tall)"));
            }
            if ink_u <= ink1 {
                findings.push(format!(
                    "{name}: an inherited underline adds no painted ink ({ink1} -> {ink_u} px)"
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "the reading scale / an inherited decoration must reach every editor's ink:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// The MEASURED half, one test per box kind (the areas' leg is registered
/// red with its closer, so the fields' leg must stay a separate, green
/// witness).
fn measured_findings(which: &[usize]) -> Vec<String> {
    let mut findings = Vec::new();
    for &w in which {
        let (h1, _, _) = mount_and_read(w, false, 1.0);
        let (h15, _, _) = mount_and_read(w, false, 1.5);
        if h15 <= h1 * 1.2 {
            findings.push(format!(
                "{}: the reading scale 1.5 does not grow the MEASURED box ({h1} -> {h15})",
                NAMES[w]
            ));
        }
    }
    findings
}

#[test]
fn the_reading_scale_grows_each_fields_measured_box() {
    on_main(|| {
        let findings = measured_findings(&[0, 2]);
        assert!(
            findings.is_empty(),
            "the reading scale must reach every field's measured box:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// The areas are bounded to two rows (`min_rows(2)` / `max_rows(Some(2))`):
/// an unbounded area fills its column, which measures nothing about its text.
#[test]
fn the_reading_scale_grows_each_rows_bounded_areas_measured_box() {
    on_main(|| {
        let findings = measured_findings(&[1, 3]);
        assert!(
            findings.is_empty(),
            "the reading scale must reach every rows-bounded area's measured box:\n  {}",
            findings.join("\n  ")
        );
    });
}
