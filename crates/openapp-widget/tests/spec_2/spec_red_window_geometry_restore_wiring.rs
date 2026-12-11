//! INTENTIONAL RED — source-presence witness for the Phase 6.1 B3
//! window-geometry SAVE/RESTORE RUNTIME wiring (`openapp-widget`).
//!
//! EXPECTED TO FAIL until phase6.1 card **p61-10** (B3 runtime: window-geometry
//! save/restore orchestration) lands.
//!
//! ## What this pins (and WHY it lives here, not in platform)
//!
//! B3 = "relaunch reopens to the last-viewed window frame." The LAYERING TRAP
//! (DECISIONS.md §Crate layering, load-bearing): `Window` lives in
//! `openapp-platform`, BELOW `openapp-platform-services` where `Preferences`
//! lives — a window therefore CANNOT read `Preferences`. The save/restore wiring
//! must live in the RUNTIME (`openapp-widget`), which sits ABOVE both: it reads
//! geometry from `Preferences` (services) and applies it via the `Window` API
//! (platform). Adding a `platform -> platform-services` edge would be a cycle.
//!
//! This card adds the RUNTIME half of the B3 hook to `WidgetApp`
//! (crates/openapp-widget/src/app.rs):
//!
//!   * a public OPT-IN builder `WidgetApp::with_window_geometry_persistence(
//!     app_id) -> Self` that enables the hook keyed by `app_id` (mirrors the
//!     existing `with_menu_bar` / `with_per_window_body` builder shape); AND
//!   * RESTORE: at window creation (`App::window_created`, where the runtime
//!     already installs per-window IME / cursor / scale seams and receives the
//!     `&WindowHandle`), read the saved frame for this window's key from
//!     `openapp_platform_services::Preferences` and apply the saved ORIGIN/SIZE
//!     before the window settles (via the platform `WindowConfig::position` /
//!     `WindowHandle` frame API, card p61-09); AND
//!   * SAVE: on window close (`App::on_window_close`), read the live frame off
//!     the `WindowHandle` (`outer_position()` + `size()`, card p61-09) and
//!     persist it to `Preferences` keyed by the window key.
//!
//! ## Why RED / the gap
//!
//! Re-derived on the current tree @ 142b10c5:
//!   * `impl WidgetApp` (app.rs) has builders `new / with_per_window_body /
//!     with_menu_bar / with_overlay / theme / ...` — NO geometry-persistence
//!     opt-in.
//!   * `App::window_created` (app.rs) installs IME/cursor/scale/a11y seams but
//!     never reads `Preferences` and never applies a saved frame.
//!   * `App::on_window_close` (app.rs) drops the per-window runtime but never
//!     persists the window frame.
//!   * `openapp_platform_services::Preferences` does not exist yet (card p61-07
//!     / B2). This card DEPENDS on B2 (and transitively B3-platform p61-09).
//! So all three assertions below fail at the presence check (NOT a build error —
//! the file reads source text, it does not call the absent API).
//!
//! ## AP#15 source-presence idiom (precedent: openapp-platform/tests/
//! spec_red_window_size_signal_api.rs; widget-side: conf_s3_3_2_*.rs)
//!
//! A direct behavioral call to absent APIs (`Preferences`,
//! `WidgetApp::with_window_geometry_persistence`) is a *build* error, not a
//! *test* failure, so it cannot be a runnable RED witness in the planning phase.
//! This reads the production source at RUNTIME (`std::fs`, NOT `include_str!`),
//! strips comment lines so a COMMENT cannot satisfy the requirement (band-aid
//! immune), and asserts the real declarations are present.
//!
//! ## The BEHAVIORAL observable the EXECUTION maker authors at p61-10
//!
//! (Fully specified inside card p61-10 — NOT run now.) Using the platform
//! __test-support seam `drain_deferred_queue_for_test_support() -> Vec<(WindowId,
//! WindowConfig)>` (+ `empty_window_handle_for_test_support` / a stubbed
//! Preferences dir): drive the SAVE path on a window whose live frame is
//! `(origin=(120,80), size=(640,480))`; assert the bytes written under the
//! window key encode that frame. Then, in a FRESH runtime with the same
//! `app_id`/window key, drive the RESTORE path and assert the `WindowConfig`
//! handed to window creation carries `position == Some((120,80))` and
//! `size == (640,480)` — a real-state observable (the actual config that would
//! create the window), NOT a return value / trace. AP#18: revert the
//! apply-at-creation arm -> the drained config carries the DEFAULT frame
//! (`position == None`), re-RED-ing the behavioral test.
//!
//! ## AP#18 (revert-replay) note
//!
//! When p61-10 lands and greens this witness, reverting it — removing the
//! `with_window_geometry_persistence` builder, or the Preferences read in
//! `window_created`, or the Preferences write in `on_window_close` — must turn
//! this witness RED again. The assertions key on the real `impl WidgetApp` /
//! `fn window_created` / `fn on_window_close` slices, not a proxy.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness is intentionally un-`#[ignore]`'d and RED. It is the
//! source-presence gate for the B3 runtime save/restore wiring. Do NOT delete it
//! and do NOT `#[ignore]` it to quiet CI — it is supposed to be RED until
//! p61-10 lands, then it stands as the regression guard for that surface. Per
//! house convention the file is dependency-free (std-only) and ungated.
//!
//! ## Registry pointer
//!
//! Plan home: docs/build/phase6.1-AppPrimitives/INDEX.md (Phase 6.1 — B3 owns
//! the window-geometry save/restore hook; p61-09 = platform primitive, p61-10
//! = runtime wiring; depends on p61-07/B2 Preferences).

use std::fs;
use std::path::{Path, PathBuf};

/// Resolve a path under this crate's `src/` directory.
fn src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel)
}

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved.
fn src_file(rel: &str) -> String {
    let path = src_path(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Slice `src` from the first occurrence of `start_marker` up to (not including)
/// the next occurrence of `end_marker` that lies *after* the start marker itself;
/// to end-of-input if the end marker never re-appears. Panics with a re-anchoring
/// hint if the start marker is gone.
///
/// The end-marker search begins PAST the start marker's own bytes so a method
/// region can be anchored `("fn on_window_close(", "fn ")` — i.e. start at this
/// `fn` and end at the *next* `fn` — without the slice collapsing to empty
/// because `end_marker` ("fn ") is itself a prefix of `start_marker`. Without
/// this, the SAVE-arm assertion would be RED for the WRONG reason (an empty
/// slice can never contain `Preferences::`, so it would stay RED even after the
/// production wiring lands, breaking AP#18 greenability).
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this Phase 6.1 B3 runtime source-presence witness pins was \
             renamed or moved. Re-anchor the witness to the new shape; do NOT \
             delete it."
        )
    });
    let body = &src[start + start_marker.len()..];
    match body.find(end_marker) {
        // `+ start_marker.len()` re-anchors the end offset back onto `body`'s
        // slice (which began past the start marker), so the returned region runs
        // from the start marker through to the byte before the next end marker.
        Some(end) => &src[start..start + start_marker.len() + end],
        None => &src[start..],
    }
}

// ─────────────────────────────────────────────────────────────────────────
// p61-10 (opt-in) — WidgetApp gains a window-geometry-persistence builder
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(p61-10, source-structural): `WidgetApp` must expose a public opt-in
// builder that enables window-geometry save/restore keyed by `app_id` (mirrors
// `with_menu_bar` / `with_per_window_body`). The whole hook is OFF unless the
// app opts in, so a default app keeps the current open-at-OS-default behavior.
#[test]
fn widget_app_exposes_window_geometry_persistence_builder() {
    let app_rs = strip_comment_lines(&src_file("app.rs"));
    // The opt-in contract belongs to the sole app-ID builder.
    let has_builder = app_rs.contains("pub fn with_app_id") && app_rs.contains("self.app_id =");
    assert!(
        has_builder,
        "CONTRACT (Phase 6.1 / p61-10): `WidgetApp` must expose a public opt-in \
         builder (e.g. `pub fn with_app_id(self, app_id: \
         &str) -> Self`) that enables the B3 window-geometry \
         save/restore hook keyed by `app_id`, mirroring the existing \
         `with_menu_bar` / `with_per_window_body` builders. The hook is OFF by \
         default (a window opens at the OS default frame unless the app opts \
         in). EXPECTED RED until p61-10 lands. (Comment lines are stripped; \
         only a real builder fn satisfies it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// p61-10 (restore) — the pre-creation hook reads Preferences + applies the frame
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(p61-10, source-structural): the RESTORE arm.
//
// RE-POINTED (api-deref-removal): this pinned the restore read inside
// `fn window_created(` — where the window already exists, so the read could only
// be discarded. Restore is automatic now and applied BEFORE native creation in
// `App::configure_window`. The contract is two-legged, as the SAVE arm's is:
// (a) `configure_window`'s region must restore a remembered window by delegating
// to `restored_window_config`, gated on `remember_frame`; AND (b) the restore
// helper chain must read the SERVICE-qualified `Preferences` (via
// `read_saved_frame`) and apply the frame onto the config (`config.position`).
// A stubbed helper fails leg (b); a hook that stopped delegating fails leg (a).
#[test]
fn configure_window_restores_saved_frame_from_preferences() {
    let app_rs = src_file("app.rs");
    let hook = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn configure_window(",
        "fn ",
    ));
    let delegates =
        hook.contains("self.restored_window_config(") && hook.contains("remember_frame");
    let helper = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn restored_window_config(",
        "fn ",
    ));
    let reader = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn read_saved_frame(",
        "fn ",
    ));
    let reads_prefs = reader.contains("platform_services::Preferences")
        || reader.contains("services::Preferences")
        || reader.contains(" Preferences::")
        || reader.contains("(Preferences::");
    let applies_geometry =
        helper.contains("self.read_saved_frame(") && helper.contains("config.position =");
    assert!(
        delegates && reads_prefs && applies_geometry,
        "CONTRACT (Phase 6.1 / p61-10, api-deref-removal): `App::configure_window` \
         (the platform's pre-creation hook) must restore a remembered window's \
         saved frame — delegating to `restored_window_config` gated on \
         `remember_frame` — which reads `openapp_platform_services::Preferences` \
         (`read_saved_frame`) and seeds the saved origin/size onto the config. \
         The runtime (`openapp-widget`, ABOVE both) reads services and applies via \
         the platform `WindowConfig`; NO `platform -> services` edge. found \
         hook-delegates={delegates}, found Preferences-read={reads_prefs}, \
         found geometry-apply={applies_geometry}. (Comments stripped.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// p61-10 (save) — on_window_close persists the live frame to Preferences
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED(p61-10, source-structural): the SAVE arm. `App::on_window_close`
// must, when persistence is enabled, read the live frame off the window and
// persist it to `Preferences` keyed by the window key, BEFORE the per-window
// runtime is dropped. Today `on_window_close` only drops the runtime + pending
// body; it never persists geometry.
//
// CARD AQ update: the SAVE body was FACTORED OUT of `on_window_close` into the
// shared helper `save_window_geometry` so the per-window close and the
// synchronous OS-terminate resolver share ONE implementation. So the contract is
// now two-legged and still band-aid immune: (a) `on_window_close`'s region must
// SAVE the frame — either a direct `Preferences` write or a delegation to
// `save_window_geometry`; AND (b) `save_window_geometry` must actually write
// `Preferences`. A band-aid that stubbed the helper out would fail leg (b).
#[test]
fn on_window_close_saves_frame_to_preferences() {
    let app_rs = src_file("app.rs");
    let block = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn on_window_close(",
        "fn ",
    ));
    let writes_prefs_directly = block.contains("platform_services::Preferences")
        || block.contains("services::Preferences")
        || block.contains(" Preferences::")
        || block.contains("(Preferences::");
    let delegates_to_save_helper = block.contains("save_window_geometry");
    assert!(
        writes_prefs_directly || delegates_to_save_helper,
        "CONTRACT (Phase 6.1 / p61-10, updated by CARD AQ): `App::on_window_close` \
         must (when persistence is enabled) persist the live window frame — \
         either a direct `openapp_platform_services::Preferences` write or a call \
         to the shared `save_window_geometry` helper — BEFORE the per-window \
         runtime is dropped (the SAVE half of B3). found direct-write=\
         {writes_prefs_directly}, found save-helper delegation=\
         {delegates_to_save_helper}. (Comments stripped.)"
    );

    // Leg (b): the shared helper the close arm delegates to must genuinely write
    // Preferences — so the delegation is not an empty stub.
    let helper = strip_comment_lines(slice_between(
        &app_rs,
        "app.rs",
        "fn save_window_geometry(",
        "\n    fn ",
    ));
    let helper_writes_prefs = helper.contains("platform_services::Preferences")
        || helper.contains("services::Preferences")
        || helper.contains(" Preferences::")
        || helper.contains("(Preferences::");
    assert!(
        helper_writes_prefs,
        "CONTRACT (CARD AQ): the shared `save_window_geometry` helper (which \
         on_window_close AND the OS-terminate resolver both call) must write the \
         frame to `openapp_platform_services::Preferences` — the actual SAVE. \
         (Comments stripped.)"
    );
}
