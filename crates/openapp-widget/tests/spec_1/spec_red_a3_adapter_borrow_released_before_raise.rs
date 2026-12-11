//! Phase 5.0-a11y entry **A3** — comment-immune STRUCTURAL pin that the
//! macOS AccessKit backend does NOT hold its `RefCell` runtime borrow
//! ACROSS `QueuedEvents::raise()`.
//!
//! # INTENTIONAL RED
//!
//! EXPECTED TO FAIL until phase5.0-a11y **p5-0-a11y-02**
//! (release-the-borrow-before-raise). The structural pin
//! (`a3_macos_backend_does_not_hold_borrow_across_raise_structural`) is
//! **RED on HEAD**; the anti-drift sanity
//! (`a3_witnessed_seam_still_carries_the_cited_structure`) is GREEN.
//!
//! - **Gap (re-derived against the CURRENT tree, 2026-06-13):**
//!   `crates/openapp-widget/src/adapter_handle.rs:277-280`,
//!   `MacosAdapterBackend::update_if_active` — verbatim today:
//!
//!   ```ignore
//!   if let Some(q) = self.adapter
//!       .borrow_mut()
//!       .update_if_active(|| update) { q.raise() }
//!   ```
//!
//! - **Why RED:** under **edition 2021** (workspace `Cargo.toml:19`
//!   `edition = "2021"`; this crate inherits via `edition.workspace =
//!   true`) the `RefMut` produced by `self.adapter.borrow_mut()` is the
//!   **if-let scrutinee**, so its temporary lives across the ENTIRE
//!   `{ q.raise() }` arm. A *mutable* runtime borrow of the
//!   `RefCell<accesskit_macos::Adapter>` is therefore held while
//!   `q.raise()` runs. This directly violates the upstream contract:
//!   `accesskit_macos 0.24.1` `event.rs:120-125` — `QueuedEvents::raise`
//!   rustdoc, verbatim: "It is unknown whether accessibility methods on the
//!   view may be called while events are being raised. This means that any
//!   locks or runtime borrows required to access the adapter must not be
//!   held while this method is called." `raise()` synchronously calls
//!   `NSAccessibilityPostNotification` (`event.rs:53`), which can re-enter
//!   NSAccessibility view methods that route back into the adapter
//!   (`view_children` / `focus` / `hit_test` → `borrow` / `borrow_mut`),
//!   producing a `BorrowMutError` panic. The bug is LATENT today only
//!   because A1's plain `Adapter` never activates, so `update_if_active`
//!   always returns `None` and the `{ q.raise() }` arm never runs. The
//!   moment A1 lands `SubclassingAdapter` activation, `Some(q)` becomes
//!   reachable and the held borrow is a live `BorrowMutError`. **A3 lands
//!   with/before A1** (INDEX.md § Sequencing).
//!
//! - **Production mechanism it greens on:** p5-0-a11y-02 binds the
//!   `Option<QueuedEvents>` in its own statement so the `RefMut` drops at a
//!   `;` BEFORE `raise()`:
//!
//!   ```ignore
//!   let queued = self.adapter.borrow_mut().update_if_active(|| update);
//!   if let Some(q) = queued { q.raise() }
//!   ```
//!
//!   (equivalently, by delegating to the extracted
//!   `test_support::forward_then_raise` helper p5-0-a11y-02 authors, whose
//!   borrow is scoped to a `let` that releases before `raise()`). After
//!   the reorder/extraction lands, the comment-stripped body no longer
//!   carries a `borrow_mut()` in an `if let Some(...)` scrutinee whose arm
//!   `.raise()`s, so this pin flips GREEN. This is p5-0-a11y-02's
//!   pre-landed AP#15 gate.
//!
//! - **Why band-aid-immune:** the assert reads the PRODUCTION source text
//!   of `adapter_handle.rs` with comments stripped (`code_only`), extracts
//!   the `MacosAdapterBackend::update_if_active` body by brace-matching,
//!   normalizes whitespace, and fails iff that body still contains an
//!   `if let Some(...)` whose **scrutinee** carries `borrow_mut` while its
//!   **arm** carries `raise`. A comment, a doc string, or dead code cannot
//!   satisfy it (comments are stripped); the only way to green it is to
//!   genuinely move the `borrow_mut()` out of the raising if-let scrutinee.
//!
//! - **AP#18 revert-replay:** after p5-0-a11y-02 lands, reverting the
//!   reorder back to the inline `if let Some(q) =
//!   self.adapter.borrow_mut().update_if_active(|| update) { q.raise() }`
//!   form re-introduces the `borrow_mut`-in-scrutinee whose arm raises →
//!   this structural pin goes RED again. GREEN <=> the borrow is moved out
//!   of the raising if-let scrutinee.
//!
//! - **DO NOT delete / DO NOT `#[ignore]` this test.** It is the
//!   comment-immune source-text acceptance gate for phase5.0-a11y A3. The
//!   companion **behavioral** re-entrant-stub seam (driving an extracted
//!   `test_support::forward_then_raise` helper over a re-entrant
//!   `raise()`) is a **p5-0-a11y-02 maker deliverable**, authored as the
//!   post-fix verification — it is NOT pre-landed here because it requires
//!   the not-yet-existing production helper, and a witness file that
//!   imports a nonexistent symbol fails to compile (breaking the whole
//!   crate's `cargo test`). See
//!   `docs/build/phase5.0-a11y/p5-0-a11y-02-adapter-borrow-released-before-raise.md`.
//!
//! # Registry
//! docs/build/phase5.0-a11y/INDEX.md (RED-test registry — entry A3).

use std::fs;
use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────
// STRUCTURAL pin (comment-immune source-text gate).
//
// The inline `MacosAdapterBackend::update_if_active` body must not hold the
// borrow in the `if let Some(...)` scrutinee whose arm raises. This is the
// same comment-stripped structural reasoning used by
// `spec_red_accesskit_inert.rs`. It is RED today (the offending form is
// present verbatim at `adapter_handle.rs:277-280`); GREEN once A3's
// reorder/extraction lands; it doubles as the AP#18 revert tripwire.
// ─────────────────────────────────────────────────────────────────────

/// Absolute path under this crate for a manifest-relative subpath.
fn crate_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Strip comments so a `//` line (or trailing comment) can never satisfy —
/// or falsely trip — a structural assert. Mirrors `code_only()` from
/// `spec_red_accesskit_inert.rs:93`.
fn code_only(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn adapter_handle_code() -> String {
    let path = crate_path("src/adapter_handle.rs");
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));
    code_only(&src)
}

/// Collapse ASCII whitespace runs to single spaces so a structural match
/// is insensitive to line-wrapping / indentation.
fn normalize_ws(code: &str) -> String {
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract the body of `MacosAdapterBackend::update_if_active` from the
/// comment-stripped, whitespace-normalized source.
fn macos_backend_update_if_active_body(code_norm: &str) -> String {
    let impl_marker = "impl AdapterBackend for MacosAdapterBackend {";
    let impl_at = code_norm.find(impl_marker).expect(
        "anti-drift: `impl AdapterBackend for MacosAdapterBackend` not found in adapter_handle.rs",
    );
    let after_impl = &code_norm[impl_at + impl_marker.len()..];

    let fn_marker = "fn update_if_active(&self, update: AxTreeUpdate) {";
    let fn_at = after_impl.find(fn_marker).expect(
        "anti-drift: `fn update_if_active(&self, update: AxTreeUpdate)` not found in the MacosAdapterBackend impl",
    );
    let rest = &after_impl[fn_at + fn_marker.len()..];

    let mut depth = 1usize;
    for (i, ch) in rest.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return rest[..i].trim().to_string();
                }
            }
            _ => {}
        }
    }
    panic!("anti-drift: unbalanced braces extracting MacosAdapterBackend::update_if_active body");
}

/// SPEC-A3 (structural): inside the
/// `MacosAdapterBackend::update_if_active` body there must be no
/// `if let Some(...)` whose **scrutinee** carries `borrow_mut` while its
/// arm carries `raise` — the band-aid-immune (comment-stripped) form of
/// "the borrow is not held across `raise()`". RED today (the offending
/// form is present verbatim at `adapter_handle.rs:277-280`); GREEN once
/// A3's reorder/extraction lands.
#[test]
fn a3_macos_backend_does_not_hold_borrow_across_raise_structural() {
    let body = macos_backend_update_if_active_body(&normalize_ws(&adapter_handle_code()));

    let mut search_from = 0usize;
    let mut offending: Option<String> = None;
    while let Some(rel) = body[search_from..].find("if let Some") {
        let if_at = search_from + rel;
        let after_if = &body[if_at..];
        if let Some(brace_rel) = after_if.find('{') {
            let scrutinee = &after_if[..brace_rel];
            let arm_region = &after_if[brace_rel..];
            let arm_holds_raise = arm_region
                .split('}')
                .next()
                .map(|arm| arm.contains("raise"))
                .unwrap_or(false);
            if scrutinee.contains("borrow_mut") && arm_holds_raise {
                offending = Some(after_if[..brace_rel + 1].to_string());
                break;
            }
            search_from = if_at + brace_rel + 1;
        } else {
            search_from = if_at + "if let Some".len();
        }
    }

    assert!(
        offending.is_none(),
        "A3 (phase5.0-a11y, docs/build/phase5.0-a11y/INDEX.md): \
         `MacosAdapterBackend::update_if_active` in `src/adapter_handle.rs` \
         still holds the `RefCell` runtime borrow ACROSS \
         `QueuedEvents::raise()` — the `borrow_mut()` result is the \
         `if let Some(...)` scrutinee, so the `RefMut` temporary lives \
         across the `{{ q.raise() }}` arm (edition-2021 if-let scrutinee \
         lifetime; workspace Cargo.toml:19 `edition = \"2021\"`). FIX: bind \
         the `Option<QueuedEvents>` in its own `let` (or delegate to the \
         extracted `forward_then_raise` helper) so the `RefMut` drops at \
         the `;` before raising. This assert ignores comments. Offending \
         construct: {:?}",
        offending
    );
}

/// Anti-drift sanity pin (GREEN today): the witnessed seam must keep
/// carrying the tokens this file reasons about, and today's inline body
/// must still exhibit the offending borrow-in-scrutinee form (so the
/// structural assert above is RED-for-the-right-reason, not
/// RED-because-the-file-moved). If THIS test fails, the seam moved or was
/// already fixed: re-point the witnesses; do not weaken them.
#[test]
fn a3_witnessed_seam_still_carries_the_cited_structure() {
    let code = adapter_handle_code();
    assert!(
        code.contains("impl AdapterBackend for MacosAdapterBackend")
            && code.contains("fn update_if_active"),
        "src/adapter_handle.rs no longer carries the `MacosAdapterBackend` \
         `update_if_active` impl — the A3 witness is pointing at a \
         moved/renamed seam. Re-point it at the new macOS AccessKit backend \
         forward-then-raise site (keep it RED until the borrow is released \
         before `raise()`)."
    );

    let body = macos_backend_update_if_active_body(&normalize_ws(&code));
    assert!(
        body.contains("borrow_mut") && body.contains("raise"),
        "MacosAdapterBackend::update_if_active body no longer mentions \
         `borrow_mut`/`raise` — the A3 witness is reasoning about a seam \
         that changed shape. Re-point it; do not weaken the RED."
    );
}

// ─────────────────────────────────────────────────────────────────────
// BEHAVIORAL re-entrant-stub seam (p5-0-a11y-02 maker deliverable (b)).
//
// POST-FIX verification — NOT a pre-landed planning witness (it imports
// the production-extracted `test_support::forward_then_raise` helper,
// which did not exist at HEAD; a witness that imports a not-yet-existing
// symbol fails to compile and breaks the whole crate's `cargo test`, so
// it is authored WITH the fix per the card's binding doctrine).
//
// The stub drives the PRODUCTION borrow→release→raise sequence
// (`forward_then_raise`) over a deliberately RE-ENTRANT `raise()` that
// re-borrows the SAME `RefCell` the helper borrowed to forward the
// update — exactly the upstream hazard ("accessibility methods on the
// view may be called while events are being raised";
// `accesskit_macos 0.24.1` `event.rs:120-125`). The std `RefCell` borrow
// checker reacts to a REAL held borrow: no comment / literal / dead code
// can make the re-entrant stub stop panicking. The ONLY way to satisfy
// it is for the helper to release the borrow before invoking `raise()`.
//
// AP#18 revert-replay: reverting the helper body to the inline
//   `if let Some(q) = cell.borrow_mut().update_if_active(update) { q.raise() }`
// form holds the `RefMut` across the re-entrant `raise()`, whose
// `cell.borrow()` then panics `already borrowed: BorrowMutError` →
// `catch_unwind` returns `Err` → assertion (a) fails. GREEN ⟺ the borrow
// is released before `raise()`.
// ─────────────────────────────────────────────────────────────────────

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

use openapp_widget::test_support::{forward_then_raise, AxForwardRaise, AxRaise};

/// Spy flipped from INSIDE the re-entrant `raise()` — proves the
/// re-borrowing `raise()` actually executed (a passing borrow result is
/// not vacuous because `raise()` was elided).
static RAISE_RAN: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Raw back-pointer to the `RefCell` the helper borrows, so the
    /// re-entrant `raise()` can re-borrow the SAME cell. The cell
    /// out-lives the `forward_then_raise` call for the whole test body,
    /// and the test is single-threaded, so the deref is sound.
    static CELL_PTR: RefCell<*const RefCell<ReentrantStub>> =
        const { RefCell::new(std::ptr::null()) };
}

/// A `Queued` whose `raise()` RE-ENTERS the same `RefCell` the helper
/// borrowed to forward the update — the genuine same-cell re-borrow the
/// upstream contract warns about.
struct ReentrantQueued;

impl AxRaise for ReentrantQueued {
    fn raise(self) {
        let ptr = CELL_PTR.with(|p| *p.borrow());
        assert!(!ptr.is_null(), "test wiring: CELL_PTR was not set");
        // SAFETY: `ptr` points at the live `cell` local in the test body,
        // which out-lives this synchronous `raise()` call; the test is
        // single-threaded. If `forward_then_raise` still held the helper's
        // `borrow_mut()`, THIS `borrow()` panics `BorrowMutError`.
        let cell: &RefCell<ReentrantStub> = unsafe { &*ptr };
        let _guard = cell.borrow(); // re-borrow the SAME cell mid-raise
        RAISE_RAN.store(true, Ordering::SeqCst);
    }
}

/// The forward target. `update_if_active` runs while the helper holds the
/// `RefMut` of the enclosing cell; it returns `Some(ReentrantQueued)`,
/// whose `raise()` re-borrows that cell — so a borrow held across the
/// raise is a real `BorrowMutError`.
struct ReentrantStub;

impl AxForwardRaise for ReentrantStub {
    type Update = ();
    type Queued = ReentrantQueued;

    fn update_if_active(&mut self, _update: ()) -> Option<ReentrantQueued> {
        Some(ReentrantQueued)
    }
}

/// SPEC-A3 (behavioral): the production-extracted `forward_then_raise`
/// helper must release its `RefCell` borrow BEFORE invoking `raise()`, so
/// a re-entrant `raise()` that re-borrows the same cell does not panic
/// with `BorrowMutError`. GREEN once p5-0-a11y-02's reorder/extraction
/// lands; re-REDs under the AP#18 revert (borrow held across `raise()`).
#[test]
fn a3_helper_releases_borrow_before_raise_so_reentrant_raise_does_not_panic() {
    RAISE_RAN.store(false, Ordering::SeqCst);

    let cell = RefCell::new(ReentrantStub);
    CELL_PTR.with(|p| *p.borrow_mut() = &cell as *const _);

    let result = catch_unwind(AssertUnwindSafe(|| forward_then_raise(&cell, ())));

    // Reset the back-pointer before any assertion can unwind, so the
    // thread-local never dangles into a later test.
    CELL_PTR.with(|p| *p.borrow_mut() = std::ptr::null());

    assert!(
        result.is_ok(),
        "A3 (phase5.0-a11y): `forward_then_raise` held the `RefCell` borrow \
         ACROSS `raise()` — the re-entrant `raise()` re-borrowed the same \
         cell and panicked `BorrowMutError`. The helper must drop the \
         `RefMut` at the `;` before raising (bind the `Option<Queued>` in \
         its own `let`)."
    );
    assert!(
        RAISE_RAN.load(Ordering::SeqCst),
        "A3 (phase5.0-a11y): the re-entrant `raise()` never ran — the GREEN \
         result is vacuous (the helper must actually reach `raise()` after \
         releasing the borrow)."
    );
}
