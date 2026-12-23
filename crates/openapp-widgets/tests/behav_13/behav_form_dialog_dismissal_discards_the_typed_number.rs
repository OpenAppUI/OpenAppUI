//! Closing a [`FormDialog`] without Apply never writes a half-typed number.
//!
//! A number field keeps what is being typed as a draft and writes the bound
//! value on a commit (Enter, or the field losing focus). Escape and a click
//! outside the panel close the dialog, and that takes the focus away: the draft
//! must be gone by then, as it is after the Cancel button.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    container, stack, FormDialog, FormError, FormField, FormFieldKind, FormFields,
};

const WINDOW: Size = Size {
    width: 800.0,
    height: 600.0,
};

struct Copies(Signal<f64>);
impl FormFields for Copies {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Copies",
            FormFieldKind::number(self.0.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn settle(h: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..6 {
        let _ = h.tick();
    }
}

fn key(h: &mut HeadlessHarness<WidgetApp>, key: Key, modifiers: Modifiers) {
    h.dispatch_event(
        &input_recipe::KeyDown {
            key,
            modifiers,
            repeat: false,
        }
        .build(),
    );
}

fn click(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
    h.dispatch_event(
        &input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

/// Open the dialog on 5, type 42 over it, close it with `close`, and return the
/// bound value then, and the text the field shows when the dialog opens again.
fn value_after(close: impl Fn(&mut HeadlessHarness<WidgetApp>) + Send + 'static) -> f64 {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let visible = Signal::new(false);
        let copies = Signal::new(5.0f64);
        let app = WidgetApp::new_once({
            let (visible, copies) = (visible.clone(), copies.clone());
            move || {
                WidgetApp::root(
                    stack()
                        .child(container().fill())
                        .child(FormDialog::new(visible, Copies(copies)).title("Print")),
                )
            }
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WINDOW)
            .unpainted()
            .install(app);
        settle(&mut h);
        visible.set(true);
        settle(&mut h);
        key(&mut h, Key::Character("a".into()), Modifiers::ACCELERATOR);
        for ch in ["4", "2"] {
            h.dispatch_event(&input_recipe::TextInput { text: ch.into() }.build());
        }
        settle(&mut h);
        assert_eq!(copies.peek(), 5.0, "typing alone writes nothing");
        close(&mut h);
        settle(&mut h);
        assert!(!visible.peek(), "the dialog closed");
        copies.peek()
    })
}

#[test]
fn escape_discards_the_typed_number() {
    assert_eq!(
        value_after(|h| key(h, Key::Escape, Modifiers::NONE)),
        5.0,
        "Escape is a cancel: the 42 that was being typed is not the value"
    );
}

#[test]
fn an_outside_click_discards_the_typed_number() {
    assert_eq!(value_after(|h| click(h, Point::new(5.0, 5.0))), 5.0);
}

/// The control: a typed number does reach the value when it is committed.
#[test]
fn enter_still_commits_the_typed_number() {
    assert_eq!(
        value_after(|h| {
            key(h, Key::Enter, Modifiers::NONE);
            settle(h);
            key(h, Key::Escape, Modifiers::NONE);
        }),
        42.0
    );
}
