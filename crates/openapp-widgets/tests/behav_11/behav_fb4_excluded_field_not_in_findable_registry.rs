//! ===========================================================================
//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB4** (exclude the bar's own
//! TextFields from the Findable registry the focus-drain consults).
//! ===========================================================================
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB4** (add a per-`TextField`
//! "do NOT register as Findable" opt-out, wired so the bar's internal
//! search + replace `TextField`s are invisible to the `find_target_id`
//! tracker). DO NOT add `#[ignore]`, DO NOT delete this file, DO NOT comment
//! it out, DO NOT weaken/invert the assertions.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md` (gap FB4).
//!
//! ## The gap (file:line)
//!
//! `TextField` is *unconditionally* `Findable`:
//!   - `impl<M> Findable for TextField<M>`
//!     (`crates/openapp-widgets/src/findable_impls.rs`), plus
//!   - the `Widget::register_findable` override at
//!     `crates/openapp-widgets/src/text_field.rs:2872-2880`, which ALWAYS
//!     calls `register_text_field_findable::<M>(registry, my_id)` and
//!     returns `Some(FindableId)`.
//!
//! The arena fires that override at insert time —
//! `crates/openapp-widget/src/arena.rs:1305-1311` calls
//! `widget.register_findable(&mut *self.findable_registry, id)` after
//! `insert_inner` mints the canonical id — so EVERY inserted `TextField`
//! becomes findable, with no way to opt a field out.
//!
//! That gate is load-bearing for the find target: the focus-event drain
//! updates `find_target_id` ONLY for widgets the registry says are findable.
//! Both byte-identical drain sites —
//! `crates/openapp-widget/src/runtime.rs:10234-10241`
//! (`drain_and_redispatch_focus_events`) and `runtime.rs:10527-10534`
//! (the in-`tick` drain) — do:
//!
//! ```text
//! if FocusGained && self.arena.findable_registry().is_widget_findable(handle.id()) {
//!     self.find_target_id.set(Some(handle.id()));
//! }
//! ```
//!
//! and `is_widget_findable` (`crates/openapp-widget/src/findable_registry.rs:176-178`)
//! is just `findable_id_for(widget_id).is_some()` — true for ANY widget
//! whose `register_findable` returned `Some`.
//!
//! So the instant FB2 embeds a real `TextField` as the bar's search input
//! via `insert_dyn` + the popup mount, that field's `register_findable`
//! registers it, and the moment ⌘F auto-focuses the search box the focus
//! drain CLOBBERS `find_target_id` to the search box id (search then
//! targets the empty search box → 0 matches / replaces into itself). FB4
//! is the mandatory guard that must land atomically with / before FB2.
//!
//! ## Band-aid-immune observable (AP#15)
//!
//! This drives the REAL production arena insert path
//! (`WidgetArena::insert_dyn` → the `register_findable` override at
//! `arena.rs:1305-1311`) for two `TextField`s and reads the REAL registry
//! state the runtime's focus-drain gate consults — NOT a flag getter, NOT a
//! return value, NOT a trace:
//!
//!   - **(a)** a DEFAULT `TextField` inserted via `insert_dyn` IS findable:
//!     `arena.findable_registry().is_widget_findable(default_id) == true`
//!     AND `findable_id_for(default_id).is_some()` (pins that the path is
//!     live and that the opt-out did not blanket-disable registration), and
//!   - **(b)** a `TextField` built with `.exclude_from_find()` and inserted
//!     via the SAME `insert_dyn` path is NOT findable:
//!     `arena.findable_registry().is_widget_findable(excluded_id) == false`
//!     AND `findable_id_for(excluded_id) == None`.
//!
//! `is_widget_findable` / `findable_id_for` is the EXACT gate the two
//! runtime drain sites (`runtime.rs:10234` / `runtime.rs:10527`) read to
//! decide `find_target_id`. Asserting on it pins the clobber-prevention at
//! its source, independent of the focus machinery: a band-aid that merely
//! adds an `is_excluded()` flag getter, or that only skips the field inside
//! the drain loop without changing what the registry reports, cannot green
//! (b) — the registry must genuinely register NOTHING for the excluded
//! field so `findable_id_for` is `None`.
//!
//! ## Production mechanism it greens on
//!
//! 1. A `register_as_findable: bool` field (default `true`) on
//!    `TextFieldBuilder<M>` (`text_field.rs:436-492`) and on the built
//!    `TextField<M>`, plumbed through `build()` and seeded `true` in the
//!    `text_field()` constructor (`text_field.rs:504+`).
//! 2. A builder method `exclude_from_find(self) -> Self`
//!    (`text_field.rs:561+`) that sets the flag `false`.
//! 3. The `Widget::register_findable` override (`text_field.rs:2872-2880`)
//!    branches on the flag FIRST:
//!    `if !self.register_as_findable { return None; }` BEFORE calling
//!    `register_text_field_findable`. Returning `None` means the arena
//!    registers nothing → `findable_id_for` is `None` →
//!    `is_widget_findable` is `false` → the focus-drain at
//!    `runtime.rs:10234` / `runtime.rs:10527` skips the field →
//!    `find_target_id` is preserved on the external target.
//!
//! No `runtime.rs` change is needed — the two drain sites already gate on
//! `is_widget_findable`; the opt-out simply makes that gate false for the
//! bar's own fields. This witness reaches the observable because the SAME
//! `is_widget_findable` gate the runtime uses is fed directly by the
//! override's return value.
//!
//! ## Why RED today
//!
//! `TextFieldBuilder` has NO `exclude_from_find` method and NO
//! `register_as_findable` field (verified at `c1cdfc0b4`: the builder
//! struct ends at `text_field.rs:492` with no such field; the override at
//! `text_field.rs:2872-2880` unconditionally returns `Some`). The
//! excluded-field arm of this witness drives the spec'd-but-unbuilt opt-out
//! API — the gap is the *absence of the public opt-out surface itself*, so
//! this is an AP#15 source-presence RED on the deliverable API (the FB4
//! card's entire deliverable is that public surface + the override branch).
//! Once the builder method + the override branch land, assertion (b) is the
//! load-bearing downstream check: the override must genuinely return `None`
//! so the registry registers nothing for the excluded field.
//!
//! ## AP#18 revert-replay
//!
//! After FB4 greens this, removing the `if !self.register_as_findable {
//! return None; }` branch from the override (reverting it to the
//! unconditional `Some(register_text_field_findable::<M>(...))`) re-REDs
//! assertion (b): the excluded field re-registers, `findable_id_for`
//! returns `Some`, and `is_widget_findable` returns `true`. Conversely,
//! a band-aid that flips the branch but keeps registering (e.g. registers
//! then immediately unregisters elsewhere) is caught because (b) reads the
//! registry state directly after `insert_dyn`, with no drain in between.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//! Lands un-`#[ignore]`'d and STAYS RED until FB4 greens it. It is the
//! band-aid-immune gate proving the bar's own input fields are invisible to
//! the `find_target_id` focus-drain — without which embedding a real search
//! `TextField` (FB2) would clobber the find target onto the empty search
//! box and break live search/replace. Deleting/ignoring it removes the only
//! registry-level proof of the clobber-prevention.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_platform::WindowId;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the
/// sibling `find_bar_live_target_search.rs` harness — the Findable
/// registry factory is what makes `register_findable` resolve a real
/// `FindableRegistryImpl` at `insert_dyn` time).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB4: a default `TextField` inserted via the real arena path IS findable;
/// a `TextField` built with `.exclude_from_find()` and inserted via the
/// SAME path is NOT — its `register_findable` override registers nothing, so
/// the `is_widget_findable` gate the focus-drain consults reports `false`.
#[test]
fn excluded_text_field_is_absent_from_findable_registry() {
    on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(674));

        // (a) A DEFAULT TextField — inserted via the real production
        //     `insert_dyn` path that fires the `register_findable` override.
        let default_field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
            EditHistory::new(openapp_text::GapBuffer::from("hello".to_string())),
        )
        .build();
        let (default_id, _h1) = runtime.insert_dyn_scoped(Box::new(default_field));

        // (b) An EXCLUDED TextField — opted out of Findable registration via
        //     the FB4 builder opt-out, inserted via the SAME path.
        let excluded_field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
            EditHistory::new(openapp_text::GapBuffer::from("world".to_string())),
        )
        .exclude_from_find()
        .build();
        let (excluded_id, _h2) = runtime.insert_dyn_scoped(Box::new(excluded_field));

        // Read the REAL registry state the runtime's focus-drain gate
        // (`runtime.rs:10234` / `runtime.rs:10527`) consults.
        let arena_ref = runtime.arena();
        let registry = arena_ref.findable_registry();

        // (a) The default field registered → it IS the find target gate's
        //     "findable" — this also proves the opt-out did not blanket-
        //     disable registration for ALL fields.
        assert!(
            registry.is_widget_findable(default_id),
            "FB4: a DEFAULT TextField inserted via insert_dyn must register as \
             Findable (is_widget_findable == true) — the opt-out must be \
             per-field, not a blanket disable",
        );
        assert!(
            registry.findable_id_for(default_id).is_some(),
            "FB4: the default field must have a minted FindableId",
        );

        // (b) The excluded field registered NOTHING → the focus-drain gate
        //     reports false, so ⌘F-focusing it can never clobber
        //     find_target_id. This is the load-bearing downstream assertion.
        assert!(
            !registry.is_widget_findable(excluded_id),
            "FB4: a TextField built with .exclude_from_find() must NOT register \
             as Findable (is_widget_findable == false) — otherwise the focus \
             drain at runtime.rs:10234/10527 would clobber find_target_id onto \
             the bar's own search box",
        );
        assert_eq!(
            registry.findable_id_for(excluded_id),
            None,
            "FB4: an excluded TextField must have NO FindableId — the \
             register_findable override must return None so the arena \
             registers nothing for it",
        );
    });
}
