//! Heat 1 lane D — hunt U5-8 title parity (RED-first, compile-gated until the
//! door lands).
//!
//! The title is a typed capability of the one tray door: `TrayConfig::with_title`
//! at install and `TrayHandle::set_title` after, recorded on the mock op-log as
//! its OWN op (`TrayOp::SetTitle`).
//!
//! RED at base: `TrayOp::SetTitle` does not exist.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_platform_services::{
    MenuDef, MenuItem, MockTrayService, TrayConfig, TrayIcon, TrayOp, TrayService,
};

#[test]
fn install_carries_the_title_and_set_title_records_its_own_op() {
    let mock = MockTrayService::new();
    let log = mock.handle();
    let config = TrayConfig::new()
        .with_icon(TrayIcon::system_template("star"))
        .with_title("Sync")
        .with_menu(MenuDef::new(
            "Tray",
            vec![MenuItem::item(
                "Quit",
                None,
                "h1.lane-d.tray-title",
                openapp_signals::Event::new(),
            )],
        ));
    let handle = mock.install(config).expect("the mock installs");
    handle.set_title(Some("Paused".to_string()));
    handle.set_title(None);
    handle.set_tooltip(None);
    let ops = log.ops();
    assert_eq!(
        ops.len(),
        4,
        "install + two title ops + one tooltip op: {ops:?}"
    );
    assert!(
        matches!(&ops[0], TrayOp::Install(cfg) if cfg.title.as_deref() == Some("Sync") && cfg.icon.is_some() && cfg.menu.is_some()),
        "the install carries title, icon and menu: {:?}",
        ops[0]
    );
    assert!(
        matches!(&ops[1], TrayOp::SetTitle(Some(t)) if t == "Paused"),
        "set_title(Some) is a title op: {:?}",
        ops[1]
    );
    assert!(
        matches!(&ops[2], TrayOp::SetTitle(None)),
        "set_title(None) is a title op: {:?}",
        ops[2]
    );
    assert!(
        !matches!(&ops[3], TrayOp::SetTitle(_)),
        "set_tooltip(None) is not mistaken for a title clear: {:?}",
        ops[3]
    );
}
