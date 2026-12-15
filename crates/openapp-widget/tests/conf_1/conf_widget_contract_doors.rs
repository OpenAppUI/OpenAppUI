//! **Source-presence contract of the runtime, focus, arena and Widget doors.**
//!
//! Each test reads the crate's own source and pins one shape claim:
//!
//! - live widget ids are minted from ONE process counter, so the arena keeps
//!   no per-arena `next_id` field;
//! - the interception rustdoc names only the public doors;
//! - the four insert-time capability probes say they are read once;
//! - `WidgetArena::remove` (one node, none of the runtime state around it) is
//!   not public outside the test-support door;
//! - every prepared-geometry read speaks the one loud-in-debug voice (no
//!   release panic through `.expect(UNPREPARED_GEOMETRY_MSG)`);
//! - `Widget::handle` documents that a pointer leaving a widget is its hover
//!   pseudo-state clearing, not an event;
//! - the size-door text in the shadow tree carries no internal vocabulary;
//! - widget-facing rustdoc links no `Runtime::` door an app cannot call;
//! - an app focus refusal is loud (trace + debug stderr), not a `log::warn!`;
//! - the three app-facing doors exist: `EventCtx::push_self_interceptor`,
//!   `EventCtx::window_handle`, `Accessible::publish_id`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

fn src(rel: &str) -> String {
    let path = format!("{}/src/{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The body of the first item that starts with `header` (brace-matched).
fn item_body<'a>(source: &'a str, header: &str) -> &'a str {
    let start = source
        .find(header)
        .unwrap_or_else(|| panic!("`{header}` not found"));
    let open = start + source[start..].find('{').expect("item has a body");
    let mut depth = 0usize;
    for (offset, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[start..open + offset + 1];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced body for `{header}`");
}

/// The rustdoc and the `#[..]` attribute lines directly above the item at
/// `needle`, read through the one lexer (the needle is found in the code
/// view, so a mention in a comment or a literal is passed over).
fn doc_above(source: &str, needle: &str) -> String {
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let at = lexed
        .code()
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found"));
    let code_lines: Vec<&str> = lexed.code()[..at].lines().collect();
    let original_lines: Vec<&str> = source[..at].lines().collect();
    let mut attrs: Vec<&str> = code_lines
        .iter()
        .zip(&original_lines)
        .rev()
        .take_while(|(code, _)| {
            let t = code.trim();
            t.is_empty() || t.starts_with("#[")
        })
        .filter(|(code, _)| code.trim_start().starts_with("#["))
        .map(|(_, original)| original.trim())
        .collect();
    attrs.reverse();
    let mut doc: Vec<String> = lexed
        .doc_before(at)
        .iter()
        .map(|comment| comment.text.trim().to_owned())
        .collect();
    doc.extend(attrs.into_iter().map(str::to_owned));
    doc.join("\n")
}

/// Every outer rustdoc comment of `source`: (1-based line, its prose).
fn doc_lines(source: &str) -> Vec<(usize, String)> {
    xtask::walk::lex(source)
        .expect("source-presence input must lex")
        .comments()
        .filter(|comment| comment.kind == xtask::walk::CommentKind::OuterDoc)
        .map(|comment| (comment.line, comment.text.to_owned()))
        .collect()
}

#[test]
fn live_widget_ids_come_from_one_process_counter_not_a_per_arena_field() {
    let arena = src("arena.rs");
    let body = item_body(&arena, "pub struct WidgetArena {");
    assert!(
        !body.contains("    next_id: NonZeroU64"),
        "`WidgetArena` still carries a per-arena `next_id` counter: every window numbers its \
         widgets from 1, so an id taken from one window names an unrelated widget in another"
    );
}

#[test]
fn interception_rustdoc_names_only_public_doors() {
    let source = src("interception.rs");
    let bad: Vec<_> = doc_lines(&source)
        .into_iter()
        .filter(|(_, l)| l.contains("Runtime::"))
        .collect();
    assert!(
        bad.is_empty(),
        "interception.rs rustdoc names a `Runtime::` door an app cannot call \
         (name `EventCtx::push_interceptor` / `EventCtx::pop_interceptor`): {bad:?}"
    );
}

#[test]
fn insert_time_capability_probes_say_they_are_read_once() {
    let widget = src("widget.rs");
    let trait_body = item_body(&widget, "pub trait Widget: Renderable + std::any::Any {");
    for probe in [
        "fn ax_decl(&self)",
        "fn mapping(&self)",
        "fn as_modal_control(&self)",
        "fn as_grid_edit_control(&self)",
    ] {
        let doc = doc_above(trait_body, probe);
        assert!(
            doc.contains("read once when the widget is inserted"),
            "`Widget::{probe}` rustdoc must say the answer is read once when the widget is \
             inserted and must not change for its lifetime; doc was:\n{doc}"
        );
    }
}

#[test]
fn arena_remove_is_not_a_public_door() {
    let arena = src("arena.rs");
    let doc = doc_above(&arena, "pub fn remove(&mut self, id: WidgetId)");
    assert!(
        doc.contains("#[cfg(any(test, feature = \"__test-support\"))]")
            && doc.contains("#[doc(hidden)]"),
        "`WidgetArena::remove` removes ONE node and none of the runtime state around it; \
         it must not be on the public surface (test-support only). Attributes were:\n{doc}"
    );
}

#[test]
fn prepared_geometry_reads_have_one_voice() {
    let geometry = src("geometry.rs");
    let hits: Vec<_> = geometry
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(".expect(UNPREPARED_GEOMETRY_MSG)"))
        .map(|(n, l)| (n + 1, l.trim()))
        .collect();
    assert!(
        hits.is_empty(),
        "a prepared-geometry read panics in release while its twin degrades: {hits:?}"
    );
}

#[test]
fn widget_handle_documents_the_pointer_leave_signal() {
    let widget = src("widget.rs");
    let trait_body = item_body(&widget, "pub trait Widget: Renderable + std::any::Any {");
    let doc = doc_above(trait_body, "    fn handle(");
    assert!(
        doc.contains("PseudoStateRead::hovered"),
        "`Widget::handle` must say that a widget learns the pointer left it through its \
         hover pseudo-state (`PseudoStateRead::hovered`), not through an event; doc was:\n{doc}"
    );
}

#[test]
fn shadow_size_door_text_carries_no_internal_vocabulary() {
    let shadow = src("shadow.rs");
    let hits: Vec<_> = shadow
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("U5-") || l.contains("Heat ") || l.contains("heat 3"))
        .map(|(n, l)| (n + 1, l.trim()))
        .collect();
    assert!(
        hits.is_empty(),
        "shadow.rs names internal campaign vocabulary beside the size-door panic: {hits:?}"
    );
    // Recurrence guard: no such token inside a string literal.
    for (n, line) in shadow.lines().enumerate() {
        if let Some(q) = line.find('"') {
            let lit = &line[q..];
            assert!(
                !lit.contains("U5-") && !lit.to_lowercase().contains("heat "),
                "shadow.rs:{}: a string literal carries internal vocabulary: {}",
                n + 1,
                line.trim()
            );
        }
    }
}

#[test]
fn widget_facing_rustdoc_links_no_runtime_door() {
    let mut bad = Vec::new();
    for file in ["widget.rs", "event.rs", "mount.rs"] {
        let source = src(file);
        for (n, line) in doc_lines(&source) {
            for token in [
                "crate::Runtime::",
                "ime_text_model_for",
                "EditorMount::ime",
                "register_caret_view",
            ] {
                if line.contains(token) {
                    bad.push(format!("{file}:{n}: {}", line.trim()));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "public rustdoc names doors an app cannot call:\n{}",
        bad.join("\n")
    );
}

#[test]
fn app_focus_refusal_is_loud() {
    let runtime = src("runtime.rs");
    let drain = item_body(
        &runtime,
        "pub(crate) fn drain_app_focus_requests(&mut self)",
    );
    assert!(
        !drain.contains("log::warn!"),
        "a refused FocusRequester request reaches only a `log` backend"
    );
    assert!(
        drain.contains("refuse_app_focus("),
        "the refusal goes through the one loud helper `refuse_app_focus`"
    );
    let helper = item_body(&runtime, "fn refuse_app_focus(");
    assert!(
        helper.contains("openapp_trace::event!") && helper.contains("eprintln!"),
        "`refuse_app_focus` writes a trace event always and stderr in debug builds"
    );
}

#[test]
fn app_facing_doors_exist() {
    let event = src("event.rs");
    assert!(
        event.contains("pub fn push_self_interceptor("),
        "a widget cannot register ITSELF as an interceptor: `EventCtx::push_self_interceptor` \
         is missing"
    );
    assert!(
        event.contains("pub fn window_handle(&self)"),
        "a widget app cannot reach its main window's `WindowHandle`: \
         `EventCtx::window_handle` is missing"
    );
    let accessible = src("accessible.rs");
    assert!(
        accessible.contains("fn publish_id("),
        "app code has no id source for a FocusRequester target: `Accessible::publish_id` \
         is missing"
    );
}
