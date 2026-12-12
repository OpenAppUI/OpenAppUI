//! **Native menus on the REAL process main thread** (card `w7-20`) — the menu
//! bar's and a tray's `NSMenu`s, read back from AppKit.
//!
//! # Why `harness = false`
//!
//! An `NSMenu` / `NSMenuItem` is built only on the AppKit main thread, and
//! libtest never runs a `#[test]` there: it spawns a thread per test even at
//! `--test-threads=1` (measured on rustc 1.96, run straight at the test binary
//! — card `w7-20`). So the four `#[ignore]` tests that used to hold these
//! checks could not run anywhere; they were dead. With `harness = false` this
//! `main()` IS the main thread (the house `print_macos_smoke` /
//! `native_lifecycle` pattern).
//!
//! # The nextest / libtest `--list` protocol
//!
//! `--list` prints each probe as `<name>: test` (none when `--ignored` is
//! asked for); a run names its probe (`<name> --exact --nocapture`) and nextest
//! gives each its own process. A bare run (no name, e.g. `cargo test`) runs
//! every probe in this process, one after another. No probe opens a window or
//! touches the screen: it installs `NSApp.mainMenu` and reads `NSMenu`s back.
//!
//! # The probes
//!
//! - `p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu` — under
//!   `MenuPolicy::Native` the `MenuDef` reaches `NSApp.mainMenu` (titles,
//!   counts, the synthesized application menu, key equivalents);
//! - `p4_8_fix2_nsmenu_action_click_fires_on_select_closure` — a click on a
//!   native row fires its `on_select` closure exactly once;
//! - `command_row_maps_checked_when_to_nsmenuitem_state` — G63: a Command
//!   row's `checked_when` is its `NSControlStateValue`;
//! - `native_submenu_item_count_follows_a_set` — G108: a dynamic submenu's
//!   live `NSMenu` follows a `set()` on its rows (the bar is not re-installed);
//! - `tray_menu_items_equal_the_menu_bar_items` — w7-20: one `MenuDef` realized
//!   as a menu-bar menu and as a tray menu yields the same rows, `NSMenuItem`
//!   by `NSMenuItem` (title, key equivalent, modifier mask, state, enabled,
//!   action, target presence, submenu), recursively.

// Windows-port Wave 0 (build-03): a `harness = false` target still needs a
// `main` on every OS; the body lives in a cfg-gated module and the non-macOS
// `main` prints a skip.
#[cfg(target_os = "macos")]
mod macos_only {
    #![allow(unsafe_op_in_unsafe_fn)]

    use std::cell::Cell;
    use std::rc::Rc;

    use objc2::rc::Retained;
    use objc2_app_kit::{
        NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu,
    };
    use objc2_foundation::{MainThreadMarker, NSProcessInfo};

    use openapp_platform::{Key, MenuPolicy, Modifiers, Shortcut, WindowId};
    use openapp_platform_services::macos::tray::tray_menu_probe;

    use openapp_platform_services::{
        register_action, set_menu_bar, set_menu_policy, ActionDef, MenuDef, MenuItem, MenuRole,
    };
    use openapp_signals::{Signal, SignalRuntime};

    type Probe = fn(MainThreadMarker);

    /// Each listed test and its probe.
    const PROBES: [(&str, Probe); 12] = [
        (
            "p4_8_fix2_appglobal_actually_installs_nsapp_mainmenu",
            installs_nsapp_mainmenu,
        ),
        (
            "p4_8_fix2_nsmenu_action_click_fires_on_select_closure",
            click_fires_on_select,
        ),
        (
            "command_row_maps_checked_when_to_nsmenuitem_state",
            command_row_checked_state,
        ),
        (
            "native_submenu_item_count_follows_a_set",
            dynamic_submenu_follows_a_set,
        ),
        (
            "tray_menu_items_equal_the_menu_bar_items",
            tray_rows_equal_bar_rows,
        ),
        (
            "u48_native_installed_menu_fires_once_and_rechecks_registered_gate",
            u48_native_installed_menu,
        ),
        // Unsafe tests T1.
        (
            "t1_tray_install_update_remove",
            t1_tray_install_update_remove,
        ),
        (
            "t1_tray_handle_setters_reach_the_button",
            t1_tray_handle_setters_reach_the_button,
        ),
        (
            "t1_tray_click_reads_the_current_event",
            t1_tray_click_reads_the_current_event,
        ),
        (
            "t1_tray_scroll_reaches_the_click_signal",
            t1_tray_scroll_reaches_the_click_signal,
        ),
        (
            "t1_context_menu_pops_up_in_a_view",
            t1_context_menu_pops_up_in_a_view,
        ),
        (
            "t1_hotkey_monitors_fire_and_remove",
            t1_hotkey_monitors_fire_and_remove,
        ),
    ];

    fn cmd(c: &str) -> Shortcut {
        Shortcut::new(Modifiers::CMD, Key::Character(c.to_string()))
    }

    /// Install `def` as the application-global menu bar and return
    /// `NSApp.mainMenu`.
    fn install_bar(mtm: MainThreadMarker, def: &MenuDef) -> Retained<NSMenu> {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
        set_menu_policy(MenuPolicy::Native).expect("set_menu_policy(Native) must succeed");
        set_menu_bar(WindowId::MAIN, def).expect("set_menu_bar under Native must succeed");
        let app = NSApplication::sharedApplication(mtm);
        unsafe { app.mainMenu() }
            .expect("NSApp.mainMenu must be installed after set_menu_bar under Native")
    }

    /// The caller's top-level menu at `index` (index 0 is the synthesized
    /// application menu).
    fn submenu_at(menu: &NSMenu, index: isize) -> Retained<NSMenu> {
        let item = unsafe { menu.itemAtIndex(index) }
            .unwrap_or_else(|| panic!("an item at index {index}"));
        unsafe { item.submenu() }
            .unwrap_or_else(|| panic!("the item at index {index} carries a submenu"))
    }

    // ── P4.8-fix2: the Native arm really installs NSApp.mainMenu ──────────

    fn installs_nsapp_mainmenu(mtm: MainThreadMarker) {
        let def = MenuDef::new(
            "IntrospectionApp",
            vec![
                MenuItem::submenu(MenuDef::new(
                    "File",
                    vec![
                        MenuItem::item("New", Some(Shortcut::new(Modifiers::CMD, Key::Character("N".into()))), "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:109", openapp_signals::Event::new()),
                        MenuItem::item("Quit", None, "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:110", openapp_signals::Event::new()),
                    ],
                )),
                MenuItem::submenu(MenuDef::new("Edit", vec![MenuItem::item("Copy", None, "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:113", openapp_signals::Event::new())])),
            ],
        );
        let main_menu = install_bar(mtm, &def);
        assert_eq!(
            unsafe { main_menu.title() }.to_string(),
            "IntrospectionApp",
            "root title = MenuDef.label"
        );
        assert_eq!(
            unsafe { main_menu.numberOfItems() },
            3,
            "3 top-level menus: the synthesized application menu + File + Edit"
        );

        let app_name = NSProcessInfo::processInfo().processName().to_string();
        let app_item =
            unsafe { main_menu.itemAtIndex(0) }.expect("the application menu at index 0");
        assert_eq!(
            unsafe { app_item.title() }.to_string(),
            app_name,
            "the app-menu title is the process name"
        );
        let app_menu = submenu_at(&main_menu, 0);
        assert_eq!(
            unsafe { app_menu.numberOfItems() },
            7,
            "About / sep / Hide / Hide Others / Show All / sep / Quit"
        );
        let quit = unsafe { app_menu.itemAtIndex(6) }.expect("Quit at app-menu index 6");
        assert_eq!(
            unsafe { quit.keyEquivalent() }.to_string(),
            "q",
            "Quit carries ⌘Q (bare key)"
        );
        assert_eq!(
            unsafe { quit.keyEquivalentModifierMask() },
            NSEventModifierFlags::NSEventModifierFlagCommand,
            "Quit's mask is exactly Command"
        );
        // CLASS E / G98: the synthesized Quit feeds the drain (the closure
        // target), never AppKit's `terminate:`.
        let quit_action = unsafe { quit.action() }.expect("Quit carries an action");
        assert_ne!(
            quit_action,
            objc2::sel!(terminate:),
            "Quit must not be AppKit's terminate:"
        );
        assert!(
            unsafe { quit.target() }.is_some(),
            "Quit's action goes to the drain's closure target"
        );

        let file = submenu_at(&main_menu, 1);
        assert_eq!(unsafe { file.numberOfItems() }, 2, "File holds New + Quit");
        let new = unsafe { file.itemAtIndex(0) }.expect("New at index 0");
        assert_eq!(unsafe { new.title() }.to_string(), "New");
        assert_eq!(
            unsafe { new.keyEquivalent() }.to_string(),
            "n",
            "New's key equivalent is the bare lowercase key"
        );
        assert_eq!(
            unsafe { new.keyEquivalentModifierMask() },
            NSEventModifierFlags::NSEventModifierFlagCommand,
            "New's mask is exactly Command"
        );
        let edit = submenu_at(&main_menu, 2);
        assert_eq!(unsafe { edit.numberOfItems() }, 1, "Edit holds Copy");
        assert_eq!(
            unsafe { edit.itemAtIndex(0).expect("Copy").title() }.to_string(),
            "Copy"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    }

    // ── P4.8-fix2: a click fires the row's on_select closure ────────────────

    fn click_fires_on_select(mtm: MainThreadMarker) {
        let clicks = Rc::new(Cell::new(0u32));
        let counter = Rc::clone(&clicks);
        let def = MenuDef::new(
            "ActionDispatchApp",
            vec![MenuItem::submenu(MenuDef::new(
                "TestMenu",
                vec![{
                    let __u48_label = "ClickMe";
                    let __u48_shortcut = None;
                    let __u48_callback = move || counter.set(counter.get() + 1);
                    let __u48_sink = openapp_signals::Event::new();
                    __u48_sink.listen(move |_| __u48_callback());
                    MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:171", __u48_sink)
                }],
            ))],
        );
        let main_menu = install_bar(mtm, &def);
        let test_menu = submenu_at(&main_menu, 1);
        let click_me = unsafe { test_menu.itemAtIndex(0) }.expect("ClickMe at index 0");
        let action = unsafe { click_me.action() };
        assert!(
            action.is_some(),
            "NSMenuItem.action() must be non-nil (P4.8 Defect A: a dropped closure)"
        );
        let target = unsafe { click_me.target() };
        assert!(
            target.is_some(),
            "NSMenuItem.target() must be non-nil (P4.8 Defect A)"
        );
        let app = NSApplication::sharedApplication(mtm);
        let dispatched = unsafe {
            app.sendAction_to_from(action.expect("checked above"), target.as_deref(), None)
        };
        assert!(
            dispatched,
            "sendAction:to:from: must reach the target's performAction:"
        );
        SignalRuntime::flush();
        assert_eq!(
            clicks.get(),
            1,
            "a click invokes the on_select closure exactly once"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    }

    // ── G63: a Command row's checked_when is its NSControlStateValue ────────

    fn command_row_checked_state(mtm: MainThreadMarker) {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        let on = Signal::new(true);
        let off = Signal::new(false);
        register_action(ActionDef::new("g63.on", "Marked").checked_when(on.clone()));
        register_action(ActionDef::new("g63.off", "Unmarked").checked_when(off.clone()));
        register_action(ActionDef::new("g63.plain", "Plain"));
        let def = MenuDef::new(
            "G63App",
            vec![MenuItem::submenu(MenuDef::new(
                "Format",
                vec![
                    MenuItem::command("g63.on"),
                    MenuItem::command("g63.off"),
                    MenuItem::command("g63.plain"),
                ],
            ))],
        );
        let format = submenu_at(&install_bar(mtm, &def), 1);
        let state = |i: isize| unsafe { format.itemAtIndex(i).expect("a Format row").state() };
        assert_eq!(
            state(0),
            NSControlStateValueOn,
            "checked_when true → NSControlStateValueOn"
        );
        assert_eq!(
            state(1),
            NSControlStateValueOff,
            "checked_when false → NSControlStateValueOff"
        );
        assert_eq!(
            state(2),
            NSControlStateValueOff,
            "no checked_when → NSControlStateValueOff"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    }

    // ── G108: a dynamic submenu's live NSMenu follows a set() ───────────────

    fn dynamic_submenu_follows_a_set(mtm: MainThreadMarker) {
        let row = |label: &str, key: &str| {
            MenuItem::item(
                label,
                Some(cmd(key)),
                "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:218",
                openapp_signals::Event::new(),
            )
        };
        let sig = Signal::new_shared_payload(vec![row("a.txt", "1"), row("b.txt", "2")]);
        let def = MenuDef::new(
            "SmokeApp",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![MenuItem::submenu_dynamic("Open Recent", sig.clone())],
            ))],
        );
        let main_menu = install_bar(mtm, &def);
        let open_recent = submenu_at(&submenu_at(&main_menu, 1), 0);
        assert_eq!(
            unsafe { open_recent.numberOfItems() },
            2,
            "the dynamic submenu starts with 2 rows"
        );

        sig.set(vec![row("a.txt", "1")]);
        SignalRuntime::flush();
        assert_eq!(
            unsafe { open_recent.numberOfItems() },
            1,
            "the live NSMenu follows the set()"
        );
        let remaining = unsafe { open_recent.itemAtIndex(0) }.expect("row 0");
        assert_eq!(
            unsafe { remaining.keyEquivalent() }.to_string(),
            "1",
            "the dropped row's ⌘2 is gone"
        );
        let app = NSApplication::sharedApplication(mtm);
        let still = unsafe { app.mainMenu() }.expect("mainMenu");
        assert!(
            std::ptr::eq::<NSMenu>(&*still, &*main_menu),
            "the set() rebuilt the submenu, not the bar"
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    }

    // ── w7-20: a tray's rows are the menu bar's, NSMenuItem by NSMenuItem ───

    /// Every observable field of every row, recursively, as one line each.
    fn rows(menu: &NSMenu, path: &str, out: &mut Vec<String>) {
        for i in 0..unsafe { menu.numberOfItems() } {
            let item = unsafe { menu.itemAtIndex(i) }.expect("an item in range");
            let title = unsafe { item.title() }.to_string();
            let here = format!("{path}/{i}:{title}");
            out.push(format!(
                "{here} separator={} key={:?} mask={:?} state={:?} enabled={} action={:?} target={}",
                unsafe { item.isSeparatorItem() },
                unsafe { item.keyEquivalent() }.to_string(),
                unsafe { item.keyEquivalentModifierMask() },
                unsafe { item.state() },
                unsafe { item.isEnabled() },
                unsafe { item.action() },
                unsafe { item.target() }.is_some(),
            ));
            if let Some(sub) = unsafe { item.submenu() } {
                rows(&sub, &here, out);
            }
        }
    }

    fn tray_rows_equal_bar_rows(mtm: MainThreadMarker) {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        register_action(ActionDef::new("w720.keyed", "Save").shortcut(cmd("s")));
        register_action(
            ActionDef::new("w720.checked", "Show Ruler").checked_when(Signal::new(true)),
        );
        let recent = Signal::new_shared_payload(vec![
            MenuItem::item(
                "a.txt",
                Some(cmd("1")),
                "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:268",
                openapp_signals::Event::new(),
            ),
            MenuItem::item(
                "b.txt",
                Some(cmd("2")),
                "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:269",
                openapp_signals::Event::new(),
            ),
        ]);
        let mut items = vec![
            MenuItem::item("Print", Some(cmd("p")), "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:272", openapp_signals::Event::new()).checked(Signal::new(true)),
            MenuItem::separator(),
            MenuItem::submenu(MenuDef::new("More", vec![MenuItem::item("Inner", Some(cmd("i")), "u48.fixture.crates.openapp-platform-services.tests.native_menu_macos_smoke.rs:274", openapp_signals::Event::new())])),
            MenuItem::disabled("Nothing here"),
            MenuItem::command("w720.keyed"),
            MenuItem::command("w720.checked"),
            MenuItem::command("w720.missing"),
            MenuItem::submenu_dynamic("Open Recent", recent),
        ];
        for role in [
            MenuRole::Undo,
            MenuRole::Redo,
            MenuRole::Cut,
            MenuRole::Copy,
            MenuRole::Paste,
            MenuRole::SelectAll,
            MenuRole::CloseWindow,
            MenuRole::Minimize,
            MenuRole::Zoom,
            MenuRole::Quit,
        ] {
            items.push(MenuItem::predefined(role));
        }
        let def = MenuDef::new("Every kind", items);

        let bar = submenu_at(
            &install_bar(
                mtm,
                &MenuDef::new("ParityApp", vec![MenuItem::submenu(def.clone())]),
            ),
            1,
        );
        let tray = tray_menu_probe(&def, mtm);
        let (mut bar_rows, mut tray_rows) = (Vec::new(), Vec::new());
        rows(&bar, "", &mut bar_rows);
        rows(&tray, "", &mut tray_rows);

        // Not vacuous: every row of the def is there, the dynamic submenu holds
        // its two rows, and Quit carries ⌘Q.
        assert_eq!(
            bar_rows.len(),
            def.items.len() + 1 + 2,
            "every row (+ More's Inner + Open Recent's two)"
        );
        assert!(
            tray_rows
                .iter()
                .any(|r| r.contains("key=\"q\"") && r.contains("enabled=true")),
            "the tray's Quit carries ⌘Q and is enabled: {tray_rows:#?}"
        );
        let drift: Vec<String> = bar_rows
            .iter()
            .zip(&tray_rows)
            .filter(|(b, t)| b != t)
            .map(|(b, t)| format!("bar  {b}\ntray {t}"))
            .collect();
        assert!(
            drift.is_empty() && bar_rows.len() == tray_rows.len(),
            "w7-20: the tray realizes a MenuDef differently from the menu bar \
             ({} vs {} rows):\n{}",
            bar_rows.len(),
            tray_rows.len(),
            drift.join("\n")
        );
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::commands::actions"])
                .expect("reset after fixture teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::menu::policy"])
                .expect("reset after fixture teardown")
        };
    }

    fn u48_native_installed_menu(mtm: MainThreadMarker) {
        use openapp_platform_services::ActionId;
        use openapp_signals::Event;
        use std::cell::RefCell;
        let sink = Event::<ActionId>::new();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let recorded = seen.clone();
        let _subscription = sink.subscribe(move |id| recorded.borrow_mut().push(id.clone()));
        let id = ActionId::from("test.u48.native");
        let gate = Signal::new(true);
        register_action(ActionDef::new(id.clone(), "Run keyed").enabled_when(gate.clone()))
            .listen(|_| panic!("local event must own the selection"));
        let def = MenuDef::new(
            "KeyedApp",
            vec![MenuItem::submenu(MenuDef::new(
                "Actions",
                vec![MenuItem::item("Run keyed", None, id.clone(), sink)],
            ))],
        );
        let menu = submenu_at(&install_bar(mtm, &def), 1);
        let row = unsafe { menu.itemAtIndex(0) }.expect("installed keyed row");
        let action = unsafe { row.action() }.expect("real native target/action");
        let target = unsafe { row.target() }.expect("real native target");
        let app = NSApplication::sharedApplication(mtm);
        assert!(unsafe { app.sendAction_to_from(action, Some(&target), None) });
        SignalRuntime::flush();
        assert_eq!(seen.borrow().as_slice(), [id]);
        gate.set(false);
        // Invoke the installed target again: its enabled snapshot predates the gate change.
        assert!(unsafe { app.sendAction_to_from(action, Some(&target), None) });
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().len(),
            1,
            "native activation must recheck the current registry gate"
        );
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&[
                "openapp_platform_services::commands::actions",
                "openapp_platform_services::menu::policy",
            ])
            .unwrap();
    }

    // ── Unsafe tests T1 — the tray status item, the native context menu and the
    // global-hotkey `NSEvent` monitors, each driven through its public door,
    // its effect read back from AppKit (docs/build/style-axes/reports/
    // unsafe-tests/PLAN.md, lane T1) ────────────────────────────────────────

    use objc2_app_kit::{
        NSEvent, NSEventMask, NSEventModifierFlags as Mods, NSEventType, NSStatusItem,
    };
    use objc2_foundation::{NSPoint, NSString};
    use openapp_platform_services::macos::tray::{tray_status_item_probe, MacosTrayService};
    use openapp_platform_services::tray::{
        TrayButton, TrayClickKind, TrayConfig, TrayIcon, TrayService,
    };

    /// A valid 4×4 PNG (the widget-showcase fixture's bytes).
    const PNG: [u8; 74] = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x04, 0x08, 0x02, 0x00, 0x00, 0x00, 0x26,
        0x93, 0x09, 0x29, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xf8,
        0xcf, 0xf0, 0x1f, 0x8e, 0x18, 0x88, 0xe3, 0x00, 0x00, 0x3d, 0x21, 0x1f, 0xe1, 0xa5, 0xce,
        0x39, 0xfc, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn tray_menu(label: &str) -> MenuDef {
        MenuDef::new(
            "Tray",
            vec![
                MenuItem::item(label, None, "t1.tray.first", openapp_signals::Event::new()),
                MenuItem::item(
                    "Second",
                    None,
                    "t1.tray.second",
                    openapp_signals::Event::new(),
                ),
            ],
        )
    }

    fn button_of(
        item: &NSStatusItem,
        mtm: MainThreadMarker,
    ) -> Retained<objc2_app_kit::NSStatusBarButton> {
        unsafe { item.button(mtm) }.expect("a status item from statusItemWithLength: has a button")
    }

    /// `install` builds the status item, applies icon / tooltip / title / menu
    /// and wires the click target; `update` re-applies the whole config;
    /// `remove` takes it out of the system status bar.
    fn t1_tray_install_update_remove(mtm: MainThreadMarker) {
        let service = MacosTrayService::new();
        let config = TrayConfig::new()
            .with_icon(TrayIcon::system_template("star"))
            .with_tooltip("Tip one")
            .with_title("Title one")
            .with_menu(tray_menu("First"));
        let handle = service.install(config).expect("install on the main thread");
        let item = tray_status_item_probe(&handle).expect("the handle retains its NSStatusItem");
        let button = button_of(&item, mtm);
        assert!(
            unsafe { item.statusBar() }.is_some(),
            "the installed item sits in the system status bar"
        );
        let image = unsafe { button.image() }.expect("the icon reached the button");
        assert!(
            unsafe { image.isTemplate() },
            "an SF Symbol icon renders as a template"
        );
        assert_eq!(
            unsafe { button.toolTip() }
                .map(|t| t.to_string())
                .as_deref(),
            Some("Tip one")
        );
        assert_eq!(unsafe { button.title() }.to_string(), "Title one");
        let menu = unsafe { item.menu(mtm) }.expect("the menu reached the item");
        assert_eq!(
            unsafe { menu.numberOfItems() },
            2,
            "the tray menu's two rows"
        );
        assert!(
            unsafe { button.target() }.is_some(),
            "the click target is wired"
        );
        assert_eq!(
            unsafe { button.action() },
            Some(objc2::sel!(performAction:)),
            "the click action is performAction:"
        );
        let previous = unsafe { button.sendActionOn(NSEventMask::LeftMouseUp) };
        assert_eq!(
            previous,
            (NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp).0 as isize,
            "install asked for left AND right mouse-ups"
        );

        // `update` re-applies the whole config: a None clears its aspect.
        service
            .update(
                &handle,
                TrayConfig::new()
                    .with_tooltip("Tip two")
                    .with_title("Title two"),
            )
            .expect("update on the main thread");
        assert!(
            unsafe { button.image() }.is_none(),
            "update without an icon clears it"
        );
        assert_eq!(
            unsafe { button.toolTip() }
                .map(|t| t.to_string())
                .as_deref(),
            Some("Tip two")
        );
        assert_eq!(unsafe { button.title() }.to_string(), "Title two");
        assert!(
            unsafe { item.menu(mtm) }.is_none(),
            "update without a menu clears it"
        );

        let window = button
            .window()
            .expect("an installed item's button sits in the status bar's window");
        let visible_before = window.isVisible();
        service.remove(handle);
        let until = unsafe { objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.2) };
        unsafe { objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(&until) };
        assert!(
            visible_before && !window.isVisible(),
            "remove takes the item out of the system status bar (its status window hides)"
        );
    }

    /// The per-field setters reach the live button (icon from a path, bytes and
    /// a symbol, template or not; tooltip; title; the flash highlight; menu).
    fn t1_tray_handle_setters_reach_the_button(mtm: MainThreadMarker) {
        let service = MacosTrayService::new();
        let handle = service
            .install(TrayConfig::new().with_title("Setters"))
            .expect("install");
        let item = tray_status_item_probe(&handle).expect("retained item");
        let button = button_of(&item, mtm);

        let dir = std::env::temp_dir().join(format!("openapp-t1-tray-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let plain = dir.join("icon.png");
        let by_name = dir.join("iconTemplate.png");
        std::fs::write(&plain, PNG).expect("write icon");
        std::fs::write(&by_name, PNG).expect("write template icon");
        let template = |icon: TrayIcon| -> bool {
            handle.set_icon(Some(icon));
            let image = unsafe { button.image() }.expect("the icon reached the button");
            unsafe { image.isTemplate() }
        };
        assert!(
            !template(TrayIcon::from_path(&plain)),
            "a plain path icon is not a template"
        );
        assert!(
            template(TrayIcon::from_path(&by_name)),
            "a `…Template` file name renders as a template"
        );
        assert!(
            template(TrayIcon::from_path(&plain).template(true)),
            "an explicit template path icon"
        );
        assert!(
            !template(TrayIcon::from_bytes(PNG.to_vec())),
            "plain bytes are not a template"
        );
        assert!(
            template(TrayIcon::from_bytes(PNG.to_vec()).template(true)),
            "template bytes"
        );
        assert!(template(TrayIcon::system_template("bell")), "an SF Symbol");
        handle.set_icon(None);
        assert!(unsafe { button.image() }.is_none(), "set_icon(None) clears");
        let _ = std::fs::remove_dir_all(&dir);

        handle.set_tooltip(Some("Hover".to_string()));
        assert_eq!(
            unsafe { button.toolTip() }
                .map(|t| t.to_string())
                .as_deref(),
            Some("Hover")
        );
        handle.set_tooltip(None);
        assert!(
            unsafe { button.toolTip() }.is_none(),
            "set_tooltip(None) clears"
        );
        handle.set_title(Some("Renamed".to_string()));
        assert_eq!(unsafe { button.title() }.to_string(), "Renamed");
        handle.set_title(None);
        assert_eq!(
            unsafe { button.title() }.to_string(),
            "",
            "set_title(None) clears"
        );

        assert!(
            !unsafe { button.isHighlighted() },
            "precondition: not highlighted"
        );
        handle.flash();
        assert!(
            unsafe { button.isHighlighted() },
            "flash highlights the status button"
        );

        handle.set_menu(Some(tray_menu("Only")));
        SignalRuntime::flush();
        let menu = unsafe { item.menu(mtm) }.expect("set_menu installs the menu");
        assert_eq!(
            unsafe { menu.itemAtIndex(0) }
                .map(|i| unsafe { i.title() }.to_string())
                .as_deref(),
            Some("Only")
        );
        handle.set_menu(None);
        SignalRuntime::flush();
        assert!(unsafe { item.menu(mtm) }.is_none(), "set_menu(None) clears");
        service.remove(handle);
    }

    /// A click on the status button reaches `performAction:`, which decodes the
    /// CURRENT event: a right double mouse-up made current (dequeued) reads as
    /// `{ Right, Double }` on the handle's click signal.
    fn t1_tray_click_reads_the_current_event(mtm: MainThreadMarker) {
        let service = MacosTrayService::new();
        let handle = service
            .install(TrayConfig::new().with_title("Click"))
            .expect("install");
        let item = tray_status_item_probe(&handle).expect("retained item");
        let button = button_of(&item, mtm);
        let app = NSApplication::sharedApplication(mtm);
        let event = unsafe {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::RightMouseUp, NSPoint::new(0.0, 0.0), Mods::empty(), 0.0, 0, None, 0, 2, 0.0,
            )
        }
        .expect("a synthetic right mouse-up");
        app.postEvent_atStart(&event, true);
        let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
        let current = unsafe {
            app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::RightMouseUp,
                None,
                mode,
                true,
            )
        };
        assert!(
            current.is_some(),
            "the posted mouse-up dequeues (it is now NSApp.currentEvent)"
        );
        unsafe { button.performClick(None) };
        let click = handle
            .click_signal()
            .get()
            .expect("the click target wrote the click signal");
        assert_eq!(
            click.button,
            TrayButton::Right,
            "the current event's type decodes the button"
        );
        assert_eq!(
            click.kind,
            TrayClickKind::Double,
            "the current event's click count decodes the kind"
        );
        service.remove(handle);
    }

    /// The opaque `CGEvent` (`CGEventRef` = `struct __CGEvent *`), encoded as
    /// AppKit declares it so objc2's argument check accepts the send.
    #[repr(C)]
    struct CGEvent {
        _private: [u8; 0],
    }

    // SAFETY: the encoding is `CGEventRef`'s Objective-C type encoding
    // (`^{__CGEvent=}`), the one `+[NSEvent eventWithCGEvent:]` declares.
    unsafe impl objc2::RefEncode for CGEvent {
        const ENCODING_REF: objc2::Encoding =
            objc2::Encoding::Pointer(&objc2::Encoding::Struct("__CGEvent", &[]));
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateScrollWheelEvent2(
            source: *const std::ffi::c_void,
            units: u32,
            count: u32,
            w1: i32,
            w2: i32,
            w3: i32,
        ) -> *mut CGEvent;
        fn CFRelease(cf: *const std::ffi::c_void);
    }

    /// A scroll over the status button reaches the tray's click signal as
    /// `Scroll { delta }` — what AppKit does with a scroll over the button is
    /// send `scrollWheel:` to it.
    fn t1_tray_scroll_reaches_the_click_signal(mtm: MainThreadMarker) {
        let service = MacosTrayService::new();
        let handle = service
            .install(TrayConfig::new().with_title("Scroll"))
            .expect("install");
        let item = tray_status_item_probe(&handle).expect("retained item");
        let button = button_of(&item, mtm);
        let event: Retained<NSEvent> = unsafe {
            let cg = CGEventCreateScrollWheelEvent2(std::ptr::null(), 1, 1, 3, 0, 0);
            assert!(!cg.is_null(), "a CoreGraphics scroll event");
            let event: Option<Retained<NSEvent>> =
                objc2::msg_send_id![<NSEvent as objc2::ClassType>::class(), eventWithCGEvent: cg];
            CFRelease(cg as *const std::ffi::c_void);
            event.expect("an NSEvent from the CGEvent")
        };
        let delta = unsafe { event.scrollingDeltaY() };
        assert!(delta != 0.0, "precondition: the event scrolls ({delta})");
        assert_eq!(
            handle.click_signal().get(),
            None,
            "precondition: no click yet"
        );
        unsafe { button.scrollWheel(&event) };
        match handle.click_signal().get().map(|c| c.kind) {
            Some(TrayClickKind::Scroll { delta: got }) => assert_eq!(got, delta, "the scroll delta is carried verbatim"),
            other => panic!("a scroll over the status button must reach the click signal as Scroll, got {other:?}"),
        }
        service.remove(handle);
    }

    /// `show_native_context_menu` builds the menu (autoenabling off) and pops it
    /// up in a real view: its tracking begins with our rows, a row's action
    /// queues the keyed item, and the cancelled tracking returns.
    fn t1_context_menu_pops_up_in_a_view(mtm: MainThreadMarker) {
        use openapp_platform_services::macos::context_menu::show_native_context_menu;
        use openapp_platform_services::NativeContextItem;
        use std::cell::RefCell;
        let window = unsafe {
            objc2_app_kit::NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                objc2_foundation::NSRect::new(
                    NSPoint::new(100.0, 100.0),
                    objc2_foundation::NSSize::new(240.0, 160.0),
                ),
                objc2_app_kit::NSWindowStyleMask::Titled,
                objc2_app_kit::NSBackingStoreType::NSBackingStoreBuffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        let view = window.contentView().expect("a window's content view");
        let rows = ["Cut", "Copy"].map(|label| NativeContextItem {
            label: label.to_string(),
            shortcut: None,
            enabled: label == "Copy",
            item: MenuItem::item(label, None, "t1.context", openapp_signals::Event::new()),
        });
        // A modal pop-up that never ends would hang the run: bound it.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(20));
            eprintln!(
                "t1_context_menu_pops_up_in_a_view: the menu's tracking never ended (watchdog)"
            );
            std::process::exit(1);
        });
        // The tracked menu's row titles and its autoenabling flag.
        type Seen = Option<(Vec<String>, bool)>;
        let seen: Rc<RefCell<Seen>> = Rc::new(RefCell::new(None));
        let record = Rc::clone(&seen);
        let block = block2::RcBlock::new(
            move |note: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                let note = unsafe { note.as_ref() };
                let Some(object) = (unsafe { note.object() }) else {
                    return;
                };
                let menu: Retained<NSMenu> = unsafe { Retained::cast(object) };
                let titles = (0..unsafe { menu.numberOfItems() })
                    .map(|i| unsafe { menu.itemAtIndex(i).expect("row").title() }.to_string())
                    .collect();
                *record.borrow_mut() = Some((titles, unsafe { menu.autoenablesItems() }));
                // Choose a row and end the tracking from the tracking loop itself (a
                // timer in the common modes, which include event tracking).
                let chosen = block2::RcBlock::new(
                    move |_timer: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                        unsafe { menu.performActionForItemAtIndex(1) };
                        unsafe { menu.cancelTrackingWithoutAnimation() };
                    },
                );
                let timer = unsafe {
                    objc2_foundation::NSTimer::timerWithTimeInterval_repeats_block(
                        0.05, false, &chosen,
                    )
                };
                unsafe {
                    objc2_foundation::NSRunLoop::currentRunLoop()
                        .addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes)
                };
            },
        );
        let center = unsafe { objc2_foundation::NSNotificationCenter::defaultCenter() };
        let name = NSString::from_str("NSMenuDidBeginTrackingNotification");
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block)
        };
        let result = show_native_context_menu(
            Retained::as_ptr(&view) as *mut std::ffi::c_void,
            openapp_geo::Point::new(20.0, 20.0),
            &rows,
        );
        unsafe { center.removeObserver(&observer) };
        assert!(
            result.is_ok(),
            "the pop-up returns once its tracking is cancelled: {result:?}"
        );
        let (titles, autoenables) = seen
            .borrow()
            .clone()
            .expect("the menu began tracking in the view");
        assert_eq!(titles, ["Cut", "Copy"], "the popped menu holds our rows");
        assert!(
            !autoenables,
            "build_context_menu turns autoenabling off (enabled flags are honored)"
        );
        let queued = openapp_platform_services::context_menu::take_native_context_items();
        assert_eq!(
            queued.len(),
            1,
            "the chosen row's action queued its keyed item"
        );
        window.close();
    }

    static HOTKEY_FIRES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    fn count_hotkey(_: Option<WindowId>) {
        HOTKEY_FIRES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// A synthetic key-down delivered through `NSApp.sendEvent:` (the local
    /// monitor's path).
    fn key_down(mtm: MainThreadMarker, flags: Mods, key_code: u16, chars: &str) {
        let app = NSApplication::sharedApplication(mtm);
        let chars = NSString::from_str(chars);
        let event = unsafe {
            NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown, NSPoint::new(0.0, 0.0), flags, 0.0, 0, None, &chars, &chars, false, key_code,
            )
        }
        .expect("a synthetic key-down");
        unsafe { app.sendEvent(&event) };
    }

    /// `install_system_hotkey_service` (armed by a DevTools callback) installs
    /// the global + local `NSEvent` monitors and checks Accessibility trust; a
    /// Cmd+Shift+I key-down then fires the armed action through the local
    /// monitor (decoded keyCode + modifiers), a plain I does not, and replacing
    /// the service removes the monitors (the same chord fires nothing).
    fn t1_hotkey_monitors_fire_and_remove(mtm: MainThreadMarker) {
        use openapp_platform::{
            current_hotkey_service, install_system_hotkey_service, set_devtools_hotkey_callback,
            Hotkey, HotkeyError,
        };
        const KEY_I: u16 = 34;
        let previous = set_devtools_hotkey_callback(count_hotkey);
        install_system_hotkey_service();
        let service =
            current_hotkey_service().expect("the armed install put the system service in the slot");
        let registered = service.register_global_hotkey(Hotkey::CmdShiftI);
        assert!(
            matches!(registered, Ok(()) | Err(HotkeyError::AccessibilityDenied)),
            "registration reports the Accessibility trust check: {registered:?}"
        );
        drop(service);
        let before = HOTKEY_FIRES.load(std::sync::atomic::Ordering::SeqCst);
        key_down(
            mtm,
            Mods::NSEventModifierFlagCommand | Mods::NSEventModifierFlagShift,
            KEY_I,
            "i",
        );
        assert_eq!(
            HOTKEY_FIRES.load(std::sync::atomic::Ordering::SeqCst),
            before + 1,
            "Cmd+Shift+I fires the armed action once"
        );
        key_down(mtm, Mods::empty(), KEY_I, "i");
        assert_eq!(
            HOTKEY_FIRES.load(std::sync::atomic::Ordering::SeqCst),
            before + 1,
            "a plain I is not the chord"
        );
        // Replacing the slot drops the system service: its monitors are removed.
        let mock = openapp_platform::MockHotkeyService::install();
        key_down(
            mtm,
            Mods::NSEventModifierFlagCommand | Mods::NSEventModifierFlagShift,
            KEY_I,
            "i",
        );
        assert_eq!(
            HOTKEY_FIRES.load(std::sync::atomic::Ordering::SeqCst),
            before + 1,
            "a removed monitor fires nothing"
        );
        drop(mock);
        openapp_platform::clear_devtools_hotkey_callback();
        if let Some(previous) = previous {
            let _ = set_devtools_hotkey_callback(previous);
        }
    }

    pub(super) fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "--list") {
            if !args.iter().any(|a| a == "--ignored") {
                for (name, _) in PROBES {
                    println!("{name}: test");
                }
            }
            return;
        }
        let named: Vec<&str> = args
            .iter()
            .map(String::as_str)
            .filter(|a| !a.starts_with("--"))
            .collect();
        let selected: Vec<(&str, Probe)> = PROBES
            .into_iter()
            .filter(|(name, _)| named.is_empty() || named.contains(name))
            .collect();
        if selected.is_empty() {
            eprintln!("native_menu_macos_smoke: no probe named {named:?}");
            std::process::exit(2);
        }
        let mtm =
            MainThreadMarker::new().expect("harness = false: main() is the AppKit main thread");
        // An app has its NSApplication before it installs a tray item or builds an
        // event. On macOS 15 three tray probes that reached AppKit first aborted in
        // `CGSConnectionByID` (the window-server connection was not set up yet).
        let _ = NSApplication::sharedApplication(mtm);
        let mut failed = Vec::new();
        for (name, probe) in selected {
            match std::panic::catch_unwind(|| probe(mtm)) {
                Ok(()) => println!("PASS: {name}"),
                Err(_) => {
                    println!("FAIL: {name}");
                    failed.push(name);
                }
            }
        }
        if !failed.is_empty() {
            eprintln!("native_menu_macos_smoke: failed probes {failed:?}");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos_only::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    // `--list` lists nothing here, so nextest sees an empty target.
    if !std::env::args().any(|a| a == "--list") {
        eprintln!("SKIP: native_menu_macos_smoke is a macOS-only live binary (AppKit main thread); nothing to run here");
    }
}
