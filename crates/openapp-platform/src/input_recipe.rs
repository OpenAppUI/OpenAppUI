//! Typed test input declarations. Assembly preserves every supplied field.
//! These constructors neither dispatch, advance the clock nor run a frame.
//! A recipe creates a new event; it never converts an existing event between spaces.
use crate::{Key, Modifiers, MouseButton, UiEvent};
use openapp_geo::space::{Point, Window};

/// Declared metadata for a MouseDown input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct MouseDown<S = Window> {
    /// Typed pointer position.
    pub pos: Point<S>,
    /// Pressed button.
    pub button: MouseButton,
    /// Modifier metadata.
    pub modifiers: Modifiers,
    /// Native consecutive-click count.
    pub click_count: u8,
}
impl<S> MouseDown<S> {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(pos: Point<S>) -> Self {
        Self {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build(self) -> UiEvent<S> {
        UiEvent::MouseDown {
            pos: self.pos,
            button: crate::event_translate::classify_pointer_button(self.button, self.modifiers),
            modifiers: self.modifiers,
            click_count: self.click_count,
        }
    }
}

/// Declared metadata for a MouseUp input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct MouseUp<S = Window> {
    /// Typed pointer position.
    pub pos: Point<S>,
    /// Released button.
    pub button: MouseButton,
    /// Modifier metadata.
    pub modifiers: Modifiers,
}
impl<S> MouseUp<S> {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(pos: Point<S>) -> Self {
        Self {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build(self) -> UiEvent<S> {
        UiEvent::MouseUp {
            pos: self.pos,
            button: crate::event_translate::classify_pointer_button(self.button, self.modifiers),
            modifiers: self.modifiers,
        }
    }
}

/// Declared metadata for a MouseMove input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct MouseMove<S = Window> {
    /// Typed pointer position.
    pub pos: Point<S>,
    /// Modifier metadata.
    pub modifiers: Modifiers,
}
impl<S> MouseMove<S> {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(pos: Point<S>) -> Self {
        Self {
            pos,
            modifiers: Modifiers::NONE,
        }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build(self) -> UiEvent<S> {
        UiEvent::MouseMove {
            pos: self.pos,
            modifiers: self.modifiers,
        }
    }
}

/// A real nonspatial modifier snapshot. It neither moves the pointer nor ticks.
#[derive(Clone, Copy, Debug)]
pub struct ModifiersChanged {
    /// Native modifier snapshot.
    pub modifiers: Modifiers,
}
impl ModifiersChanged {
    /// Assemble without input dispatch or frame effects.
    pub fn build<S>(self) -> UiEvent<S> {
        UiEvent::ModifiersChanged {
            modifiers: self.modifiers,
        }
    }
}

/// Declared metadata for a KeyDown input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct KeyDown {
    /// Logical key identity.
    pub key: Key,
    /// Modifier metadata.
    pub modifiers: Modifiers,
    /// Whether this is an auto-repeat.
    pub repeat: bool,
}
impl KeyDown {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build<S>(self) -> UiEvent<S> {
        UiEvent::KeyDown {
            key: self.key,
            modifiers: self.modifiers,
            repeat: self.repeat,
        }
    }
}

/// Declared metadata for a KeyUp input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct KeyUp {
    /// Logical key identity.
    pub key: Key,
    /// Modifier metadata.
    pub modifiers: Modifiers,
}
impl KeyUp {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers::NONE,
        }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build<S>(self) -> UiEvent<S> {
        UiEvent::KeyUp {
            key: self.key,
            modifiers: self.modifiers,
        }
    }
}

/// Declared metadata for a TextInput input. Struct syntax preserves field evaluation order.
#[derive(Clone, Debug)]
pub struct TextInput {
    /// Complete layout-translated text payload.
    pub text: String,
}
impl TextInput {
    /// The harness defaults; explicit struct fields may override every value.
    pub fn new(text: String) -> Self {
        Self { text }
    }
    /// Assemble the event without dispatch or frame/clock effects.
    pub fn build<S>(self) -> UiEvent<S> {
        UiEvent::TextInput { text: self.text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::space::Committed;

    #[test]
    fn mouse_down_metadata_and_typed_position_are_not_defaulted_away() {
        let pos = Point::<Committed>::new(17.25, -9.5);
        let modifiers = Modifiers {
            shift: true,
            ctrl: true,
            alt: true,
            cmd: true,
            accelerator: true,
        };
        let actual = MouseDown {
            pos,
            button: MouseButton::Other(23),
            modifiers,
            click_count: 3,
        }
        .build();
        match actual {
            UiEvent::MouseDown {
                pos: got,
                button,
                modifiers: got_modifiers,
                click_count,
            } => {
                assert_eq!(got, pos);
                assert_eq!(button, MouseButton::Other(23));
                assert_eq!(got_modifiers, modifiers);
                assert_eq!(click_count, 3);
            }
            other => panic!("wrong recipe variant: {other:?}"),
        }
    }
    #[test]
    fn pointer_defaults_are_shared_and_the_zero_click_count_is_preserved() {
        let pos = Point::<Window>::new(1.0, 2.0);
        let default = MouseDown::new(pos).build();
        assert!(
            matches!(default,UiEvent::MouseDown{button:MouseButton::Left,modifiers,click_count:1,..} if modifiers==Modifiers::NONE)
        );
        let raw = MouseDown {
            click_count: 0,
            ..MouseDown::new(pos)
        }
        .build();
        assert!(
            matches!(raw, UiEvent::MouseDown { click_count: 0, .. }),
            "assembly must not silently repair a deliberately raw fixture input"
        );
        assert!(
            matches!(MouseUp::new(pos).build(),UiEvent::MouseUp{button:MouseButton::Left,modifiers,..} if modifiers==Modifiers::NONE)
        );
        assert!(
            matches!(MouseMove::new(pos).build(),UiEvent::MouseMove{modifiers,..} if modifiers==Modifiers::NONE)
        );
    }
    #[test]
    fn release_and_move_keep_the_supplied_modifiers_and_button() {
        let pos = Point::<Window>::new(-3.0, 25.0);
        let modifiers = Modifiers::SHIFT;
        assert!(
            matches!(MouseUp{pos,button:MouseButton::Right,modifiers}.build(),UiEvent::MouseUp{pos:got,button:MouseButton::Right,modifiers:got_modifiers} if got==pos && got_modifiers==modifiers)
        );
        assert!(
            matches!(MouseMove{pos,modifiers}.build(),UiEvent::MouseMove{pos:got,modifiers:got_modifiers} if got==pos && got_modifiers==modifiers)
        );
    }
    #[test]
    fn keys_keep_complete_metadata_and_the_requested_space() {
        let key = Key::Character("é".to_string());
        let modifiers = Modifiers::ALT | Modifiers::SHIFT;
        let event: UiEvent<Committed> = KeyDown {
            key: key.clone(),
            modifiers,
            repeat: true,
        }
        .build();
        assert!(
            matches!(event,UiEvent::KeyDown{key:got,modifiers:got_modifiers,repeat:true} if got==key && got_modifiers==modifiers)
        );
        let release: UiEvent<Committed> = KeyUp {
            key: key.clone(),
            modifiers,
        }
        .build();
        assert!(
            matches!(release,UiEvent::KeyUp{key:got,modifiers:got_modifiers} if got==key && got_modifiers==modifiers)
        );
        let default: UiEvent = KeyDown::new(Key::Enter).build();
        assert!(
            matches!(default,UiEvent::KeyDown{modifiers,repeat:false,..} if modifiers==Modifiers::NONE)
        );
    }
    #[test]
    fn text_input_keeps_the_whole_multicodepoint_payload() {
        let text = "a\u{301}確定🙂".to_string();
        let event: UiEvent = TextInput::new(text.clone()).build();
        assert!(
            matches!(event,UiEvent::TextInput{text:got} if got==text),
            "construction must not split a payload into gestures"
        );
    }
}
