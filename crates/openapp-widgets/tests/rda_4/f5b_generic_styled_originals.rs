//! Real mounted generic styled editors must edit their carried named run intent.
use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_text::{
    DocCharacterStyle, ParagraphFormatting, RichDocModel, RichStyle, RunFormat, StyledString,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{RichTextAreaHandle, RichTextFieldHandle};
#[derive(Clone, Copy)]
enum Kind {
    Field,
    Area,
}
enum Handle {
    Field(RichTextFieldHandle<StyledString>),
    Area(RichTextAreaHandle<StyledString>),
}
impl Handle {
    fn id(&self) -> WidgetId {
        match self {
            Self::Field(h) => h.widget_id().unwrap(),
            Self::Area(h) => h.widget_id().unwrap(),
        }
    }
    fn select_all(&self) {
        match self {
            Self::Field(h) => h.select_all(),
            Self::Area(h) => h.select_all(),
        }
    }
    fn style(&self) -> RichStyle {
        match self {
            Self::Field(h) => h.style_at_for_test(0),
            Self::Area(h) => h.style_at_for_test(0),
        }
    }
    fn color(&self, _h: &HeadlessHarness<WidgetApp>, value: Option<Color>) {
        match self {
            Self::Field(h) => h.set_color(value),
            Self::Area(h) => h.set_color(value),
        }
    }
    fn superscript(&self, _h: &HeadlessHarness<WidgetApp>) {
        match self {
            Self::Field(h) => h.toggle_format(RunFormat::Superscript),
            Self::Area(h) => h.toggle_format(RunFormat::Superscript),
        }
    }
}
fn effective(raw: &RichStyle) -> RichStyle {
    ParagraphFormatting::default().effective_run(Default::default(), raw)
}
fn mounted(kind: Kind, read_only: bool, subscript: bool) -> (HeadlessHarness<WidgetApp>, Handle) {
    openapp_text::install_default_text_model_registry_factory();
    let binding = {
        let mut source = RichDocModel::new();
        let id = source
            .create_character_style(
                DocCharacterStyle::new("Retired generic defaults".into()).with_character(
                    RichStyle::plain()
                        .with_bold(true)
                        .with_subscript(subscript)
                        .with_font_size(Some(48.0))
                        .with_color(Some(Color::rgb(111, 22, 155))),
                ),
            )
            .unwrap();
        source.character_style_binding(&id).unwrap()
    };
    let model = StyledString::with_text(
        "native original",
        RichStyle::plain().with_named_style(Some(binding)),
    );
    let (widget, handle): (Box<dyn Widget>, Handle) = match kind {
        Kind::Field => {
            let b = openapp_widgets::rich_text_field(model).read_only(read_only);
            let h = b.handle();
            (Box::new(b.build()), Handle::Field(h))
        }
        Kind::Area => {
            let b = openapp_widgets::rich_text_area(model).read_only(read_only);
            let h = b.handle();
            (Box::new(b.build()), Handle::Area(h))
        }
    };
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 240.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(widget)));
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    assert!(tree.nodes.iter().any(|(_,n)|n.role()==accesskit::Role::TextRun&&n.bounds().is_some_and(|r|r.x1-r.x0>130.0)),"actual original named native glyph geometry must be larger than plain14 before exercising generic formatting");
    assert!(
        h.framebuffer_rgba()
            .chunks_exact(4)
            .filter(|p| *p == [111, 22, 155, 255])
            .count()
            > 100,
        "original native carried foreground is really painted"
    );
    openapp_widgets_testkit::drive::focus(&mut h, handle.id());
    handle.select_all();
    h.tick();
    (h, handle)
}
fn bold_original(kind: Kind) {
    crate::common::on_main(move || {
        let (mut h, handle) = mounted(kind, false, false);
        let before = handle.style();
        assert!(before.named_style.is_some() && !before.bold && effective(&before).bold);
        h.chord(Modifiers::ACCELERATOR, Key::Character("b".into()));
        let off = handle.style();
        assert!(
            !effective(&off).bold,
            "actual generic keyboard toggle must author Off above inherited On"
        );
        assert_eq!(
            off.named_style.as_ref().unwrap().id(),
            before.named_style.as_ref().unwrap().id()
        );
        h.chord(Modifiers::ACCELERATOR, Key::Character("b".into()));
        assert!(effective(&handle.style()).bold);
        h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
        assert!(
            !effective(&handle.style()).bold,
            "one real model Undo must restore the prior explicit Off"
        );
        h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
        assert_eq!(handle.style(), before);
    });
}
fn clear_original(kind: Kind) {
    crate::common::on_main(move || {
        let (mut h, handle) = mounted(kind, false, false);
        let before = handle.style();
        handle.color(&h, None);
        h.tick();
        assert_eq!(
            effective(&handle.style()).color,
            None,
            "actual trusted generic None assignment must suppress the carried named foreground"
        );
        assert_eq!(
            handle.style().named_style.as_ref().unwrap().id(),
            before.named_style.as_ref().unwrap().id()
        );
        h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
        assert_eq!(handle.style(), before);
    });
}
#[test]
fn mounted_field_keyboard_off_observes_carried_named_defaults() {
    bold_original(Kind::Field);
}
#[test]
fn mounted_area_keyboard_off_observes_carried_named_defaults() {
    bold_original(Kind::Area);
}
#[test]
fn mounted_field_programmatic_none_clears_carried_named_color() {
    clear_original(Kind::Field);
}
#[test]
fn mounted_area_programmatic_none_clears_carried_named_color() {
    clear_original(Kind::Area);
}
#[test]
fn mounted_area_script_on_explicitly_clears_its_inherited_sibling() {
    crate::common::on_main(|| {
        let (mut h, handle) = mounted(Kind::Area, false, true);
        assert!(effective(&handle.style()).subscript);
        handle.superscript(&h);
        h.tick();
        let now = effective(&handle.style());
        assert!(
            now.superscript,
            "actual public programmatic script operation reached its original selected run"
        );
        assert!(!now.subscript,"generic script On must explicitly suppress inherited sibling On through the same run policy");
    });
}
#[test]
fn mounted_read_only_keyboard_refuses_but_trusted_generic_color_remains_authorized() {
    crate::common::on_main(|| {
        for kind in [Kind::Field, Kind::Area] {
            let (mut h, handle) = mounted(kind, true, false);
            let before = handle.style();
            h.chord(Modifiers::ACCELERATOR, Key::Character("b".into()));
            assert_eq!(handle.style(), before);
            let blue = Color::rgb(15, 80, 190);
            handle.color(&h, Some(blue));
            h.tick();
            assert_eq!(effective(&handle.style()).color, Some(blue));
        }
    });
}
fn quality_dump(h: &mut HeadlessHarness<WidgetApp>, label: &str) {
    if let Some(root) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let dir = std::path::PathBuf::from(root).join(label);
        std::fs::create_dir_all(&dir).unwrap();
        openapp_widgets_testkit::dump::dump_with_traces(h, &dir, None).expect("evidence dump");
    }
}
#[test]
fn mounted_valid_unchanged_start_still_formats_later_different_runs_and_undoes_once() {
    crate::common::on_main(|| {
        for kind in [Kind::Field, Kind::Area] {
            let (mut h, handle) = mounted(kind, false, false);
            let original = handle.style();
            // Compare full native frames, independently of an earlier selection-only repaint.
            h.faults().force_full_clear_next();
            h.tick();
            assert!(h.last_frame_was_full_clear());
            let native_named = h.framebuffer_rgba();
            match &handle {
                Handle::Field(a) => a.set_style(0..15, effective(&original)),
                Handle::Area(a) => a.set_style(0..15, effective(&original)),
            }
            h.faults().force_full_clear_next();
            h.tick();
            assert!(h.last_frame_was_full_clear());
            assert_eq!(h.framebuffer_rgba(),native_named,"named defaults must share the original generic native frame with explicit equivalent run values");
            match &handle {
                Handle::Field(a) => a.set_style(0..15, original.clone()),
                Handle::Area(a) => a.set_style(0..15, original.clone()),
            }
            h.faults().force_full_clear_next();
            h.tick();
            assert!(h.last_frame_was_full_clear());
            assert_eq!(
                h.framebuffer_rgba(),
                native_named,
                "restoring the raw named carrier preserves its original native frame"
            );
            handle.color(&h, None);
            h.tick();
            let first = handle.style();
            let mut later = first.clone();
            later.color = Some(Color::rgb(15, 80, 190));
            match &handle {
                Handle::Field(a) => a.set_style(7..15, later.clone()),
                Handle::Area(a) => a.set_style(7..15, later.clone()),
            }
            h.tick();
            let label = match kind {
                Kind::Field => "field",
                Kind::Area => "area",
            };
            quality_dump(&mut h, &format!("f5b-generic-{label}-mixed-before"));
            handle.select_all();
            handle.color(&h, None);
            h.tick();
            quality_dump(&mut h, &format!("f5b-generic-{label}-mixed-after"));
            let second = match &handle {
                Handle::Field(a) => a.style_at_for_test(7),
                Handle::Area(a) => a.style_at_for_test(7),
            };
            assert_eq!(
                second, first,
                "valid unchanged START cannot skip later selected runs"
            );
            h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
            let restored = match &handle {
                Handle::Field(a) => a.style_at_for_test(7),
                Handle::Area(a) => a.style_at_for_test(7),
            };
            assert_eq!(
                restored, later,
                "one native Undo restores the complete prior mixed run carrier"
            );
        }
    });
}
#[test]
fn mounted_collapsed_generic_format_stays_quiet_and_preserves_real_redo() {
    crate::common::on_main(|| {
        for kind in [Kind::Field, Kind::Area] {
            let (mut h, handle) = mounted(kind, false, false);
            let before = handle.style();
            let blue = Color::rgb(15, 80, 190);
            handle.color(&h, Some(blue));
            h.tick();
            h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
            assert_eq!(handle.style(), before);
            match &handle {
                Handle::Field(a) => a.select(0..0),
                Handle::Area(a) => a.select(0..0),
            }
            handle.color(&h, Some(blue));
            h.tick();
            assert_eq!(
                handle.style(),
                before,
                "generic collapsed selection has no pending styling slot"
            );
            h.chord(
                Modifiers::ACCELERATOR | Modifiers::SHIFT,
                Key::Character("z".into()),
            );
            assert_eq!(
                effective(&handle.style()).color,
                Some(blue),
                "collapsed format must leave the existing real redo step available"
            );
            let label = match kind {
                Kind::Field => "field",
                Kind::Area => "area",
            };
            quality_dump(&mut h, &format!("f5b-generic-{label}-collapsed-redo"));
        }
    });
}
#[test]
fn mounted_invalid_generic_size_refuses_without_flattening_later_selected_runs() {
    crate::common::on_main(|| {
        let (mut h, handle) = mounted(Kind::Area, false, false);
        let first = handle.style();
        let mut later = first.clone();
        later.color = Some(Color::rgb(15, 80, 190));
        let Handle::Area(a) = &handle else {
            unreachable!()
        };
        a.set_style(7..15, later.clone());
        h.tick();
        handle.select_all();
        for size in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
            a.set_run_font_size(Some(size));
            h.tick();
            assert_eq!(a.style_at_for_test(0), first);
            assert_eq!(
                a.style_at_for_test(7),
                later,
                "refused size must not write the unchanged START style over a later run"
            );
        }
        quality_dump(&mut h, "f5b-generic-area-invalid-size-mixed");
        h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
        assert_eq!(
            a.style_at_for_test(7),
            first,
            "refused values add no native Undo entries"
        );
    });
}
