//! Model-editor input adapters. Host transactions and geometry stay explicit.
use openapp_geo::space::{Committed, Point};
use openapp_platform::{EventResult, MouseButton, UiEvent};
use openapp_text::TextModel as _;
use openapp_widget::EventCtx;
use std::cell::RefCell;

/// Password controls neither publish nor consume PRIMARY. The transport decides
/// capability; edit gates decide whether a paste may change the document.
pub(crate) fn primary_paste(
    ctx: &mut EventCtx<'_>,
    event: &UiEvent<Committed>,
    allowed: bool,
    admit: impl FnOnce(&str) -> bool,
    place: impl FnOnce(Point<Committed>),
    insert: impl FnOnce(&str) -> bool,
) -> Option<EventResult> {
    let UiEvent::MouseDown {
        button: MouseButton::Middle,
        pos,
        ..
    } = event
    else {
        return None;
    };
    if !allowed {
        return None;
    }
    let text = openapp_platform_services::primary_selection::take_primary_paste()?;
    if !admit(&text) {
        return Some(EventResult::Handled);
    }
    place(*pos);
    if insert(&text) {
        ctx.damage_caret();
        ctx.damage_selection();
    }
    Some(EventResult::Handled)
}

pub(crate) fn publish_primary<M: openapp_text::TextModel + 'static>(
    allowed: bool,
    model: &openapp_text::SharedTextModel<M>,
    caret: &openapp_signals::Signal<Option<openapp_text::Caret>>,
    previous: &RefCell<Option<String>>,
) {
    if !allowed {
        return;
    }
    let selected = caret
        .peek()
        .as_ref()
        .and_then(|caret| super::caret_edit::selected_text(&*model.borrow_untracked(), caret))
        .filter(|text| !text.is_empty());
    update_primary(previous, selected, |text| {
        openapp_platform_services::primary_selection::publish(text).is_ok()
    });
}

fn update_primary(
    previous: &RefCell<Option<String>>,
    selected: Option<String>,
    publish: impl FnOnce(&str) -> bool,
) {
    // Release the state borrow before entering the transport (which can reenter).
    if *previous.borrow() == selected {
        return;
    }
    if selected.as_ref().is_none_or(|text| publish(text)) {
        *previous.borrow_mut() = selected;
    }
}

pub(crate) fn navigation(key: &openapp_platform::Key) -> Option<super::caret_edit::NavDir> {
    use super::caret_edit::NavDir;
    use openapp_platform::Key;
    Some(match key {
        Key::ArrowLeft => NavDir::Left,
        Key::ArrowRight => NavDir::Right,
        Key::ArrowUp => NavDir::Up,
        Key::ArrowDown => NavDir::Down,
        Key::Home => NavDir::Home,
        Key::End => NavDir::End,
        _ => return None,
    })
}

/// A recognized clipboard or select-all shortcut is handled even when the edit
/// gate rejects mutation. Undo and redo are handled only when they applied a
/// step: a chord that changed nothing (empty history, or a gated editor) is
/// `Ignored`, so it reaches the application's own undo command. Paste is a host
/// transaction hook (TextArea remaps its secondary cursors).
pub(crate) fn shortcut<M: openapp_text::TextModel + 'static>(
    key: &openapp_platform::Key,
    modifiers: openapp_platform::Modifiers,
    actions: &super::ModelEditor<M>,
    history: impl FnOnce(super::caret_edit::HistoryDirection) -> bool,
    paste: impl FnOnce(),
) -> Option<EventResult> {
    use super::caret_edit::HistoryDirection;
    use openapp_platform::EditCommand;
    let command = EditCommand::from_key(key, modifiers, super::caret_edit::nav_platform())?;
    match command {
        EditCommand::Undo | EditCommand::Redo => {
            let applied = actions.gate.permits_edit()
                && history(if command == EditCommand::Undo {
                    HistoryDirection::Undo
                } else {
                    HistoryDirection::Redo
                });
            if !applied {
                return Some(EventResult::Ignored);
            }
            actions.publish();
        }
        EditCommand::Cut => {
            actions.cut();
        }
        EditCommand::Copy => {
            actions.copy();
        }
        EditCommand::Paste => paste(),
        EditCommand::SelectAll => super::selection::select_all(actions.selection_document()),
    }
    Some(EventResult::Handled)
}

/// Exact accelerator chords shared by styled hosts, including the larger
/// document-only formatting vocabulary.
pub(crate) enum FormattingCommand {
    Toggle(openapp_text::RunFormat),
    Align(openapp_text::TextAlign),
    StepSize(f32),
}
pub(crate) fn formatting(
    key: &openapp_platform::Key,
    modifiers: openapp_platform::Modifiers,
) -> Option<FormattingCommand> {
    use openapp_platform::{Key, ModifierMatch, Modifiers, Shortcut};
    use openapp_text::{RunFormat, TextAlign};
    let chord = |letter: &str, shift: bool| {
        Shortcut::new(
            if shift {
                Modifiers::ACCELERATOR | Modifiers::SHIFT
            } else {
                Modifiers::ACCELERATOR
            },
            Key::Character(letter.into()),
        )
        .matches(
            key,
            modifiers,
            super::caret_edit::nav_platform(),
            ModifierMatch::Exact,
        )
    };
    Some(if chord("b", false) {
        FormattingCommand::Toggle(RunFormat::Bold)
    } else if chord("i", false) {
        FormattingCommand::Toggle(RunFormat::Italic)
    } else if chord("u", false) {
        FormattingCommand::Toggle(RunFormat::Underline)
    } else if chord("x", true) {
        FormattingCommand::Toggle(RunFormat::Strikethrough)
    } else if chord("l", true) {
        FormattingCommand::Align(TextAlign::Start)
    } else if chord("e", true) {
        FormattingCommand::Align(TextAlign::Center)
    } else if chord("r", true) {
        FormattingCommand::Align(TextAlign::End)
    } else if chord(".", true) || chord(">", true) {
        FormattingCommand::StepSize(1.0)
    } else if chord(",", true) || chord("<", true) {
        FormattingCommand::StepSize(-1.0)
    } else {
        return None;
    })
}

/// Explicit transaction/geometry hooks for the four model editor event hosts.
/// CodeArea indentation and document navigation deliberately stay specialized.
pub(crate) trait ModelInput<M: openapp_text::TextModel + 'static>:
    super::EditorCore<M>
{
    const SINGLE_LINE: bool;
    fn input_text(&self, text: &str) -> bool;
    fn input_delete(&self, backward: bool) -> bool;
    fn navigation_band(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>>;
}
struct TypingRun<M: openapp_text::TextModel + 'static> {
    model: openapp_text::SharedTextModel<M>,
    previous: bool,
}
impl<M: openapp_text::TextModel + 'static> Drop for TypingRun<M> {
    fn drop(&mut self) {
        self.model.borrow_mut().set_typing_edit(self.previous);
    }
}
/// Whether Backspace / Delete under `modifiers` takes a word (the platform's
/// word-navigation chord, without Shift).
fn word_delete(modifiers: openapp_platform::Modifiers) -> bool {
    !modifiers.shift
        && super::caret_edit::word_nav_chord(modifiers, super::caret_edit::nav_platform())
}
/// Select from a word step away up to the caret, which stays the selection's
/// moving end: undoing the deletion puts the caret back where it was.
fn select_word_step<M: openapp_text::TextModel + 'static, H: ModelInput<M>>(
    host: &H,
    backward: bool,
    modifiers: openapp_platform::Modifiers,
) {
    let direction = if backward {
        super::caret_edit::NavDir::Left
    } else {
        super::caret_edit::NavDir::Right
    };
    let caret = host.editor_caret().peek().clone();
    let Some(caret) = caret else { return };
    let from = caret.peek_position();
    if host.nav_caret(direction, modifiers) {
        caret.extend_selection(from);
    }
}
/// Event recognition, typing scope and selection/caret damage have one owner.
pub(crate) fn dispatch<M: openapp_text::TextModel + 'static, H: ModelInput<M>>(
    host: &H,
    ctx: &mut EventCtx<'_>,
    event: &UiEvent<Committed>,
) -> Option<EventResult> {
    use openapp_platform::{Key, Shortcut};
    let selected = host.editor_caret().peek().as_ref().is_some_and(|caret| {
        caret
            .peek_selection()
            .is_some_and(|range| range.start != range.end)
    });
    match event {
        UiEvent::TextInput { text } => {
            let previous = host.editor_model().borrow_mut().set_typing_edit(true);
            let typing = TypingRun {
                model: host.editor_model().clone(),
                previous,
            };
            let changed = host.input_text(text);
            drop(typing);
            if changed {
                ctx.damage_caret();
                if selected {
                    ctx.damage_selection();
                }
            }
        }
        UiEvent::KeyDown {
            key: key @ (Key::Backspace | Key::Delete),
            modifiers,
            ..
        } if !word_delete(*modifiers)
            && !Shortcut::accelerator_class(*modifiers, super::caret_edit::nav_platform()) =>
        {
            if host.input_delete(*key == Key::Backspace) {
                ctx.damage_caret();
                if selected {
                    ctx.damage_selection();
                }
            }
        }
        // The word chord deletes what a word step from here would pass.
        UiEvent::KeyDown {
            key: key @ (Key::Backspace | Key::Delete),
            modifiers,
            ..
        } if word_delete(*modifiers) => {
            if host.editor_gate().permits_edit() {
                if !selected {
                    select_word_step(host, *key == Key::Backspace, *modifiers);
                }
                if host.input_delete(*key == Key::Backspace) {
                    ctx.damage_caret();
                    ctx.damage_selection();
                }
            }
        }
        UiEvent::KeyDown { key, modifiers, .. } if navigation(key).is_some() => {
            let direction = navigation(key)?;
            let moved = host.nav_caret(direction, *modifiers);
            if moved {
                ctx.damage_caret();
                if modifiers.shift || selected {
                    ctx.damage_selection();
                }
                if let Some(band) = host.navigation_band() {
                    ctx.damage_rect(band);
                }
            }
            return Some(if H::SINGLE_LINE {
                super::caret_edit::single_line_nav_result(direction, moved)
            } else {
                EventResult::Handled
            });
        }
        _ => return None,
    }
    Some(EventResult::Handled)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primary_retries_failures_and_retires_empty_selection() {
        let previous = RefCell::new(None);
        update_primary(&previous, Some("é🙂".into()), |_| false);
        assert_eq!(*previous.borrow(), None);
        update_primary(&previous, Some("é🙂".into()), |_| true);
        update_primary(&previous, Some("é🙂".into()), |_| panic!("unchanged"));
        update_primary(&previous, None, |_| panic!("empty"));
        assert_eq!(*previous.borrow(), None);
    }
}
