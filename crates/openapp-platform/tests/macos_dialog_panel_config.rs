//! K4 — execute the NSOpenPanel/NSSavePanel **configuration** band of
//! `src/macos/dialog.rs` for real, without ever calling the blocking
//! `runModal`.
//!
//! # Why `harness = false`
//!
//! `MainThreadMarker::new()` (and the `MainThreadOnly` panel types) need
//! the REAL process main thread; the default libtest harness runs every
//! `#[test]` on a worker thread, where `require_main_thread()` would
//! debug-panic by design. With `harness = false` this `main()` IS the
//! main thread, so the production happy path runs unmocked. The matching
//! `[[test]] name = "macos_dialog_panel_config", harness = false,
//! required-features = ["__test-support"]` stanza lives in this crate's
//! `Cargo.toml`.
//!
//! # What is asserted (real AppKit round-trips, no mocks)
//!
//! Panels are built via `macos::dialog::test_support::build_open_panel` /
//! `build_save_panel` — the exact construct→configure code `open_file` /
//! `save_file` run before `runModal` — and the configured attributes are
//! read back through the AppKit getters:
//!
//! - `dialog.title: Some` → `message()` (the field AppKit renders;
//!   ledger #8) round-trips; `None` → stays at the AppKit default.
//! - filters → `allowedFileTypes()` round-trips flattened + ordered;
//!   no/empty filters → stays `nil` (`None`).
//! - `default_name: Some` → `nameFieldStringValue()` round-trips
//!   (save panel only); `None` → stays at the AppKit default.
//! - `build_extensions_array` edges: no filters / filters with zero
//!   extensions / multi-filter flatten.
//! - `require_main_thread`: happy path on the real main thread, plus the
//!   debug-build panic arm from a spawned worker thread.
//!
//! `runModal` is NEVER called — the panels are configured, inspected,
//! and dropped without entering a modal session, so no window is shown.
//!
//! Each assertion prints a `PASS:`/`FAIL:` line; any failure exits
//! nonzero immediately.

// Windows-port Wave 0 (build-03): the whole live binary is macOS-only, but a
// `harness = false` test target still needs a `main` on every OS or
// `cargo build --workspace --all-targets` fails off-macOS (E0601). The body
// lives in a cfg-gated module; the non-macOS `main` prints a skip and exits 0.
#[cfg(target_os = "macos")]
mod macos_only {
    use openapp_platform::macos::dialog::test_support as panel;
    use openapp_platform::FileDialog;

    /// TESTED-BY target for `drain_selected_path` (unsafe tests T3): the drain
    /// `open_file` / `save_file` run after `runModal` answers OK reads the
    /// panel's `URL()` and turns it into the `PathBuf` they return. Outside a
    /// modal session a save panel's `URL()` names its default location (the
    /// last-used directory + the default file name — observed
    /// `~/Documents/Untitled`, NOT a configured name, which AppKit applies only
    /// once the panel runs), so the invariant pinned is the drain's: a file
    /// URL comes out as an absolute path inside an existing directory.
    fn save_panel_url_drains_to_its_path(mtm: objc2_foundation::MainThreadMarker) {
        let save = panel::build_save_panel(&FileDialog::new(), mtm);
        let drained = panel::drain_selected_path(&save);
        println!("INFO: drained save-panel path = {drained:?}");
        check(
            "drain_selected_path: a panel URL drains to an absolute path in an existing directory",
            drained.as_deref().is_some_and(|p| {
                p.is_absolute()
                    && p.file_name().is_some()
                    && p.parent().is_some_and(std::path::Path::is_dir)
            }),
        );
    }

    /// Print + exit-nonzero assertion helper (no libtest harness here).
    fn check(name: &str, cond: bool) {
        if cond {
            println!("PASS: {name}");
        } else {
            println!("FAIL: {name}");
            std::process::exit(1);
        }
    }

    /// Like [`check`] for string round-trips; prints both sides on failure.
    fn check_eq(name: &str, got: &str, want: &str) {
        if got == want {
            println!("PASS: {name} (= {want:?})");
        } else {
            println!("FAIL: {name} — got {got:?}, want {want:?}");
            std::process::exit(1);
        }
    }

    pub(super) fn main() {
        // nextest / libtest `--list` protocol (REQUIRED for `harness = false`):
        // nextest enumerates a binary's tests by invoking it as
        // `<binary> --list [--format terse] [--ignored]` and parsing lines that
        // end in `: test` / `: benchmark`. A custom-harness binary that ignores
        // `--list` and runs its body instead emits "PASS: …" and aborts nextest's
        // ENTIRE list phase ("did not end with the string `: test`" → no tests
        // run at all). We expose the whole NSOpen/NSSavePanel config band as ONE
        // logical test so nextest can list it, run it (this `main` on the real
        // process main thread), and attribute its pass/fail by exit code.
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            // `--ignored` requests ONLY ignored tests; this binary has none, so
            // emit the single test for the non-ignored listing and nothing for
            // the ignored one.
            if !args.iter().any(|a| a == "--ignored") {
                println!("panel_config_band: test");
            }
            return;
        }

        // ── require_main_thread: happy path ─────────────────────────────────
        // `harness = false` ⇒ this main() runs on the real process main
        // thread, so the production guard must hand back a marker.
        let Some(mtm) = panel::require_main_thread() else {
            println!("FAIL: require_main_thread returned None on the real main thread");
            std::process::exit(1);
        };
        println!("PASS: require_main_thread -> Some on the real main thread");

        // ── require_main_thread: off-main-thread misuse arm ─────────────────
        // Debug builds (the default test profile) panic by contract; the
        // panic unwinds the worker thread and surfaces as a join error. This
        // executes the violation arm for real without aborting the process.
        #[cfg(debug_assertions)]
        {
            let joined = std::thread::Builder::new()
                .name("k4-off-main-probe".into())
                // Return `()` — `MainThreadMarker` is `!Send` so the marker
                // itself cannot cross the join. (It is `None`/unreached here
                // anyway: the call panics before returning.)
                .spawn(|| {
                    let _ = panel::require_main_thread();
                })
                .expect("spawn off-main probe thread")
                .join();
            check(
                "require_main_thread debug-panics off the main thread",
                joined.is_err(),
            );
        }

        // ── build_extensions_array edges ─────────────────────────────────────
        check(
            "build_extensions_array: no filters -> None",
            panel::build_extensions_array(&FileDialog::new()).is_none(),
        );
        check(
            "build_extensions_array: filter with zero extensions -> None",
            panel::build_extensions_array(&FileDialog::new().add_filter("Empty", &[])).is_none(),
        );
        let multi = FileDialog::new()
            .add_filter("Text", &["txt", "md"])
            .add_filter("Rust", &["rs"]);
        match panel::build_extensions_array(&multi) {
            Some(arr) => {
                let got: Vec<String> = arr.to_vec().iter().map(|s| s.to_string()).collect();
                check(
                    "build_extensions_array: multi-filter flattens ordered [txt, md, rs]",
                    got == ["txt", "md", "rs"],
                );
            }
            None => {
                println!("FAIL: build_extensions_array returned None for populated filters");
                std::process::exit(1);
            }
        }

        // ── NSOpenPanel: fully configured (title Some + filters present) ─────
        let open_cfg = FileDialog::new()
            .title("Pick a file")
            .add_filter("Text", &["txt", "md"])
            .add_filter("Rust", &["rs"]);
        let open_panel = panel::build_open_panel(&open_cfg, mtm);
        // SAFETY: `message()` getter on a live panel; NSOpenPanel derefs to
        // its NSSavePanel superclass where the property lives.
        let msg = unsafe { open_panel.message() };
        check_eq(
            "NSOpenPanel: title Some -> message() round-trips",
            &msg.to_string(),
            "Pick a file",
        );
        // SAFETY: `allowedFileTypes()` getter on a live panel.
        #[allow(deprecated)] // matches the production setter (v0.2 → UTType)
        let types = unsafe { open_panel.allowedFileTypes() };
        match types {
            Some(types) => {
                let got: Vec<String> = types.to_vec().iter().map(|s| s.to_string()).collect();
                check(
                    "NSOpenPanel: filters -> allowedFileTypes() round-trips [txt, md, rs]",
                    got == ["txt", "md", "rs"],
                );
            }
            None => {
                println!("FAIL: NSOpenPanel allowedFileTypes() is nil after configuration");
                std::process::exit(1);
            }
        }

        // ── NSOpenPanel: defaults (title None + no filters) ──────────────────
        let open_default = panel::build_open_panel(&FileDialog::new(), mtm);
        // SAFETY: getter on a live panel (see above).
        #[allow(deprecated)]
        let default_types = unsafe { open_default.allowedFileTypes() };
        check(
            "NSOpenPanel: no filters -> allowedFileTypes() stays nil",
            default_types.is_none(),
        );
        // SAFETY: getter on a live panel (see above).
        let default_msg = unsafe { open_default.message() };
        check_eq(
            "NSOpenPanel: title None -> message() stays at the AppKit default (empty)",
            &default_msg.to_string(),
            "",
        );

        // ── NSSavePanel: fully configured (title + default_name + filter) ────
        let save_cfg = FileDialog::new()
            .title("Save it")
            .default_name("report.txt")
            .add_filter("Text", &["txt"]);
        let save_panel = panel::build_save_panel(&save_cfg, mtm);
        // SAFETY: getter on a live panel (see above).
        let save_msg = unsafe { save_panel.message() };
        check_eq(
            "NSSavePanel: title Some -> message() round-trips",
            &save_msg.to_string(),
            "Save it",
        );
        // SAFETY: `nameFieldStringValue()` getter on a live panel.
        let name = unsafe { save_panel.nameFieldStringValue() };
        check_eq(
            "NSSavePanel: default_name Some -> nameFieldStringValue() round-trips",
            &name.to_string(),
            "report.txt",
        );
        // SAFETY: getter on a live panel (see above).
        #[allow(deprecated)]
        let save_types = unsafe { save_panel.allowedFileTypes() };
        match save_types {
            Some(types) => {
                let got: Vec<String> = types.to_vec().iter().map(|s| s.to_string()).collect();
                check(
                    "NSSavePanel: filters -> allowedFileTypes() round-trips [txt]",
                    got == ["txt"],
                );
            }
            None => {
                println!("FAIL: NSSavePanel allowedFileTypes() is nil after configuration");
                std::process::exit(1);
            }
        }

        // ── NSSavePanel: defaults (title None + default_name None) ───────────
        let save_default = panel::build_save_panel(&FileDialog::new(), mtm);
        // SAFETY: getter on a live panel (see above).
        let default_name = unsafe { save_default.nameFieldStringValue() };
        // The AppKit default is a LOCALIZED placeholder ("Untitled" on an
        // English system — observed empirically), so the locale-stable
        // contract for the `default_name: None` arm is: (a) the field is
        // never written with caller/dialog-derived data, and (b) the arm is
        // deterministic — a second default-built panel carries the identical
        // AppKit default (no state leaks from the earlier configured panel).
        println!(
            "INFO: NSSavePanel nameFieldStringValue AppKit default = {:?}",
            default_name.to_string()
        );
        check(
            "NSSavePanel: default_name None -> nameFieldStringValue() not set to a caller value",
            default_name.to_string() != "report.txt",
        );
        let save_default_again = panel::build_save_panel(&FileDialog::new(), mtm);
        // SAFETY: getter on a live panel (see above).
        let default_name_again = unsafe { save_default_again.nameFieldStringValue() };
        check_eq(
            "NSSavePanel: default_name None is deterministic (second panel = same AppKit default)",
            &default_name_again.to_string(),
            &default_name.to_string(),
        );
        // SAFETY: getter on a live panel (see above).
        let save_default_msg = unsafe { save_default.message() };
        check_eq(
            "NSSavePanel: title None -> message() stays at the AppKit default (empty)",
            &save_default_msg.to_string(),
            "",
        );

        save_panel_url_drains_to_its_path(mtm);

        println!("macos_dialog_panel_config: all assertions passed");
    }
}

#[cfg(target_os = "macos")]
fn main() {
    macos_only::main()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("SKIP: macos_dialog_panel_config is a macOS-only live binary (AppKit main thread); nothing to run here");
}
