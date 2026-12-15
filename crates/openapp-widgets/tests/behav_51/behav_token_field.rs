#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::{headless::HeadlessHarness, Key};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{TokenField, TokenFieldError, TokenFieldHandle, TokenOption};
use std::{cell::RefCell, rc::Rc};
type Harness = HeadlessHarness<WidgetApp>;
#[allow(clippy::type_complexity)]
fn build() -> (
    Harness,
    TokenFieldHandle<u64>,
    Signal<(Vec<u64>, String)>,
    Signal<Vec<TokenOption<u64>>>,
) {
    let source = Signal::new((vec![1], "preserved sibling".to_owned()));
    let options = Signal::new(vec![
        TokenOption::new(1, "Alex"),
        TokenOption::new(2, "Alex"),
        TokenOption::new(3, "Sam"),
    ]);
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let (binding, pool) = (
        source.project(|s| s.0.clone(), |s, v| s.0 = v),
        options.clone(),
    );
    let app = WidgetApp::new_once(move || {
        let field = TokenField::new(binding, pool).label("Assignees").maximum(3);
        *output.borrow_mut() = Some(field.handle());
        WidgetApp::root(field)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 600.,
            height: 500.,
        },
    );
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle, source, options)
}
#[test]
fn projected_binding_commits_once_and_preserves_sibling_and_typed_identity() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (mut h, field, source, _) = build();
        let changes = Rc::new(RefCell::new(Vec::new()));
        let out = changes.clone();
        let _sub = field
            .changed()
            .subscribe(move |v| out.borrow_mut().push(v.clone()));
        field.focus();
        h.tick_until_presented();
        h.type_str("Alex");
        h.press_key(Key::ArrowDown);
        h.press_key(Key::Enter);
        h.tick_until_presented();
        assert_eq!(source.peek(), (vec![1, 2], "preserved sibling".into()));
        assert_eq!(field.query_signal().get(), "");
        assert_eq!(*changes.borrow(), [vec![1, 2]]);
        assert_eq!(field.add(2), Err(TokenFieldError::Duplicate));
        assert!(field.add(3).unwrap());
        assert!(!field.remove(&99).unwrap());
        assert_eq!(source.peek().1, "preserved sibling");
    });
}
#[test]
fn keyboard_token_handoff_remove_and_query_resume_share_native_focus() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, field, source, _) = build();
            let win = h.window_id();
            h.app_mut().set_layout_direction(win, direction);
            field.add(2).unwrap();
            field.focus();
            h.tick_until_presented();
            let input = field.input().unwrap().widget_id().unwrap();
            assert_eq!(h.focused_widget(), Some(input));
            h.press_key(Key::Backspace);
            h.tick_until_presented();
            assert_ne!(h.focused_widget(), Some(input));
            assert_eq!(source.peek().0, vec![1, 2]);
            h.press_key(Key::Delete);
            h.tick_until_presented();
            assert_eq!(source.peek().0, vec![1]);
            h.press_key(if direction == LayoutDirection::Ltr {
                Key::ArrowRight
            } else {
                Key::ArrowLeft
            });
            h.tick_until_presented();
            assert_eq!(h.focused_widget(), Some(input));
            h.type_str("Sam");
            assert_eq!(field.query_signal().get(), "Sam");
            assert_eq!(source.peek().0, vec![1]);
        }
    });
}
#[test]
fn option_replacement_cannot_retarget_highlight_and_missing_token_is_retained() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (mut h, field, source, options) = build();
        field.focus();
        h.tick_until_presented();
        h.press_key(Key::ArrowDown);
        h.press_key(Key::ArrowDown);
        options.set(vec![TokenOption::new(9, "Replacement")]);
        h.press_key(Key::Enter);
        h.tick_until_presented();
        assert_eq!(source.peek().0, vec![1]);
        assert_eq!(field.selected_signal().get(), vec![1]);
        assert!(field.remove(&1).unwrap());
        assert_eq!(source.peek().0, Vec::<u64>::new());
    });
}
#[test]
fn composition_with_open_popup_never_adds_or_destroys_a_token() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (mut h, field, source, _) = build();
        field.focus();
        h.tick_until_presented();
        h.press_key(Key::ArrowDown);
        h.press_key(Key::ArrowDown);
        h.compose("あ", None);
        assert!(field.input().unwrap().composition_range().is_some());
        h.press_key(Key::Enter);
        h.press_key(Key::Backspace);
        assert_eq!(source.peek().0, vec![1]);
        h.commit("あ");
        h.tick_until_presented();
        assert_eq!(source.peek().0, vec![1]);
    });
}
#[test]
fn source_uniqueness_limit_locked_clear_and_absent_options_have_explicit_results() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (mut h, field, source, options) = build();
        field.add(2).unwrap();
        field.add(3).unwrap();
        options.update(|o| {
            o[0].removable = false;
            o.push(TokenOption::new(4, "Robin"));
        });
        assert_eq!(field.add(4), Err(TokenFieldError::Limit));
        assert!(field.clear().unwrap());
        assert_eq!(source.peek().0, vec![1]);
        assert_eq!(field.remove(&1), Err(TokenFieldError::Unavailable));
        source.update(|s| s.0.push(1));
        h.tick_until_presented();
        assert_eq!(field.add(4), Err(TokenFieldError::InvalidSource));
        assert!(field.error_signal().get().is_some());
        source.update(|s| {
            s.0.pop();
        });
        options.update(|o| o.push(TokenOption::new(4, "Collision")));
        assert_eq!(field.add(4), Err(TokenFieldError::InvalidSource));
    });
}
#[test]
fn free_text_is_explicit_and_native_text_history_is_separate() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let values = Signal::new(Vec::<String>::new());
        let source = values.clone();
        let output = Rc::new(RefCell::new(None));
        let capture = output.clone();
        let app = WidgetApp::new_once(move || {
            let field = TokenField::new(values, Signal::new(Vec::<TokenOption<String>>::new()))
                .label("Tags")
                .fallback_label(Clone::clone)
                .resolve_text(|text| {
                    if text.contains('!') {
                        Err(TokenFieldError::InvalidInput("No exclamation marks".into()))
                    } else {
                        Ok(text.to_owned())
                    }
                });
            *capture.borrow_mut() = Some(field.handle());
            WidgetApp::root(field)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 600.,
                height: 450.,
            },
        );
        h.tick_until_presented();
        let field = output.borrow_mut().take().unwrap();
        field.focus();
        h.tick_until_presented();
        h.type_str("rust");
        h.press_key(Key::Tab);
        h.tick_until_presented();
        assert!(source.peek().is_empty());
        assert_eq!(field.query_signal().get(), "rust");
        field.focus();
        h.tick_until_presented();
        h.press_key(Key::Enter);
        h.tick_until_presented();
        assert_eq!(source.peek(), ["rust"]);
        assert_eq!(field.query_signal().get(), "");
        h.type_str("bad!");
        h.press_key(Key::Enter);
        h.tick_until_presented();
        assert_eq!(source.peek(), ["rust"]);
        assert_eq!(field.query_signal().get(), "bad!");
        assert!(field
            .error_signal()
            .get()
            .unwrap()
            .to_string()
            .contains("exclamation"));
    });
}
#[test]
fn disabled_and_read_only_are_reactive_and_teardown_retires_commands() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let readonly = Signal::new(false);
        let ro = readonly.clone();
        let disabled = Signal::new(false);
        let off = disabled.clone();
        let values = Signal::new(Vec::<u64>::new());
        let source = values.clone();
        let capture = Rc::new(RefCell::new(None));
        let out = capture.clone();
        let app = WidgetApp::new_once(move || {
            let field = TokenField::new(values, Signal::new(vec![TokenOption::new(1, "One")]))
                .read_only(ro)
                .disabled(off);
            *out.borrow_mut() = Some(field.handle());
            WidgetApp::root(field)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 500.,
                height: 400.,
            },
        );
        h.tick_until_presented();
        let field = capture.borrow_mut().take().unwrap();
        readonly.set(true);
        h.tick_until_presented();
        assert_eq!(field.add(1), Err(TokenFieldError::ReadOnly));
        readonly.set(false);
        disabled.set(true);
        h.tick_until_presented();
        assert_eq!(field.add(1), Err(TokenFieldError::ReadOnly));
        disabled.set(false);
        assert!(field.add(1).unwrap());
        drop(h);
        SignalRuntime::flush();
        assert_eq!(field.add(1), Err(TokenFieldError::Retired));
        assert_eq!(source.peek(), vec![1]);
    });
}

#[test]
fn repeated_mount_popup_and_teardown_release_owned_signals_and_effects() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        drop(build());
        SignalRuntime::flush();
        let before = (SignalRuntime::signal_count(), SignalRuntime::effect_count());
        for _ in 0..3 {
            let (mut h, field, source, options) = build();
            field.focus();
            h.tick_until_presented();
            h.type_str("Sam");
            h.press_key(Key::ArrowDown);
            h.press_key(Key::Enter);
            h.tick_until_presented();
            drop(h);
            drop(field);
            drop(source);
            drop(options);
            SignalRuntime::flush();
            assert_eq!(
                (SignalRuntime::signal_count(), SignalRuntime::effect_count()),
                before
            );
        }
    });
}

#[test]
fn large_text_query_gets_the_shared_field_row_and_remains_editable() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (mut h, field, source, _) = build();
        let input = field.input().unwrap().widget_id().unwrap();
        let normal = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .native_allocation_for_test(input)
            .unwrap()
            .size
            .height;
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.text_scale = 2.;
        h.env().set_accessibility_prefs(prefs);
        field.focus();
        h.tick_until_presented();
        let large = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .native_allocation_for_test(input)
            .unwrap()
            .size
            .height;
        assert!(
            large > normal + 10.,
            "large-text row did not grow: {normal} -> {large}"
        );
        h.type_str("Sam");
        h.press_key(Key::ArrowDown);
        h.press_key(Key::Enter);
        h.tick_until_presented();
        assert_eq!(source.peek().0, vec![1, 3]);
    });
}
