//! Native service contracts use production backends and private protocol peers.
//! Every nextest selection gets a fresh process, bus and XDG directories: the
//! production bus caches and UI-thread subscriptions cannot cross test cases.

mod desktop;
mod local;
mod notifications;
mod printing;
mod support;
mod tray;

type Case = (&'static str, fn());
pub const CASES: &[Case] = &[
    (
        "linux_contracts::host_notification_distinct_ids",
        notifications::distinct_ids,
    ),
    (
        "linux_contracts::host_notification_cancel_retry_and_idempotence",
        notifications::cancel_retry,
    ),
    (
        "linux_contracts::host_notification_errors_and_capability_recovery",
        notifications::errors_and_capabilities,
    ),
    (
        "linux_contracts::host_notification_foreign_malformed_and_retired_events",
        notifications::filtered_events,
    ),
    (
        "linux_contracts::host_notification_owner_restart",
        notifications::owner_restart,
    ),
    (
        "linux_contracts::host_notification_method_deadline",
        notifications::method_deadline,
    ),
    (
        "linux_contracts::portal_notification_wire_payload_and_no_host_fallback",
        notifications::portal_payload,
    ),
    (
        "linux_contracts::portal_notification_cancel_and_drop",
        notifications::portal_drop,
    ),
    (
        "linux_contracts::portal_notification_restart_preserves_application_ids",
        notifications::portal_restart,
    ),
    (
        "linux_contracts::tray_independent_handles_and_signal_lifetime",
        tray::independent_handles,
    ),
    (
        "linux_contracts::tray_dynamic_nested_menu_and_mnemonics",
        tray::dynamic_menu,
    ),
    (
        "linux_contracts::tray_command_checked_enabled_and_dispatch",
        tray::command_row,
    ),
    (
        "linux_contracts::tray_clear_menu_retires_callbacks_and_subscriptions",
        tray::clear_menu,
    ),
    (
        "linux_contracts::tray_disable_after_queued_click",
        tray::queued_disabled,
    ),
    (
        "linux_contracts::tray_menu_replacement_and_group_errors",
        tray::replacement,
    ),
    (
        "linux_contracts::tray_scroll_attention_and_cached_properties",
        tray::scroll_and_properties,
    ),
    (
        "linux_contracts::tray_names_the_application_and_updates_its_title",
        tray::identity_and_title,
    ),
    (
        "linux_contracts::tray_invalid_icon_preserves_installed_state",
        tray::invalid_icon,
    ),
    (
        "linux_contracts::tray_rejected_registration_and_watcher_restart",
        tray::watcher_restart,
    ),
    (
        "linux_contracts::power_sleep_wake_and_ui_effects",
        desktop::power_order,
    ),
    (
        "linux_contracts::power_foreign_malformed_and_wrong_path",
        desktop::power_filter,
    ),
    (
        "linux_contracts::power_drop_stops_delivery",
        desktop::power_drop,
    ),
    (
        "linux_contracts::no_bus_defaults_report_unavailable",
        desktop::no_bus,
    ),
    (
        "linux_contracts::print_prepare_cancel_never_transfers_pdf",
        printing::prepare_cancel,
    ),
    (
        "linux_contracts::print_prepare_failure_never_transfers_pdf",
        printing::prepare_failure,
    ),
    (
        "linux_contracts::print_missing_or_mistyped_token",
        printing::invalid_token,
    ),
    (
        "linux_contracts::print_final_cancel_and_private_fd_bytes",
        printing::final_cancel,
    ),
    (
        "linux_contracts::print_final_failure",
        printing::final_failure,
    ),
    (
        "linux_contracts::print_unexpected_request_path",
        printing::wrong_path,
    ),
    (
        "linux_contracts::print_malformed_response",
        printing::malformed,
    ),
    (
        "linux_contracts::print_concurrent_jobs_out_of_order",
        printing::concurrent,
    ),
    (
        "linux_contracts::print_drop_stops_ui_completion",
        printing::drop_job,
    ),
    (
        "linux_contracts::sandbox_print_never_spawns_cups",
        printing::sandbox_no_fallback,
    ),
    ("linux_contracts::print_cups_argv_and_stdin", printing::cups),
    (
        "linux_contracts::print_portal_without_printing_uses_cups",
        printing::portal_without_printing,
    ),
    (
        "linux_contracts::launcher_bounds_and_owned_reset",
        desktop::launcher,
    ),
    (
        "linux_contracts::launcher_invalid_values_emit_nothing",
        desktop::launcher_invalid,
    ),
    (
        "linux_contracts::url_launcher_preserves_argument_bytes",
        desktop::url_arguments,
    ),
    (
        "linux_contracts::mime_globs_weights_roots_and_cache",
        local::mime_globs,
    ),
    (
        "linux_contracts::mime_live_defaults_hidden_and_invalid_entries",
        local::mime_defaults,
    ),
    (
        "linux_contracts::locale_messages_language_order_and_snapshot",
        local::locale_messages,
    ),
    (
        "linux_contracts::locale_posix_ignores_language_list",
        local::locale_posix,
    ),
    (
        "linux_contracts::filesystem_binary_paths_and_private_trash",
        local::filesystem,
    ),
    (
        "linux_contracts::sandbox_trash_writable_fd_and_refusal",
        local::sandbox_trash,
    ),
    (
        "linux_contracts::sandbox_trash_rejects_symlinks_without_touching_targets",
        local::sandbox_trash_symlinks,
    ),
    (
        "linux_contracts::sandbox_trash_directory_path_fd_and_refusal",
        local::sandbox_trash_directory,
    ),
    #[cfg(feature = "fs-watch")]
    (
        "linux_contracts::filesystem_recursive_inotify_and_drop",
        local::watch,
    ),
];

pub fn run_child(name: &str) {
    let (_, body) = CASES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .unwrap_or_else(|| panic!("unknown service contract: {name}"));
    body();
    println!("{name} PASSED");
}

pub fn run(name: &str) {
    let root = tempfile::tempdir().unwrap();
    for directory in [
        "data",
        "config",
        "cache",
        "bin",
        "runtime",
        "system-data",
        "system-config",
    ] {
        std::fs::create_dir(root.path().join(directory)).unwrap();
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        root.path().join("runtime"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let mut command = if name.contains("no_bus") {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--service-case", name])
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent/openapp-private-bus",
            )
            .env(
                "DBUS_SYSTEM_BUS_ADDRESS",
                "unix:path=/nonexistent/openapp-private-bus",
            );
        command
    } else {
        let executable = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join("dbus-run-session"))
            .find(|path| path.is_file())
            .expect("dbus-run-session installed");
        let mut command = std::process::Command::new(executable);
        let daemon = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join("dbus-daemon"))
            .find(|path| path.is_file())
            .expect("dbus-daemon installed");
        command.arg(format!("--dbus-daemon={}", daemon.display()));
        command.args(["--", "/bin/sh", "-c",
            "export DBUS_SYSTEM_BUS_ADDRESS=\"$DBUS_SESSION_BUS_ADDRESS\"; exec \"$1\" --service-case \"$2\"",
            "linux-contract"])
            .arg(std::env::current_exe().unwrap()).arg(name);
        command
    };
    command
        .env("XDG_DATA_HOME", root.path().join("data"))
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env("XDG_CACHE_HOME", root.path().join("cache"))
        .env("XDG_RUNTIME_DIR", root.path().join("runtime"))
        .env("XDG_DATA_DIRS", root.path().join("system-data"))
        .env("XDG_CONFIG_DIRS", root.path().join("system-config"))
        .env("XDG_CURRENT_DESKTOP", "GNOME:KDE")
        .env("PATH", root.path().join("bin"))
        .env_remove("FLATPAK_ID")
        .env_remove("SNAP");
    if name.contains("locale_") {
        command
            .env("LANG", "de_DE.UTF-8")
            .env("LANGUAGE", "fr:en_GB:fr:de_DE")
            .env("LC_MESSAGES", "es_ES.UTF-8")
            .env(
                "LC_ALL",
                if name.contains("locale_posix") {
                    "C.UTF-8"
                } else {
                    ""
                },
            );
    }
    if name.contains("portal_notification")
        || name.contains("sandbox_print")
        || name.contains("sandbox_trash")
    {
        command.env("FLATPAK_ID", "com.openapp.ServiceContracts");
    }
    let output = command.output().expect("private service process");
    assert!(
        output.status.success(),
        "{name}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}
