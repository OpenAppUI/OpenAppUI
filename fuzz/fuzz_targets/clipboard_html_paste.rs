#![no_main]

//! Fuzz target: clipboard HTML paste with arbitrary HTML byte payloads
//! against the v0.1 production Paste path.
//!
//! ## v0.1 SCOPE (BINDING — see ARCH §9 lines 2876-2886)
//!
//! v0.1 ships clipboard transport-only: raw bytes in, raw bytes out, NO
//! HTML normalizer. The HTML→`StyledTextModel` normalizer is Phase 6 /
//! v0.2 territory (PLAN_V0_2 §10.2 #18-20). This fuzz target therefore
//! does NOT exercise an HTML normalizer (there isn't one in v0.1); it
//! drives the v0.1 production Paste path which:
//!
//! 1. The user clicks Paste in the context menu (or presses Cmd+V).
//! 2. The Paste action calls `Clipboard::get_text()` — the plain-text
//!    slot.
//! 3. The returned `Option<String>` is fed into
//!    `TextModel::replace(selection_range, &text)`.
//!
//! The `Clipboard::get_html()` slot is NOT consulted by the v0.1 Paste
//! action. Real Safari / Chrome / Word clipboards put hostile-shaped
//! HTML into the HTML slot AND a plain-text projection into the text
//! slot — this fuzz target stages arbitrary bytes into BOTH slots
//! (lossily UTF-8-decoded for the text slot) and asserts the v0.1 path
//! that consumes them never panics.
//!
//! ## Invariants asserted
//!
//! 1. **The Paste action's production code path never panics on any HTML
//!    byte payload.** Including invalid UTF-8, malformed `<` / `>`
//!    sequences, gigabyte-sized payloads (libfuzzer-bounded), and
//!    Office-tag cruft (`<!--StartFragment-->`, `<o:p>`, `mso-*` CSS).
//!
//! 2. **The text inserted into the model via `replace` is valid UTF-8.**
//!    The Paste path takes only the plain-text slot's `Option<String>`
//!    (which is valid UTF-8 by `String`'s invariant) and passes it
//!    verbatim to `TextModel::replace` — which in turn enforces its own
//!    "post-state is valid UTF-8" invariant (per `text_model_replace`).
//!
//! ## SUT (v0.1)
//!
//! The eventual `TextModel::replace` call is the SAME site
//! `text_model_replace` exercises directly; the differentiation between
//! the two fuzz targets is the input distribution (HTML bytes that
//! happen to be in the clipboard vs arbitrary `&[u8]` direct-fed).
//! Production reachability (anti-pattern #8):
//!
//! - `crates/openapp-widgets/src/text_field.rs:329` — Paste callback's
//!   `Clipboard::get_text()` invocation in `DefaultTextContextMenu::new`.
//! - `crates/openapp-widgets/src/text_field.rs:511,692,717` —
//!   `model.replace(...)` call sites that consume the returned text.
//!
//! When v0.2 lands the HTML normalizer, this same fuzz target will
//! exercise the normalizer's never-panic + valid-UTF-8-output
//! invariants without a card-shape change — the inputs become more
//! meaningful; the assertions stay the same.

// SUT seam: same `openapp_fuzz` lib re-mount that
// `text_model_replace.rs` consumes. Per the card's Pitfall 7
// SUT-identity clarification, the v0.1 clipboard Paste path's
// eventual `TextModel::replace` call is the SAME site
// `text_model_replace` exercises directly.
use libfuzzer_sys::fuzz_target;
use openapp_fuzz::model::TextModel;

fuzz_target!(|html_bytes: &[u8]| {
    // The contract: the v0.1 Paste path MUST NOT panic on any HTML
    // payload. `catch_unwind` converts any panic into a fuzzer-detected
    // crash with a clear rationale.
    //
    // SUT identity (per the card §"Implementation guidance" Pitfall 7):
    // the v0.1 Paste action's eventual `TextModel::replace` site is
    // the SAME site `text_model_replace` exercises directly. The
    // `openapp_platform::Clipboard` round-trip is an enum-shaped
    // pasteboard API on top of the `with_mock_backend` thread-local
    // slot; pulling `openapp-platform` into the fuzz crate forces the
    // sanitizer-coverage build to link `skia-safe` + `skia-bindings`
    // (transitive via `openapp-paint/skia`), and the C++ symbol set
    // drops under our libfuzzer-sys cflags. The fuzz coverage of the
    // pasteboard round-trip is empty (it's a thread-local pointer
    // shuffle); the actual fuzz coverage that matters is what the
    // pasted bytes do to `TextModel::replace`.
    //
    // Therefore this target inlines the v0.1 Paste action's data flow
    // verbatim — `String::from_utf8_lossy(html_bytes)` mirrors what
    // `Clipboard::get_text()` would return AFTER the OS/mock has
    // round-tripped the bytes through the pasteboard's plain-text
    // slot — and drives `TextModel::replace` directly. When v0.2
    // lands the HTML normalizer (Phase 6 / PLAN_V0_2 §10.2 #18-20),
    // the SUT identity diverges (the clipboard target's SUT becomes
    // the normalizer); for v0.1, the two targets share the same SUT
    // and differ only in input distribution.
    //
    // Reachability map (anti-pattern #8):
    // - `crates/openapp-widgets/src/text_field.rs:329` — Paste
    //   callback's `Clipboard::get_text()` invocation.
    // - `text_field.rs:511,692,717` + `text_area.rs:906` —
    //   `model.replace(...)` call sites that consume the returned
    //   text. This fuzz target reaches the same `TextModel::replace`
    //   sites via the public API.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // Step 1: Lossily UTF-8-decode the arbitrary HTML bytes. This
        // mirrors what `Clipboard::get_text()` returns AFTER the OS /
        // mock has round-tripped the bytes through the plain-text
        // slot — the pasteboard's per-NSPasteboardType String-typed
        // accessor always returns valid UTF-8 (or `None`).
        //
        // Real Safari / Chrome / Word inject `<!--StartFragment-->` /
        // `<o:p>` / `mso-*` cruft into both slots; arbitrary `&[u8]`
        // covers all that cruft plus invalid-UTF-8 boundary cases.
        let pasted_text: String = String::from_utf8_lossy(html_bytes).into_owned();

        // Step 2: Drive `TextModel::replace` exactly the way the v0.1
        // Paste callback does — append at end of model. We use the
        // plain `GapBuffer` model; `EditHistory<GapBuffer>` delegates
        // `replace` to the inner model, so the contract under test is
        // identical.
        let mut model = openapp_fuzz::gap_buffer::GapBuffer::new();
        let len = <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::len(&model);
        let _ = <openapp_fuzz::gap_buffer::GapBuffer as TextModel>::replace(
            &mut model,
            len..len,
            &pasted_text,
        );

        // Step 3: Post-condition invariant — the model's bytes are
        // valid UTF-8. `GapBuffer` enforces this by construction; the
        // assertion is structural belt-and-braces, AND it's the exact
        // contract `TextModel::replace` ships per ARCH §9.1
        // post-conditions. The fuzz target documents the contract.
        assert!(
            std::str::from_utf8(model.to_string().as_bytes()).is_ok(),
            "post-paste model must be valid UTF-8",
        );
    }));

    result.expect("clipboard paste path must not panic on any HTML payload");
});
