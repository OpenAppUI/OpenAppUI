//! **CLASS D (ordering) — TLS/Drop teardown ORDER. Extends the G79 gate from
//! "bare `with` vs `try_with`" to the ORDER-DEPENDENT hazard: a `Drop` that can
//! run during thread-local teardown and depends on ANOTHER thread-local still
//! being alive.**
//!
//! # The precedent (G79)
//!
//! `crates/openapp-widget/tests/seam_4/seam_g79_no_bare_tls_with_in_drop.rs`
//! flags a bare `SCREAMING.with(` inside an `impl Drop` body: at process exit a
//! `Drop` held by the signals graph can run AFTER its thread-local is destroyed,
//! and `LocalKey::with`'s `AccessError` panic in a TLS destructor is a FATAL
//! ABORT. `SpellRunner::drop` (`crates/openapp-widgets/src/spell_runner.rs`) is
//! the canonical fix — `try_with`, plus a behavioral witness whose FALSE-GREEN
//! trap was getting the registration order backwards (TLS destructors run LIFO:
//! first-accessed is destroyed last).
//!
//! # The gap this closes
//!
//! The G79 gate reasons about ONE thread-local per `Drop` and only about
//! ABORT-vs-survive. A `Drop` reachable at teardown that touches TWO
//! thread-locals is ORDER-DEPENDENT: whichever sibling is registered later is
//! destroyed first, so a `Drop` that guards one with `try_with` but reaches the
//! other with a bare `with` still ABORTS whenever that second TLS lost the race.
//! Guarding BOTH with `try_with` makes the `Drop` correct for either order (each
//! failed access is a benign no-op). No production `Drop` mixes the two modes
//! today; [`a_teardown_reachable_drop_must_not_mix_try_with_and_bare_with`] pins
//! that as a structural regression gate.
//!
//! # Also: the gate is LEXICAL — a caveat future sweeps must grep for
//!
//! Both the G79 gate and the gate below scan the TEXT of the `impl Drop` body,
//! so a thread-local reached through a HELPER FUNCTION is invisible to them.
//! `SignalToken::drop` (`crates/openapp-signals/src/signal.rs`) is exactly this
//! shape: its body uses `GRAVEYARD.try_with(..)` (visible) AND calls
//! `leak_sentinel::note_signal_reclaimed(..)`, which reaches three FURTHER
//! thread-locals (`SITE_OF_KEY` / `SITES` / `BACKLOG_OF_KEY`). Those happen to
//! use `try_with` too, so the token is safe — but nothing STRUCTURAL forces a
//! future helper to. The general fix is in the class report; this module pins
//! the behavioral invariant the whole class rests on.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

// ═══════════════════════════════════════════════════════════════════════════
// PART A — behavioral: an order-dependent Drop parked where teardown drops it
//   LAST, depending on a sibling TLS destroyed FIRST, survives via try_with.
// ═══════════════════════════════════════════════════════════════════════════

thread_local! {
    /// The parking slot for the order-dependent guard. Accessed FIRST on the
    /// worker thread → registered first → destroyed LAST, so the guard it holds
    /// is torn down after every sibling below.
    static GUARD_HOLDER: RefCell<Option<OrderDependentGuard>> = const { RefCell::new(None) };
}

thread_local! {
    /// The sibling the guard's `Drop` depends on. Accessed AFTER the holder →
    /// registered later → destroyed FIRST, so it is already gone when the guard
    /// (parked in the last-destroyed holder) is finally dropped. This is the
    /// signals-graph-vs-spell-registry ordering, reproduced.
    ///
    /// Its payload MUST need `Drop` (a `Vec`, like G79's `RefCell<HashMap>`) —
    /// a `RefCell<u32>` needs no drop glue, so Rust registers NO thread-local
    /// destructor for it and `try_with` stays `Ok` even at teardown, which would
    /// make the order premise unobservable.
    static DEPENDENCY_TLS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

/// Records, from inside a teardown-time `Drop`, what the world looked like at
/// the moment it ran.
static DROP_RAN: AtomicBool = AtomicBool::new(false);
static DEPENDENCY_WAS_DEAD_AT_DROP: AtomicBool = AtomicBool::new(false);

/// A value whose `Drop` reaches a sibling thread-local — the order-dependent
/// shape. It uses `try_with`, so it is correct no matter which TLS the runtime
/// destroys first.
struct OrderDependentGuard;

impl Drop for OrderDependentGuard {
    fn drop(&mut self) {
        DROP_RAN.store(true, Ordering::SeqCst);
        // The order-dependent access. At teardown the sibling is already gone;
        // `try_with` returns Err and this is a benign no-op instead of an abort.
        let dead = DEPENDENCY_TLS.try_with(|_| ()).is_err();
        DEPENDENCY_WAS_DEAD_AT_DROP.store(dead, Ordering::SeqCst);
    }
}

/// CLASS D / TLS-ORDER — an order-dependent teardown `Drop` survives (via
/// `try_with`) even when the sibling TLS it depends on was destroyed first, and
/// the ORDER PREMISE (sibling dead first) is pinned so this cannot rot into a
/// false green.
#[test]
fn order_dependent_teardown_drop_survives_and_the_order_premise_holds() {
    DROP_RAN.store(false, Ordering::SeqCst);
    DEPENDENCY_WAS_DEAD_AT_DROP.store(false, Ordering::SeqCst);

    std::thread::spawn(|| {
        // Touch the HOLDER first → destroyed LAST (it parks the guard).
        GUARD_HOLDER.with(|h| assert!(h.borrow().is_none()));
        // Touch the DEPENDENCY second → destroyed FIRST.
        DEPENDENCY_TLS.with(|d| d.borrow_mut().push(7));
        // Park the guard where teardown will drop it after the dependency dies.
        GUARD_HOLDER.with(|h| *h.borrow_mut() = Some(OrderDependentGuard));
    })
    .join()
    .expect(
        "the worker thread must reach TLS teardown and exit CLEANLY — a bare \
             `with` here would abort the process during teardown",
    );

    assert!(
        DROP_RAN.load(Ordering::SeqCst),
        "the parked guard's Drop must have run during the worker's TLS teardown"
    );
    assert!(
        DEPENDENCY_WAS_DEAD_AT_DROP.load(Ordering::SeqCst),
        "ORDER PREMISE BROKEN: the sibling thread-local was still alive when the \
         later-torn-down guard dropped, so this witness never exercised the \
         order-dependent teardown path (it would be a false green against a \
         hypothetical bare-`with` guard). Re-derive the registration order — TLS \
         destructors run LIFO, so the guard must be parked in the FIRST-accessed \
         (last-destroyed) holder and depend on a LATER-accessed sibling."
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// PART B — structural: no teardown-reachable Drop mixes try_with + bare with.
// ═══════════════════════════════════════════════════════════════════════════

/// `<root>/crates`.
fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

/// Every `.rs` under `crates/*/src` (production only).
fn production_sources() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for c in std::fs::read_dir(crates_dir())
        .expect("crates/ readable")
        .flatten()
    {
        let src = c.path().join("src");
        if src.is_dir() {
            walk(&src, &mut out);
        }
    }
    out.sort();
    out
}

/// The `{ .. }` body starting at the first brace at/after `from`.
fn brace_body(src: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = src.as_bytes();
    let start = src[from..].find('{')? + from;
    let (mut depth, mut i) = (0usize, start);
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn drop_type(header: &str) -> String {
    header
        .rsplit(" for ")
        .next()
        .unwrap_or("")
        .split(['<', '{', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Does `body` contain a bare `SCREAMING_CASE.with(` (a thread-local access
/// that is NOT `try_with`)? Mirrors the G79 gate's identifier scan.
fn has_bare_tls_with(body: &str) -> bool {
    for (i, _) in body.match_indices(".with(") {
        // `try_with(` cannot match — the reverse identifier scan stops at `.`,
        // and the char before `.with(` in `try_with(` is `_`... so guard it
        // explicitly: reject when the `.with(` is the tail of `.try_with(`.
        if src_ends_with_try(&body[..i]) {
            continue;
        }
        let name: String = body[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let is_tls_ident = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && name.chars().any(|c| c.is_ascii_uppercase());
        if is_tls_ident {
            return true;
        }
    }
    false
}

/// True when the text immediately preceding a `.with(` is `try` (i.e. the match
/// is the `.with(` inside `.try_with(`, which is NOT a bare access).
fn src_ends_with_try(prefix: &str) -> bool {
    prefix.ends_with("try_")
}

/// Does `body` contain a `.try_with(` (the author admitting teardown-reach)?
fn has_try_with(body: &str) -> bool {
    body.contains(".try_with(")
}

/// Every `impl Drop` body across `crates/*/src`, as `(relative-path, type, body)`.
fn drop_bodies() -> Vec<(String, String, String)> {
    let root = crates_dir();
    let mut out = Vec::new();
    for path in production_sources() {
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let mut offset = 0usize;
        for line in src.lines() {
            if line.trim_start().starts_with("impl") && line.contains(" Drop for ") {
                if let Some((bs, be)) = brace_body(&src, offset) {
                    let ty = drop_type(&src[offset..bs]);
                    out.push((rel.clone(), ty, src[bs..be].to_string()));
                }
            }
            offset += line.len() + 1;
        }
    }
    out
}

/// CLASS D / TLS-ORDER — structural gate. A `Drop` that guards one thread-local
/// with `try_with` (admitting it may run at teardown) MUST NOT also reach a
/// DIFFERENT thread-local with a bare `with`: whichever TLS is destroyed first
/// (registration order) decides whether that bare access aborts. Guard both
/// with `try_with`, or prove (in the G79 allowlist) the value is not
/// teardown-reachable at all.
#[test]
fn a_teardown_reachable_drop_must_not_mix_try_with_and_bare_with() {
    let bodies = drop_bodies();

    let offenders: Vec<String> = bodies
        .iter()
        .filter(|(_, _, body)| has_try_with(body) && has_bare_tls_with(body))
        .map(|(rel, ty, _)| {
            format!("  {rel}  impl Drop for {ty}  (has both try_with AND bare with)")
        })
        .collect();

    assert!(
        offenders.is_empty(),
        "CLASS D / TLS-ORDER: {} `Drop` impl(s) mix `try_with` with a bare `with` \
         on a thread-local. The `try_with` admits the Drop can run during \
         teardown; the bare `with` on a SIBLING thread-local then aborts whenever \
         that sibling was destroyed first (TLS destructors run LIFO by \
         registration). Switch every teardown-reachable access to `try_with`:\n{}",
        offenders.len(),
        offenders.join("\n")
    );

    // Vacuity pin: the walk must actually be reading the workspace's Drop impls.
    assert!(
        bodies.len() >= 20,
        "the walk found only {} `impl Drop` bodies across crates/*/src ({} files) \
         — it is probably not reaching the sources any more",
        bodies.len(),
        production_sources().len()
    );
}

/// Sanity: the classifier splits `try_with` from a bare `with` correctly (the
/// SpellRunner Drop is `try_with`-only, so it must NOT be read as bare).
#[test]
fn classifier_distinguishes_try_with_from_bare_with() {
    assert!(!has_bare_tls_with(
        "let _ = RUNNERS.try_with(|r| r.clear());"
    ));
    assert!(has_bare_tls_with("STICKY_FRAMES.with(|s| s.pop());"));
    assert!(has_try_with("let _ = GRAVEYARD.try_with(|g| g.push(x));"));
    // A mixed body is what the gate above forbids.
    let mixed = "let _ = A_TLS.try_with(|_| ()); B_TLS.with(|b| b.take());";
    assert!(has_try_with(mixed) && has_bare_tls_with(mixed));
}
