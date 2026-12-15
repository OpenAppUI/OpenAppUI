//! **Hook-removal certificate — `Widget::__register_children` → `register_children`.**
//!
//! Option B of the reactive-swap fix: the codebase's HOOK-REMOVAL PASS applied
//! to the last big holdout, `Widget::__register_children` — the widest, because
//! EVERY container widget overrides it. This file is the AP#15 SOURCE-PRESENCE
//! certificate that the transformation is COMPLETE + CORRECT, mirroring the
//! sibling first-class methods already migrated (`register_text_model`,
//! `widget_id_sink`, `register_drop_targets`, `register_drag_sources`,
//! `forget_child`, `register_findable`, `measure_context`,
//! `as_file_drop_target`).
//!
//! ## What "done" means (the five mechanical edits the maker performs)
//!
//! 1. RENAME `fn __register_children` → `fn register_children` EVERYWHERE — the
//!    trait DEFAULT def (`widget.rs`), all ~27 production container overrides,
//!    all ~89 test/example/__test-support overrides, and every
//!    `.__register_children(` / `::__register_children(` call site.
//! 2. On the trait def: DROP `#[doc(hidden)]` + rewrite the `# Hidden` section
//!    into a `# First-class (hook-removal)` section (mirrors `forget_child`).
//! 3. REMOVE the `impl Widget for Box<dyn Widget>` forwarder body and replace it
//!    with a first-class comment (mirrors the `forget_child` /
//!    `register_text_model` comments already in that block).
//! 4. At the DRIVER call site `arena.rs` (`child.__register_children(self)`),
//!    dispatch on the INNER `&mut dyn Widget` (`(*child)`/`&mut *child`) wrapped
//!    in a `widget::register_children` trace span — EXACTLY mirroring the
//!    `register_text_model` block at `arena.rs:1100-1105`.
//! 5. Update the sketch-audit detector `xtask/src/audit_sketches.rs` (and its
//!    unit test) from `"fn __register_children("` → `"fn register_children("`.
//!
//! ## THE #1 CORRECTNESS LANDMINE this certificate guards
//!
//! The trait method has a NO-OP DEFAULT impl, and `impl Widget for
//! Box<dyn Widget>` STILL exists (for the other methods). Once the explicit
//! forwarder is removed, a BARE `boxed.register_children(arena)` binds to that
//! blanket impl's DEFAULT no-op and NEVER reaches the concrete container →
//! children silently un-registered. EVERY call site holding a `Box<dyn Widget>`
//! (or `&mut Box<dyn Widget>`) MUST deref to `&mut dyn Widget` FIRST. The
//! behavioral arm below proves the driver still registers a container's inline
//! children through the renamed first-class path (a band-aid-immune behavioral
//! oracle: a no-op-default mis-bind would leave `children()` EMPTY).
//!
//! ## AP#18 revert-replay
//!
//! - Revert edit (1) → `register_children` is not a trait member → the whole
//!   workspace fails to compile (a rename is workspace-wide ATOMIC).
//! - Revert edit (3) WITHOUT edit (4) (forwarder removed, driver still bare) →
//!   the driver binds the no-op default → `register_children_drains_inline_children`
//!   sees an EMPTY `children()` → RED.
//! - Revert edit (4)'s deref (`(*child)` → `child`) with the forwarder gone →
//!   same EMPTY-children RED.
//!
//! Do NOT weaken, ignore, invert, or delete any assertion to pass. RED at HEAD
//! (the token is still `__register_children`); GREEN only after the maker lands
//! the complete rename + deref + forwarder-removal + doc rewrite.
//!
//! NOTE: authored RED, un-`#[ignore]`d, by the planning investigator. The maker
//! greens it by performing the transformation; the verifier confirms it was RED
//! at HEAD for the right reason.

#![forbid(unsafe_code)]

use openapp_widget::WidgetId;

// ── on_main single-worker serializer (task_7cb0d392 main-thread-affinity flake
//    guard — the main-thread-pinned signals runtime is never touched on a fresh
//    cargo OS thread). VERBATIM idiom from `seam_extension_widget_contract.rs`
//    (`'static` closures, no `unsafe`). ───────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Source-reading helpers (the established source-presence idiom —
//    `behav_p5_3_list_view.rs:502-545`). ───────────────────────────────────────
fn read_widget_crate_src(rel: &str) -> String {
    let abs = format!(
        "{}/{}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget"),
        rel
    );
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|_| panic!("RED (setup): {abs} must exist — re-anchor this certificate."))
}

/// Strip `/* … */` block comments and `// …` line comments so the certificate
/// asserts on REAL CODE, never on prose that mentions the old token.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ───────────────────────────────────────────────────────────────────────────
// CERT-1 — the trait def is RENAMED + de-doc-hidden (the workspace-atomic root).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn cert_1_trait_def_renamed_and_first_class() {
    let raw = read_widget_crate_src("src/widget.rs");
    let code = normalize_ws(&strip_comments(&raw));

    // The renamed first-class signature exists (comment-stripped: this is the
    // real `fn`, not the `# First-class` doc prose).
    assert!(
        code.contains("fn register_children(&mut self, arena: &mut WidgetArena)"),
        "CERT-1: widget.rs must declare the renamed first-class \
         `fn register_children(&mut self, arena: &mut WidgetArena)` trait method \
         (was `__register_children`, widget.rs:214)."
    );

    // The OLD token is fully gone from REAL CODE (prose in the `# First-class`
    // section may historically reference it, but strip_comments removes prose).
    assert!(
        !code.contains("__register_children"),
        "CERT-1: no `__register_children` token may remain in widget.rs CODE \
         (trait def + Box-forwarder both migrated). Found a residual occurrence."
    );

    // The Box-forwarder body is GONE: there must be no
    // `(**self).register_children(arena)` forward in `impl Widget for
    // Box<dyn Widget>` — the method is read first-class on the inner widget.
    assert!(
        !code.contains("(**self).register_children(arena)"),
        "CERT-1: the `impl Widget for Box<dyn Widget>` forwarder for \
         `register_children` must be REMOVED (replaced by a first-class comment), \
         mirroring `forget_child` / `register_text_model`. A residual forward was \
         found."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// CERT-2 — the DRIVER dispatches via deref under a `widget::register_children`
//          trace span (the landmine: a bare boxed call binds the no-op default).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn cert_2_driver_dispatches_via_deref_under_span() {
    let raw = read_widget_crate_src("src/arena.rs");
    let code = normalize_ws(&strip_comments(&raw));

    // The driver no longer calls the old token at all.
    assert!(
        !code.contains("__register_children"),
        "CERT-2: arena.rs must contain no `__register_children` CODE token — the \
         driver at arena.rs:1077 is renamed + re-dispatched."
    );

    // The driver wraps the read in the `widget::register_children` span, exactly
    // as `register_text_model` does (arena.rs:1100-1105).
    assert!(
        code.contains("\"widget::register_children\""),
        "CERT-2: the insert_dyn driver must enter a `widget::register_children` \
         trace span around the first-class read, mirroring the \
         `widget::register_text_model` block (arena.rs:1100)."
    );

    // The read dispatches on the INNER `&mut dyn Widget` (`(*child)` or
    // `&mut *child`), NOT on the bare `Box` — the deref is the landmine guard.
    let derefs = code.contains("(*child).register_children(")
        || code.contains("(&mut *child).register_children(")
        || code.contains("child_dyn.register_children(");
    assert!(
        derefs,
        "CERT-2: the driver MUST deref the `Box<dyn Widget>` to `&mut dyn Widget` \
         before calling `register_children` — a bare `child.register_children(self)` \
         binds the `impl Widget for Box<dyn Widget>` no-op DEFAULT and silently \
         un-registers children. Mirror `(*child).register_text_model(...)`."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// CERT-3 — BEHAVIORAL: the renamed first-class path still drains a container's
//          inline children into the arena (band-aid-immune; a no-op mis-bind
//          would leave `children()` EMPTY). Uses the in-crate __test-support
//          `BadContainer`, which holds an inline-boxed child and drains it in
//          its `register_children` override via `arena.insert_dyn`.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn cert_3_register_children_drains_inline_children_through_driver() {
    use openapp_platform::WindowId;
    use openapp_widget::test_support::BadContainer;
    use openapp_widget::Runtime;
    use std::num::NonZeroU64;

    let child_count = on_main(|| {
        // `BadContainer::new(text("victim"))` is the proven construction idiom
        // (`seam_extension_widget_contract.rs:295`,
        // `seam_lay_out_children_pre_measure.rs:354`). `openapp-widgets` is a
        // dev-dependency of `openapp-widget` (Cargo.toml:245, with __test-support).
        let body = BadContainer::new(openapp_widgets::text("victim"));
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(4242).unwrap()));
        // insert_dyn runs the renamed first-class driver, which must deref the
        // `Box<dyn Widget>` and reach `BadContainer::register_children`, draining
        // its inline child into the arena.
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
        runtime.set_root(root_id);

        let mut out: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root must be arena-resident")
            .children(&mut out);
        out.len()
    });

    assert_eq!(
        child_count, 1,
        "CERT-3 (behavioral landmine oracle): the renamed first-class \
         `register_children` driver MUST drain `BadContainer`'s inline child into \
         the arena — `children()` returns exactly 1 id. An EMPTY result means the \
         driver bound the `Box<dyn Widget>` no-op DEFAULT instead of dereffing to \
         the concrete container (the #1 hook-removal landmine)."
    );
}
