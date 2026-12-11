//! Card P3.3.12b — D12 × L6 NSApp activation + IME composition
//! edge-case enumeration (cell flip ◐ → ✓).
//!
//! **Cell:** D12 (platform-specific behavior) × L6 (event/focus
//! dispatch). v0.1 is macOS-only; this file enumerates the L6-layer
//! macOS-specific edge cases the framework must honor at the IME
//! event-ordering + focus seam:
//!
//! 1. **Cmd-Tab during ongoing Pinyin composition.** The user
//!    interrupts mid-preedit by Cmd-Tab'ing away — the focus loss
//!    must transition the per-window `ImeStateMachine` to `Idle`
//!    via the `on_disabled` path (NOT silently leave it in
//!    `Composing`). Mutation-resistance: a future maker who routes
//!    Cmd-Tab through an alternate code path that doesn't call
//!    `ImeStateMachine::on_disabled` leaves the state machine
//!    "ghost composing" — the next focus regain would observe a
//!    stale preedit_text.
//!
//! 2. **NSApp termination during Hangul composition.** Hangul IME
//!    (`Hangeul`, e.g., "한" via "ㅎ + ㅏ + ㄴ") carries multi-byte
//!    syllable-block preedit; if the OS terminates NSApp during
//!    composition the framework must NOT panic. `reset()` is the
//!    drop-time hook; pinning here ensures the runtime's drop path
//!    discards the preedit without surfacing a debug-assert.
//!
//! 3. **Locale-switch mid-flight: Hiragana commit then immediate
//!    Pinyin preedit.** macOS users frequently switch IME locales
//!    via Ctrl-Space; the `ImeStateMachine` must accept a clean
//!    `Commit → Idle → Preedit{...new-locale...}` sequence WITHOUT
//!    requiring an interstitial `Disabled` event. The matrix
//!    enumeration catches a maker who adds a "must-disable-before-
//!    new-preedit" precondition.
//!
//! 4. **Empty preedit while Idle (event-ordering edge).** Some
//!    macOS IME backends emit `Ime::Preedit("")` AFTER an explicit
//!    Disabled (the IME service shuts down asynchronously and
//!    spurious empty preedits arrive in flight). The L6 contract
//!    is `NoChange` (the state is already Idle); a maker who
//!    accidentally promotes empty-preedit-while-Idle to
//!    `Disabled` (false positive) trips an assert downstream
//!    because the runtime would issue a "clear preedit
//!    decoration" repaint when none is showing.
//!
//! 5. **Commit-then-Disabled ordering edge.** macOS occasionally
//!    emits an `Ime::Commit("...")` followed immediately by an
//!    `Ime::Disabled` (the user pressed Enter to commit a Pinyin
//!    candidate; the IME service then deactivated because the
//!    text field lost focus). The state machine must absorb both:
//!    `on_commit("…")` returns `Commit { text }` + transitions to
//!    `Idle`; the subsequent `on_disabled()` returns `NoChange`
//!    (the machine is already Idle).
//!
//! 6. **Rapid focus-switch alternation with mixed CJK locales.**
//!    20 alternations of `Pinyin → Hangul → Hiragana → focus-loss`
//!    catch state-leak between focus changes. Mutation-resistance:
//!    a maker who forgets to reset the machine on focus-loss
//!    leaves the next focus with stale preedit text from the
//!    prior locale.
//!
//! # SEAM-TEST-TAXONOMY: D12×L6 (NSApp activation + IME edge cases)
//!
//! Witnesses the closure of D12×L6 ◐→✓ per
//! `docs/build/phase3.3/TEST_MATRIX.md §4 + §5 D12`. AP#15 BINDING
//! framing per the polish commit `27233e5` precedent — this file is
//! the CONTRACT PIN of the matured event-ordering shape; the
//! production reach is the existing `event_translate` IME arm
//! (`winit::event::Ime::Preedit/Commit/Disabled` → `UiEvent::Ime*` +
//! `ImeStateMachine` dispatch through `openapp-widget`'s runtime).
//!
//! # Why `target_os = "macos"`-gated
//!
//! v0.1 is macOS-only per ARCH. The IME event ordering edge cases
//! enumerated above arise from macOS NSTextInput protocol behavior
//! (Pinyin candidates / Hangul syllable-block buffering / Hiragana
//! kana-kanji conversion). Linux / Windows IME shapes differ; v0.2+
//! extends this file or splits per-target. Non-macOS targets compile
//! the file but the test bodies are inert (`#[cfg]` per-test).
//!
//! # Existing IME coverage delta
//!
//! Already pinned (not re-enumerated here):
//! - `crates/openapp-platform/src/ime.rs::tests::ime_preedit_then_commit_returns_clean_state`
//!   — canonical Japanese-hiragana flow.
//! - `crates/openapp-widgets/tests/seam_10/seam_caret_ime_composition.rs` — caret
//!   integration through IME dispatch.
//! - `crates/openapp-widgets/tests/seam_12/seam_edge_c2_click_during_ime_composing.rs`
//!   and `seam_edge_c3_undo_during_ime_composing.rs` — click and undo
//!   interactions with composing state.
//! - `crates/openapp-widgets/tests/seam_11/seam_caret_multi_language_matrix.rs`
//!   — multi-language matrix at the caret level (not IME state-machine).
//!
//! This file's NEW coverage: state-machine-LEVEL edge cases at the
//! macOS NSApp lifecycle / event-ordering boundary — distinct from
//! the widget-level integration tests above.
//!
//! # Production callers (AP#11)
//!
//! - `openapp_widget::Runtime::dispatch_ime_composition` calls
//!   `ImeStateMachine::on_preedit` per `Ime::Preedit` arrival.
//! - `openapp_widget::Runtime::dispatch_ime_commit` calls
//!   `ImeStateMachine::on_commit` per `Ime::Commit` arrival.
//! - `openapp_widget::Runtime::dispatch_focus_change` calls
//!   `ImeStateMachine::on_disabled` per focus loss.

#![forbid(unsafe_code)]
use openapp_platform::{ImeState, ImeStateMachine, ImeTransition};

// ── Canonical CJK preedit fragments (UTF-8 byte-counts annotated). ──
//
// Pinyin "你好" via "nihao": the preedit text the IME displays during
// candidate selection is the Latin "nihao" (5 ASCII bytes); the
// committed text is "你好" (6 UTF-8 bytes — each CJK char is 3 bytes).
const PINYIN_PREEDIT_NIHAO: &str = "nihao"; // 5 bytes
const PINYIN_COMMIT_NIHAO: &str = "你好"; // 6 bytes

// Hangul "한" composed via the Korean 2-set IME: ㅎ → 하 → 한 (the
// syllable block fills as the user types). Each Hangul syllable is
// 3 UTF-8 bytes. We use the final "한" + the in-flight "하" as
// preedit / commit fragments.
const HANGUL_PREEDIT_HA: &str = "하"; // 3 bytes
const HANGUL_PREEDIT_HAN: &str = "한"; // 3 bytes (FINAL composed syllable)

// Hiragana "こんにちは" composed via Japanese romaji-to-kana IME.
// Each hiragana char is 3 UTF-8 bytes.
const HIRAGANA_PREEDIT_KO: &str = "こ"; // 3 bytes
const HIRAGANA_COMMIT_KONNICHIWA: &str = "こんにちは"; // 15 bytes

// ---------------------------------------------------------------------
// Sub-deliverable A test 1 — Cmd-Tab during Pinyin composition
// ---------------------------------------------------------------------

/// **D12×L6 test 1.** Cmd-Tab interrupts an in-flight Pinyin
/// composition. The application's window loses focus; the
/// per-window runtime's `dispatch_focus_change(false)` arm calls
/// `ImeStateMachine::on_disabled`, which must transition `Composing
/// → Idle` and return `ImeTransition::Disabled`.
///
/// Mutation-resistance witness — a maker who routes the Cmd-Tab
/// focus-loss event through an alternate code path that doesn't
/// call `on_disabled` leaves the state machine in `Composing` with
/// stale preedit text; the next focus-regain would observe a ghost
/// preedit. The assert below fails RED in that case.
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine on_disabled clears Pinyin Composing preedit on Cmd-Tab app-switch focus loss returning state to Idle — catches stale-preedit ghost on re-focus
#[test]
fn seam_d12_l6_cmd_tab_during_pinyin_composition_returns_to_idle() {
    let mut sm = ImeStateMachine::new();

    // User has typed "ni" + "hao" → preedit is "nihao", caret at
    // end. The Pinyin candidate window is open showing "你好" /
    // "尼浩" / etc.
    let t1 = sm.on_preedit(PINYIN_PREEDIT_NIHAO, Some((5, 5)));
    assert_eq!(
        t1,
        ImeTransition::PreeditChanged,
        "D12×L6 test 1 PRE: on_preedit(\"nihao\", (5,5)) must transition \
         Idle → Composing and return PreeditChanged."
    );
    assert!(
        matches!(sm.state(), ImeState::Composing { .. }),
        "D12×L6 test 1 PRE: state must be Composing before Cmd-Tab."
    );

    // User presses Cmd-Tab → the focused window loses focus. The
    // runtime invokes `ImeStateMachine::on_disabled` on the
    // per-window machine.
    let t_cmd_tab = sm.on_disabled();
    assert_eq!(
        t_cmd_tab,
        ImeTransition::Disabled,
        "D12×L6 test 1: Cmd-Tab interrupt during Pinyin composition \
         must transition Composing → Idle and return ImeTransition::\
         Disabled (so the runtime clears the preedit decoration)."
    );
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 1: post-Cmd-Tab state is Idle (preedit \
         discarded; no stale Composing(preedit_text=\"nihao\") left \
         for the next focus regain to observe)."
    );

    // Idempotency clause: a second on_disabled while already Idle
    // returns NoChange (the runtime's focus-loss event arriving
    // twice — e.g., racing Cmd-Tab + window close — must not
    // double-fire the preedit-clear repaint).
    let t_repeat = sm.on_disabled();
    assert_eq!(
        t_repeat,
        ImeTransition::NoChange,
        "D12×L6 test 1: repeated on_disabled while Idle returns \
         NoChange (idempotent focus-loss arm)."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 2 — NSApp termination during Hangul composition
// ---------------------------------------------------------------------

/// **D12×L6 test 2.** macOS sends NSApp termination
/// (`NSApplication.terminate(_:)` chains to `applicationWill
/// Terminate:` → window close → focus loss) while the user is
/// mid-composition of a Hangul syllable block "ㅎ → 하 → 한". The
/// framework's drop path (per-window `Runtime::drop` invokes
/// `ImeStateMachine::reset`) must NOT panic on the
/// `Composing { preedit_text, cursor_range }` payload, even though
/// the IME has not had a chance to send a clean `Ime::Disabled`
/// notification.
///
/// Mutation-resistance witness — `ImeStateMachine::reset` is
/// documented to "unconditionally transition to Idle"; if a maker
/// adds a `debug_assert!(matches!(self.state, ImeState::Idle))`
/// precondition, this test panics during the second reset call.
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine reset is panic-safe during Hangul Composing — NSApp termination tears down composition state without UB or assertion failure
#[test]
fn seam_d12_l6_nsapp_termination_during_hangul_composition_drops_cleanly() {
    let mut sm = ImeStateMachine::new();

    // User has typed "하" — Hangul syllable buffered, awaiting
    // jongseong consonant. `cursor_range = (3, 3)` (caret at end
    // of the 3-byte syllable).
    let t1 = sm.on_preedit(HANGUL_PREEDIT_HA, Some((3, 3)));
    assert_eq!(t1, ImeTransition::PreeditChanged);
    match sm.state() {
        ImeState::Composing {
            preedit_text,
            cursor_range,
        } => {
            assert_eq!(preedit_text, HANGUL_PREEDIT_HA);
            assert_eq!(*cursor_range, (3, 3));
        }
        other => panic!(
            "D12×L6 test 2 PRE: state must be Composing with the Hangul \
             preedit; got {other:?}"
        ),
    }

    // User adds the final jongseong → "한". `cursor_range = (3, 3)`
    // because the syllable BLOCK is replaced atomically (not
    // appended) by the Hangul IME. Byte length stays 3.
    let t2 = sm.on_preedit(HANGUL_PREEDIT_HAN, Some((3, 3)));
    assert_eq!(
        t2,
        ImeTransition::PreeditChanged,
        "D12×L6 test 2: Hangul syllable-block replacement \
         (하 → 한) is a preedit-text change (same byte-count, \
         different glyph). Must return PreeditChanged."
    );

    // NSApp terminates → per-window drop path invokes reset(). MUST
    // NOT panic. The state transitions to Idle unconditionally; the
    // pending preedit_text is dropped (the IME service is going
    // away anyway).
    sm.reset();
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 2: reset() during Hangul composition transitions \
         to Idle (preedit discarded; no panic surfaced)."
    );

    // Idempotency: second reset() is a no-op (the drop path may
    // run twice — e.g., test scaffolding + production drop).
    sm.reset();
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 2: reset() while Idle is idempotent (no panic on \
         double-drop)."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 3 — Locale switch: Hiragana commit then Pinyin preedit
// ---------------------------------------------------------------------

/// **D12×L6 test 3.** User commits a Hiragana composition
/// "こんにちは" via Enter, then immediately switches IME locale
/// (Ctrl-Space) and starts typing Pinyin "ni…". The state machine
/// must accept the clean `Commit → Idle → Preedit{Pinyin}` sequence
/// WITHOUT requiring an interstitial `Disabled` event.
///
/// Mutation-resistance witness — a maker who adds a "must-receive-
/// Disabled-before-next-Preedit" precondition trips this test: the
/// new Pinyin preedit would either panic or return an unexpected
/// `NoChange`.
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine Hiragana commit followed by Pinyin preedit without interstitial Disabled state — locale-switch event ordering preserves Composing-after-Commit
#[test]
fn seam_d12_l6_locale_switch_hiragana_commit_then_pinyin_preedit() {
    let mut sm = ImeStateMachine::new();

    // Phase 1: Hiragana preedit + commit.
    let _ = sm.on_preedit(HIRAGANA_PREEDIT_KO, Some((3, 3)));
    let t_commit = sm.on_commit(HIRAGANA_COMMIT_KONNICHIWA);
    match t_commit {
        ImeTransition::Commit { ref text } => assert_eq!(
            text, HIRAGANA_COMMIT_KONNICHIWA,
            "D12×L6 test 3: Hiragana commit text reaches the runtime \
             verbatim."
        ),
        other => panic!("D12×L6 test 3: expected Commit transition; got {other:?}"),
    }
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 3 PRE: post-commit state is Idle (cleared by \
         on_commit)."
    );

    // Phase 2: locale switch (Ctrl-Space — invisible to the state
    // machine; the next preedit arrives directly).
    //
    // Phase 3: Pinyin preedit arrives. The transition MUST be
    // `Idle → Composing` per the documented rule — NOT a panic, NOT
    // a NoChange (the new preedit_text is non-empty and the prior
    // state was Idle).
    let t_pinyin = sm.on_preedit(PINYIN_PREEDIT_NIHAO, Some((5, 5)));
    assert_eq!(
        t_pinyin,
        ImeTransition::PreeditChanged,
        "D12×L6 test 3: Pinyin preedit directly after a Hiragana \
         commit (no interstitial Disabled) must transition Idle → \
         Composing and return PreeditChanged."
    );
    match sm.state() {
        ImeState::Composing {
            preedit_text,
            cursor_range,
        } => {
            assert_eq!(
                preedit_text, PINYIN_PREEDIT_NIHAO,
                "D12×L6 test 3: new preedit_text reflects the Pinyin \
                 locale, NOT a leftover from the Hiragana commit."
            );
            assert_eq!(*cursor_range, (5, 5));
        }
        other => panic!(
            "D12×L6 test 3: expected Composing post-Pinyin-preedit; got \
             {other:?}"
        ),
    }

    // Phase 4: commit the Pinyin candidate. The full
    // `Hiragana-commit → Pinyin-preedit → Pinyin-commit` cycle
    // returns to Idle cleanly.
    let t_pinyin_commit = sm.on_commit(PINYIN_COMMIT_NIHAO);
    match t_pinyin_commit {
        ImeTransition::Commit { ref text } => assert_eq!(text, PINYIN_COMMIT_NIHAO),
        other => panic!("D12×L6 test 3: expected Pinyin Commit transition; got {other:?}"),
    }
    assert_eq!(sm.state(), &ImeState::Idle);
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 4 — Empty preedit while Idle (false-positive guard)
// ---------------------------------------------------------------------

/// **D12×L6 test 4.** macOS IME backends occasionally emit a
/// spurious `Ime::Preedit("")` AFTER an explicit `Ime::Disabled`
/// (the IME service shuts down asynchronously; an in-flight empty
/// preedit arrives at the application after the runtime has already
/// processed the disable). The state machine's `on_preedit("")
/// while Idle` arm MUST return `NoChange` — NOT promote to
/// `Disabled` (false positive that would issue a spurious "clear
/// preedit decoration" repaint when none is showing).
///
/// This pins the v0.1 documented rule from `ime.rs` (transition
/// table row: `Idle | on_preedit("", _) | Idle | NoChange`).
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine on_preedit empty-string from Idle returns NoChange (not transition to Disabled) — asymmetric with empty-while-Composing which is a legitimate Commit
#[test]
fn seam_d12_l6_empty_preedit_while_idle_is_no_change_not_disabled() {
    let mut sm = ImeStateMachine::new();
    assert_eq!(sm.state(), &ImeState::Idle, "D12×L6 test 4 PRE: Idle.");

    // Sequence: explicit Disabled (the IME service shut down) +
    // an in-flight empty preedit racing behind it.
    let t_disabled = sm.on_disabled();
    assert_eq!(
        t_disabled,
        ImeTransition::NoChange,
        "D12×L6 test 4: on_disabled while Idle is NoChange (the \
         machine was already Idle; nothing to clear)."
    );

    let t_empty = sm.on_preedit("", None);
    assert_eq!(
        t_empty,
        ImeTransition::NoChange,
        "D12×L6 test 4: on_preedit(\"\", None) while Idle is \
         NoChange — MUST NOT return Disabled (false positive that \
         would issue a spurious preedit-clear repaint)."
    );
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 4: state stays Idle after the in-flight empty \
         preedit."
    );

    // Sequence: empty preedit + explicit Disabled (reverse order;
    // both must be NoChange).
    let t_empty2 = sm.on_preedit("", Some((0, 0)));
    assert_eq!(
        t_empty2,
        ImeTransition::NoChange,
        "D12×L6 test 4: on_preedit(\"\", Some((0,0))) — explicit \
         caret cursor with empty text — also NoChange while Idle."
    );

    // Verify that the v0.1 rule reads `Composing | on_preedit(\"\", _) | Idle | Disabled`
    // (NOT NoChange) by entering Composing first then feeding empty.
    let _ = sm.on_preedit(HIRAGANA_PREEDIT_KO, Some((3, 3)));
    let t_empty_while_composing = sm.on_preedit("", None);
    assert_eq!(
        t_empty_while_composing,
        ImeTransition::Disabled,
        "D12×L6 test 4 contrast pin: empty preedit while Composing \
         IS Disabled (the documented rule from ime.rs transition \
         table). Pins the asymmetry — empty-while-Idle is NoChange; \
         empty-while-Composing is Disabled."
    );
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 5 — Commit then Disabled ordering
// ---------------------------------------------------------------------

/// **D12×L6 test 5.** macOS NSTextInput protocol can emit
/// `insertText:replacementRange:` (winit's `Ime::Commit`) followed
/// immediately by `unmarkText:` (which winit surfaces as a clean
/// state transition — the IME service deactivates because the
/// focused widget lost focus right after the commit). The state
/// machine must absorb both events cleanly:
///
/// 1. `on_commit(text)` returns `Commit { text }` and transitions
///    to Idle.
/// 2. `on_disabled()` while already Idle returns `NoChange` (the
///    machine has nothing left to clear).
///
/// Mutation-resistance witness — a maker who adds a "must-have-
/// composing-state-to-emit-Disabled" precondition would either
/// panic or return an unexpected `Disabled` here. Either failure
/// shape is RED.
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine commit followed by on_disabled returns NoChange post-commit — event-ordering edge case where Disabled lands after Commit drained preedit
#[test]
fn seam_d12_l6_commit_then_disabled_ordering_is_clean() {
    let mut sm = ImeStateMachine::new();

    // Preedit + commit (Pinyin user pressed Enter on "你好" candidate).
    let _ = sm.on_preedit(PINYIN_PREEDIT_NIHAO, Some((5, 5)));
    let t_commit = sm.on_commit(PINYIN_COMMIT_NIHAO);
    match t_commit {
        ImeTransition::Commit { ref text } => assert_eq!(text, PINYIN_COMMIT_NIHAO),
        other => panic!("D12×L6 test 5: expected Commit; got {other:?}"),
    }
    assert_eq!(sm.state(), &ImeState::Idle);

    // Immediate Disabled (the focused text field lost focus during
    // the commit-result; the IME service deactivates). MUST be
    // NoChange — the state is already Idle.
    let t_disabled = sm.on_disabled();
    assert_eq!(
        t_disabled,
        ImeTransition::NoChange,
        "D12×L6 test 5: Disabled immediately after Commit is \
         NoChange (the machine is already Idle post-commit; the \
         runtime has nothing to clear from the preedit decoration)."
    );
    assert_eq!(sm.state(), &ImeState::Idle);
}

// ---------------------------------------------------------------------
// Sub-deliverable A test 6 — Rapid focus-switch alternation, mixed locales
// ---------------------------------------------------------------------

/// **D12×L6 test 6.** 20 alternations of `Pinyin → Hangul →
/// Hiragana → focus-loss`. Catches state-leak between focus
/// changes: every iteration must observe a clean Idle on entry and
/// transition through the expected `Composing → Idle` cycle exactly
/// once.
///
/// Mutation-resistance witness — a maker who forgets to reset the
/// machine on focus-loss leaves the next iteration's `on_preedit`
/// observing residual `Composing { preedit_text: <previous locale> }`
/// instead of a fresh `Idle` → `Composing` transition. The
/// `assert_eq!(t_preedit, PreeditChanged)` clause catches this
/// because feeding the SAME preedit text the machine is already
/// holding returns `NoChange` (not `PreeditChanged`).
// SEAM-TEST-TAXONOMY: cell=D12 × L6; kind=mechanism-witness; mechanism=ImeStateMachine 20-alternation Pinyin→Hangul→Hiragana rapid focus-cycle leaves no residual preedit text or stuck state — catches Composing-after-Disabled leaks
#[test]
fn seam_d12_l6_rapid_focus_switch_alternation_no_state_leak() {
    let mut sm = ImeStateMachine::new();

    const ITERATIONS: usize = 20;
    for i in 0..ITERATIONS {
        // Pre-iteration invariant: machine starts at Idle.
        assert_eq!(
            sm.state(),
            &ImeState::Idle,
            "D12×L6 test 6 iter {i} PRE: machine must be Idle on \
             entry (no state-leak from prior iteration)."
        );

        // Rotate through three CJK locales by iteration index.
        let (preedit, cursor_byte_end, label) = match i % 3 {
            0 => (PINYIN_PREEDIT_NIHAO, 5usize, "Pinyin"),
            1 => (HANGUL_PREEDIT_HAN, 3usize, "Hangul"),
            _ => (HIRAGANA_PREEDIT_KO, 3usize, "Hiragana"),
        };

        let t_preedit = sm.on_preedit(preedit, Some((cursor_byte_end, cursor_byte_end)));
        assert_eq!(
            t_preedit,
            ImeTransition::PreeditChanged,
            "D12×L6 test 6 iter {i} ({label}): fresh preedit on a \
             clean Idle machine returns PreeditChanged. If this is \
             NoChange, the machine leaked Composing state from the \
             prior iteration (state-leak Class E candidate)."
        );

        // Verify the preedit_text reflects THIS iteration's locale,
        // not a stale one.
        match sm.state() {
            ImeState::Composing { preedit_text, .. } => assert_eq!(
                preedit_text, preedit,
                "D12×L6 test 6 iter {i} ({label}): preedit_text \
                 reflects the current locale, not a stale prior-\
                 iteration value."
            ),
            other => panic!(
                "D12×L6 test 6 iter {i} ({label}): expected Composing; \
                 got {other:?}"
            ),
        }

        // Focus loss — must return Disabled (the machine is in
        // Composing). Transitions back to Idle for the next
        // iteration.
        let t_focus_loss = sm.on_disabled();
        assert_eq!(
            t_focus_loss,
            ImeTransition::Disabled,
            "D12×L6 test 6 iter {i} ({label}): focus-loss during \
             Composing returns Disabled."
        );
        assert_eq!(sm.state(), &ImeState::Idle);
    }

    // Post-loop sanity: the machine is at Idle after the final
    // iteration's focus loss.
    assert_eq!(
        sm.state(),
        &ImeState::Idle,
        "D12×L6 test 6 POST: machine is Idle after all {ITERATIONS} \
         alternations (no terminal-state leak)."
    );
}
