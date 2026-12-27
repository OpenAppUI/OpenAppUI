//! WAVE 6 **VERIFICATION** of `adv_break_v2_wave6_meta.rs` — the skeptic's
//! pass over the meta-audit (branch `sv2-wave6`, frozen at `53b497b44`).
//!
//! The meta-audit turned AP#18 on the corpus. This file turns AP#18 on the
//! meta-audit. Default position: every finding is wrong until measured.
//!
//! # What I could not refute (the `g*` pins)
//!
//! * `g1` — W6-META-3's load-bearing measurement reproduces exactly: 64
//!   `effect(|| {}).persist()` calls resolving to the thread-local default
//!   scope leave +64 computations resident forever, while 64 HANDLE-owned
//!   `Signal::new` mints into the same scope settle to (0, 0). The default
//!   scope really is the wrong destination for a RECLAMATION claim.
//! * `g2` — W6-META-1's mechanism reproduces:
//!   `adv_break_v2_wave5_read_signal.rs::g6` is a committed GREEN PIN that is
//!   RED, and the two compared sets are identical once the `file.rs:LINE:`
//!   prefix is stripped.
//! * `g3` — W6-INTERACT-1's CONTROL is sound: the same reverse-creation-order
//!   fan+chain with comparisons that read nothing converges to the closed form
//!   with each node recomputing exactly once.
//! * `g4` — the corpus-uniqueness claim holds: exactly one assertion in the
//!   41-witness corpus embeds a source line number in a COMPARED value.
//! * `g5` — the Kahn collect-order fallback documents itself as the cyclic
//!   path, which is what makes one of W6-INTERACT-1's attributions wrong.
//!
//! # What I could refute (the `w*` witnesses)
//!
//! Three of the four findings overreach in the same direction, and the fourth
//! carries the very AP#18 defect it reports in others:
//!
//! * `w1` — W6-META-1's own witness cannot be greened by the fix its own
//!   message prescribes. The message says to key `g6` on the SIGNATURE
//!   (`vec!["signal.rs: pub fn upgrade…"]`, no line number) while the witness's
//!   own scan still emits `format!("{name}:{}: {t}", i + 1)`. Apply the
//!   prescribed fix and the arm compares `signal.rs:1312: …` against
//!   `signal.rs: …` and stays RED.
//! * `w2` — "Neither stated fix can green `w3`" is false. `w3`'s fix (a) is an
//!   explicit disjunction — "name the hazard AT the hatch … and signal.rs
//!   must stop claiming exclusivity (**this assertion greens on either**)" —
//!   and the hazard-naming half alone greens `w3` outright, control included.
//!   `e9de79d2a` happened to land BOTH halves, and it is the second half that
//!   fires the control.
//! * `w3` — "THREE COMMITTED WITNESSES RECOMMEND A FIX THAT CANNOT GREEN THEM"
//!   rests on a predicate that only reads `w1`'s and `w4`'s headline strings.
//!   `derived_unit.rs::w2`'s own SUGGESTED FIX ends "Retiring a derived unit
//!   should additionally dispose the computations registered from its body
//!   that no live scope claims" — a reclamation fix that does green `w2`. The
//!   claim is true of two witnesses, not three.
//! * `w4` — "Nobody had connected them" is refuted verbatim by the prior wave.
//!   `adv_break_v2_wave5_memo_eq.rs::w3` already says, in its module comment
//!   AND in its panic message, that "the dep set is what the flush's Kahn
//!   ranking builds its edges from (graph.rs:997-1007), a comparison-only read
//!   also injects a false producer→consumer edge into the scheduler". The
//!   demonstrated CONSEQUENCE (false cycle panic + wrong converged value) is
//!   new and valuable; the connection is not.
//!
//! Every `w*` here asserts the CORRECT behaviour and is RED today. None of
//! them re-reports a wave-1..5 finding: they are all statements about the
//! wave-6 meta-audit's own claims.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::{derived_with_eq, effect, ReadSignal, Signal, SignalRuntime};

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
// AP#15 source-presence helpers. The subject under audit is a FILE, so the
// corpus is the fixture.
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

/// Strip comment markers AND Rust string-literal line continuations, then
/// collapse whitespace, so a needle matches regardless of where wrapping
/// falls. The one lexer (`openapp_test_source::walk`) drops every comment's delimiters.
fn flattened(body: &str) -> String {
    openapp_test_source::walk::lex(body)
        .expect("source-presence input must lex")
        .without_delimiters()
        .replace("\\\n", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The committed wave-4 / wave-5 witness files.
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

/// Every `pub fn` / `pub(crate) fn` in `src/` handing out a writable
/// `Signal<T>`, rendered `file.rs:LINE: signature` — `g6`'s scan, reproduced.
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
                offenders.push(format!("{name}:{}: {t}", i + 1));
            }
        }
    }
    offenders.sort();
    offenders
}

/// Drop a leading `file.rs:LINE:` prefix, keeping only the signature.
fn strip_line_numbers(v: &[String]) -> Vec<String> {
    v.iter()
        .map(|s| match s.find(": ") {
            Some(i) => s[i + 2..].to_string(),
            None => s.clone(),
        })
        .collect()
}

// #########################################################################
// RED WITNESSES — the meta-audit's own AP#18 and novelty defects.
// #########################################################################

// =========================================================================
// W1 — a witness's ARM and the fix its own message prescribes must be keyed
//      the same way.
// =========================================================================
//
// W6-META-1 reports that `adv_break_v2_wave5_read_signal.rs::g6` compares a
// value carrying a source line number, and prescribes exactly one repair in
// its message:
//
//     "Key the assertion on the SIGNATURE, not on the location: in `g6`, map
//      the scan's output through a `file.rs:LINE:` strip (or emit
//      `format!("{name}: {t}")` without `i + 1`) and compare against
//      `vec!["signal.rs: pub fn upgrade(&self) -> Option<Signal<T>> {"]`."
//
// A maker who does that edits `g6` — the file W6-META-1's own witness reads
// its expectation OUT of. But that witness's own scan
// (`writable_signal_exits`, wave6_meta.rs:203-224) still emits
// `format!("{name}:{}: {t}", i + 1)`, and its ARM compares that RAW against
// the extracted literal. Post-fix the arm compares
// `["signal.rs:1312: pub fn upgrade…"]` against `["signal.rs: pub fn upgrade…"]`
// and stays RED — the AP#18 shape (a) the finding itself reports in others.
//
// CONTROL: the extraction this test depends on resolves at all, so a failure
// below is a keying mismatch and not a broken probe.
#[test]
fn w1_a_meta_witnesss_arm_and_its_prescribed_fix_must_be_keyed_the_same_way() {
    let meta = read_witness("adv_4/adv_break_v2_wave6_meta.rs");

    // The ARM's keying: does the witness's own scan emit `i + 1`?
    let arm_emits_line_numbers =
        meta.contains("offenders.push(format!(\"{name}:{}: {t}\", i + 1));");

    // The prescribed keying: the replacement literal quoted INSIDE the panic
    // message (escaped `\"`, so the plain-text copy in the comment block above
    // it cannot match).
    const MARK: &str = "vec![\\\"signal.rs";
    let prescribed = meta.find(MARK).map(|at| {
        let tail = &meta[at + MARK.len()..];
        tail.chars().take(8).collect::<String>()
    });
    let prescribed_keeps_line_number = prescribed
        .as_deref()
        .map(|t| t.starts_with(':') && t.chars().nth(1).is_some_and(|c| c.is_ascii_digit()))
        .unwrap_or(false);

    // ---- CONTROL: the probe this test depends on resolves. ----------------
    assert!(
        prescribed.is_some(),
        "CONTROL BROKEN — `adv_break_v2_wave6_meta.rs` no longer quotes a \
         `vec![\\\"signal.rs…` replacement literal inside its panic message, so \
         this test cannot read what fix W6-META-1 prescribes and the arm below \
         proves nothing. Re-derive the probe."
    );

    // ---- THE ARM: same keying on both sides. ------------------------------
    assert!(
        !arm_emits_line_numbers || prescribed_keeps_line_number,
        "A META-WITNESS ABOUT AP#18 CANNOT BE GREENED BY THE FIX ITS OWN MESSAGE \
         PRESCRIBES (AP#18 SHAPE (a), IN THE AUDIT ITSELF).\n\
         \n\
         MEASURED. `adv_break_v2_wave6_meta.rs`'s scan emits \
         `format!(\"{{name}}:{{}}: {{t}}\", i + 1)` (wave6_meta.rs:218) — \
         line-numbered — and its ARM (wave6_meta.rs:297) compares that RAW \
         against the literal it extracts from \
         `adv_break_v2_wave5_read_signal.rs`. The fix its message prescribes \
         replaces that literal with a SIGNATURE-ONLY string (prescribed tail \
         after `vec![\\\"signal.rs` = {prescribed:?}, i.e. no `:LINE`). Apply the \
         prescribed fix to `g6` and the arm compares\n\
         \x20   left:  [\"signal.rs:1312: pub fn upgrade(&self) -> Option<Signal<T>> {{\"]\n\
         \x20   right: [\"signal.rs: pub fn upgrade(&self) -> Option<Signal<T>> {{\"]\n\
         and is STILL RED, under the same headline \"A COMMITTED GREEN PIN IS \
         RED\" — now said of a green pin that has just been repaired.\n\
         \n\
         MECHANISM. The witness recovers `g6`'s expectation by parsing the \
         source literal (wave6_meta.rs:274-283) but produces its own observation \
         with an independent, line-numbered formatter. The two keyings agree \
         only by accident today, and the prescribed fix is precisely the edit \
         that breaks the accident. The finding's own AP#18 self-check states \
         that \"the SUGGESTED FIX text names both and the primary one greens \
         this test\" — the message names ONLY the signature-keying repair; the \
         number-correction repair (1229 -> 1312) appears nowhere in it.\n\
         \n\
         CONSEQUENCE. The finding is REAL — `g6` is genuinely a RED green pin, \
         reproduced independently in `g2` of this file — but the maker who \
         applies its prescription sees two RED tests instead of one and, by this \
         wave's own thesis, stops trusting the audit. It also inverts the \
         finding's closing instruction (\"confirm the failure count drops from \
         42 to 41\"): the count stays at 42, with the 42nd now inside the audit \
         rather than inside the corpus.\n\
         \n\
         SUGGESTED FIX (to the meta-witness). Either (a) route the witness's own \
         `writable_signal_exits()` output through `strip_line_numbers` in the \
         ARM as well as in the CONTROL, so both sides are signature-keyed and \
         the prescribed repair greens it; or (b) prescribe the minimal repair \
         the arm actually accepts — correct `g6`'s literal to \
         `signal.rs:1312: …` — and state the signature-keying change as the \
         durable follow-up that also needs `writable_signal_exits()` updated. \
         Either edit greens this assertion."
    );
}

// =========================================================================
// W2 — a "neither stated fix can green it" claim must hold for EVERY stated
//      fix, not for the one the auditor happened to trace.
// =========================================================================
//
// W6-META-2's headline is "neither of its two stated fixes can green it".
// `adv_break_v2_wave5_read_signal.rs::w3`'s fix (a) is an explicit
// DISJUNCTION, quoted from the witness (read_signal.rs:1225-1229):
//
//     "(a) name the hazard AT the hatch — `derived_with_eq`'s rustdoc must
//      carry the `new_shared_payload` cross-reference and the cycle warning,
//      and signal.rs:434-437 must stop claiming exclusivity
//      (this assertion greens on either)"
//
// Take the FIRST half alone — document the hazard at the hatch, leave the
// exclusivity sentence in place. Then `claims_exclusive` stays true (the
// control passes) and `hatch_names_hazard` becomes true, so the headline
// conjunction `!(claims_exclusive && hatch_is_ungated && !hatch_names_hazard)`
// is TRUE and `w3` is GREEN outright. `e9de79d2a` landed BOTH halves, and it is
// the second half — the one that deletes the needle the control keys on — that
// fires the control. That is a real defect in `w3`'s CONTROL, and a narrower
// one than "neither fix can green it".
//
// CONTROL: the hatch probes this reconstruction uses resolve against the
// shipped `derived.rs`, so the predicate below is computed from source and not
// assumed.
#[test]
fn w2_a_neither_stated_fix_can_green_it_claim_must_hold_for_every_stated_fix() {
    let meta = flattened(&read_witness("adv_4/adv_break_v2_wave6_meta.rs"));
    let derived_src = flattened(&read_src("derived.rs"));

    let hatch_is_ungated = derived_src.contains("pub fn derived_with_eq<T: Clone + 'static>(")
        && derived_src.contains("pub fn derived<T: Clone + MemoEq + 'static>(");
    let hatch_names_hazard =
        derived_src.contains("new_shared_payload") || derived_src.contains("reference cycle");

    // ---- CONTROL: the reconstruction's own probes resolve. ----------------
    assert!(
        hatch_is_ungated,
        "CONTROL BROKEN — `w3`'s `hatch_is_ungated` probe no longer resolves \
         against `src/derived.rs`, so the predicate reconstructed below is not \
         `w3`'s predicate and this witness is mis-aimed."
    );

    // Fix (a), FIRST HALF ONLY: hazard named at the hatch, exclusivity claim
    // left standing. `claims_exclusive` is true by construction.
    let control_would_pass = true;
    let headline_would_pass = !hatch_is_ungated || hatch_names_hazard;
    let one_stated_fix_greens_w3 = control_would_pass && headline_would_pass;

    let claim_present = meta.contains("Neither stated fix can green `w3`");

    // ---- THE ARM: the claim must not exceed the evidence. -----------------
    assert!(
        !(claim_present && one_stated_fix_greens_w3),
        "A META-FINDING CLAIMS NO STATED FIX CAN GREEN A WITNESS, AND ONE STATED \
         FIX GREENS IT.\n\
         \n\
         MEASURED, from the shipped `src/derived.rs` at this commit: \
         `hatch_is_ungated` = {hatch_is_ungated}, `hatch_names_hazard` = \
         {hatch_names_hazard}. `adv_break_v2_wave5_read_signal.rs::w3`'s headline \
         predicate is `!(claims_exclusive && hatch_is_ungated && \
         !hatch_names_hazard)` (read_signal.rs:1185), guarded by \
         `assert!(claims_exclusive, …)` (read_signal.rs:1179). Under fix (a)'s \
         FIRST half alone — \"name the hazard AT the hatch\" — `claims_exclusive` \
         stays TRUE, so the control passes, and `hatch_names_hazard` is TRUE, so \
         the headline is TRUE. `w3` is GREEN. W6-META-2 nevertheless asserts \
         \"Neither stated fix can green `w3`\" (claim present = {claim_present}).\n\
         \n\
         MECHANISM. Fix (a) is one sentence containing a DISJUNCTION, and the \
         witness says so in parentheses: \"(this assertion greens on either)\". \
         W6-META-2 traces only the second disjunct (\"signal.rs:434-437 must stop \
         claiming exclusivity\"), which is indeed the one that deletes the \
         needle the CONTROL keys on. `e9de79d2a` applied BOTH halves — \
         `derived.rs:86` now carries the `new_shared_payload` cross-reference AND \
         `signal.rs:467` was reworded to \"This is the only constructor\" plus a \
         \"# Scope of the claim\" section — which is why the test is RED at its \
         control today.\n\
         \n\
         CONSEQUENCE. The narrower finding is worth reporting and this one is \
         not actionable as written: `w3`'s CONTROL is keyed on a sentence that \
         half of `w3`'s own recommended fix deletes, so a COMPLETE application \
         of fix (a) leaves the test RED at a control whose message carries no \
         finding. Reported as \"neither fix can green it\", a maker reasonably \
         concludes the witness is unfixable and skips it, when the repair is a \
         two-line re-keying of one control probe.\n\
         \n\
         SUGGESTED FIX. Restate the finding as: `w3`'s CONTROL needle is deleted \
         by the second disjunct of `w3`'s own fix (a), so applying fix (a) in \
         full leaves the witness RED at its control; the first disjunct alone \
         would have greened it. Then prescribe the re-keying. Dropping the \
         \"neither stated fix\" sentence greens this assertion."
    );
}

// =========================================================================
// W3 — a claim about THREE witnesses must not rest on a predicate that reads
//      only two of them.
// =========================================================================
//
// W6-META-3's panic headline is "THREE COMMITTED WITNESSES RECOMMEND A FIX
// THAT CANNOT GREEN THEM", and its assertion predicate is
//
//     !(fix_names_default_scope && demands_full_reclamation && arm_residue.1 > 0)
//
// where `demands_full_reclamation` is
//
//     d.contains("IMMORTAL COMPUTATIONS")
//         && d.contains("IMMORTAL COMPUTATION, NO DERIVED INVOLVED")
//
// — the headline strings of `derived_unit.rs::w1` and `::w4`. `::w2` is never
// read. And `::w2`'s own SUGGESTED FIX (derived_unit.rs:603-606) ends:
// "Retiring a derived unit should additionally dispose the computations
// registered from its body that no live scope claims." That is a RECLAMATION
// fix, it is stated by the witness itself, and it greens `::w2`'s arm — whose
// derived IS retired (`derived_count()` is asserted 0 at derived_unit.rs:568).
//
// CONTROL: `::w1` and `::w4` really do carry the two headline strings the
// predicate reads, so the predicate is being reconstructed correctly.
#[test]
fn w3_a_three_witness_claim_must_not_rest_on_a_two_witness_predicate() {
    let meta = flattened(&read_witness("adv_4/adv_break_v2_wave6_meta.rs"));
    let d = flattened(&read_witness("adv_2/adv_break_v2_wave5_derived_unit.rs"));

    // ---- CONTROL: the two strings the predicate reads are present. --------
    assert!(
        d.contains("IMMORTAL COMPUTATIONS")
            && d.contains("IMMORTAL COMPUTATION, NO DERIVED INVOLVED"),
        "CONTROL BROKEN — `derived_unit.rs` no longer carries the two headline \
         strings W6-META-3's `demands_full_reclamation` predicate reads, so the \
         reconstruction below is not its predicate."
    );

    let claims_three = meta.contains("THREE COMMITTED WITNESSES RECOMMEND A FIX THAT CANNOT GREEN");
    let w2_states_a_reclamation_fix = d.contains(
        "Retiring a derived unit should additionally dispose the computations \
         registered from its body that no live scope claims",
    );

    // ---- THE ARM: the headline must cover only what the predicate proves. --
    assert!(
        !(claims_three && w2_states_a_reclamation_fix),
        "A META-FINDING INDICTS THREE WITNESSES ON A PREDICATE THAT READS TWO, \
         AND THE THIRD STATES A FIX THAT DOES GREEN IT (SHAPE (b): THE \
         LOAD-BEARING SCOPE LIVES IN THE MESSAGE, NOT IN THE ASSERTION).\n\
         \n\
         MEASURED. W6-META-3's assertion is `!(fix_names_default_scope && \
         demands_full_reclamation && arm_residue.1 > 0)` (wave6_meta.rs:540), and \
         `demands_full_reclamation` (wave6_meta.rs:536) is the conjunction of \
         `derived_unit.rs::w1`'s headline \"IMMORTAL COMPUTATIONS\" and `::w4`'s \
         headline \"IMMORTAL COMPUTATION, NO DERIVED INVOLVED\". `::w2`'s \
         headline (\"A DESTROYED DERIVED IS STILL RUNNING USER CODE\") is never \
         read, and neither is its fix text. That fix text (present = \
         {w2_states_a_reclamation_fix}) ends: \"Retiring a derived unit should \
         additionally dispose the computations registered from its body that no \
         live scope claims\" — a reclamation fix which, applied to `::w2`'s arm \
         (where `derived_count()` is asserted 0 before the measured write, \
         derived_unit.rs:566-570), stops the stranded effects firing and releases \
         the `Signal` they pinned, i.e. yields `(0, false)` and GREENS it. The \
         message nevertheless says THREE (claim present = {claims_three}).\n\
         \n\
         CONSEQUENCE. The finding is real for `::w1` and `::w4` — I reproduced \
         its destination measurement independently (`g1` of this file: 64 \
         `effect(|| {{}}).persist()` into the default scope leave +64 \
         computations forever, against a (0, 0) handle-owned control) — and those \
         two really are un-greenable by their own stated fixes. Stated at 3x, the \
         finding invites a maker to rewrite a witness whose fix text is already \
         correct, and it inflates the audit's own headline defect count. The \
         message-only overreach is the same shape the audit reports in wave 5.\n\
         \n\
         SUGGESTED FIX. Narrow the headline and the finding to `::w1` and \
         `::w4`, which is exactly what the predicate proves, and move `::w2` to a \
         separate observation: its fix text is sound, and if the report wants it \
         strengthened, the ask is to put the disposal clause FIRST rather than \
         after the default-scope clause. Changing \"THREE\" to \"TWO\" in the \
         headline greens this assertion."
    );
}

// =========================================================================
// W4 — a composition finding must not claim a link the prior wave already
//      made in writing.
// =========================================================================
//
// W6-INTERACT-1's stated novelty is that MEMO-3 and the wave-4 cap findings
// "are the SAME EDGE SET … Nobody had connected them. `w4` does."
// (wave6_meta.rs:17-25), restated in the panic message as "THIS IS TWO OPEN
// FINDINGS COMPOSING OVER ONE DATA STRUCTURE, AND NEITHER WAVE OWNED IT".
//
// `adv_break_v2_wave5_memo_eq.rs::w3` — MEMO-3 itself — already made the
// connection, twice: in its module comment (memo_eq.rs:599-602) and in its
// panic message (memo_eq.rs:695-699): "because `ComputationCell::deps` is what
// the flush's Kahn ranking builds edges from (graph.rs:997-1007), a
// comparison-only read also injects a false producer→consumer edge into the
// scheduler."
//
// What IS new is the demonstrated consequence — a false cycle panic and a
// permanently wrong converged value on a 12-node acyclic pipeline — which no
// wave measured, and which W6-INTERACT-1 itself says is closed by MEMO-3's own
// fix. That is a severity escalation of an open finding and should be reported
// as one.
//
// CONTROL: the citation the connection hangs on (`graph.rs:997-1007`) is
// present in MEMO-3's text, so this is the same claim and not a lookalike.
#[test]
fn w4_a_composition_finding_must_not_claim_a_link_the_prior_wave_already_made() {
    let meta = flattened(&read_witness("adv_4/adv_break_v2_wave6_meta.rs"));
    let memo = flattened(&read_witness("adv_3/adv_break_v2_wave5_memo_eq.rs"));

    let memo_names_the_kahn_edge = memo
        .contains("Kahn ranking builds edges from (graph.rs:997-1007)")
        && memo.contains("injects a false producer→consumer edge into the scheduler");
    let memo_module_comment_too = memo.contains(
        "the dep set is what the flush's Kahn ranking builds its edges from \
         (graph.rs:997-1007)",
    );

    // ---- CONTROL: MEMO-3's text is readable and carries the citation. -----
    assert!(
        memo.contains("graph.rs:997-1007"),
        "CONTROL BROKEN — `adv_break_v2_wave5_memo_eq.rs` no longer cites \
         `graph.rs:997-1007`, so this test cannot tell whether MEMO-3 made the \
         Kahn-edge connection and the arm below proves nothing."
    );

    let claims_nobody_connected =
        meta.contains("Nobody had connected them.") || meta.contains("AND NEITHER WAVE OWNED IT");

    // ---- THE ARM: the novelty claim must survive the prior wave's text. ---
    assert!(
        !(claims_nobody_connected && memo_names_the_kahn_edge),
        "A COMPOSITION FINDING CLAIMS A LINK ITS OWN CITED PRIOR FINDING ALREADY \
         MAKES VERBATIM.\n\
         \n\
         MEASURED. `adv_break_v2_wave5_memo_eq.rs::w3` (MEMO-3), the finding \
         W6-INTERACT-1 composes with, states the link in its panic message \
         (present = {memo_names_the_kahn_edge}) — \"because \
         `ComputationCell::deps` is what the flush's Kahn ranking builds edges \
         from (graph.rs:997-1007), a comparison-only read also injects a false \
         producer->consumer edge into the scheduler\" — AND in its module comment \
         (present = {memo_module_comment_too}). W6-INTERACT-1 asserts \"Nobody \
         had connected them\" / \"NEITHER WAVE OWNED IT\" (claim present = \
         {claims_nobody_connected}).\n\
         \n\
         MECHANISM. The two findings share ONE root cause and ONE fix, and \
         W6-INTERACT-1 says so itself: \"This is MEMO-3's fix, and closing MEMO-3 \
         closes this.\" There is no residual defect once MEMO-3 is closed. The \
         Kahn fallback it names as the second half of the composition is not a \
         second defect either: graph.rs:1024-1035 documents the collect-order \
         path as the deliberate handling of \"a genuine derived-only cycle among \
         the dirty nodes\" (pinned in `g5` of this file), and the RECORDED dep \
         graph here IS cyclic — the tail's output is listed in every row's deps \
         and row 10's output is listed in the tail's — precisely BECAUSE the \
         comparison's read was recorded. Calling that P4.14.2 being \"silently \
         un-done\" misattributes a correct branch: P4.14.2 ranks an acyclic \
         RECORDED dep graph, and MEMO-3 is what makes the recorded graph \
         cyclic.\n\
         \n\
         CONSEQUENCE. Real content is buried under a false novelty claim. The \
         genuinely new measurement — a DEBUG hard panic naming a node in no \
         value-graph cycle, plus a permanently wrong converged tail (75 vs 95) at \
         only 12 links, against a one-token-apart control at (None, 95, [1; 12]) \
         — is a SEVERITY ESCALATION of an open finding and belongs on MEMO-3's \
         card, where it moves MEMO-3 from \"spurious re-runs\" to \"crash + \
         silent wrong value\". Filed as a new critical finding it double-counts \
         the campaign's defect ledger and splits one fix across two cards, which \
         is the outcome the finding's own last sentence warns against.\n\
         \n\
         SUGGESTED FIX. Keep the measurement, drop the novelty claim: report it \
         as \"MEMO-3, severity escalated — the injected dep edge is not merely a \
         spurious wake; it makes the recorded dirty subgraph cyclic and therefore \
         trips the cycle cap on an acyclic value graph, abandoning the round\". \
         Removing \"Nobody had connected them\" and \"NEITHER WAVE OWNED IT\" \
         greens this assertion."
    );
}

// #########################################################################
// GREEN PINS — what I could not refute, pinned.
// #########################################################################

// =========================================================================
// G1 — W6-META-3's destination measurement reproduces exactly.
// =========================================================================
//
// Independently of the auditor's harness: 64 `effect(|| {}).persist()` calls
// resolving to the thread-local default scope stay resident forever, while 64
// HANDLE-owned `Signal::new` mints into the SAME scope settle to (0, 0). So
// the `rt.default_scope()` fallback that `derived_unit.rs` `w1`/`w4` name is
// genuinely the wrong destination for a RECLAMATION claim, and that half of
// W6-META-3 stands.
#[test]
fn g1_the_default_scope_never_reclaims_a_persisted_effect() {
    const MINTS: usize = 64;

    let (control_residue, arm_residue) = on_main(|| {
        let base = settled();
        {
            let held: Vec<Signal<i32>> = (0..MINTS as i32).map(Signal::new).collect();
            assert_eq!(
                SignalRuntime::signal_count() - base.0,
                MINTS,
                "setup: the handle-owned cells must exist before we drop them"
            );
            drop(held);
        }
        let control_residue = (settled().0 - base.0, settled().1 - base.1);

        let base = settled();
        for _ in 0..MINTS {
            effect(|| {});
        }
        SignalRuntime::flush();
        let arm_residue = (settled().0 - base.0, settled().1 - base.1);
        (control_residue, arm_residue)
    });

    assert_eq!(
        control_residue,
        (0, 0),
        "a HANDLE-owned cell minted into the default scope must be reclaimed on \
         handle drop; measured {control_residue:?}"
    );
    assert_eq!(
        arm_residue,
        (0, MINTS),
        "and a `persist()`ed effect homed in the never-disposed default scope \
         stays resident — this is the destination `derived_unit.rs` `w1`/`w4` \
         name as their fix, so it cannot deliver their `(0, 0)` assertions; \
         measured {arm_residue:?}"
    );
}

// =========================================================================
// G2 — W6-META-1's mechanism reproduces: `g6` is a RED green pin, and only
//      the line number differs.
// =========================================================================
//
// `g6`'s scan reproduced here, compared against the literal `g6` asserts. The
// signature-keyed sets are IDENTICAL — the finding-N2 read-only seal is intact
// — and the raw sets differ, so the committed green pin is RED purely because
// `e9de79d2a` moved `WeakSignal::upgrade` from 1229 to 1312.
#[test]
fn g2_g6s_expectation_differs_from_the_source_only_by_a_line_number() {
    let observed = writable_signal_exits();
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

    assert_eq!(
        expected.len(),
        1,
        "setup: `g6` must carry exactly one hard-coded expectation; found \
         {expected:?}"
    );
    assert_eq!(
        strip_line_numbers(&observed),
        strip_line_numbers(&expected),
        "the read-only seal itself is intact — signature-keyed, the sets match"
    );
    assert_ne!(
        observed, expected,
        "and raw, they do not — which is why the committed GREEN PIN `g6` is RED \
         at this commit. Observed {observed:?} vs expected {expected:?}"
    );
}

// =========================================================================
// G3 — W6-INTERACT-1's CONTROL is sound.
// =========================================================================
//
// The same reverse-creation-order fan+chain the finding uses, built here from
// scratch, with comparisons that read nothing: it converges to the closed form
// with each node recomputing exactly once. So the P4.14.2 Kahn rank does hold
// for this shape, the value graph is genuinely acyclic, and the finding's arm
// is isolated to the comparison read — its control is not doing hidden work.
#[test]
fn g3_the_reverse_creation_order_control_graph_converges_once_per_node() {
    const N: usize = 12;
    type Slot = Rc<RefCell<Option<ReadSignal<i64>>>>;

    let (tripped, tail_val, counts) = on_main(|| {
        let s = Signal::new(0_i64);
        let spy: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let slots: Vec<Slot> = (0..N).map(|_| Rc::new(RefCell::new(None))).collect();
        let mut held: Vec<ReadSignal<i64>> = Vec::new();

        for idx in (0..N).rev() {
            let s = s.clone();
            let spy = Rc::clone(&spy);
            let prev: Option<Slot> = (idx > 0).then(|| Rc::clone(&slots[idx - 1]));
            let d = derived_with_eq(
                move |a: &i64, b: &i64| a == b,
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
        for sl in &slots {
            *sl.borrow_mut() = None;
        }
        drop((slots, held, tail, s));
        SignalRuntime::drain_graveyard();
        (tripped, tail_val, counts)
    });

    assert_eq!(
        (tripped, tail_val, counts),
        (None, N as i64 * 7 + (N as i64 - 1), vec![1_usize; N]),
        "ARCH §4.3 S4-G2 — regardless of creation order, each derived recomputes \
         at most once per round; the finding's control arm measures exactly this"
    );
}

// =========================================================================
// G4 — the corpus-uniqueness claim holds.
// =========================================================================
//
// W6-META-1 claims `g6` is the ONLY assertion in the 41-witness corpus whose
// COMPARED VALUE (as opposed to its message) carries a source line number.
// Swept over every committed wave-4/5 witness file for an owned string literal
// of the form `"<name>.rs:<digits>…".to_string()` — the exact shape a compared
// value takes — there is exactly one, and it is `g6`'s. The claim stands.
#[test]
fn g4_only_one_corpus_assertion_embeds_a_source_line_number_in_a_compared_value() {
    let mut hits: Vec<String> = Vec::new();

    for f in witness_files() {
        let body = read_witness(&f);
        for (i, line) in body.lines().enumerate() {
            let Some(open) = line.find('"') else {
                continue;
            };
            if !line.contains("\".to_string()") {
                continue;
            }
            let lit = &line[open + 1..];
            let Some(at) = lit.find(".rs:") else {
                continue;
            };
            if lit[at + 4..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
            {
                hits.push(format!("{f}:{}", i + 1));
            }
        }
    }

    // AP#18 REPAIR (2026-07-27). This pin used to assert
    // `hits == vec!["adv_break_v2_wave5_read_signal.rs:765"]` — i.e. it PINNED
    // THE DEFECT'S PRESENCE. Repairing `g6` (dropping the line number from its
    // compared value) emptied `hits` and turned this GREEN PIN red, so the pin
    // punished the fix it was documenting. A green pin must assert the CORRECT
    // state, never the current broken one, or it becomes a ratchet against
    // repair — the same anti-pattern as a RED witness that encodes the bug.
    //
    // Note this pin's own former expectation was itself an instance of what it
    // measures: an owned compared value carrying `file.rs:LINE`. The corrected
    // form has no location in it at all, so it cannot rot the way `g6` did.
    assert!(
        hits.is_empty(),
        "a committed assertion embeds a SOURCE LINE NUMBER in an owned compared \
         value: {hits:?}. Every source-presence probe in this corpus must key on \
         TEXT (file name + signature), never on a location — a location-keyed \
         assertion fails on any edit ABOVE its target, which makes it a false \
         alarm generator rather than a regression pin. `g6` in \
         `adv_break_v2_wave5_read_signal.rs` was the original offender: it \
         compared `signal.rs:1229: pub fn upgrade…`, the docs-only commit \
         `e9de79d2a` moved that function to :1312, and the pin went RED with the \
         property it guards fully intact — then hid inside 47 intended RED \
         witnesses where nothing in the run output distinguished it."
    );
}

// =========================================================================
// G5 — the Kahn collect-order fallback is the documented CYCLIC path.
// =========================================================================
//
// W6-INTERACT-1 describes the fallback as silently un-doing P4.14.2. The
// source says otherwise, in the branch's own comment: the fallback is what
// runs when the dirty subgraph has no valid rank, i.e. when it contains a
// genuine derived-only cycle, and it deliberately preserves the pre-P4.14.2
// cycle-report shape. Pinned so the attribution stays settled: the defect is
// that MEMO-3 makes the RECORDED graph cyclic, not that the fallback
// misbehaves.
#[test]
fn g5_the_collect_order_fallback_is_documented_as_the_cyclic_subgraph_path() {
    let g = flattened(&read_src("graph.rs"));
    assert!(
        g.contains(
            "No valid rank over the remainder ⇒ a genuine derived-only cycle \
             among the dirty nodes"
        ),
        "graph.rs's Kahn fallback must document itself as the cyclic-subgraph \
         path"
    );
    assert!(
        g.contains("append the unsortable remainder in collect order")
            && g.contains("shape (named computation + re-run depth) is that of a plain fixed-point iteration"),
        "…and must state that the collect-order remainder deliberately keeps the \
         cycle-report shape of a plain fixed-point iteration (the pre-P4.14.2 shape), which is what makes \"silently \
         un-does P4.14.2\" a misattribution: P4.14.2 ranks an ACYCLIC recorded \
         dep graph, and the comparison read is what makes the recorded graph \
         cyclic"
    );
}
