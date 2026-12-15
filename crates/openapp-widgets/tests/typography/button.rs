use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paragraph};
use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Runtime, Styled};
use openapp_widgets::{button, column};
use openapp_widgets_testkit::on_main;
fn shortcut() -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character("s".into()))
}
fn probe(mode: u8) {
    on_main(move || {
        let size = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let b = button("Save").shortcut(shortcut());
            let b = if mode == 1 || mode == 3 {
                b.shortcut_style(openapp_widget::LabelStyle::new().font_size(size.clone()))
            } else {
                b
            };
            let c = column().child(b);
            if mode == 2 {
                c.font_size(size.clone())
            } else {
                c
            }
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        let prefs = AccessibilityPreferences::signal();
        let old = prefs.peek();
        let mut p = old;
        p.text_scale = if mode == 3 { 1.5 } else { 1.0 };
        AccessibilityPreferences::set_system_for_test(p);
        for input in [18.0_f32, 40.0, 12.0, f32::NAN, 0.0, f32::INFINITY] {
            if mode != 1 && mode != 3 && (!input.is_finite() || input <= 0.0) {
                continue;
            }
            size.set(input);
            let mut t = Theme::light();
            t.type_scale.small = if mode == 0 { input } else { 17.0 };
            theme.set(t);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            rt.tick(
                &[],
                Size {
                    width: 500.0,
                    height: 250.0,
                },
                &mut painter,
            );
            let expected_size = if mode == 2 {
                input * 17.0 / 14.0
            } else if input.is_finite() && input > 0.0 {
                input
            } else {
                17.0
            };
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                &shortcut().to_string(),
                expected_size * p.text_scale,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            let hint = painter.paragraph_records.last().expect("shortcut hint");
            assert_eq!(hint.intrinsic_size, expected.intrinsic_size());
            let label = &painter.paragraph_records[painter.paragraph_records.len() - 2];
            assert!(
                hint.origin.x >= label.origin.x + label.intrinsic_size.width,
                "hint must reserve space beside the label"
            );
            let b = rt.bounds_for_test_support().get(ids[0]).unwrap();
            assert!(b.size.height >= hint.intrinsic_size.height + 12.0);
            // w3-06 RE-POINT (not a weakening): the hint rides the same band
            // as the label, and that band is the CAP BAND — the same "the hint
            // is vertically centred in the button" claim, about the band the
            // reader sees.
            let (trim_top, trim_bottom) = hint.trim_insets;
            let cap_centre = hint.origin.y
                + trim_top
                + (hint.intrinsic_size.height - trim_top - trim_bottom) * 0.5;
            assert!(
                (cap_centre - b.origin.y - b.size.height * 0.5).abs() < 0.01,
                "the shortcut hint's cap band must centre in the button"
            );
        }
        AccessibilityPreferences::set_system_for_test(old);
    });
}
#[test]
fn shortcut_tracks_small_role() {
    probe(0);
}
#[test]
fn shortcut_tracks_explicit_and_invalid_sizes() {
    probe(1);
}
#[test]
fn shortcut_inherits_ancestor_font() {
    probe(2);
}
#[test]
fn shortcut_accessibility_scale_applies_once() {
    probe(3);
}
