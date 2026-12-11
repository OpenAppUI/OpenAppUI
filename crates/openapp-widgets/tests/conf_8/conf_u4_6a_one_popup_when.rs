//! Stage A owner scope only; Heat 2 retains old doors for its remaining consumers.
fn old_owner_door(src: &str) -> bool {
    let code = strip_comments_and_strings(src);
    code.contains("ctx.mount_popup(")
        || code.contains(".dismiss_when_open(")
        || code.contains(".requires_open(")
}
#[test]
fn four_owner_files_use_only_the_signal_mounted_popup() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut survivors = Vec::new();
    for file in [
        "dropdown.rs",
        "date_picker.rs",
        "color_picker.rs",
        "menu_button.rs",
    ] {
        if old_owner_door(&std::fs::read_to_string(root.join(file)).unwrap()) {
            survivors.push(file);
        }
    }
    assert!(
        survivors.is_empty(),
        "U4-6 A owner legacy popup wiring: {survivors:?}"
    );
}
#[test]
fn detector_discriminates_legacy_wiring_from_comments_and_new_hosts() {
    assert!(old_owner_door("ctx.mount_popup(popup);"));
    assert!(old_owner_door("popup.dismiss_when_open(open);"));
    assert!(old_owner_door("popup.requires_open(parent);"));
    assert!(!old_owner_door(
        "// ctx.mount_popup(popup);\nlet s = \".dismiss_when_open(\";"
    ));
    assert!(!old_owner_door(
        "PopupWhen::from_popup(open, factory).within(&parent);"
    ));
}
pub(crate) fn strip_comments_and_strings(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .code()
        .to_owned()
}
