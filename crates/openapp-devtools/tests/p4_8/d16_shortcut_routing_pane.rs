//! D-16 — the Environment workspace reads the inspected window's shortcut routing.
//!
//! OBSERVABLE (two application actions with a chord each; the second is gated
//! off): the Environment workspace paints each chord, and under it the
//! candidate's title with what the dispatch resolver does with it. The
//! enabled action receives its key; the gated one reads as disabled rather
//! than vanishing. Both come from the action registry.
//!
//! The text is the RENDERED structure: every paragraph the workspace hands the
//! painter during its real mounted paint, with its origin.

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{register_action, unregister_action, ActionDef, ActionId};
use openapp_widget::WidgetApp;

use crate::common::on_main;

/// One painted paragraph: its text and origin.
#[derive(Debug, Clone)]
struct Text {
    text: String,
    x: f32,
    y: f32,
}

#[derive(Default)]
struct Recorder {
    texts: Vec<Text>,
}

fn key_text(key: PaintCacheKey) -> String {
    let debug = format!("{key:?}");
    let start = debug.find("text: \"").map(|i| i + 7).unwrap_or(0);
    let rest = &debug[start..];
    let end = rest.find("\", font_family").unwrap_or(rest.len());
    rest[..end].to_string()
}

impl openapp_paint::PainterSealForTest for Recorder {}
impl Painter for Recorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: Rect<Committed>) {}
    fn clip_rrect(&mut self, _: Rect<Committed>, _: f32) {}
    fn fill_rect(&mut self, _: Rect<Committed>, _: &Paint) {}
    fn fill_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint) {}
    fn stroke_rect(&mut self, _: Rect<Committed>, _: &Paint, _: &Stroke) {}
    fn stroke_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint, _: &Stroke) {}
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(&mut self, _: Point<Committed>, _: f32, _: &Paint) {}
    fn draw_paragraph(&mut self, paragraph: &dyn Paragraph, origin: Point<Committed>) {
        let text = paragraph.cache_key().map(key_text).unwrap_or_default();
        self.texts.push(Text {
            text,
            x: origin.x,
            y: origin.y,
        });
    }
    fn draw_image(&mut self, _: &Image, _: Rect<Committed>) {}
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

impl Recorder {
    fn dump(&self) -> String {
        self.texts
            .iter()
            .map(|t| format!("{:?}@({:.0},{:.0})", t.text, t.x, t.y))
            .collect::<Vec<_>>()
            .join(" | ")
    }

    /// The text painted on the same row as, and to the right of, `key`.
    fn value_beside(&self, key: &str) -> Option<&str> {
        let key = self.texts.iter().find(|t| t.text == key)?;
        self.texts
            .iter()
            .filter(|t| t.x > key.x && (t.y - key.y).abs() <= 4.0)
            .min_by(|a, b| a.x.total_cmp(&b.x))
            .map(|t| t.text.as_str())
    }
}

const ARCHIVE: &str = "d16.archive";
const ARCHIVE_ALL: &str = "d16.archive-all";

/// The DevTools root inspecting MAIN, on its Environment workspace.
fn mount_on_environment(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_widget::clear_devtools_window_predicate();
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
    let mut h = openapp_widgets_testkit::MountSpec::new(size)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let window = h.window_id();
    let root = h.app().runtime(window).unwrap().root().unwrap();
    h.app_mut()
        .runtime_mut(window)
        .unwrap()
        .set_focus(Some(root));
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("4".into()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    for _ in 0..3 {
        let _ = h.tick();
    }
    assert!(
        !h.app()
            .runtime(window)
            .unwrap()
            .find(openapp_platform::query::Query::type_name("ShortcutPane"))
            .is_empty(),
        "precondition: the Environment workspace mounts the shortcut-routing pane"
    );
    h
}

#[test]
fn the_environment_workspace_names_who_receives_each_shortcut() {
    on_main(|| {
        let chord = Shortcut::new(
            Modifiers::ACCELERATOR.with_shift(true),
            Key::Character("j".into()),
        );
        let gated_chord = Shortcut::new(
            Modifiers::ACCELERATOR.with_shift(true),
            Key::Character("y".into()),
        );
        register_action(ActionDef::new(ARCHIVE, "Archive note").shortcut(chord.clone()))
            .listen(|_| {});
        register_action(
            ActionDef::new(ARCHIVE_ALL, "Archive every note")
                .shortcut(gated_chord.clone())
                .enabled_when(openapp_signals::Signal::new(false)),
        )
        .listen(|_| {});

        let mut h = mount_on_environment(Size {
            width: 1000.0,
            height: 650.0,
        });
        openapp_widgets_testkit::dump(&mut h, "devtools/d-16/shortcut_routing_1000x650")
            .expect("dump");
        let mut rec = Recorder::default();
        crate::mounted_pane::paint(&mut h, &mut rec);

        for shortcut in [&chord, &gated_chord] {
            assert!(
                rec.texts.iter().any(|t| t.text == shortcut.to_string()),
                "D-16: the chord {shortcut} is a row of the routing pane; painted: {}",
                rec.dump()
            );
        }
        assert_eq!(
            rec.value_beside("Archive note"),
            Some("receives it · action"),
            "D-16: the enabled action receives the chord; painted: {}",
            rec.dump()
        );
        assert_eq!(
            rec.value_beside("Archive every note"),
            Some("disabled · action"),
            "D-16: the gated action is named as disabled, not hidden; painted: {}",
            rec.dump()
        );

        unregister_action(&ActionId::new(ARCHIVE));
        unregister_action(&ActionId::new(ARCHIVE_ALL));
    });
}
