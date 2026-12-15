//! **Hook-removal TRACE-SPAN certificate — `widget::register_children`.**
//!
//! Every first-class insert-time read in `WidgetArena::insert_dyn` is wrapped in
//! a `widget::<name>` trace span so the read stays visible to the openapp-trace
//! event log (the whole point of "hook removal": the runtime reads the method
//! DIRECTLY, under a span, instead of forwarding it silently through
//! `impl Widget for Box<dyn Widget>`). The siblings already do this:
//! `widget::register_text_model` (arena.rs:1100), `widget::bind_widget_id`
//! (arena.rs:1154), `widget::register_drop_targets` (arena.rs:1188),
//! `widget::register_drag_sources`, `widget::forget_child` (in
//! `WidgetArena::remove`). `register_children` is the last holdout and MUST join
//! the same vocabulary.
//!
//! ## Why source-presence (not a live subscriber capture)
//!
//! There is NO existing behavioral witness in the workspace that installs a
//! trace subscriber and asserts a `widget::register_text_model` (or any sibling
//! insert-time) span is emitted — the established idiom for pinning these spans
//! is source-presence on the `span_enter!("widget::<name>", …)` literal in
//! `arena.rs` (the span machinery itself is unit-tested in openapp-trace; the
//! per-call-site wiring is pinned by reading the driver source). This file
//! follows that idiom. A live-subscriber variant (install `TestSubscriber` via
//! `openapp_trace::set_subscriber`, mount a container, assert a
//! `Trace::SpanEnter { name: "widget::register_children", .. }` is recorded) is
//! FEASIBLE and noted as an optional execution-time upgrade, but is NOT required
//! and is deliberately omitted here to avoid the process-global-subscriber +
//! main-thread-affinity flake (`set_subscriber` is global state) for a fact the
//! source literal already pins deterministically.
//!
//! ## RED-now / GREEN-on-fix
//!
//! RED at HEAD: arena.rs:1077 calls `child.__register_children(self)` BARE — no
//! span, old token. GREEN once the maker repoints the driver to
//! `(*child).register_children(self)` wrapped in a `widget::register_children`
//! span, EXACTLY mirroring the `register_text_model` block at arena.rs:1100-1105.
//!
//! DO NOT WEAKEN: do not `#[ignore]`, invert, or relax the span-name match. The
//! span name `widget::register_children` is the load-bearing vocabulary token
//! that DevTools / the event log key on; a different name silently breaks the
//! trace surface.

#![forbid(unsafe_code)]

fn read_arena_src() -> String {
    let abs = format!("{}/src/arena.rs", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|_| panic!("RED (setup): {abs} must exist — re-anchor this certificate."))
}

/// Strip block + line comments so the assertion reads REAL CODE, not the
/// explanatory prose that surrounds the `register_text_model` template block.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ───────────────────────────────────────────────────────────────────────────
// SPAN-1 — the driver enters a `widget::register_children` span around the
//          first-class read (joins the sibling span vocabulary).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn driver_enters_widget_register_children_span() {
    let code = strip_comments(&read_arena_src());
    assert!(
        code.contains("\"widget::register_children\""),
        "spec_red: the insert_dyn driver must wrap the first-class \
         register_children read in an `openapp_trace::span_enter!(\
         \"widget::register_children\", …)` span, mirroring the \
         `widget::register_text_model` block at arena.rs:1100-1105. The span name \
         is the DevTools/event-log vocabulary token."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// SPAN-2 — the wrapped read DEREFS the `Box<dyn Widget>` to the inner
//          `&mut dyn Widget` (`(*child).register_children(self)`), NOT a bare
//          `child.register_children(self)`. This is the landmine-at-the-driver
//          guard: once the Box forwarder is removed, a bare call binds the
//          blanket impl's no-op DEFAULT and silently un-registers children. The
//          deref-call shape is the precise analog of the template
//          `(*child).register_text_model(&mut *self.text_registry)` at
//          arena.rs:1104, and is ABSENT at HEAD (where the driver still calls the
//          dunder bare), so this is RED-now and pins the register_children path
//          specifically (not the pre-existing register_text_model deref above it).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn driver_derefs_box_for_register_children_read() {
    let code = strip_comments(&read_arena_src());
    let normalized: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
    let derefs = normalized.contains("(*child).register_children(")
        || normalized.contains("(&mut *child).register_children(");
    assert!(
        derefs,
        "spec_red: the insert_dyn driver MUST deref the `Box<dyn Widget>` to \
         `&mut dyn Widget` before the first-class register_children read \
         (`(*child).register_children(self)`), exactly as \
         `(*child).register_text_model(&mut *self.text_registry)` does at \
         arena.rs:1104. A bare `child.register_children(self)` binds the \
         `impl Widget for Box<dyn Widget>` no-op DEFAULT once the forwarder is \
         gone, silently un-registering every container's children."
    );
}
