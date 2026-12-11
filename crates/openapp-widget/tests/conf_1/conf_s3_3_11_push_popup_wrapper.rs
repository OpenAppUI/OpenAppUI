//! INTENTIONAL RED — architecture-conformance guard — ARCHITECTURE.md §3.11.
//!
//! **EXPECTED TO FAIL until popup-unification PU-1** (first-class
//! `Runtime::push_popup<W: Widget>(Popup<W>) -> PopupId` wrapper lands).
//! Registry: docs/build/popup-unification/INDEX.md (entry PU-1).
//!
//! ---
//!
//! `Runtime` must expose a high-level
//! `push_popup<W: Widget>(popup: Popup<W>) -> PopupId` wrapper that takes a
//! fully-built `Popup<W>` value (anchor / policies / on_dismiss / content all
//! ride inside it), snapshots prior focus + pushes a trapping focus scope,
//! inserts the popup into the arena, pushes the per-window popup-stack entry,
//! binds the dismiss signal, marks paint-dirty, emits the `popup::open` span,
//! and returns a `PopupId`.
//!
//! **Doc signature vs. implementable signature — the §3.11 L1710 drift PU-1
//! resolves.** ARCHITECTURE.md §3.11 L1710 documents the wrapper as:
//!   `pub fn push_popup<W: Widget>(&self, popup: Popup<W>) -> PopupId;`
//! but that `&self` form is UN-IMPLEMENTABLE: pushing a focus scope requires
//! `Runtime::focus_mut()` (runtime.rs:2397, `&mut self`), because the
//! `focus: FocusManager` field is held BY-VALUE (runtime.rs:166), NOT behind a
//! `RefCell`. `FocusManager::push_scope` (focus.rs:278) itself takes
//! `&mut self`. The spec-faithful __test-support hook `Popup::__p4_3_mount`
//! (popup.rs:536) already proves this: it takes `runtime: &mut crate::Runtime`
//! precisely so it can call `runtime.focus_mut().push_scope(popup_widget_id)`
//! (popup.rs:546) after snapshotting `runtime.focus().focused()` (popup.rs:545).
//! Therefore PU-1 MUST land the wrapper as `&mut self`, and its doc-PR
//! reconciles ARCHITECTURE.md §3.11 L1710 `&self` -> `&mut self`. This guard's
//! accepted-signature string is written to the IMPLEMENTABLE `&mut self` form
//! so PU-1's correct landing greens it (see "Greenability" below).
//!
//! **Code gap (crates/openapp-widget/src/runtime.rs:2707, HEAD 42b1524c4):**
//! the shipped `Runtime::push_popup` is the LOW-LEVEL 4-param form
//!   `pub fn push_popup(&self, popup_widget_id: WidgetId, policy:
//!    crate::runtime::OverlayDismissPolicy, initial_bounds: Option<Rect>,
//!    on_dismiss: Box<dyn FnMut()>) -> crate::popup::PopupId`.
//! There is NO `push_popup<W: Widget>(popup: Popup<W>)` wrapper; every real
//! popup routes through `EventCtx::mount_popup`'s hand-rolled drain closure
//! (event.rs:279-325) — `insert_dyn` + this low-level `push_popup` +
//! dismiss-signal bind + mark-dirty, and NOTHING ELSE: NO `push_scope`, NO
//! prior-focus snapshot (the focus-trap defect PU-1 closes). Only the
//! __test-support `Popup::__p4_3_mount` hook (popup.rs:536) establishes a scope,
//! and no §3.11 test drives the production route.
//!
//! **Why-RED / what greens it.** This is a SOURCE-PRESENCE conformance test
//! (AP#15 coverage seam — a signature-presence grep, NOT a behavioral witness):
//! it references NO crate symbols (so it always COMPILES), reads the owning
//! crate source, and asserts the exact spec'd normalized wrapper signature is
//! present. It is coverage-shaped, so it is NOT band-aid-immune on its own —
//! the band-aid-immune gate for PU-1 is the PU-2 production-route focus-scope
//! balance witness (mount via `EventCtx::mount_popup` -> drain -> assert
//! `runtime.focus().scope_stack_depth()` transitions 0 -> 1). This guard FAILS
//! today (only the low-level 4-param form exists at runtime.rs:2707) and GREENS
//! once the documented one-argument `push_popup<W: Widget>(&mut self, popup:
//! Popup<W>) -> PopupId` wrapper lands.
//!
//! **Greenability trace.** PU-1's landed wrapper signature normalizes to
//! `fn push_popup<W: Widget>(&mut self, popup: Popup<W>) -> PopupId` (up to the
//! maker's choice of `crate::popup::` qualification on the `Popup<W>` param
//! and/or the `PopupId` return), which the accepted-string matrix below covers.
//! The signature string in this guard MUST stay in lockstep with what PU-1
//! actually lands: if PU-1 lands `&self` (the doc-literal, un-implementable
//! form) this guard STAYS RED — deliberately — because that form cannot push a
//! focus scope and so cannot satisfy the PU-2 behavioral gate.
//!
//! **AP#18 revert-replay.** Once PU-1 greens this, reverting the wrapper (back
//! to only the low-level 4-param `push_popup`) MUST re-RED it. If a revert
//! leaves it GREEN, the assertion is a false-green and must be tightened.
//!
//! **DO NOT `#[ignore]`, delete, comment out, weaken, or invert this test.**
//! It is a TRACKED intentional RED. Its RED status is the acceptance gate for
//! PU-1, NOT a CI failure to be "fixed" by editing the test. Flip it GREEN ONLY
//! by landing the real production wrapper in runtime.rs.

#![forbid(unsafe_code)]

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source. Strips line-comments
/// first (drops lines whose trimmed start is `//`) so a doc-comment containing
/// the literal signature cannot false-green the assertion.
fn normalize_ws(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// **§3.11 L1710 — high-level `Runtime::push_popup<W>(Popup<W>) -> PopupId`.**
///
/// RED today: src/runtime.rs declares only the low-level 4-param
/// `push_popup(&self, WidgetId, OverlayDismissPolicy, Option<Rect>,
/// Box<dyn FnMut()>) -> PopupId` (runtime.rs:2707); the documented
/// `Popup<W>`-taking wrapper is absent. GREEN once it lands (as `&mut self` —
/// see the module banner for the §3.11 L1710 `&self` -> `&mut self` drift).
#[test]
fn runtime_push_popup_accepts_popup_value_red() {
    let src = read_crate_source("src/runtime.rs");
    assert!(
        src.contains("fn push_popup"),
        "precondition: Runtime should already expose a `push_popup` fn in src/runtime.rs \
         (ARCH §3.11 L1710)"
    );
    // Collapse the purely-cosmetic spaces a MULTI-LINE fn signature leaves after
    // whitespace-normalization — `( &mut self` (open paren on its own line),
    // `Popup<W>, )` (rustfmt's trailing comma before a paren on its own line),
    // and the bare `Popup<W> )` (last param on its own line, no trailing comma)
    // — so the match does not hinge on whether the maker's landed wrapper fit on
    // one line or wrapped. (For this short single-param signature rustfmt keeps
    // it single-line; tolerating the wrapped shapes removes any greenability
    // doubt.) Order matters: collapse the comma-paren form before the bare
    // space-paren form.
    let norm = normalize_ws(&src)
        .replace("( ", "(")
        .replace(", )", ")")
        .replace(" )", ")")
        // The live signal target resolves through a mutable value; this
        // keeps the by-value Popup, required origin and return type.
        .replace("mut popup:", "popup:");

    // The discriminating gap is the `Popup<W>`-by-value parameter, which the
    // shipped low-level 4-param form lacks entirely. PU-1 MUST land the wrapper
    // as `&mut self` (pushing a focus scope needs `focus_mut()`; the doc's
    // `&self` form at §3.11 L1710 is un-implementable — see the module banner).
    // Accept the maker's choice of qualification on the `Widget` trait bound
    // (`crate::Widget` — the lib re-export — is used in the landed signature
    // because a top-level `use crate::Widget;` in `runtime.rs` broke an
    // unrelated `dyn Widget` downcast on the find-bar path; the maker
    // fully-qualifies the bound instead), on BOTH the `Popup<W>` param and the
    // `PopupId` return (accepting `crate::popup::` qualification), so the GREEN
    // target does not hinge on the fixer adding a `use` import. Every accepted
    // form is the same `&mut self`, `Popup<W>`-by-value wrapper the doc mandates
    // (the doc `&self` + the low-level 4-param form still fail).
    // phase7.3-popup-arena-migration — `Popup<W>` collapsed to a NON-GENERIC
    // `Popup` (the content is arena-migrated + drained via `insert_dyn`), so
    // the wrapper is now `push_popup(&mut self, popup: Popup) -> PopupId` — no
    // `<W: Widget>` binder. Accept the maker's qualification choice on BOTH the
    // `Popup` param and the `PopupId` return (the shipped form fully-qualifies
    // as `crate::popup::Popup` / `crate::popup::PopupId`).
    // overlay-cascade (2026-09-19, contract change): the wrapper also takes the
    // popup's REQUIRED declaring node — `origin: OverlayOrigin` — so a caller
    // cannot omit where the popup's style cascade starts. Old expectation:
    // `push_popup(&mut self, popup: Popup) -> PopupId`; new: `push_popup(&mut
    // self, popup: Popup, origin: OverlayOrigin) -> PopupId`.
    let popup_params = ["Popup", "crate::popup::Popup"];
    let origin_params = ["OverlayOrigin", "crate::OverlayOrigin"];
    let return_types = ["PopupId", "crate::popup::PopupId"];
    let has_wrapper = popup_params.iter().any(|param| {
        origin_params.iter().any(|origin| {
            return_types.iter().any(|ret| {
                let sig =
                    format!("fn push_popup(&mut self, popup: {param}, origin: {origin}) -> {ret}");
                norm.contains(&sig)
            })
        })
    });

    assert!(
        has_wrapper,
        "ARCH §3.11 L1710: Runtime must expose the high-level \
         `pub fn push_popup(&mut self, popup: Popup, origin: OverlayOrigin) -> PopupId` \
         wrapper that takes a fully-built `Popup` value and its REQUIRED declaring node (phase7.3-popup-arena-migration collapsed the \
         `Popup<W>` generic to a non-generic `Popup`; the doc's `&self` at §3.11 L1710 is \
         un-implementable — a focus scope push needs `focus_mut()` — so it is `&mut self`), but \
         current code is the low-level 4-param \
         `pub fn push_popup(&self, popup_widget_id: WidgetId, policy: OverlayDismissPolicy, \
         initial_bounds: Option<Rect>, on_dismiss: Box<dyn FnMut()>) -> PopupId` (runtime.rs:2707)"
    );
}
