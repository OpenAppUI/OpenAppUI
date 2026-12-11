//! HARD-RED architecture-conformance guards for cross-shard findings owned by
//! `openapp-platform`. These tests COMPILE today and FAIL today; each greens
//! when the documented architecture behavior is implemented per
//! docs/ARCHITECTURE.md.
//!
//! Source-presence mechanism: the platform drag-event vocabulary
//! (`UiEvent::InternalDrag*` / `UiEvent::InternalDrop`) is defined-but-never-
//! emitted. There is no production emission site to call, so this guard reads
//! the owning source file and asserts that a *constructor* (emission) of the
//! event exists.
//!
//! DD-6 (§3.7) RE-TARGET (design_decisions #1/#2): the original guard scanned
//! `openapp-platform/src` for the constructor. But `openapp-platform` DEFINES
//! the `UiEvent::InternalDrag*` variants and only TRANSLATES OS/winit events —
//! it has no drag runtime, and `openapp-widget` depends on `openapp-platform`
//! (never the reverse; `openapp-widget/Cargo.toml`), so the platform crate
//! CANNOT construct/broadcast these events. The genuine emission site is
//! `openapp-widget/src/runtime.rs`'s live-drag MouseMove/MouseUp/FocusLost
//! arms. Implementing the correct wiring would leave a platform-scoped scan
//! RED forever. So this guard's `collect_rs` scan is re-scoped to the
//! openapp-widget runtime source (a filesystem read of a sibling crate — NOT a
//! code dependency, so the dep direction is unviolated). The FRESH behavioral
//! witness for this conformance lives in the correct crate:
//! `crates/openapp-widget/tests/conf_2/conf_s3_3_7_internal_drag_over_dispatched.rs`
//! (a spy widget's `Widget::handle` receives a real dispatched
//! `InternalDragOver` via an `Rc<Cell>`) — that is the band-aid-immune gate;
//! this re-targeted source-presence guard is the coverage-shaped companion.

use std::fs;
use std::path::PathBuf;

// SPEC-RED: UiEvent::InternalDrag* vocabulary must actually be EMITTED for routing — ARCH §3.7 (line 1060), §5.1 (line 2003)
//
// Finding cross:2 (status=contradicted): the `UiEvent::InternalDragStarted /
// InternalDragOver / InternalDragLeft / InternalDrop / InternalDragCancelled`
// variants are *defined* (openapp-platform `event.rs`) but the only mentions
// used to be no-op pattern arms in the widget crate's `classify` / trace-name
// helpers (`UiEvent::InternalDragOver { .. } => …`), i.e. they were never
// constructed/broadcast and never routed. ARCHITECTURE.md §3.7 "Runtime
// mechanics" states the runtime "broadcasts `UiEvent::InternalDragOver` events
// as the cursor moves" and the matching targets receive enter/leave/drop — so
// these variants MUST be emitted into the dispatch stream by the RUNTIME
// (openapp-widget), which is where the drag state machine lives.
//
// This guard asserts a real *constructor* of `UiEvent::InternalDragOver` (with
// field initializers, not the `{ .. }` destructure used by the dead classify
// arm) appears in the OWNING runtime source (`openapp-widget/src`). It FAILS
// while no emission site exists and GREENS when the runtime actually broadcasts
// the event (DD-6). AP#18: revert the runtime emission → the `{ pos`
// constructor substring vanishes → RE-REDs.
#[test]
fn internal_drag_over_is_actually_emitted_per_arch_3_7() {
    // DD-6 RE-TARGET: scan the openapp-widget runtime source (the genuine
    // emission site — the drag runtime lives there, not in openapp-platform).
    // A filesystem read of the sibling crate's `src`, resolved relative to THIS
    // crate's manifest dir (`crates/openapp-platform` → `crates/openapp-widget`).
    let src_dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/openapp-platform has a parent `crates/` dir")
        .join("openapp-widget")
        .join("src");
    assert!(
        src_dir.is_dir(),
        "DD-6 re-target expects the openapp-widget runtime source at {} — the \
         emission site the InternalDrag* constructors must appear in. If the \
         crate moved, update this guard's scan path.",
        src_dir.display()
    );
    let mut all = String::new();
    collect_rs(&src_dir.to_string_lossy(), &mut all);

    // A constructor begins `UiEvent::InternalDragOver {` and (unlike the dead
    // `{ .. }` classify arm) assigns the `pos` field.
    let emits_drag_over = all.contains("UiEvent::InternalDragOver { pos")
        || all.contains("UiEvent::InternalDragOver {\n");
    let emits_drag_started = all.contains("UiEvent::InternalDragStarted { source")
        || all.contains("UiEvent::InternalDragStarted {\n");

    assert!(
        emits_drag_over || emits_drag_started,
        "ARCH §3.7 requires the RUNTIME (openapp-widget) to broadcast \
         `UiEvent::InternalDragOver` (and emit `InternalDragStarted`) during an \
         internal drag. `openapp-platform/src` DEFINES these variants but cannot \
         emit them (it has no drag runtime, and the dep direction \
         openapp-widget→openapp-platform forbids the reverse). The genuine \
         emission site is openapp-widget/src/runtime.rs, but no `{{ pos` / \
         `{{ source` constructor was found there (only no-op `{{ .. }} => {{}}` \
         classify arms). The band-aid-immune behavioral gate for this is \
         crates/openapp-widget/tests/conf_2/conf_s3_3_7_internal_drag_over_dispatched.rs. \
         Scanned: {}",
        src_dir.display()
    );
}

/// Recursively concatenate all `.rs` files under `dir` into `out`.
fn collect_rs(dir: &str, out: &mut String) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => panic!("cannot read dir {dir}: {e}"),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path.to_string_lossy(), out);
        } else if path.extension().map(|e| e == "rs").unwrap_or(false) {
            if let Ok(s) = fs::read_to_string(&path) {
                out.push_str(&s);
                out.push('\n');
            }
        }
    }
}
