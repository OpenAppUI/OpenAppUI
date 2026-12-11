//! # ⛔ INTENTIONAL RED — phase5.0-a11y A1 (do not "fix" by editing this file)
//!
//! **EXPECTED TO FAIL until phase5.0-a11y A1** wires the live macOS
//! AccessKit backend from `accesskit_macos::SubclassingAdapter` instead
//! of the plain `accesskit_macos::Adapter`.
//!
//! * **Gap (re-derived on HEAD 88fae71d):**
//!   `crates/openapp-widget/src/adapter_handle.rs:218` constructs the
//!   plain `accesskit_macos::Adapter::new(ns_view_ptr, false,
//!   forwarding_handler)`, stored in `MacosAdapterBackend { adapter:
//!   RefCell<accesskit_macos::Adapter> }` (`adapter_handle.rs:267-269`).
//!   `grep` confirms `SubclassingAdapter` appears NOWHERE in production
//!   src.
//! * **Why RED:** on winit 0.30.13's unsubclassed `NSView` the plain
//!   Adapter starts `State::Inactive` and `update_if_active` returns
//!   `None` forever (its only activation path —
//!   `get_or_init_context` via `view_children`/`focus`/`hit_test` —
//!   needs NSAccessibility overrides winit's view lacks), so every
//!   per-frame `publish_ax` `TreeUpdate` is binned and VoiceOver is
//!   inert end-to-end. The two `ledger_2_*` asserts below pin the
//!   source-structure the fix necessarily creates (presence of
//!   `SubclassingAdapter`, absence of `Adapter::new`); they fail at
//!   their genuine downstream `assert!` (lines 121 / 160), not at a
//!   compile/setup/proxy error.
//! * **Greens on:** `AdapterHandle::macos_from_ns_view` building
//!   `accesskit_macos::SubclassingAdapter::new(ns_view_ptr,
//!   activation_handler, action_handler)` and the backend field becoming
//!   `RefCell<SubclassingAdapter>` (same `update_if_active` signature →
//!   the per-frame forward + `raise()` at `adapter_handle.rs:278-280` is
//!   byte-for-byte unchanged).
//! * **AP#18 revert-replay:** after A1 greens these, reverting the
//!   adapter swap in `adapter_handle.rs` (restore `Adapter::new` /
//!   `RefCell<Adapter>`) MUST re-RED both `ledger_2_*` asserts. If a
//!   revert leaves them green, the witness has been band-aided — treat
//!   that as a regression.
//! * **DO NOT delete this file, DO NOT `#[ignore]` these tests, DO NOT
//!   weaken/invert the asserts.** A RED here is a falsifiable acceptance
//!   gate, not a CI failure to be edited away — flip it GREEN only by
//!   landing the real A1 wiring.
//! * **Registry:** `docs/build/phase5.0-a11y/INDEX.md` (entry A1;
//!   entries-source `docs/build/phase5.0-a11y/PLAN_ENTRIES.md`).
//!
//! The `ledger_10_*` appearance pin and
//! `witnessed_sources_still_carry_the_cited_structures` sanity are GREEN
//! anti-drift seams (RED only if the witnessed source moves), NOT part of
//! the A1 RED contract.
//!
//! ---
//!
//! TRUTH-BOMB RED witnesses for the untestable-band inspection ledger
//! (`docs/openapp-platform-deficiency.md` § "Untestable-band inspection
//! ledger", 2026-06-12) — entries **#2** (AccessKit adapter permanently
//! `State::Inactive`; VoiceOver inert end-to-end) and the observer-leak
//! half of **#10** (KVO appearance observer leaked with no removal
//! path). House policy per commit 4e72d7bb: a verified production
//! defect gets an un-`#[ignore]`'d test asserting the DESIRED contract;
//! it stays RED until the real fix lands.
//!
//! # Why SOURCE-STRUCTURE, not behavioral (the stronger rung was probed)
//!
//! Ledger #2's defect lives in the FFI seam between
//! `AdapterHandle::macos_from_ns_view`
//! (`src/adapter_handle.rs:206-225`) and a live `NSView`:
//!
//! * `openapp-widget` has **no objc2 / objc2-app-kit dependency**
//!   (regular or dev — see its `Cargo.toml`), so no `NSView` is
//!   constructible from this test crate, and adding the dep is outside
//!   this witness's test-only blast radius.
//! * Feeding `accesskit_macos::Adapter::new` / `SubclassingAdapter::new`
//!   anything but a valid, unreleased `NSView *` violates the upstream
//!   `# Safety` contract (UB) — not an acceptable test input.
//! * Even WITH a real view, a headless behavioral assert of
//!   "the publish was consumed" cannot be greened by the real fix:
//!   `update_if_active` returns `Some(QueuedEvents)` only after an AT
//!   client (VoiceOver) activates the adapter by querying the view's
//!   NSAccessibility surface, which never happens under `cargo test`.
//!   A behavioral witness here would stay RED *after* the fix — the
//!   wrong shape. The production seam `AdapterHandle::update_if_active`
//!   additionally returns `()`, so there is nothing to observe.
//!
//! So these witnesses pin the structure the fix necessarily creates,
//! comment-stripped to be band-aid-immune (a `//` line cannot green
//! them).
//!
//! # Ledger #2 — mechanism (re-verified 2026-06-12)
//!
//! `src/adapter_handle.rs:218` constructs the **plain**
//! `accesskit_macos::Adapter::new(ns_view_ptr, false, handler)`.
//! Per accesskit_macos 0.24.1 source: the adapter starts
//! `State::Inactive` (`adapter.rs:97`) and `update_if_active` returns
//! `None` while inactive (`adapter.rs:119`) — every per-frame
//! `publish_ax()` `TreeUpdate` is binned. The ONLY activation path is
//! `get_or_init_context`, reachable solely from the adapter's
//! `view_children` / `focus` / `hit_test` methods
//! (`adapter.rs:227/252/287`) — methods that only run when the host
//! `NSView` carries NSAccessibility overrides that call into the
//! adapter. winit's view has no such overrides, so the plain adapter
//! NEVER activates and VoiceOver is inert end-to-end. The crate ships
//! the cure in the same version:
//! `accesskit_macos::SubclassingAdapter` (`lib.rs:23`,
//! `subclass.rs:118`) dynamically subclasses the view to install
//! exactly those overrides ("Uses dynamic Objective-C subclassing to
//! implement the `NSView` accessibility methods when normal
//! subclassing isn't an option"), and exposes the same per-frame
//! `update_if_active` (`subclass.rs:240`).
//!
//! # Ledger #10 (leak half) — mechanism (re-verified 2026-06-12)
//!
//! `openapp-platform/src/macos/appearance.rs::install_observer`
//! (lines 306-362) registers a KVO observer on
//! `NSApp.effectiveAppearance` (`addObserver…` at line 341) and then
//! leaks it forever (`Retained::into_raw` at line 354). There is no
//! removal/`Drop` path anywhere in the module (zero occurrences of
//! `removeObserver_forKeyPath`). When `Theme::system_signal()` is
//! called inside a per-window `SignalScope`, the scope's drop kills
//! the signal's slotmap key while the leaked observer survives; the
//! next OS appearance flip hits `Signal::set` on the dead key and the
//! panic unwinds out of the `extern "C"` KVO method — process abort.
//!
//! This file reads the foreign source (allowed; editing it is not) and
//! pins the removal path the fix must create.
//!
//! Mechanism: SOURCE-STRUCTURE. std-only (`fs` + `path`), ungated, runs
//! on every platform per the spec_red_* convention.

use std::fs;
use std::path::{Path, PathBuf};

/// Absolute path under this crate (`crates/openapp-widget`) for a
/// manifest-relative subpath. `../openapp-platform/...` reaches the
/// sibling crate's sources (read-only).
fn crate_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Strip comments so a `//` line (or trailing comment) can never
/// satisfy — or falsely trip — a structural assert. Whole lines whose
/// trimmed form starts with `//` (covers `///` and `//!`) are dropped;
/// remaining lines are truncated at their first `//`. What survives is
/// (approximately) code, which is exactly the context the witnesses
/// must match in.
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

// SPEC-RED(ledger #2): the per-window macOS AccessKit backend must be
// built from `accesskit_macos::SubclassingAdapter` — the type that
// injects the NSAccessibility overrides (children/focus/hit-test) that
// winit's unsubclassed NSView lacks and that are the adapter's ONLY
// activation path. Today `adapter_handle.rs:218` constructs the plain
// `Adapter`, which starts `State::Inactive` (accesskit_macos 0.24.1
// adapter.rs:97) and discards every `update_if_active` TreeUpdate
// (adapter.rs:119) because nothing on winit's view ever calls
// `view_children`/`focus`/`hit_test` (adapter.rs:227/252/287).
// VoiceOver is inert end-to-end. RED until the fix lands.
#[test]
fn ledger_2_adapter_handle_wraps_subclassing_adapter_for_voiceover_activation() {
    let code = adapter_handle_code();
    assert!(
        code.contains("accesskit_macos::SubclassingAdapter"),
        "LEDGER #2 (untestable-band, docs/openapp-platform-deficiency.md): \
         `src/adapter_handle.rs` must construct \
         `accesskit_macos::SubclassingAdapter` (fully qualified per \
         foreign_type_discipline), not the plain `Adapter`. The plain \
         adapter on winit's unsubclassed NSView never leaves \
         `State::Inactive` — its only activation path \
         (get_or_init_context via view_children/focus/hit_test) requires \
         NSAccessibility overrides winit's view does not have, so every \
         per-frame publish_ax TreeUpdate is binned and VoiceOver is inert. \
         FIX SHAPE: in `AdapterHandle::macos_from_ns_view`, build \
         `accesskit_macos::SubclassingAdapter::new(ns_view_ptr, \
         activation_handler, action_handler)` (unsafe; same NSView \
         validity contract; MUST run before the view is first shown or \
         focused — the current window-created call site satisfies this), \
         supplying an `accesskit::ActivationHandler` whose \
         `request_initial_tree` hands VoiceOver the first tree snapshot; \
         keep the existing ForwardingActionHandler as the action_handler. \
         The per-frame path is unchanged: SubclassingAdapter exposes the \
         same `update_if_active` (subclass.rs:240) — raise() its returned \
         QueuedEvents exactly as today. A bare string literal, dead code, \
         or a comment naming SubclassingAdapter does NOT green this \
         defect (this assert already ignores comments) — the live \
         `MacosAdapterBackend` must actually wrap it. (If the fix instead \
         lands as upstream winit AccessKit integration, re-point this \
         witness at that integration; do not delete it.)"
    );
}

// SPEC-RED(ledger #2, companion): the inert construction itself must be
// RETIRED — `accesskit_macos::Adapter::new` (the plain, never-activates
// adapter) must no longer appear in the live code of adapter_handle.rs.
// Paired with the presence-assert above, this blocks the lazy green of
// adding a decoy SubclassingAdapter while the shipped backend keeps
// wrapping the plain Adapter. RED today: the call sits at line 218.
#[test]
fn ledger_2_plain_inactive_adapter_construction_is_retired() {
    let code = adapter_handle_code();
    assert!(
        !code.contains("accesskit_macos::Adapter::new"),
        "LEDGER #2 (untestable-band, docs/openapp-platform-deficiency.md): \
         `src/adapter_handle.rs` still constructs the plain \
         `accesskit_macos::Adapter::new(...)` — the adapter that can \
         never leave `State::Inactive` on winit's unsubclassed NSView \
         (accesskit_macos 0.24.1 adapter.rs:97/:119) and therefore bins \
         every published TreeUpdate. The fix REPLACES this construction \
         (and the `RefCell<accesskit_macos::Adapter>` backend field) with \
         `accesskit_macos::SubclassingAdapter` — see the sibling \
         presence-witness `ledger_2_adapter_handle_wraps_subclassing_\
         adapter_for_voiceover_activation` for the full fix shape. Do \
         not green this by merely moving the plain-Adapter construction \
         to another file."
    );
}

// SPEC-RED(ledger #10, observer-leak half): `install_observer` in
// openapp-platform/src/macos/appearance.rs registers the
// `AppearanceObserver` via `addObserver_forKeyPath_options_context`
// (line 341) and then leaks it unconditionally
// (`Retained::into_raw`, line 354) — there is NO removal/Drop path in
// the module. A `Theme::system_signal()` minted inside a per-window
// SignalScope leaves the leaked observer holding a dead slotmap key
// after the scope drops; the next OS appearance flip panics inside the
// extern "C" KVO callback and aborts the process. The fix must create
// a detach path that calls the objc2 KVO deregistration
// (`removeObserver_forKeyPath`/`..._context`). RED until it exists.
// (Foreign-source READ only — this witness lives here because the
// platform crate's spec_red files are owned by sibling authors.)
#[test]
fn ledger_10_appearance_observer_install_has_a_kvo_removal_path() {
    let path = crate_path("../openapp-platform/src/macos/appearance.rs");
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));
    let code = code_only(&src);
    assert!(
        code.contains("removeObserver_forKeyPath"),
        "LEDGER #10 (untestable-band, docs/openapp-platform-deficiency.md, \
         observer-leak half): `openapp-platform/src/macos/appearance.rs` \
         has no KVO deregistration — `install_observer` leaks the \
         `AppearanceObserver` forever (`Retained::into_raw`, line 354) \
         after `addObserver_forKeyPath_options_context` (line 341). \
         Combined with a scope-disposed `Signal<Theme>` key, the next \
         appearance flip panics out of the extern \"C\" \
         `observeValueForKeyPath:` override and ABORTS the process. \
         FIX SHAPE: give the install a removal path — e.g. return/stash a \
         guard (or implement Drop on an owner tied to the consuming \
         scope) that calls \
         `removeObserver_forKeyPath` (or `removeObserver_forKeyPath_context`) \
         on NSApp before releasing the observer, so an observer whose \
         signal scope died is detached instead of left to fire on a dead \
         slotmap key. (Hardening the callback against a stale key is \
         complementary, NOT a substitute: the leak itself is the defect \
         this witness pins.) This assert ignores comments — only a real \
         `removeObserver_forKeyPath…` call expression greens it; a log \
         string or doc mention is a falsified witness."
    );
}

// Sanity pin (GREEN today, RED only if the band moves): the two
// witnessed sources must keep carrying the structures the ledger cites,
// so the RED witnesses above stay red-for-the-right-reason instead of
// red-because-the-file-moved. If THIS test fails, the module was
// relocated/renamed — re-point the witnesses, do not weaken them.
#[test]
fn witnessed_sources_still_carry_the_cited_structures() {
    let adapter = adapter_handle_code();
    assert!(
        adapter.contains("fn macos_from_ns_view") && adapter.contains("update_if_active"),
        "src/adapter_handle.rs no longer carries `macos_from_ns_view` / \
         `update_if_active` — the ledger #2 witnesses in this file are \
         pointing at a moved/renamed seam. Re-point them at the new \
         AccessKit backend construction site (and keep them RED until \
         SubclassingAdapter is wired)."
    );
    let appearance_path = crate_path("../openapp-platform/src/macos/appearance.rs");
    let appearance_src = fs::read_to_string(&appearance_path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", appearance_path.display()));
    let appearance = code_only(&appearance_src);
    assert!(
        appearance.contains("fn install_observer") && appearance.contains("addObserver_forKeyPath"),
        "openapp-platform/src/macos/appearance.rs no longer carries \
         `install_observer` / the `addObserver_forKeyPath…` registration — \
         the ledger #10 witness in this file is pointing at a \
         moved/renamed seam. Re-point it at the new KVO install site (and \
         keep it RED until a removeObserver_forKeyPath path exists)."
    );
}
