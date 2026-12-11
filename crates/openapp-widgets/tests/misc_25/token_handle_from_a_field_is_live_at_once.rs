//! A `TokenFieldHandle` has two lives before its field mounts.
//!
//! One taken from a field (`TokenField::handle`) is attached at once: its
//! commands edit the bound selection inside the build closure, before the
//! field is in any tree. One made up front (`TokenFieldHandle::new`) is inert
//! until a field given it mounts.
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{token_field, TokenFieldError, TokenFieldHandle, TokenOption};
use openapp_widgets_testkit::MountSpec;
use std::{cell::RefCell, rc::Rc};

fn options() -> Signal<Vec<TokenOption<u32>>> {
    Signal::new(vec![
        TokenOption::new(1, "One"),
        TokenOption::new(2, "Two"),
        TokenOption::new(3, "Three"),
    ])
}

#[test]
fn a_handle_taken_from_a_field_edits_the_selection_before_the_field_mounts() {
    crate::common::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let selected = Signal::new(vec![1u32]);
        let before_mount = Rc::new(RefCell::new(Vec::new()));
        let pre_made = TokenFieldHandle::<u32>::new();
        let app = WidgetApp::new_once({
            let (selected, seen, pre_made) =
                (selected.clone(), before_mount.clone(), pre_made.clone());
            move || {
                let field = token_field(selected.clone(), options()).with_handle(&pre_made);
                let handle = field.handle();
                let mut seen = seen.borrow_mut();
                seen.push((handle.add(2), selected.peek()));
                seen.push((handle.remove(&1), selected.peek()));
                // The handle made up front is not attached until the mount.
                seen.push((pre_made.add(3), selected.peek()));
                WidgetApp::root(field)
            }
        });
        let mut h = MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .install(app);
        h.tick_until_idle();
        assert_eq!(
            *before_mount.borrow(),
            vec![
                (Ok(true), vec![1, 2]),
                (Ok(true), vec![2]),
                (Err(TokenFieldError::Retired), vec![2]),
            ]
        );
        // Mounted, the pre-made handle drives the same field.
        assert_eq!(pre_made.add(3), Ok(true));
        assert_eq!(selected.peek(), vec![2, 3]);
    });
}
