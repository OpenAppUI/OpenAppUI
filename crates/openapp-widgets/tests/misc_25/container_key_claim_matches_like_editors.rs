//! One key-claim rule for every claiming widget.
//!
//! `KeyClaim::Only` / `All` claim UNMODIFIED keys; a modifier chord is claimed
//! only when it is declared through `KeyClaim::with_shortcuts`. The editors
//! (text field, text area, sheet) always matched this way; the container
//! used to claim `Only` keys with any modifier held. Driven through the real
//! `Runtime::dispatch_event` with the container focused.

use crate::common::on_main;
use std::num::NonZeroU64;

use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_widget::{EventResult, Runtime, Widget, WidgetHandle};
use openapp_widgets::{container, KeyClaim};

fn focused_container(seed: u64, claim: KeyClaim) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (cid, _h) = rt.insert_dyn_scoped(Box::new(container().keys(claim)));
    rt.set_root(cid);
    rt.focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(cid));
    rt
}

#[test]
fn an_only_claim_takes_the_plain_key_and_leaves_its_chord_alone() {
    on_main(|| {
        let mut rt = focused_container(0xD2_0201, KeyClaim::Only(vec![Key::ArrowDown]));
        assert_eq!(
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false
                }
                .build()
            ),
            EventResult::Handled
        );
        assert_eq!(
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::ALT,
                    repeat: false
                }
                .build()
            ),
            EventResult::Ignored,
            "Option+ArrowDown is a chord the claim did not declare; it keeps bubbling"
        );
    });
}

#[test]
fn a_declared_chord_is_claimed_exactly() {
    on_main(|| {
        let claim = KeyClaim::Only(vec![Key::ArrowDown])
            .with_shortcuts(vec![Shortcut::new(Modifiers::ALT, Key::ArrowUp)]);
        let mut rt = focused_container(0xD2_0202, claim);
        assert_eq!(
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::ALT,
                    repeat: false
                }
                .build()
            ),
            EventResult::Handled
        );
        assert_eq!(
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowUp,
                    modifiers: Modifiers::NONE,
                    repeat: false
                }
                .build()
            ),
            EventResult::Ignored
        );
    });
}
