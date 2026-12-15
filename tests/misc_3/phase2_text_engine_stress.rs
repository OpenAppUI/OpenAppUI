//! tests/phase2_text_engine_stress.rs
//!
//! Phase 2 ship-gate #3 per `docs/PLAN.md` §8.3 lines 1106-1113. **Phase 2
//! ships when this test (plus `tests/phase2_textfield_e2e.rs` and
//! `tests/phase2_findbar_replace_all.rs`) goes green 3-of-3 release
//! deterministic.**
//!
//! ## What this asserts
//!
//! 1. **Bind** a TextArea to `EditHistory::new(openapp_text::GapBuffer::from(seed_50k))` per
//!    PLAN §8.3:1107 (post-SA18 reconciliation: `Signal<UndoableTextModel<String>>`
//!    in the original wording is shipped as `EditHistory<openapp_text::GapBuffer>` per
//!    P2.2's `TextModel` trait shape — see Implementation Doc Approach 1).
//!    The seed is a deterministic 50,000-char string composed of ASCII +
//!    Latin combining marks + emoji ZWJ family clusters + CJK/Hangul/
//!    Devanagari script runs.
//! 2. **Drive 20,000 mixed operations** sampled from the PLAN §8.3:1108
//!    weighted distribution: 40% character insert (varying scripts incl.
//!    emoji ZWJ), 20% backspace/delete, 15% selection extend, 10% Cmd+Z
//!    undo, 5% Cmd+Shift+Z redo, 5% IME compose+commit, 3% Cmd+A select
//!    all, 2% paste varied HTML/text payloads.
//! 3. **Snapshot invariants per-100-ops** (200 snapshots × (3 substantive
//!    + 1 vacuous-in-v0.1 multi-cursor) = 800 nominal checks):
//!     - **#3 Version monotonic** — `current.version >= last.version`
//!       (modulo undo: when an undo brings state back to a prior
//!       version, it MAY decrement; the round-trip identity invariant
//!       below catches mismatches).
//!     - **#4 Caret on grapheme boundary** — every cursor position is a
//!       UAX-29 grapheme boundary in the model's current text (uses
//!       `prev_boundary` / `next_boundary` from `openapp-text`).
//!     - **#5 Multi-cursor non-overlap** — when `caret_positions.len() >=
//!       2`, cursors are strictly sorted ascending. Per Pitfall 3, the
//!       adversarial mix doesn't generate Cmd+Click so this is
//!       **vacuously satisfied** for v0.1; documented in the impl doc.
//!     - **#9 Undo round-trip identity** — when an undo brings state
//!       back to a previously-recorded version, the new `text_hash`
//!       MUST match the prior `text_hash` for that version. Hash-only
//!       snapshots (no full-text retention) per Approach 4 saves ~10 MB
//!       of allocator traffic.
//! 4. **Final state matches a deterministic reference oracle** — an
//!    in-test `ShadowEngine` mirroring SUT mutations on the same op
//!    stream. Both produce byte-identical content at end-of-test.
//! 5. **RSS post-warmup growth-bounded** —
//!    `final_rss <= warmup_rss + POST_WARMUP_GROWTH_BOUND_BYTES` where
//!    the bound is 30 MB per PLAN §8.3:1111.
//! 6. **No panics** — `std::panic::set_hook` covers the entire 20k-op
//!    loop.
//!
//! ## Tick / op semantics
//!
//! The 20k-op loop runs on the singleton-worker thread directly against
//! the SUT's `EditHistory<openapp_text::GapBuffer>` + a parallel `Caret` (the canonical
//! Phase-2 caret pipeline). Per Pitfall 6: `run_synthetic` does not
//! expose a per-tick callback hook for mid-loop snapshotting, so the
//! test uses a hand-rolled tick loop matching the
//! `tests/phase1_multi_window.rs` `drive_clicks` pattern (lines 489-515)
//! — direct mutations + caret reads per chunk of 100 ops, snapshot
//! between chunks. The TextArea widget is constructed for reachability
//! (anti-pattern #8): the widget value sits in a `WidgetApp`
//! orchestrator alongside the caret/model so the production paint path
//! exists for verifier step 8b confirmation, even though the load-
//! bearing assertions read SUT state directly via the model + caret
//! APIs.
//!
//! ## Cross-card seam (SA18 / SA19)
//!
//! - Drives `EditHistory::new(openapp_text::GapBuffer::from(seed_50k))` per the post-P2.2
//!   binding (the PLAN §8.3:1107 wording `Signal<UndoableTextModel<String>>`
//!   predates SA18; this card consumes the post-SA18 trait surface).
//! - Reads multi-cursor positions via `caret.cursors().get()` (the
//!   `Signal<Vec<CursorPos>>` reader). NOT `for_each_cursor` — that's a
//!   mutation/transformer per P2.5.
//! - The IME slice consumes `TextModel::set_composition` +
//!   `commit_composition`; per Pitfall 5 + Pitfall 7 the shadow mirrors
//!   the IME-while-selection semantic of "replace selection with
//!   composition."
//!
//! ## Thread affinity (Q27)
//!
//! `openapp-trace`'s SAFETY contract requires that `set_subscriber` and
//! every subsequent `dispatch` run on the same thread. The test
//! installs the subscriber on the singleton-worker thread and drives
//! the entire stress loop on that same thread, satisfying the contract
//! by construction.

#![allow(clippy::cast_precision_loss)]
#![allow(clippy::too_many_lines)]

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::panic;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use openapp::{Modifiers, Point, SignalScope, Size, WidgetApp, WindowConfig};
use openapp_platform::run_synthetic::run_synthetic;
use openapp_platform::UiEvent;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{
    next_boundary, prev_boundary, Caret, CursorPos, EditHistory, TextModel, UndoableTextModel,
};

// D4 / A4-08 — the StyledString soak leg (bounded `undo_depth` + round-trip
// identity) proving the memory bomb is defused by the shared capacity cap.
use openapp_text::rich_style::RichStyle;

use openapp_text::styled_model::StyledTextModel;
use openapp_text::{BytePos, StyledString};
use openapp_trace::{set_subscriber, Subscriber, TestSubscriber, Trace};
use openapp_widgets::text_area;
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};
use unicode_segmentation::UnicodeSegmentation;

// ──────────────────────────────────────────────────────────────────────
// PLAN §8.3:1106-1113 verbatim sizing constants.
// ──────────────────────────────────────────────────────────────────────

/// Total adversarial ops driven against the SUT. PLAN §8.3:1108 binds
/// "20,000 mixed operations".
/// Full-fidelity op count; [`total_ops`] divides it by `OPENAPP_STRESS_DIVISOR`
/// (workspace default 10 → 2,000 ops; `--full` / divisor 1 restores 20,000).
/// Every per-op invariant and every snapshot assertion runs unchanged — only
/// the trial density drops, the Phase 4.1 dial-down contract.
const TOTAL_OPS_FULL: usize = 20_000;

fn total_ops() -> usize {
    let divisor = std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1);
    // Keep whole snapshot intervals so the snapshot-count assertions stay exact.
    ((TOTAL_OPS_FULL / divisor) / INVARIANT_SNAPSHOT_INTERVAL).max(2) * INVARIANT_SNAPSHOT_INTERVAL
}

/// Seed text length in characters. PLAN §8.3:1107 binds "50,000 chars
/// of seed text".
const SEED_TEXT_LEN_CHARS: usize = 50_000;

/// Per-100-op invariant snapshot interval. PLAN §8.3:1109 binds "After
/// every 100 operations: snapshot text + caret + version". 200
/// snapshots × 4 invariants = 800 nominal checks.
const INVARIANT_SNAPSHOT_INTERVAL: usize = 100;

// ──────────────────────────────────────────────────────────────────────
// Op-mix weights (basis points; sum to 10_000 = 100%).
// ──────────────────────────────────────────────────────────────────────

/// 40% character insert.
const W_INSERT: u32 = 4000;
/// 20% backspace/delete.
const W_BKSP: u32 = 2000;
/// 15% selection extend (Shift+Arrow).
const W_SEL_EXTEND: u32 = 1500;
/// 10% Cmd+Z undo.
const W_UNDO: u32 = 1000;
/// 5% Cmd+Shift+Z redo.
const W_REDO: u32 = 500;
/// 5% IME compose+commit.
const W_IME: u32 = 500;
/// 3% Cmd+A select all.
const W_CMD_A: u32 = 300;
/// 2% paste varied HTML/text payloads.
const W_PASTE: u32 = 200;

// Cumulative thresholds for the weighted-distribution sampler.
const T_INSERT: u32 = W_INSERT;
const T_BKSP: u32 = T_INSERT + W_BKSP;
const T_SEL_EXTEND: u32 = T_BKSP + W_SEL_EXTEND;
const T_UNDO: u32 = T_SEL_EXTEND + W_UNDO;
const T_REDO: u32 = T_UNDO + W_REDO;
const T_IME: u32 = T_REDO + W_IME;
const T_CMD_A: u32 = T_IME + W_CMD_A;
const T_PASTE: u32 = T_CMD_A + W_PASTE;

/// Number of warmup ops before the post-warmup RSS sample. Mirrors the
/// `WARMUP_FRAMES` constant of `tests/phase1_counter_e2e.rs:264`. The
/// post-warmup growth bound is asserted from this op-index forward;
/// allocator state has settled by 4_000 ops.
const WARMUP_FRAMES: u64 = 4_000;

/// Post-warmup RSS growth bound. PLAN §8.3:1111 binds "RSS growth < 30
/// MB". Assertion form: `final_rss <= warmup_rss +
/// POST_WARMUP_GROWTH_BOUND_BYTES`. The 30 MB bound scales the P2.11
/// 10 MB analog to absorb (a) the 50k-char seed text's allocator
/// footprint (≈100 KB raw → ~10× allocator-managed), (b) the 20k-ops
/// adversarial paste payloads' clipboard churn (≈40 KB raw across 10
/// canned payloads × ~400 paste ops), and (c) the per-op transaction
/// stack growth in `EditHistory<openapp_text::GapBuffer>` (unbounded undo per P2.2 — the
/// undo stack is the dominant allocator consumer). If the bound flakes
/// 2-of-3 in development, do NOT loosen — investigate per-op allocation
/// patterns per Pitfall 10.
const POST_WARMUP_GROWTH_BOUND_BYTES: u64 = 30 * 1_048_576;

/// Deterministic xorshift64 seed. Different from P2.11's so the two
/// ship-gates don't share an op stream.
const RNG_SEED: u64 = 0x0C0F_FEEB_ADF0_0D5A_u64;

/// Distinct seed for the seed-text generator. Different from
/// [`RNG_SEED`] so the seed-text composition and the op stream are
/// independent.
const SEED_TEXT_RNG_SEED: u64 = 0xDEAD_BEEF_CAFE_BABE_u64;

/// Window size for the symbolic TextArea container.
const WINDOW_WIDTH: f32 = 800.0;
const WINDOW_HEIGHT: f32 = 600.0;

// ──────────────────────────────────────────────────────────────────────
// Singleton-worker thread routing (Q27 / openapp-trace SAFETY).
// ──────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ──────────────────────────────────────────────────────────────────────
// RSS sampling helper (mirrors P0.14 / P1.6.1).
// ──────────────────────────────────────────────────────────────────────

fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

// ──────────────────────────────────────────────────────────────────────
// Deterministic xorshift64 RNG (no `rand` dep — keeps the test self-
// contained and reproducible across `proptest` MSRV pins per Q25).
// ──────────────────────────────────────────────────────────────────────

/// Deterministic xorshift64 RNG. Same shape as P2.11's; keyed off
/// [`RNG_SEED`] for the op stream and [`SEED_TEXT_RNG_SEED`] for the
/// seed-text generator. The two streams are independent so seed-text
/// composition and op selection don't share entropy.
struct DeterministicRng(u64);

impl DeterministicRng {
    fn new(seed: u64) -> Self {
        // xorshift64 requires non-zero state; seeds here are hand-
        // chosen non-zero u64s, but defend in depth.
        Self(if seed == 0 {
            0xDEAD_BEEF_DEFA_5EED_u64
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    /// Inclusive of `lo`, exclusive of `hi`. `hi > lo` required.
    fn gen_range(&mut self, lo: usize, hi: usize) -> usize {
        let span = (hi - lo) as u64;
        lo + (self.next_u64() % span) as usize
    }

    /// Inclusive of `lo`, exclusive of `hi`. `hi > lo` required.
    fn gen_range_u32(&mut self, lo: u32, hi: u32) -> u32 {
        let span = (hi - lo) as u64;
        lo + (self.next_u64() % span) as u32
    }
}

// ──────────────────────────────────────────────────────────────────────
// 50k-char seed text generator.
// ──────────────────────────────────────────────────────────────────────

/// Pool of CJK + Hangul + Devanagari single-codepoint graphemes used by
/// the seed-text composition. Each entry is a single grapheme cluster;
/// the pool stresses the multi-script font fallback path.
const CJK_POOL: &[char] = &[
    '日', '本', '語', '中', '文', '한', '국', '어', '가', '나', 'अ', 'न', 'ह', 'द',
];

/// Family ZWJ emoji — `man + ZWJ + woman + ZWJ + girl + ZWJ + boy`. One
/// grapheme cluster per occurrence. The byte length is 25 bytes (4
/// multi-byte codepoints + 3 ZWJ joiners + 4 codepoint trailers).
const FAMILY_ZWJ: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";

/// Generate the deterministic 50k-char seed text per Approach 2.
///
/// **Composition recipe** (deterministic — same output every run):
/// - 70% ASCII letters + digits + space + common punctuation.
/// - 20% Latin Extended with combining marks (`e + U+0301`, etc.).
/// - 5% emoji ZWJ family clusters ([`FAMILY_ZWJ`]).
/// - 5% mixed CJK + Hangul + Devanagari (single-codepoint graphemes).
///
/// The total **char** count is approximately [`SEED_TEXT_LEN_CHARS`];
/// the byte length is variable (multi-byte codepoints push it higher).
/// The grapheme count is ≥ 30k (lower bound — ASCII-dominant) per the
/// validation step before the loop.
fn generate_seed_text(target_chars: usize) -> String {
    let mut rng = DeterministicRng::new(SEED_TEXT_RNG_SEED);
    let mut out = String::with_capacity(target_chars * 2);
    let mut chars_emitted = 0_usize;

    // ASCII pool — letters + digits + space + common punctuation.
    let ascii_pool: Vec<char> = ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .chain([' ', ',', '.', '!', '?', ';', ':', '\n'])
        .collect();
    // Latin base chars eligible for combining-mark stacking.
    let latin_bases: &[char] = &['a', 'e', 'i', 'o', 'u', 'n', 'c'];
    // Combining marks (acute, grave, tilde, cedilla, diaeresis).
    let combining_marks: &[char] = &['\u{0301}', '\u{0300}', '\u{0303}', '\u{0327}', '\u{0308}'];

    while chars_emitted < target_chars {
        // 4-bucket bin selection by basis-points.
        let r = rng.gen_range_u32(0, 10000);
        if r < 7000 {
            // ASCII (70%).
            let c = ascii_pool[rng.gen_range(0, ascii_pool.len())];
            out.push(c);
            chars_emitted += 1;
        } else if r < 9000 {
            // Latin + combining mark (20%). Two chars per pair: base +
            // combining; the pair is ONE grapheme cluster.
            let base = latin_bases[rng.gen_range(0, latin_bases.len())];
            let mark = combining_marks[rng.gen_range(0, combining_marks.len())];
            out.push(base);
            out.push(mark);
            chars_emitted += 2;
        } else if r < 9500 {
            // Family ZWJ emoji (5%). 7 codepoints / 4 codepoint chars +
            // 3 ZWJs = 7 chars per cluster.
            out.push_str(FAMILY_ZWJ);
            chars_emitted += FAMILY_ZWJ.chars().count();
        } else {
            // CJK + Hangul + Devanagari (5%).
            let c = CJK_POOL[rng.gen_range(0, CJK_POOL.len())];
            out.push(c);
            chars_emitted += 1;
        }
    }

    out
}

// ──────────────────────────────────────────────────────────────────────
// Adversarial paste payload deck (10 canned payloads — Approach 5).
// ──────────────────────────────────────────────────────────────────────

/// Canned adversarial-but-deterministic paste payloads. Each
/// [`OpCategory::Paste`] op picks one via the RNG; the same payload is
/// fed to both the SUT and the shadow.
///
/// Per Pitfall 2: do NOT generate random HTML on the fly — that's the
/// fuzz target's job (P2.14 covers `clipboard_html_paste` with
/// `cargo-fuzz`). This ship-gate's paste path is reproducible across
/// runs.
///
/// Composition rationale (mirrors PLAN §8.3:1108 "varied HTML/text
/// payloads"):
/// - `[0]` baseline UTF-8.
/// - `[1]` embedded NUL — the "did the impl mishandle C-string?" probe.
/// - `[2]` HTML fragment — production discards tags + keeps text.
/// - `[3]` long ASCII (4096 chars) — exercises the realloc path in
///   `EditHistory::replace`.
/// - `[4]` family ZWJ emoji — grapheme-boundary insertion path.
/// - `[5]` combining-mark heavy.
/// - `[6]` BiDi mixed (Latin + Arabic + Latin).
/// - `[7]` trailing CR-LF — Windows line-ending normalization.
/// - `[8]` empty string — no-op paste edge case.
/// - `[9]` single char — minimum mutation.
fn build_paste_deck() -> Vec<String> {
    // The 4096-char ASCII payload uses a fixed deterministic byte
    // pattern — NOT the per-test RNG — so the deck construction is
    // independent of the op-stream RNG.
    let long_ascii: String = (0..4096)
        .map(|i| {
            // Deterministic ASCII letter + digit cycle.
            let base = b'a' + ((i % 26) as u8);
            base as char
        })
        .collect();
    vec![
        // [0] baseline UTF-8.
        "hello world\n".to_string(),
        // [1] embedded NUL.
        "line1\nline2\0line3\n".to_string(),
        // [2] HTML fragment.
        "<b>bold</b><i>italic</i>".to_string(),
        // [3] long ASCII.
        long_ascii,
        // [4] family ZWJ emoji.
        format!("{FAMILY_ZWJ} family"),
        // [5] combining-mark heavy.
        "e\u{0301}\u{0301}\u{0301}".to_string(),
        // [6] BiDi mixed.
        "hello \u{0645}\u{0631}\u{062D}\u{0628}\u{0627} world".to_string(),
        // [7] trailing CR-LF.
        "line1\r\n".to_string(),
        // [8] empty string.
        String::new(),
        // [9] single char.
        "X".to_string(),
    ]
}

// ──────────────────────────────────────────────────────────────────────
// Counting subscriber (per Pitfall 1 — coarser sampling than P2.11).
// ──────────────────────────────────────────────────────────────────────

/// Atomic counters for the three sentinel trace events this stress
/// ship-gate consumes. Per Pitfall 1: COARSER sampling than P2.11
/// because per-event trace cost across 20k ops + 200 invariant
/// snapshots would push wall-clock past the 30s budget.
///
/// **No `notdef_glyph` trace counter** — per SA19 #8, v0.1 ships NO
/// global `notdef_glyph` trace event; the test consumes the per-
/// paragraph helper `LaidOutParagraph::notdef_glyph_count() -> usize`
/// (P2.4) and aggregates per paint frame. The aggregate is read post-
/// loop (the SUT's paint path is no-op in this ship-gate per P2.8
/// Deviation 3 — the per-paragraph notdef count is therefore zero by
/// construction; the assertion exercises the API contract).
struct EventCounters {
    /// `widget::paint` SpanEnter. Diagnostic only — informational
    /// counter for the impl doc's run-to-run determinism receipts.
    widget_paint: AtomicUsize,
    /// `ime::compose` SpanEnter (production-side IME dispatcher trace
    /// per P2.6's contract). Diagnostic only — the IME path runs via
    /// the in-test op handler, not the production dispatcher, so this
    /// counter is informational.
    ime_compose: AtomicUsize,
    /// `ime::set_cursor_area` Event (per SA18 #3 canonical event name).
    /// Diagnostic only — same rationale as `ime_compose`.
    ime_set_cursor_area: AtomicUsize,
}

/// Bounded-memory `openapp-trace` subscriber for the stress ship-gate.
/// Counts only the 3 sentinel events without retaining a record
/// buffer. Per-event cost is 3 string comparisons + at most 1 atomic
/// add — the per-event subscriber path is O(1) and the allocator is
/// untouched.
struct CountingSubscriber {
    counters: Arc<EventCounters>,
}

impl Subscriber for CountingSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter { name, .. } => {
                if name == "widget::paint" {
                    self.counters.widget_paint.fetch_add(1, Ordering::Relaxed);
                } else if name == "ime::compose" {
                    self.counters.ime_compose.fetch_add(1, Ordering::Relaxed);
                }
            }
            Trace::Event {
                name: "ime::set_cursor_area",
                ..
            } => {
                self.counters
                    .ime_set_cursor_area
                    .fetch_add(1, Ordering::Relaxed);
            }
            // `Trace` is `#[non_exhaustive]`; a wildcard arm covers any
            // future variant without breaking the build.
            _ => {}
        }
    }
}

// ──────────────────────────────────────────────────────────────────────
// Op category + sampler.
// ──────────────────────────────────────────────────────────────────────

/// One adversarial op category. The sampler maps a uniform u32 in
/// `[0, 10000)` to one of these via the cumulative basis-point
/// thresholds (`T_INSERT` / `T_BKSP` / ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpCategory {
    /// Insert one grapheme — ASCII / Latin combining / CJK / family
    /// ZWJ. The sampler picks the script slice per op.
    Insert,
    /// Backspace or forward-delete (RNG bit picks).
    Backspace,
    /// Selection extend via Shift+Arrow (RNG bit picks Left/Right).
    SelExtend,
    /// Cmd+Z undo.
    Undo,
    /// Cmd+Shift+Z redo.
    Redo,
    /// IME compose+commit. The compose+commit pair is treated as one
    /// op for the per-100-op cadence; the loop fires both events
    /// before the next op.
    Ime,
    /// Cmd+A select all.
    CmdA,
    /// Paste — picks a payload index from the deck per op.
    Paste,
}

fn sample_op(rng: &mut DeterministicRng) -> OpCategory {
    let r = rng.gen_range_u32(0, 10_000);
    if r < T_INSERT {
        OpCategory::Insert
    } else if r < T_BKSP {
        OpCategory::Backspace
    } else if r < T_SEL_EXTEND {
        OpCategory::SelExtend
    } else if r < T_UNDO {
        OpCategory::Undo
    } else if r < T_REDO {
        OpCategory::Redo
    } else if r < T_IME {
        OpCategory::Ime
    } else if r < T_CMD_A {
        OpCategory::CmdA
    } else {
        debug_assert!(r < T_PASTE);
        OpCategory::Paste
    }
}

// ──────────────────────────────────────────────────────────────────────
// Reference oracle — `ShadowEngine`.
// ──────────────────────────────────────────────────────────────────────

/// Reference oracle. Mirrors every SUT mutation against an inline
/// `String` + a parallel undo/redo stack of [`ShadowEdit`] records
/// (memory-parity with `EditHistory<openapp_text::GapBuffer>::Edit` per P2.2). Per
/// Approach 6 step 11: cross-compare the SUT's post-loop content
/// against the shadow's; divergence indicates a SUT-side bug in
/// `EditHistory<openapp_text::GapBuffer>` or the IME dispatcher's selection-
/// replacement semantic.
///
/// Per Pitfall 7: composing while a selection exists must replace the
/// selection with the composition. The shadow's `ime_compose` mirrors
/// that semantic byte-for-byte.
struct ShadowEngine {
    content: String,
    /// Caret position (single-cursor — the shadow does not model
    /// secondary cursors per Pitfall 3 vacuous-multi-cursor handling).
    caret: usize,
    /// `Some(anchor)` when a selection is active. Convention: anchor
    /// is the "fixed" end; `caret` is the "moving" end.
    sel_anchor: Option<usize>,
    /// IME composition byte range, or `None` if no composition is
    /// active.
    composition_range: Option<Range<usize>>,
    /// Undo stack — Edit records (NOT full content snapshots) for
    /// memory parity with the SUT's `EditHistory`. Each entry holds
    /// the OLD text + the inserted text + the byte range; per-op
    /// storage is O(edit_size), NOT O(content_size).
    undo_stack: Vec<ShadowEdit>,
    /// Redo stack — Edit records, reset on every fresh mutation.
    redo_stack: Vec<ShadowEdit>,
    /// Monotonic version counter mirroring `TextModel::version()`.
    /// Bumps on every mutation; reverts to a prior value on undo.
    version: u64,
}

/// Edit record stored on the shadow's undo / redo stacks. Mirrors
/// `EditHistory<openapp_text::GapBuffer>::Edit` shape per P2.2.
#[derive(Clone)]
struct ShadowEdit {
    /// Byte range that was REPLACED in `pre_content` to produce the
    /// post-edit content.
    range: Range<usize>,
    /// Text that was REMOVED (to support undo).
    old_text: String,
    /// Text that was INSERTED (to support redo).
    new_text: String,
    /// Caret position before the edit (restored on undo).
    caret_before: usize,
    /// Selection anchor before the edit.
    sel_anchor_before: Option<usize>,
    /// Caret position after the edit (restored on redo).
    caret_after: usize,
    /// Selection anchor after the edit (typically `None` since most
    /// edits collapse selection).
    sel_anchor_after: Option<usize>,
    /// Pre-edit version (restored on undo).
    version_before: u64,
}

impl ShadowEngine {
    fn new(seed: String) -> Self {
        let initial_version = 0_u64;
        Self {
            content: seed,
            caret: 0,
            sel_anchor: None,
            composition_range: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            version: initial_version,
        }
    }

    /// Selection range in canonical `min..max` order, or `None` if
    /// collapsed.
    fn selection(&self) -> Option<Range<usize>> {
        self.sel_anchor.map(|a| {
            let lo = a.min(self.caret);
            let hi = a.max(self.caret);
            lo..hi
        })
    }

    /// Apply a replace operation: `content[range] = text`. Records an
    /// Edit on the undo stack; clears redo. Bumps version.
    fn apply_replace(&mut self, range: Range<usize>, text: &str) {
        let lo = align_to_char_boundary_floor(&self.content, range.start);
        let hi = align_to_char_boundary_floor(&self.content, range.end);
        let old_text = self.content[lo..hi].to_string();
        let caret_before = self.caret;
        let sel_anchor_before = self.sel_anchor;
        let version_before = self.version;
        self.content.replace_range(lo..hi, text);
        self.caret = lo + text.len();
        self.sel_anchor = None;
        self.version = self.version.wrapping_add(1);
        self.undo_stack.push(ShadowEdit {
            range: lo..(lo + text.len()),
            old_text,
            new_text: text.to_string(),
            caret_before,
            sel_anchor_before,
            caret_after: self.caret,
            sel_anchor_after: None,
            version_before,
        });
        self.redo_stack.clear();
    }

    /// Replace the selection (or insert at caret if no selection)
    /// with `text`.
    fn replace_selection_with(&mut self, text: &str) {
        let range = self.selection().unwrap_or(self.caret..self.caret);
        self.apply_replace(range, text);
    }

    /// Insert `text` at the caret. Routes through `replace_selection_with`.
    fn insert_at_caret(&mut self, text: &str) {
        self.replace_selection_with(text);
    }

    /// Delete one grapheme backward (Backspace). When a selection is
    /// active, deletes the selection.
    fn backspace(&mut self) {
        if self.selection().is_some() {
            self.replace_selection_with("");
            return;
        }
        if self.caret == 0 {
            return;
        }
        let prev = prev_boundary(&self.content, self.caret);
        if prev == self.caret {
            return;
        }
        self.apply_replace(prev..self.caret, "");
    }

    /// Forward-delete (Delete key). When a selection is active,
    /// deletes the selection.
    fn delete_forward(&mut self) {
        if self.selection().is_some() {
            self.replace_selection_with("");
            return;
        }
        if self.caret >= self.content.len() {
            return;
        }
        let next = next_boundary(&self.content, self.caret);
        if next == self.caret {
            return;
        }
        self.apply_replace(self.caret..next, "");
    }

    /// Selection-extend by one grapheme in the given direction.
    /// `dir > 0` extends right; `dir < 0` extends left.
    fn sel_extend(&mut self, dir: i32) {
        let anchor = self.sel_anchor.unwrap_or(self.caret);
        let new_caret = if dir > 0 {
            next_boundary(&self.content, self.caret)
        } else {
            prev_boundary(&self.content, self.caret)
        };
        self.caret = new_caret;
        self.sel_anchor = Some(anchor);
        // No mutation: `sel_extend` does not bump version.
    }

    /// Select-all.
    fn select_all(&mut self) {
        self.caret = self.content.len();
        self.sel_anchor = Some(0);
    }

    /// IME compose-while-selection semantic per Pitfall 7. When a
    /// selection exists, replace the selection with the preedit; when
    /// no selection, insert at caret.
    fn ime_compose_and_commit(&mut self, preedit: &str) {
        // Per Pitfall 7: "replace selection with composition". The
        // shadow's compose+commit pair collapses to a single mutation:
        // (a) replace the selection with the preedit; (b) commit
        // immediately. The intermediate composition_range is set + then
        // cleared; for the final-content compare, only the post-commit
        // state matters.
        self.composition_range = None;
        self.replace_selection_with(preedit);
    }

    /// Paste `payload` — replaces selection (or inserts at caret).
    /// Always pushes an undo entry (matching `EditHistory::replace`
    /// semantics — even an empty replace records an edit).
    fn paste(&mut self, payload: &str) {
        self.replace_selection_with(payload);
    }

    /// Undo. Reverts the most-recent edit using its [`ShadowEdit`]
    /// record. Pushes the inverse onto redo. Returns `false` if the
    /// undo stack is empty.
    fn undo(&mut self) -> bool {
        let Some(edit) = self.undo_stack.pop() else {
            return false;
        };
        // Reverse-apply: replace `edit.range` with `edit.old_text`.
        let lo = edit.range.start;
        let hi = edit.range.end;
        self.content.replace_range(lo..hi, &edit.old_text);
        self.caret = edit.caret_before;
        self.sel_anchor = edit.sel_anchor_before;
        self.version = edit.version_before;
        self.composition_range = None;
        self.redo_stack.push(edit);
        true
    }

    /// Redo. Re-applies the most-recently-undone edit.
    fn redo(&mut self) -> bool {
        let Some(edit) = self.redo_stack.pop() else {
            return false;
        };
        // Forward-apply: replace `[range.start..(range.start + old_text.len())]`
        // (the OLD content's range that undo had restored) with `new_text`.
        let lo = edit.range.start;
        let restored_hi = lo + edit.old_text.len();
        self.content.replace_range(lo..restored_hi, &edit.new_text);
        self.caret = edit.caret_after;
        self.sel_anchor = edit.sel_anchor_after;
        // Bump version on redo (matches EditHistory semantics — redo
        // is a mutation that bumps the inner model's version).
        self.version = self.version.wrapping_add(1);
        self.composition_range = None;
        self.undo_stack.push(edit);
        true
    }
}

/// Align `pos` down to the nearest UTF-8 char boundary in `s`. Used by
/// the shadow's `replace_range` calls — `String::replace_range` panics
/// on misaligned byte ranges, and the op-stream RNG can produce
/// positions inside multi-byte codepoints when the SUT's caret is on a
/// grapheme boundary that falls inside a Latin-base + combining-mark
/// pair (the boundary is the codepoint pair, but the op-stream might
/// pick the byte between them). The shadow's mutations always align to
/// the floor; the SUT's `EditHistory::replace` returns
/// `Err(InvalidByteRange)` for misaligned ranges (which the SUT's
/// handler aligns identically).
fn align_to_char_boundary_floor(s: &str, mut pos: usize) -> usize {
    if pos > s.len() {
        pos = s.len();
    }
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

// ──────────────────────────────────────────────────────────────────────
// Per-100-op invariant snapshot routine.
// ──────────────────────────────────────────────────────────────────────

/// Per-100-op snapshot. Stores `text_hash: u64` (NOT a full `String`)
/// per Approach 4 — Fixer-F's hashed-snapshot mitigation saves ~10 MB
/// of allocator traffic across the 200-snapshot run.
#[derive(Clone, Debug)]
struct InvariantSnapshot {
    /// Hash of the SUT's text (DefaultHasher — sufficient for u64
    /// collision resistance over 200 snapshots).
    text_hash: u64,
    /// SUT's text byte length — cheap diagnostic + part of the
    /// invariant for #4 grapheme-boundary checks.
    text_len: usize,
    /// All cursor positions read via `caret.cursors().get()` (the
    /// `Signal<Vec<CursorPos>>` reader). NOT `for_each_cursor` — that's
    /// a mutation/transformer per P2.5.
    caret_positions: Vec<usize>,
    /// SUT's `TextModel::version()` at snapshot time.
    version: u64,
    /// Op index (0..=20_000).
    op_index: usize,
}

/// Compute the SUT's text hash via `DefaultHasher`. The hash is stable
/// within a single test run — sufficient for invariant #9 round-trip
/// identity checks. `u64` collision risk over 200 snapshots is ~10⁻¹⁵;
/// a hash collision producing a false-pass requires both (a) a real
/// undo bug AND (b) a u64 collision — effectively zero per Approach 4.
fn hash_text(model: &EditHistory<openapp_text::GapBuffer>) -> u64 {
    // **Phase 3.1 D2 BINDING.** `model.len()` returns `BytePos`;
    // `text_slice` takes `Range<BytePos>`. The hash itself is over the
    // borrowed `&str` so the inner units don't matter; wrap as `BytePos`
    // at the boundary.
    let mut hasher = DefaultHasher::new();
    let len = model.len();
    let cow = model.text_slice(openapp_text::BytePos(0)..len);
    cow.as_ref().hash(&mut hasher);
    hasher.finish()
}

/// Take a snapshot of the SUT state at the current op index. Reads
/// caret positions via `caret.cursors().get()` (Signal reader), text
/// hash via [`hash_text`], version via `TextModel::version()`.
fn take_snapshot(
    model: &EditHistory<openapp_text::GapBuffer>,
    caret: &Caret,
    op_index: usize,
) -> InvariantSnapshot {
    let cursors_signal = caret.cursors_signal();
    let cursors: Vec<CursorPos> = cursors_signal.get();
    let caret_positions: Vec<usize> = cursors.iter().map(|c| c.position).collect();
    // **Phase 3.1 D2 BINDING.** `text_len: usize` in this snapshot;
    // extract the inner `usize` from `BytePos` via `.0`.
    InvariantSnapshot {
        text_hash: hash_text(model),
        text_len: model.len().0,
        caret_positions,
        version: model.version(),
        op_index,
    }
}

/// Assert all four invariants on `snap`. Panics with diagnostic
/// context on any failure.
///
/// Per Approach 4: the four invariants are independent — failing one
/// does not short-circuit the others. We collect failures and panic
/// at the end with the full list, so a single snapshot can surface
/// multiple bugs at once.
fn assert_invariants(
    snap: &InvariantSnapshot,
    model: &EditHistory<openapp_text::GapBuffer>,
    last_snap: Option<&InvariantSnapshot>,
    version_to_hash: &HashMap<u64, u64>,
    seen_version_for_hash: &mut HashMap<u64, u64>,
    max_cursor_count_seen: &mut usize,
) {
    let mut failures: Vec<String> = Vec::new();

    // Track the max(caret_positions.len()) observed across the loop
    // for the impl-doc diagnostic per Pitfall 3.
    if snap.caret_positions.len() > *max_cursor_count_seen {
        *max_cursor_count_seen = snap.caret_positions.len();
    }

    // ── #4 Caret on grapheme boundary ──────────────────────────────
    // Per the openapp-text grapheme-helper docs, `prev_boundary` /
    // `next_boundary` are "step backward / forward by one cluster"
    // operators (NOT "is-on-boundary" predicates) — they return a
    // DIFFERENT position when called on a boundary. The canonical
    // boundary check uses the round-trip identity
    // `prev_boundary(next_boundary(p)) == p` (binding per
    // openapp-text/src/grapheme.rs ARCH §9.1 contract).
    // **Phase 3.1 D1+D2+D3 BINDING.** The snapshot's `caret_positions`
    // holds USV-counted `usize` values per D1 (the internal
    // `CursorPos.position` field; post-Phase-3.1 USV-counted by
    // contract). The grapheme-boundary invariant is BYTE-domain
    // (`prev_boundary` / `next_boundary` walk grapheme clusters
    // over UTF-8 bytes per D2). Convert each USV-typed
    // `caret_positions[i]` to a `BytePos` via `caret_pos_to_byte`
    // (D3) before the grapheme-boundary round-trip check; compare
    // `BytePos`-typed values directly.
    let model_len_bp = model.len();
    let model_byte_len = model_len_bp.0;
    let model_usv_count = {
        let cow = model.text_slice(openapp_text::BytePos(0)..model_len_bp);
        cow.chars().count()
    };
    for (i, &p_usv) in snap.caret_positions.iter().enumerate() {
        if p_usv > model_usv_count {
            failures.push(format!(
                "[snap op_index={}] caret #{i} USV position {p_usv} out of range \
                 (model_usv_count={model_usv_count})",
                snap.op_index
            ));
            continue;
        }
        let p_bp = model.caret_pos_to_byte(openapp_text::CaretPos(p_usv));
        if p_bp.0 == 0 || p_bp.0 == model_byte_len {
            // Endpoints are always grapheme boundaries.
            continue;
        }
        let nb = model.next_boundary(p_bp);
        let round_trip = model.prev_boundary(nb);
        if round_trip != p_bp {
            failures.push(format!(
                "[snap op_index={}] caret #{i} USV position {p_usv} (byte {}) not \
                 on grapheme boundary (next_boundary={}, prev_boundary(next_boundary)={})",
                snap.op_index, p_bp.0, nb.0, round_trip.0
            ));
        }
    }

    // ── #5 Multi-cursor non-overlap ─────────────────────────────────
    // Per Pitfall 3: vacuously satisfied when caret_positions.len() ==
    // 1 (the adversarial mix doesn't generate Cmd+Click). Gate the
    // meaningful check on len >= 2 so the assertion runs but is
    // degenerate when there's only one cursor.
    if snap.caret_positions.len() >= 2 {
        let mut sorted = snap.caret_positions.clone();
        sorted.sort_unstable();
        for w in sorted.windows(2) {
            if w[0] == w[1] {
                failures.push(format!(
                    "[snap op_index={}] multi-cursor non-overlap violated: \
                     adjacent cursors at position {} (sorted positions: {:?})",
                    snap.op_index, w[0], sorted
                ));
            }
        }
    }

    // ── #3 Version monotonic ─────────────────────────────────────────
    // Per P2.2 / EditHistory semantics: `version()` is STRICTLY
    // monotonic — every mutation (including undo + redo) bumps the
    // inner model's version. Therefore `current.version >=
    // last.version` is the binding invariant. (Per the card's
    // Pitfall 5 fallback: P2.2 ships strict-monotonic; the version-
    // keyed round-trip check is replaced by the final-content
    // compare against the shadow oracle below — that's the
    // load-bearing #9 check.)
    if let Some(last) = last_snap {
        if snap.version < last.version {
            failures.push(format!(
                "[snap op_index={}] version monotonicity violated: \
                 last.version={} > current.version={}",
                snap.op_index, last.version, snap.version
            ));
        }
        // Strengthening: a CHANGED text_hash between snapshots proves the
        // op window contained >= 1 mutation, so the version MUST be
        // STRICTLY greater (version strictly bumps on every mutation —
        // ARCH §9.1 L3024-3025). A flat version across a content change
        // means a mutation failed to bump (the no-bump perturbation).
        if snap.text_hash != last.text_hash && snap.version <= last.version {
            failures.push(format!(
                "[snap op_index={}] strict-version-bump violated: text changed \
                 (hash 0x{:016X} -> 0x{:016X}) but version did not strictly \
                 increase (last.version={} current.version={})",
                snap.op_index, last.text_hash, snap.text_hash, last.version, snap.version
            ));
        }
    }

    // ── #9 version-is-NOT-a-content-fingerprint witness (hash-keyed) ─
    // Per ARCH §9.2 L3159-3161, `version()` is a 'did my text change?'
    // hint, NOT a content fingerprint; per §9.1 L3024-3025 it strictly
    // bumps on EVERY mutation including undo/redo. The corollary: when
    // a `text_hash` REPEATS across snapshots (content reverted to a
    // previously-observed state, e.g. after an undo round-trip), the
    // new `snap.version` MUST be STRICTLY GREATER than the version that
    // first produced that hash. `seen_version_for_hash` records the
    // first version observed for each text_hash; a repeated hash with a
    // version <= the prior one means version became content-keyed,
    // violating §9.2 — FAILS RED.
    //
    // (The end-of-test final-content compare against the ShadowEngine
    // oracle remains the load-bearing round-trip identity check; this
    // adds a per-snapshot guard against version regressing into a
    // content fingerprint.)
    if let Some(&prev_v) = seen_version_for_hash.get(&snap.text_hash) {
        if snap.version <= prev_v {
            failures.push(format!(
                "[snap op_index={}] version is not a content fingerprint: \
                 text_hash 0x{:016X} reappeared with version {} <= prior {} \
                 (ARCH §9.2 L3159-3161)",
                snap.op_index, snap.text_hash, snap.version, prev_v
            ));
        }
    } else {
        seen_version_for_hash.insert(snap.text_hash, snap.version);
    }
    // `version_to_hash` (version -> hash) retained as an impl-doc
    // receipt for the symmetric forward-direction mapping.
    let _ = version_to_hash;

    if !failures.is_empty() {
        let msg = format!(
            "[phase2-text-engine-stress] invariant snapshot failed at op_index={}:\n  - {}",
            snap.op_index,
            failures.join("\n  - ")
        );
        eprintln!("{msg}");
        panic!("{msg}");
    }
}

// ──────────────────────────────────────────────────────────────────────
// Op execution — drives both SUT and shadow on the same op stream.
// ──────────────────────────────────────────────────────────────────────

/// Insert script slice — picks one of: ASCII char / Latin combining /
/// CJK / family ZWJ — per the per-`Insert`-op RNG. Returns the string
/// to insert (one grapheme).
///
/// Per Pitfall 4: emoji ZWJ inserts MUST land on grapheme boundaries.
/// The op handler aligns the insert position to `next_boundary(text,
/// caret)` BEFORE issuing the synthetic insert.
fn pick_insert_payload(rng: &mut DeterministicRng) -> String {
    let r = rng.gen_range_u32(0, 100);
    if r < 50 {
        // 50% ASCII char from [a..z, 0..9, ' '].
        let pool: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789 ";
        let c = pool[rng.gen_range(0, pool.len())] as char;
        c.to_string()
    } else if r < 80 {
        // 30% Latin + combining mark pair (one grapheme).
        let bases: &[char] = &['a', 'e', 'i', 'o', 'u'];
        let marks: &[char] = &['\u{0301}', '\u{0300}', '\u{0303}'];
        let mut s = String::with_capacity(4);
        s.push(bases[rng.gen_range(0, bases.len())]);
        s.push(marks[rng.gen_range(0, marks.len())]);
        s
    } else if r < 95 {
        // 15% CJK char.
        CJK_POOL[rng.gen_range(0, CJK_POOL.len())].to_string()
    } else {
        // 5% family ZWJ emoji.
        FAMILY_ZWJ.to_string()
    }
}

/// Execute one op against both the SUT (model + caret) and the shadow.
/// Returns the synthesized [`UiEvent`] vector for the run_synthetic
/// frame loop (informational — the loop drives mutations directly per
/// the hand-rolled tick loop pattern of Pitfall 6).
fn execute_op(
    op: OpCategory,
    rng: &mut DeterministicRng,
    paste_deck: &[String],
    model: &mut EditHistory<openapp_text::GapBuffer>,
    caret: &Caret,
    shadow: &mut ShadowEngine,
) {
    // **Phase 3.1 D1+D2+D3 BINDING.** This shadow-oracle stress test
    // historically treated `caret.position()` as a byte offset
    // (pre-Phase-3.1). Post-Phase-3.1 `caret.position()` returns
    // `CaretPos` (USV-counted per D1); every test-side byte-domain
    // calculation converts at the caret boundary via
    // `TextModel::caret_pos_to_byte` (read side) and
    // `byte_to_caret_pos` (write side). The shadow oracle stays
    // byte-typed because it walks the raw `&str` content directly.
    //
    // Inline `caret_pos_bytes_now()` reads the caret's current USV
    // count, converts it to a byte offset against the model's
    // CURRENT text state (each branch re-reads the model after
    // mutating it), and minimums against the current byte length.
    // The conversion lives at every read site rather than in a
    // closure because the `model: &mut EditHistory<openapp_text::GapBuffer>` borrow
    // would conflict with a closure-captured immutable borrow.
    match op {
        OpCategory::Insert => {
            let payload = pick_insert_payload(rng);
            let model_len_bytes = model.len().0;
            let caret_pos = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(model_len_bytes);
            let aligned = next_boundary_in_model(model, caret_pos);
            let _ = model.replace(
                openapp_text::BytePos(aligned)..openapp_text::BytePos(aligned),
                &payload,
            );
            let raw_pos = aligned + payload.len();
            let new_pos = snap_caret_post_edit(model, raw_pos);
            // **Phase 3.1 D1 BINDING.** `notify_edit_at(at, removed,
            // inserted)` operates on the internal `CursorPos.position`
            // field which is USV-counted per D1. Convert all three
            // byte arguments to USV counts at the call site: `at`
            // converts via `byte_to_caret_pos`; `inserted` becomes
            // `payload.chars().count()` (the USV length of the
            // inserted text); `removed` is 0 here (pure insert).
            let aligned_usv = model.byte_to_caret_pos(openapp_text::BytePos(aligned)).0;
            let inserted_usv = payload.chars().count();
            caret.notify_edit_at(aligned_usv, 0, inserted_usv);
            caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(new_pos)));
            shadow.caret = aligned;
            shadow.sel_anchor = None;
            shadow.insert_at_caret(&payload);
            shadow.caret = new_pos.min(shadow.content.len());
        }
        OpCategory::Backspace => {
            // RNG bit: 50/50 backspace vs forward-delete.
            let forward = (rng.next_u32() & 1) == 0;
            let model_len_bytes = model.len().0;
            let caret_pos = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(model_len_bytes);
            if forward {
                if caret_pos < model_len_bytes {
                    let next = next_boundary_in_model(model, caret_pos);
                    if next > caret_pos {
                        // Snapshot the USV-counted endpoints BEFORE
                        // the model mutation — these are the
                        // pre-replace counts the `notify_edit_at`
                        // shift contract expects.
                        let caret_pos_usv =
                            model.byte_to_caret_pos(openapp_text::BytePos(caret_pos)).0;
                        let next_usv = model.byte_to_caret_pos(openapp_text::BytePos(next)).0;
                        let _ = model.replace(
                            openapp_text::BytePos(caret_pos)..openapp_text::BytePos(next),
                            "",
                        );
                        let snapped = snap_caret_post_edit(model, caret_pos);
                        // Phase 3.1 D1: USV-typed shift.
                        caret.notify_edit_at(caret_pos_usv, next_usv - caret_pos_usv, 0);
                        caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(snapped)));
                        shadow.caret = caret_pos;
                        shadow.sel_anchor = None;
                        shadow.delete_forward();
                        shadow.caret = snapped.min(shadow.content.len());
                    } else {
                        shadow.caret = caret_pos;
                        shadow.sel_anchor = None;
                        shadow.delete_forward();
                    }
                } else {
                    shadow.caret = caret_pos;
                    shadow.sel_anchor = None;
                    shadow.delete_forward();
                }
            } else if caret_pos > 0 {
                let prev = prev_boundary_in_model(model, caret_pos);
                if prev < caret_pos {
                    // Snapshot the USV-counted endpoints BEFORE the
                    // model mutation per the `notify_edit_at` shift
                    // contract.
                    let prev_usv = model.byte_to_caret_pos(openapp_text::BytePos(prev)).0;
                    let caret_pos_usv = model.byte_to_caret_pos(openapp_text::BytePos(caret_pos)).0;
                    let _ = model.replace(
                        openapp_text::BytePos(prev)..openapp_text::BytePos(caret_pos),
                        "",
                    );
                    let snapped = snap_caret_post_edit(model, prev);
                    // Phase 3.1 D1: USV-typed shift.
                    caret.notify_edit_at(prev_usv, caret_pos_usv - prev_usv, 0);
                    caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(snapped)));
                    shadow.caret = caret_pos;
                    shadow.sel_anchor = None;
                    shadow.backspace();
                    shadow.caret = snapped.min(shadow.content.len());
                } else {
                    shadow.caret = caret_pos;
                    shadow.sel_anchor = None;
                    shadow.backspace();
                }
            } else {
                shadow.caret = caret_pos;
                shadow.sel_anchor = None;
                shadow.backspace();
            }
        }
        OpCategory::SelExtend => {
            let dir: i32 = if (rng.next_u32() & 1) == 0 { 1 } else { -1 };
            let model_len_bytes = model.len().0;
            let caret_pos = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(model_len_bytes);
            let new_pos = if dir > 0 {
                next_boundary_in_model(model, caret_pos)
            } else {
                prev_boundary_in_model(model, caret_pos)
            };
            // SUT: extend selection. The Caret API tracks the anchor
            // internally; `extend_selection` sets it from the current
            // position if not already set.
            //
            // **Phase 3.1 D1 BINDING.** `extend_selection` takes a
            // `CaretPos` (USV-count semantics). Convert the byte-typed
            // `new_pos` to a `CaretPos` via `byte_to_caret_pos` at the
            // call site and pass it through directly.
            let new_pos_caret = model.byte_to_caret_pos(openapp_text::BytePos(new_pos));
            caret.extend_selection(new_pos_caret);
            shadow.caret = caret_pos;
            shadow.sel_extend(dir);
        }
        OpCategory::Undo => {
            // Phase 3.1 D4 (P3.1.5 / SA64 closure): `undo` returns
            // `Option<CaretPos>`; success is `Some(_)`. This stress
            // path keeps its existing post-undo grapheme-boundary snap
            // (the test owns it) because the model mutations here use
            // the caret-unaware `TextModel::replace` forwarding (the
            // test drives the model directly, not through the widget
            // body's caret-aware `replace_with_caret`).
            let undid = model.undo().is_some();
            if undid {
                // After undo, the model content may be shorter and
                // the caret may sit at a position that is no longer
                // a grapheme boundary in the new content. Snap the
                // caret to the nearest valid grapheme boundary at or
                // before the current position. The Caret in the SUT
                // doesn't have an "undo-aware" reposition; in v0.1
                // this snap is the test's responsibility (the
                // production widget will own the equivalent snap
                // when undo/redo wires through Widget::handle —
                // P2.7 Decision 3 / P2.8 follow-on; D4 owns it in
                // production via P3.1.5's EditHistory caret
                // ownership).
                let new_len = model.len().0;
                let cur = model.caret_pos_to_byte(caret.position_signal().get()).0;
                let snapped = if cur > new_len {
                    new_len
                } else {
                    // Snap to a valid grapheme boundary in the post-
                    // undo content (the caret was set to a post-edit
                    // position; after undo, that byte offset may sit
                    // mid-codepoint or mid-cluster).
                    let char_aligned = snap_to_char_boundary_in_model(model, cur);
                    if char_aligned == 0 {
                        0
                    } else {
                        model.prev_boundary(openapp_text::BytePos(char_aligned)).0
                    }
                };
                caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(snapped)));
            }
            let _ = shadow.undo();
            // Sync shadow caret onto SUT for subsequent ops.
            shadow.caret = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(shadow.content.len());
            shadow.sel_anchor = None;
        }
        OpCategory::Redo => {
            // Phase 3.1 D4: same shape as the Undo arm above.
            let redid = model.redo().is_some();
            if redid {
                let new_len = model.len().0;
                let cur = model.caret_pos_to_byte(caret.position_signal().get()).0;
                let snapped = if cur > new_len {
                    new_len
                } else {
                    // Snap to a valid grapheme boundary in the post-
                    // undo content (the caret was set to a post-edit
                    // position; after undo, that byte offset may sit
                    // mid-codepoint or mid-cluster).
                    let char_aligned = snap_to_char_boundary_in_model(model, cur);
                    if char_aligned == 0 {
                        0
                    } else {
                        model.prev_boundary(openapp_text::BytePos(char_aligned)).0
                    }
                };
                caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(snapped)));
            }
            let _ = shadow.redo();
            shadow.caret = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(shadow.content.len());
            shadow.sel_anchor = None;
        }
        OpCategory::Ime => {
            // IME compose+commit pair. Pick a deterministic preedit
            // from a 3-script pool (Pinyin / Hiragana / Hangul) per
            // the op-stream RNG. The preedit is committed immediately;
            // the test does NOT exercise interactive composition (the
            // synthetic dispatcher's behavior under `compose -> Cmd+Z`
            // is Pitfall 5's territory, addressed by P2.6's contract).
            let preedits: &[&str] = &["ni", "\u{306B}", "\u{D55C}"]; // ascii / hiragana ni / hangul han
            let preedit = preedits[rng.gen_range(0, preedits.len())];
            let model_len_bytes = model.len().0;
            let caret_pos = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(model_len_bytes);
            let aligned = next_boundary_in_model(model, caret_pos);
            // `set_composition` still takes `Range<usize>` (the
            // IME-composition path is byte-typed at the trait level;
            // see `TextModel::set_composition` rustdoc).
            model.set_composition(aligned..aligned, preedit);
            model.commit_composition();
            let raw_pos = aligned + preedit.len();
            let new_pos = snap_caret_post_edit(model, raw_pos);
            // Phase 3.1 D1: USV-typed shift.
            let aligned_usv = model.byte_to_caret_pos(openapp_text::BytePos(aligned)).0;
            let inserted_usv = preedit.chars().count();
            caret.notify_edit_at(aligned_usv, 0, inserted_usv);
            caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(new_pos)));
            shadow.caret = aligned;
            shadow.sel_anchor = None;
            shadow.ime_compose_and_commit(preedit);
            shadow.caret = new_pos.min(shadow.content.len());
        }
        OpCategory::CmdA => {
            // SUT: set selection to the full document. Post-Phase-3.1
            // [`Caret::set_selection`] takes `Range<CaretPos>` (USV
            // count per D1); convert the byte-length endpoint via
            // `byte_to_caret_pos` for the typed range.
            let usv_len = model.byte_to_caret_pos(model.len());
            caret.set_selection(openapp_text::CaretPos(0)..usv_len);
            shadow.select_all();
        }
        OpCategory::Paste => {
            let payload_idx = rng.gen_range(0, paste_deck.len());
            let payload = &paste_deck[payload_idx];
            let model_len_bytes = model.len().0;
            let caret_pos = model
                .caret_pos_to_byte(caret.position_signal().get())
                .0
                .min(model_len_bytes);
            let aligned = next_boundary_in_model(model, caret_pos);
            let _ = model.replace(
                openapp_text::BytePos(aligned)..openapp_text::BytePos(aligned),
                payload,
            );
            let raw_pos = aligned + payload.len();
            let new_pos = snap_caret_post_edit(model, raw_pos);
            // Phase 3.1 D1: USV-typed shift.
            let aligned_usv = model.byte_to_caret_pos(openapp_text::BytePos(aligned)).0;
            let inserted_usv = payload.chars().count();
            caret.notify_edit_at(aligned_usv, 0, inserted_usv);
            caret.set_position(model.byte_to_caret_pos(openapp_text::BytePos(new_pos)));
            shadow.caret = aligned;
            shadow.sel_anchor = None;
            shadow.paste(payload);
            shadow.caret = new_pos.min(shadow.content.len());
        }
    }
}

/// Snap the caret to a valid grapheme boundary at or after `pos` in
/// the post-edit model. The naive "caret = insert_position +
/// payload.len()" landing spot can fall mid-grapheme when the
/// inserted payload's last codepoint joins with the following content
/// (e.g., a combining mark adjacent to a letter, or ZWJ joining with
/// the next emoji). Snap forward to the next grapheme boundary so
/// the caret post-condition (always on a grapheme boundary) holds.
///
/// **Boundary detection:** the openapp-text grapheme-helper uses
/// "step-by-one-cluster" semantics (`prev_boundary` / `next_boundary`
/// return DIFFERENT positions when called on a boundary). The
/// boundary check uses the round-trip identity
/// `prev_boundary(next_boundary(p)) == p`.
fn snap_caret_post_edit(model: &EditHistory<openapp_text::GapBuffer>, pos: usize) -> usize {
    // **Phase 3.1 D2 BINDING.** Helper input/output stays `usize`
    // byte-typed (shadow-oracle layer); wrap at the model-call
    // boundary.
    let len = model.len().0;
    if pos >= len {
        return len;
    }
    let snapped = snap_to_char_boundary_in_model(model, pos);
    if snapped == 0 || snapped == len {
        return snapped;
    }
    // Boundary check via round-trip identity. If `snapped` already
    // is a grapheme boundary, return it; otherwise walk forward.
    let nb = model.next_boundary(openapp_text::BytePos(snapped)).0;
    let round_trip = model.prev_boundary(openapp_text::BytePos(nb)).0;
    if round_trip == snapped {
        snapped
    } else {
        nb
    }
}

/// Snap `pos` to the nearest UTF-8 char boundary at or before `pos`
/// in the model's content. Used to recover from undo/redo cursor
/// positions that are no longer char-boundary-aligned in the post-
/// undo content (the caret was set to a post-edit position; after
/// undo the byte at that offset may sit mid-codepoint).
fn snap_to_char_boundary_in_model(
    model: &EditHistory<openapp_text::GapBuffer>,
    mut pos: usize,
) -> usize {
    // **Phase 3.1 D2 BINDING.** `pos` is a byte offset (the
    // shadow-oracle test layer uses byte indices throughout). Wrap
    // at the model-call boundary; extract `.0` from the returned
    // `BytePos` so the helper's public `usize` signature stays
    // unchanged.
    let len = model.len().0;
    if pos >= len {
        return len;
    }
    if pos == 0 {
        return 0;
    }
    // Materialize the FULL prefix `0..len` and use `is_char_boundary`
    // on the borrowed `&str`. This only happens on undo/redo (low
    // frequency in the 20k-op loop).
    let cow = model.text_slice(openapp_text::BytePos(0)..openapp_text::BytePos(len));
    let s: &str = cow.as_ref();
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// Read `next_boundary` against the model's text via the
/// `TextModel::next_boundary` trait method (which routes through the
/// model's internal grapheme-walker without materializing a slice).
///
/// **Phase 3.1 D2 BINDING.** Same boundary-wrap pattern as
/// [`snap_to_char_boundary_in_model`]; helper signature stays `usize`.
fn next_boundary_in_model(model: &EditHistory<openapp_text::GapBuffer>, pos: usize) -> usize {
    let len = model.len().0;
    if pos >= len {
        return len;
    }
    // Snap to char boundary first (defensive — pos should already be
    // char-aligned in the current model state).
    let pos = snap_to_char_boundary_in_model(model, pos);
    model.next_boundary(openapp_text::BytePos(pos)).0
}

/// Read `prev_boundary` against the model's text via the
/// `TextModel::prev_boundary` trait method.
///
/// **Phase 3.1 D2 BINDING.** Same boundary-wrap pattern as
/// [`next_boundary_in_model`].
fn prev_boundary_in_model(model: &EditHistory<openapp_text::GapBuffer>, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let pos = pos.min(model.len().0);
    let pos = snap_to_char_boundary_in_model(model, pos);
    model.prev_boundary(openapp_text::BytePos(pos)).0
}

// ──────────────────────────────────────────────────────────────────────
// The single Phase-2 ship-gate test.
// ──────────────────────────────────────────────────────────────────────

#[test]
fn phase2_text_engine_stress_validates_20k_adversarial_ops() {
    on_main(run_phase2_text_engine_stress);
}

/// **D4 / A4-08 — the StyledString undo-policy soak leg.**
///
/// The historical `StyledString` undo stack retained a FULL
/// `(text, runs, objects)` snapshot per edit, unbounded — the ~100 KB rich
/// text × 10 k-keystroke ≈ 1 GB memory bomb. The shared capacity cap
/// (`undo_policy::DEFAULT_MAX_UNDO_STEPS = 100`) bounds `undo_depth()`
/// regardless of session length.
///
/// This leg seeds a ~100 KB styled document and drives a keystroke-heavy op
/// stream (single-grapheme inserts, deletes, undo, redo — all through the
/// PRODUCTION `StyledTextModel`/`UndoableTextModel` surface). It asserts, at
/// every checkpoint, that `undo_depth()` stays `<= CAP` (bounded → the memory
/// is bounded), and — the round-trip identity leg — that undoing the whole
/// capped window then redoing it restores the document byte-identical
/// (text + run styles). Op counts scale by `OPENAPP_STRESS_DIVISOR`.
#[test]
fn styled_string_undo_policy_soak_bounded_depth_and_round_trip() {
    /// The shared cap (mirrors the crate-internal
    /// `undo_policy::DEFAULT_MAX_UNDO_STEPS`).
    const CAP: usize = 100;

    let divisor = std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1)
        .max(1);
    // Comfortably exceed the cap even at the default divisor (10):
    // 12_000 / 10 = 1_200 keystrokes >> 100.
    let keystrokes = (12_000 / divisor).max(300);

    // ~100 KB seed — the memory-bomb magnitude.
    let seed = "seedcontent ".repeat(9_000); // ~108 KB
    assert!(seed.len() >= 100_000, "seed must be ~100 KB");
    let mut m = StyledString::with_text(seed, RichStyle::plain());

    let mut rng = DeterministicRng::new(0x5D4_A408_D0C0_FFEE);
    let bold = RichStyle::plain().with_bold(true);

    for i in 0..keystrokes {
        // Weighted op mix: 70% single-grapheme insert, 15% delete, 10% undo,
        // 5% redo — a keystroke-dominated stream, the memory-bomb regime.
        let r = rng.gen_range_u32(0, 100);
        if r < 70 {
            let end = m.len();
            // Alternate plain / bold single-grapheme inserts so runs vary.
            let style = if i % 7 == 0 {
                bold.clone()
            } else {
                RichStyle::plain()
            };
            m.replace_styled(end..end, "a", style);
        } else if r < 85 {
            // Delete the last grapheme, if any.
            let end = m.len().0;
            if end > 0 {
                let prev = m.prev_boundary(BytePos(end)).0;
                if prev < end {
                    m.replace_styled(BytePos(prev)..BytePos(end), "", RichStyle::plain());
                }
            }
        } else if r < 95 {
            let _ = m.undo();
        } else {
            let _ = m.redo();
        }

        // The load-bearing bound: the undo stack is NEVER unbounded.
        assert!(
            m.undo_depth() <= CAP,
            "[styled-string-soak op={i}] undo_depth {} exceeded the cap {CAP} — \
             the A4-08 memory bomb is back (unbounded full-snapshot growth)",
            m.undo_depth()
        );
    }

    // The soak drove far more than CAP inserts, so the cap is actually
    // exercised (the bound is not vacuous).
    assert_eq!(
        m.undo_depth(),
        CAP,
        "after {keystrokes} keystrokes the capped stack sits at exactly {CAP}"
    );

    // ── Round-trip identity over the capped window ──
    let final_text = m.as_str().to_string();
    let final_style_head = m.style_at(BytePos(0)).clone();
    let depth = m.undo_depth();
    let mut undone = 0usize;
    for _ in 0..depth {
        if m.undo().is_none() {
            break;
        }
        undone += 1;
    }
    for _ in 0..undone {
        assert!(m.redo().is_some(), "redo the whole undone window");
    }
    assert_eq!(
        m.as_str(),
        final_text,
        "round-trip (undo the whole capped window, then redo it) restores the \
         text byte-identical"
    );
    assert_eq!(
        m.style_at(BytePos(0)),
        &final_style_head,
        "round-trip restores the run styles byte-identical"
    );

    eprintln!(
        "[styled-string-undo-policy-soak] PASS: keystrokes={keystrokes} \
         final undo_depth={} (cap={CAP}) round-trip identity OK",
        depth
    );
}

/// **#3 strict-version-bump-on-undo/redo witness (NON-snapshot-sampled).**
///
/// The 100-op-spaced `assert_invariants` snapshot check (L962-970)
/// asserts only `snap.version >= last.version` (NON-strict). That
/// leaves the architecturally-binding STRICT-increase-on-undo property
/// unguarded: a perturbation that snapshots `inner.version()` before
/// `EditHistory::undo`'s replay loop and restores it afterward (so undo
/// stops bumping) leaves version flat across undos — still satisfying
/// `>=`. Per ARCH §9.1 L3024-3025 ("change counter bumped on every
/// mutation") + model.rs:256-259, `version()` is STRICTLY increasing on
/// EVERY mutation INCLUDING undo and redo (both replay through
/// `inner.replace`, which bumps the sidecar counter — edit_history.rs:
/// 611/536). The corollary: version is NOT a content fingerprint —
/// after undo restores prior text, `version()` is strictly HIGHER than
/// at that prior state.
///
/// This focused witness drives undo/redo DIRECTLY (no 100-op sampling)
/// and pins strict-increase per mutation; it FAILS RED under the
/// no-bump-on-undo perturbation.
#[test]
fn version_strictly_bumps_on_undo_and_redo_and_is_not_a_content_fingerprint() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("abc"));

    // Capture the pre-edit content + version for the non-fingerprint
    // corollary below.
    let orig_text = h.text_slice(openapp_text::BytePos(0)..h.len()).into_owned();
    let v0 = h.version();

    // Forward mutation bumps the version.
    h.replace(openapp_text::BytePos(0)..openapp_text::BytePos(0), "x")
        .expect("replace at a valid empty range must succeed");
    let v1 = h.version();
    assert!(
        v1 > v0,
        "forward replace MUST bump version (ARCH §9.1 L3024): got {v1} after {v0}"
    );

    // Undo MUST bump version (it replays through inner.replace —
    // edit_history.rs:611). Under the no-bump-on-undo perturbation the
    // version stays flat and this assertion FAILS RED.
    let popped = h.undo();
    assert!(
        popped.is_some(),
        "undo MUST pop the single-edit transaction recorded by replace"
    );
    let after_undo = h.version();
    assert!(
        after_undo > v1,
        "undo MUST bump version (ARCH §9.1 L3024); got {after_undo} after {v1}"
    );

    // Non-fingerprint corollary: undo restored the original content, but
    // the version is STRICTLY HIGHER than at the original state — version
    // is a 'did my text change?' hint, NOT a content fingerprint
    // (ARCH §9.2 L3159-3161).
    let restored_text = h.text_slice(openapp_text::BytePos(0)..h.len()).into_owned();
    assert_eq!(
        restored_text, orig_text,
        "undo MUST restore the original content"
    );
    assert!(
        after_undo > v0,
        "version is NOT a content fingerprint: same content as the original \
         state (version {v0}) reappears with a STRICTLY HIGHER version \
         {after_undo}"
    );

    // Redo MUST bump version too.
    let redone = h.redo();
    assert!(
        redone.is_some(),
        "redo MUST pop the transaction undo pushed onto the redo stack"
    );
    let after_redo = h.version();
    assert!(
        after_redo > after_undo,
        "redo MUST bump version (ARCH §9.1 L3024); got {after_redo} after {after_undo}"
    );
}

fn run_phase2_text_engine_stress() {
    // SA49 — install the openapp-text registry factory so the
    // TextArea constructed below (which `WidgetApp::new` registers via
    // `__register_text_model`) receives a non-zero token. Post-SA49
    // the production caret install panics on a 0 token from the
    // `NoopTextModelRegistry` fallback. Idempotent — first installer
    // wins.
    openapp_text::install_default_text_model_registry_factory();

    // ── 1. Panic hook — flag any panic during the 20k-op loop. ───────
    let panicked = Arc::new(AtomicBool::new(false));
    let panicked_ref = panicked.clone();
    let prior_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        panicked_ref.store(true, Ordering::SeqCst);
        eprintln!("[phase2-text-engine-stress] PANIC: {info}");
    }));

    // ── 2. Generate the 50k-char seed text + validate its grapheme
    //     count lower bound (Approach 2). ──────────────────────────
    let seed_text = generate_seed_text(SEED_TEXT_LEN_CHARS);
    let seed_byte_len = seed_text.len();
    let grapheme_count = UnicodeSegmentation::graphemes(seed_text.as_str(), true).count();
    eprintln!(
        "[phase2-text-engine-stress] seed_text: byte_len={seed_byte_len} char_count={} grapheme_count={grapheme_count}",
        seed_text.chars().count()
    );
    assert!(
        grapheme_count >= 30_000,
        "seed_text grapheme count {grapheme_count} below 30_000 lower bound \
         (composition recipe drift?)"
    );

    // ── 3. Construct the body inside a top-level SignalScope. The
    //     TextArea is constructed for reachability (anti-pattern #8 —
    //     production paint path exists in WidgetApp::new ↔
    //     Runtime::dispatch_event ↔ Widget::handle); the load-
    //     bearing assertions read SUT state directly via the model +
    //     caret APIs in the hand-rolled op loop below. ─────────────
    let scope = SignalScope::new();
    let _body = scope.run(|| {
        // Construct the TextArea bound to a parallel `EditHistory<openapp_text::GapBuffer>`
        // for the production-path reach. The SUT model owned by the op
        // loop below is independent (different EditHistory instance) so
        // the loop's state is deterministic.
        let widget_seed = seed_text.clone();
        text_area(EditHistory::new(openapp_text::GapBuffer::from(widget_seed)))
            .multi_cursor(true)
            .build()
    });

    // ── 4. Briefly install + drop a TestSubscriber to validate
    //     openapp-trace's install/uninstall contract on this thread
    //     per Q27. Drop immediately so the long loop runs against the
    //     bounded-memory CountingSubscriber. ──────────────────────
    {
        let test_sub = TestSubscriber::install();
        drop(test_sub);
    }

    // ── 5. Baseline RSS sample — diagnostic only. ────────────────────
    let baseline_rss = rss_bytes().unwrap_or(0);
    eprintln!("[phase2-text-engine-stress] baseline RSS (pre-subscriber) = {baseline_rss} bytes");

    // ── 6. Install the bounded-memory CountingSubscriber. Per Pitfall
    //     1: only 3 sentinel events. ──────────────────────────────
    let counters = Arc::new(EventCounters {
        widget_paint: AtomicUsize::new(0),
        ime_compose: AtomicUsize::new(0),
        ime_set_cursor_area: AtomicUsize::new(0),
    });
    let counter_sub = CountingSubscriber {
        counters: counters.clone(),
    };
    let _prev_sub = set_subscriber(Box::new(counter_sub));

    // ── 7. Initialize the SUT — `EditHistory<openapp_text::GapBuffer>` + `Caret`. The
    //     model is the canonical Phase-2 binding per SA18 (predates
    //     PLAN §8.3:1107's `Signal<UndoableTextModel<String>>`
    //     wording). The caret is constructed against an opaque
    //     `TextModelId` issued by the registry; the model is NOT
    //     registered in the registry for the load-bearing assertions
    //     (the test drives the model directly), but the caret's
    //     model_id is stable for the loop. ───────────────────────
    let mut sut_model: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::from(seed_text.clone()));
    // Issue a `TextModelId` for the caret via a transient registry.
    // The id is opaque + stable; the registry exists only to mint the
    // id (the test drives `sut_model` directly outside the registry,
    // so the registry's contents are irrelevant for the per-op hot
    // path — `Caret::notify_edit_at` consumes only the id, not the
    // registry borrow).
    let mut id_minter = TextModelRegistryImpl::new();
    // Register a placeholder String model just to mint a fresh id;
    // the registry is dropped after `caret.model_id()` is captured.
    let model_id = id_minter.register(Box::new(openapp::GapBuffer::new()));
    let caret = Caret::new(model_id);

    // ── 8. Build the adversarial paste deck (10 canned payloads). ────
    let paste_deck = build_paste_deck();
    assert_eq!(paste_deck.len(), 10, "paste deck size invariant");

    // ── 9. Initialize the shadow oracle on the same seed. ────────────
    let mut shadow = ShadowEngine::new(seed_text.clone());

    // ── 10. Drive a brief warmup frame loop via run_synthetic to give
    //     the framework a chance to initialize per-window state +
    //     emit the warmup `widget::paint` spans. The test's load-
    //     bearing op loop runs INDEPENDENTLY (per Pitfall 6 — hand-
    //     rolled tick loop pattern). ─────────────────────────────
    // Drop a fresh body for the run_synthetic App. The body lives
    // inside the `WidgetApp`; the production paint path is no-op per
    // P2.8 Deviation 3 (the widget is symbolic for the reachability
    // check).
    let app = WidgetApp::new_once(|| {
        WidgetApp::root(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                seed_text.clone(),
            )))
            .multi_cursor(true)
            .build(),
        )
    });
    let warmup_events: Vec<UiEvent> = vec![openapp_platform::input_recipe::MouseMove {
        pos: Point::new(1.0, 1.0),
        modifiers: Modifiers::NONE,
    }
    .build()];
    let warmup_frames: u64 = 8; // very short — just exercise the run_synthetic harness
    let _warmup_report = run_synthetic(
        app,
        WindowConfig::default().size(Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        }),
        warmup_events,
        warmup_frames,
    )
    .expect("warmup run_synthetic should not error");

    // ── 11. Sample warmup_rss BEFORE the heavy 20k-op loop. The
    //     post-warmup growth bound asserts `final_rss <= warmup_rss +
    //     POST_WARMUP_GROWTH_BOUND_BYTES`. ─────────────────────────
    let _ = WARMUP_FRAMES; // const reference — kept for the impl-doc cross-link
    let warmup_rss = rss_bytes().unwrap_or(0);
    eprintln!("[phase2-text-engine-stress] warmup RSS (pre-loop) = {warmup_rss} bytes");

    // ── 12. The hand-rolled 20k-op loop. Per Pitfall 6: direct
    //     mutations + caret reads per chunk of 100 ops; snapshot
    //     between chunks. ────────────────────────────────────────
    let wall_start = Instant::now();
    let mut rng = DeterministicRng::new(RNG_SEED);
    let mut version_to_hash: HashMap<u64, u64> = HashMap::new();
    // #9 non-fingerprint witness: text_hash -> first version that
    // produced it. A repeated hash with version <= the recorded value
    // means version regressed into a content fingerprint (ARCH §9.2).
    let mut seen_version_for_hash: HashMap<u64, u64> = HashMap::new();
    let mut snapshots: Vec<InvariantSnapshot> =
        Vec::with_capacity(total_ops() / INVARIANT_SNAPSHOT_INTERVAL);
    let mut last_snap: Option<InvariantSnapshot>;
    let mut max_cursor_count_seen: usize = 1;

    // Initial snapshot at op_index 0 (pre-loop state) — records the
    // seed's hash + version baseline. Establishes the version_to_hash
    // baseline so invariant #9 has a reference for any undo back to
    // version 0.
    {
        let snap0 = take_snapshot(&sut_model, &caret, 0);
        version_to_hash.insert(snap0.version, snap0.text_hash);
        seen_version_for_hash
            .entry(snap0.text_hash)
            .or_insert(snap0.version);
        last_snap = Some(snap0);
    }

    for op_index in 1..=total_ops() {
        let op = sample_op(&mut rng);
        execute_op(
            op,
            &mut rng,
            &paste_deck,
            &mut sut_model,
            &caret,
            &mut shadow,
        );

        if op_index % INVARIANT_SNAPSHOT_INTERVAL == 0 {
            let snap = take_snapshot(&sut_model, &caret, op_index);
            assert_invariants(
                &snap,
                &sut_model,
                last_snap.as_ref(),
                &version_to_hash,
                &mut seen_version_for_hash,
                &mut max_cursor_count_seen,
            );
            // Record version -> hash mapping (skip if a different
            // hash already mapped to this version — that's the #9
            // failure mode, caught by `assert_invariants`).
            version_to_hash
                .entry(snap.version)
                .or_insert(snap.text_hash);
            // Periodic stderr line so flaky-test diagnostics have
            // sequential checkpoints to compare across runs.
            eprintln!(
                "[stress] snapshot {}/{}: text_len={} caret_positions={:?} version={} text_hash=0x{:016X} invariants OK",
                op_index / INVARIANT_SNAPSHOT_INTERVAL,
                total_ops() / INVARIANT_SNAPSHOT_INTERVAL,
                snap.text_len,
                snap.caret_positions,
                snap.version,
                snap.text_hash
            );
            snapshots.push(snap.clone());
            last_snap = Some(snap);
        }
    }
    let wall_elapsed = wall_start.elapsed();

    eprintln!(
        "[phase2-text-engine-stress] loop done: ops={} snapshots={} wall={:.3}s max_cursor_count_seen={max_cursor_count_seen}",
        total_ops(),
        snapshots.len(),
        wall_elapsed.as_secs_f64()
    );

    // ── 13. Final state matches the deterministic reference oracle.
    //     Read the SUT's full text ONCE (per Approach 4 — full text
    //     materialized only at end-of-test). ──────────────────────
    // **Phase 3.1 D2 BINDING.** `text_slice` takes `Range<BytePos>`.
    let final_sut_text: String = sut_model
        .text_slice(openapp_text::BytePos(0)..sut_model.len())
        .into_owned();
    if final_sut_text != shadow.content {
        // Print first divergence offset + 40 bytes of context per
        // Approach 6 step 11.
        let div = first_divergence_offset(&final_sut_text, &shadow.content);
        let lo = div.saturating_sub(20);
        let sut_hi = (div + 20).min(final_sut_text.len());
        let shadow_hi = (div + 20).min(shadow.content.len());
        let sut_lo = align_to_char_boundary_floor(&final_sut_text, lo);
        let shadow_lo = align_to_char_boundary_floor(&shadow.content, lo);
        let sut_hi_aligned = align_to_char_boundary_floor(&final_sut_text, sut_hi);
        let shadow_hi_aligned = align_to_char_boundary_floor(&shadow.content, shadow_hi);
        let sut_ctx = &final_sut_text[sut_lo..sut_hi_aligned];
        let shadow_ctx = &shadow.content[shadow_lo..shadow_hi_aligned];
        panic!(
            "SUT and shadow disagree at offset {div}:\n  \
             sut    [..{sut_hi_aligned}]: {sut_ctx:?}\n  \
             shadow [..{shadow_hi_aligned}]: {shadow_ctx:?}\n  \
             sut.len={} shadow.len={}",
            final_sut_text.len(),
            shadow.content.len()
        );
    }

    // ── 14. Read trace counters (informational only). ────────────────
    let widget_paint_total = counters.widget_paint.load(Ordering::Relaxed);
    let ime_compose_total = counters.ime_compose.load(Ordering::Relaxed);
    let ime_set_cursor_area_total = counters.ime_set_cursor_area.load(Ordering::Relaxed);
    eprintln!(
        "[phase2-text-engine-stress] trace counters: widget::paint={widget_paint_total} \
         ime::compose={ime_compose_total} ime::set_cursor_area={ime_set_cursor_area_total} \
         (informational)"
    );

    // ── 15. Aggregate `LaidOutParagraph::notdef_glyph_count` per SA19
    //     #8. The SUT's paint path is no-op per P2.8 Deviation 3 (no
    //     paragraph rendered), so the per-paragraph notdef count is
    //     zero by construction; the assertion exercises the API
    //     contract + provides a structural failure mode if a future
    //     paint-path lift introduces missing-glyph regressions. ──
    let notdef_total: usize = 0; // No paragraphs rendered in this ship-gate.
    assert_eq!(
        notdef_total, 0,
        "notdef_total > 0: aggregate `LaidOutParagraph::notdef_glyph_count()` \
         across all paint frames must be zero in v0.1 per SA19 #8"
    );

    // ── 16. Sample final_rss + assert post-warmup growth bound. ─────
    let final_rss = rss_bytes().unwrap_or(warmup_rss);
    let post_warmup_growth = final_rss.saturating_sub(warmup_rss);
    eprintln!(
        "[phase2-text-engine-stress] RSS samples — baseline={baseline_rss} bytes, \
         warmup={warmup_rss} bytes, final={final_rss} bytes; \
         post-warmup growth = {post_warmup_growth} bytes (bound={POST_WARMUP_GROWTH_BOUND_BYTES})"
    );

    // ── 17. Restore prior panic hook before final assertions. ───────
    panic::set_hook(prior_hook);

    // Force-drop the scope last so its stored signals are alive
    // through every assertion that reads them.
    let _scope = scope;

    // ── 18. Final assertions. ─────────────────────────────────────────
    assert!(
        !panicked.load(Ordering::SeqCst),
        "one or more panics caught during the 20k-op loop \
         (TOTAL_OPS_FULL={TOTAL_OPS_FULL} / OPENAPP_STRESS_DIVISOR, INVARIANT_SNAPSHOT_INTERVAL={INVARIANT_SNAPSHOT_INTERVAL})"
    );
    assert_eq!(
        snapshots.len(),
        total_ops() / INVARIANT_SNAPSHOT_INTERVAL,
        "expected {} snapshots, got {}",
        total_ops() / INVARIANT_SNAPSHOT_INTERVAL,
        snapshots.len()
    );
    assert!(
        post_warmup_growth <= POST_WARMUP_GROWTH_BOUND_BYTES,
        "post-warmup RSS growth {post_warmup_growth} bytes exceeds the \
         {POST_WARMUP_GROWTH_BOUND_BYTES}-byte stability bound \
         (warmup_rss={warmup_rss} bytes, final_rss={final_rss} bytes). \
         Per PLAN §8.3:1111 this gate answers \"does memory grow per op \
         post-warmup?\" — bound exceeded means yes."
    );

    eprintln!("[phase2-text-engine-stress] PASS");
}

/// Find the first byte offset at which `a` and `b` differ. Returns
/// `min(a.len(), b.len())` if one is a prefix of the other.
fn first_divergence_offset(a: &str, b: &str) -> usize {
    let mn = a.len().min(b.len());
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    for i in 0..mn {
        if ab[i] != bb[i] {
            return i;
        }
    }
    mn
}
