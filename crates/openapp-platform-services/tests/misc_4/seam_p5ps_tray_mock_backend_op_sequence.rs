//! GREENFIELD acceptance witness — Phase 5.0-platform-services card p5ps-20 (Tray).
//!
//! ## is_red classification: `is_red = false` — greenfield / "compile-then-behave".
//!
//! The `TrayService` / `TrayOp` / `MockTrayService` / `MockTrayHandle` types did
//! not exist before p5ps-20 (`src/tray.rs` is NEW). This file did not COMPILE
//! before the card landed; p5ps-20 greens it by landing the real `TrayOp` enum +
//! the `MockTrayService` op-log recording, NOT by editing the test.
//!
//! ## What it asserts (band-aid-immune AP#15 observable).
//!
//! The genuine downstream observable is the `MockTrayHandle::ops()` op-log — a
//! shared `Arc<Mutex<Vec<TrayOp>>>` recording the production-path side effects of
//! `install` → `update` → `remove` (mirrors `StatusItemOp` +
//! `MockStatusItemBackend::record`, `status_item/mock.rs:43`). It is NOT a return
//! value: it is immune to a no-op install that returns a handle without recording.
//! The recorded sequence must be EXACTLY `[Install(cfg1), Update(cfg2), Remove]`,
//! including config-payload identity (icon variant / tooltip string / menu label
//! carried through each op).
//!
//! `TrayConfig` (carrying `MenuDef`'s `Rc<dyn Fn>` callbacks) is intentionally not
//! `PartialEq`, so payload identity is asserted field-by-field via `matches!` +
//! field reads — the exact shape `tests/status_item_mock_backend.rs` uses for the
//! same `StatusItemSpec`-carrying-`MenuDef` constraint.
//!
//! ## The mutation that flips this seam RED (AP#18 revert-replay).
//!
//!   1. **No-op install** — `MockTrayService::install` returns a handle WITHOUT
//!      `record(TrayOp::Install(..))`: the op-log is short → the length / sequence
//!      asserts FAIL.
//!   2. **Drop the config payload** — record `TrayOp::Install` / `Update` without
//!      the `TrayConfig`: the per-op field reads (`spec.tooltip` / `spec.icon` /
//!      `spec.menu.label`) FAIL.
//!   3. **Mis-order / coalesce** — record in a different order or merge ops: the
//!      exact 3-op `matches!` sequence FAILS.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-20).
//! Sibling shape: `tests/status_item_mock_backend.rs` (the `MockStatusItemBackend`
//! op-sequence conformance witness this clones).

#![forbid(unsafe_code)]

use openapp_platform_services::{
    MenuDef, MenuItem, MockTrayService, TrayConfig, TrayIcon, TrayOp, TrayService,
};

/// Driving `install(cfg1)` → `update(&h, cfg2)` → `remove(h)` on the mock records
/// EXACTLY `[Install(cfg1), Update(cfg2), Remove]` into the shared op-log, with
/// each config's payload (icon / tooltip / menu label) carried through. The op-log
/// is the recorded production-path side effect, NOT a return value.
#[test]
fn mock_tray_records_exact_install_update_remove_op_sequence() {
    let mock = MockTrayService::new();
    // A handle sharing the mock's op-log — the band-aid-immune observable.
    let log = mock.handle();

    // cfg1 — install input: system-template icon + tooltip, no menu.
    let cfg1 = TrayConfig::new()
        .with_icon(TrayIcon::system_template("bell"))
        .with_tooltip("first");
    // cfg2 — update input: no icon, a different tooltip, a menu (label carried).
    let cfg2 = TrayConfig::new()
        .with_tooltip("second")
        .with_menu(MenuDef::new(
            "TrayMenu",
            vec![MenuItem::item("Quit", None, "u48.fixture.crates.openapp-platform-services.tests.misc_4.seam_p5ps_tray_mock_backend_op_sequence.rs:68", openapp_signals::Event::new())],
        ));

    // === The production op-sequence under test ===
    let handle = mock
        .install(cfg1)
        .expect("MockTrayService::install is infallible");
    mock.update(&handle, cfg2)
        .expect("MockTrayService::update is infallible");
    mock.remove(handle);

    // The op-log snapshot — the genuine recorded side effect (a no-op install
    // leaves this short / empty; see the file rustdoc's RED-mutation section).
    let ops = log.ops();
    assert_eq!(
        ops.len(),
        3,
        "exactly three ops recorded (Install + Update + Remove); a no-op install \
         that records nothing leaves this short"
    );

    // Op 0: Install(cfg1) — icon = SystemTemplate("bell"), tooltip = "first", no menu.
    match &ops[0] {
        TrayOp::Install(spec) => {
            assert!(
                matches!(spec.icon, Some(TrayIcon::SystemTemplate("bell"))),
                "Install op must carry cfg1's SystemTemplate(\"bell\") icon \
                 (config-payload identity), got {:?}",
                spec.icon
            );
            assert_eq!(
                spec.tooltip.as_deref(),
                Some("first"),
                "Install op must carry cfg1's tooltip"
            );
            assert!(spec.menu.is_none(), "cfg1 carries no menu");
        }
        other => panic!("expected Install(cfg1) as op[0], got {other:?}"),
    }

    // Op 1: Update(cfg2) — no icon, tooltip = "second", menu label = "TrayMenu".
    match &ops[1] {
        TrayOp::Update(spec) => {
            assert!(spec.icon.is_none(), "cfg2 carries no icon");
            assert_eq!(
                spec.tooltip.as_deref(),
                Some("second"),
                "Update op must carry cfg2's tooltip"
            );
            assert_eq!(
                spec.menu.as_ref().map(|m| m.label.peek()).as_deref(),
                Some("TrayMenu"),
                "Update op must carry cfg2's menu (label identity)"
            );
        }
        other => panic!("expected Update(cfg2) as op[1], got {other:?}"),
    }

    // Op 2: Remove.
    assert!(
        matches!(ops[2], TrayOp::Remove),
        "expected Remove as op[2], got {:?}",
        ops[2]
    );
}
