//! ADVERSARIAL BREAK-IT suite, WAVE 6 — **the campaign turned on itself**
//! (branch `sv2-wave6`, frozen at `53b497b44` = the wave-5 witnesses on top of
//! the fix tip `e9de79d2a`).
//!
//! Five waves hunted SURFACES and found 56 defects. This wave changes METHOD.
//! Two jobs, both of which look at the campaign rather than at a new corner of
//! the crate:
//!
//! **JOB 1 — AP#18 audit of our own committed witnesses.** The wave-5 capstone
//! measured a 30% witness-quality defect rate and named three shapes:
//! (a) un-greenable witnesses (still RED after their own recommended fix);
//! (b) message-only measurements (the load-bearing number is in the panic
//! string while the assertion tests something weaker); (c) assertion messages
//! that state FALSE consequences. All 41 committed `w*` witnesses across
//! `adv_break_v2_wave4_*.rs` / `adv_break_v2_wave5_*.rs` were READ and RUN.
//!
//! **JOB 2 — interaction hunting.** Every wave analysed its own surface in
//! isolation. Wave-5 **MEMO-3** ("a signal read only by the memo comparison
//! becomes a dependency of the derived", `adv_break_v2_wave5_memo_eq.rs::w3`)
//! and the wave-4 **cap** findings are the SAME EDGE SET: `write_derived_memoized`
//! records the comparison's reads into `ComputationCell::deps`
//! (graph.rs:1165 pushes `comp`, graph.rs:1210 pops it only after `f()` returns),
//! and `ComputationCell::deps` is exactly what the P4.14.2 Kahn rank
//! (graph.rs:988-1036) builds its edges from. MEMO-3 states that link ITSELF —
//! in its panic message and in its module comment — so `w4`'s contribution is
//! not the connection but the CONSEQUENCE: a MEASURED, fully acyclic 12-node
//! pipeline that the injected edge rank-inverts into a re-run loop, reported
//! as a cycle, with a wrong value left behind.
//!
//! # What held — the `g*` pins
//!
//! The corpus is in far better shape than the 30% headline suggests. Running
//! all 117 tests in the wave-4/5 files: **75 pass, 42 fail — 41 of the 42 are
//! the intended `w*` RED witnesses, and 40 of those 41 fire at their own
//! HEADLINE assertion, not at a control or a precondition** (verified by
//! mapping every failure's `panicked at …:LINE` back to the assert sites in its
//! test body and reading the message at each). Exactly ONE is RED at its own
//! control (`w2` below) and exactly ONE green pin is RED (`w1` below). No `w*`
//! is `#[ignore]`d, 38 of 41 carry an explicit CONTROL arm, all 41 carry at
//! least two assertion sites, and all 357 in-crate `file.rs:line` citations
//! point inside the file they name (`g2`, `g5`). The flush-meter witness's
//! trailing residue assertion — a plausible bundling hazard, since it sits
//! AFTER the headline assert and has therefore never executed — is sound
//! (`g1`). On the JOB-2 side, a comparison-injected read edge is harmless
//! unless its producer is dirty in the SAME flush pass (`g4`), and even when it
//! is, the converged VALUES survive as long as the slotmap collect order still
//! agrees with dependency order (`g3`).
//!
//! # What broke — the `w*` witnesses
//!
//! * `w1` — `adv_break_v2_wave5_read_signal.rs::g6` is a committed GREEN PIN
//!   that is RED, and its failure message reports a hole through the finding-N2
//!   read-only seal that **does not exist**. Its assertion compares a source
//!   LINE NUMBER (`signal.rs:1229`), and the docs-only commit `e9de79d2a` moved
//!   `WeakSignal::upgrade` to line 1312. Shape (c): the message is the bug
//!   report and the bug report is false.
//! * `w2` — `adv_break_v2_wave5_read_signal.rs::w3` is RED at its OWN CONTROL
//!   ("re-derive the probe"), not at the defect it reports. The doctrine
//!   sentence it attacks was already rewritten by `e9de79d2a` — the commit
//!   directly below the witness commit — so its headline assertion is GREEN and
//!   its measurements never surface. Shape (a) + (c): neither of its two stated
//!   fixes can green it, and its message quotes source text that is not in the
//!   file it cites.
//! * `w3` — the wave-5 D-family (`adv_break_v2_wave5_derived_unit.rs`
//!   `w1`/`w2`/`w4`) recommends a fix that CANNOT green it. All three demand a
//!   return to baseline cell counts; their fix re-homes the mint into
//!   `rt.default_scope()`, which is documented as never disposed. Measured: 64
//!   `effect(..).persist()` calls resolving to the default scope leave +64
//!   computations resident forever. Shape (a).
//! * `w4` — **the interaction.** A memo comparison that reads the output of a
//!   derived which is dirty in the same flush pass injects a BACK EDGE into the
//!   Kahn rank, the rank becomes unsortable, and graph.rs:1027-1035 falls back
//!   to slotmap collect order — which is precisely the pre-P4.14.2 fixed point
//!   the Kahn rank was landed to remove. On a graph with no `set` anywhere and
//!   no cycle, that produces a false "cycle detected" panic AND leaves the
//!   pipeline at a wrong value. The CONTROL is the same graph one token apart.
//!
//! Deliberately NOT re-reported: MEMO-3 itself, the 17-link cap cliff, the
//! widget-index owner dimension, the partially-applied effect round, and every
//! other wave-1..5 finding. `w4` is the COMPOSITION, which no wave owned.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{
    derived, derived_with_eq, effect, guarded_effect, ReadSignal, Signal, SignalRuntime,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain. Every count
/// assertion is a DELTA against a per-test baseline.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook silenced; return the panic message if any.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

// -------------------------------------------------------------------------
// AP#15 source-presence helpers. JOB 1 audits FILES, so the corpus itself is
// the fixture: `src/` for the crate under test, `tests/` for the witnesses.
// -------------------------------------------------------------------------

fn crate_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn read_src(name: &str) -> String {
    let p = crate_dir().join("src").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

fn read_witness(name: &str) -> String {
    let p = crate_dir().join("tests").join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// Drop comment delimiters (the one lexer) AND Rust string-literal line continuations, then
/// collapse whitespace runs, so a probe matches a claim regardless of where
/// line wrapping falls. Mirrors the helper the wave-5 witnesses use on
/// themselves, plus the `\`-continuation strip they omit — without it a needle
/// silently fails to match any assertion message that wrapped mid-phrase,
/// which is how a source-presence probe rots without anyone noticing.
fn flattened(body: &str) -> String {
    openapp_test_source::walk::lex(body)
        .expect("source-presence input must lex")
        .without_delimiters()
        .replace("\\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The committed wave-4 / wave-5 witness files (the `_verify.rs` companions
/// are separate re-verification suites and are out of scope).
fn witness_files() -> Vec<String> {
    // Witness files live either directly in `tests/` or one level down in a
    // consolidated test target (`tests/<family>/`, see
    // scripts/consolidate_tests.py). Returned strings are relative to `tests/`
    // so `read_witness` can join them; the wave filter keys on the file name.
    let tests = crate_dir().join("tests");
    let mut out: Vec<String> = Vec::new();
    let mut dirs = vec![(tests.clone(), String::new())];
    for entry in std::fs::read_dir(&tests).expect("tests dir").flatten() {
        if entry.path().is_dir() {
            let d = entry.file_name().to_string_lossy().to_string();
            dirs.push((entry.path(), format!("{d}/")));
        }
    }
    for (dir, prefix) in dirs {
        for entry in std::fs::read_dir(&dir).expect("tests dir").flatten() {
            let n = entry.file_name().to_string_lossy().to_string();
            let is_wave =
                n.starts_with("adv_break_v2_wave4_") || n.starts_with("adv_break_v2_wave5_");
            if is_wave && !n.ends_with("_verify.rs") {
                out.push(format!("{prefix}{n}"));
            }
        }
    }
    out.sort();
    out
}

/// Every `pub fn` / `pub(crate) fn` in `src/` that hands out a writable
/// `Signal<T>`, rendered as `file.rs: signature` — the scan
/// `adv_break_v2_wave5_read_signal.rs::g6` performs.
///
/// **RE-KEYED (open-ledger card 7).** This used to emit `file.rs:LINE: sig`
/// while the fix it PRESCRIBES for `g6` is signature-only — so its arm and
/// its own prescription were keyed differently, which is the AP#18 shape (a)
/// this very file exists to police, committed inside the audit itself
/// (`adv_break_v2_wave6_meta_verify.rs::w1`). It now emits what it asks for.
/// The line number was never load-bearing: the property is "which functions
/// hand out a writable handle", and a location in a compared value goes stale
/// on any edit above it.
fn writable_signal_exits() -> Vec<String> {
    let mut offenders: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(crate_dir().join("src")).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let body = std::fs::read_to_string(&path).expect("read src file");
        for (i, line) in body.lines().enumerate() {
            let t = line.trim();
            if !t.starts_with("pub fn ") && !t.starts_with("pub(crate) fn ") {
                continue;
            }
            if t.contains("-> Signal<") || t.contains("-> Option<Signal<") {
                let _ = i; // the line number is deliberately NOT part of the key
                offenders.push(format!("{name}: {t}"));
            }
        }
    }
    offenders.sort();
    offenders
}

/// Drop the `file.rs:` (or legacy `file.rs:LINE:`) prefix, keeping only the
/// signature — the PROPERTY `g6` names, with the incidental location removed.
/// Retained after the re-keying above so the CONTROL still compares like with
/// like if a future `g6` re-acquires a prefix.
fn strip_line_numbers(v: &[String]) -> Vec<String> {
    v.iter()
        .map(|s| match s.find(": ") {
            Some(i) => s[i + 2..].to_string(),
            None => s.clone(),
        })
        .collect()
}

// #########################################################################
// RED WITNESSES
// #########################################################################

// =========================================================================
// W1 — a committed GREEN PIN must be GREEN, and when it is not, its message
//      must not report a defect that does not exist.
// =========================================================================
//
// `adv_break_v2_wave5_read_signal.rs::g6` scans all of `src/` for a public
// function returning a writable `Signal<T>` and asserts the result equals a
// hard-coded vector — WITH the source line number baked into the compared
// value:
//
//     assert_eq!(
//         offenders,
//         vec!["signal.rs:1229: pub fn upgrade(&self) -> Option<Signal<T>> {".to_string()],
//         "the ONLY function in the crate that hands out a writable `Signal<T>` …
//          Any other entry here is a hole through the N2 fix."
//     );
//
// The wave-5 witnesses were WRITTEN against `c9774c9c5` but COMMITTED at
// `53b497b44`, on top of `e9de79d2a` — a docs-only commit that added 117 lines
// to `signal.rs` and 13 to `derived.rs`. `WeakSignal::upgrade` moved from 1229
// to 1312. So `g6` has never been green on the branch it lives on.
//
// This test reproduces `g6`'s scan and splits it into two arms. The CONTROL
// asserts the PROPERTY `g6` names (line numbers stripped) — it holds; the seal
// is intact. The ARM asserts `g6`'s literal expectation still resolves — it
// does not, so `g6` is RED and its message tells a reader the read-only seal
// has been breached.
#[test]
fn w1_a_committed_green_pin_must_not_fail_because_a_source_line_moved() {
    let observed = writable_signal_exits();

    // Recover `g6`'s exact expectation from the committed witness, so this
    // test measures what `g6` actually asserts rather than a copy of it.
    let ro = read_witness("adv_3/adv_break_v2_wave5_read_signal.rs");
    let expected: Vec<String> = ro
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            let rest = t.strip_prefix("vec![\"")?;
            let end = rest.find("\".to_string()]")?;
            Some(rest[..end].to_string())
        })
        .collect();

    // ---- CONTROL: the property `g6` exists to guard still holds. ----------
    assert_eq!(
        strip_line_numbers(&observed),
        strip_line_numbers(&expected),
        "CONTROL BROKEN — the finding-N2 read-only seal itself has changed: the \
         set of public functions handing out a writable `Signal<T>` is no longer \
         the single `WeakSignal::upgrade`. Observed {observed:?}, `g6` expects \
         {expected:?}. If THIS arm fails, `g6` is failing for a real reason and \
         the witness below is mis-aimed."
    );

    // ---- THE ARM: no committed GREEN PIN may compare a source line number.
    //
    // AP#18 REPAIR (2026-07-27). This arm was `assert_eq!(observed, expected)`,
    // which was STRUCTURALLY UN-GREENABLE — the exact defect class this file
    // exists to police. `observed` comes from this file's own
    // `writable_signal_exits()`, which formats as `name:LINE: sig`; `expected`
    // is parsed out of `g6`'s committed literal. Applying this witness's OWN
    // suggested fix (drop the line number from `g6`) changes `expected` and
    // leaves `observed` untouched, so the two diverge permanently and the
    // witness can never flip. A maker doing exactly what the bug report asked
    // would still see it RED.
    //
    // The property actually at stake is not "these two lists match" — it is
    // "a regression pin must fail ONLY when its property fails, so its compared
    // value must not carry a source location". That is a source-presence check
    // (AP#15), it is what the finding recommends, and it greens the moment the
    // line number leaves `g6`.
    let line_keyed: Vec<&String> = expected
        .iter()
        .filter(|e| {
            // `file.rs:1234:` — a location embedded in a COMPARED value.
            e.split(".rs:")
                .nth(1)
                .is_some_and(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        })
        .collect();
    assert!(
        line_keyed.is_empty(),
        "A COMMITTED GREEN PIN COMPARES A SOURCE LINE NUMBER, AND ITS FAILURE \
         MESSAGE REPORTS A DEFECT THAT DOES NOT EXIST. Offending expectation(s): \
         {line_keyed:?}\n\
         \n\
         \n\
         MEASURED. Running the wave-4 + wave-5 corpus at this commit: 117 tests, \
         75 pass, 42 fail. 41 of the 42 are the intended `w*` RED witnesses. The \
         42nd is `adv_break_v2_wave5_read_signal.rs::g6`, a GREEN PIN, failing at \
         adv_break_v2_wave5_read_signal.rs:763 with\n\
         \x20   left:  [\"signal.rs:1312: pub fn upgrade(&self) -> Option<Signal<T>> {{\"]\n\
         \x20   right: [\"signal.rs:1229: pub fn upgrade(&self) -> Option<Signal<T>> {{\"]\n\
         under the message \"the ONLY function in the crate that hands out a \
         writable `Signal<T>` must be `WeakSignal::upgrade` … Any other entry \
         here is a hole through the N2 fix.\" The CONTROL above proves there is \
         no other entry and no hole: the two sets are IDENTICAL once the line \
         number is stripped.\n\
         \n\
         MECHANISM. `g6`'s assertion compares a value that embeds a SOURCE LINE \
         NUMBER (adv_break_v2_wave5_read_signal.rs:765). The wave-5 witnesses \
         were written against `c9774c9c5` and committed at `53b497b44`, on top of \
         `e9de79d2a` — a DOCS-ONLY commit (`docs(signals-v2): the update-panic \
         contract and the cycle doctrine say what is true`) that added 117 lines \
         to `src/signal.rs` and 13 to `src/derived.rs`. `WeakSignal::upgrade` \
         moved 1229 -> 1312. The pin has therefore never been green on the branch \
         it was landed on, and any future rustdoc edit above line 1312 re-breaks \
         it. It is the ONLY assertion in the 41-witness corpus whose COMPARED \
         VALUE (as opposed to its message) carries a source line number — every \
         other source-presence probe keys on text.\n\
         \n\
         CONSEQUENCE. This is the AP#18 failure mode inverted and it is worse \
         than a stale comment: a maintainer who runs the suite sees a GREEN PIN \
         — the class of test whose entire job is to say \"this property still \
         holds\" — reporting that the finding-N2 read-only seal has been \
         breached. The rational response is to go hunting a security-shaped \
         regression in `ReadSignal` that is not there. It also degrades the \
         corpus's signal-to-noise: the wave-4/5 files are expected to be RED, so \
         a 42nd failure hides inside 41 intended ones and nothing distinguishes \
         them.\n\
         \n\
         SUGGESTED FIX. Key the assertion on the SIGNATURE, not on the location: \
         in `g6`, map the scan's output through a `file.rs:LINE:` strip (or emit \
         `format!(\"{{name}}: {{t}}\")` without `i + 1`) and compare against \
         `vec![\"signal.rs: pub fn upgrade(&self) -> Option<Signal<T>> {{\"]`. The \
         line number adds no discriminating power — the file name plus the \
         signature already identifies the function uniquely — and removing it \
         makes the pin invariant under exactly the docs edits the project does \
         most. Then re-run the corpus and confirm the failure count drops from 42 \
         to 41."
    );
}

// =========================================================================
// W2 — a witness must be RED at the defect it reports, not at its own
//      CONTROL, and its message must not quote source text that is absent.
// =========================================================================
//
// `adv_break_v2_wave5_read_signal.rs::w3` reports that
// `Signal::new_shared_payload`'s "greppable spelling" exclusivity claim is
// false because `derived_with_eq` opens a second payload-cycle path. Its
// headline assertion is a three-way conjunction guarded by a CONTROL:
//
//     let claims_exclusive = signal_src
//         .contains("This is the ONLY constructor that can build a payload capable of forming");
//     assert!(claims_exclusive, "CONTROL BROKEN — signal.rs no longer carries the
//              exclusivity claim this witness is written against; re-derive the probe.");
//     assert!(!(claims_exclusive && hatch_is_ungated && !hatch_names_hazard), "<the finding>");
//
// At this commit `signal.rs` does not contain that sentence. `e9de79d2a` — the
// commit immediately BELOW the witness commit — rewrote the doctrine to
// "This is the only constructor …" plus a whole new "# Scope of the claim (do
// not read it wider)" section (signal.rs:465-485) that says exactly what the
// witness asks for. So `claims_exclusive == false`, the headline conjunction is
// FALSE, the headline assertion would be GREEN, and the only thing a maker sees
// is "re-derive the probe".
//
// CONTROL: the SAME witness's other two source probes (`hatch_is_ungated`)
// resolve fine, so neither the probe machinery nor this test's extraction is at
// fault — one needle rotted, and it is the load-bearing one.
#[test]
fn w2_a_witness_must_be_red_at_its_finding_not_at_its_own_control() {
    let ro = read_witness("adv_3/adv_break_v2_wave5_read_signal.rs");
    let signal_src = flattened(&read_src("signal.rs"));
    let derived_src = flattened(&read_src("derived.rs"));

    /// Pull the string literal of the first `.contains("…")` that appears
    /// after `anchor` in `body`.
    fn needle_after(body: &str, anchor: &str) -> Option<String> {
        let at = body.find(anchor)?;
        let rest = &body[at..];
        let c = rest.find(".contains(\"")? + ".contains(\"".len();
        let end = rest[c..].find("\")")?;
        Some(rest[c..c + end].to_string())
    }

    // ---- CONTROL: the witness's OTHER source probes still resolve. --------
    let hatch_a = needle_after(&ro, "let hatch_is_ungated =").expect("hatch probe present");
    assert!(
        derived_src.contains(&hatch_a),
        "CONTROL BROKEN — `w3`'s `hatch_is_ungated` probe no longer resolves \
         either ({hatch_a:?} absent from derived.rs), so this test cannot \
         distinguish \"one needle rotted\" from \"every needle rotted\" and its \
         extraction may simply be wrong."
    );

    // ---- THE ARM: the CONTROL predicate the finding hangs on. -------------
    let claim = needle_after(&ro, "let claims_exclusive =");
    let resolves = claim
        .as_deref()
        .map(|n| signal_src.contains(n))
        .unwrap_or(true);

    assert!(
        resolves,
        "A COMMITTED WITNESS IS RED AT ITS OWN CONTROL, AND ITS BUG REPORT QUOTES \
         SOURCE TEXT THAT IS NOT IN THE FILE IT CITES.\n\
         \n\
         MEASURED. `adv_break_v2_wave5_read_signal.rs::w3` fails at \
         adv_break_v2_wave5_read_signal.rs:1179 with the entire output \"CONTROL \
         BROKEN — signal.rs no longer carries the exclusivity claim this witness \
         is written against; re-derive the probe.\" — nothing else. The needle it \
         searches for is {claim:?}, and it is ABSENT from `src/signal.rs` at this \
         commit. Its headline assertion (adv_break_v2_wave5_read_signal.rs:1185) \
         is `!(claims_exclusive && hatch_is_ungated && !hatch_names_hazard)`; \
         with `claims_exclusive == false` that conjunction is false and the \
         headline is GREEN. The CONTROL above shows the witness's other probes \
         resolve, so this is one rotted needle, not a broken harness.\n\
         \n\
         MECHANISM. `e9de79d2a` — the commit DIRECTLY BELOW the witness commit \
         `53b497b44` — rewrote the payload-cycle doctrine. `signal.rs:466-467` \
         now reads \"This is the only constructor that can build a payload \
         capable of forming a reference cycle\" (lower-case \"only\"), and \
         `signal.rs:475-485` adds a section headed \"# Scope of the claim (do not \
         read it wider)\" stating that the claim \"is about payload-carried \
         cycles, and about nothing else\" and that \"an ordinary `Rc` captured by \
         a `derived`'s body, holding that same `derived`'s own handle, is an \
         equally immortal cycle built entirely on the default path\". \
         `derived.rs:77-89` carries the matching warning and the \
         `new_shared_payload` cross-reference. That IS `w3`'s suggested fix (a), \
         landed BEFORE `w3` was written.\n\
         \n\
         CONSEQUENCE — THIS IS AN AP#18 (a) FAILURE, BOTH WAYS. Fix (b) as stated cannot green `w3`, and \
         fix (a) greens it through its FIRST half alone (naming the hazard \
         at the hatch) — its SECOND half, retracting the exclusivity claim, \
         is what makes the doctrine TRUE rather than merely the test pass, \
         and is the half worth having: fix (a) \"signal.rs:434-437 must stop claiming \
         exclusivity\" makes `claims_exclusive` false, which is what fires the \
         CONTROL — so doing exactly what the report asks leaves the test RED at \
         the same line, with the same unhelpful message; fix (b) (bound `derived` \
         on `T: Send` and add a greppable escape) does not touch the needle \
         either. Meanwhile the finding's real measurements — the immortal derived \
         PAIR, the `WeakReadSignal` control at (1, 0) — live only in the headline \
         message and are never printed, so this is a shape-(b) message-only \
         measurement as well. And the message's verbatim quote of \
         signal.rs:434-437 is a shape-(c) falsehood: that text is not in the file.\n\
         \n\
         SUGGESTED FIX. Re-derive the probe against the shipped doctrine, as its \
         own control instructs: replace the needle with the sentence that is \
         actually there, and add the negative half the finding now needs — assert \
         that `signal.rs` carries the \"Scope of the claim\" disclaimer AND that \
         `derived_with_eq`'s own rustdoc names the hazard. If the conclusion is \
         that `e9de79d2a` already closed it, retire `w3` to a `g*` pin over the \
         corrected doctrine rather than leaving a RED test whose only output is \
         \"re-derive the probe\"."
    );
}

// =========================================================================
// W3 — a witness's recommended fix must be able to green the witness.
// =========================================================================
//
// The wave-5 D-family — `adv_break_v2_wave5_derived_unit.rs` `w1`, `w2` and
// `w4` — all report the same root cause (a computation minted while a DEAD
// `ScopeKey` sits on `Graph::scope_stack`) and all recommend the same repair,
// quoted verbatim from `w1`:
//
//     "have `current_or_default_scope_key` fall through to `rt.default_scope()`
//      when the stack top no longer resolves (`g.scopes.contains_key`)"
//
// and from `w4`: "`current_or_default_scope_key` should fall through to
// `rt.default_scope()` when the stack top no longer resolves in `g.scopes`".
//
// `w1` and `w4` then assert a return to BASELINE CELL COUNTS — `(0, 0)` deltas
// on both counters — and `w2` asserts that no stranded effect fires and that a
// `WeakSignal` to a cell those effects captured reports dead.
//
// The default scope cannot deliver any of that. `Signal::new`'s own rustdoc
// (signal.rs:410-415) says it plainly: "The default scope's lifetime is the
// thread's lifetime (process-end on the main thread); it is NEVER DISPOSED."
// An `effect(..).persist()` homed there is resident for the life of the
// process, still subscribed, still holding its captures. Re-homing the mint
// makes the leak VISIBLE (a `scope_count()`-tracked owner, a leak-sentinel row)
// without making it RECLAIMABLE — so a maker who does exactly what all three
// reports ask still sees three failing tests.
//
// CONTROL: a HANDLE-owned cell minted into the same default scope IS reclaimed
// on handle drop, so this is a property of `persist()`'s scope-ownership, not
// of the default scope being some special un-reclaimable arena.
#[test]
fn w3_a_witnesss_recommended_fix_must_be_able_to_green_the_witness() {
    const MINTS: usize = 64;

    let (control_residue, arm_residue) = on_main(|| {
        // ---- CONTROL: handle-owned mints into the default scope. ----------
        let base = settled();
        {
            let held: Vec<Signal<i32>> = (0..MINTS as i32).map(Signal::new).collect();
            assert_eq!(
                SignalRuntime::signal_count() - base.0,
                MINTS,
                "control setup: the cells must actually exist before we drop them"
            );
            drop(held);
        }
        let control_residue = (settled().0 - base.0, settled().1 - base.1);

        // ---- THE MEASUREMENT: the destination the D-family's fix names. ---
        let base = settled();
        for _ in 0..MINTS {
            // Byte-identical to the call the D-family witnesses make, and to
            // the CONTROL arm of `adv_break_v2_wave5_derived_unit.rs::w3`.
            effect(|| {});
        }
        // Every handle is gone; nothing in the process can reach these.
        SignalRuntime::flush();
        let arm_residue = (settled().0 - base.0, settled().1 - base.1);

        (control_residue, arm_residue)
    });

    assert_eq!(
        control_residue,
        (0, 0),
        "CONTROL BROKEN — a HANDLE-owned cell minted into the thread-local \
         default scope must still be reclaimed when its last handle drops; \
         measured {control_residue:?}. If this arm fails, the default scope is \
         un-reclaimable for everything and the witness below proves nothing \
         specific about `persist()`."
    );

    // The D-family's own text, read out of the committed witness.
    let d = flattened(&read_witness("adv_2/adv_break_v2_wave5_derived_unit.rs"));
    let fix_names_default_scope = d.contains("fall through to `rt.default_scope()`");
    let demands_full_reclamation = d.contains("IMMORTAL COMPUTATIONS")
        && d.contains("IMMORTAL COMPUTATION, NO DERIVED INVOLVED");

    assert!(
        !(fix_names_default_scope && demands_full_reclamation && arm_residue.1 > 0),
        "TWO COMMITTED WITNESSES RECOMMEND A FIX THAT CANNOT GREEN THEM (AP#18 \
         SHAPE (a)).\n\
         \n\
         MEASURED. {MINTS} `effect(|| {{}}).persist()` calls resolving to the \
         thread-local default scope — the destination all three reports name — \
         leave +{} computations and +{} signal cells resident after a `flush()` \
         and a graveyard drain, with every handle in the process gone. The \
         CONTROL, {MINTS} HANDLE-owned `Signal::new` mints into the SAME default \
         scope, settles to {control_residue:?}. So the default scope reclaims \
         what a handle owns and never reclaims what `persist()` gives it.\n\
         \n\
         SCOPE (CORRECTED, open-ledger card 7). The predicate below reads \
         `w1`'s and `w4`'s headlines ONLY, so the indictment is of TWO \
         witnesses. `::w2` is discussed here but is NOT read by the arm, and \
         its own fix text (retiring a derived unit should additionally \
         dispose the computations registered from its body that no live scope \
         claims) is a RECLAMATION fix that would green it. Saying THREE put \
         the load-bearing scope in the MESSAGE rather than in the ASSERTION — \
         the shape-(b) defect this file reports in others.\n\
         \n\
         MECHANISM. `adv_break_v2_wave5_derived_unit.rs::w1` asserts \
         `(d1 - d0, leaked) == (0, 0)` (derived_unit.rs:383) and `::w4` asserts \
         `(a1 - a0, ac1 - ac0) == (0, 0)` (derived_unit.rs:819) — both demand a \
         return to baseline cell counts. `::w2` (derived_unit.rs:570) asserts \
         `(after - before, weak.upgrade().is_some()) == (0, false)` — it demands \
         that the stranded effects stop firing and release their captures. Their \
         suggested fix is to make `current_or_default_scope_key` \"fall through to \
         `rt.default_scope()` when the stack top no longer resolves\". \
         `Signal::new`'s rustdoc (signal.rs:410-415) states that the default scope \
         \"is NEVER DISPOSED\"; `SignalScope::drop` is the only thing that sweeps \
         a scope's computation list, and nothing ever drops that one. So after the \
         fix the {MINTS} effects are still registered, still subscribed and still \
         holding their captures — `w1`/`w4` measure the same non-zero delta and \
         `w2` sees the same fires and the same live `WeakSignal`. `w1`'s stated \
         alternative (\"when `SignalScope::drop` SKIPS a derived, RE-HOME that \
         `ComputationCell::scope` to the default scope\") has the identical \
         destination, and its third option (\"turn the two silent skips into an \
         assertion that the resolved scope exists\") replaces a silent leak with a \
         panic, which is not green either.\n\
         \n\
         The reports are internally inconsistent about this: `::w3` \
         (derived_unit.rs:720) says \"Fixing the ownership (see `w1`) greens this \
         assertion via the `retired` branch\" — but the fix `w1` names retires \
         nothing.\n\
         \n\
         CONSEQUENCE. This is precisely the AP#18 failure the house rule exists to \
         prevent, at 3x: a maker does exactly what three bug reports ask, and all \
         three tests are still RED, with messages still headed \"IMMORTAL \
         COMPUTATIONS\". The predictable outcome is that the maker concludes the \
         suite is unreliable and stops trusting the other 38.\n\
         \n\
         SUGGESTED FIX (to the WITNESSES, which is what this assertion measures). \
         Split each of `w1`/`w2`/`w4` into the two claims they conflate: (i) a \
         VISIBILITY claim — a mint whose resolved scope no longer exists must be \
         re-homed to a scope that exists, `scope_count()`-visible and \
         leak-sentinel-recorded — which the `rt.default_scope()` fallback DOES \
         green; and (ii) a RECLAMATION claim — retiring a derived unit must also \
         dispose the computations its body registered that no live scope claims — \
         which needs the disposal `w2`'s last sentence already gestures at. State \
         (i)'s fix under (i) and (ii)'s fix under (ii), and this assertion greens \
         as soon as the reports stop pointing (ii) at the default scope.",
        arm_residue.1,
        arm_residue.0
    );
}

// =========================================================================
// W4 — THE INTERACTION. A memo comparison must not inject edges into the
//      flush's dependency rank.
// =========================================================================
//
// Two open findings, from two different waves, over the SAME data structure:
//
//   * wave-5 MEMO-3 (`adv_break_v2_wave5_memo_eq.rs::w3`) — the memo comparison
//     runs INSIDE the derived's still-open tracking window (graph.rs:1165
//     pushes `comp`; graph.rs:1210 pops it only after `f()` returns, and
//     `write_derived_memoized`'s STEP 2 (signal.rs:1198-1205) calls `eq` from
//     inside `f`), so a signal the comparison reads is recorded into
//     `ComputationCell::deps`.
//   * wave-4 (`adv_break_v2_wave4_scheduling.rs::w2`) — the cycle cap is
//     reachable from acyclic, effect-free application code, because the flush's
//     ordering is only as good as the edge set it is given.
//
// `ComputationCell::deps` IS the edge set. graph.rs:1000-1007 builds the Kahn
// rank by matching each dirty derived's `output` against every dirty derived's
// `deps`. A comparison-only read of a derived that is dirty in the SAME PASS
// therefore adds a producer->consumer edge the VALUE graph does not have. Point
// it backwards — a row's memo comparison consulting the pipeline's aggregate,
// which is the crate's own documented "route 4" shape (a comparison
// parameterised by a tolerance / epsilon / locale signal, memo_eq.rs:78-85) —
// and the rank becomes unsortable. graph.rs:1027-1035 then appends the
// unsortable remainder "in collect order", i.e. slotmap iteration order: the
// exact pre-P4.14.2 fixed point the Kahn rank was landed to remove, and the one
// `spec_s4g2_acyclic_fan_chain_adversarial_slot_order.rs` exists to forbid.
//
// SHAPE. ARCH §4.3 S4-G2: "each derived recomputes at most once per round,
// regardless of graph depth, CREATION ORDER, or slot reuse". A 12-node fan+chain
// `c0 = s`, `c_i = s + c_{i-1} + 1` (closed form `c_i = (i+1)*s + i`), wired
// through late-bound slots so that ALLOCATION order is the exact reverse of
// dependency order. No `Signal::set` appears in any closure; there is not one
// `effect` in the graph; there is no cycle.
//
// CONTROL: the identical graph whose comparisons read NOTHING. One token apart.
#[test]
fn w4_a_memo_comparison_must_not_inject_edges_into_the_flush_rank() {
    /// What the memo comparison consults.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum EqReads {
        /// Nothing — the CONTROL.
        Nothing,
        /// The pipeline aggregate (the chain tail), which is dirty in the
        /// same pass as the rows that read it.
        Aggregate,
    }

    const N: usize = 12;

    thread_local! {
        static AGG: RefCell<Option<ReadSignal<i64>>> = const { RefCell::new(None) };
    }

    type Slot = Rc<RefCell<Option<ReadSignal<i64>>>>;

    /// `(tripped, tail value, per-node recompute counts)` for one build.
    fn run(mode: EqReads) -> (Option<String>, i64, Vec<usize>) {
        let s = Signal::new(0_i64);
        let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let slots: Vec<Slot> = (0..N).map(|_| Rc::new(RefCell::new(None))).collect();
        let mut held: Vec<ReadSignal<i64>> = Vec::new();

        // Create the TAIL first and the HEAD last: allocation order is the
        // exact reverse of dependency order. Every node also reads `s`, so a
        // single `s.set` dirties all N at once.
        for idx in (0..N).rev() {
            let s = s.clone();
            let spy = Rc::clone(&spy);
            let prev: Option<Slot> = (idx > 0).then(|| Rc::clone(&slots[idx - 1]));
            let is_tail = idx == N - 1;
            let d = derived_with_eq(
                move |a: &i64, b: &i64| {
                    // An adaptive epsilon that scales with the aggregate. The
                    // tail does not consult itself (a self-edge is a different,
                    // already-pinned shape).
                    let tol = match mode {
                        EqReads::Nothing => 0,
                        EqReads::Aggregate if is_tail => 0,
                        EqReads::Aggregate => {
                            AGG.with(|t| t.borrow().as_ref().map(|r| r.get()).unwrap_or(0))
                                / 1_000_000_000
                        }
                    };
                    (a - b).abs() <= tol
                },
                move || {
                    spy.borrow_mut().push(idx);
                    let p = prev
                        .as_ref()
                        .and_then(|sl| sl.borrow().as_ref().map(|r| r.get()));
                    match p {
                        Some(v) => s.get() + v + 1,
                        None => s.get(),
                    }
                },
            );
            *slots[idx].borrow_mut() = Some(d.clone());
            held.push(d);
        }
        let tail = slots[N - 1].borrow().as_ref().expect("tail built").clone();
        AGG.with(|t| *t.borrow_mut() = Some(tail.clone()));

        // Two warm-up writes: the closures pick up their real predecessor deps
        // (the late-bound slot was empty at registration) and the comparisons
        // record their reads.
        for v in [1_i64, 2] {
            let s = s.clone();
            let _ = catch_msg(move || {
                s.set(v);
                SignalRuntime::flush();
            });
        }

        // THE MEASURED ROUND.
        spy.borrow_mut().clear();
        let tripped = catch_msg({
            let s = s.clone();
            move || {
                s.set(7);
                SignalRuntime::flush();
            }
        });
        let tail_val = tail.peek();
        let mut counts = vec![0usize; N];
        for &i in spy.borrow().iter() {
            counts[i] += 1;
        }

        AGG.with(|t| *t.borrow_mut() = None);
        for sl in &slots {
            *sl.borrow_mut() = None;
        }
        drop((slots, held, tail, s));
        SignalRuntime::drain_graveyard();
        (tripped, tail_val, counts)
    }

    // The ARM runs FIRST so it observes a pristine slotmap; the CONTROL is
    // order-independent (that is what the Kahn rank buys) and runs after.
    let (arm, control) = on_main(|| {
        let arm = run(EqReads::Aggregate);
        let control = run(EqReads::Nothing);
        (arm, control)
    });

    let expect = N as i64 * 7 + (N as i64 - 1);
    let once = vec![1_usize; N];

    // ---- CONTROL: identical graph, comparisons read nothing. --------------
    assert_eq!(
        (control.0.clone(), control.1, control.2.clone()),
        (None, expect, once.clone()),
        "CONTROL BROKEN — the SAME reverse-creation-order acyclic fan+chain, \
         whose memo comparisons read nothing, must converge to the closed form \
         {expect} with each of the {N} nodes recomputing EXACTLY ONCE (ARCH §4.3 \
         S4-G2, 'regardless of graph depth, creation order, or slot reuse'). \
         Measured panic={:?}, tail={}, counts={:?}. If this arm fails, the graph \
         shape itself is at fault and the witness below is mis-aimed.",
        control.0,
        control.1,
        control.2
    );

    // ---- THE ARM: the comparisons consult the aggregate. ------------------
    assert_eq!(
        (arm.0.clone(), arm.1, arm.2.clone()),
        (None, expect, once),
        "A MEMO COMPARISON REWRITES THE FLUSH'S DEPENDENCY RANK, AND A FULLY \
         ACYCLIC GRAPH IS REPORTED AS A CYCLE WITH A WRONG VALUE LEFT BEHIND.\n\
         \n\
         MEASURED. A {N}-node fan+chain (`c0 = s`, `c_i = s + c_{{i-1}} + 1`; no \
         `Signal::set` in any closure, not one `effect` in the graph, no cycle) \
         where each row's `memo_eq` consults the pipeline aggregate as an \
         adaptive epsilon:\n\
         \x20   panic   = {:?}\n\
         \x20   tail    = {} (closed form {expect}) — the flush was ABANDONED \
         mid-round and the pipeline is left permanently wrong\n\
         \x20   per-node recomputes = {:?}\n\
         The CONTROL — the byte-identical graph with `EqReads::Nothing`, i.e. one \
         token apart — converges to {expect} with counts {:?}.\n\
         \n\
         MECHANISM — THIS IS TWO OPEN FINDINGS COMPOSING OVER ONE DATA \
         STRUCTURE. (SCOPE CORRECTED, open-ledger card 7: wave-5 MEMO-3 \
         already states the link, verbatim, in both its panic message and its \
         module comment. What was NOT owned, and is this witness's actual \
         contribution, is the measured consequence below.) (1) wave-5 MEMO-3 \
         (`adv_break_v2_wave5_memo_eq.rs::w3`): the memo comparison runs inside \
         the derived's still-open tracking window — `run_computation` pushes \
         `comp` at graph.rs:1165 and `PopOnDrop` pops it only after `f()` returns \
         (graph.rs:1210), while `write_derived_memoized`'s STEP 2 \
         (signal.rs:1198-1205) invokes `eq` from INSIDE `f` — so every signal the \
         comparison reads is recorded into `ComputationCell::deps`. (2) \
         `ComputationCell::deps` is the edge set the P4.14.2 Kahn rank is built \
         from: graph.rs:1000-1007 maps each dirty derived's `output` into \
         `producer_of` and then, for every dirty derived, draws an edge from each \
         `dep` that `producer_of` resolves. A comparison-only read of a derived \
         that is dirty in the SAME PASS therefore adds a producer->consumer edge \
         the value graph does not have. Here it points BACKWARDS — every row \
         reads the tail — so the rank is unsortable, `order.len() < n`, and \
         graph.rs:1027-1035 appends the remainder \"in collect order\": slotmap \
         iteration order. That is the pre-P4.14.2 fixed point verbatim, the one \
         `spec_s4g2_acyclic_fan_chain_adversarial_slot_order.rs` was written to \
         forbid and whose own header calls out \"slot reuse made slot order \
         diverge from dependency order and acyclic graphs false-tripped the cycle \
         cap\". With allocation order reversed the wavefront advances one link per \
         pass, `iter_count` climbs to 9, and graph.rs:1052 returns \
         `FlushOutcome::CycleHit` from the middle of the round.\n\
         \n\
         The comparison is doing nothing the crate does not invite. \
         `derived_with_eq`'s rustdoc (derived.rs:153-155) and the call-site \
         comment (signal.rs:1198-1199) both say the comparison \"may freely read, \
         write, mint or drop signals\", and `memo_eq.rs:78-85`'s \"route 4\" \
         explicitly offers a comparison parameterised by a tolerance / epsilon / \
         locale. An adaptive epsilon that scales with the aggregate is that route, \
         written the obvious way.\n\
         \n\
         CONSEQUENCE — WORSE THAN EITHER PART. MEMO-3 alone costs spurious \
         re-runs. The cap findings alone need 17 chain links plus a summary. \
         Composed, {N} links suffice, and the damage is not a re-run: in DEBUG the \
         app hard-panics \"cycle detected at computation …; re-run depth 9 exceeded \
         iteration cap 8\" naming a node that is in no cycle; in RELEASE \
         `flush_graph` returns from the middle of the round, so the rest of the \
         frame's derived work AND the entire effect phase are skipped and the \
         pipeline is left at {} instead of {expect} — a wrong, silently-stale \
         value with `log::error!` the only trace. It also silently un-does \
         P4.14.2: the Kahn rank still exists, but any `memo_eq` read of a \
         same-pass derived output switches the round back to slotmap order for \
         EVERY node in it, which is why S4-G2's \"regardless of creation order\" \
         stops holding.\n\
         \n\
         SUGGESTED FIX. This is MEMO-3's fix, and closing MEMO-3 closes this: run \
         the comparison outside the TRACKING window as well as outside the graph \
         borrow. Either (a) wrap the `eq` call in `write_derived_memoized` STEP 2 \
         (signal.rs:1198-1205) in the same untracked suppression `peek` uses, or \
         (b) hoist the compare-and-write out of the recompute closure so \
         `run_computation` performs the memo after `PopOnDrop` has popped `comp`. \
         Under either, a comparison's reads never enter `ComputationCell::deps`, \
         the Kahn rank sees only the value graph, this test's arm converges to \
         {expect} with counts {:?}, and the CONTROL is untouched. Ranking over the \
         transitive dirty closure (wave-4 `w2`'s suggested fix) does NOT close it \
         — the injected back edge is still a back edge in the closure.",
        arm.0,
        arm.1,
        arm.2,
        control.2,
        arm.1,
        vec![1_usize; N]
    );
}

// #########################################################################
// GREEN PINS — attacks that FAILED. Evidence of attack depth, and the
// regression pins for what the audit found SOUND.
// #########################################################################

// =========================================================================
// G1 — the flush-meter witness's trailing residue assertion is sound.
// =========================================================================
//
// `adv_break_v2_wave5_flush_meter.rs::w1` places a leak check AFTER its
// headline assertion (flush_meter.rs:332): `assert_eq!(settled(), base, "leak:
// …")`. That is the classic bundling hazard — the headline currently panics
// first, so nobody has ever executed the tail, and if the tail failed the
// witness would stay RED after its own fix (AP#18 shape (a)) for an unrelated
// reason. This reproduces w1's graph with SEVEN pumps instead of nine — one
// below `FLUSH_ITER_CAP` — so the flush converges and the tail actually runs.
// It is clean: the bundled assertion is not a second defect.
#[test]
fn g1_a_converging_nested_flush_pump_leaves_no_residue() {
    on_main(|| {
        let base = settled();
        let row = Signal::new(0_i32);
        let view = {
            let row = row.clone();
            derived(move || row.get() * 2)
        };
        let trigger = Signal::new(0_i32);
        let pump = {
            let (trigger, row) = (trigger.clone(), row.clone());
            guarded_effect(move || {
                if trigger.get() == 0 {
                    return;
                }
                for i in 1..=7_i32 {
                    row.set(i);
                    SignalRuntime::flush();
                }
            })
        };
        trigger.set(1);
        assert_eq!(
            catch_msg(SignalRuntime::flush),
            None,
            "setup: seven nested pumps must stay below FLUSH_ITER_CAP = 8, or \
             this pin is measuring the cap trip instead of the residue"
        );
        assert_eq!(view.peek(), 14, "the derived must have converged to 7 * 2");
        drop((row, view, trigger, pump));
        assert_eq!(
            settled(),
            base,
            "a converged nested-flush pump must leave no residue — the trailing \
             assertion `adv_break_v2_wave5_flush_meter.rs::w1` bundles behind its \
             headline is sound, so fixing the meter greens that witness outright"
        );
    });
}

// =========================================================================
// G2 — corpus hygiene: no `#[ignore]`, and every witness has a second oracle.
// =========================================================================
//
// The AP#15 / AP#18 house rules a witness suite can rot against, checked over
// all 41 committed `w*`: none is `#[ignore]`d (the wave-4/5 files are meant to
// be RED, and an `#[ignore]` would silently retire a live finding), and every
// one carries at least two assertion sites — a control/precondition plus the
// headline — so a band-aid that greens one oracle cannot green the test.
#[test]
fn g2_no_committed_witness_is_ignored_and_every_one_has_a_second_oracle() {
    let mut total = 0usize;
    let mut ignored: Vec<String> = Vec::new();
    let mut single_oracle: Vec<String> = Vec::new();

    for f in witness_files() {
        let body = read_witness(&f);
        let lines: Vec<&str> = body.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            let Some(rest) = l.strip_prefix("fn w") else {
                continue;
            };
            if !rest.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            total += 1;
            let name = format!(
                "{f}::{}",
                l.trim_start_matches("fn ").split('(').next().unwrap()
            );
            if lines[i.saturating_sub(4)..i]
                .iter()
                .any(|p| p.contains("#[ignore]"))
            {
                ignored.push(name.clone());
            }
            let end = lines[i..]
                .iter()
                .position(|x| *x == "}")
                .map(|o| i + o)
                .unwrap_or(lines.len());
            let sites = lines[i..end]
                .iter()
                .filter(|b| {
                    let t = b.trim_start();
                    t.starts_with("assert!(")
                        || t.starts_with("assert_eq!(")
                        || t.starts_with("assert_ne!(")
                })
                .count();
            if sites < 2 {
                single_oracle.push(name);
            }
        }
    }

    // w5-140: the wave-4 + wave-5 corpus carries 40 witnesses.
    assert_eq!(
        total, 40,
        "the wave-4 + wave-5 corpus should carry 40 `w*` witnesses"
    );
    assert!(
        ignored.is_empty(),
        "a RED witness must never be `#[ignore]`d — that silently retires a live \
         finding: {ignored:?}"
    );
    assert!(
        single_oracle.is_empty(),
        "every `w*` must carry at least two assertion sites (control/precondition \
         + headline) so a single-oracle band-aid cannot green it: {single_oracle:?}"
    );
}

// =========================================================================
// G3 — the injected edge does not corrupt VALUES when collect order still
//      agrees with dependency order.
// =========================================================================
//
// `w4`'s attack has two halves: the phantom back edge makes the rank
// unsortable, and the collect-order fallback then runs the nodes in the wrong
// order. Build the SAME graph in forward creation order — so slotmap order
// still agrees with dependency order — and the fallback is harmless to the
// values: the pipeline converges to its closed form. (It costs each node an
// extra recompute, which is the S4-G2 violation `w4` reports; this pin is about
// value integrity, which held.)
#[test]
fn g3_the_injected_edge_does_not_corrupt_values_in_forward_creation_order() {
    thread_local! {
        static AGG3: RefCell<Option<ReadSignal<i64>>> = const { RefCell::new(None) };
    }
    const N: usize = 12;

    let (tripped, tail_val) = on_main(|| {
        let s = Signal::new(0_i64);
        let mut chain: Vec<ReadSignal<i64>> = Vec::new();
        for idx in 0..N {
            let s = s.clone();
            let prev = chain.last().cloned();
            let is_tail = idx == N - 1;
            chain.push(derived_with_eq(
                move |a: &i64, b: &i64| {
                    let tol = if is_tail {
                        0
                    } else {
                        AGG3.with(|t| t.borrow().as_ref().map(|r| r.get()).unwrap_or(0))
                            / 1_000_000_000
                    };
                    (a - b).abs() <= tol
                },
                move || match &prev {
                    Some(p) => s.get() + p.get() + 1,
                    None => s.get(),
                },
            ));
        }
        let tail = chain.last().expect("built").clone();
        AGG3.with(|t| *t.borrow_mut() = Some(tail.clone()));
        SignalRuntime::flush();
        let tripped = catch_msg({
            let s = s.clone();
            move || {
                s.set(7);
                SignalRuntime::flush();
            }
        });
        let tail_val = tail.peek();
        AGG3.with(|t| *t.borrow_mut() = None);
        drop((chain, tail, s));
        SignalRuntime::drain_graveyard();
        (tripped, tail_val)
    });

    assert_eq!(
        tripped, None,
        "a forward-built acyclic chain whose comparisons read the aggregate must \
         not trip the cap"
    );
    assert_eq!(
        tail_val,
        N as i64 * 7 + (N as i64 - 1),
        "and it must converge to its closed form — the injected rank edge costs \
         ordering, not value integrity, when collect order already agrees with \
         dependency order"
    );
}

// =========================================================================
// G4 — an injected edge whose producer is NOT dirty in the same pass is
//      inert.
// =========================================================================
//
// The precise boundary of `w4`. `producer_of` (graph.rs:993-999) is built only
// over the CURRENTLY-dirty derived set, so a comparison-only read of a derived
// that is not dirty in this pass resolves to nothing and draws no edge. Same
// reverse-creation-order graph as `w4`'s arm, same comparison read — but
// pointed at a derived that is downstream-only (it reads the tail and nothing
// the write touches), so it becomes dirty only AFTER the rows have run. It
// converges once per node. This is what makes `w4` a statement about the
// same-pass case specifically, and not about comparison reads in general.
#[test]
fn g4_a_comparison_read_of_a_non_dirty_producer_injects_no_rank_edge() {
    thread_local! {
        static AGG4: RefCell<Option<ReadSignal<i64>>> = const { RefCell::new(None) };
    }
    const N: usize = 12;
    type Slot4 = Rc<RefCell<Option<ReadSignal<i64>>>>;

    let (tripped, tail_val, counts) = on_main(|| {
        let s = Signal::new(0_i64);
        let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let slots: Vec<Slot4> = (0..N).map(|_| Rc::new(RefCell::new(None))).collect();
        let mut held: Vec<ReadSignal<i64>> = Vec::new();
        for idx in (0..N).rev() {
            let s = s.clone();
            let spy = Rc::clone(&spy);
            let prev: Option<Slot4> = (idx > 0).then(|| Rc::clone(&slots[idx - 1]));
            let d = derived_with_eq(
                move |a: &i64, b: &i64| {
                    let tol = AGG4.with(|t| t.borrow().as_ref().map(|r| r.get()).unwrap_or(0))
                        / 1_000_000_000;
                    (a - b).abs() <= tol
                },
                move || {
                    spy.borrow_mut().push(idx);
                    let p = prev
                        .as_ref()
                        .and_then(|sl| sl.borrow().as_ref().map(|r| r.get()));
                    match p {
                        Some(v) => s.get() + v + 1,
                        None => s.get(),
                    }
                },
            );
            *slots[idx].borrow_mut() = Some(d.clone());
            held.push(d);
        }
        let tail = slots[N - 1].borrow().as_ref().expect("tail").clone();
        // Downstream-only: reads the tail and NOTHING the measured write
        // touches, so it cannot be dirty in the rows' own pass.
        let epsilon = {
            let tail = tail.clone();
            derived(move || tail.get() / 1_000_000_000)
        };
        AGG4.with(|t| *t.borrow_mut() = Some(epsilon.clone()));
        for v in [1_i64, 2] {
            let s = s.clone();
            let _ = catch_msg(move || {
                s.set(v);
                SignalRuntime::flush();
            });
        }
        spy.borrow_mut().clear();
        let tripped = catch_msg({
            let s = s.clone();
            move || {
                s.set(7);
                SignalRuntime::flush();
            }
        });
        let tail_val = tail.peek();
        let mut counts = vec![0usize; N];
        for &i in spy.borrow().iter() {
            counts[i] += 1;
        }
        AGG4.with(|t| *t.borrow_mut() = None);
        for sl in &slots {
            *sl.borrow_mut() = None;
        }
        drop((slots, held, tail, epsilon, s));
        SignalRuntime::drain_graveyard();
        (tripped, tail_val, counts)
    });

    assert_eq!(
        tripped, None,
        "no cap trip when the injected producer is not dirty"
    );
    assert_eq!(
        tail_val,
        N as i64 * 7 + (N as i64 - 1),
        "the chain converges to its closed form"
    );
    assert_eq!(
        counts,
        vec![1_usize; N],
        "and S4-G2 holds exactly — one recompute per node — because \
         `producer_of` (graph.rs:993-999) only ranks the CURRENTLY-dirty derived \
         set, so a read of a not-yet-dirty producer draws no edge"
    );
}

// =========================================================================
// G5 — every in-crate `file.rs:line` citation in the corpus is inside its
//      file.
// =========================================================================
//
// The wave-4/5 witness messages carry 357 `file.rs:LINE` citations into this
// crate's own `src/`. Because `e9de79d2a` grew `signal.rs` by 117 lines and
// `derived.rs` by 13 BETWEEN the commit the wave-5 witnesses were written
// against and the commit they were landed on, the wave-5 citations into those
// two files are stale by ~83 and ~13 lines respectively. That is prose drift
// and costs a reader a `grep`; this pin holds the harder line — no citation
// points PAST the end of the file it names, i.e. none is nonsense — which is
// the property that would flip if a witness were copied wholesale from another
// crate or another branch. `w1` covers the one case where the drift is not
// prose but a load-bearing assertion.
#[test]
fn g5_no_witness_cites_a_source_line_past_the_end_of_its_file() {
    let mut checked = 0usize;
    let mut out_of_range: Vec<String> = Vec::new();

    for f in witness_files() {
        let body = read_witness(&f);
        let bytes = body.as_bytes();
        let mut i = 0usize;
        while let Some(pos) = body[i..].find(".rs:") {
            let at = i + pos;
            let mut start = at;
            while start > 0 && {
                let c = bytes[start - 1];
                c.is_ascii_alphanumeric() || c == b'_'
            } {
                start -= 1;
            }
            let mut end = at + 4;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            i = end.max(at + 4);
            let name = &body[start..at];
            let digits = &body[at + 4..end];
            if name.is_empty() || digits.is_empty() {
                continue;
            }
            let target = crate_dir().join("src").join(format!("{name}.rs"));
            if !target.exists() {
                continue;
            }
            let Ok(n) = digits.parse::<usize>() else {
                continue;
            };
            let len = std::fs::read_to_string(&target)
                .expect("read src")
                .lines()
                .count();
            checked += 1;
            if n == 0 || n > len {
                out_of_range.push(format!("{f}: {name}.rs:{n} (file has {len} lines)"));
            }
        }
    }

    assert!(
        checked >= 300,
        "the citation scan should find the corpus's ~357 in-crate `file.rs:line` \
         references; it found {checked}, so the scan is mis-aimed"
    );
    assert!(
        out_of_range.is_empty(),
        "no witness may cite a source line past the end of the file it names \
         ({checked} citations checked): {out_of_range:?}"
    );
}
