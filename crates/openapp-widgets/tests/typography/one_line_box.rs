//! **Card `w5-172` — the field family on ONE line-box rule.**
//!
//! The rule is the cascade's: a declared line height wins, else R15's
//! normalised box (`openapp_text::NORMALISED_LINE_HEIGHT`) — read through one
//! door, `openapp_style::defaults::line_height(cascade, role)`, where the
//! multi-line editors' role declares their spacing (prose 1.4, code 1.5) in
//! that ONE place. No widget holds a private factor or decides the undeclared
//! case itself.
//!
//! Measured at the PLAN (2026-10-03, Body 14 px): a plain `TextField` paints
//! its placeholder and its typed text in ONE paragraph box under every line
//! height (undeclared 17 / 17, `.line_height(1.0)` 14 / 14). The split lives in
//! the find bar: its fields pinned 1.0 em for an undeclared cascade, and the bar
//! painted the EMPTY state itself through `typography::paragraph` (R15's
//! 1.2 em) at the field's line origin — the search placeholder "Find" at 18 px
//! was 22 high, the typed "a" 18, so the glyphs jumped on the first keystroke.

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{FindBarRegion, Runtime, Styled, Widget};
use openapp_widgets::{column, text_field, text_field_bound};
use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 800.0,
    height: 400.0,
};

/// `(height, origin.y)` of the first painted paragraph whose box centre lies
/// inside `rect` (the field's region).
fn paragraph_in(p: &MockPainter, rect: Rect) -> Option<(f32, f32)> {
    p.paragraph_records
        .iter()
        .find(|r| {
            let cy = r.origin.y + r.intrinsic_size.height * 0.5;
            r.origin.x >= rect.origin.x - 1.0
                && r.origin.x <= rect.origin.x + rect.size.width
                && cy >= rect.origin.y
                && cy <= rect.origin.y + rect.size.height
        })
        .map(|r| (r.intrinsic_size.height, r.origin.y))
}

fn paint(rt: &mut Runtime) -> MockPainter {
    SignalRuntime::flush();
    let mut p = MockPainter::default();
    rt.tick(&[], VIEW, &mut p);
    rt.tick(&[], VIEW, &mut p);
    p
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=behavioural; mechanism=card w5-172 R1 — each find-bar field paints its empty state (placeholder) and its typed text in ONE line box at ONE vertical place, so the glyphs do not jump on the first keystroke; RED on the train base — the bar painted the placeholder through typography::paragraph (1.2 em) while the field's text ran in its pinned 1.0 em box
#[test]
fn a_find_bar_fields_placeholder_and_typed_text_share_one_line_box() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let document = Signal::new("haystack".to_owned());
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.set_find_bar(openapp_widgets::find_bar_surface);
        let root = rt.scope_run(|| {
            Box::new(column().child(text_field_bound(document.clone()).build())) as Box<dyn Widget>
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        rt.subscribe_theme(Signal::new(Theme::light()));
        rt.layout(VIEW);
        // ⌘⌥F: the bar opens in replace mode, the search field focused.
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::NONE.with_accelerator(true).with_alt(true),
                repeat: false,
            }
            .build(),
        );
        assert!(rt.popup_stack_depth() > 0, "the find bar opened");
        let search = rt
            .find_bar_region_rect_for_test(FindBarRegion::SearchField, true)
            .expect("search field region");
        let replace = rt
            .find_bar_region_rect_for_test(FindBarRegion::ReplaceField, true)
            .expect("replace field region");

        let empty = paint(&mut rt);
        let search_empty = paragraph_in(&empty, search).expect("the search placeholder paints");
        let replace_empty = paragraph_in(&empty, replace).expect("the replace placeholder paints");

        rt.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "a".into() }.build());
        let typed = paint(&mut rt);
        let search_typed = paragraph_in(&typed, search).expect("the search text paints");

        let click = Point::new(
            replace.origin.x + replace.size.width * 0.5,
            replace.origin.y + replace.size.height * 0.5,
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        rt.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "b".into() }.build());
        let typed = paint(&mut rt);
        let replace_typed = paragraph_in(&typed, replace).expect("the replace text paints");

        let mut problems = Vec::new();
        for (field, (eh, ey), (th, ty)) in [
            ("search", search_empty, search_typed),
            ("replace", replace_empty, replace_typed),
        ] {
            if eh != th || ey != ty {
                problems.push(format!(
                    "the {field} field's placeholder paints in a {eh} px box at y {ey}, its typed text in a {th} px box at y {ty} — the line box changes on the first keystroke"
                ));
            }
        }
        assert!(
            problems.is_empty(),
            "[w5-172 R1] {} problem(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=behavioural; mechanism=card w5-172 R2 (guard) — a plain TextField paints its placeholder and its typed text in one paragraph box at one vertical place under an undeclared and every declared line height
#[test]
fn a_plain_fields_placeholder_and_typed_text_share_one_line_box() {
    let measure = |text: &'static str, line_height: Option<f32>| -> (f32, f32) {
        on_main(move || {
            openapp_text::install_default_text_model_registry_factory();
            let mut rt = Runtime::new(WindowId::MAIN);
            let widget = rt.scope_run(|| {
                let field = text_field(openapp_text::GapBuffer::from(text.to_string()))
                    .placeholder("Replace");
                let field = match line_height {
                    Some(l) => field.line_height(l),
                    None => field,
                };
                column().child(field.build())
            });
            let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
            rt.set_root(root);
            rt.subscribe_theme(Signal::new(Theme::light()));
            let p = paint(&mut rt);
            let r = p
                .paragraph_records
                .first()
                .expect("the field paints a paragraph");
            (r.intrinsic_size.height, r.origin.y)
        })
    };
    let mut problems = Vec::new();
    for line_height in [None, Some(1.0_f32), Some(1.2), Some(1.4)] {
        let (empty, typed) = (measure("", line_height), measure("a", line_height));
        if empty != typed {
            problems.push(format!(
                "line height {line_height:?}: the placeholder paints (height, y) {empty:?}, the typed text {typed:?}"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "[w5-172 R2] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// A source file's code with comment lines dropped.
fn code_of(path: &std::path::Path) -> String {
    xtask::walk::lex(
        &std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join("\n")
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=card w5-172 R3 — no widget in openapp-widgets/src holds a private line-height factor or decides the undeclared case itself; the one rule is openapp_style::defaults::line_height(cascade, role); RED on the train base with TextField / TextArea / RichTextField / RichTextArea 1.4, CodeArea 1.5, the find bar's two 1.0 closures and every other private undeclared-case decision
#[test]
fn no_widget_holds_a_private_line_height_rule() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    files.sort();
    let private_const =
        regex::Regex::new(r"const\s+(?:[A-Z]+_)*LINE_HEIGHT(?:_[A-Z]+)*\s*:\s*f32").unwrap();
    let mut lines = Vec::new();
    for file in &files {
        let rel = file.strip_prefix(&src).unwrap().display().to_string();
        let code = code_of(file);
        for m in private_const.find_iter(&code) {
            lines.push(format!(
                "{rel}: a private line-height factor `{}`",
                m.as_str()
            ));
        }
        let decides = code.matches("line_height_declared").count()
            + code.matches("root_default().line_height").count();
        if decides > 0 {
            lines.push(format!(
                "{rel}: decides the undeclared line height itself ({decides} read(s) of `line_height_declared` / `root_default().line_height`)"
            ));
        }
    }
    let defaults = code_of(&root.join("../openapp-style/src/defaults.rs"));
    if !defaults.contains("pub fn line_height(") {
        lines.push("openapp-style defaults.rs: no `pub fn line_height(cascade, role)` — the one rule has no door".to_string());
    }
    assert!(
        lines.is_empty(),
        "[w5-172 R3] the line-height rule is the cascade's — a declared line height wins, else R15's \
         normalised box, through openapp_style::defaults::line_height (the editors' roles declare \
         their spacing there):\n{}",
        lines.join("\n")
    );
}
