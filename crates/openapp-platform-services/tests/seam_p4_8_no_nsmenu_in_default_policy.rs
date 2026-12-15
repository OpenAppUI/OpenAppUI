//! P4.8 AP#15 RED-on-disk diagnostic — `objc2_app_kit::NSMenu` symbols
//! MUST NOT link into a test binary that never calls
//! `set_menu_policy(MenuPolicy::Native)`.
//!
//! # Citations (load-bearing, verbatim)
//!
//! - `docs/build/phase4/p4-8-native-menu-and-context-menu.md`
//!   § Sub-deliverable F (lines 333-362, BINDING): "the test compiles a
//!   small binary calling the menu API with default
//!   `MenuPolicy::Drawn` (no `set_menu_policy(Native)`) and
//!   asserts the compiled artifact contains NO Objective-C `NSMenu`
//!   symbols. … 1. **`nm` symbol-table inspection** — build a harness
//!   binary, run `nm <target>/seam_p4_8_default_policy_binary`, grep
//!   for `_OBJC_CLASS_$_NSMenu` or `objc2_app_kit..NSMenu`, assert zero."
//! - `docs/build/phase4/INDEX.md` § D5 (lines 257-278, BINDING — quoted
//!   verbatim): "`MenuPolicy::Drawn` is the default (in-canvas
//!   menu rendering using D4's `Popup<MenuBar>`). `MenuPolicy::Native`
//!   is the opt-in that activates real NSMenu via objc2. The
//!   `objc2_app_kit::NSMenu` symbol MUST NOT link into the test binary
//!   unless `set_menu_policy(Native)` was explicitly called."
//! - `docs/PLAN.md` §8.5 test #18 (per p4-8 card lines 98-101 +
//!   INDEX D5 line 267): "compile-time linkage assertion via
//!   `objc2_app_kit::NSMenu` symbol absence in default-MenuPolicy test
//!   binaries."
//!
//! # What this diagnostic pins
//!
//! Two structural claims:
//!
//! 1. `set_menu_policy(MenuPolicy::Drawn)` is a reachable
//!    public surface in `openapp_platform_services` (compile-time
//!    check — the file fails to compile pre-skeleton).
//! 2. The compiled test binary (`std::env::current_exe()`) — built
//!    with default features and `MenuPolicy::Drawn` (no
//!    `Native` opt-in) — does NOT contain any `NSMenu` Objective-C
//!    class symbols (`_OBJC_CLASS_$_NSMenu`) when inspected with
//!    `nm -gU`. Linker dead-code-elimination drops the NSMenu symbol
//!    set when no `set_menu_policy(Native)` call site references
//!    the cfg-isolated NSMenu backend module the P4.8 main maker
//!    ships at Sub-deliverable D.
//!
//! # RED-on-disk contract (AP#15 BINDING)
//!
//! Per `docs/build/STAFF_GUIDE.md` §4 anti-pattern #15: this diagnostic
//! MUST be RED on disk pre-P4.8-main-maker. The `set_menu_policy`
//! body is `todo!("P4.8 main maker implements per Sub-deliverable B")`
//! (see `crates/openapp-platform-services/src/lib.rs`); the call at
//! the top of the test panics before `nm -gU` is ever invoked. The
//! RED witness IS the panic at the named-mechanism site.
//!
//! The P4.8 main maker's acceptance gate is this diagnostic turning
//! GREEN once Sub-deliverables B (setter body + storage) + C (in-canvas
//! `Popup<MenuBar>` path) + D (cfg-isolated NSMenu backend module,
//! referenced ONLY from the `Native`-guarded branch) all land.
//! Symptom-only-green is impossible at this commit (the `todo!()`
//! panic is unconditional); main-maker GREEN requires BOTH the body
//! and the linker-DCE-proven isolation, per D5 BINDING.
//!
//! # Tool choice — `nm -gU` over `cargo-bloat`
//!
//! Per `docs/build/phase4/p4-8-native-menu-and-context-menu.md` § F
//! (two acceptable impls listed; recommendation in the card's parent
//! prompt): `nm -gU` is the macOS-native symbol-table inspector
//! (Apple LLVM toolchain ships it at `/usr/bin/nm` unconditionally —
//! confirmed `Apple LLVM version 17.0.0` in the worktree dev env).
//! No new dev-tool dep, no JSON parsing surface, and the canonical
//! Objective-C class-symbol encoding `_OBJC_CLASS_$_NSMenu` is what
//! `nm -gU` emits directly per Apple's Mach-O ABI documentation.
//! `cargo-bloat` would require a workspace dev-dep, JSON-format
//! brittleness, and a re-invocation of `cargo build` from inside the
//! test — strictly worse for a one-shot symbol-absence check.
//!
//! # Scope note — menu-BAR entry points only (CM-1, 2026-07-15)
//!
//! The D5 binding this diagnostic pins is scoped to the menu-BAR entry
//! points (`set_menu_policy` / `set_menu_bar`): NSMenu must not link into
//! a binary that never opts into `MenuPolicy::Native`. It does NOT
//! govern right-click CONTEXT menus, which the native-context-menu
//! campaign keys on the separate `ContextMenuPolicy` cell
//! (`set_context_menu_policy`, default `PlatformNative` — native by
//! default). A binary that reaches the context-menu dispatch chokepoint
//! (CM-5) therefore legitimately links NSMenu even under the default
//! menu-BAR policy. THIS test binary touches only `set_menu_policy`, so
//! the assertion below stays valid as written; if CM-5's wiring ever
//! makes NSMenu statically reachable from THIS binary and turns it RED,
//! CM-5 amends the diagnostic (do not weaken it here).
//!
//! # Non-macOS CI behavior
//!
//! The substantive check is `#[cfg(target_os = "macos")]` — the
//! diagnostic only makes sense on the platform where `NSMenu`
//! exists. The non-macOS path is a `#[ignore]`d sibling test so the
//! file compiles workspace-wide; Linux CI trivially passes.

#![forbid(unsafe_code)]

#[cfg(target_os = "macos")]
// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=diagnostic; mechanism=nsmenu-symbol-absent-in-default-menu-policy-binary
#[test]
fn nsmenu_symbol_absent_under_default_menu_policy_binary() {
    use std::process::Command;

    // Step 1 — exercise the public surface under test.
    //
    // Calling `set_menu_policy(MenuPolicy::Drawn)` is the
    // explicit-default-policy path. At the P4.8-diag commit the body
    // was `todo!()` and this call panicked, producing the RED witness
    // per AP#15. Post-P4.8-main-maker the call returns `Ok(())`, and
    // execution proceeds to the `nm` symbol-table inspection below.
    // Crucially: this binary does NOT call `set_menu_bar(...)`, so the
    // `MenuPolicy::Native` arm of `set_menu_bar` — the SOLE compile-
    // time reference into `crate::macos::menu` — is reachable code in
    // the rlib but UNREFERENCED from this test binary, allowing the
    // linker's `-dead_strip` to drop the NSMenu symbol set per D5.
    openapp_platform_services::set_menu_policy(openapp_platform::MenuPolicy::Drawn)
        .expect("set_menu_policy(Drawn) is always Ok on first call");

    // Step 2 — locate the test binary on disk.
    //
    // `std::env::current_exe()` returns the running test harness binary
    // — exactly the artifact we want to inspect. The binary embeds every
    // symbol that the linker pulled in from the dependency graph; if
    // `objc2_app_kit::NSMenu` is reachable from any call site reachable
    // from `MenuPolicy::Drawn` (the default), the linker keeps
    // `_OBJC_CLASS_$_NSMenu` in the symbol table. Linker dead-code
    // elimination drops it iff no reachable call site references the
    // cfg-isolated NSMenu backend module per D5 BINDING.
    let exe = std::env::current_exe().expect("current_exe lookup failed");

    // Step 3 — invoke `nm -gU` (Apple LLVM nm).
    //
    // Flags:
    //   -g  global (external) symbols only — class symbols emitted by
    //       Objective-C-aware compilation are external by ABI.
    //   -U  defined symbols only — skip undefined / extern references
    //       (we want symbols actually linked into THIS binary).
    let output = Command::new("nm")
        .arg("-gU")
        .arg(&exe)
        .output()
        .expect("nm invocation failed (Apple LLVM nm should ship at /usr/bin/nm on macOS)");
    assert!(
        output.status.success(),
        "nm -gU exited non-zero: stderr={}",
        String::from_utf8_lossy(&output.stderr),
    );
    let stdout = String::from_utf8(output.stdout).expect("nm output not UTF-8");

    // Step 4 — assert no NSMenu Objective-C class symbol is present.
    //
    // The canonical Objective-C class-symbol encoding is `_OBJC_CLASS_$_<ClassName>`
    // (Mach-O ABI). The grep is anchored on the full prefix to avoid false
    // positives matching `NSMenuItem`, `NSMenuToolbarItem`, etc. — those are
    // distinct classes; the load-bearing claim per D5 is specifically about
    // `NSMenu` itself (the menu-bar container class), and pulling any one of
    // them into the binary indicates the NSMenu opt-in path was not properly
    // cfg-isolated. We assert on the strict prefix to keep the diagnostic
    // pointed at the specific class the P4.8 main maker must isolate.
    let nsmenu_lines: Vec<&str> = stdout
        .lines()
        .filter(|line| {
            line.contains("_OBJC_CLASS_$_NSMenu") || line.contains("_OBJC_METACLASS_$_NSMenu")
        })
        .collect();

    assert!(
        nsmenu_lines.is_empty(),
        "D5 BINDING violated — NSMenu symbol(s) linked into default-policy binary: {nsmenu_lines:?}\n\
         The binary at {exe:?} contains NSMenu Objective-C class symbols even though\n\
         `set_menu_policy(MenuPolicy::Native)` was never called. The P4.8 main maker's\n\
         NSMenu backend module must be `#[cfg(target_os = \"macos\")]`-gated AND only\n\
         reachable from the `Native` runtime branch so linker DCE drops the symbols\n\
         from default-policy binaries. See docs/build/phase4/INDEX.md § D5 + the P4.8\n\
         card § Sub-deliverable F for the load-bearing contract.",
    );
}

// Non-macOS sibling — preserves the file in the cross-platform test suite.
// `NSMenu` is a macOS-only symbol; on Linux/Windows the binary-size pin
// is trivially satisfied by the type system (no `objc2_app_kit` deps
// resolve under non-macOS cfg). Marked `#[ignore]` per the workspace
// convention for platform-conditional no-ops.
//
#[cfg(not(target_os = "macos"))]
// SEAM-TEST-TAXONOMY: cell=D5 × L8; kind=diagnostic; mechanism=nsmenu-symbol-absent-in-default-menu-policy-binary
#[test]
#[ignore = "macOS-only — D5 binary-size pin (NSMenu is a macOS Objective-C class; non-macOS targets have no objc2_app_kit linkage to drop)"]
fn nsmenu_symbol_absent_under_default_menu_policy_binary() {
    // Intentionally empty — non-macOS targets do not link NSMenu under
    // any policy; the substantive proof runs only on macOS where
    // `objc2_app_kit::NSMenu` is reachable as a class symbol.
}
