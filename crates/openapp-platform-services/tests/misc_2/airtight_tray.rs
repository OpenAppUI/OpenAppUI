//! AIRTIGHT integration coverage for the `openapp_platform_services::tray`
//! module — Phase 5.0-platform-services airtight-hardening **H1**.
//!
//! Module under test: `crates/openapp-platform-services/src/tray.rs` — the
//! `TrayService` trait (`install` / `update` / `remove` / `backend_kind`), the
//! rich `#[non_exhaustive]` payload types (`TrayConfig`, `TrayClick`,
//! `TrayButton`, `TrayClickKind`, `TrayOp`, `ServiceBackendKind`), the
//! `TrayIcon` reuse / structural twin, the `TrayHandle` (click `Signal` +
//! post-install setters), the __test-support `MockTrayService` / `MockTrayHandle`
//! op-log + click driver, and the always-exported `NoopTrayService` inert
//! fallback.
//!
//! # House test doctrine
//!
//! - DETERMINISTIC ONLY: no sleeps / wall-clock / network / thread::spawn. The
//!   signal seams drive the real `openapp_signals` path under a `SignalScope`,
//!   exactly like the shipped `seam_p5ps_url_deep_link_mock_to_signal.rs` /
//!   `seam_p5ps_tray_mock_click_signal_to_effect.rs` idiom.
//! - AP#15 BAND-AID IMMUNITY: every behavioral assertion reads a PRODUCTION
//!   observable — the shared `MockTrayHandle::ops()` op-log, or the value an
//!   `effect()` subscribed to the handle's click `Signal` appends/sets; never a
//!   return-value-only proxy. A hardcoded-return stub of the mock fails these.
//! - These tests are GREEN against the shipped, correct `tray.rs`. They are a
//!   coverage / regression harness, NOT intentionally-RED guards — they do not
//!   touch the `spec_red_*` files or the macOS manual tests.
//!
//! # macOS / non-macOS surface split
//!
//! The `#[cfg(target_os = "macos")]` FFI bodies (`flash_macos`,
//! `from_macos_item`, the `NSStatusItem` retain plumbing) live in `src/macos/*`
//! and are not reachable headlessly — this file covers the pure-Rust trait /
//! Mock / Noop / struct / enum / Signal surface. On macOS `TrayIcon` is the
//! `status_item::TrayIcon` re-export; the constructors / variants this file uses
//! (`system_template` / `SystemTemplate` / `from_path` / `FromPath` /
//! `from_bytes` / `FromBytes`) are shared by both the macOS re-export and the
//! non-macOS twin, so the file compiles + passes under the CI macOS invocation
//! `cargo test -p openapp-platform-services --no-default-features
//! --features __test-support,fs-watch`.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use openapp_platform::PlatformError;
use openapp_platform_services::{
    MenuDef, MenuItem, MockTrayHandle, MockTrayService, NoopTrayService, ServiceBackendKind,
    TrayButton, TrayClick, TrayClickKind, TrayConfig, TrayHandle, TrayIcon, TrayOp, TrayService,
};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};

// ───────────────────────────────────────────────────────────────────────────
// Singleton signals-runtime worker thread (the main-thread-affinity serializer).
//
// Reproduced verbatim (modulo the worker-thread name) from the shipped
// `tests/airtight_filesystem.rs`. Every test body that touches a
// `Signal` / `SignalRuntime` / `MockTrayService::new` routes through
// `h1tray_on_main` so all signal work in this binary happens on ONE thread.
// ───────────────────────────────────────────────────────────────────────────

/// Run `f` on the singleton signals-runtime worker thread, propagating any panic
/// back to the calling test thread so assert failures surface normally.
use openapp_test_worker::on_main as h1tray_on_main;

// ─────────────────────────────────────────────────────────────────────
// Local helpers (prefixed to avoid cross-file collisions)
// ─────────────────────────────────────────────────────────────────────

/// A two-item menu used to assert `MenuDef` payload identity (`label`) survives
/// the op-log round-trip without depending on any `PartialEq` (it has none).
fn h1_sample_menu(label: &str) -> MenuDef {
    MenuDef::new(
        label,
        vec![
            MenuItem::item(
                "Open",
                None,
                "u48.fixture.crates.openapp-platform-services.tests.misc_2.airtight_tray.rs:76",
                openapp_signals::Event::new(),
            ),
            MenuItem::separator(),
        ],
    )
}

/// Build a live `TrayHandle` (the only public route is via a mock install) so
/// the `NoopTrayService::update` / `remove` inert branches — which still take a
/// `&TrayHandle` / `TrayHandle` — can be exercised headlessly. The noop ignores
/// the handle entirely.
fn h1_handle_via_mock() -> TrayHandle {
    let mock = MockTrayService::new();
    mock.install(TrayConfig::new())
        .expect("MockTrayService::install is infallible")
}

// ─────────────────────────────────────────────────────────────────────
// TrayButton — both variants, all derives (Clone/Copy/Debug/PartialEq/Eq)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_button_variants_eq_clone_copy_debug() {
    h1tray_on_main(|| {
        // Each variant constructs.
        let left = TrayButton::Left;
        let right = TrayButton::Right;

        // PartialEq / Eq: equal-to-self, distinct-from-other.
        assert_eq!(left, TrayButton::Left);
        assert_eq!(right, TrayButton::Right);
        assert_ne!(left, right);

        // Copy semantics — `left` is still usable after a by-value move into a fn.
        let copied = left;
        assert_eq!(copied, left);

        // Clone returns an equal value.
        assert_eq!(left.clone(), TrayButton::Left);

        // Debug renders the variant name.
        assert_eq!(format!("{left:?}"), "Left");
        assert_eq!(format!("{right:?}"), "Right");
    });
}

// ─────────────────────────────────────────────────────────────────────
// TrayClickKind — Single / Double / Scroll{delta}, all derives (no Eq: f64)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_click_kind_single_double_scroll_eq_and_debug() {
    h1tray_on_main(|| {
        let single = TrayClickKind::Single;
        let double = TrayClickKind::Double;
        let scroll_up = TrayClickKind::Scroll { delta: 3.5 };
        let scroll_up2 = TrayClickKind::Scroll { delta: 3.5 };
        let scroll_down = TrayClickKind::Scroll { delta: -1.0 };

        // PartialEq across + within variants (TrayClickKind is PartialEq, NOT Eq —
        // the Scroll delta is f64).
        assert_eq!(single, TrayClickKind::Single);
        assert_eq!(double, TrayClickKind::Double);
        assert_ne!(single, double);

        // Scroll equality is delta-sensitive.
        assert_eq!(scroll_up, scroll_up2);
        assert_ne!(scroll_up, scroll_down);
        assert_ne!(scroll_up, single);

        // Copy + Clone.
        let copied = scroll_up;
        assert_eq!(copied, scroll_up);
        assert_eq!(scroll_down.clone(), TrayClickKind::Scroll { delta: -1.0 });

        // The Scroll delta is readable back via a destructuring match.
        match scroll_up {
            TrayClickKind::Scroll { delta } => assert_eq!(delta, 3.5),
            other => panic!("expected Scroll, got {other:?}"),
        }

        // Debug renders each variant.
        assert_eq!(format!("{single:?}"), "Single");
        assert_eq!(format!("{double:?}"), "Double");
        assert!(
            format!("{scroll_up:?}").contains("Scroll"),
            "Scroll Debug should name the variant, got {:?}",
            format!("{scroll_up:?}")
        );
        assert!(
            format!("{scroll_up:?}").contains("3.5"),
            "Scroll Debug should carry the delta, got {:?}",
            format!("{scroll_up:?}")
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// TrayClick — `new` constructor + public fields + Clone/Debug/PartialEq
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_click_new_sets_button_and_kind_and_reads_back() {
    h1tray_on_main(|| {
        let click = TrayClick::new(TrayButton::Right, TrayClickKind::Double);
        // Read back every public field.
        assert_eq!(click.button, TrayButton::Right);
        assert_eq!(click.kind, TrayClickKind::Double);
    });
}

#[test]
fn tray_click_eq_clone_debug() {
    h1tray_on_main(|| {
        let a = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
        let b = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
        let c = TrayClick::new(TrayButton::Right, TrayClickKind::Single);
        let d = TrayClick::new(TrayButton::Left, TrayClickKind::Double);

        // Whole-struct PartialEq: equal iff BOTH button and kind match.
        assert_eq!(a, b);
        assert_ne!(a, c); // button differs
        assert_ne!(a, d); // kind differs

        // Clone yields an equal value.
        assert_eq!(a.clone(), a);

        // Debug carries both fields.
        let dbg = format!("{a:?}");
        assert!(dbg.contains("button"), "Debug should name `button`: {dbg}");
        assert!(dbg.contains("kind"), "Debug should name `kind`: {dbg}");
        assert!(dbg.contains("Left"), "Debug should carry the button: {dbg}");
        assert!(dbg.contains("Single"), "Debug should carry the kind: {dbg}");
    });
}

#[test]
fn tray_click_carries_scroll_delta_payload() {
    h1tray_on_main(|| {
        let scroll = TrayClick::new(TrayButton::Left, TrayClickKind::Scroll { delta: -7.25 });
        match scroll.kind {
            TrayClickKind::Scroll { delta } => assert_eq!(delta, -7.25),
            other => panic!("expected a Scroll kind, got {other:?}"),
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// TrayIcon — every constructor + variant + Clone/Debug (shared macOS/twin API)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_icon_system_template_constructor_and_variant() {
    h1tray_on_main(|| {
        let icon = TrayIcon::system_template("bell");
        // The `seam_p5ps_tray_mock_backend_op_sequence` witness pins exactly this
        // variant shape; assert it round-trips here too.
        assert!(
            matches!(icon, TrayIcon::SystemTemplate("bell")),
            "system_template should construct SystemTemplate(\"bell\"), got {icon:?}"
        );
        // Clone + Debug.
        let cloned = icon.clone();
        assert!(matches!(cloned, TrayIcon::SystemTemplate("bell")));
        assert!(format!("{icon:?}").contains("SystemTemplate"));
        assert!(format!("{icon:?}").contains("bell"));
    });
}

#[test]
fn tray_icon_from_path_constructor_and_variant() {
    h1tray_on_main(|| {
        let icon = TrayIcon::from_path("/tmp/openapp-tray.png");
        match &icon {
            TrayIcon::FromPath { path: p, .. } => {
                assert_eq!(p, &PathBuf::from("/tmp/openapp-tray.png"))
            }
            other => panic!("from_path should construct FromPath, got {other:?}"),
        }
        // Clone preserves the path.
        match icon.clone() {
            TrayIcon::FromPath { path: p, .. } => {
                assert_eq!(p, PathBuf::from("/tmp/openapp-tray.png"))
            }
            other => panic!("clone should preserve FromPath, got {other:?}"),
        }
        assert!(format!("{icon:?}").contains("FromPath"));
    });
}

#[test]
fn tray_icon_from_bytes_constructor_and_variant() {
    h1tray_on_main(|| {
        let bytes: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47];
        let icon = TrayIcon::from_bytes(bytes.clone());
        match &icon {
            TrayIcon::FromBytes { bytes: b, .. } => assert_eq!(&b[..], &bytes[..]),
            other => panic!("from_bytes should construct FromBytes, got {other:?}"),
        }
        // Clone is cheap (Arc bump) and preserves the bytes.
        match icon.clone() {
            TrayIcon::FromBytes { bytes: b, .. } => assert_eq!(&b[..], &bytes[..]),
            other => panic!("clone should preserve FromBytes, got {other:?}"),
        }
        assert!(format!("{icon:?}").contains("FromBytes"));
    });
}

// ─────────────────────────────────────────────────────────────────────
// MUTANT KILLERS — TrayIcon constructors must return the EXACT variant+payload,
// NOT a hardcoded fallback. These are PURE value-type asserts (no Signal / no
// Mock*), so they run in the broadest cargo-mutants config (where the
// `__test-support`-gated mock tests above are not compiled) and need no
// `h1tray_on_main` wrapper. A `from_path(p) -> Default::default()` /
// `from_bytes(b) -> Default::default()` / `system_template(n) -> Default::default()`
// mutant returns a DIFFERENT (or non-constructible) value than the spelled
// variant — these asserts pin the producer-side observable so the mutant cannot
// hide. (On the non-macOS twin `TrayIcon: !Default`, so the mutant is unviable;
// on macOS `TrayIcon = status_item::Icon` is likewise `!Default` — but if a
// future Default ever lands, these still hold the line.)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mut_kill_tray_icon_from_path_returns_exact_frompath_payload() {
    // Two DISTINCT paths so a "return a fixed constant" mutant can't match both:
    // each constructor call must reflect ITS OWN argument back.
    let p1 = TrayIcon::from_path("/tmp/openapp-one.png");
    let p2 = TrayIcon::from_path("/var/openapp-two.png");

    match p1 {
        TrayIcon::FromPath { path: p, .. } => assert_eq!(
            p,
            PathBuf::from("/tmp/openapp-one.png"),
            "from_path must reflect its OWN argument as FromPath(path), not a fixed/default value"
        ),
        other => panic!("from_path must return TrayIcon::FromPath, got {other:?}"),
    }
    match p2 {
        TrayIcon::FromPath { path: p, .. } => assert_eq!(p, PathBuf::from("/var/openapp-two.png")),
        other => panic!("from_path must return TrayIcon::FromPath, got {other:?}"),
    }
}

#[test]
fn mut_kill_tray_icon_from_bytes_returns_exact_frombytes_payload() {
    // Distinct non-empty byte runs: a default/empty `Arc<[u8]>` (the natural
    // Default::default() shape) is empty, so the non-empty-byte assert kills it;
    // two distinct payloads kill a "fixed constant" mutant too.
    let b1: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47];
    let b2: Vec<u8> = vec![0x01, 0x02, 0x03];
    let i1 = TrayIcon::from_bytes(b1.clone());
    let i2 = TrayIcon::from_bytes(b2.clone());

    match i1 {
        TrayIcon::FromBytes { bytes: b, .. } => {
            assert!(
                !b.is_empty(),
                "from_bytes must NOT return an empty/default byte buffer"
            );
            assert_eq!(&b[..], &b1[..], "from_bytes must carry its OWN bytes");
        }
        other => panic!("from_bytes must return TrayIcon::FromBytes, got {other:?}"),
    }
    match i2 {
        TrayIcon::FromBytes { bytes: b, .. } => assert_eq!(&b[..], &b2[..]),
        other => panic!("from_bytes must return TrayIcon::FromBytes, got {other:?}"),
    }
}

#[test]
fn mut_kill_tray_icon_system_template_returns_exact_name() {
    // Two distinct names — a fixed/default constant cannot reflect both.
    let a = TrayIcon::system_template("bell");
    let b = TrayIcon::system_template("gearshape");

    match a {
        TrayIcon::SystemTemplate(name) => assert_eq!(
            name, "bell",
            "system_template must reflect its OWN name argument, not a fixed/default value"
        ),
        other => panic!("system_template must return TrayIcon::SystemTemplate, got {other:?}"),
    }
    match b {
        TrayIcon::SystemTemplate(name) => assert_eq!(name, "gearshape"),
        other => panic!("system_template must return TrayIcon::SystemTemplate, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────
// MUTANT KILLER — TrayConfig::with_icon must CARRY the icon (a
// `with_icon -> Default::default()` mutant returns an all-None config; this
// pins the icon field is populated with the EXACT variant+payload the caller
// set). TrayConfig DOES derive Default, so this mutant IS viable — this is the
// load-bearing kill. Pure value-type, no on_main wrapper needed.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mut_kill_tray_config_with_icon_carries_the_icon() {
    // FromPath payload so a Default (all-None) mutant is unambiguously caught:
    // Default::default() yields icon == None, failing the Some(FromPath(...)) match.
    let cfg = TrayConfig::new().with_icon(TrayIcon::from_path("/tmp/with-icon.png"));
    match &cfg.icon {
        Some(TrayIcon::FromPath { path: p, .. }) => assert_eq!(
            p,
            &PathBuf::from("/tmp/with-icon.png"),
            "with_icon must carry the EXACT icon set, not a default (all-None) config"
        ),
        other => panic!(
            "with_icon must populate icon with Some(FromPath(...)), got {other:?} \
             (a `-> Default::default()` mutant yields None here)"
        ),
    }

    // Also verify with a SystemTemplate icon — distinct payload kills a
    // fixed-constant mutant, and confirms with_icon leaves the other fields None
    // (so it is genuinely the builder, not a wholesale replacement).
    let cfg2 = TrayConfig::new().with_icon(TrayIcon::system_template("inbox"));
    assert!(
        matches!(cfg2.icon, Some(TrayIcon::SystemTemplate("inbox"))),
        "with_icon must carry the SystemTemplate icon, got {:?}",
        cfg2.icon
    );
    assert!(
        cfg2.tooltip.is_none(),
        "with_icon must not populate tooltip"
    );
    assert!(cfg2.menu.is_none(), "with_icon must not populate menu");
}

// ─────────────────────────────────────────────────────────────────────
// TrayConfig — new / default / every with_* builder + field read-back + derives
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_config_new_and_default_are_all_none() {
    h1tray_on_main(|| {
        let viaa = TrayConfig::new();
        assert!(viaa.icon.is_none(), "new() icon must be None");
        assert!(viaa.tooltip.is_none(), "new() tooltip must be None");
        assert!(viaa.menu.is_none(), "new() menu must be None");

        let viab = TrayConfig::default();
        assert!(viab.icon.is_none(), "default() icon must be None");
        assert!(viab.tooltip.is_none(), "default() tooltip must be None");
        assert!(viab.menu.is_none(), "default() menu must be None");
    });
}

#[test]
fn tray_config_with_icon_sets_only_icon() {
    h1tray_on_main(|| {
        let cfg = TrayConfig::new().with_icon(TrayIcon::system_template("gear"));
        assert!(
            matches!(cfg.icon, Some(TrayIcon::SystemTemplate("gear"))),
            "with_icon must set the icon field, got {:?}",
            cfg.icon
        );
        assert!(cfg.tooltip.is_none(), "with_icon must not touch tooltip");
        assert!(cfg.menu.is_none(), "with_icon must not touch menu");
    });
}

#[test]
fn tray_config_with_tooltip_accepts_into_string() {
    h1tray_on_main(|| {
        // `with_tooltip` takes `impl Into<String>` — exercise both &str and String.
        let from_str = TrayConfig::new().with_tooltip("hover me");
        assert_eq!(from_str.tooltip.as_deref(), Some("hover me"));

        let owned = String::from("owned tip");
        let from_string = TrayConfig::new().with_tooltip(owned);
        assert_eq!(from_string.tooltip.as_deref(), Some("owned tip"));
        assert!(from_str.icon.is_none() && from_str.menu.is_none());
    });
}

#[test]
fn tray_config_with_menu_sets_menu_label() {
    h1tray_on_main(|| {
        let cfg = TrayConfig::new().with_menu(h1_sample_menu("Root"));
        assert_eq!(
            cfg.menu.as_ref().map(|m| m.label.peek()).as_deref(),
            Some("Root"),
            "with_menu must carry the MenuDef (label identity)"
        );
        // The menu items survive too.
        assert_eq!(
            cfg.menu.as_ref().map(|m| m.items.len()),
            Some(2),
            "the two-item menu's items must survive the builder"
        );
    });
}

#[test]
fn tray_config_builder_chains_all_three_fields() {
    h1tray_on_main(|| {
        let cfg = TrayConfig::new()
            .with_icon(TrayIcon::system_template("star"))
            .with_tooltip("all set")
            .with_menu(h1_sample_menu("Chained"));

        assert!(matches!(cfg.icon, Some(TrayIcon::SystemTemplate("star"))));
        assert_eq!(cfg.tooltip.as_deref(), Some("all set"));
        assert_eq!(
            cfg.menu.as_ref().map(|m| m.label.peek()).as_deref(),
            Some("Chained")
        );
    });
}

#[test]
fn tray_config_clone_and_debug() {
    h1tray_on_main(|| {
        let cfg = TrayConfig::new()
            .with_icon(TrayIcon::system_template("clone-me"))
            .with_tooltip("cfg tip")
            .with_menu(h1_sample_menu("CloneMenu"));

        // Clone preserves every field (TrayConfig is NOT PartialEq — assert
        // field-by-field, the shape the shipped seam uses).
        let cloned = cfg.clone();
        assert!(matches!(
            cloned.icon,
            Some(TrayIcon::SystemTemplate("clone-me"))
        ));
        assert_eq!(cloned.tooltip.as_deref(), Some("cfg tip"));
        assert_eq!(
            cloned.menu.as_ref().map(|m| m.label.peek()).as_deref(),
            Some("CloneMenu")
        );

        // Debug names all three fields.
        let dbg = format!("{cfg:?}");
        assert!(dbg.contains("icon"), "Debug should name icon: {dbg}");
        assert!(dbg.contains("tooltip"), "Debug should name tooltip: {dbg}");
        assert!(dbg.contains("menu"), "Debug should name menu: {dbg}");
    });
}

// ─────────────────────────────────────────────────────────────────────
// ServiceBackendKind — every variant + Clone/Copy/Debug/PartialEq/Eq
// ─────────────────────────────────────────────────────────────────────

#[test]
fn service_backend_kind_all_variants_distinct_and_eq() {
    h1tray_on_main(|| {
        // Construct every variant (exhaustive enumeration of the discriminant).
        let all = [
            ServiceBackendKind::MacosNotification,
            ServiceBackendKind::MacosFileSystem,
            ServiceBackendKind::MacosUrl,
            ServiceBackendKind::MacosTray,
            ServiceBackendKind::Noop,
        ];

        // Eq / reflexivity: each variant equals itself.
        for kind in all.iter() {
            assert_eq!(*kind, *kind);
        }

        // Pairwise distinctness — every pair of DIFFERENT variants is unequal.
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                if i != j {
                    assert_ne!(a, b, "variants {i} and {j} must be distinct");
                }
            }
        }
    });
}

#[test]
fn service_backend_kind_copy_clone_debug() {
    h1tray_on_main(|| {
        let kind = ServiceBackendKind::MacosTray;
        // Copy: usable after a move-by-value.
        let copied = kind;
        assert_eq!(copied, kind);
        // Clone.
        assert_eq!(kind.clone(), ServiceBackendKind::MacosTray);
        // Debug renders the exact variant identifier.
        assert_eq!(format!("{kind:?}"), "MacosTray");
        assert_eq!(format!("{:?}", ServiceBackendKind::Noop), "Noop");
    });
}

// ─────────────────────────────────────────────────────────────────────
// TrayOp — every variant constructs + Clone + Debug (no PartialEq — match it)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_op_install_update_remove_flash_construct_and_debug() {
    h1tray_on_main(|| {
        let install = TrayOp::Install(TrayConfig::new().with_tooltip("i"));
        let update = TrayOp::Update(TrayConfig::new().with_tooltip("u"));
        let remove = TrayOp::Remove;
        let flash = TrayOp::Flash;

        // Each variant is distinguishable via matches! (TrayOp has no PartialEq).
        assert!(matches!(install, TrayOp::Install(_)));
        assert!(matches!(update, TrayOp::Update(_)));
        assert!(matches!(remove, TrayOp::Remove));
        assert!(matches!(flash, TrayOp::Flash));

        // The payload-carrying variants expose their TrayConfig.
        if let TrayOp::Install(spec) = &install {
            assert_eq!(spec.tooltip.as_deref(), Some("i"));
        } else {
            panic!("install should be Install");
        }

        // Clone preserves the variant + payload.
        let cloned = install.clone();
        if let TrayOp::Install(spec) = cloned {
            assert_eq!(spec.tooltip.as_deref(), Some("i"));
        } else {
            panic!("cloned install should still be Install");
        }

        // Debug names each variant.
        assert!(format!("{install:?}").contains("Install"));
        assert!(format!("{update:?}").contains("Update"));
        assert_eq!(format!("{remove:?}"), "Remove");
        assert_eq!(format!("{flash:?}"), "Flash");
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockTrayService — backend_kind + Default + the op-log observable
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_tray_service_backend_kind_is_noop() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        assert_eq!(
            mock.backend_kind(),
            ServiceBackendKind::Noop,
            "a test double drives no platform: MockTrayService reports Noop"
        );
    });
}

#[test]
fn mock_tray_service_default_matches_new() {
    h1tray_on_main(|| {
        // Default is the documented equivalent of new() — both seed an empty op-log
        // (an empty handle reads no ops before any install).
        let viaa = MockTrayService::default();
        let log = viaa.handle();
        assert!(
            log.ops().is_empty(),
            "a fresh MockTrayService (via Default) must start with an empty op-log"
        );
    });
}

#[test]
fn mock_tray_service_fresh_op_log_is_empty() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        assert!(
            log.ops().is_empty(),
            "before any install/update/remove, the shared op-log must be empty, got {:?}",
            log.ops()
        );
    });
}

#[test]
fn mock_tray_install_records_install_op_with_payload() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();

        let cfg = TrayConfig::new()
            .with_icon(TrayIcon::system_template("inbox"))
            .with_tooltip("installed");
        let _handle = mock
            .install(cfg)
            .expect("MockTrayService::install is infallible");

        let ops = log.ops();
        assert_eq!(ops.len(), 1, "install must record exactly one op");
        match &ops[0] {
            TrayOp::Install(spec) => {
                assert!(matches!(spec.icon, Some(TrayIcon::SystemTemplate("inbox"))));
                assert_eq!(spec.tooltip.as_deref(), Some("installed"));
                assert!(spec.menu.is_none());
            }
            other => panic!("expected Install op, got {other:?}"),
        }
    });
}

#[test]
fn mock_tray_update_records_update_op_with_payload() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        let cfg = TrayConfig::new().with_menu(h1_sample_menu("Updated"));
        mock.update(&handle, cfg)
            .expect("MockTrayService::update is infallible");

        let ops = log.ops();
        // [Install(default), Update(cfg)]
        assert_eq!(ops.len(), 2, "install + update must record two ops");
        match &ops[1] {
            TrayOp::Update(spec) => {
                assert_eq!(
                    spec.menu.as_ref().map(|m| m.label.peek()).as_deref(),
                    Some("Updated")
                );
            }
            other => panic!("expected Update op at index 1, got {other:?}"),
        }
    });
}

#[test]
fn mock_tray_remove_records_remove_op_and_consumes_handle() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        mock.remove(handle); // consumes the handle (by value)

        let ops = log.ops();
        assert_eq!(ops.len(), 2, "install + remove must record two ops");
        assert!(
            matches!(ops[1], TrayOp::Remove),
            "the second op must be Remove, got {:?}",
            ops[1]
        );
    });
}

#[test]
fn mock_tray_multiple_handles_share_one_op_log() {
    h1tray_on_main(|| {
        // `handle()` clones an Arc onto the SAME op-log — two handles observe the
        // same writes (the shared-ownership contract; a decoupled handle would
        // read an empty log).
        let mock = MockTrayService::new();
        let log_a: MockTrayHandle = mock.handle();
        let log_b: MockTrayHandle = mock.handle();

        let _h = mock
            .install(TrayConfig::new().with_tooltip("shared"))
            .expect("install is infallible");

        assert_eq!(log_a.ops().len(), 1, "handle A must see the install");
        assert_eq!(log_b.ops().len(), 1, "handle B must see the same install");

        // MockTrayHandle is Clone — a clone shares the same log too.
        let log_a2 = log_a.clone();
        assert_eq!(log_a2.ops().len(), 1, "a cloned handle shares the same log");
    });
}

// ─────────────────────────────────────────────────────────────────────
// TrayHandle post-install setters — every setter records a TrayOp::Update/Flash
// onto the SHARED op-log (the band-aid-immune observable, AP#15)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_handle_flash_records_flash_op() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.flash();

        let ops = log.ops();
        // [Install, Flash]
        assert_eq!(ops.len(), 2, "install + flash must record two ops");
        assert!(
            matches!(ops[1], TrayOp::Flash),
            "flash() must record TrayOp::Flash, got {:?}",
            ops[1]
        );
    });
}

#[test]
fn tray_handle_set_tooltip_records_update_with_only_tooltip() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_tooltip(Some("hovering".to_string()));

        let ops = log.ops();
        match &ops[1] {
            TrayOp::Update(spec) => {
                assert_eq!(spec.tooltip.as_deref(), Some("hovering"));
                assert!(spec.icon.is_none(), "set_tooltip must clear icon");
                assert!(spec.menu.is_none(), "set_tooltip must clear menu");
            }
            other => panic!("set_tooltip must record an Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_set_tooltip_none_records_update_clearing_tooltip() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_tooltip(None);

        match &log.ops()[1] {
            TrayOp::Update(spec) => assert!(
                spec.tooltip.is_none(),
                "set_tooltip(None) must record an Update with no tooltip"
            ),
            other => panic!("expected Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_set_icon_records_update_with_only_icon() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_icon(Some(TrayIcon::system_template("new-icon")));

        match &log.ops()[1] {
            TrayOp::Update(spec) => {
                assert!(matches!(
                    spec.icon,
                    Some(TrayIcon::SystemTemplate("new-icon"))
                ));
                assert!(spec.tooltip.is_none(), "set_icon must clear tooltip");
                assert!(spec.menu.is_none(), "set_icon must clear menu");
            }
            other => panic!("set_icon must record an Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_set_icon_none_records_update_clearing_icon() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_icon(None);

        match &log.ops()[1] {
            TrayOp::Update(spec) => assert!(
                spec.icon.is_none(),
                "set_icon(None) must record an Update with no icon"
            ),
            other => panic!("expected Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_set_menu_records_update_with_only_menu() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_menu(Some(h1_sample_menu("HandleMenu")));

        match &log.ops()[1] {
            TrayOp::Update(spec) => {
                assert_eq!(
                    spec.menu.as_ref().map(|m| m.label.peek()).as_deref(),
                    Some("HandleMenu")
                );
                assert!(spec.icon.is_none(), "set_menu must clear icon");
                assert!(spec.tooltip.is_none(), "set_menu must clear tooltip");
            }
            other => panic!("set_menu must record an Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_set_menu_none_records_update_clearing_menu() {
    h1tray_on_main(|| {
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new())
            .expect("install is infallible");

        handle.set_menu(None);

        match &log.ops()[1] {
            TrayOp::Update(spec) => assert!(
                spec.menu.is_none(),
                "set_menu(None) must record an Update with no menu"
            ),
            other => panic!("expected Update op, got {other:?}"),
        }
    });
}

#[test]
fn tray_handle_setters_accumulate_in_order_on_shared_log() {
    h1tray_on_main(|| {
        // Drive every post-install setter in sequence; the op-log must record the
        // EXACT ordered sequence (a mis-ordering / coalescing handle fails here).
        let mock = MockTrayService::new();
        let log = mock.handle();
        let handle = mock
            .install(TrayConfig::new().with_tooltip("init"))
            .expect("install is infallible");

        handle.set_icon(Some(TrayIcon::system_template("a")));
        handle.set_tooltip(Some("b".to_string()));
        handle.set_menu(Some(h1_sample_menu("c")));
        handle.flash();

        let ops = log.ops();
        // [Install, Update(icon a), Update(tooltip b), Update(menu c), Flash]
        assert_eq!(
            ops.len(),
            5,
            "install + 3 setters + flash = 5 ops, got {ops:?}"
        );
        assert!(matches!(ops[0], TrayOp::Install(_)));
        assert!(
            matches!(&ops[1], TrayOp::Update(s) if matches!(s.icon, Some(TrayIcon::SystemTemplate("a"))))
        );
        assert!(matches!(&ops[2], TrayOp::Update(s) if s.tooltip.as_deref() == Some("b")));
        assert!(
            matches!(&ops[3], TrayOp::Update(s) if s.menu.as_ref().map(|m| m.label.peek()).as_deref() == Some("c"))
        );
        assert!(matches!(ops[4], TrayOp::Flash));
    });
}

// ─────────────────────────────────────────────────────────────────────
// MockTrayService click Signal seam — the canonical AP#15 signal idiom.
// Drives the REAL signal path: effect subscribes -> trigger -> flush -> observe.
// Pins the one-set-per-flush ordered contract (flush BETWEEN emits).
// ─────────────────────────────────────────────────────────────────────

#[test]
fn mock_tray_click_signal_seeded_none_then_single_observed_through_effect() {
    h1tray_on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockTrayService::new();
            let handle = mock
                .install(TrayConfig::new())
                .expect("install is infallible");

            // Spy effect on the handle's click signal — the value seen INSIDE a
            // production effect, never a getter on the mock.
            let seen: Rc<Cell<Option<TrayClick>>> = Rc::new(Cell::new(None));
            let seen_eff = Rc::clone(&seen);
            let click = handle.click_signal();
            let _eff = guarded_effect(move || {
                seen_eff.set(click.get());
            });

            // Baseline: the registration run observes the seeded `None`.
            SignalRuntime::flush();
            assert_eq!(
                seen.take(),
                None,
                "before trigger, the effect must observe the seeded None click"
            );

            // The production trigger under test.
            let event = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
            mock.trigger(event.clone());
            SignalRuntime::flush();
            assert_eq!(
                seen.take(),
                Some(event),
                "after trigger + flush, the effect must observe the EXACT TrayClick \
                 through the production signal path"
            );
        });
    });
}

#[test]
fn mock_tray_click_signal_ordered_stream_one_set_per_flush() {
    h1tray_on_main(|| {
        // Pin the one-set-per-flush contract: flush BETWEEN each emit so EVERY
        // click is observed in order. A coalescing producer (batch then one flush)
        // would drop all-but-last → the ordered Vec would not equal the full
        // sequence.
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockTrayService::new();
            let handle = mock
                .install(TrayConfig::new())
                .expect("install is infallible");

            let seen: Rc<RefCell<Vec<TrayClick>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let click = handle.click_signal();
            let _eff = guarded_effect(move || {
                if let Some(c) = click.get() {
                    seen_eff.borrow_mut().push(c);
                }
            });

            // Baseline `None` pushes nothing.
            SignalRuntime::flush();
            assert!(
                seen.borrow().is_empty(),
                "seeded None must push nothing, got {:?}",
                seen.borrow()
            );

            let c1 = TrayClick::new(TrayButton::Left, TrayClickKind::Single);
            let c2 = TrayClick::new(TrayButton::Right, TrayClickKind::Double);
            let c3 = TrayClick::new(TrayButton::Left, TrayClickKind::Scroll { delta: 2.0 });

            // One set per flush — the band-aid-immune ordered observable.
            mock.trigger(c1.clone());
            SignalRuntime::flush();
            mock.trigger(c2.clone());
            SignalRuntime::flush();
            mock.trigger(c3.clone());
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![c1, c2, c3],
                "the effect must observe the EXACT ordered click stream [Left/Single, \
                 Right/Double, Left/Scroll(2.0)]; a coalescing producer would drop \
                 all-but-last"
            );
        });
    });
}

#[test]
fn mock_tray_install_handles_share_one_click_signal() {
    h1tray_on_main(|| {
        // Two handles from the SAME mock carry the SAME inner click signal — a
        // trigger fires effects subscribed via EITHER handle (the decoupled-signal
        // trap breaks exactly this).
        let scope = SignalScope::new();
        scope.run(|| {
            let mock = MockTrayService::new();
            let handle_a = mock.install(TrayConfig::new()).expect("install ok");
            let handle_b = mock.install(TrayConfig::new()).expect("install ok");

            let seen_a: Rc<Cell<Option<TrayClick>>> = Rc::new(Cell::new(None));
            let seen_b: Rc<Cell<Option<TrayClick>>> = Rc::new(Cell::new(None));
            let (ea, eb) = (Rc::clone(&seen_a), Rc::clone(&seen_b));
            let click_a = handle_a.click_signal();
            let click_b = handle_b.click_signal();
            let _ea = guarded_effect(move || ea.set(click_a.get()));
            let _eb = guarded_effect(move || eb.set(click_b.get()));

            SignalRuntime::flush();
            seen_a.take();
            seen_b.take();

            let event = TrayClick::new(TrayButton::Right, TrayClickKind::Single);
            mock.trigger(event.clone());
            SignalRuntime::flush();

            assert_eq!(
                seen_a.take(),
                Some(event.clone()),
                "a trigger must reach an effect subscribed via handle A"
            );
            assert_eq!(
                seen_b.take(),
                Some(event),
                "the SAME trigger must reach an effect subscribed via handle B \
                 (both handles share the mock's one inner click signal)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// NoopTrayService — new / Default / every trait method's inert contract +
// the Unsupported error payload (negative paths, D4/D5)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn noop_tray_service_backend_kind_is_noop_tray() {
    h1tray_on_main(|| {
        let noop = NoopTrayService::new();
        assert_eq!(
            noop.backend_kind(),
            ServiceBackendKind::Noop,
            "NoopTrayService::backend_kind must return Noop"
        );
    });
}

#[test]
fn noop_tray_service_default_constructs() {
    h1tray_on_main(|| {
        // Default is the documented equivalent of new() — both yield an Unsupported
        // install (asserted in the install test below), so just confirm Default
        // constructs and returns the Noop discriminant.
        let noop = NoopTrayService::default();
        assert_eq!(noop.backend_kind(), ServiceBackendKind::Noop);
    });
}

#[test]
fn noop_tray_install_returns_unsupported_tray_noop_error() {
    h1tray_on_main(|| {
        let noop = NoopTrayService::new();
        let result = noop.install(TrayConfig::new().with_tooltip("ignored"));

        // The negative path: NO silent Ok — the exact Unsupported variant payload.
        match result {
            Err(PlatformError::Unsupported {
                capability,
                backend,
            }) => {
                assert_eq!(capability, "tray", "Noop install capability must be `tray`");
                assert_eq!(backend, "noop", "Noop install backend must be `noop`");
            }
            Ok(_) => panic!("NoopTrayService::install must NOT return Ok (no silent failure, D4)"),
            Err(other) => panic!("expected Unsupported {{tray, noop}}, got {other:?}"),
        }
    });
}

#[test]
fn noop_tray_update_returns_unsupported_tray_noop_error() {
    h1tray_on_main(|| {
        let noop = NoopTrayService::new();
        // The noop ignores the handle; we borrow one from a mock to satisfy the
        // `&TrayHandle` signature (the only public route to a TrayHandle).
        let handle = h1_handle_via_mock();

        match noop.update(&handle, TrayConfig::new()) {
            Err(PlatformError::Unsupported {
                capability,
                backend,
            }) => {
                assert_eq!(capability, "tray");
                assert_eq!(backend, "noop");
            }
            Ok(()) => panic!("NoopTrayService::update must NOT return Ok (no silent failure, D4)"),
            Err(other) => panic!("expected Unsupported {{tray, noop}}, got {other:?}"),
        }
    });
}

#[test]
fn noop_tray_remove_is_inert_no_panic() {
    h1tray_on_main(|| {
        let noop = NoopTrayService::new();
        let handle = h1_handle_via_mock();
        // `remove` consumes the handle and is a documented no-op on the noop path —
        // it must not panic. (The observable is "returns cleanly"; there is no
        // op-log on a noop-issued handle.)
        noop.remove(handle);
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cross-type: TrayService as a trait object (`: 'static`, dyn-compatible) so
// the install/update/remove/backend_kind surface is exercised polymorphically.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn tray_service_drives_through_dyn_trait_object() {
    h1tray_on_main(|| {
        // Both impls behind one `&dyn TrayService` — pins the trait is object-safe
        // and backend_kind/install dispatch dynamically.
        let mock = MockTrayService::new();
        let log = mock.handle();
        let dyn_mock: &dyn TrayService = &mock;

        assert_eq!(dyn_mock.backend_kind(), ServiceBackendKind::Noop);
        let handle = dyn_mock
            .install(TrayConfig::new().with_tooltip("via dyn"))
            .expect("mock install via dyn is infallible");
        dyn_mock
            .update(&handle, TrayConfig::new())
            .expect("mock update via dyn is infallible");
        dyn_mock.remove(handle);

        // The dynamic dispatch drove the genuine op-log side effects.
        let ops = log.ops();
        assert_eq!(
            ops.len(),
            3,
            "dyn-dispatched install+update+remove records 3 ops"
        );
        assert!(matches!(ops[0], TrayOp::Install(_)));
        assert!(matches!(ops[1], TrayOp::Update(_)));
        assert!(matches!(ops[2], TrayOp::Remove));

        // The noop impl behind the same trait-object type returns Unsupported.
        let noop = NoopTrayService::new();
        let dyn_noop: &dyn TrayService = &noop;
        assert_eq!(dyn_noop.backend_kind(), ServiceBackendKind::Noop);
        assert!(
            matches!(
                dyn_noop.install(TrayConfig::new()),
                Err(PlatformError::Unsupported {
                    capability: "tray",
                    backend: "noop"
                })
            ),
            "noop install via dyn must be Unsupported"
        );
    });
}
