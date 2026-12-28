//! The DevTools hotkey toggles the window, and a refused hotkey request is
//! loud.
//!
//! The per-frame hotkey poll closes an open DevTools window and opens a closed
//! one (pinned through the runtime by
//! `seam_devtools_window_close_reopen_toggle::hotkey_toggles_devtools_window_closed_then_open_again`).
//! Only a programmatic second `open_devtools_window` call is idempotent. The
//! open path's comment must say that, not that the hotkey "does not toggle it
//! closed".
//!
//! A refused hotkey request (no subject, a subject mismatch, no install) is
//! reported by the per-frame poll. `log::warn!` alone is silent without a log
//! backend, so the refusal arm also writes one stderr line in debug builds.

#![forbid(unsafe_code)]

fn window_rs() -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/window.rs"),
    )
    .expect("read src/inner/window.rs")
}

/// The body of `fn <name>(` up to the next top-level `fn ` item.
fn fn_body<'a>(source: &'a str, header: &str) -> &'a str {
    let start = source
        .find(header)
        .unwrap_or_else(|| panic!("{header} present in window.rs"));
    let rest = &source[start..];
    let tail = &rest[header.len()..];
    let end = ["\nfn ", "\npub fn ", "\n#[cfg"]
        .iter()
        .filter_map(|next| tail.find(next))
        .min()
        .map_or(rest.len(), |i| i + header.len());
    &rest[..end]
}

/// The prose of every comment in `text`, joined so a phrase wrapped across
/// comment lines reads as one line (the lexer finds the comments).
fn flatten_comments(text: &str) -> String {
    openapp_test_source::walk::lex(text)
        .expect("the fn body lexes")
        .comments()
        .map(|comment| comment.text.trim().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn open_path_comment_describes_the_hotkey_as_a_toggle() {
    let source = window_rs();
    let open = flatten_comments(fn_body(&source, "pub fn open_devtools_window("));
    for stale in [
        "does not toggle it closed",
        "becomes a no-op once DevTools is open",
    ] {
        assert!(
            !open.contains(stale),
            "open_devtools_window still says the hotkey never closes DevTools ({stale:?}); \
             the per-frame poll toggles the window, only a programmatic reopen is idempotent"
        );
    }
    assert!(
        open.contains("poll_hotkey_request"),
        "open_devtools_window's idempotency comment must point at the hotkey toggle \
         (`poll_hotkey_request`)"
    );
}

#[test]
fn refused_hotkey_request_writes_a_debug_stderr_line() {
    let source = window_rs();
    let poll = fn_body(&source, "fn devtools_per_frame_poll(");
    let arm = poll
        .split("if let Err(error) = poll_hotkey_request()")
        .nth(1)
        .expect("the refusal arm of devtools_per_frame_poll");
    assert!(
        arm.contains("log::warn!"),
        "the refusal still reaches the log channel"
    );
    assert!(
        arm.contains("#[cfg(debug_assertions)]") && arm.contains("eprintln!"),
        "a refused DevTools hotkey request is only `log::warn!`ed: silent without a log \
         backend. Write one stderr line in debug builds next to it."
    );
}
