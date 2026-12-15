//! Pure legacy/version-4 tray click classification, independent of Win32 allocation.
#![cfg_attr(not(windows), allow(dead_code))]
use crate::{TrayButton, TrayClick, TrayClickKind};
/// Classify a Shell callback. Version 4 uses SELECT/KEYSELECT and CONTEXTMENU;
/// ignore the corresponding button-up duplicates. Hover/balloon/unknown messages
/// are not clicks. The native tray does not expose scroll events.
pub fn decode_windows_click(message: u32, version4: bool) -> Option<TrayClick> {
    let (button, kind) = match message {
        0x0400 | 0x0401 if version4 => (TrayButton::Left, TrayClickKind::Single),
        0x007b if version4 => (TrayButton::Right, TrayClickKind::Single),
        0x0202 if !version4 => (TrayButton::Left, TrayClickKind::Single),
        0x0205 if !version4 => (TrayButton::Right, TrayClickKind::Single),
        0x0203 => (TrayButton::Left, TrayClickKind::Double),
        0x0206 => (TrayButton::Right, TrayClickKind::Double),
        0x0208 => (TrayButton::Middle, TrayClickKind::Single),
        0x0209 => (TrayButton::Middle, TrayClickKind::Double),
        _ => return None,
    };
    Some(TrayClick::new(button, kind))
}
/// Copy complete Unicode scalar values into a terminated Win32 text field.
/// Never split a surrogate pair; an embedded NUL ends the native string.
pub(crate) fn fill_wide<const N: usize>(text: &str) -> [u16; N] {
    let mut output = [0; N];
    let mut position = 0;
    for character in text.chars().take_while(|c| *c != '\0') {
        let mut units = [0; 2];
        let encoded = character.encode_utf16(&mut units);
        if position + encoded.len() >= N {
            break;
        }
        output[position..position + encoded.len()].copy_from_slice(encoded);
        position += encoded.len();
    }
    output
}

#[cfg(test)]
mod tests {
    use super::fill_wide;
    #[test]
    fn windows_text_field_termination_preserves_unicode_scalar_boundaries() {
        assert_eq!(fill_wide::<1>("x"), [0]);
        assert_eq!(fill_wide::<2>("🦀"), [0, 0]);
        assert_eq!(fill_wide::<3>("🦀"), [0xd83e, 0xdd80, 0]);
        assert_eq!(fill_wide::<4>("a🦀z"), [97, 0xd83e, 0xdd80, 0]);
        assert_eq!(fill_wide::<4>("x\0z"), [120, 0, 0, 0]);
    }
}
