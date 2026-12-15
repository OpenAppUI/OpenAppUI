//! Capstone end-to-end **stateful / model-based fuzz** of the whole IME
//! text-input pipeline.
//!
//! Card `F-e2e-ime-stateful-fuzz-capstone`. This is the invariant net the
//! IME-hardening campaign is FOR: it drives RANDOM `UiEvent` sequences
//! ({`ImeComposition`, `ImeCommit`, `TextInput`, `FocusLost`}) crossed with an
//! adversarial-Unicode corpus (astral emoji / surrogate-pair codepoints, ZWJ
//! emoji families, regional-indicator flag pairs, combining marks, CJK, RTL,
//! empty strings) through the PRODUCTION dispatcher
//! ([`openapp_widget::Runtime::dispatch_event`], entered via
//! [`HeadlessHarness::dispatch_event`] → `WidgetApp::on_event`) against a
//! mounted, click-focused, registered-model [`text_field`].
//!
//! # Observables asserted after EVERY event (band-aid-immune — no source
//! strings; only model bytes, the `ImeStateMachine` state, the widget caret
//! signal, and the `on_change` fire log)
//!
//! * **I1 — model valid UTF-8.** `handle.text().with(str::to_owned)` is valid UTF-8 and every
//!   read-back slice lands on a codepoint boundary (a mid-codepoint splice
//!   anywhere in the pipeline panics or corrupts here).
//! * **I2 — caret on a char boundary, ≤ len, byte↔USV round-trips.** The
//!   widget caret's USV position maps to a byte offset that is a UTF-8 char
//!   boundary, is `≤ text.len()`, and round-trips back to the same USV.
//! * **I3 — `ImeStateMachine` valid.** `Idle`, or `Composing { preedit,
//!   (c0,c1) }` with `c0 ≤ c1 ≤ preedit.len()`, both endpoints on char
//!   boundaries, `preedit` non-empty and `≤ MAX_IME_COMPOSITION_BYTES`.
//! * **I4 — composition terminates.** After a `Commit` and after a
//!   `FocusLost`, the machine is `Idle`.
//! * **I5 — length bounded.** `text.len() ≤ pre_len + MAX_IME_COMPOSITION_BYTES`
//!   across any single event (a hostile IME cannot drive unbounded growth).
//! * **I6 — `on_change` fires iff a commit changed the committed text.**
//!   Around an `ImeCommit`, `on_change` fires exactly when `handle.text().with(str::to_owned)`
//!   differs from the last-notified value; when it fires, the notified value
//!   equals the current model text. Reverting the commit→publish hook
//!   (`Widget::ime_commit_notify`) makes a changed commit silent → RED.
//!
//! Run density: prefix `PROPTEST_CASES=2048` (the repo default is 32, for the
//! fast inner loop — see `.cargo/config.toml`). The config here is
//! `ProptestConfig::default()` so the env var scales the trial count.
//!
//! In addition to the property, a handful of pinned `#[test]` cases drive
//! specific adversarial sessions end-to-end with EXACT expected observables —
//! the canonical regression witnesses (astral-emoji compose→commit, ZWJ
//! family single-notification, focus-loss composition cancel, over-cap
//! preedit truncation across layers).

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::ime::MAX_IME_COMPOSITION_BYTES;
use openapp_platform::{ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_field, TextFieldHandle};
use proptest::prelude::*;

// ── singleton main-thread worker (openapp-signals is main-thread-pinned) ────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 80.0,
};

// ── adversarial-Unicode corpus (historical IME bug triggers) ────────────────
//
// Index 0 is the empty string (drives the empty-preedit "candidates cleared"
// and empty-commit "no-op" arms). The rest span every multi-byte class named
// in the card AC.
const CORPUS: &[&str] = &[
    "",                                                             // 0: empty
    "a",                                                            // 1: ASCII 1-byte
    "ab",                                                           // 2: ASCII multi
    "\u{3042}",                                                     // 3: あ  CJK hiragana, 3 bytes
    "\u{65e5}\u{672c}\u{8a9e}",                                     // 4: 日本語 CJK, 3×3 bytes
    "e\u{301}",                                                     // 5: e + combining acute = é
    "a\u{030a}\u{0301}\u{0323}",                                    // 6: stacked combining marks
    "\u{1f389}", // 7: 🎉 astral, 4 bytes (surrogate pair in UTF-16)
    "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}", // 8: 👨‍👩‍👧‍👦 ZWJ family
    "\u{1f1ef}\u{1f1f5}", // 9: 🇯🇵 regional-indicator flag pair
    "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}", // 10: 🏳️‍🌈 ZWJ + VS16
    "\u{0645}\u{0631}\u{062d}\u{0628}\u{0627}", // 11: مرحبا Arabic RTL
    "\u{05e9}\u{05dc}\u{05d5}\u{05dd}", // 12: שלום Hebrew RTL
    "a\u{3042}\u{1f389}b", // 13: mixed ASCII + CJK + astral
];

// ── generated op alphabet ───────────────────────────────────────────────────

#[derive(Clone, Debug)]
enum Op {
    /// `UiEvent::ImeComposition { preedit: CORPUS[frag], cursor }`.
    Preedit {
        frag: usize,
        cursor: Option<(usize, usize)>,
    },
    /// `UiEvent::ImeCommit { text: CORPUS[frag] }`.
    Commit { frag: usize },
    /// `UiEvent::TextInput { text: CORPUS[frag] }` (raw keystroke path).
    TextInput { frag: usize },
    /// `UiEvent::FocusLost` — cancels any in-flight composition (widget
    /// focus survives a window blur, so later ops still reach the model).
    FocusLost,
}

fn frag_idx() -> impl Strategy<Value = usize> {
    0..CORPUS.len()
}

fn cursor_strategy() -> impl Strategy<Value = Option<(usize, usize)>> {
    prop_oneof![
        1 => Just(None),
        // Raw byte offsets in 0..30 — covers mid-codepoint, on-boundary, and
        // over-range values for every corpus fragment (longest is 25 bytes).
        4 => (0usize..30, 0usize..30).prop_map(|(a, b)| Some((a, b))),
    ]
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        5 => (frag_idx(), cursor_strategy()).prop_map(|(frag, cursor)| Op::Preedit { frag, cursor }),
        4 => frag_idx().prop_map(|frag| Op::Commit { frag }),
        2 => frag_idx().prop_map(|frag| Op::TextInput { frag }),
        1 => Just(Op::FocusLost),
    ]
}

fn ops_strategy() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(op_strategy(), 1..=14)
}

// ── invariant helpers (pure) ────────────────────────────────────────────────

/// Byte offset of the `usv`-th Unicode scalar value in `s`, or `None` when
/// `usv` exceeds the scalar count. The returned offset is always a char
/// boundary by construction.
fn usv_to_byte(s: &str, usv: usize) -> Option<usize> {
    let mut count = 0usize;
    for (b, _) in s.char_indices() {
        if count == usv {
            return Some(b);
        }
        count += 1;
    }
    if usv == count {
        Some(s.len())
    } else {
        None
    }
}

/// Scalar-value count at byte offset `b` (`b` must be a char boundary), or
/// `None` if `b` is not a boundary / out of range. Inverse of [`usv_to_byte`].
fn byte_to_usv(s: &str, b: usize) -> Option<usize> {
    if b > s.len() || !s.is_char_boundary(b) {
        return None;
    }
    Some(s[..b].chars().count())
}

fn field_rect(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Option<Rect> {
    h.widget_bounds(id)
}

fn ime_state(h: &HeadlessHarness<WidgetApp>) -> ImeState {
    h.app().runtime(WindowId::MAIN).unwrap().ime_state()
}

/// Assert the always-hold invariants against the current pipeline state.
/// `pre_len` is the model byte length observed just before the event that led
/// here. Returns `Err(msg)` on the first violation.
fn check_core_invariants(
    h: &HeadlessHarness<WidgetApp>,
    handle: &TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    pre_len: usize,
    ctx: &str,
) -> Result<(), String> {
    let text = handle.text().with(str::to_owned);

    // I1 — model valid UTF-8 (String is UTF-8 by type; assert explicitly so a
    // future byte-level model swap keeps the guard, and confirm len is a
    // boundary).
    if std::str::from_utf8(text.as_bytes()).is_err() {
        return Err(format!("{ctx}: model is not valid UTF-8"));
    }
    if !text.is_char_boundary(text.len()) {
        return Err(format!("{ctx}: model len not a char boundary"));
    }

    // I5 — single-event growth bound.
    if text.len() > pre_len + MAX_IME_COMPOSITION_BYTES {
        return Err(format!(
            "{ctx}: model grew by more than the IME cap: {} > {} + {}",
            text.len(),
            pre_len,
            MAX_IME_COMPOSITION_BYTES
        ));
    }

    // I2 — caret on a char boundary, in-bounds, byte↔USV round-trips.
    if let Some(caret) = handle.caret() {
        let usv = caret.position_value().0;
        let scalar_count = text.chars().count();
        if usv > scalar_count {
            return Err(format!(
                "{ctx}: caret USV {usv} > scalar count {scalar_count} (text {text:?})"
            ));
        }
        let byte = match usv_to_byte(&text, usv) {
            Some(b) => b,
            None => {
                return Err(format!(
                    "{ctx}: caret USV {usv} maps to no byte in {text:?}"
                ))
            }
        };
        if byte > text.len() {
            return Err(format!("{ctx}: caret byte {byte} > len {}", text.len()));
        }
        if !text.is_char_boundary(byte) {
            return Err(format!(
                "{ctx}: caret byte {byte} not on a char boundary in {text:?}"
            ));
        }
        if byte_to_usv(&text, byte) != Some(usv) {
            return Err(format!(
                "{ctx}: caret byte↔USV round-trip failed (usv {usv}, byte {byte}, text {text:?})"
            ));
        }
    }

    // I3 — ImeStateMachine valid.
    match ime_state(h) {
        ImeState::Idle => {}
        ImeState::Composing {
            preedit_text,
            cursor_range: (c0, c1),
        } => {
            if preedit_text.is_empty() {
                return Err(format!("{ctx}: Composing with an empty preedit"));
            }
            if preedit_text.len() > MAX_IME_COMPOSITION_BYTES {
                return Err(format!("{ctx}: Composing preedit exceeds the cap"));
            }
            if !(c0 <= c1 && c1 <= preedit_text.len()) {
                return Err(format!(
                    "{ctx}: composing cursor ({c0},{c1}) out of order/range for {preedit_text:?}"
                ));
            }
            if !preedit_text.is_char_boundary(c0) || !preedit_text.is_char_boundary(c1) {
                return Err(format!(
                    "{ctx}: composing cursor ({c0},{c1}) not on char boundaries in {preedit_text:?}"
                ));
            }
        }
    }

    Ok(())
}

/// Mount a fresh click-focused registered-model `TextField`, drive `ops`
/// through the production dispatcher, and assert the invariants after every
/// event. Returns `Err(msg)` on the first invariant violation. Runs entirely
/// on the signals main thread.
fn drive_and_check(ops: Vec<Op>) -> Result<(), String> {
    openapp_text::install_default_text_model_registry_factory();

    // on_change fire log — every fire pushes the notified value.

    // Isolate each case from the `String` reference-model's *documented*
    // pointer-keyed composition sidecar (`string_model.rs` — the "pointer-reuse
    // caveat"). All cases share ONE worker thread, so a freed model buffer's
    // heap pointer can be reused by a later case and inherit the prior case's
    // stale composition marker — an ALLOCATOR-REUSE confound, not an IME defect.
    // Reserve enough capacity that the fuzz content (< 1 KiB) never reallocates
    // the inner buffer, and LEAK one handle clone so that buffer is never freed
    // → its pointer is never reused → every case sees a genuinely fresh sidecar.
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        String::with_capacity(2048),
    )));
    let handle = builder.handle();
    // Owner ruling #1: the committed-text notification IS the `text_signal()`
    // write — observe it with the house effect spy (one entry per tick in
    // which the text changed).
    let (changes, _watch) = openapp_widgets_testkit::watch_changes(&openapp_signals::derived({
        let text = handle.text_signal();
        move || text.get().with(str::to_owned)
    }));
    std::mem::forget(handle.clone());
    let field = builder.build();
    let body = || WidgetApp::root(field);
    let app = WidgetApp::new_once(body);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let field_id = handle
        .widget_id()
        .ok_or_else(|| "field never minted a WidgetId".to_string())?;
    let rect = field_rect(&h, field_id).ok_or_else(|| "field never laid out".to_string())?;
    let centroid = openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    );

    // Click to focus (production focus path).
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: centroid,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: centroid,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick();

    check_core_invariants(&h, &handle, 0, "after focus")?;

    for (i, op) in ops.iter().enumerate() {
        let pre_len = handle.text().with(str::to_owned).len();
        match op {
            Op::Preedit { frag, cursor } => {
                let _ = h.dispatch_event(&UiEvent::ImeComposition {
                    preedit: CORPUS[*frag].to_string(),
                    cursor: *cursor,
                });
                h.tick();
                check_core_invariants(&h, &handle, pre_len, &format!("step {i} Preedit"))?;
            }
            Op::TextInput { frag } => {
                // Protocol fidelity: while a composition is active the OS IME
                // OWNS the keyboard — a raw `TextInput` (committed keystroke)
                // never interleaves mid-composition in production. Swallow it
                // (exactly as the IME would) so the generated sequences stay
                // reachable; arbitrary interleaving of the IME-protocol events
                // (Preedit/Commit/FocusLost) is still fully exercised.
                if matches!(ime_state(&h), ImeState::Composing { .. }) {
                    continue;
                }
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: CORPUS[*frag].to_string(),
                    }
                    .build(),
                );
                h.tick();
                check_core_invariants(&h, &handle, pre_len, &format!("step {i} TextInput"))?;
            }
            Op::FocusLost => {
                let _ = h.dispatch_event(&UiEvent::FocusLost);
                h.tick();
                check_core_invariants(&h, &handle, pre_len, &format!("step {i} FocusLost"))?;
                // I4 — focus loss terminates composition.
                if !matches!(ime_state(&h), ImeState::Idle) {
                    return Err(format!("step {i} FocusLost: ime not Idle after focus loss"));
                }
            }
            Op::Commit { frag } => {
                let notified_before = changes.borrow().last().cloned().unwrap_or_default();
                let count_before = changes.borrow().len();

                let _ = h.dispatch_event(&UiEvent::ImeCommit {
                    text: CORPUS[*frag].to_string(),
                });
                h.tick();
                check_core_invariants(&h, &handle, pre_len, &format!("step {i} Commit"))?;

                // I4 — commit terminates composition.
                if !matches!(ime_state(&h), ImeState::Idle) {
                    return Err(format!("step {i} Commit: ime not Idle after commit"));
                }

                // I6 — on_change fires iff the committed text changed.
                let text_after = handle.text().with(str::to_owned);
                let count_after = changes.borrow().len();
                let fired = count_after > count_before;
                let changed = text_after != notified_before;
                if fired != changed {
                    return Err(format!(
                        "step {i} Commit: on_change fired={fired} but committed-text-changed={changed} \
                         (before {notified_before:?}, after {text_after:?})"
                    ));
                }
                if fired {
                    let last = changes.borrow().last().cloned().unwrap_or_default();
                    if last != text_after {
                        return Err(format!(
                            "step {i} Commit: on_change value {last:?} != model text {text_after:?}"
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

proptest! {
    // ProptestConfig::default() honors PROPTEST_CASES (repo default 32; the
    // hardening fuzz run prefixes PROPTEST_CASES=2048).
    #![proptest_config(ProptestConfig::default())]

    /// **`e2e_ime_pipeline_invariants`** — all end-to-end IME pipeline
    /// invariants hold after EVERY event, for random `UiEvent` sequences
    /// crossed with the adversarial-Unicode corpus.
    #[test]
    fn e2e_ime_pipeline_invariants(ops in ops_strategy()) {
        let result = on_main(move || drive_and_check(ops));
        prop_assert!(result.is_ok(), "{}", result.err().unwrap());
    }
}

// ── pinned adversarial regression witnesses (exact observables) ─────────────

/// Astral emoji (surrogate-pair codepoint) composed with a MID-CODEPOINT raw
/// cursor, then committed. The pipeline must snap the cursor, land the commit
/// exactly, leave the caret at USV 1 (one scalar), return to `Idle`, and fire
/// `on_change` exactly once.
#[test]
fn pin_astral_emoji_compose_commit_lands_and_caret_valid() {
    let outcome = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let (changes, _watch) =
            openapp_widgets_testkit::watch_changes(&openapp_signals::derived({
                let text = handle.text_signal();
                move || text.get().with(str::to_owned)
            }));
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let id = handle.widget_id().unwrap();
        let r = field_rect(&h, id).unwrap();
        let p = openapp_geo::space::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();

        // "🎉" is 4 bytes; a raw cursor of (1,1) is INSIDE the codepoint.
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{1f389}".to_string(),
            cursor: Some((1, 1)),
        });
        h.tick();
        let composing_ok = matches!(ime_state(&h), ImeState::Composing { .. });
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "\u{1f389}".to_string(),
        });
        h.tick();

        let text = handle.text().with(str::to_owned);
        let caret_usv = handle.caret().unwrap().position_value().0;
        let idle = matches!(ime_state(&h), ImeState::Idle);
        let fire_count = changes.borrow().len();
        (composing_ok, text, caret_usv, idle, fire_count)
    });

    let (composing_ok, text, caret_usv, idle, fire_count) = outcome;
    assert!(
        composing_ok,
        "preedit of an astral emoji must enter Composing"
    );
    assert_eq!(
        text, "\u{1f389}",
        "committed model must be exactly the emoji"
    );
    assert_eq!(
        caret_usv, 1,
        "caret sits after the single astral scalar (USV 1)"
    );
    assert!(idle, "commit returns the state machine to Idle");
    assert_eq!(fire_count, 1, "exactly one on_change for the single commit");
}

/// A ZWJ emoji family committed in one shot lands verbatim, fires `on_change`
/// exactly once (not once per joined codepoint), and parks the caret after the
/// whole grapheme (7 scalars: 4 emoji + 3 ZWJ).
#[test]
fn pin_zwj_family_commit_single_notification() {
    const FAMILY: &str = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466}";
    let outcome = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let (changes, _watch) =
            openapp_widgets_testkit::watch_changes(&openapp_signals::derived({
                let text = handle.text_signal();
                move || text.get().with(str::to_owned)
            }));
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = handle.widget_id().unwrap();
        let r = field_rect(&h, id).unwrap();
        let p = openapp_geo::space::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();

        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: FAMILY.to_string(),
            cursor: None,
        });
        h.tick();
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: FAMILY.to_string(),
        });
        h.tick();
        let fires = changes.borrow().len();
        (
            handle.text().with(str::to_owned),
            handle.caret().unwrap().position_value().0,
            fires,
        )
    });
    let (text, caret_usv, fires) = outcome;
    assert_eq!(text, FAMILY, "ZWJ family commits verbatim");
    assert_eq!(
        caret_usv,
        FAMILY.chars().count(),
        "caret after the whole family ({} scalars)",
        FAMILY.chars().count()
    );
    assert_eq!(
        fires, 1,
        "one commit → one on_change (not one per joined codepoint)"
    );
}

/// Window focus loss mid-composition COMMITS the marked preedit (the same
/// outcome as an intra-window focus move) and resets the state machine to
/// `Idle`, WITHOUT dropping widget focus — a subsequent commit still lands
/// after it.
#[test]
fn pin_focus_lost_commits_composition_then_still_editable() {
    let outcome = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = handle.widget_id().unwrap();
        let r = field_rect(&h, id).unwrap();
        let p = openapp_geo::space::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();

        // Compose "にほ" (marked in the model), then window-blur.
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{306b}\u{307b}".to_string(),
            cursor: Some((6, 6)),
        });
        h.tick();
        let composing_text = handle.text().with(str::to_owned);
        let _ = h.dispatch_event(&UiEvent::FocusLost);
        h.tick();
        let after_blur_text = handle.text().with(str::to_owned);
        let idle = matches!(ime_state(&h), ImeState::Idle);

        // The platform still delivers the ended composition's trailing commit;
        // the machine answers it as superseded, so the text cannot land twice.
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "\u{306b}\u{307b}".to_string(),
        });
        h.tick();
        // Widget focus survives a window blur → a fresh commit still lands.
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "X".to_string(),
        });
        h.tick();
        (
            composing_text,
            after_blur_text,
            idle,
            handle.text().with(str::to_owned),
        )
    });
    let (composing_text, after_blur_text, idle, final_text) = outcome;
    assert_eq!(
        composing_text, "\u{306b}\u{307b}",
        "preedit is marked into the model during composition"
    );
    assert_eq!(
        after_blur_text, "\u{306b}\u{307b}",
        "window focus loss COMMITS the marked preedit"
    );
    assert!(idle, "focus loss resets the state machine to Idle");
    assert_eq!(
        final_text, "\u{306b}\u{307b}X",
        "widget focus survives window blur → commit still lands after the committed preedit"
    );
}

/// **NEW-BUG regression witness (surfaced by this capstone fuzz).** An empty
/// `UiEvent::ImeCommit` delivered WHILE a composition is marked in the model
/// must CANCEL the composition (revert the marked preedit) — the OS sends an
/// empty commit to abort a composition "with nothing to insert" (see
/// `ImeStateMachine::on_commit` docs), the documented "cancels composition"
/// semantics, matching the empty-preedit cancel path.
///
/// Pre-fix, `dispatch_ime_commit` did NOTHING on the empty-commit `NoChange`
/// transition: `on_commit("")` moved the state machine to `Idle` but the
/// model's marked preedit was left DANGLING (composition_range still set).
/// That desync (machine Idle, model still marked) let the NEXT composition
/// clobber the leftover preedit — a real user-observable data loss.
///
/// Band-aid-immune: asserts the EXACT model bytes (revert to pre-composition
/// content), that the dangling marker is gone (a follow-on composition targets
/// the caret, NOT the stale marker), and that the machine is `Idle`.
#[test]
fn pin_empty_commit_while_composing_cancels_composition() {
    let outcome = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = handle.widget_id().unwrap();
        let r = field_rect(&h, id).unwrap();
        let p = openapp_geo::space::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick();

        // Caret to end (byte 2) so the composition marks AT the end.
        handle
            .caret()
            .unwrap()
            .set_position(openapp_text::CaretPos(2));
        h.tick();

        // Compose "X" → model shows "hiX" with "X" marked (2..3).
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "X".to_string(),
            cursor: Some((1, 1)),
        });
        h.tick();
        let composing_text = handle.text().with(str::to_owned);

        // Empty commit WHILE composing — the OS aborts the composition.
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: String::new(),
        });
        h.tick();
        let after_empty_commit = handle.text().with(str::to_owned);
        let idle = matches!(ime_state(&h), ImeState::Idle);

        // Follow-on composition must NOT clobber the (already-reverted) text:
        // it targets the live caret, not a stale marker.
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "Y".to_string(),
            cursor: Some((1, 1)),
        });
        h.tick();
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "Y".to_string(),
        });
        h.tick();
        let after_followon = handle.text().with(str::to_owned);

        (composing_text, after_empty_commit, idle, after_followon)
    });
    let (composing_text, after_empty_commit, idle, after_followon) = outcome;
    assert_eq!(
        composing_text, "hiX",
        "precondition: the preedit is marked into the model during composition"
    );
    assert_eq!(
        after_empty_commit, "hi",
        "an empty commit WHILE composing must CANCEL (revert) the marked preedit, \
         not leave it dangling. Pre-fix the model stayed \"hiX\" with a stale marker."
    );
    assert!(idle, "the state machine is Idle after the empty commit");
    assert_eq!(
        after_followon, "hiY",
        "the follow-on composition lands at the caret (\"hiY\"); a stale marker \
         from the empty commit would have clobbered the leftover \"X\" instead"
    );
}
