//! wf_disclosure_signal / coder-unit 4 "delete-hook" — the compile-level
//! ABSENCE + ATTRIBUTION witness plus the behavioral SUBSUMPTION witness for
//! the `__commit_disclosure_natural_body_height` de-dunder.
//!
//! # What this unit did
//!
//! The natural-body-height re-home used to travel through a `#[doc(hidden)]`
//! `__`-prefixed `Widget`-trait hook — `__commit_disclosure_natural_body_height`
//! — declared on the trait, blanket-forwarded through `impl Widget for
//! Box<dyn Widget>`, overridden by `DisclosureGroup`, and dispatched by the
//! runtime in a bare loop OUTSIDE the `layout::commit` span (so genuinely
//! untraced). Units 1–3 replaced it with an arena `Signal<f32>` registry, a
//! runtime publish inside the NEW traced `layout::commit_disclosure_natural_body_height`
//! event, and a subscribing `root_effect` on the group. Unit 4 DELETED the
//! hook end-to-end.
//!
//! # Why this test is band-aid-immune
//!
//! It pins BOTH halves of "the de-dunder is complete":
//!
//! 1. **Genuine deletion, not mere disuse** (`hook_is_deleted_from_source`):
//!    a source-presence assertion that no `fn __commit_disclosure_natural_body_height`
//!    definition survives anywhere in `openapp-widget/src` (the trait decl +
//!    the `Box<dyn Widget>` forward) or `openapp-widgets/src` (the override).
//!    A band-aid that merely stopped *calling* the hook — leaving the method
//!    on the trait — would leave the `fn` in the source and fail this arm.
//!    The assertion is scoped to real `fn` signatures (a leading `fn ` token),
//!    so the doc-comment cross-references that legitimately still name the
//!    method by string do NOT trip it.
//!
//! 2. **The effect-only path fully subsumes the hook**
//!    (`initially_expanded_group_shows_body_hook_free` +
//!    `traced_event_fires_and_is_change_guarded`): with the hook fully gone,
//!    (a) an initially-expanded group STILL shows its body (the ADR §(f) /
//!    Fix A freeze case: a mistimed wake once froze such a group at height 0
//!    so its body never painted — a frozen 0-height body damage-skips and
//!    emits NO `widget::paint` span, so a non-zero body-paint count is a real
//!    freeze detector); (b) the NEW traced `layout::commit_disclosure_natural_body_height`
//!    event actually fires (the traced replacement for the old untraced
//!    dispatch is live); and (c) a steady/no-change tick after the height has
//!    settled fires NO further such event (the >0.5px change guard that keeps
//!    goldens byte-exact is intact — the no-spurious-wake invariant).
//!
//! If a regression reverted unit 4's deletion, arm 1 goes RED. If a
//! regression broke the effect subscription / wake timing (re-freezing the
//! body) or lost the traced event, arm 2 goes RED. Neither arm is
//! tautological.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::{Path, PathBuf};

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{WidgetApp, WidgetArena};
use openapp_widgets::{column, text, DisclosureGroup};

// ─── Arm 1: compile-level ABSENCE + ATTRIBUTION witness ─────────────

/// The two crate `src` roots that used to hold a `fn
/// __commit_disclosure_natural_body_height` definition:
/// - `openapp-widget/src`: the trait decl + the `Box<dyn Widget>` forward.
/// - `openapp-widgets/src`: the `DisclosureGroup` override.
///
/// Resolved relative to THIS crate's manifest dir (`openapp-widgets`), so the
/// witness is location-independent of the worktree path.
fn src_roots() -> Vec<PathBuf> {
    // CARGO_MANIFEST_DIR = .../crates/openapp-widgets
    let widgets_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let crates_dir = widgets_manifest
        .parent()
        .expect("openapp-widgets manifest dir must have a parent (crates/)")
        .to_path_buf();
    vec![
        crates_dir.join("openapp-widget").join("src"),
        crates_dir.join("openapp-widgets").join("src"),
    ]
}

/// Recursively collect every `.rs` file under `dir`.
fn rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let entries = match std::fs::read_dir(&d) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
    out
}

/// A line contains a genuine `fn` DEFINITION or SIGNATURE for the named
/// method if, after trimming leading whitespace and any visibility/qualifier
/// tokens, it starts with `fn <name>` (the `(**self).<name>(...)` call in the
/// old Box-forward body is NOT a `fn` line, and the doc-comment references
/// begin with `///` or `//`, so neither trips this).
fn line_declares_fn(line: &str, name: &str) -> bool {
    let t = line.trim_start();
    // Strip qualifiers that can precede `fn` in a signature line.
    let mut rest = t;
    for kw in [
        "pub ",
        "pub(crate) ",
        "async ",
        "unsafe ",
        "const ",
        "default ",
    ] {
        if let Some(s) = rest.strip_prefix(kw) {
            rest = s.trim_start();
        }
    }
    rest.starts_with("fn ")
        && rest
            .strip_prefix("fn ")
            .map(|after| after.trim_start().starts_with(name))
            .unwrap_or(false)
}

#[test]
fn hook_is_deleted_from_source() {
    const HOOK: &str = "__commit_disclosure_natural_body_height";

    let mut offenders: Vec<String> = Vec::new();
    let mut scanned_files = 0usize;
    let mut saw_target_files = false;

    for root in src_roots() {
        for file in rs_files(&root) {
            scanned_files += 1;
            let contents = match std::fs::read_to_string(&file) {
                Ok(c) => c,
                Err(_) => continue,
            };
            // Sanity: prove we actually scanned the files that MUST have
            // changed (widget.rs + disclosure_group.rs) — otherwise a
            // path-resolution bug could make this arm vacuously green.
            let fname = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname == "widget.rs" || fname == "disclosure_group.rs" || fname == "runtime.rs" {
                saw_target_files = true;
            }
            for (i, line) in contents.lines().enumerate() {
                if line_declares_fn(line, HOOK) {
                    offenders.push(format!("{}:{}: {}", file.display(), i + 1, line.trim()));
                }
            }
        }
    }

    assert!(
        scanned_files > 0,
        "[unit4] src-presence witness scanned ZERO files — path resolution is \
         broken; the witness cannot be trusted. CARGO_MANIFEST_DIR={}",
        env!("CARGO_MANIFEST_DIR")
    );
    assert!(
        saw_target_files,
        "[unit4] src-presence witness never opened widget.rs / \
         disclosure_group.rs / runtime.rs — the scan roots are wrong, so the \
         absence assertion would be vacuous. Fix `src_roots()`."
    );
    assert!(
        offenders.is_empty(),
        "[unit4] the `{HOOK}` Widget-trait hook must be DELETED end-to-end \
         (trait decl + Box<dyn Widget> forward + DisclosureGroup override). \
         Found surviving `fn` definition(s):\n{}\n\
         The de-dunder is INCOMPLETE — a band-aid that merely stopped calling \
         the hook (leaving the method on the trait) is not acceptable; delete \
         the method itself.",
        offenders.join("\n")
    );
}

// ─── Arm 2: behavioral SUBSUMPTION witnesses ────────────────────────
//
// Shared helpers copied from the sibling seam test
// (`seam_disclosure_group_runtime_walk_paints_body.rs`) — the canonical
// P4.28 through-runtime shape. Kept local (not a shared module) per that
// test's rationale.

fn collect_id_to_type(arena: &WidgetArena, root: WidgetId) -> Vec<(WidgetId, &'static str)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if let Some(widget) = arena.get(id) {
            out.push((id, widget.type_name()));
            let mut children = Vec::new();
            widget.children(&mut children);
            stack.extend(children);
        }
    }
    out
}

fn find_widget_id_by_type(arena: &WidgetArena, root: WidgetId, target: &str) -> Option<WidgetId> {
    collect_id_to_type(arena, root)
        .into_iter()
        .find(|(_, name)| *name == target)
        .map(|(id, _)| id)
}

fn count_widget_paint_for_id(records: &[TraceRecord], target_id: WidgetId) -> usize {
    let target_raw = target_id.raw().get();
    records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
        .filter(|r| {
            r.fields.iter().any(|(k, v)| {
                k == "widget" && matches!(v, OwnedFieldValue::U64(n) if *n == target_raw)
            })
        })
        .count()
}

/// The initially-expanded group STILL shows its body with the hook fully
/// deleted — the effect-only path subsumes the old override. A frozen (ADR
/// §(f) / Fix A) body sits at height 0, damage-skips, and emits NO
/// `widget::paint` span; a non-zero count proves the group reached its real
/// expanded height and painted. This is unit 3's freeze witness re-run under
/// the unit-4 deletion (proving no path regression from removing the hook).
#[test]
fn initially_expanded_group_shows_body_hook_free() {
    common::on_main(|| {
        // Reduce-motion ON so the connected-path animation snaps to the
        // natural body height within the tight headless tick loop (mirrors the
        // sibling seam test's Fix-A rationale).
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let expanded = Signal::new(true);
        let app = WidgetApp::new_once(move || {
            let body = column().child(text("Filter A")).child(text("Filter B"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
            WidgetApp::root(dg)
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        let (root_id, body_id) = {
            let runtime = harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime must exist after WidgetApp::new");
            let root_id = runtime.root().expect("MAIN runtime root must be set");
            let arena = runtime.arena();
            let body_id = find_widget_id_by_type(&arena, root_id, "Column").expect(
                "Column body must be reachable from DisclosureGroup root via children() walk",
            );
            (root_id, body_id)
        };

        let test_sub = TestSubscriber::install();
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let records = test_sub.subscriber().records();
        let body_paint_count = count_widget_paint_for_id(&records, body_id);
        assert!(
            body_paint_count >= 1,
            "[unit4] with `__commit_disclosure_natural_body_height` DELETED, an \
             initially-expanded DisclosureGroup body (Column, id={}) must STILL \
             paint at least once via the runtime walk — got {body_paint_count}. \
             A 0 means the effect-only path did NOT reproduce the old override's \
             wake and the body froze at height 0 (ADR §(f) / Fix A regression: \
             the deletion broke the initially-expanded-shows-body contract).",
            body_id.raw().get()
        );

        // Sanity baseline: the root painted too.
        let root_paint = count_widget_paint_for_id(&records, root_id);
        assert!(
            root_paint >= 1,
            "[unit4] DisclosureGroup root (id={}) must paint at least once \
             (sanity baseline) — got {root_paint}.",
            root_id.raw().get()
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

/// The NEW traced `layout::commit_disclosure_natural_body_height` event
/// actually fires for an expanded group (the traced replacement for the old
/// untraced bare-loop dispatch is live), AND a steady/no-change tick after
/// the height has settled fires NO further such event (the >0.5px change
/// guard is intact — no spurious wake, goldens byte-exact).
#[test]
fn traced_event_fires_and_is_change_guarded() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let expanded = Signal::new(true);
        let app = WidgetApp::new_once(move || {
            let body = column().child(text("Row 1")).child(text("Row 2"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
            WidgetApp::root(dg)
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        const EV: &str = "layout::commit_disclosure_natural_body_height";

        // Phase A: drive frames until the natural body height lands. The
        // traced event must fire at least once (the height goes 0 -> content
        // sum, a genuine >0.5px change).
        let sub_a = TestSubscriber::install();
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let fired = sub_a.subscriber().count_events_named(EV);
        assert!(
            fired >= 1,
            "[unit4] the traced `{EV}` event must fire at least once as the \
             natural body height lands (0 -> content sum) — got {fired}. If 0, \
             the runtime's traced Signal-publish path is NOT live (the traced \
             replacement for the deleted untraced dispatch is missing)."
        );

        // Phase B: with a FRESH subscriber, tick a settled/steady group. The
        // height no longer changes, so the >0.5px change guard must suppress
        // any further `{EV}` event — the no-spurious-wake invariant that keeps
        // goldens byte-exact.
        let sub_b = TestSubscriber::install();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let steady = sub_b.subscriber().count_events_named(EV);
        assert_eq!(
            steady, 0,
            "[unit4] a steady/no-change pass must fire NO `{EV}` event (the \
             >0.5px change guard) — got {steady}. A spurious set on a settled \
             group would wake the effect and break the byte-exact-goldens \
             invariant."
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
