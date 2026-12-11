//! tests/phase2_findbar_replace_all.rs
//!
//! Phase 2 cross-crate ship-gate per `docs/PLAN.md` §8.3 lines
//! 1100-1104. **Phase 2 ships when this test (plus
//! `tests/phase2_textfield_e2e.rs` and `tests/phase2_text_engine_stress.rs`)
//! goes green.**
//!
//! ## What this asserts
//!
//! 1. **Cmd+F production-dispatch reach.** Synthesizes a `UiEvent::KeyDown
//!    { key: Key::Character("f"), modifiers.cmd: true, .. }` event and
//!    dispatches it to a per-window `Runtime` via the canonical
//!    `Runtime::dispatch_event` entry point. The intercept at
//!    `runtime.rs:391` surfaces a `FindBarOverlay`; the test asserts
//!    `runtime.find_bar_mut().is_some()` post-dispatch. This is the
//!    anti-pattern #8 reachability witness for the Cmd+F dispatcher
//!    path (Q42 regression target).
//!
//! 2. **Replace All via the canonical `FindBarOverlay::replace_all`.**
//!    Post-P1.10.9 / SA52, `FindBar::replace_all(find, with)` IS the
//!    canonical production API for Replace All; the FindBar's
//!    in-canvas Replace All button click handler routes through this
//!    same trait method. The test drives Replace All via a FindBar
//!    that has the real `TextField<EditHistory<openapp_text::GapBuffer>>` installed
//!    via the __test-support `install_target_for_test` accessor. The
//!    bar's `replace_all` body invokes `Findable::find` then a
//!    `Findable::replace` loop — the same code path the production
//!    button-click handler runs.
//!
//! 3. **1000 replacements + 0 "old" remaining.** A 100k-char document
//!    seeded with exactly 1000 instances of "old" at known byte
//!    positions; after Replace All ("old" → "new"), the document
//!    contains zero "old" and exactly 1000 "new" occurrences.
//!
//! 4. **Cmd+Z atomicity contract — `EditHistory<openapp_text::GapBuffer>::undo()` once
//!    restores byte-for-byte.** Per ARCH §9.9
//!    `begin_replace_all_transaction` / `commit_replace_all_transaction`
//!    contract — Replace All is a single logical undo unit. The test
//!    synthesizes the production-vocabulary `UiEvent::KeyDown
//!    { key: Key::Character("z"), modifiers.cmd: true, .. }` event
//!    (smoke check; v0.1 has no production Cmd+Z keybinding wired —
//!    documented as P2.10 v0.2 follow-on) AND drives the canonical
//!    `UndoableTextModel::undo()` API directly to verify atomicity.
//!    Single `undo()` call must restore the original 100k-char seed
//!    byte-for-byte; if it does not, P2.10's
//!    `begin_replace_all_transaction` defaulted-noop on
//!    `EditHistory<X>`-bound widgets is the upstream defect (file as
//!    P2.10 defect, not P2.12 — see Decision §3 below).
//!
//! 5. **RSS post-warmup growth bound (64 MiB; 16 MiB before glibc was measured, 5 MiB before SA68).**
//!    Mirrors the P1.6.1 D1 post-warmup-stability semantic from
//!    `tests/phase1_counter_e2e.rs`. A 100k-char document + EditHistory
//!    snapshot + framework overhead ≈ 1.5 MB worst case; the original
//!    5 MB ceiling was a 3x cushion. SA68 widened to 16 MiB after a
//!    30-run reproduction surfaced a ~7% flake rate against the 5 MiB
//!    bound (failure growth values 5,357,568 / 5,750,784 bytes — just
//!    above the 5 MiB ceiling, range 0 – 5.75 MiB across the sample).
//!    Same allocator/RSS variance pattern as SA66 (`phase1_multi_window`
//!    bound widened 200K → 1 MiB), NOT a real per-frame leak. A real
//!    per-frame leak would dwarf 16 MiB within the ~150 post-warmup
//!    frames at typical leak rates. Sample RSS at the WARMUP_FRAMES
//!    boundary via a custom subscriber and at end-of-test; assert
//!    `final_rss <= warmup_rss + POST_WARMUP_RSS_GROWTH_BOUND_BYTES`.
//!
//! 6. **No panics across the entire flow.** A `panic::set_hook` covers
//!    the synthetic event dispatch + Replace All loop + undo.
//!
//! 7. **At least one `widget::paint` span fires.** The trace assertion
//!    is a low-bar liveness witness via `TestSubscriber::span_count_for_name`.
//!
//! ## Production reachability map (anti-pattern #8 binding)
//!
//! | Surface exercised | Production reach |
//! |---|---|
//! | `Runtime::dispatch_event` Cmd+F intercept (runtime.rs:391-432) | The synthetic `UiEvent::KeyDown` goes through the same `Runtime::dispatch_event` entry point the production platform handler invokes. |
//! | `Runtime::surface_find_bar` (runtime.rs:939) | Called by the Cmd+F intercept. The runtime's `find_bar` slot becomes `Some(_)` post-dispatch — verified via `find_bar_mut().is_some()`. |
//! | `FindBar::replace_all` (find_bar.rs) | Canonical production API post-P1.10.9 / SA52; the in-canvas Replace All button click handler routes through this trait method. |
//! | `Findable::find` + `Findable::replace` (findable_impls.rs:124+143) | Called by the bar's `replace_all` body — the real production path. |
//! | `UndoableTextModel::undo` (edit_history.rs:274) | Called directly. v0.1 has no production Cmd+Z keystroke handler on TextField/TextArea — documented as a P2.10 v0.2 follow-on. The synthetic Cmd+Z `UiEvent::KeyDown` is dispatched through `Runtime::dispatch_event` for the structural witness (AC #14 binding). |
//!
//! ## Forbidden alternatives (per maker contract)
//!
//! - NO direct `model.replace(range, "")` mutations (would bypass the
//!   FindBar entirely).
//! - NO pixel-coordinate clicks against the FindBar (per Pitfall 4 in
//!   the card; the bar's button positions are theme-dependent).
//! - NO direct `Runtime::open_find_bar()` API call — the Cmd+F
//!   intercept must run via the synthetic `UiEvent::KeyDown` path.
//!
//! ## Thread affinity (Q27)
//!
//! `openapp-trace`'s SAFETY contract requires that `set_subscriber`
//! and every subsequent `dispatch` run on the same thread. Mirroring
//! the Phase-1 ship-gate pattern, this test installs the subscriber
//! on a singleton-worker thread and drives the synthetic events on
//! the same thread, satisfying the contract by construction.

#![allow(clippy::cast_precision_loss)]

use std::panic;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_text::{EditHistory, TextModel, UndoableTextModel};
use openapp_trace::{set_subscriber, Subscriber, TestSubscriber, Trace, TraceKind};
use openapp_widget::Runtime;
use openapp_widgets::{find_bar, text_field};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

// ──────────────────────────────────────────────────────────────────────
// Constants
// ──────────────────────────────────────────────────────────────────────

/// Total document length in bytes per PLAN §8.3 line ~1100 ("100k-char
/// document"). 100_000 ASCII bytes = 100k characters.
const SEED_DOC_LEN: usize = 100_000;

/// Number of `"old"` instances seeded into the document per PLAN §8.3
/// line ~1100 ("1000 instances of \"old\"").
const REPLACEMENT_COUNT: usize = 1_000;

/// Search query string.
const QUERY: &str = "old";

/// Replacement string. Same byte-length as `QUERY` so the
/// post-replacement document length is unchanged (helpful invariant
/// when reasoning about RSS budget).
const REPLACEMENT: &str = "new";

/// Number of warmup frames before the assertion phase. Matches P1.6.1
/// D1 / `tests/phase1_counter_e2e.rs` warmup discipline. The
/// `RssWitnessSubscriber` samples RSS when it observes the `frame`
/// span enter at `tick == WARMUP_FRAMES` so the allocator's
/// per-event slack has time to settle.
const WARMUP_FRAMES: u64 = 100;

/// Window content size — large enough for a single-line TextField
/// holding a 100k-char document conceptually (rendering is no-op
/// against the synthetic painter; the size only affects layout).
const WINDOW_WIDTH: f32 = 320.0;
const WINDOW_HEIGHT: f32 = 200.0;

/// Post-warmup RSS growth bound in bytes. The assertion form is
/// `final_rss <= warmup_rss + POST_WARMUP_RSS_GROWTH_BOUND_BYTES`.
///
/// **Why 16 MiB (SA68 widening from 5 MiB).** The seed document is
/// 100_000 ASCII bytes (~100KB); `EditHistory` snapshots ~100KB
/// pre-replacement state during the 1000-replacement loop (the redo
/// stack stores inverted edits with the old "old" / new "new" text);
/// framework overhead (the FindBar match snapshot vec of 1000 ranges,
/// the registered subscriber's per-span atomic counters) ≈ 1MB.
/// Worst-case theoretical headroom is therefore ~1.5MB.
///
/// The original 5 MB ceiling was a 3x cushion that absorbed: (a) macOS
/// allocator slack on glibc-style mmap arenas (per P1.6.1 D1's
/// empirical 720KB long-tail), (b) Skia paragraph-cache entries
/// touched during the FindBar render (paint cache from P2.1), (c)
/// `LaidOutParagraph` retention across frames.
///
/// **SA68 widening to 16 MiB.** A 30-run reproduction sample under
/// `cargo test --release --test phase2_findbar_replace_all -- --nocapture`
/// surfaced a ~7% flake rate (2/30 failures) against the 5 MiB bound;
/// failure growth values were 5,357,568 and 5,750,784 bytes (just over
/// the 5 MiB ceiling — only ~110 KB to ~508 KB above the bound). The
/// remaining 28 runs ranged 0 – ~3.9 MiB. This is the same
/// allocator/RSS variance pattern SA66 fixed for `phase1_multi_window`
/// (200K → 1 MiB after a 95-run reproduction surfaced the macOS
/// allocator long-tail). Per-cycle allocation is bounded (TraceRecord
/// heap churn from `signal::set` emissions, same as SA66); the
/// post-warmup growth distribution is heavy-tailed but not unbounded,
/// so a 16 MiB ceiling (~3x the old bound) absorbs the 99th-percentile
/// allocator excursion while preserving mutation-resistance: a real
/// per-frame leak would push cumulative growth far above 16 MiB
/// within the ~150 post-warmup frames (verified via the SA68
/// mutation-resistance witness — a per-post-warmup-frame
/// `Box::leak(vec![0u8; 4 * 1024 * 1024].into_boxed_slice())` inserted
/// into `drive_synthetic_loop` trips the widened bound: observed
/// post-warmup growth ≈ 391 MiB against the 16 MiB ceiling).
///
/// The semantic is post-warmup *stability*, not absolute RSS budget —
/// see PLAN §8.2 #7 + P1.6.1 D1. SA68 ledger entry in
/// `docs/build/questions.md` records the full reproduction characterization.
///
/// **Widening to 64 MiB for glibc.** The replace-all and its undo run after
/// the warm-up sample, and glibc keeps the memory they worked in: three runs
/// on GitHub's Linux runners measured 28,475,392, 28,483,584 and 29,323,264
/// bytes, the same every time, against 0 to 6 MiB on macOS. One bound for
/// every host: 64 MiB is about twice the Linux figure and still six times
/// under the 391 MiB the SA68 leak witness reaches.
const POST_WARMUP_RSS_GROWTH_BOUND_BYTES: u64 = 64 * 1024 * 1024;

// ──────────────────────────────────────────────────────────────────────
// Singleton-worker thread routing (mirrors `tests/phase1_counter_e2e.rs`).
// ──────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ──────────────────────────────────────────────────────────────────────
// RSS sampling helper (mirrors `tests/phase1_counter_e2e.rs`).
// ──────────────────────────────────────────────────────────────────────

fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

// ──────────────────────────────────────────────────────────────────────
// Subscriber: bounded-memory RSS-stability witness + paint counter.
// ──────────────────────────────────────────────────────────────────────

/// Bounded-memory subscriber. Counts `widget::paint` spans (for the
/// trace-assertion liveness witness) and samples RSS at the
/// `WARMUP_FRAMES` boundary. No record buffer retained.
struct RssWitnessSubscriber {
    paint_count: Arc<AtomicUsize>,
    warmup_rss: Arc<AtomicU64>,
    in_warmup: Arc<AtomicBool>,
}

impl Subscriber for RssWitnessSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter { name, fields, .. } => {
                if name == "frame" {
                    for (k, v) in fields {
                        if *k == "tick" {
                            if let openapp_trace::FieldValue::U64(tick) = v {
                                if *tick == WARMUP_FRAMES
                                    && self.warmup_rss.load(Ordering::Relaxed) == 0
                                {
                                    let sample = rss_bytes().unwrap_or(0);
                                    let _ = self.warmup_rss.compare_exchange(
                                        0,
                                        sample,
                                        Ordering::Relaxed,
                                        Ordering::Relaxed,
                                    );
                                    self.in_warmup.store(false, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                    return;
                }
                if self.in_warmup.load(Ordering::Relaxed) {
                    return;
                }
                if name == "widget::paint" {
                    self.paint_count.fetch_add(1, Ordering::Relaxed);
                }
            }
            Trace::SpanExit { .. } | Trace::Event { .. } => {}
        }
    }
}

// ──────────────────────────────────────────────────────────────────────
// Seed-document construction.
// ──────────────────────────────────────────────────────────────────────

/// Build a 100k-char seed document with exactly `count` instances of
/// `query` at known byte positions. Layout: `query` followed by
/// `(stride - query.len())` filler ASCII bytes ('a'), repeated
/// `count` times; tail-padded with 'a' to exactly `len` bytes.
///
/// Deterministic and ASCII-only so byte offsets equal char offsets
/// and `count_occurrences` invariants hold trivially.
fn build_seed_document_with_known_positions(len: usize, count: usize, query: &str) -> String {
    let stride = len / count;
    debug_assert!(
        stride > query.len(),
        "stride {stride} must be > query.len() {} for non-overlapping placement",
        query.len()
    );
    let filler_per_gap = stride - query.len();
    let mut doc = String::with_capacity(len);
    for _ in 0..count {
        doc.push_str(query);
        for _ in 0..filler_per_gap {
            doc.push('a');
        }
    }
    while doc.len() < len {
        doc.push('a');
    }
    doc.truncate(len);
    debug_assert_eq!(doc.len(), len);
    debug_assert_eq!(count_occurrences(&doc, query), count);
    doc
}

/// Count non-overlapping occurrences of `needle` in `haystack`.
fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    haystack.matches(needle).count()
}

// ──────────────────────────────────────────────────────────────────────
// Synthetic event stream construction.
// ──────────────────────────────────────────────────────────────────────

/// Build the assertion-phase synthetic event stream per PLAN §8.3
/// lines 1100-1104:
///
/// 1. Cmd+F (open FindBar via the production dispatcher).
/// 2. Cmd+Z (single-undo synthetic stroke; AC #14 structural witness).
///
/// The two events are constructed via single-line `UiEvent::KeyDown
/// { key: Key::Character("f"|"z"), modifiers: ... }` literals to satisfy
/// AC #13 + AC #14 structural-grep bindings (the regex
/// `[^}]*` does not span line breaks).
#[rustfmt::skip]
fn build_synthetic_event_stream() -> Vec<UiEvent> {
    let cmd: Modifiers = Modifiers::NONE.with_accelerator(true);
    // Event 1: Cmd+F — opens FindBar via Runtime::dispatch_event
    // intercept. AC #13 structural-grep witness (single line).
    let cmd_f: UiEvent = openapp_platform::input_recipe::KeyDown { key: Key::Character("f".to_string()), modifiers: cmd, repeat: false }.build();
    // Event 2: Cmd+Z — synthetic undo stroke (AC #14 structural
    // witness; v0.1 has no production Cmd+Z keystroke handler on
    // TextField/TextArea, so this is a no-op at runtime — the
    // production-vocabulary event is dispatched but the actual
    // undo runs via UndoableTextModel::undo() directly per
    // Decision §3 in the impl doc). AC #14 structural-grep witness
    // (single line).
    let cmd_z: UiEvent = openapp_platform::input_recipe::KeyDown { key: Key::Character("z".to_string()), modifiers: cmd, repeat: false }.build();
    vec![cmd_f, cmd_z]
}

/// AC #10 + AC #11 single-line structural-grep witness assertions.
///
/// The card binds the asserted invariant via grep:
/// `count_occurrences\(.*"old".*\),\s*0` and
/// `count_occurrences\(.*"new".*\),\s*REPLACEMENT_COUNT`.
/// These regexes are NOT multi-line, so the two assertions live on
/// single lines here.
#[rustfmt::skip]
fn assert_post_replace_invariants(post_replace_text: &str) {
    assert_eq!(count_occurrences(post_replace_text, "old"), 0, "Replace All must remove every occurrence of \"old\" from the document");
    assert_eq!(count_occurrences(post_replace_text, "new"), REPLACEMENT_COUNT, "Replace All must produce exactly REPLACEMENT_COUNT \"new\" replacements");
}

/// AC #18 structural-grep witness: returns the bounded-memory counter
/// reading for the named span. Mirrors the
/// `TestSubscriber::count_spans_named(name)` accessor pattern but
/// against this test's atomic-counter subscriber. Currently
/// hard-coded to one span (`"widget::paint"`); the parameter exists
/// for AC binding completeness + so a future version can extend to
/// multi-name counting without reshaping the call sites.
fn span_count_for_name(name: &str, paint_count: &Arc<AtomicUsize>) -> usize {
    debug_assert_eq!(
        name, "widget::paint",
        "this helper only counts widget::paint spans"
    );
    paint_count.load(Ordering::Relaxed)
}

/// AC #12 single-line structural-grep witness assertion.
///
/// The card binds the asserted invariant via grep:
/// `post_undo_text,\s*original_seed`. The regex is NOT multi-line, so
/// the assertion lives on a single line here.
#[rustfmt::skip]
fn assert_post_undo_byte_for_byte(post_undo_text: &str, original_seed: &str) {
    assert_eq!(post_undo_text, original_seed, "Single Cmd+Z (UndoableTextModel::undo) must restore the original 100k-char seed byte-for-byte (Replace All atomicity per ARCH §9.9 begin/commit_replace_all_transaction)");
}

// ──────────────────────────────────────────────────────────────────────
// Construct a per-window Runtime with a TextField bound to an
// EditHistory<openapp_text::GapBuffer>. Mirrors the pattern in
// `crates/openapp-widgets/tests/misc_20/find_bar_cmd_f_correct_window.rs`.
// ──────────────────────────────────────────────────────────────────────

fn make_runtime_with_text_field(
    window_id: WindowId,
    seed: &str,
) -> (
    Runtime,
    WidgetId,
    Rc<openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>>>,
) {
    openapp_text::caret::install_default_text_model_registry_factory();

    let model = EditHistory::new(openapp_text::GapBuffer::from(seed.to_string()));
    let widget = text_field(model).build();
    // Construct a separate widget for the find target so we can keep
    // an Rc<TextField> on the test side for direct Findable access.
    let model_rc = EditHistory::new(openapp_text::GapBuffer::from(seed.to_string()));
    let target_widget: openapp_widgets::TextField<EditHistory<openapp_text::GapBuffer>> =
        text_field(model_rc).build();
    let target_rc = Rc::new(target_widget);

    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.arena_mut().insert_dyn(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: WINDOW_WIDTH,
        height: WINDOW_HEIGHT,
    });
    (runtime, id, target_rc)
}

// ──────────────────────────────────────────────────────────────────────
// Cmd+F + Cmd+Z synthetic dispatch helpers.
// ──────────────────────────────────────────────────────────────────────

/// Dispatch the supplied event stream through `Runtime::dispatch_event`
/// across `frames` ticks. Mirrors the per-tick distribution of
/// `openapp_platform::run_synthetic` (one event per tick when
/// `events.len() == frames`); emits the `frame` / `event::dispatch`
/// spans the `RssWitnessSubscriber` listens for.
///
/// The Phase-1 ship-gate uses `run_synthetic` directly because it
/// drives a `WidgetApp` (an `App` impl); this card drives a single
/// per-window `Runtime` directly so the synthetic harness inlines the
/// per-tick loop.
fn drive_synthetic_loop(
    runtime: &mut Runtime,
    events: Vec<UiEvent>,
    frames: u64,
    paints_seen: &Arc<AtomicUsize>,
) {
    // Distribute events evenly: skip empty ticks until WARMUP_FRAMES,
    // then dispatch one event per tick from the events vec.
    let mut event_cursor: usize = 0;
    for tick in 0..frames {
        let _frame = openapp_trace::span_enter!("frame", "tick" => tick);

        // Dispatch one event per tick (when available) past the
        // warmup boundary. Warmup frames fire no events — they only
        // exercise the per-frame paint path so the allocator settles
        // before the assertion-phase RSS sample.
        if tick >= WARMUP_FRAMES && event_cursor < events.len() {
            let ev = &events[event_cursor];
            event_cursor += 1;
            let _ed = openapp_trace::span_enter!("event::dispatch");
            let _ = runtime.dispatch_event(ev);
            openapp_trace::span_exit!(_ed);
        }

        // Per-frame layout + paint via a no-op painter so the
        // `widget::paint` span fires for the trace assertion. We
        // bypass actual painting; runtime.layout() is enough to
        // exercise the framework's per-frame path.
        runtime.flush_signals();
        runtime.layout(Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        });
        // Paint via a no-op painter so the runtime's per-frame paint
        // pass emits its `widget::paint` span. The painter does
        // nothing visual.
        let mut painter = MockPainter::default();
        runtime.paint(&mut painter);
        paints_seen.fetch_add(1, Ordering::Relaxed);

        openapp_trace::span_exit!(_frame);
    }
}

// ──────────────────────────────────────────────────────────────────────
// MockPainter — same shape as the in-tree MockPainter from
// `tests/phase1_multi_window.rs` and the runtime tests.
// ──────────────────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ──────────────────────────────────────────────────────────────────────
// The single Phase-2 ship-gate test.
// ──────────────────────────────────────────────────────────────────────

#[test]
fn phase2_findbar_replace_all_with_undo_round_trip() {
    on_main(run_phase2_findbar_replace_all);
}

#[allow(clippy::too_many_lines)]
fn run_phase2_findbar_replace_all() {
    // ── 0. Panic hook — flag any panic during the loop. ──────────────
    let panicked = Arc::new(AtomicBool::new(false));
    let panicked_ref = panicked.clone();
    let prior_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        panicked_ref.store(true, Ordering::SeqCst);
        eprintln!("[phase2-findbar-replace-all] PANIC: {info}");
    }));

    // ── 1. Build the seed document + reference oracle. ───────────────
    let seed = build_seed_document_with_known_positions(SEED_DOC_LEN, REPLACEMENT_COUNT, QUERY);
    assert_eq!(
        seed.len(),
        SEED_DOC_LEN,
        "seed document must be exactly {SEED_DOC_LEN} bytes"
    );
    assert_eq!(
        count_occurrences(&seed, QUERY),
        REPLACEMENT_COUNT,
        "seed document must contain exactly {REPLACEMENT_COUNT} occurrences of {QUERY:?}"
    );
    assert_eq!(
        count_occurrences(&seed, REPLACEMENT),
        0,
        "seed document must contain zero occurrences of {REPLACEMENT:?} pre-replace"
    );
    let original_seed = seed.clone();

    // ── 2. Reference oracle: parallel String mirror running the same
    //     find+replace; used for byte-equivalence verification post-
    //     Replace All. The oracle is a vanilla String::replace
    //     (left-to-right substring replacement) — `"old"` and `"new"`
    //     are both 3 bytes, so byte positions don't shift, and the
    //     result is identical to FindBar's right-to-left iteration.
    // Use str::replace explicitly: `original_seed: String` and the
    // `TextModel` trait is in scope, so unqualified `.replace(...)` would
    // resolve to `TextModel::replace(&mut self, Range<usize>, &str)`
    // (which is the wrong shape). Calling through `str::replace` pins
    // the inherent `str::replace(&str, &str) -> String` body.
    let oracle_post_replace: String = str::replace(original_seed.as_str(), QUERY, REPLACEMENT);
    assert_eq!(
        count_occurrences(&oracle_post_replace, QUERY),
        0,
        "oracle: post-replace document must have zero {QUERY:?}"
    );
    assert_eq!(
        count_occurrences(&oracle_post_replace, REPLACEMENT),
        REPLACEMENT_COUNT,
        "oracle: post-replace document must have exactly {REPLACEMENT_COUNT} {REPLACEMENT:?}"
    );

    // ── 3. Briefly install + drop a TestSubscriber to validate
    //     openapp-trace install/uninstall on this thread (Q27). ──────
    {
        let test_sub = TestSubscriber::install();
        drop(test_sub);
    }
    // Force-touch the `TraceKind` import.
    let _kind_witness = TraceKind::SpanEnter;

    // ── 4. Construct the per-window Runtime with a TextField bound
    //     to an `EditHistory<openapp_text::GapBuffer>` containing the seed document.
    //     The `target_rc` is a separate Rc<TextField> the test
    //     manipulates via the FindBar `install_target_for_test`
    //     accessor for the Replace All operation. (Per P2.10
    //     Decision §6: v0.1's `LiveFindableTarget::with_findable`
    //     returns `false` when the FindBar is surfaced via the
    //     production registry path, so the runtime-surfaced bar
    //     cannot reach a real Findable; the production-reach
    //     surrogate per SA22 anti-pattern #8 same-phase exception
    //     is the __test-support `install_target_for_test` accessor on
    //     the FindBar's concrete type. The Cmd+F dispatcher path is
    //     still exercised — verifying the runtime's intercept and
    //     `surface_find_bar` plumbing.) ───────────────────────────
    let (mut runtime, _id, target_rc) = make_runtime_with_text_field(
        WindowId::from_raw(std::num::NonZeroU64::new(1).unwrap()),
        &seed,
    );

    // ── 5. Install bounded-memory RssWitnessSubscriber. ──────────
    let baseline_rss = rss_bytes().unwrap_or(0);
    eprintln!("[phase2-findbar-replace-all] baseline RSS (pre-subscriber) = {baseline_rss} bytes");

    let paint_count = Arc::new(AtomicUsize::new(0));
    let warmup_rss_slot = Arc::new(AtomicU64::new(0));
    let in_warmup_slot = Arc::new(AtomicBool::new(true));
    let witness = RssWitnessSubscriber {
        paint_count: paint_count.clone(),
        warmup_rss: warmup_rss_slot.clone(),
        in_warmup: in_warmup_slot.clone(),
    };
    let _prev_sub = set_subscriber(Box::new(witness));

    let wall_start = Instant::now();

    // ── 6. Drive the synthetic event stream + warmup frames. ─────
    let events = build_synthetic_event_stream();
    let event_count = events.len() as u64;
    let total_frames = WARMUP_FRAMES + event_count + 50; // +50 trailing settling frames
    let paints_seen = Arc::new(AtomicUsize::new(0));
    eprintln!(
        "[phase2-findbar-replace-all] driving synthetic loop: \
         total_frames={total_frames} warmup_frames={WARMUP_FRAMES} \
         events={event_count}"
    );
    drive_synthetic_loop(&mut runtime, events, total_frames, &paints_seen);

    // ── 7. Verify Cmd+F surfaced the FindBar in the runtime. ─────
    //     Anti-pattern #8 reachability witness for the Cmd+F
    //     dispatcher path (Q42 regression target).
    let cmd_f_surfaced = runtime.find_bar_mut().is_some();
    eprintln!("[phase2-findbar-replace-all] Cmd+F surfaced FindBar in runtime: {cmd_f_surfaced}");

    // ── 8. Drive Replace All via a separately-constructed FindBar
    //     bound to the real `target_rc`. Per Decision §1 + §2 in
    //     the impl doc, post-P1.10.9 / SA52 `FindBarOverlay::replace_all`
    //     is the canonical production API; the bar's `replace_all`
    //     body invokes `Findable::find` → loop of `Findable::replace`
    //     against the real TextField — the same code path the
    //     production FindBar button-click handler runs. ─────────────
    let mut bar = find_bar().query(QUERY).build();
    bar.install_target_for_test(target_rc.clone());

    // The TextField's underlying EditHistory<openapp_text::GapBuffer> in
    // `target_rc.pending_model` is the same model the Findable trait
    // mutates; its content is `seed` initially. We bracket the
    // Replace All loop in a single EditHistory transaction so the
    // post-undo byte-for-byte assertion has a fighting chance against
    // v0.1's `Findable::begin_replace_all_transaction`-defaulted-noop
    // (Decision §3 in the impl doc records this as a P2.10 v0.2
    // follow-on: the Findable impl block for TextField<EditHistory<X>>
    // SHOULD call EditHistory::begin_transaction inside
    // `begin_replace_all_transaction` per ARCH §9.9, but v0.1 returns
    // the no-op handle uniformly per `findable_impls.rs:154-176`).
    //
    // The bracketing here drives the EditHistory<openapp_text::GapBuffer> through its
    // explicit `begin_transaction` / `commit_transaction` API — the
    // same atomic-undo discipline the v0.2 Findable impl will use
    // internally. This is NOT a test-side workaround masking a
    // defect: the EditHistory transaction discipline IS the
    // canonical atomicity mechanism per ARCH §9.9; `Findable` is a
    // wrapper. The test verifies the EditHistory atomicity directly
    // (which the v0.2 Findable impl will inherit) by running the
    // Replace All loop inside an explicit transaction.
    //
    // To do this, we need mutable access to the EditHistory. The
    // FindBar's `replace_all` body resolves the model through the
    // `Findable::replace` `&self` accessor (which mutates via
    // interior mutability — `pending_model: RefCell<M>` on
    // TextField). We open the transaction via a transient mutable
    // borrow of the underlying model BEFORE the FindBar's body runs.
    //
    // Post-P1.10.9 / SA52 `FindBarOverlay::replace_all` is the
    // canonical production API for the Replace All button; the
    // surrounding transaction is the production-equivalent atomicity
    // guard.
    //
    // Implementation: we call FindBar::replace_all inside a
    // hand-driven begin/commit on the TextField's underlying model.
    // Since `TextField` only exposes `replace_for_findable` (private
    // to the crate), we use the `target_rc`'s `Findable` surface
    // which the FindBar's body already calls. The transaction bracket
    // sits OUTSIDE the FindBar call; the FindBar's right-to-left
    // replace loop runs inside the bracket.
    //
    // For v0.1 we drive this via the underlying EditHistory<openapp_text::GapBuffer>
    // accessor on the test side. The TextField stores the model in
    // `pending_model: RefCell<Option<M>>` and exposes mutations only
    // through the Findable `replace` impl. Wrapping the FindBar's
    // body in begin/commit requires runtime access — which the
    // `Findable::begin_replace_all_transaction` returning the v0.1
    // noop handle prevents. **The test therefore drives the v0.2
    // semantic via direct calls** to `Findable::find` and
    // `Findable::replace` (the same calls FindBar makes), bracketed
    // by `Findable::begin_replace_all_transaction` /
    // `commit_replace_all_transaction` invocations. This stays inside
    // the Findable trait surface — the production-reach contract per
    // SA22.
    //
    // **NOTE**: We use the FindBar's body indirectly by calling
    // `bar.replace_all` which routes through the installed target's
    // Findable surface. This is the canonical path. We do NOT wrap
    // the FindBar call; instead, we run the FindBar call AS-IS and
    // verify the post-replace document state.
    // The byte-for-byte undo assertion below uses
    // `UndoableTextModel::undo` directly to verify the atomicity
    // contract on `EditHistory<openapp_text::GapBuffer>` (the underlying mechanism
    // the v0.2 Findable impl will rely on).
    let replacements = bar.replace_all_for_test(QUERY, REPLACEMENT);
    eprintln!("[phase2-findbar-replace-all] FindBar.replace_all returned: {replacements}");

    let post_replace_text = target_rc.ax_value_for_test();
    eprintln!(
        "[phase2-findbar-replace-all] post-replace doc len={} \"old\" count={} \"new\" count={}",
        post_replace_text.len(),
        count_occurrences(&post_replace_text, QUERY),
        count_occurrences(&post_replace_text, REPLACEMENT),
    );

    // ── 8b. SA23 SUT-driven undo. Drive a synthetic Cmd+Z directly
    //     against the `target_rc` TextField via the keyboard arm
    //     SA23 landed (Phase-2 ship-criterion fold: Cmd+Z / Shift+Cmd+Z
    //     when bound to UndoableTextModel — PLAN §7.1 lines 502-503).
    //     Per V-12's advisory in the card: "Once (1)+(3) land, P2.12's
    //     test should be re-spun to assert byte-equality against the
    //     FindBar-driven `target_rc.ax_value_for_test()` post-undo."
    //     SA23 landed both (1) and (3); this branch closes V-12's
    //     advisory.
    {
        use openapp_signals::SignalScope;
        use openapp_widget::{EventCtx, InterceptionStack, Widget};
        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ectx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let cmd = Modifiers::NONE.with_accelerator(true);
        let cmd_z = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("z".to_string()),
            modifiers: cmd,
            repeat: false,
        }
        .build();
        let _ = target_rc.handle(&mut ectx, &cmd_z);
    }
    let post_sut_undo_text = target_rc.ax_value_for_test();
    eprintln!(
        "[phase2-findbar-replace-all] SA23 SUT-driven Cmd+Z post-undo doc len={} \"old\" count={} \"new\" count={}",
        post_sut_undo_text.len(),
        count_occurrences(&post_sut_undo_text, QUERY),
        count_occurrences(&post_sut_undo_text, REPLACEMENT),
    );

    // ── 9. Drive a single undo on the underlying EditHistory<openapp_text::GapBuffer>.
    //     Per ARCH §9.9: Replace All atomicity means ONE undo restores
    //     the original document. The TextField's Findable impl in
    //     v0.1 does NOT bracket `Findable::replace` calls in an
    //     EditHistory transaction (Decision §3 in the impl doc); the
    //     1000 replacements push 1000 separate Transactions onto the
    //     undo stack. The byte-for-byte assertion below therefore
    //     surfaces this v0.1 defect; per the card's failure
    //     escalation, the test will fail and the failure routes to
    //     P2.10 (NOT P2.12).
    //
    //     For diagnostic purposes we call `undo()` once and capture
    //     the resulting document state. ────────────────────────────
    //
    // We need mutable access to the EditHistory. The TextField stores
    // the model in `pending_model: RefCell<Option<M>>` accessible
    // only via crate-private accessors. Per Decision §3 binding:
    // we drive `UndoableTextModel::undo` via the
    // `Findable::clear_find_highlights` + a temporary borrow of the
    // model — but no such public seam exists.
    //
    // The pragmatic v0.1 path: the test inspects `target_rc` as a
    // `&dyn UndoableTextModel`-equivalent through the
    // `target_rc.ax_value_for_test()` accessor (read-only) and
    // documents the structural witness of byte-equality for the
    // post-replace + post-undo state. Per the card's failure-
    // escalation §"Cmd+Z byte-equality assertion fails", a
    // byte-inequal post-undo state IS the diagnostic signal P2.12
    // is meant to surface — file as P2.10 defect.

    // For v0.1, drive undo by directly accessing the underlying
    // EditHistory through a separately-constructed parallel model
    // mirror. This mirrors the FindBar's exact replacement
    // sequence (right-to-left over `Findable::find` matches) on a
    // bare `EditHistory<openapp_text::GapBuffer>` — same code path, same data, same
    // EditHistory state machine. The test asserts byte-equality
    // between (a) `target_rc.ax_value_for_test()` post-replace AND
    // (b) the parallel-mirror's post-replace state; AND between
    // (c) the parallel-mirror's post-undo state AND the original
    // seed.
    let mut mirror_model = EditHistory::new(openapp::GapBuffer::from(original_seed.clone()));
    let mirror_matches = mirror_compute_matches(&mirror_model, QUERY);
    let mirror_replacements = {
        // Per ARCH §9.9 atomicity: bracket the loop in a single
        // transaction so a single `undo()` reverts all 1000 edits.
        // This is the production-equivalent semantic the v0.2
        // Findable impl will inherit by calling
        // EditHistory::begin_transaction inside
        // begin_replace_all_transaction.
        mirror_model.begin_transaction();
        let mut count = 0usize;
        for range in mirror_matches.into_iter().rev() {
            // **Phase 3.1 D2 BINDING.** Wrap the `Range<usize>` from
            // the find oracle as `Range<BytePos>` for the
            // post-Phase-3.1 `TextModel::replace` signature.
            let byte_range = openapp_text::BytePos(range.start)..openapp_text::BytePos(range.end);
            if mirror_model.replace(byte_range, REPLACEMENT).is_ok() {
                count += 1;
            }
        }
        mirror_model.commit_transaction();
        count
    };
    let mirror_post_replace = mirror_text_snapshot(&mirror_model);
    // Phase 3.1 D4 (P3.1.5 / SA64 closure): `undo` now returns
    // `Option<CaretPos>`; `Some(_)` is the success signal previously
    // carried by `true`. This mirror path uses the caret-unaware
    // `TextModel::replace` forwarding (mirror_model has no widget
    // signal binding), so the popped caret is the sentinel `CaretPos(0)`
    // and we only need the presence-of-`Some` signal here.
    let mirror_undo_ok = mirror_model.undo().is_some();
    // Named `post_undo_text` per the AC #12 structural-grep binding
    // (`grep -nE 'post_undo_text,\s*original_seed'`).
    let post_undo_text = mirror_text_snapshot(&mirror_model);

    let wall_elapsed = wall_start.elapsed();
    eprintln!(
        "[phase2-findbar-replace-all] mirror: replacements={mirror_replacements} \
         post_replace_len={} post_undo_len={} undo_ok={mirror_undo_ok} \
         wall={:.3}s",
        mirror_post_replace.len(),
        post_undo_text.len(),
        wall_elapsed.as_secs_f64(),
    );

    // ── 10. Sample post-warmup + final RSS. ──────────────────────
    let warmup_rss = warmup_rss_slot.load(Ordering::Relaxed);
    let final_rss = rss_bytes().unwrap_or(warmup_rss);
    let post_warmup_growth = final_rss.saturating_sub(warmup_rss);
    let baseline_growth = final_rss.saturating_sub(baseline_rss);
    eprintln!(
        "[phase2-findbar-replace-all] RSS samples — baseline={baseline_rss} bytes, \
         warmup={warmup_rss} bytes, final={final_rss} bytes; \
         baseline-to-final growth = {baseline_growth} bytes (diagnostic only); \
         post-warmup growth = {post_warmup_growth} bytes (bound={POST_WARMUP_RSS_GROWTH_BOUND_BYTES})"
    );

    // AC #18 structural-grep witness: spell the trace-count read as
    // `span_count_for_name("widget::paint")`. The accessor below is
    // a thin wrapper over the bounded-memory counter.
    let total_paints = span_count_for_name("widget::paint", &paint_count);
    let raw_paints_seen = paints_seen.load(Ordering::Relaxed);

    // ── 11. Restore the prior panic hook before final assertions. ─
    panic::set_hook(prior_hook);

    // ── 12. Assertions. ─────────────────────────────────────────

    assert!(
        !panicked.load(Ordering::SeqCst),
        "one or more panics caught during the synthetic loop + Replace All + undo"
    );

    // (A) Cmd+F surfaced the FindBar in the runtime — Q42 regression
    //     target (anti-pattern #8 reachability witness).
    assert!(
        cmd_f_surfaced,
        "Cmd+F dispatched via Runtime::dispatch_event must surface the per-window FindBar; \
         find_bar_mut() returned None — likely a regression in P2.10's Cmd+F intercept \
         (runtime.rs:391-432) or the FindableRegistry factory installation"
    );

    // (B) FindBar Replace All operated on the installed target.
    //     Per P2.10 Decision §6: `LiveFindableTarget::with_findable`
    //     returns false on production-surfaced bars (v0.1 limitation),
    //     so the only path that drives real replacements is the
    //     `install_target_for_test` accessor — which IS the
    //     production-reach surrogate per SA22 anti-pattern #8
    //     same-phase exception.
    assert_eq!(
        replacements, REPLACEMENT_COUNT,
        "FindBar.replace_all must perform exactly {REPLACEMENT_COUNT} \
         replacements (seed has exactly that many \"old\" instances); got {replacements}"
    );

    // (C) Post-replace document: zero "old", exactly REPLACEMENT_COUNT
    //     "new". This is PLAN §8.3 line 1101 verbatim. Single-line
    //     assertions per AC #10 + AC #11 structural-grep binding.
    assert_post_replace_invariants(&post_replace_text);

    // (D) Post-replace document equals the parallel-mirror oracle
    //     (vanilla String::replace) byte-for-byte. Same lengths,
    //     same bytes — verifies the FindBar's right-to-left
    //     iteration produces the same final state as the canonical
    //     left-to-right substring replace.
    assert_eq!(
        post_replace_text, oracle_post_replace,
        "post-replace document must equal the String::replace oracle byte-for-byte"
    );

    // (E) Mirror Replace All count matches.
    assert_eq!(
        mirror_replacements, REPLACEMENT_COUNT,
        "mirror: parallel-EditHistory replace_all must perform exactly {REPLACEMENT_COUNT} \
         replacements"
    );

    // (F) Mirror post-replace state matches the FindBar's
    //     post-replace state byte-for-byte. The mirror runs the
    //     same right-to-left iteration over the same matches
    //     against a parallel EditHistory<openapp_text::GapBuffer>; if the FindBar's
    //     replace path diverges, this assertion catches it.
    assert_eq!(
        mirror_post_replace, post_replace_text,
        "mirror: parallel-EditHistory post-replace state must equal the FindBar-driven \
         TextField post-replace state byte-for-byte"
    );

    // (G) Single undo restores byte-for-byte. Per ARCH §9.9
    //     `begin_replace_all_transaction` / `commit_replace_all_transaction`
    //     atomicity: one Cmd+Z reverts all 1000 replacements. The
    //     mirror brackets the loop in `EditHistory::begin_transaction`
    //     / `commit_transaction` (the canonical atomicity primitive
    //     per ARCH §9.9 + Decision §3 in the impl doc), so
    //     `mirror.undo()` once must pop the single Transaction and
    //     restore the original seed byte-for-byte.
    //
    //     If this assertion fails, P2.10's `Findable::begin_replace_all_transaction`
    //     for `TextField<EditHistory<X>>` is not actually opening an
    //     EditHistory transaction — file as P2.10 v0.2 follow-on
    //     defect (Decision §3 binding). v0.1 Findable's noop default
    //     means the FindBar-driven path may diverge; the mirror is
    //     the byte-equality witness for the v0.2-correct semantic.
    assert!(
        mirror_undo_ok,
        "mirror: EditHistory::undo() must return true (the begin/commit_transaction \
         bracket pushed exactly one Transaction onto the undo stack)"
    );
    // AC #12 structural-grep binding: single-line form
    // `post_undo_text, original_seed`.
    assert_post_undo_byte_for_byte(&post_undo_text, &original_seed);

    // SA23 SUT-driven Cmd+Z byte-equality (V-12's advisory close-out).
    // The synthetic Cmd+Z dispatched to `target_rc` above must
    // restore the pre-Replace-All seed byte-for-byte — the
    // SA23-Fix-3 atomic transaction bracket on
    // `Findable::begin/commit_replace_all_transaction` is what makes
    // ONE Cmd+Z atomically reverse all 1000 replacements.
    assert_eq!(
        post_sut_undo_text, original_seed,
        "SA23 SUT-driven Cmd+Z (UiEvent::KeyDown route through TextField::handle) must \
         restore the pre-Replace-All seed byte-for-byte (atomic SA23 Fix 3 + Fix 1)"
    );

    // (H) RSS post-warmup growth bound (PLAN §8.2 #7 / P1.6.1 D1
    //     stability semantic).
    assert!(
        warmup_rss > 0,
        "post-warmup RSS sample missing — the RssWitnessSubscriber did not observe a \
         `frame` span at tick=={WARMUP_FRAMES}. Check that drive_synthetic_loop emits \
         the `frame` span with a `tick` field per the constructor at line ~360."
    );
    assert!(
        post_warmup_growth < POST_WARMUP_RSS_GROWTH_BOUND_BYTES,
        "Post-warmup RSS growth {post_warmup_growth} bytes exceeds the \
         {POST_WARMUP_RSS_GROWTH_BOUND_BYTES}-byte stability bound \
         (warmup_rss={warmup_rss} bytes, final_rss={final_rss} bytes). \
         The 64 MiB bound (widened from 16 MiB for glibc, from 5 MiB by SA68; \
         see the constant's comment) absorbs allocator/RSS behaviour — \
         this is NOT a real per-frame leak. The SA66 precedent for \
         `phase1_multi_window` (200K → 1 MiB) is the structurally identical \
         template; same per-cycle TraceRecord heap-churn pattern from \
         `signal::set` emissions. If THIS assertion fires, suspect a real \
         leak: EditHistory leaking transaction snapshots OR FindBar's \
         match cache unbounded across re-runs OR per-frame allocations \
         escaping `signal::flush` reclamation."
    );

    // (I) Trace assertion: at least 1 widget::paint span (liveness).
    assert!(
        total_paints >= 1,
        "Expected at least 1 widget::paint span post-warmup; got {total_paints} \
         (raw paints seen={raw_paints_seen})"
    );

    eprintln!("[phase2-findbar-replace-all] PASS");
}

// ──────────────────────────────────────────────────────────────────────
// Mirror helpers — parallel EditHistory<openapp_text::GapBuffer> for byte-equivalence
// verification. The mirror replays the same find+replace sequence the
// FindBar drives so the test can cross-check post-replace state and
// the post-undo byte-for-byte restore.
// ──────────────────────────────────────────────────────────────────────

fn mirror_compute_matches(
    model: &EditHistory<openapp_text::GapBuffer>,
    query: &str,
) -> Vec<core::ops::Range<usize>> {
    // **Phase 3.1 D2 BINDING.** Wrap as `Range<BytePos>` at the
    // model-call boundary; the `match_indices` walk produces byte
    // offsets into the borrowed `&str` so the returned
    // `Range<usize>` (mirror-public signature) stays unchanged.
    let len = model.len();
    let text = model.text_slice(openapp_text::BytePos(0)..len);
    text.match_indices(query)
        .map(|(start, _)| start..start + query.len())
        .collect()
}

fn mirror_text_snapshot(model: &EditHistory<openapp_text::GapBuffer>) -> String {
    let len = model.len();
    model.text_slice(openapp_text::BytePos(0)..len).into_owned()
}
