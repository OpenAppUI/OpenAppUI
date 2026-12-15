//! Windows click grammar is pure and version-specific; ordinary button-up duplicates are suppressed.
use openapp_platform_services::{
    tray_decode::decode_windows_click, TrayButton, TrayClick, TrayClickKind,
};
#[test]
fn seam_windows_tray_callback_table_preserves_supported_clicks_and_rejects_duplicates() {
    for (message, version, button, kind) in [
        (0x202, false, TrayButton::Left, TrayClickKind::Single),
        (0x205, false, TrayButton::Right, TrayClickKind::Single),
        (0x400, true, TrayButton::Left, TrayClickKind::Single),
        (0x401, true, TrayButton::Left, TrayClickKind::Single),
        (0x7b, true, TrayButton::Right, TrayClickKind::Single),
        (0x203, true, TrayButton::Left, TrayClickKind::Double),
        (0x206, true, TrayButton::Right, TrayClickKind::Double),
        (0x208, true, TrayButton::Middle, TrayClickKind::Single),
        (0x209, false, TrayButton::Middle, TrayClickKind::Double),
    ] {
        assert_eq!(
            decode_windows_click(message, version),
            Some(TrayClick::new(button, kind))
        );
    }
    for (message, version) in [
        (0x202, true),
        (0x205, true),
        (0x400, false),
        (0x401, false),
        (0x7b, false),
        (0x200, true),
        (0x20a, true),
        (0x402, true),
        (0xffff, true),
    ] {
        assert_eq!(decode_windows_click(message, version), None);
    }
}
