//! COVERAGE / MUTATION-RESISTANT GREEN SEAM — popup-unification PU-6.
//! ARCHITECTURE.md §3.11 (Popup) — PROPERTY test of the popup dismiss state
//! machine in `Runtime::dispatch_event`'s popup-stack arm, over random
//! (policy combo × event sequence) inputs.
//!
//! ## What this pins (is_red = FALSE — a GREEN coverage seam, GREEN today)
//!
//! Entry PU-6 (docs/build/popup-unification/ENTRIES.md) is the deletion +
//! migration cleanup card: once PU-1's `Runtime::push_popup<W>(Popup<W>) ->
//! PopupId` mount wrapper and PU-2's `Runtime::dismiss_popup(id, reason)`
//! teardown exist, PU-6 DELETES the four `#[doc(hidden)] pub fn __p4_3_*`
//! __test-support hooks from `crates/openapp-widget/src/popup.rs`
//! (mount:536, unmount:580, set_content_bounds:594, is_mounted:614) and
//! **migrates the whole §3.11 test corpus off the hooks and onto the
//! first-class production API** — "the fuzz/prop suites start exercising the
//! live path" is the entry's named payoff.
//!
//! THIS file is that property/oracle state machine, **migrated in place**. It
//! drives RANDOM (policy × event) sequences against an independent oracle and
//! asserts the LIVE runtime's `popup_stack_depth()` trajectory matches — a
//! REAL runtime state readback, not a return-value / trace / `NextWake` proxy
//! (AP#15 band-aid-immune). That behavioral seam is GREEN today and STAYS
//! GREEN across PU-6: the migration swaps only the mount/teardown PLUMBING the
//! oracle rides on, never the state machine being observed.
//!
//! ## The "migrated in place" shape (14 call sites → one seam)
//!
//! Every raw `popup.__p4_3_{mount,set_content_bounds,is_mounted,unmount}` call
//! that this file's four tests used to make is funnelled through ONE thin
//! mount-plumbing seam — `mount_popup_for_test` / `set_bounds_for_test` /
//! `is_mounted_for_test` / `dismiss_programmatic_for_test` (see
//! `mod mount_plumbing`). The 14 genuine call sites now reference the seam, not
//! the hooks directly. PU-6's migration is therefore a SINGLE-PLACE body swap:
//!
//! ```ignore
//! // mount_plumbing::mount_popup_for_test — TODAY (HEAD, hooks live):
//! popup.__p4_3_mount(rt, popup_widget_id, initial_bounds);   // returns ()
//! // PU-6 body swap (once push_popup<W> / dismiss_popup land):
//! rt.push_popup(popup)                                        // returns PopupId
//! ```
//!
//! `set_bounds_for_test`  → `rt.set_popup_bounds(id, rect)` (already public,
//! runtime.rs:2770); `dismiss_programmatic_for_test` →
//! `rt.dismiss_popup(id, PopupDismissReason::Programmatic)` (PU-2);
//! `is_mounted_for_test` → `rt.popup_stack_depth() > 0` /
//! `rt.popup_stack_topmost_id() == Some(id)`. The oracle assertions above the
//! seam DO NOT CHANGE — only the four seam bodies do. Keeping the call sites
//! funnelled here is what makes the entry's migration a localized swap instead
//! of 14 scattered edits, and keeps the behavioral seam's meaning identical on
//! both sides of the swap.
//!
//! ## Why is_red = false (the deletion certificate is a SEPARATE, RED file)
//!
//! The band-aid-immune SOURCE-PRESENCE certificate for the PU-6 observable
//! ("none of the four `fn __p4_3_*` declarations remain in popup.rs") lives in
//! its own INTENTIONAL-RED gate, `pu6_hook_family_deleted.rs`, which is RED at
//! HEAD (the four hooks are still present) and greens only when the deletion
//! lands. That certificate is the RED acceptance gate for PU-6. THIS file is
//! the complementary GREEN half: the migrated prop suite that must keep
//! matching the oracle when driven through the live route. Per
//! docs/build/WORKFLOW_PLANNING_GUIDE.md "Coverage allowance", a
//! coverage-shaped target ships a mutation-resistant GREEN seam (is_red=false)
//! rather than a behavioral RED. Driving the not-yet-existing `push_popup<W>` /
//! `dismiss_popup` API from this file today would be a COMPILE error (E0599:
//! no such method / no `PopupDismissReason::Programmatic` variant at HEAD
//! 42b1524c4), i.e. a setup error — NOT a right-reason behavioral RED — so the
//! live-path drive is deferred to PU-6's one-place seam swap and the behavioral
//! meaning is pinned GREEN through the current-compilable mount plumbing today.
//!
//! ## The mutation that flips this seam RED (mutation-resistance proof)
//!
//! The seam observes the REAL popup dispatch state machine in
//! `Runtime::dispatch_event`'s popup-stack arm (runtime.rs, the
//! `if !self.popup_stack.borrow().is_empty()` block) + the atomic dismiss in
//! `dismiss_topmost_popup` (runtime.rs:2918). Any of these production mutations
//! flips a `popup_stack_depth` trajectory off the oracle and REDs the seam:
//!   - gate the outside-click CONSUME on the `outside_click` policy (spec: the
//!     outside MouseDown is consumed UNCONDITIONALLY, dismiss iff policy on) →
//!     `dismiss_machine_matches_oracle` REDs on a policy-off outside click;
//!   - treat `content_bounds == None` as INSIDE instead of OUTSIDE →
//!     `none_content_bounds_treats_every_mousedown_as_outside` REDs;
//!   - swallow Esc when `dismiss_on_escape` is false →
//!     `escape_with_policy_off_does_not_dismiss_or_swallow` REDs;
//!   - re-push / fail to pop the stack entry on dismiss →
//!     `dismissed_popup_never_revives` REDs.
//! Reverting the mutation restores GREEN. The seam asserts real
//! `popup_stack_depth()` state + `EventResult`, never a proxy, so it is
//! load-bearing (not a tautology).
//!
//! ## AP#18 revert-replay
//!
//! After PU-6 swaps the four `mod mount_plumbing` seam bodies to the live
//! `push_popup<W>` / `dismiss_popup` / `set_popup_bounds` route, reverting that
//! swap (back to the `__p4_3_*` hooks) MUST leave the oracle assertions GREEN
//! either way — the seam meaning is path-independent, which is the whole point
//! of the migration being safe. Independently, the mutations listed above must
//! re-RED it under EITHER path; if a runtime dispatch-arm mutation leaves this
//! GREEN, the seam is a false-green and must be tightened.
//!
//! ## Registry / discipline
//!   - EXPECTED TO STAY GREEN across popup-unification PU-6 (coverage /
//!     migration-parity seam, NOT an INTENTIONAL RED). It REDs only if a
//!     production dispatch-arm mutation breaks the dismiss state machine.
//!   - Gap anchor (the surface it guards): the popup-stack dispatch arm in
//!     `Runtime::dispatch_event` + `Runtime::dismiss_topmost_popup`
//!     (runtime.rs:2918); the mount plumbing PU-6 migrates =
//!     `Popup::__p4_3_mount` (popup.rs:536) → `Runtime::push_popup<W>` (PU-1) /
//!     `Popup::__p4_3_unmount` (popup.rs:580) → `Runtime::dismiss_popup`
//!     (PU-2).
//!   - DO-NOT-delete / DO-NOT-`#[ignore]`: this is a load-bearing
//!     migration-parity + non-regression gate for PU-6. Do NOT delete it,
//!     `#[ignore]` it, or weaken its oracle assertions to make a broken
//!     dispatch arm pass — fix the wiring instead. (It is GREEN, so it is not
//!     an intentional RED; the paired RED gate is `pu6_hook_family_deleted.rs`.)
//!   - Registry pointer: docs/build/popup-unification/INDEX.md (RED-test /
//!     seam registry, PU-6).
//!
//! Runtime + signals are thread-affine, so every runtime interaction runs on a
//! singleton main-thread worker via `on_main` (mirror of
//! `popup_anchor_and_dismiss.rs` / `fuzz_s3_event_dispatch_sequences.rs`).
//!
//! NAMING: `prop_s3_11_*` per the Stage-2 BREADTH brief.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{PaintCtx, Popup, PopupDismissReason, PopupId, Renderable, Runtime, Widget};
use proptest::prelude::*;

// ─── Singleton main-thread worker ──────────────────────────────────────

use openapp_test_worker::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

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
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const POPUP_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

fn rect_in(r: Rect, p: Point) -> bool {
    p.x >= r.origin.x
        && p.x < r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y < r.origin.y + r.size.height
}

// ─── PU-6 MOUNT PLUMBING SEAM ──────────────────────────────────────────
//
// The single choke-point through which every mount/teardown/bounds/query in
// this file's tests flows. Post-PU-6 each seam body routes through the
// first-class production API landed by PU-1/PU-2 (the `__p4_3_*` __test-support
// hooks it used before the migration were deleted by card 06a):
//
//   mount_popup_for_test   → `let id = rt.push_popup(popup);`  (PU-1 wrapper)
//   set_bounds_for_test    → `rt.set_popup_bounds(id, rect);`  (already public)
//   dismiss_programmatic…  → `rt.dismiss_popup(id, PopupDismissReason::Programmatic);` (PU-2)
//   is_mounted_for_test    → `rt.popup_stack_depth() > 0`      (public reader)
//
// The `MountedPopup` handle carries the `PopupId` the wrapper minted. Because
// the ORACLE assertions read only `rt.popup_stack_depth()` / the dispatched
// `EventResult`, they are identical to the pre-migration hook route — the
// migration cannot change what this seam means, only which route it drives.
mod mount_plumbing {
    use super::*;

    /// A mounted-popup handle. Carries the `PopupId` returned by
    /// `Runtime::push_popup<W>` (PU-1) — the wrapper inserts the popup widget
    /// into the arena itself, so there is no caller-provided widget id to hold.
    pub struct MountedPopup {
        id: PopupId,
    }

    /// Mount a fresh `Popup` with the given policies onto `rt` via
    /// the production `push_popup<W>` wrapper (PU-1 does the `insert_dyn` +
    /// `push_scope` + prior-focus snapshot itself and returns the `PopupId`).
    pub fn mount_popup_for_test(
        rt: &mut Runtime,
        esc: bool,
        outside: bool,
        initial_bounds: Option<Rect>,
    ) -> MountedPopup {
        let popup: Popup = Popup::new(EmptyLeaf)
            .dismiss_on_escape(esc)
            .dismiss_on_outside_click(outside);
        // ── PU-6 migration point (mount) ──
        let id = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        // The wrapper mounts with `content_bounds = None`; seed any requested
        // initial bounds through the same public setter the seam uses below so
        // the outside-click hit-test rect matches the pre-migration hook path.
        if let Some(rect) = initial_bounds {
            rt.set_popup_bounds(id, rect);
        }
        MountedPopup { id }
    }

    /// Seed the outside-click hit-test rect on the mounted popup via the
    /// already-public `Runtime::set_popup_bounds` (runtime.rs:2770).
    pub fn set_bounds_for_test(rt: &Runtime, handle: &MountedPopup, rect: Rect) {
        // ── PU-6 migration point (bounds) ──
        rt.set_popup_bounds(handle.id, rect);
    }

    /// Is the popup currently mounted? Asserted via the REAL runtime stack
    /// depth so the answer is production state, not a widget-side mirror.
    pub fn is_mounted_for_test(rt: &Runtime, _handle: &MountedPopup) -> bool {
        rt.popup_stack_depth() > 0
    }

    /// Programmatic teardown via the canonical by-id `Runtime::dismiss_popup`
    /// (PU-2 — pops the popup-stack entry AND the focus scope + restores prior
    /// focus + fires `on_dismiss`). Used to balance the mount at the end of
    /// every test. (Pre-migration this threaded the `__p4_3_unmount` hook,
    /// which pushed the scope-pop itself; PU-2's canonical teardown now owns
    /// that pop, so there is no trailing extra pop here — a double pop would
    /// underflow the scope stack.)
    pub fn dismiss_programmatic_for_test(rt: &mut Runtime, handle: &MountedPopup) {
        // ── PU-6 migration point (teardown) ──
        rt.dismiss_popup(handle.id, PopupDismissReason::Programmatic);
    }
}

use mount_plumbing::{
    dismiss_programmatic_for_test, is_mounted_for_test, mount_popup_for_test, set_bounds_for_test,
};

// ─── Event model ───────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    MouseInside,
    MouseOutside,
    Escape,
    OtherKey, // a non-Esc key; should not dismiss via the popup arm
}

fn ev_strategy() -> impl Strategy<Value = Ev> {
    prop_oneof![
        Just(Ev::MouseInside),
        Just(Ev::MouseOutside),
        Just(Ev::Escape),
        Just(Ev::OtherKey),
    ]
}

fn to_ui_event(ev: Ev) -> UiEvent {
    match ev {
        Ev::MouseInside => openapp_platform::input_recipe::MouseDown {
            // (150,150) is inside POPUP_RECT (100..300, 130..230).
            pos: Point::new(150.0, 150.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
        Ev::MouseOutside => openapp_platform::input_recipe::MouseDown {
            // (10,10) is outside POPUP_RECT.
            pos: Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
        Ev::Escape => openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build(),
        Ev::OtherKey => openapp_platform::input_recipe::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build(),
    }
}

/// Independent oracle: given the current "is a popup mounted" state and
/// the policy bits, decide (new_mounted, consumed_by_popup_arm) for one
/// event. `consumed_by_popup_arm` means the popup-stack arm returned
/// `Handled` (an inside-click falls through, so the arm does NOT consume
/// it — generic dispatch may still return Ignored/Handled, which we do
/// not model here; we only assert the dismiss/stack transition for those).
fn oracle_step(mounted: bool, esc: bool, outside: bool, ev: Ev) -> (bool, Option<EventResult>) {
    if !mounted {
        // No popup on the stack → the popup arm is skipped entirely.
        return (false, None);
    }
    match ev {
        Ev::MouseOutside => {
            // Outside MouseDown is ALWAYS consumed; dismiss iff policy on.
            let new_mounted = !outside; // dismissed when policy on
            (new_mounted, Some(EventResult::Handled))
        }
        Ev::MouseInside => {
            // Inside click falls through; popup stays mounted, arm does
            // not consume (we do not assert the generic return value).
            (true, None)
        }
        Ev::Escape => {
            if esc {
                (false, Some(EventResult::Handled))
            } else {
                // Falls through — NOT consumed by the popup arm.
                (true, None)
            }
        }
        Ev::OtherKey => {
            // A non-Esc key with an empty popup body (EmptyLeaf ignores
            // everything) is NOT consumed by the popup arm; popup stays.
            (true, None)
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(160))]

    /// PROPERTY — the live runtime's popup-stack-depth transitions and
    /// (for the arms the popup-stack consumes) the EventResult match the
    /// oracle across a random policy combo + a random event sequence.
    ///
    /// Drives the mount plumbing seam (`mount_popup_for_test` /
    /// `set_bounds_for_test` / `dismiss_programmatic_for_test`) and asserts the
    /// REAL `rt.popup_stack_depth()` trajectory — the band-aid-immune observable
    /// PU-6 keeps GREEN when the seam is swapped onto the live route.
    #[test]
    fn dismiss_machine_matches_oracle(
        esc in any::<bool>(),
        outside in any::<bool>(),
        seq in prop::collection::vec(ev_strategy(), 1..=8),
    ) {
        let result = on_main(move || {
            let mut runtime = fresh_runtime();
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let handle = mount_popup_for_test(&mut runtime, esc, outside, None);
            set_bounds_for_test(&runtime, &handle, POPUP_RECT);

            let mut mounted = true; // mirror state for the oracle
            let mut transcript: Vec<(bool, Option<EventResult>, usize)> = Vec::new();

            for &ev in &seq {
                let (want_mounted, want_consume) = oracle_step(mounted, esc, outside, ev);
                let res = runtime.dispatch_event(&to_ui_event(ev));
                let depth = runtime.popup_stack_depth();
                // Record what we want against what we got.
                transcript.push((want_mounted, want_consume, depth));

                // For arms the popup-stack arm consumes, the result must
                // match exactly.
                if let Some(want_res) = want_consume {
                    if res != want_res {
                        transcript.push((false, Some(res), 9999)); // sentinel mismatch
                    }
                }
                mounted = want_mounted;
            }
            // Cleanup the focus scope + any residual stack entry (programmatic
            // teardown; a no-op when an event sequence already dismissed).
            dismiss_programmatic_for_test(&mut runtime, &handle);
            transcript
        });

        // Verify the transcript: each step's actual depth must equal
        // (want_mounted ? 1 : 0). Sentinel rows (depth 9999) are result
        // mismatches.
        for (i, (want_mounted, want_consume, depth)) in result.iter().enumerate() {
            prop_assert_ne!(*depth, 9999usize,
                "step {}: popup-stack arm returned {:?} != oracle", i, want_consume);
            let want_depth = if *want_mounted { 1usize } else { 0 };
            prop_assert_eq!(*depth, want_depth,
                "step {}: popup_stack_depth {} != oracle-expected {} (esc={}, outside={})",
                i, depth, want_depth, esc, outside);
        }
    }

    /// PROPERTY — once dismissed (depth 0), no further event can revive
    /// the popup; the stack stays at 0 for the remainder of the sequence.
    /// (A regression that re-pushed on dispatch would break this.)
    #[test]
    fn dismissed_popup_never_revives(
        seq in prop::collection::vec(ev_strategy(), 1..=8),
    ) {
        let depths = on_main(move || {
            let mut runtime = fresh_runtime();
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Both dismiss policies ON so outside/esc actually dismiss.
            let handle = mount_popup_for_test(&mut runtime, true, true, None);
            set_bounds_for_test(&runtime, &handle, POPUP_RECT);

            let mut depths = Vec::new();
            for &ev in &seq {
                let _ = runtime.dispatch_event(&to_ui_event(ev));
                depths.push(runtime.popup_stack_depth());
            }
            dismiss_programmatic_for_test(&mut runtime, &handle);
            depths
        });

        let mut seen_zero = false;
        for (i, d) in depths.iter().enumerate() {
            if seen_zero {
                prop_assert_eq!(*d, 0usize,
                    "step {}: depth {} after a dismissal — popup must not revive", i, d);
            }
            if *d == 0 {
                seen_zero = true;
            }
        }
    }
}

// ─── Example-based corner case: None content_bounds ────────────────────

/// With `content_bounds == None`, EVERY MouseDown is treated as OUTSIDE
/// (`bounds_opt.is_some_and(rect_contains)` is false). An inside-looking
/// click therefore still consumes + dismisses (policy on). This is a
/// behavior the ship-gate never exercises (it always seeds bounds).
#[test]
fn none_content_bounds_treats_every_mousedown_as_outside() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // Mount WITHOUT seeding content bounds → content_bounds stays None.
        let handle =
            mount_popup_for_test(&mut runtime, /*esc*/ true, /*outside*/ true, None);
        assert!(
            is_mounted_for_test(&runtime, &handle),
            "precondition: the popup mounted onto the live stack"
        );
        assert_eq!(runtime.popup_stack_depth(), 1);

        // A click that WOULD be inside POPUP_RECT — but bounds are None,
        // so the arm treats it as outside and dismisses.
        let click = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(150.0, 150.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        assert!(
            !POPUP_RECT.origin.x.is_nan(),
            "sanity: POPUP_RECT is well-formed"
        );
        let res = runtime.dispatch_event(&click);
        assert_eq!(
            res,
            EventResult::Handled,
            "None bounds: MouseDown is consumed as an outside-click"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "None bounds: the click dismisses (treated as outside)"
        );
        assert!(
            !is_mounted_for_test(&runtime, &handle),
            "None bounds: the popup is no longer on the live stack after dismiss"
        );
        dismiss_programmatic_for_test(&mut runtime, &handle);
    });
}

/// Esc with `dismiss_on_escape(false)` must NOT be swallowed by the
/// popup arm (popups are non-blocking) AND must NOT dismiss the popup.
/// The existing ship-gate only tests Esc with the policy ON.
#[test]
fn escape_with_policy_off_does_not_dismiss_or_swallow() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        let handle = mount_popup_for_test(
            &mut runtime,
            /*esc*/ false,
            /*outside*/ false,
            None,
        );
        set_bounds_for_test(&runtime, &handle, POPUP_RECT);
        assert_eq!(runtime.popup_stack_depth(), 1);

        let esc = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build();
        let res = runtime.dispatch_event(&esc);
        // The popup arm did NOT consume the Esc (policy off); whatever the
        // downstream dispatch returns, the popup must remain mounted.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "Esc with policy off must NOT dismiss the popup"
        );
        // Non-blocking: the popup arm returned to the fall-through, so the
        // Esc was NOT consumed by the popup. With no dialog/findbar and an
        // ignoring focus path, the generic dispatch ignores it.
        assert_eq!(
            res,
            EventResult::Ignored,
            "Esc with popup-esc off falls through unconsumed by the popup arm"
        );
        dismiss_programmatic_for_test(&mut runtime, &handle);
    });
}

/// Inside-click never dismisses regardless of the outside-click policy.
#[test]
fn inside_click_never_dismisses_for_any_policy() {
    on_main(|| {
        for outside in [true, false] {
            let mut runtime = fresh_runtime();
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let handle = mount_popup_for_test(
                &mut runtime,
                /*esc*/ false,
                /*outside*/ outside,
                None,
            );
            set_bounds_for_test(&runtime, &handle, POPUP_RECT);

            let inside = Point::new(150.0, 150.0);
            assert!(rect_in(POPUP_RECT, inside), "sanity: inside point");
            let click = openapp_platform::input_recipe::MouseDown {
                pos: inside,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build();
            let _ = runtime.dispatch_event(&click);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "inside-click must never dismiss (outside_policy={outside})"
            );
            dismiss_programmatic_for_test(&mut runtime, &handle);
        }
    });
}
