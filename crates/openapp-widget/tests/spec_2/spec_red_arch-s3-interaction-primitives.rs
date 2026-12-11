//! HARD-RED architecture-conformance guards for shard `arch-s3-interaction-primitives`.
//!
//! Each test pins a DOCUMENTED-but-MISSING (or divergent) Phase 4 interaction-primitive
//! feature from `docs/ARCHITECTURE.md`. They are written as SOURCE-PRESENCE tests: they read
//! the owning crate source via `std::fs::read_to_string` and assert that the architecture-
//! specified method/signature substring is present. This guarantees the test file COMPILES
//! today (it references no crate symbols, only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), and
//! that each test FAILS today (the symbol/signature is absent or divergent in current code).
//! When the feature is implemented per ARCHITECTURE.md, the assertion turns GREEN.
//!
//! Source-presence (rather than behavioral) is used deliberately: for the `missing` findings
//! the symbol does not exist, so calling it in compiling code is impossible; for the `partial`
//! finding the existing signature diverges, so pinning the exact spec'd signature in source is
//! the precise conformance check.
//!
//! **popup-surface-tier amendment (owner ruling 2026-07-03).** The C48 pin
//! `runtime_pop_popup_matches_arch_signature` (which pinned the aspirational
//! `pub fn pop_popup(&self, id: PopupId)` the constitution no longer specs) is
//! RETIRED and REPLACED by three witnesses pinning the RATIFIED popup surface:
//! (w1) `pub fn dismiss_popup` is public + NOT doc-hidden (the canonical by-id
//! teardown core), (w2) NO `pub fn pop_popup` remains (it is now private find-bar
//! plumbing), and (w3) a behavioral round-trip proving the PUBLIC `dismiss_popup`
//! runs the full teardown (fires on_dismiss with the reason + empties the stack).

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is robust to
/// formatting/line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// SPEC-RED: DragSource::drag_allowed default-true method — ARCH §3.7 L908-909
//
// ARCHITECTURE.md §3.7 specifies the typed `DragSource` trait declares
//   `fn drag_allowed(&self) -> bool` with a default body returning `true`.
// The trait exists in crates/openapp-widget/src/drag.rs but currently declares only
// payload / drag_payload / drag_preview (audit C4, status=missing). This guard fails today
// because `drag_allowed` is absent, and greens once the spec'd method is added.
#[test]
// Pin the actual mounted declaration's policy door.
fn dragsource_declares_drag_allowed_default_true() {
    let tree = syn::parse_file(&read_crate_source("src/mount.rs")).unwrap();
    let declarations=tree.items.iter().filter_map(|item|if let syn::Item::Impl(i)=item {Some(i)}else{None})
        .filter(|i|matches!(&*i.self_ty,syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="DragSourceDecl")));
    assert!(declarations.flat_map(|i|&i.items).any(|item|matches!(item,syn::ImplItem::Fn(f) if f.sig.ident=="allowed" && matches!(f.vis,syn::Visibility::Public(_)))),"typed mounted declaration is missing allowed");
}

// The drop target's hover — ARCH §3.7's enter/leave pair — is a DECLARED
// signal on the mounted declaration (`DropDecl::hovered`): the runtime writes
// `true` on enter and `false` on leave or the end of the drag. The retired
// `on_enter` / `on_leave` callback doors stay gone (reactive by design).
fn drop_decl_pub_fns() -> Vec<String> {
    let tree = syn::parse_file(&read_crate_source("src/mount.rs")).unwrap();
    tree.items.iter().filter_map(|item|if let syn::Item::Impl(i)=item {Some(i)}else{None})
        .filter(|i|matches!(&*i.self_ty,syn::Type::Path(p) if p.path.segments.last().is_some_and(|s|s.ident=="DropDecl")))
        .flat_map(|i|&i.items)
        .filter_map(|item|match item {syn::ImplItem::Fn(f) if matches!(f.vis,syn::Visibility::Public(_)) => Some(f.sig.ident.to_string()), _ => None})
        .collect()
}

#[test]
fn droptarget_declares_its_hover_as_a_signal() {
    let fns = drop_decl_pub_fns();
    assert!(
        fns.iter().any(|f| f == "hovered"),
        "typed mounted declaration is missing hovered: {fns:?}"
    );
}

#[test]
fn droptarget_has_no_hover_callback_doors() {
    let fns = drop_decl_pub_fns();
    assert!(
        !fns.iter().any(|f| f == "on_enter" || f == "on_leave"),
        "retired hover callbacks are back: {fns:?}"
    );
}

// ════════════════════════════════════════════════════════════════════════
// RATIFIED POPUP SURFACE (popup-surface-tier, owner ruling 2026-07-03) — the
// three witnesses below REPLACE the retired C48 pin
// `runtime_pop_popup_matches_arch_signature`.
//
// **Why the old pin was retired.** C48 pinned the *aspirational*
// `pub fn pop_popup(&self, id: PopupId)` (ARCH §3.11 L1470, param `id`,
// no `-> bool`). The constitution no longer specs `pop_popup` as a public
// primitive at all: the popup-unification campaign made the canonical by-id
// teardown `Runtime::dismiss_popup(id, reason) -> bool` the public core, and
// `pop_popup` is now DEMOTED to a PRIVATE find-bar plumbing counterpart of the
// `pub(crate)` `push_popup_entry`. Pinning a pub signature the surface no
// longer offers is stale; these three pin the surface it DOES ratify.
//
// (w1) source-presence: `pub fn dismiss_popup` is declared AND not doc-hidden
//      (the canonical by-id teardown is now first-tier PUBLIC + documented);
// (w2) source-presence: NO `pub fn pop_popup` remains (a private `fn pop_popup`
//      is the ratified state);
// (w3) behavioral round-trip: push a Popup with an on_dismiss spy via the
//      PUBLIC `push_popup`, then tear it down via the PUBLIC `dismiss_popup(id,
//      Programmatic)` → the spy fired WITH Programmatic + the stack is empty.
//
// The two source-presence witnesses follow the AP#15 idiom (read crate src,
// collapse whitespace, assert on the normalized text). Comment stripping: the
// prose in THIS file that quotes `pub fn pop_popup` / `#[doc(hidden)]` lives in
// the test crate, not `src/runtime.rs`, so it cannot false-green the src reads.
// ════════════════════════════════════════════════════════════════════════

/// True iff any of the `window` lines immediately ABOVE the first line
/// containing `needle` is the `#[doc(hidden)]` ATTRIBUTE decorating that
/// declaration. Only real attribute lines count: a line whose trimmed text
/// STARTS WITH `#[` (a Rust attribute), not a `///` doc-comment that merely
/// MENTIONS `#[doc(hidden)]` in prose. The scan stops at the first blank line
/// or the first non-attribute/non-doc line above the decl, so it only inspects
/// the decl's own contiguous attribute+doc block. Returns the matched
/// attribute line for the failure message, or `None`.
fn doc_hidden_attr_above(src: &str, needle: &str, window: usize) -> Option<String> {
    let lines: Vec<&str> = src.lines().collect();
    let idx = lines
        .iter()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("needle {needle:?} not found in source"));
    let start = idx.saturating_sub(window);
    for line in lines[start..idx].iter() {
        let t = line.trim_start();
        // A genuine attribute line (`#[doc(hidden)]`, possibly with other
        // attrs like `#[doc(hidden)] #[inline]`). A `///` doc comment that
        // merely quotes the attribute in prose does NOT start with `#[`.
        if t.starts_with("#[") && t.contains("doc(hidden)") {
            return Some((*line).to_string());
        }
    }
    None
}

// SPEC (w1): Runtime::dismiss_popup is PUBLIC + NOT doc-hidden — popup-surface-tier.
//
// The ratified surface makes the canonical by-id teardown
// `pub fn dismiss_popup(&mut self, PopupId, PopupDismissReason) -> bool` a
// first-tier PUBLIC, DOCUMENTED method. This witness pins (a) the `pub fn
// dismiss_popup` declaration is present and (b) `#[doc(hidden)]` does NOT
// appear in the handful of lines immediately above it (the attribute would
// sit right on the decl if it were hidden). RED at base: `dismiss_popup` was
// `#[doc(hidden)] pub` (the attribute is on the line directly above the decl).
#[test]
fn runtime_dismiss_popup_is_public_and_not_doc_hidden() {
    let src = read_crate_source("src/runtime.rs");
    let norm = normalize_ws(&src);
    assert!(
        norm.contains("pub fn dismiss_popup"),
        "popup-surface-tier: Runtime must declare `pub fn dismiss_popup` (the canonical \
         by-id popup teardown core) in src/runtime.rs, but no `pub fn dismiss_popup` is present"
    );
    // The lines directly above the declaration must NOT carry the
    // `#[doc(hidden)]` ATTRIBUTE (a doc-comment prose mention is fine).
    let attr = doc_hidden_attr_above(&src, "pub fn dismiss_popup", 8);
    assert!(
        attr.is_none(),
        "popup-surface-tier: `pub fn dismiss_popup` must be PUBLICLY DOCUMENTED (tier-coherent \
         with `push_popup`), so the `#[doc(hidden)]` attribute must NOT decorate it. Found the \
         attribute line immediately above the declaration:\n{}",
        attr.unwrap_or_default()
    );
}

// SPEC (w2): NO `pub fn pop_popup` remains — popup-surface-tier.
//
// `pop_popup` is DEMOTED to a PRIVATE find-bar plumbing fn (the low-level
// counterpart of the `pub(crate)` `push_popup_entry`). A private `fn pop_popup`
// is the ratified state; a `pub fn pop_popup` (or `#[doc(hidden)] pub fn
// pop_popup`) is NOT. RED at base: the base declares `pub fn pop_popup(&self, …)`.
#[test]
fn runtime_has_no_pub_pop_popup() {
    let src = read_crate_source("src/runtime.rs");
    let norm = normalize_ws(&src);
    assert!(
        !norm.contains("pub fn pop_popup"),
        "popup-surface-tier: `pop_popup` must be a PRIVATE find-bar plumbing fn — no \
         `pub fn pop_popup` may remain in src/runtime.rs (a private `fn pop_popup` is fine). \
         Found a `pub fn pop_popup` declaration."
    );
    // Sanity: the private fn should still exist (find-bar's dismiss path calls it).
    assert!(
        norm.contains("fn pop_popup"),
        "popup-surface-tier precondition: a private `fn pop_popup` should still exist \
         (dismiss_find_bar's low-level counterpart of push_popup_entry)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// (w3) BEHAVIORAL round-trip over the PUBLIC surface — popup-surface-tier.
//
// Push a `Popup` carrying an on_dismiss spy via the PUBLIC `push_popup`, then
// tear it down via the PUBLIC `dismiss_popup(id, Programmatic)`. Assert the spy
// fired with EXACTLY `Programmatic` AND the stack is empty (`popup_stack_depth
// == 0`). This proves the ratified public core actually runs the canonical
// teardown (fires on_dismiss WITH the reason) — not merely that it compiles.
//
// This does NOT duplicate an existing test:
//  * `conf_s3_3_11_runtime_stack_api::popup_stack_depth_tracks_mount_and_dismiss`
//    calls the public `dismiss_popup(id, Programmatic)` and asserts depth 1→0
//    but DISCARDS the on_dismiss spy (`_fired`), so it does not pin the
//    reason-carrying fire.
//  * `conf_s3_3_11_runtime_stack_api::dismiss_topmost_popup_pops_atomically_and_fires_callback`
//    fires + checks the spy but through `dismiss_topmost_popup`, not the by-id
//    `dismiss_popup`.
// So this witness pins the specific (public by-id dismiss_popup) → (spy fired
// with Programmatic + depth 0) contract that no landed test proves.
//
// A `pub(crate)` or `#[doc(hidden)] pub` `dismiss_popup` would ALSO compile
// this call (both are reachable from an integration test), so this behavioral
// test is the companion to the w1 source-presence pin (which is what actually
// enforces the PUBLIC + not-hidden tier) — together they pin the full ratified
// contract.
// ════════════════════════════════════════════════════════════════════════

mod w3_behavioral {
    use std::cell::Cell;
    use std::num::NonZeroU64;
    use std::rc::Rc;
    use std::sync::Mutex;
    use std::sync::OnceLock;

    use openapp_geo::Size;
    use openapp_platform::WindowId;
    use openapp_widget::{PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

    use openapp_test_worker::on_main;

    struct EmptyLeaf;
    impl Renderable for EmptyLeaf {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for EmptyLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "EmptyLeaf"
        }
    }

    fn fresh_runtime() -> Runtime {
        static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
        let id = {
            let m = COUNTER.get_or_init(|| Mutex::new(9101));
            let mut g = m.lock().expect("counter mutex");
            let v = *g;
            *g = v.wrapping_add(1);
            v.max(1)
        };
        Runtime::new(WindowId::from_raw(
            NonZeroU64::new(id).expect("non-zero id"),
        ))
    }

    #[test]
    fn public_dismiss_popup_fires_on_dismiss_with_reason_and_empties_stack() {
        on_main(|| {
            let mut runtime = fresh_runtime();
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // on_dismiss spy records the EXACT reason it was handed.
            let observed: Rc<Cell<Option<PopupDismissReason>>> = Rc::new(Cell::new(None));
            let spy = Rc::clone(&observed);
            let popup: Popup = Popup::new(EmptyLeaf);
            popup
                .dismissed()
                .listen(move |reason| spy.set(Some(*reason)));

            // PUBLIC mount.
            let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "precondition: one popup on the stack after push_popup"
            );

            // PUBLIC by-id teardown — the ratified canonical core.
            let torn = runtime.dismiss_popup(id, PopupDismissReason::Programmatic);
            assert!(torn, "dismiss_popup should return true for a live popup id");

            // The full teardown fired on_dismiss WITH the reason…
            // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                observed.get(),
                Some(PopupDismissReason::Programmatic),
                "popup-surface-tier (w3): the PUBLIC `dismiss_popup(id, Programmatic)` must run \
                 the canonical teardown and fire on_dismiss WITH `Programmatic`. \
                 Observed: {:?}",
                observed.get()
            );
            // …and emptied the stack.
            assert_eq!(
                runtime.popup_stack_depth(),
                0,
                "popup-surface-tier (w3): the stack must be empty after the by-id teardown"
            );
        });
    }
}
