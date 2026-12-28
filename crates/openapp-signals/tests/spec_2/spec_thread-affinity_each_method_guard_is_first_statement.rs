//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive, STRUCTURAL).
//! Gap G-A (the W2 REWORK): per-method guards are NOT independently
//! exercised by the floor.
//!
//! The floor's breadth witness
//! (`harden_thread-affinity_every_entry_point_trips.rs`) expresses the
//! instance-method probes as `Signal::new(0).method()` — its own banner
//! (L29-35) admits this. `new`'s `assert_main_thread()` trips FIRST, so a
//! regression that drops the guard from `get`/`set`/`peek`/`update`/`id`
//! ALONE is INVISIBLE to that witness: the chained `new` masks it.
//!
//! `Signal<T>` is genuinely `!Send` (the W4 contract), so a handle minted
//! on thread A cannot be moved to thread B and any closure capturing it is
//! itself `!Send` — the literal "mint a handle on the affinity thread,
//! then call set/update/peek/get from a foreign thread" is BEHAVIORALLY
//! IMPOSSIBLE. This witness is the band-aid-immune substitute that
//! achieves the W2 rework's actual goal: catch a SINGLE-method guard drop.
//!
//! ## REWRITTEN AT FULL STRENGTH — allow-list ⇒ DENY-BY-DEFAULT (card 7)
//!
//! The previous revision of this witness carried a hand-written
//! `ENTRY_POINTS` list of EIGHTEEN methods and pinned `report.len() == 18`.
//! Wave 6 (`adv_break_v2_wave6_doctrine.rs::w4`) and its verify pass
//! (`adv_break_v2_wave6_doctrine_verify.rs::w2`) proved that list is the
//! wrong shape: all eighteen entries were correct, and FIVE public entry
//! points the list simply did not contain — `Signal::downgrade`,
//! `WeakSignal::upgrade`, `WeakReadSignal::upgrade`,
//! `WeakSignal::upgrade_read_only` and `EffectHandle::persist` — carried no
//! guard at all, silently falsifying `lib.rs`'s "every public API entry
//! point asserts `ThreadId` equality in debug builds".
//!
//! An allow-list can only ever pin what somebody remembered to write down.
//! A new `pub fn` is omitted from it by DOING NOTHING, and the omission is
//! invisible: the witness stays green. This revision inverts the default.
//!
//! **The mechanism.** The witness now ENUMERATES, from the live `src/`, every
//! PUBLIC FUNCTION in the six files that constitute the reactive entry-point tier
//! (`signal.rs`, `read_signal.rs`, `derived.rs`, `effect.rs`, `scope.rs`,
//! `runtime.rs` — the files whose public functions reach the thread-local
//! runtime). Each discovered function must EITHER have `assert_main_thread();`
//! as its first executable statement, OR appear in [`EXEMPT`] with a written
//! rationale. A function that is neither is an offender and the witness is
//! RED. Adding a new public entry point without a guard therefore cannot be
//! silent: the author must either write the guard or write the exemption
//! (which lands in the diff and is reviewable prose). Removing a guard from
//! an existing method is caught exactly as before, by name.
//!
//! **WIDENED (W7 fix-tail) — "public function" means every SPELLING of one.**
//! The first revision of this scan searched for the literal token `pub fn `,
//! which is an allow-list of ONE SPELLING wearing a deny-by-default costume.
//! Its verifier demonstrated the hole rather than arguing it: a
//! `pub const fn sneaky_unguarded_const_entry` added to `scope.rs` left this
//! witness GREEN, and `pub unsafe fn`, `pub async fn` and `pub extern "C" fn`
//! were invisible on the same mechanism. The banner's claim that "an omission
//! is now impossible by inaction" was therefore FALSE for four spellings, and
//! it was false in exactly the direction the rework was commissioned to close.
//! [`public_fn_name_start`] now crosses the real grammar —
//! `pub [const] [async] [unsafe] [default] [extern "ABI"] fn NAME`, qualifiers
//! in any order and any subset — so the claim holds for every spelling of a
//! public function the compiler accepts. A restricted visibility
//! (`pub(crate)` and friends) is still excluded, deliberately: that is not
//! public API and not what `lib.rs`'s sentence is about.
//!
//! **Why exemptions are keyed on `(file, fn-name)` and never on line
//! numbers.** A location-keyed pin encodes the bug: it goes stale on any edit
//! above it and it can be "fixed" by moving code. `(file, fn-name)` is a
//! property of the API, so the pin survives refactors and dies only when the
//! API actually changes. The witness additionally asserts every scanned file's
//! public-function names are UNIQUE within that file — if a future overload makes the
//! key ambiguous the witness fails loudly, telling the author to strengthen
//! the key rather than silently exempting two methods with one entry.
//!
//! ## Why source-presence (and why it is band-aid-immune here)
//!
//! `assert_main_thread()` is `pub(crate)` internal machinery; there is no
//! public, callable surface that distinguishes "this method's guard fired
//! because of `new`'s chained guard" from "this method's OWN guard fired"
//! for an instance method (see the impossibility above). So — exactly as
//! `spec_red_arch-s4-signals.rs:24-30` does for the same crate's
//! `pub(crate)` machinery — this guard reads the owning source files and
//! asserts the spec'd symbol is present AS THE FIRST STATEMENT of each
//! method body. The observable is the REAL source token sequence (an
//! ordered `Vec<(method, guard_is_first)>` over the live `src/`), NOT a
//! return value, a flipped bool, or a `has_pending`/trace proxy (AP#15).
//!
//! Classification: GREEN_COVERAGE. Every non-exempt public entry point in the
//! tier carries the guard first today.
//!
//! Run: `cargo nextest run -p openapp-signals -E \
//!   'test(every_method_has_assert_main_thread_as_first_statement)'`

use std::collections::BTreeSet;
use std::fs;

/// The reactive entry-point tier: the source files whose `pub fn`s reach the
/// thread-local runtime. `leak_check.rs` and `leak_sentinel.rs` are
/// deliberately NOT in the tier — they are diagnostic/__test-support harnesses,
/// not reactive API (`leak_check` is `#[cfg(any(test, feature =
/// "__test-support"))]`-gated at its `pub mod` declaration, and every
/// `leak_sentinel` public fn is a `#[cfg(debug_assertions)]` diagnostic
/// accessor). `graph.rs` exports no `pub fn` at all (it is `pub(crate)`
/// throughout), and `field_tag.rs` / `memo_eq_impls.rs` are pure value types.
const TIER: &[&str] = &[
    "src/signal.rs",
    "src/read_signal.rs",
    "src/derived.rs",
    "src/effect.rs",
    "src/scope.rs",
    "src/runtime.rs",
];

/// `(file, fn-name, rationale)` — the ONLY public entry points in [`TIER`]
/// allowed to lack `assert_main_thread()` as their first statement.
///
/// Every entry is a deliberate, argued decision. Adding one is a diff a
/// reviewer sees; forgetting one turns the witness RED. That asymmetry is the
/// whole point of this table's existence.
///
/// NOTE on transitive-guard rationales. They are admissible ONLY when the
/// delegate call is UNCONDITIONAL — i.e. it runs on every path through the
/// method. `WeakSignal::upgrade_read_only` was excluded from wave 6's finding
/// on exactly this rationale and the exclusion was FALSE: its guarded
/// delegate (`Signal::read_only`) sat behind `Option::map` and never ran on
/// the dead-handle path. Each transitive entry below states which delegate and
/// why the call is unconditional.
const EXEMPT: &[(&str, &str, &str)] = &[
    (
        "src/signal.rs",
        "as_u64",
        "`SignalId::as_u64` is a pure accessor on an OPAQUE ID, and \
         `SignalId` is deliberately `Send + Sync` (positively pinned by \
         `spec_thread-affinity_opaque_ids_are_send_sync_positive_pin.rs`) so \
         a background task may carry one. It touches no thread-local: \
         guarding it would CONTRADICT that pin.",
    ),
    (
        "src/signal.rs",
        "id_for_test_support",
        "`#[cfg(any(test, feature = \"__test-support\"))]` __test-support \
         accessor; its single unconditional expression is `self.id()`, which \
         is guarded.",
    ),
    (
        "src/read_signal.rs",
        "is_alive",
        "TRANSITIVE, UNCONDITIONAL: the whole body is \
         `self.as_signal().is_alive()`. `Signal::is_alive` carries the guard \
         and there is no branch that can skip the call.",
    ),
    (
        "src/read_signal.rs",
        "id_for_test_support",
        "`#[cfg(any(test, feature = \"__test-support\"))]` __test-support \
         accessor delegating unconditionally to the (exempt, pure) \
         `Signal::id_for_test_support`.",
    ),
    (
        "src/runtime.rs",
        "is_runaway",
        "`FlushReport::is_runaway` is a pure predicate over the plain-data \
         `FlushReport` value the host already holds. It reads two of its own \
         fields and touches no thread-local; a `FlushReport` is a snapshot, \
         not a handle.",
    ),
    (
        "src/runtime.rs",
        "dirty_signals_detail_for_test",
        "`#[cfg(any(test, feature = \"__test-support\"))]` diagnostic; its body \
         opens with a `use slotmap::Key;` item, and it reaches the runtime \
         only through `with_runtime`, which is itself only callable on the \
         affinity thread's thread-local.",
    ),
    (
        "src/runtime.rs",
        "is_read_tracking",
        "Read-only predicate (added by `3f00ebaa8` for lazy model \
         publication) that reaches WIDGET_TRACKING_STACK and RUNTIME ONLY \
         through `try_with(..).unwrap_or(false)` — off-thread (or during \
         teardown, before/after the thread-local exists) it degrades to a \
         graceful `false` and touches no other thread's data. It holds no \
         handle and mutates nothing; adding the panicking guard would CONTRADICT \
         the `try_with` teardown-safe design this predicate is built on (the \
         same class as `is_runaway`).",
    ),
];

/// Read a source file under this crate's `src/` by crate-relative path.
fn read_src(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Strip Rust line/block-doc comments and blank lines from a fn body so
/// the "first statement" check sees the first executable token, not a
/// doc-comment or a blank line.
fn first_executable_line(body: &str) -> String {
    // The one lexer (`openapp_test_source::walk`) blanks comments, so the first non-blank
    // line of its view is the first executable one.
    openapp_test_source::walk::lex(body)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_owned()
}

/// Blank out `//`-comments so a brace inside prose (or a `§`/`—` in a doc
/// comment) cannot be mistaken for the body brace.
///
/// **Byte-exact by construction.** Each masked byte becomes one ASCII space,
/// so the returned string has the SAME length as `src` and every byte offset
/// found in it indexes `src` identically. (Masking per `char` instead would
/// collapse the multi-byte `—`/`§` that this crate's rustdoc is full of into a
/// single space and silently shift every subsequent offset.)
fn mask_line_comments(src: &str) -> String {
    let mut out: Vec<u8> = src.as_bytes().to_vec();
    let mut i = 0usize;
    while i < out.len() {
        if out[i] == b'\n' {
            i += 1;
            continue;
        }
        if out[i] == b'/' && out.get(i + 1) == Some(&b'/') {
            while i < out.len() && out[i] != b'\n' {
                out[i] = b' ';
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    String::from_utf8(out).expect("masking writes ASCII spaces only")
}

/// Round `end` down to the next UTF-8 char boundary at or below it, so a
/// fixed-size body window can never split a multi-byte character.
fn floor_boundary(s: &str, mut end: usize) -> usize {
    end = end.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Advance past ASCII whitespace (newlines included).
fn skip_ws(src: &str, mut at: usize) -> usize {
    let b = src.as_bytes();
    while at < b.len() && b[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

/// If `src[at..]` opens with the WHOLE WORD `kw`, return the offset just past
/// it; otherwise `None`.
///
/// Whole-word matters in both directions: `pub` must not match inside
/// `pubkey`, and `const` must not match inside `constants`. The caller has
/// already established that `at` is at a token start (line start modulo
/// indent, or immediately after whitespace), so only the trailing edge needs
/// checking here.
fn skip_word(src: &str, at: usize, kw: &str) -> Option<usize> {
    let tail = src.get(at..)?.strip_prefix(kw)?;
    match tail.chars().next() {
        Some(c) if c.is_alphanumeric() || c == '_' => None,
        _ => Some(at + kw.len()),
    }
}

/// If the `pub` token at `at` opens a PUBLIC function declaration, return the
/// offset of the function's name; otherwise `None`.
///
/// # Why this is not `find("pub fn ")` (the W7 verifier's demonstrated hole)
///
/// The predecessor of this scanner searched for the literal token `pub fn `.
/// That is an ALLOW-LIST OF ONE SPELLING wearing a deny-by-default costume:
/// `pub const fn`, `pub unsafe fn`, `pub async fn` and `pub extern "C" fn` are
/// all public entry points that reach the same thread-local, and all four were
/// INVISIBLE to it — a new one could be added with no guard and this witness
/// stayed green, which is precisely the failure mode the deny-by-default
/// rework exists to eliminate. It was demonstrated, not theorised: a
/// `pub const fn` added to `scope.rs` did not move the report.
///
/// So the grammar is crossed properly:
///
/// ```text
/// pub [const] [async] [unsafe] [default] [extern "ABI"] fn NAME
/// ```
///
/// …with the qualifiers accepted in ANY order and any subset. Rust fixes their
/// order; this scan deliberately does not re-implement that rule, because its
/// job is to be blind to spelling rather than to agree with the parser about
/// which spellings are legal — a declaration the compiler rejects is not this
/// witness's problem, but a declaration it accepts and this scan cannot see
/// IS.
///
/// A RESTRICTED visibility (`pub(crate)`, `pub(super)`, `pub(in path)`) is not
/// public API and is rejected — the `(` immediately after `pub` is the
/// discriminator, and rejecting it keeps this scan's surface identical to the
/// one `lib.rs`'s "every public API entry point" sentence is about.
fn public_fn_name_start(src: &str, at: usize) -> Option<usize> {
    let mut i = skip_word(src, at, "pub")?;
    if src.as_bytes().get(i) == Some(&b'(') {
        return None; // pub(crate) / pub(super) / pub(in ..) — not public API
    }
    i = skip_ws(src, i);
    loop {
        if let Some(j) = skip_word(src, i, "fn") {
            return Some(skip_ws(src, j));
        }
        let mut advanced = None;
        for kw in ["const", "async", "unsafe", "default"] {
            if let Some(j) = skip_word(src, i, kw) {
                advanced = Some(j);
                break;
            }
        }
        if advanced.is_none() {
            if let Some(j) = skip_word(src, i, "extern") {
                let j = skip_ws(src, j);
                advanced = Some(if src.as_bytes().get(j) == Some(&b'"') {
                    // Cross the ABI string literal: `extern "C" fn`.
                    j + 1 + src.get(j + 1..)?.find('"')? + 1
                } else {
                    j
                });
            }
        }
        // Anything else after `pub` is not a function at all (`pub struct`,
        // `pub use`, `pub mod`, `pub const NAME: T`, `pub trait`, …).
        i = skip_ws(src, advanced?);
    }
}

/// Every PUBLIC function in `src`, as `(name, body_window)` — in every
/// spelling of a function declaration (see [`public_fn_name_start`]).
///
/// The body window starts immediately after the signature's opening brace —
/// located by scanning forward at PAREN DEPTH ZERO, so a parameter list, a
/// generic list (`<>` carries no braces) and a `where` clause are all crossed
/// correctly — and runs 600 bytes, comfortably past the first executable
/// statement of every function in the tier.
fn public_fns(src: &str) -> Vec<(String, String)> {
    let masked = mask_line_comments(src);
    let bytes = masked.as_bytes();
    let mut out = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = masked[search..].find("pub") {
        let at = search + rel;
        search = at + 3;
        // Only a declaration at the start of a line (modulo indent) counts —
        // never the token inside a string literal or a rustdoc code fence.
        let line_start = masked[..at].rfind('\n').map_or(0, |i| i + 1);
        if !masked[line_start..at].trim().is_empty() {
            continue;
        }
        let Some(name_start) = public_fn_name_start(&masked, at) else {
            continue;
        };
        let name_end = name_start
            + masked[name_start..]
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(0);
        let name = masked[name_start..name_end].to_string();
        if name.is_empty() {
            continue;
        }

        // Body brace = first `{` at paren depth 0 after the name.
        let mut depth = 0i32;
        let mut body_at = None;
        for (i, &b) in bytes.iter().enumerate().skip(name_end) {
            match b {
                b'(' => depth += 1,
                b')' => depth -= 1,
                b'{' if depth == 0 => {
                    body_at = Some(i);
                    break;
                }
                b';' if depth == 0 => break, // trait decl / no body
                _ => {}
            }
        }
        let Some(body_at) = body_at else { continue };
        let start = body_at + 1;
        let end = floor_boundary(src, start + 600);
        out.push((name, src[start..end].to_string()));
    }
    out
}

#[test]
fn every_method_has_assert_main_thread_as_first_statement() {
    // Ordered observable: real source-token evidence per discovered method.
    let mut report: Vec<(String, String, bool)> = Vec::new();
    for file in TIER {
        let src = read_src(file);
        let fns = public_fns(&src);

        // The `(file, fn-name)` key must be UNAMBIGUOUS in this file, or the
        // exemption table could silently cover two different methods.
        let mut seen = BTreeSet::new();
        let dupes: Vec<&str> = fns
            .iter()
            .filter(|(n, _)| !seen.insert(n.clone()))
            .map(|(n, _)| n.as_str())
            .collect();
        assert!(
            dupes.is_empty(),
            "{file} declares more than one `pub fn` with the same name \
             ({dupes:?}). This witness keys its exemption table on \
             (file, fn-name); an ambiguous key could exempt a method nobody \
             argued for. STRENGTHEN THE KEY (e.g. add the impl type) rather \
             than deleting this assertion."
        );

        for (name, body) in fns {
            let guard_is_first = first_executable_line(&body) == "assert_main_thread();";
            report.push(((*file).to_string(), name, guard_is_first));
        }
    }

    // The scanner must actually find the tier's surface. The pre-rework
    // revision of this witness hand-listed 18 entry points; the live tier is
    // far larger. A scanner that silently stopped matching (a syntax the
    // parser cannot see, a moved file) would otherwise produce a vacuous
    // green — this is the AP#15 no-empty-observable floor, and it is now a
    // FLOOR rather than the `== 18` equality the allow-list pinned, because
    // the entry-point set is expected to GROW.
    assert!(
        report.len() >= 18,
        "the entry-point scan found only {} public fns across {TIER:?} — the \
         hand-written predecessor of this witness already knew of 18. The \
         parser has drifted off the source. Report: {report:?}",
        report.len()
    );

    let exempt: BTreeSet<(&str, &str)> = EXEMPT.iter().map(|(f, n, _)| (*f, *n)).collect();

    let offenders: Vec<String> = report
        .iter()
        .filter(|(f, n, ok)| !*ok && !exempt.contains(&(f.as_str(), n.as_str())))
        .map(|(f, n, _)| format!("{f}::{n}"))
        .collect();

    assert!(
        offenders.is_empty(),
        "these public entry points have neither `assert_main_thread()` as \
         their FIRST executable statement nor an entry in this witness's \
         EXEMPT table: {offenders:?}\n\
         \n\
         `lib.rs` states \"every public API entry point asserts `ThreadId` \
         equality in debug builds\" and ARCH §4.3 repeats it. Either add the \
         guard, or add an EXEMPT entry stating WHY this method is outside the \
         rule (and, for a transitive-guard rationale, why the guarded \
         delegate is reached UNCONDITIONALLY — the `upgrade_read_only` \
         lesson).\n\
         full report: {report:?}"
    );

    // The exemption table must not rot either: an entry naming a method that
    // no longer exists, or one that has SINCE grown a guard, is dead weight
    // that would silently cover a future method of the same name.
    let live: BTreeSet<(&str, &str)> = report
        .iter()
        .filter(|(_, _, ok)| !*ok)
        .map(|(f, n, _)| (f.as_str(), n.as_str()))
        .collect();
    let stale: Vec<&str> = EXEMPT
        .iter()
        .filter(|(f, n, _)| !live.contains(&(*f, *n)))
        .map(|(_, n, _)| *n)
        .collect();
    assert!(
        stale.is_empty(),
        "these EXEMPT entries no longer describe an unguarded public fn \
         (the method was removed, renamed, or has since grown the guard): \
         {stale:?}. Delete them — a stale exemption is a hole waiting for a \
         future method of the same name."
    );
}
