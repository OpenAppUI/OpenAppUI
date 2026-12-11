//! `cargo xtask <subcommand>` entry point.
//!
//! v0.1 subcommands:
//! - `check-style-default-features` — isolated default-feature umbrella/example build gate.
//! - `test-five-plus-examples` — metadata-discovered five-crate + example tests.
//! - `test-real-winit` — run the registered real-AppKit tests against
//!   a `xtask::RealWinitHarness` (macOS-only in v0.1).
//! - `audit-presentation-values` — discover fixed presentation inputs across widget sources.
//! - `audit-ap11` — AP#11 "shipped-but-unwired" surface audit
//!   (cross-platform; P3.3.4a foundation). Greps `examples/` +
//!   `tests/phase*.rs` for references to every `pub fn` / `pub struct` /
//!   `pub trait` / `pub enum` introduced under `crates/openapp-*/src/`
//!   since the last `phase-N-shipped` tag. Reports unwired surfaces
//!   AND runs a self-test against the canonical v0.1 5/5 AP#11
//!   enumeration. Exit 0 PASS, 1 FAIL, 2 tool error.
//! - `audit-sketches` — V-22 sketch-admission grep audit (per Phase 3.3
//!   P3.3.6; cross-platform). See `xtask::audit_sketches`.
//! - `audit-peek-in-reactive-scope` — D5 `.peek()`-in-reactive-scope
//!   static analyzer (cross-platform; P3.3.5a foundation, framework +
//!   CI integration in P3.3.5b). Scans every workspace `.rs` file for
//!   `.peek()` calls inside `derived(||...)` / `effect(||...)` /
//!   `derived_with_scope(||...)` closure bodies, with a
//!   `// PEEK-IN-SCOPE-OK: <reason>` escape mechanism on the preceding
//!   line. Exit 0 PASS, 1 FAIL, 2 tool error.
//! - `audit-rustdoc` — V-27 widget rustdoc claim heuristic linter
//!   (per Phase 3.3 P3.3.13a-1; cross-platform). See
//!   `xtask::audit_rustdoc`.
//! - `audit-rustdoc-cross-crate` — V-27 cross-crate rustdoc claim
//!   heuristic linter (per Phase 3.3 P3.3.13b-1 foundation +
//!   P3.3.13b-2 L4+L6 scope extension + P3.3.13b-3 L7+L8 scope
//!   extension; cross-platform).
//!   See `xtask::audit_rustdoc_cross_crate`. Accepts
//!   `--scope=L1,L2,L4,L6,L7,L8` (or `--scope all`); P3.3.13b-1
//!   shipped L1+L2; P3.3.13b-2 adds L4 (layout) + L6 (events/focus);
//!   P3.3.13b-3 adds L7 (platform) + L8 (umbrella + examples) —
//!   the D13 row of TEST_MATRIX.md §4 is structurally closed once
//!   13b-3 lands.
//! - `audit-resource-budgets` — Phase 3.3 D11 resource-budget tracker
//!   foundation (P3.3.11a). Parses `docs/build/phase3.3/RESOURCE_BUDGETS.md`
//!   and reports drift; consumer-card P3.3.11d wires `--assert` into CI.
//!   See `xtask::audit_resource_budgets`.
//! - `audit-test-taxonomy` — Phase 3.3 D14 test-taxonomy attribute
//!   mechanism foundation (P3.3.14a). Enumerates every workspace
//!   test + reports taxonomy-comment annotation coverage
//!   informationally. See `xtask::audit_test_taxonomy`.
//!   Consumer card P3.3.14b lifts to mechanism-witness ship-gate.
//! - `audit-mechanism-witness` — Phase 3.3 D14 mechanism-witness audit
//!   step (P3.3.14b). Runs each `kind=mechanism-witness` annotated
//!   test with its named mechanism reverted (simulated) and asserts
//!   the test FAILS. See `xtask::audit_mechanism_witness`. Foundation
//!   built on P3.3.14a's `audit_test_taxonomy` primitives.
//! - `audit-all` — Phase 3.3 P3.3.15c umbrella subcommand. Invokes
//!   the four currently-PR-blocking workspace audits
//!   (audit-sketches + audit-peek-in-reactive-scope + audit-rustdoc +
//!   audit-rustdoc-cross-crate) in sequence, short-circuiting on the
//!   first non-zero exit. Consumed by `.githooks/pre-commit` +
//!   `.github/workflows/ci.yml` in place of the prior four inline
//!   invocations. See `xtask::audit_all`. Forwards trailing args
//!   to `audit-rustdoc-cross-crate` (e.g., `--scope=L1,L2,L4,L6,L7,L8`).
//! - `audit-i18n` — Phase 5.0-i18n Q8 cross-locale `.ftl` validator
//!   (ruling R14; cross-platform). Walks every
//!   `crates/*/i18n/<locale>/<bundle>.ftl` catalog set and asserts
//!   (1) every bundle parses with `fluent-syntax 0.12`; (2) every en-US
//!   source key exists in every shipped locale or is fallback-annotated;
//!   (3) every `{ $var }` in a shipped message exists in its en-US
//!   source; (4) every select-variant identifier key is a valid CLDR
//!   plural category. Honors `--strict` (default; any finding fails) /
//!   `--warn-fallback` / `--ignore-fallback`. See `xtask::audit_i18n`.
//! - `audit-foreign-types` — Dependency_Roadmap §Fix #3 / v0.2-backlog
//!   AP#10 foreign-type / public-API CI lint (cross-platform). Scans the
//!   `crates/openapp-*/src/` framework surface for `pub` items whose
//!   signatures / fields leak a foreign external-dependency type
//!   (`skia_safe::*` / `winit::*` / `taffy::*` / `objc2_*::*` / … per
//!   `docs/build/README.md` §"Public API discipline") into the portable
//!   public API, with no escape hatch
//!   and the documented exemptions (evaluated __test-support gate,
//!   restricted visibility, platform / non-default-feature cfg-gate,
//!   workspace-only `__private` module). Exit 0 PASS, 1 FAIL, 2 tool error. See
//!   `xtask::audit_foreign_types`.
//!
//! ## Non-macOS skip
//!
//! With the `probes` feature, `test-real-winit` runs desktop probes on
//! macOS, Linux and Windows. Windows uses a bounded fresh child for its
//! real HWND/softbuffer-present/teardown smoke; unsupported hosts fail. The `audit-ap11`,
//! `audit-sketches`, `audit-peek-in-reactive-scope`, `audit-rustdoc`,
//! `audit-rustdoc-cross-crate`, `audit-resource-budgets`,
//! `audit-test-taxonomy`, `audit-mechanism-witness`, `audit-anti-vapor`,
//! `audit-widgets-doc`, `audit-foreign-types`, `audit-all`, `audit-i18n`, and
//! `audit-release-profile`
//! subcommands run on ALL platforms (they shell out to git / read source
//! files, not winit).

#![deny(rustdoc::broken_intra_doc_links)]

use xtask::feature_test_inventory;

fn print_feature_test_inventory() -> i32 {
    let root = xtask::walk::resolve_workspace_root();
    let result = (|| -> Result<(), String> {
        let roster = xtask::roster::load(&root).map_err(|error| error.to_string())?;
        let inventory = feature_test_inventory::inventory(&roster.metadata, &roster.root)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&inventory).map_err(|e| e.to_string())?
        );
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("feature-test inventory: {error}");
            2
        }
    }
}

fn print_gate_roster(args: &[String]) -> i32 {
    let result = (|| -> Result<(), String> {
        let root = if args.is_empty() {
            xtask::walk::resolve_workspace_root()
        } else if args.len() == 2 && args[0] == "--root" {
            xtask::walk::workspace_root(std::path::Path::new(&args[1]))
                .map_err(|error| error.to_string())?
        } else {
            return Err("gate-roster accepts only --root <workspace>".into());
        };
        let roster = xtask::roster::load(&root).map_err(|error| error.to_string())?;
        println!(
            "{}",
            serde_json::to_string_pretty(&roster.to_json().map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?
        );
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("gate-roster: {error}");
            2
        }
    }
}

fn print_rust_source_view(args: &[String]) -> i32 {
    let result = (|| -> Result<(), String> {
        if args != ["--stdin"] {
            return Err("rust-source-view requires --stdin".into());
        }
        use std::io::Read;
        let mut source = String::new();
        std::io::stdin()
            .read_to_string(&mut source)
            .map_err(|error| error.to_string())?;
        let source = xtask::walk::lex(&source)?;
        println!("{}", serde_json::json!({"code":source.code()}));
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("rust-source-view: {error}");
            2
        }
    }
}

fn print_nextest_groups(args: &[String]) -> i32 {
    let result = (|| -> Result<(), String> {
        let check = match args {
            [] => false,
            [arg] if arg == "--check" => true,
            _ => return Err("nextest-groups accepts only --check".into()),
        };
        let root = xtask::walk::resolve_workspace_root();
        let roster = xtask::roster::load(&root).map_err(|error| error.to_string())?;
        let block = roster
            .cargo_subprocess_override()
            .map_err(|error| error.to_string())?;
        let path = root.join(".config/nextest.toml");
        let text = std::fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let start = text
            .find("# BEGIN GENERATED cargo-subprocess")
            .ok_or("nextest configuration lacks generated group start")?;
        let marker = "# END GENERATED cargo-subprocess\n";
        let end = text[start..]
            .find(marker)
            .ok_or("nextest configuration lacks generated group end")?
            + start
            + marker.len();
        if check && text[start..end] != block {
            return Err(
                "generated cargo-subprocess group is stale; run cargo xtask nextest-groups".into(),
            );
        }
        if !check {
            std::fs::write(
                &path,
                format!("{}{}{}", &text[..start], block, &text[end..]),
            )
            .map_err(|error| error.to_string())?;
        }
        println!(
            "nextest cargo-subprocess group {}",
            if check { "current" } else { "generated" }
        );
        Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("nextest-groups: {error}");
            2
        }
    }
}

/// Run the metadata-driven house selection on the current checkout.
fn run_style_axes_gate(mode: &str, args: &[String]) -> i32 {
    let python = if cfg!(target_os = "windows") {
        "python"
    } else {
        "python3"
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    match std::process::Command::new(python)
        .current_dir(root)
        .arg("scripts/style_axes_gate.py")
        .arg(mode)
        .args(args)
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("style-axes gate could not execute: {error}");
            2
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    #[cfg(feature = "probes")]
    use xtask::tests::{ime, sanity};

    let args: Vec<String> = std::env::args().collect();
    let subcommand = args.get(1).map(String::as_str).unwrap_or("");

    let exit_code = match subcommand {
        "hot" => xtask::hot::run_with_args(&args[2..]),
        "feature-test-inventory" => print_feature_test_inventory(),
        "nextest-groups" => print_nextest_groups(&std::env::args().skip(2).collect::<Vec<_>>()),
        "gate-roster" => print_gate_roster(&args[2..]),
        "rust-source-view" => print_rust_source_view(&args[2..]),
        "check-style-default-features" => run_style_axes_gate("default-features", &args[2..]),
        "test-five-plus-examples" => run_style_axes_gate("five-plus-examples", &args[2..]),
        #[cfg(feature = "probes")]
        "test-real-winit" => run_test_real_winit_macos(),
        // Subprocess body for the pumped-seam ledger-#1 scenario. The
        // registered `pumped_ledger1::ledger1_window_created_fires_for_main`
        // test re-execs this binary with this subcommand so the
        // `run_app_pumped` real loop gets a FRESH process (winit's
        // event-loop recreation latch is process-global and the runner's
        // RealWinitHarness already owns this process's loop — see
        // `xtask/src/tests/pumped_ledger1.rs` module rustdoc). Also
        // invocable directly for a narrow one-shot probe run:
        // `cargo run -p xtask -- pumped-ledger1-probe`.
        #[cfg(feature = "probes")]
        "pumped-ledger1-probe" => xtask::tests::pumped_ledger1::run_probe(),
        // Pumped lifecycle probes (K1) — same subprocess pattern as
        // `pumped-ledger1-probe`: each registered scenario re-execs this
        // binary so `run_app_pumped` gets a FRESH process (one pumped
        // run per process; see `xtask/src/tests/pumped_common.rs`).
        // Also invocable directly, e.g.
        // `cargo run -p xtask -- pumped-close-probe`. Exit-code maps
        // live in each probe module's rustdoc.
        #[cfg(feature = "probes")]
        "pumped-close-probe" => xtask::tests::pumped_close::run_probe(),
        #[cfg(feature = "probes")]
        "pumped-close-veto-probe" => xtask::tests::pumped_close_veto::run_probe(),
        #[cfg(feature = "probes")]
        "pumped-replacement-probe" => xtask::tests::pumped_replacement::run_probe(),
        #[cfg(feature = "probes")]
        "pumped-startup-failure-probe" => xtask::tests::pumped_startup_failure::run_probe(),
        #[cfg(feature = "probes")]
        "pumped-open-failure-probe" => xtask::tests::pumped_open_failure::run_probe(),
        // K5 — appearance KVO live-flip probe. Mints a
        // `Theme::system_signal()` (installs the real NSAppearance
        // observer), flips the app-wide appearance dark→light mid-pump on
        // the main thread to fire `observe_value`, exercises the
        // synchronous `read_system_appearance_is_dark` read path, then
        // closes MAIN so `exiting`→`uninstall_observers`→
        // `AppearanceObserverGuard::Drop` deregister the observer. Window
        // titlebar visibly flips dark then light — expected. Exit-code map
        // in `xtask/src/tests/pumped_appearance.rs` module rustdoc.
        #[cfg(feature = "probes")]
        "pumped-appearance-probe" => xtask::tests::pumped_appearance::run_probe(),
        // phase5.0-a11y A1 — in-process AccessKit ACTIVATION probe (RED).
        // Once MAIN is created+drawn, retrieves MAIN's live `NSView *` via
        // `WindowHandle::ns_view_ptr()` and issues an in-process
        // `NSAccessibility::accessibilityChildren` query against it — the
        // production activation entry point. RED today (plain Adapter, no
        // overrides → no activation); flips GREEN when the A1
        // `SubclassingAdapter` swap lands. A real window flashes briefly.
        // Exit-code map in `xtask/src/tests/pumped_ax_activation.rs`.
        #[cfg(feature = "probes")]
        "pumped-ax-activation-probe" => xtask::tests::pumped_ax_activation::run_probe(),
        // phase5.0-a11y A2 — behavioral action-path wake-gap probe (RED).
        // Builds a real `openapp::WidgetApp` with a spy `AxButton` body,
        // installs a __test-support `AdapterHandle` on MAIN, pumps until the
        // window settles to idle, enqueues ONE inbound `ActionRequest` via
        // the router with NO other stimulus, and observes whether a real
        // frame fires + the target handler runs. RED today (the
        // `about_to_wait` wake predicate never consults the action queue →
        // the idle action never wakes a frame); flips GREEN when the A2
        // wake-predicate term lands. A real window flashes briefly.
        // Exit-code map in `xtask/src/tests/pumped_action_wake.rs`.
        #[cfg(feature = "probes")]
        "pumped-action-wake-probe" => xtask::tests::pumped_action_wake::run_probe(),
        // WA — live-winit `WindowHandle` forwarding-method probe. Once
        // MAIN materializes and draws a real frame, drives every
        // `WindowHandle` forward (set_title / set_cursor_icon /
        // set_ime_cursor_area / request_redraw / focus) against the live
        // winit window registered for MAIN, then closes MAIN. The window
        // title visibly retitles + the cursor flips to an I-beam briefly —
        // expected. Exit-code map in
        // `xtask/src/tests/pumped_window_handle.rs` module rustdoc.
        #[cfg(feature = "probes")]
        "pumped-window-handle-probe" => xtask::tests::pumped_window_handle::run_probe(),
        // WB — SPIKE: does an app-posted synthetic NSEvent key traverse
        // winit's macOS key-translation path? Once MAIN is created+drawn+
        // focused, posts a real 'a' keyDown/keyUp via event_post::post_key
        // on the main thread and records whether a KeyDown/TextInput
        // UiEvent reaches App::on_event (the event_translate KeyboardInput
        // + translate_key arms the K6 unit tests had to skip). A real
        // window flashes briefly. Exit-code map in
        // `xtask/src/tests/pumped_keyboard.rs` module rustdoc.
        #[cfg(feature = "probes")]
        "pumped-keyboard-probe" => xtask::tests::pumped_keyboard::run_probe(),
        "audit-presentation-values" => xtask::audit_presentation_values::run_with_args(&args[2..]),
        "audit-ap11" => xtask::audit_ap11::run(),
        "audit-sketches" => run_audit_sketches(),
        "audit-peek-in-reactive-scope" => xtask::audit_peek_in_reactive_scope::run(),
        "audit-rustdoc" => run_audit_rustdoc(),
        "audit-rustdoc-cross-crate" => run_audit_rustdoc_cross_crate(&args[2..]),
        "audit-resource-budgets" => xtask::audit_resource_budgets::run(),
        "audit-test-taxonomy" => xtask::audit_test_taxonomy::run(&args[2..]),
        "audit-mechanism-witness" => xtask::audit_mechanism_witness::run(&args[2..]),
        "audit-anti-vapor" => xtask::audit_anti_vapor::run(&args[2..]),
        "audit-widgets-doc" => xtask::audit_widgets_doc::run(&args[2..]),
        "audit-foreign-types" => run_audit_foreign_types(&args[2..]),
        "audit-host-neutral" => xtask::audit_host_neutral::run_with_args(&args[2..]),
        "api-baseline" => xtask::api_baseline::run_with_args(&args[2..]),
        "semver-checks" => xtask::semver_checks::run_with_args(&args[2..]),
        "audit-api-shape" => xtask::audit_api_shape::run_with_args(&args[2..]),
        "audit-all" => run_audit_all(&args[2..]),
        "i18n-datagen" => run_i18n_datagen(&args[2..]),
        "audit-i18n" => xtask::audit_i18n::run(&args[2..]),
        "audit-release-profile" => xtask::audit_release_profile::run(&args[2..]),
        "audit-publishable" => {
            xtask::audit_publishable::run(&xtask::audit_all::resolve_workspace_root())
        }
        "audit-msrv" => xtask::audit_msrv::run(&xtask::audit_all::resolve_workspace_root()),
        "" => {
            eprintln!("usage: cargo xtask <subcommand>");
            eprintln!("subcommands:");
            eprintln!(
                "    test-real-winit                  Run the real-winit / real-AppKit test suite"
            );
            eprintln!(
                "    audit-presentation-values        Discover fixed widget presentation inputs\n    audit-ap11                       Audit new pub-fn/struct surfaces for AP#11 wiring"
            );
            eprintln!(
                "    audit-sketches                   V-22 sketch-admission grep audit (Phase 3.3 P3.3.6)"
            );
            eprintln!(
                "    audit-peek-in-reactive-scope     Audit `.peek()` calls inside derived/effect bodies (D5)"
            );
            eprintln!(
                "    audit-rustdoc                    V-27 widget rustdoc claim heuristic audit (P3.3.13a-1)"
            );
            eprintln!(
                "    audit-rustdoc-cross-crate        V-27 cross-crate rustdoc claim heuristic audit (P3.3.13b-1 L1+L2 + P3.3.13b-2 L4+L6 + P3.3.13b-3 L7+L8)"
            );
            eprintln!(
                "    audit-resource-budgets           Phase 3.3 D11 resource-budget tracker (P3.3.11a)"
            );
            eprintln!(
                "    audit-test-taxonomy              Phase 3.3 D14 test-taxonomy enumeration foundation (P3.3.14a)"
            );
            eprintln!(
                "    audit-mechanism-witness          Phase 3.3 D14 mechanism-witness audit step (P3.3.14b)"
            );
            eprintln!(
                "    audit-anti-vapor                 Phase 4 P4.26b workspace anti-vapor audit (deferred-stub + feature-flag-coverage)"
            );
            eprintln!(
                "    audit-widgets-doc                CARD 6 WIDGETS.md ↔ shipped-surface drift auditor (doc `pub fn` must resolve in widget crates)"
            );
            eprintln!(
                "    audit-foreign-types              Dependency_Roadmap §Fix #3 / AP#10 foreign-type / public-API CI lint"
            );
            eprintln!(
                "    audit-host-neutral               public-API policy P4: the umbrella's surface is the same on every host (no cfg(target_os) pub item, no cfg-gated variant, no host-selected Platform* alias)"
            );
            eprintln!(
                "    api-baseline                     public-API ceiling: rustdoc-JSON snapshot of the umbrella's two worlds vs api/ (--check | --write; exit 3 = nightly absent, a skip)"
            );
            eprintln!(
                "    semver-checks                    cargo-semver-checks vs the last v* tag (switched on at the first tag; exit 3 = no tag / tool absent, a skip)"
            );
            eprintln!(
                "    audit-api-shape                  API census: P1 enums exhaustive by default (growable_enums.txt), all-pub structs #[non_exhaustive] + P2 every trait sealed or marked User-implementable + A31 panic docs true, no runtime part-field rejection + A35 WidgetId minted only through the runtime door"
            );
            eprintln!(
                "    audit-all                        Phase 3.3 P3.3.15c umbrella (5-audit pipeline for pre-commit + CI)"
            );
            eprintln!(
                "    i18n-datagen [--check]           Phase 5.0-i18n C5: generate (needs --features i18n-datagen + network) or --check the committed ICU4X data blob"
            );
            eprintln!(
                "    audit-i18n [--strict|...]        Phase 5.0-i18n Q8 cross-locale .ftl validator (parse/key/param/plural; Strict/WarnFallback/IgnoreFallback)"
            );
            eprintln!(
                "    audit-release-profile            Compile the --release --tests profile of every crate with release-only test arms (rot gate)"
            );
            2
        }
        other => {
            eprintln!("[xtask] unknown subcommand: {other}");
            eprintln!(
                "usage: cargo xtask <test-real-winit | audit-presentation-values | audit-ap11 | audit-sketches | audit-peek-in-reactive-scope | audit-rustdoc | audit-rustdoc-cross-crate | audit-resource-budgets | audit-test-taxonomy | audit-mechanism-witness | audit-anti-vapor | audit-widgets-doc | audit-foreign-types | audit-host-neutral | api-baseline | semver-checks | audit-api-shape | audit-all | i18n-datagen | audit-i18n | audit-release-profile | hot>"
            );
            2
        }
    };

    // Reference the imported modules so the unused-import lint doesn't
    // fire on builds where the inner subcommand branch isn't taken.
    // Linker DCE optimizes away the static reference in release builds.
    #[cfg(feature = "probes")]
    {
        let _: fn() -> Vec<sanity::RegisteredTest> = sanity::registered_tests;
        let _: fn() -> Vec<sanity::RegisteredTest> = ime::registered_tests;
        let _: sanity::TestFn = ime::test_pinyin_compose_n_i_space_yields_ni;
        let _: sanity::TestFn = ime::test_hiragana_compose_basic;
        let _: sanity::TestFn = ime::test_hangul_compose_basic;
    }

    std::process::exit(exit_code);
}

/// Run the V-22 sketch-admission audit. Platform-independent.
///
/// Resolves the workspace root from `CARGO_MANIFEST_DIR` (set by cargo
/// when invoked via `cargo xtask`) and walks parents until the
/// workspace root is found. See `xtask::audit_sketches::run`.
#[cfg(target_os = "macos")]
fn run_audit_sketches() -> i32 {
    let root = xtask::audit_sketches::resolve_workspace_root();
    eprintln!("[audit-sketches] workspace root: {}", root.display());
    xtask::audit_sketches::run(&root)
}

/// Run the V-27 widget rustdoc claim audit. Platform-independent.
///
/// See `xtask::audit_rustdoc::run`. Ship-gate semantics
/// (P3.3.13a-2): the audit returns non-zero on flagged widgets and
/// blocks PRs via CI + the `.githooks/pre-commit` hook. P3.3.13a-1
/// shipped the foundation tool in informational-only mode;
/// P3.3.13a-2 flipped the contract atomically with the CI wiring +
/// matrix cell flip (D13×{L3,L5} ✗→✓).
#[cfg(target_os = "macos")]
fn run_audit_rustdoc() -> i32 {
    let root = xtask::audit_rustdoc::resolve_workspace_root();
    eprintln!("[audit-rustdoc] workspace root: {}", root.display());
    xtask::audit_rustdoc::run(&root)
}

/// Run the V-27 cross-crate rustdoc claim audit (P3.3.13b-1
/// foundation + P3.3.13b-2 L4+L6 scope extension + P3.3.13b-3 L7+L8
/// scope extension). Platform-independent.
///
/// Accepts `--scope=L1,L2,L4,L6,L7,L8` (or `--scope all`); defaults to
/// all supported scopes (L1 + L2 + L4 + L6 + L7 + L8 after P3.3.13b-3).
/// With L7+L8 landed, the D13 row of TEST_MATRIX.md §4 is structurally
/// closed (all 8 cells covered). Ship-gate semantics match
/// [`run_audit_rustdoc`]: non-zero on flagged findings.
///
/// See `xtask::audit_rustdoc_cross_crate::run` for the heuristic +
/// AP#15 waiver framing.
#[cfg(target_os = "macos")]
fn run_audit_rustdoc_cross_crate(args: &[String]) -> i32 {
    let root = xtask::audit_rustdoc_cross_crate::resolve_workspace_root();
    eprintln!(
        "[audit-rustdoc-cross-crate] workspace root: {}",
        root.display()
    );
    xtask::audit_rustdoc_cross_crate::run(&root, args)
}

/// Run the P3.3.15c umbrella `audit-all` subcommand. Platform-
/// independent.
///
/// Delegates to `xtask::audit_all::run` which invokes the four
/// PR-blocking workspace audits in sequence
/// (audit-sketches → audit-peek-in-reactive-scope → audit-rustdoc →
/// audit-rustdoc-cross-crate) and short-circuits on the first
/// non-zero exit code. The `args` slice is forwarded verbatim to
/// the trailing `audit-rustdoc-cross-crate` subcommand — callers
/// pass `--scope=L1,L2,L4,L6,L7,L8` (or any subset) the same way
/// they would invoke the standalone subcommand. An empty `args`
/// slice triggers the cross-crate audit's default scope (all
/// supported scopes — full D13 row).
///
/// Consumed by `.githooks/pre-commit` + `.github/workflows/ci.yml`
/// in place of the four prior inline subcommand invocations. See
/// `xtask::audit_all` module rustdoc for the order rationale +
/// the discriminator excluding `audit-ap11` / `audit-resource-
/// budgets` / `audit-test-taxonomy` / `audit-mechanism-witness`
/// from the umbrella scope.
#[cfg(target_os = "macos")]
fn run_audit_all(args: &[String]) -> i32 {
    let root = xtask::audit_all::resolve_workspace_root();
    xtask::audit_all::run(&root, args)
}

/// Run the Dependency_Roadmap §Fix #3 / AP#10 foreign-type / public-API
/// lint. Platform-independent (reads source files; no winit).
///
/// Delegates to `xtask::audit_foreign_types::run_with_args`, which scans
/// the `crates/openapp-*/src/` framework surface for `pub` items leaking
/// a foreign external-dependency type into the public API, honoring the
/// documented exemptions (evaluated __test-support gate, restricted
/// visibility, platform / non-default-feature cfg-gate, workspace-only
/// `__private` module; was also `Painter::skia_scope`, `#[doc(hidden)]`
/// and a `// foreign-type-ok:` allow-list — retired). Exit 0 PASS (0 leaks), 1 FAIL (N leaks), 2 tool error.
#[cfg(target_os = "macos")]
fn run_audit_foreign_types(args: &[String]) -> i32 {
    xtask::audit_foreign_types::run_with_args(args)
}

/// Run the Phase 5.0-i18n `i18n-datagen` subcommand. Platform-independent.
///
/// - `i18n-datagen --check` → [`xtask::i18n_datagen::check`] — the hermetic
///   tri-binding freshness verifier (blob_sha256 + filter_spec_hash recomputed
///   from source-of-truth vs. the recorded manifest). NOT feature-gated; runs
///   in the default audit build. Exit 0 fresh, 1 stale/missing.
/// - `i18n-datagen` (no `--check`) → [`xtask::i18n_datagen::run`] — drives
///   `ExportDriver` → `BlobExporter` to (re)generate the committed blob +
///   manifest. Only meaningful with the xtask-only `i18n-datagen` feature ON
///   (D-C5-3); the default build's `run()` stub prints the feature-passing
///   command. Generation needs the network (CLDR sources over 443, D-C5-1).
///   Exit 0 generated, 1 on error.
fn run_i18n_datagen(args: &[String]) -> i32 {
    let check_mode = args.iter().any(|a| a == "--check");
    if check_mode {
        match xtask::i18n_datagen::check() {
            Ok(()) => {
                eprintln!("[i18n-datagen] --check: committed blob + manifest are FRESH");
                0
            }
            Err(fault) => {
                eprintln!("[i18n-datagen] --check FAILED: {fault}");
                1
            }
        }
    } else {
        match xtask::i18n_datagen::run() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("[i18n-datagen] generation failed: {e}");
                eprintln!(
                    "[i18n-datagen] generation needs the xtask-only `i18n-datagen` feature AND \
                     network (CLDR sources over 443): \
                     cargo run -p xtask --features i18n-datagen -- i18n-datagen"
                );
                1
            }
        }
    }
}

#[cfg(all(target_os = "macos", feature = "probes"))]
fn run_test_real_winit_macos() -> i32 {
    use xtask::runner::RealWinitHarness;
    use xtask::tests::{ime, sanity};

    // Per P1.6.3 card §"Output": register the 3 IME tests after the
    // sanity test in a single combined table.
    use sanity::TestFn;
    let mut tests = sanity::registered_tests();
    tests.push((
        "ime::test_pinyin_compose_n_i_space_yields_ni",
        ime::test_pinyin_compose_n_i_space_yields_ni as TestFn,
    ));
    tests.push((
        "ime::test_hiragana_compose_basic",
        ime::test_hiragana_compose_basic as TestFn,
    ));
    tests.push((
        "ime::test_hangul_compose_basic",
        ime::test_hangul_compose_basic as TestFn,
    ));
    // Pumped-seam behavioral witness for untestable-band ledger bug #1
    // (runs the probe in a subprocess; EXPECTED FAILED until the
    // production window_created fix lands — the runner's FAILED line IS
    // the live observation report).
    tests.push((
        "pumped_ledger1::ledger1_window_created_fires_for_main",
        xtask::tests::pumped_ledger1::ledger1_window_created_fires_for_main as TestFn,
    ));
    // Pumped lifecycle scenarios (K1) — each re-execs this binary with
    // its probe subcommand (fresh process per pumped run; see
    // `xtask/src/tests/pumped_common.rs`). A real macOS window flashes
    // briefly per probe, and the two performClose-driven probes beep
    // once per close ask — expected.
    tests.push((
        "pumped_close::close_lifecycle_scenario",
        xtask::tests::pumped_close::close_lifecycle_scenario as TestFn,
    ));
    tests.push((
        "pumped_close_veto::close_veto_scenario",
        xtask::tests::pumped_close_veto::close_veto_scenario as TestFn,
    ));
    tests.push((
        "pumped_replacement::deferred_replacement_scenario",
        xtask::tests::pumped_replacement::deferred_replacement_scenario as TestFn,
    ));
    tests.push((
        "pumped_startup_failure::startup_failure_scenario",
        xtask::tests::pumped_startup_failure::startup_failure_scenario as TestFn,
    ));
    tests.push((
        "pumped_open_failure::deferred_open_failure_scenario",
        xtask::tests::pumped_open_failure::deferred_open_failure_scenario as TestFn,
    ));
    // K5 — appearance KVO live-flip scenario: re-execs the
    // `pumped-appearance-probe` subcommand (fresh process). Flips the
    // app-wide NSAppearance dark→light mid-pump to drive the real
    // `observe_value` KVO callback + the synchronous
    // `read_system_appearance_is_dark` read; the probe window's titlebar
    // visibly flips dark then light — expected.
    tests.push((
        "pumped_appearance::appearance_kvo_scenario",
        xtask::tests::pumped_appearance::appearance_kvo_scenario as TestFn,
    ));
    // phase5.0-a11y A1 — AccessKit activation scenario (INTENTIONAL RED):
    // re-execs the `pumped-ax-activation-probe` subcommand (fresh process).
    // Issues an in-process NSAccessibility query against MAIN's live NSView
    // and asserts the AccessKit activation state-flip reached the view.
    // EXPECTED FAILED ("LEDGER #2 OBSERVED LIVE") until the A1
    // SubclassingAdapter swap lands — the runner's FAILED line IS the live
    // observation report. A real window flashes briefly.
    tests.push((
        "pumped_ax_activation::ax_activation_scenario",
        xtask::tests::pumped_ax_activation::ax_activation_scenario as TestFn,
    ));
    // phase5.0-a11y A2 — action-path wake-gap scenario (INTENTIONAL RED):
    // re-execs the `pumped-action-wake-probe` subcommand (fresh process).
    // Builds a real `openapp::WidgetApp` with a spy `AxButton`, settles the
    // window to idle, enqueues ONE inbound `ActionRequest` with NO other
    // stimulus, and asserts a real frame fires + the target handler runs.
    // EXPECTED FAILED ("A2 OBSERVED LIVE") until the A2 wake-predicate term
    // lands — the runner's FAILED line IS the live observation report. A
    // real window flashes briefly.
    tests.push((
        "pumped_action_wake::action_wake_scenario",
        xtask::tests::pumped_action_wake::action_wake_scenario as TestFn,
    ));
    // WA — live-winit `WindowHandle` forwarding-method scenario: re-execs
    // the `pumped-window-handle-probe` subcommand (fresh process). Drives
    // every `WindowHandle` forward against the live winit window for MAIN;
    // the window briefly retitles + shows an I-beam cursor — expected.
    tests.push((
        "pumped_window_handle::window_handle_scenario",
        xtask::tests::pumped_window_handle::window_handle_scenario as TestFn,
    ));
    // WB — keyboard translate scenario: re-execs the
    // `pumped-keyboard-probe` subcommand (fresh process). Posts real
    // synthetic 'a' / ArrowLeft / Enter / Escape / Cmd+a key events
    // through AppKit and asserts each surfaces to `App::on_event` as the
    // expected translated `UiEvent` — driving the `event_translate`
    // KeyboardInput + translate_key / translate_modifiers arms the K6
    // unit tests had to skip (winit 0.30.13 `KeyEvent` is not
    // in-process-constructible). The window briefly takes focus — expected.
    tests.push((
        "pumped_keyboard::keyboard_scenario",
        xtask::tests::pumped_keyboard::keyboard_scenario as TestFn,
    ));

    eprintln!(
        "[xtask] test-real-winit: {} test(s) registered",
        tests.len()
    );

    let mut harness = match RealWinitHarness::new() {
        Ok(h) => h,
        Err(e) => {
            eprintln!("[xtask] harness init failed: {e}");
            return 1;
        }
    };

    let mut passes = 0u32;
    let mut fails = 0u32;
    for (name, test_fn) in &tests {
        eprintln!("[xtask] running {name}");
        match test_fn(&mut harness) {
            Ok(()) => {
                passes += 1;
                eprintln!("[xtask] {name} PASSED");
            }
            Err(e) => {
                fails += 1;
                eprintln!("[xtask] {name} FAILED: {e:?}");
            }
        }
        // Reset harness state between tests (close any open window
        // and drain pending events). close_window is idempotent.
        let _ = harness.close_window();
    }

    eprintln!("[xtask] summary: {passes} passed / {fails} failed");
    if fails > 0 {
        1
    } else {
        0
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let subcommand = args.get(1).map(String::as_str).unwrap_or("");
    match subcommand {
        #[cfg(all(target_os = "linux", feature = "probes"))]
        "package-linux-meta" | "package-linux-deb" => {
            std::process::exit(xtask::package_linux::run(subcommand, &args[2..]))
        }
        "hot" => std::process::exit(xtask::hot::run_with_args(&args[2..])),
        "feature-test-inventory" => std::process::exit(print_feature_test_inventory()),
        "gate-roster" => std::process::exit(print_gate_roster(&args[2..])),
        "rust-source-view" => std::process::exit(print_rust_source_view(&args[2..])),
        "nextest-groups" => std::process::exit(print_nextest_groups(&args[2..])),
        "check-style-default-features" => {
            std::process::exit(run_style_axes_gate("default-features", &args[2..]))
        }
        "test-five-plus-examples" => {
            std::process::exit(run_style_axes_gate("five-plus-examples", &args[2..]))
        }
        #[cfg(feature = "probes")]
        "test-real-winit" => {
            #[cfg(target_os = "linux")]
            std::process::exit(xtask::linux_probes::run(&args[2..]));
            #[cfg(windows)]
            std::process::exit(xtask::windows_probes::run(&args[2..]));
            #[cfg(not(any(target_os = "linux", windows)))]
            {
                eprintln!("[xtask] real-winit tests are unavailable on this platform");
                std::process::exit(1);
            }
        }
        "audit-presentation-values" => {
            std::process::exit(xtask::audit_presentation_values::run_with_args(&args[2..]));
        }
        "audit-ap11" => {
            std::process::exit(xtask::audit_ap11::run());
        }
        "audit-sketches" => {
            // Platform-independent — runs the same on Linux/Windows.
            let root = xtask::audit_sketches::resolve_workspace_root();
            eprintln!("[audit-sketches] workspace root: {}", root.display());
            std::process::exit(xtask::audit_sketches::run(&root));
        }
        "audit-peek-in-reactive-scope" => {
            std::process::exit(xtask::audit_peek_in_reactive_scope::run());
        }
        "audit-rustdoc" => {
            // Platform-independent — runs the same on Linux/Windows.
            let root = xtask::audit_rustdoc::resolve_workspace_root();
            eprintln!("[audit-rustdoc] workspace root: {}", root.display());
            std::process::exit(xtask::audit_rustdoc::run(&root));
        }
        "audit-rustdoc-cross-crate" => {
            // Platform-independent — cross-crate caller-claim audit
            // (P3.3.13b-1 foundation + P3.3.13b-2 L4+L6 + P3.3.13b-3
            // L7+L8). Accepts `--scope=L1,L2,L4,L6,L7,L8` (or
            // `--scope all`).
            let root = xtask::audit_rustdoc_cross_crate::resolve_workspace_root();
            eprintln!(
                "[audit-rustdoc-cross-crate] workspace root: {}",
                root.display()
            );
            std::process::exit(xtask::audit_rustdoc_cross_crate::run(&root, &args[2..]));
        }
        "audit-resource-budgets" => {
            // Platform-independent — pure stdlib markdown parser.
            std::process::exit(xtask::audit_resource_budgets::run());
        }
        "audit-test-taxonomy" => {
            // Platform-independent — pure stdlib test-source scanner.
            // P3.3.14c: `--by-cell` flag enables cell -> tests cross-index
            // emission (per-test cell mapping for D14 row matrix cite).
            std::process::exit(xtask::audit_test_taxonomy::run(&args[2..]));
        }
        "audit-mechanism-witness" => {
            // Platform-independent — runs cargo test under simulated
            // mechanism-revert per P3.3.14b.
            std::process::exit(xtask::audit_mechanism_witness::run(&args[2..]));
        }
        "audit-anti-vapor" => {
            // Platform-independent — pure stdlib + toml. P4.26b
            // workspace anti-vapor audit (deferred-stub +
            // feature-flag-coverage).
            std::process::exit(xtask::audit_anti_vapor::run(&args[2..]));
        }
        "audit-widgets-doc" => {
            // Platform-independent — pure stdlib + toml. CARD 6
            // WIDGETS.md ↔ shipped-surface drift auditor.
            std::process::exit(xtask::audit_widgets_doc::run(&args[2..]));
        }
        "audit-foreign-types" => {
            // Platform-independent — pure stdlib source scanner.
            // Dependency_Roadmap §Fix #3 / AP#10 foreign-type /
            // public-API CI lint.
            std::process::exit(xtask::audit_foreign_types::run_with_args(&args[2..]));
        }
        "audit-host-neutral" => {
            // Platform-independent — pure stdlib source scanner.
            // Public-API policy P4: one surface on every host.
            std::process::exit(xtask::audit_host_neutral::run_with_args(&args[2..]));
        }
        "api-baseline" => {
            // Platform-independent — drives `rustup run nightly cargo rustdoc`.
            // Public-API ceiling (audit S2 / A16).
            std::process::exit(xtask::api_baseline::run_with_args(&args[2..]));
        }
        "semver-checks" => {
            // Platform-independent — drives cargo-semver-checks once a v* tag exists.
            std::process::exit(xtask::semver_checks::run_with_args(&args[2..]));
        }
        "audit-api-shape" => {
            // Platform-independent — syn source census (API heat 1, P1 + P2).
            std::process::exit(xtask::audit_api_shape::run_with_args(&args[2..]));
        }
        "audit-all" => {
            // Platform-independent — umbrella subcommand (P3.3.15c)
            // invoking the four PR-blocking workspace audits in
            // sequence. Trailing args forwarded to
            // audit-rustdoc-cross-crate.
            let root = xtask::audit_all::resolve_workspace_root();
            std::process::exit(xtask::audit_all::run(&root, &args[2..]));
        }
        "i18n-datagen" => {
            // Platform-independent — Phase 5.0-i18n C5. `--check` runs the
            // hermetic tri-binding freshness verifier in the default build;
            // bare generation needs the xtask-only `i18n-datagen` feature +
            // network (D-C5-1/D-C5-3).
            std::process::exit(run_i18n_datagen(&args[2..]));
        }
        "audit-i18n" => {
            // Platform-independent — Phase 5.0-i18n Q8 cross-locale `.ftl`
            // validator (ruling R14). Pure stdlib + fluent-syntax; reads only
            // in-repo `.ftl`. Honors --strict (default) / --warn-fallback /
            // --ignore-fallback.
            std::process::exit(xtask::audit_i18n::run(&args[2..]));
        }
        "audit-release-profile" => {
            // Platform-independent — the release-profile TEST ROT gate.
            // Compiles `--release --tests` for every crate with release-only
            // test arms; the dev-profile gates structurally cannot.
            std::process::exit(xtask::audit_release_profile::run(&args[2..]));
        }
        "audit-publishable" => {
            // Platform-independent — audit S1 (A1): package, name fork-dependent crates, verify-build the rest.
            std::process::exit(xtask::audit_publishable::run(
                &xtask::audit_all::resolve_workspace_root(),
            ));
        }
        "audit-msrv" => {
            // Platform-independent — audit S1 (A34): `cargo +<rust-version> check --workspace`
            // only when that toolchain is installed; never installs, never cross-targets.
            std::process::exit(xtask::audit_msrv::run(
                &xtask::audit_all::resolve_workspace_root(),
            ));
        }
        _ => {
            eprintln!(
                "usage: cargo xtask <test-real-winit | audit-presentation-values | audit-ap11 | audit-sketches | audit-peek-in-reactive-scope | audit-rustdoc | audit-rustdoc-cross-crate | audit-resource-budgets | audit-test-taxonomy | audit-mechanism-witness | audit-anti-vapor | audit-widgets-doc | audit-foreign-types | audit-host-neutral | api-baseline | semver-checks | audit-api-shape | audit-all | i18n-datagen | audit-i18n | audit-release-profile | hot>"
            );
            eprintln!(
                "(test-real-winit needs --features probes and a desktop on macOS/Linux/Windows; audit-* is cross-platform)"
            );
            std::process::exit(2);
        }
    }
}
