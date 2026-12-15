//! SHIPPED-CONFORMANCE anti-drift guards for ARCHITECTURE.md §5.4 / §5.5
//! event-dispatch features.
//!
//! These guards were originally authored HARD-RED, pinning §5.4 / §5.5
//! behaviors documented-but-then-absent. Both findings have since SHIPPED:
//!   * §5.4 cursor-icon resolution — on `MouseMove` the runtime walks the
//!     hit-test path calling each widget's `cursor_icon(local_pos)`, keeps the
//!     innermost `Some(icon)`, and pushes it to the platform via
//!     `WindowHandle::set_cursor_icon` (runtime.rs, P1.12).
//!   * §5.5 interception — `dispatch::dispatch` consults the per-window
//!     `InterceptionStack` (`entries_top_first()`) before the three-phase walk
//!     and routes a matching event to the registered interceptor widget
//!     (P4.11.13b).
//!
//! Per the AP#15 flip-on-ship discipline each guard is GREEN now and goes RED
//! if the shipped wiring is removed/renamed/decoupled. They are
//! source-structural tripwires that COMPLEMENT — never replace — the BEHAVIORAL
//! seam witnesses that drive these paths end-to-end
//! (`seam_gate_2_interception_stack_consulted.rs` proves the §5.5 ordering;
//! `seam_no_focus_keydown_is_dropped.rs` + the runtime cursor-walk cover the
//! §5 behaviors).
//!
//! NON-VACUITY: every assertion runs against `production_code()` — the owning
//! source with its trailing `#[cfg(test)]` module dropped AND all line/trailing
//! `//` comments stripped — and matches a SPECIFIC code anchor, never a
//! substring that a comment, a `set_cursor_icon` call, or a fn parameter could
//! satisfy. (An earlier rewrite of the field guard was a false-GREEN precisely
//! because `contains("widget: WidgetId")` matched the `push` parameter and
//! `contains("entry.widget")` matched an explanatory comment; both are fixed
//! here.) Each guard REDs when its production anchor is renamed/removed.

use std::fs;

/// Read a source file relative to this crate's manifest dir.
fn read_src(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

/// Strip line comments and the trailing test module, while retaining cfg(test)
/// imports above real production items. This is a source-shape tripwire; the
/// real dispatch seam tests remain the behavioral precedence proof.
fn production_text(raw: &str) -> String {
    let lexed = xtask::walk::lex(raw).expect("source-presence input must lex");
    let decommented = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let lines: Vec<_> = decommented.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if *line == "#[cfg(test)]"
            && lines[index + 1..]
                .iter()
                .find(|line| !line.trim().is_empty())
                .is_some_and(|next| next.starts_with("mod "))
        {
            return lines[..index].join("\n");
        }
    }
    decommented
}
fn production_code(relative: &str) -> String {
    production_text(&read_src(relative))
}

// These exact owner/function boundaries intentionally fail if the mechanism
// moves; a neighboring helper or test tail must not satisfy the live route pin.
fn function_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("fn {name}(");
    let (_, tail) = source.split_once(needle.as_str())?;
    let end = tail.find("\n}")?;
    Some(&tail[..end])
}
fn compact(source: &str) -> String {
    source.chars().filter(|c| !c.is_whitespace()).collect()
}
fn dispatch_consult_precedes_walk(source: &str) -> bool {
    let Some(wrapper) = function_body(source, "dispatch") else {
        return false;
    };
    if !compact(wrapper).contains("dispatch_with_consumer(arena,bounds,target_path,event,ctx).0") {
        return false;
    }
    let Some(body) = function_body(source, "dispatch_with_consumer") else {
        return false;
    };
    let body = compact(body);
    let empty = "returnmatchconsult_interceptors(&recipients,event,ctx){";
    let ordinary =
        "ifletSome((handle_span,claimed_by))=consult_interceptors(&recipients,event,ctx){";
    let Some(empty_at) = body.find(empty) else {
        return false;
    };
    let Some(ordinary_at) = body.find(ordinary) else {
        return false;
    };
    let Some(phase_at) = [
        body.find("invoke_capture(&recipients,"),
        body.find("invoke_handle(&recipients,"),
    ]
    .into_iter()
    .flatten()
    .min() else {
        return false;
    };
    empty_at < ordinary_at && ordinary_at < phase_at
}
fn registered_identity_reaches_handle(source: &str) -> bool {
    let Some(body) = function_body(source, "consult_interceptors") else {
        return false;
    };
    let body = compact(body);
    let collection = "letintercept_targets:Vec<WidgetId>=ctx.interception.entries_top_first().filter(|entry|entry.matches(event)).map(|entry|entry.widget).collect();";
    body.contains(collection)
        && body.contains("forwidget_idinintercept_targets{")
        && body.contains("invoke_handle(recipients,widget_id,event,ctx,\"intercept\")")
        && body.contains("ifres==EventResult::Handled{returnSome((handle_span,widget_id));}")
}

// Cursor application belongs to the focused per-window presentation module.
#[test]
fn runtime_pushes_resolved_cursor_to_platform_set_cursor_icon() {
    let presentation = production_code("src/runtime/pointer.rs");
    assert!(presentation.contains("self.set_cursor_icon(icon)"));
    assert!(
        presentation.contains("if self.window_sink().cursor_icon(icon)"),
        "the presentation owner must apply its converged answer through the native sink"
    );
}

// The prepared hit walk delegates node precedence to the shared declaration reader.
#[test]
fn runtime_production_code_walks_cursor_icon_on_hit_test_path() {
    let presentation = production_code("src/runtime/pointer.rs");
    let cursor = production_code("src/cursor.rs");
    assert!(presentation.contains("hit_test_mapped("));
    assert!(presentation.contains("crate::cursor::resolve_node_cursor(widget, local)"));
    assert!(
        cursor.contains("widget.cursor_icon(local_pos)"),
        "the shared reader must fall through to the widget's intrinsic cursor"
    );
}

// Named production owners pin both branches before the first ordinary phase.
#[test]
fn dispatch_consults_interception_stack_before_three_phase_walk() {
    let dispatch = production_code("src/dispatch.rs");
    assert!(dispatch_consult_precedes_walk(&dispatch),
        "ARCH §5.5 REGRESSED: live dispatch must consult interceptors on the empty path and before its three-phase walk");
    assert!(
        registered_identity_reaches_handle(&dispatch),
        "ARCH §5.5 REGRESSED: the consulted stack must feed ordinary widget dispatch"
    );
}

#[test]
fn interceptor_entry_widget_field_is_read_not_dead() {
    let interception = production_code("src/interception.rs");
    let entry = interception
        .split_once("pub(crate) struct Entry {")
        .and_then(|(_, tail)| tail.split_once("\n}"))
        .map(|(fields, _)| fields)
        .expect("the real interceptor Entry declaration exists");
    assert!(
        compact(entry).contains("pub(crate)widget:WidgetId"),
        "ARCH §5.5 REGRESSED: Entry must declare the registered widget identity"
    );
    assert!(registered_identity_reaches_handle(&production_code("src/dispatch.rs")),
        "ARCH §5.5 REGRESSED: matched Entry.widget values must reach invoke_handle and the handled consumer identity");
}

#[test]
fn source_reader_retains_test_only_imports_but_rejects_test_tail_and_comment_spoofs() {
    let actual = read_src("src/dispatch.rs");
    assert!(actual.contains("#[cfg(test)]\nuse crate::interception::EventFilter;"));
    let kept = production_text(&actual);
    assert!(dispatch_consult_precedes_walk(&kept));
    assert!(registered_identity_reaches_handle(&kept));
    let test_only = format!("#[cfg(test)]\nmod tests {{\n{actual}\n}}");
    let comments_only = actual
        .lines()
        .map(|line| format!("// {line}\n"))
        .collect::<String>();
    for source in [&test_only, &comments_only] {
        let production = production_text(source);
        assert!(!dispatch_consult_precedes_walk(&production));
        assert!(!registered_identity_reaches_handle(&production));
    }
}

#[test]
fn dispatch_source_pins_reject_disconnected_or_retargeted_interception() {
    let actual = production_code("src/dispatch.rs");
    for (old, new, identity) in [
        ("dispatch_with_consumer(arena, bounds, target_path, event, ctx).0", "EventResult::Ignored", false),
        ("return match consult_interceptors(&recipients, event, ctx)", "return match None", false),
        ("if let Some((handle_span, claimed_by)) = consult_interceptors(&recipients, event, ctx)", "if let Some((handle_span, claimed_by)) = None", false),
        (".map(|entry| entry.widget)", ".map(|entry| unrelated_widget)", true),
        ("invoke_handle(recipients, widget_id, event, ctx, \"intercept\")", "invoke_handle(recipients, unrelated_widget, event, ctx, \"intercept\")", true),
        ("return Some((handle_span, widget_id));", "return Some((handle_span, unrelated_widget));", true),
    ] {
        let changed = actual.replace(old, new);
        assert_ne!(changed, actual, "negative control must alter the actual owner: {old}");
        assert!(if identity { !registered_identity_reaches_handle(&changed) }
            else { !dispatch_consult_precedes_walk(&changed) }, "disconnected route escaped: {old}");
    }
    // Same consult text cannot satisfy the ordering pin after a phase dispatch.
    let needle =
        "if let Some((handle_span, claimed_by)) = consult_interceptors(&recipients, event, ctx)";
    let earlier_phase =
        format!("invoke_handle(&recipients, *target_id, event, ctx, \"target\");\n{needle}");
    let changed = actual.replacen(needle, &earlier_phase, 1);
    assert_ne!(changed, actual);
    assert!(!dispatch_consult_precedes_walk(&changed));
}
