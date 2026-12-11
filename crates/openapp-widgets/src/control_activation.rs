//! Release activation policy. Menu triggers intentionally use their own press policy.
use openapp_platform::{Key, MouseButton};
use openapp_widget::{EventResult, UiEvent};

#[derive(Clone, Copy)]
pub(crate) enum ActivationKeys {
    Space,
    SpaceEnter,
}
impl ActivationKeys {
    pub(crate) fn accepts(self, key: &Key) -> bool {
        matches!(key, Key::Space) || matches!(self, Self::SpaceEnter) && matches!(key, Key::Enter)
    }
}
/// `None` means the host may try another command (for example a shortcut).
/// Cancellation is consumed, preventing an ancestor from treating it as a click.
pub(crate) fn dispatch(
    event: &UiEvent<openapp_geo::space::Committed>,
    disabled: bool,
    released_outside: bool,
    keys: ActivationKeys,
    activate: impl FnOnce(),
) -> Option<EventResult> {
    if disabled {
        return Some(EventResult::Ignored);
    }
    match event {
        UiEvent::MouseUp {
            button: MouseButton::Left,
            ..
        } => {
            if !released_outside {
                activate();
            }
            Some(EventResult::Handled)
        }
        UiEvent::KeyDown {
            key, repeat: false, ..
        } if keys.accepts(key) => {
            activate();
            Some(EventResult::Handled)
        }
        _ => None,
    }
}

/// Classify a popup trigger without changing its host-owned open operation.
/// Hover opening deliberately returns Ignored so cursor/hover dispatch continues.
pub(crate) fn popup_trigger(
    event: &UiEvent<openapp_geo::space::Committed>,
    disabled: bool,
    open: bool,
    trigger: impl FnOnce() -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    menubar_hover_armed: bool,
    open_popup: impl FnOnce(),
) -> Option<EventResult> {
    if disabled {
        return Some(EventResult::Ignored);
    }
    match event {
        UiEvent::MouseMove { .. } => {
            if menubar_hover_armed && !open {
                open_popup();
            }
            Some(EventResult::Ignored)
        }
        UiEvent::MouseDown {
            button: MouseButton::Left,
            pos,
            ..
        } => {
            if trigger().is_some_and(|bounds| bounds.contains(*pos)) {
                open_popup();
                Some(EventResult::Handled)
            } else {
                None
            }
        }
        UiEvent::KeyDown {
            key,
            modifiers,
            repeat: false,
            ..
        } if ActivationKeys::SpaceEnter.accepts(key)
            && !open
            && !openapp_platform::Shortcut::accelerator_class(
                *modifiers,
                crate::editor::caret_edit::nav_platform(),
            ) =>
        {
            open_popup();
            Some(EventResult::Handled)
        }
        _ => None,
    }
}

#[cfg(test)]
mod popup_trigger_tests {
    use super::*;
    use openapp_geo::space::{Point, Rect};
    use openapp_platform::{input_recipe, Modifiers};
    use std::cell::Cell;
    #[test]
    fn popup_press_key_and_hover_policies_remain_distinct_from_release_activation() {
        let opens = Cell::new(0);
        let geometry_reads = Cell::new(0);
        let check = |event, disabled, open, hover, expected_open, expected_result| {
            let before = opens.get();
            let result = popup_trigger(
                &event,
                disabled,
                open,
                || {
                    geometry_reads.set(geometry_reads.get() + 1);
                    Some(Rect::new(100.0, 200.0, 80.0, 30.0))
                },
                hover,
                || opens.set(opens.get() + 1),
            );
            assert_eq!(result, expected_result);
            assert_eq!(opens.get() - before, usize::from(expected_open));
        };
        let down = |button, x| {
            input_recipe::MouseDown {
                pos: Point::new(x, 210.0),
                button,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        };
        check(
            down(MouseButton::Left, 120.0),
            false,
            false,
            false,
            true,
            Some(EventResult::Handled),
        );
        check(
            down(MouseButton::Left, 120.0),
            false,
            true,
            false,
            true,
            Some(EventResult::Handled),
        );
        check(
            down(MouseButton::Left, 99.0),
            false,
            false,
            false,
            false,
            None,
        );
        check(
            down(MouseButton::Right, 120.0),
            false,
            false,
            false,
            false,
            None,
        );
        check(
            down(MouseButton::Left, 120.0),
            true,
            false,
            true,
            false,
            Some(EventResult::Ignored),
        );
        let key = |key, modifiers, repeat| {
            input_recipe::KeyDown {
                key,
                modifiers,
                repeat,
            }
            .build()
        };
        for keycode in [Key::Space, Key::Enter] {
            check(
                key(keycode.clone(), Modifiers::NONE, false),
                false,
                false,
                false,
                true,
                Some(EventResult::Handled),
            );
            check(
                key(keycode.clone(), Modifiers::NONE, true),
                false,
                false,
                false,
                false,
                None,
            );
            check(
                key(keycode.clone(), Modifiers::NONE, false),
                false,
                true,
                false,
                false,
                None,
            );
            check(
                key(
                    keycode,
                    Modifiers::NONE.with_ctrl(true).with_cmd(true),
                    false,
                ),
                false,
                false,
                false,
                false,
                None,
            );
        }
        check(
            key(Key::ArrowDown, Modifiers::NONE, false),
            false,
            false,
            false,
            false,
            None,
        );
        let moved = || {
            input_recipe::MouseMove {
                pos: Point::new(120.0, 210.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        };
        for enabled in [false, true] {
            for open in [false, true] {
                check(
                    moved(),
                    false,
                    open,
                    enabled,
                    enabled && !open,
                    Some(EventResult::Ignored),
                );
            }
        }
        check(
            input_recipe::MouseUp {
                pos: Point::new(120.0, 210.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
            false,
            false,
            false,
            false,
            None,
        );
        assert_eq!(
            geometry_reads.get(),
            3,
            "only enabled primary presses read trigger geometry"
        );
    }
}
