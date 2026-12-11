//! # PU-6 GREEN SEAM — focus-scope ⇄ popup-stack BALANCE across the live
//! mount/dismiss route (coverage-shaped, `is_red = false`).
//!
//! ARCHITECTURE §3.11 (Popup). Fuzz/property corpus that pins the ONE
//! invariant every popup-unification card must preserve: a `Popup<W>` mount
//! pushes EXACTLY one focus scope **and** one popup-stack entry, and its
//! dismiss pops EXACTLY one of each — so `FocusManager::scope_stack_depth()`
//! (focus.rs:394) and `Runtime::popup_stack_depth()` (runtime.rs:2871) stay
//! EQUAL at every step of any random mount/dismiss sequence, and both return
//! to 0 once every popup is torn down.
//!
//! ## Why this is a GREEN seam, not a RED witness (`is_red = false`)
//!
//! This file is the **band-aid-immune coverage spy** for PU-6. Its job is NOT
//! to fail on `main` — it is to stay GREEN across the whole popup-unification
//! migration while KILLING the one mutation that would silently break it. PU-6
//! **migrated it in place** onto the first-class production API
//! (`Runtime::push_popup<W>` / `Runtime::dismiss_popup`, below): the shims
//! `mount_live` / `dismiss_live` now drive the live route, and the seam stays
//! GREEN **only if PU-1/PU-2 genuinely balance the scope on the production
//! path** (before the migration it ran through the now-deleted
//! `Popup::__p4_3_*` hooks, the only pre-PU-1 route that established a focus
//! scope).
//!
//! The observable is a REAL depth counter read straight off the live runtime —
//! `runtime.focus().scope_stack_depth()` and `runtime.popup_stack_depth()` —
//! NOT a return value, a trace event, or a `NextWake` proxy. The load-bearing
//! assertion is the CROSS-STACK EQUALITY `scope_stack_depth() ==
//! popup_stack_depth()` at every step (plus "both return to 0 after draining"),
//! which no band-aid can satisfy without actually pushing/popping the scope in
//! lockstep with the popup-stack entry.
//!
//! ## The mutation this seam KILLS (flip-to-RED contract)
//!
//! - **PU-1 drops the mount `push_scope`** (mount inserts the popup-stack entry
//!   but forgets `FocusManager::push_scope`): after mount `popup_stack_depth()
//!   == 1` but `scope_stack_depth() == 0` → the cross-stack equality assertion
//!   REDs off-by-one. This is precisely the focus-trap defect (docket D02) the
//!   production `EventCtx::mount_popup` route carries today.
//! - **PU-2 drops the dismiss `pop_scope`** (`dismiss_popup` pops the popup
//!   entry but never calls `FocusManager::pop_scope`): after dismiss
//!   `popup_stack_depth() == 0` but `scope_stack_depth() == 1` → the cross-stack
//!   equality REDs, and the "both return to 0 after draining" tail REDs. This is
//!   exactly the scope leak `dismiss_topmost_popup` (runtime.rs:2918) has on
//!   `main` — its doc even states "The focus-scope pop is still the caller's
//!   responsibility". PU-2's behavioral RED gate for that leak lives in the
//!   sibling `behav_pu2_canonical_teardown_pops_focus_scope.rs`; THIS seam
//!   guards that the fix does not regress under a randomized op stream and does
//!   not over-correct into a double-pop the other direction.
//!
//! Because the invariant compares the two live depths to EACH OTHER (not to a
//! hardcoded constant), a mutation that drops the push, drops the pop, or
//! double-pops any one of the two stacks flips a real depth off by one and REDs
//! the seam. A mutation that keeps them in lockstep (the correct wiring) keeps
//! it GREEN. AP#18 revert-replay: revert PU-1's `push_scope` or PU-2's
//! `pop_scope` and this seam re-REDs.
//!
//! ## PU-6 migration map (what this file becomes when PU-6 lands)
//!
//! PU-6 deletes the `__p4_3_*` __test-support hook family from `popup.rs`
//! (mount:536 / unmount:580 / set_content_bounds:594 / is_mounted:614 — see the
//! source-presence certificate `pu6_hook_family_deleted.rs`) and re-points this
//! corpus onto the first-class runtime API landed by PU-1/PU-2:
//!
//! | hook call (today, GREEN)                          | production API (post-PU-6)                         |
//! | ------------------------------------------------- | -------------------------------------------------- |
//! | `let (pid,_) = arena.insert_dyn(w); popup.__p4_3_mount(&mut rt, pid, None)` | `let id = rt.push_popup(popup)` (PU-1 — the wrapper does the `insert_dyn` + `push_scope` + prior-focus snapshot ITSELF and returns the `PopupId`; tests stop pre-inserting the widget and stop threading a caller-provided `WidgetId`) |
//! | `popup.__p4_3_unmount(&mut rt)`                   | `rt.dismiss_popup(id, PopupDismissReason::Programmatic)` (PU-2 — pops the scope + fires `on_dismiss` in the canonical teardown) |
//! | `popup.__p4_3_set_content_bounds(&rt, rect)`      | `rt.set_popup_bounds(id, rect)` (already public, runtime.rs:2770) |
//! | `popup.__p4_3_is_mounted()`                        | `rt.popup_stack_depth() > 0` / `rt.popup_stack_topmost_id() == Some(id)` |
//!
//! After migration the trailing `__p4_3_unmount` teardown IS the `dismiss_popup`
//! call — there is no extra papering-over pop to strip here (the balance holds
//! because PU-2 makes the canonical teardown pop the scope, not because a test
//! hook does). The cross-stack-equality assertions below are IDENTICAL before
//! and after migration — only the mount/dismiss calls change — so this file is
//! the "production parity for free" seam the fuzz/prop suite gains once it
//! drives the live route. The migration keeps it GREEN **iff** PU-1/PU-2 balance.
//!
//! ## Runtime thread-affinity
//! `Runtime` + `openapp-signals` are main-thread-pinned (`assert_main_thread`,
//! keyed to the first thread that touches the signals runtime). Every runtime /
//! `FocusManager` touch runs on ONE dedicated singleton worker (`on_main`) so
//! the shared thread-affinity flake (task_7cb0d392) cannot fire — the canonical
//! template this crate's §3.11 witnesses all use.
//!
//! ## DO NOT
//! Do NOT delete this file, add `#[ignore]`, comment it out, or weaken/invert
//! its assertions. It is the PU-6 balance coverage seam registered on `main`;
//! when PU-6 migrates the calls onto `push_popup<W>` / `dismiss_popup` it MUST
//! stay GREEN — a RED here after migration means PU-1/PU-2 broke the scope
//! balance (see the flip-to-RED contract above), which is a bug in the wiring,
//! never a reason to edit this test.
//!
//! Registry: docs/build/popup-unification/INDEX.md (RED-test registry, PU-6).
//! NAMING: `fuzz_s3_11_*` per the Stage-2 BREADTH brief.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::Size;
use openapp_platform::WindowId;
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

// ─── Live-route mount / dismiss shims (the ONE place PU-6 re-points) ───────
//
// These two shims are the SOLE seam PU-6's migration touches: the whole test
// body below reads only the two live depth counters and calls these helpers,
// so migrating the corpus onto the production API is a two-function edit here,
// with EVERY balance assertion below unchanged.
//
// Post-PU-6 (GREEN iff PU-1/PU-2 balance): `mount_live` is `rt.push_popup(popup)`
// (PU-1 does the `insert_dyn` + `push_scope` + prior-focus snapshot ITSELF and
// returns the `PopupId` — tests no longer pre-insert the widget or thread a
// caller-provided `WidgetId`); `dismiss_live` is
// `rt.dismiss_popup(id, PopupDismissReason::Programmatic)` (PU-2 pops the scope
// AND the popup-stack entry in the canonical teardown). The `Handle` is a thin
// newtype over the minted `PopupId` so the call sites care only that mount
// pushes one scope+entry and dismiss pops one of each.

/// A live mounted-popup handle — a thin newtype over the `PopupId` minted by
/// the production `push_popup<W>` wrapper (PU-1).
#[derive(Clone, Copy)]
struct Handle {
    id: PopupId,
}

impl Handle {
    /// Is this popup currently the topmost mounted popup? Reads the live
    /// runtime stack directly (`rt.popup_stack_topmost_id() == Some(id)`).
    fn is_mounted(&self, rt: &Runtime) -> bool {
        rt.popup_stack_topmost_id() == Some(self.id)
    }
}

/// Mount a fresh popup on the live route via the production `push_popup<W>`
/// wrapper. Returns a `Handle` wrapping the minted `PopupId`. PU-1's wrapper
/// does the `insert_dyn` + `push_scope` + prior-focus snapshot itself.
fn mount_live(rt: &mut Runtime) -> Handle {
    let popup: Popup = Popup::new(EmptyLeaf);
    let id = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    Handle { id }
}

/// Dismiss a mounted popup on the live route via the canonical by-id teardown
/// (PU-2). Pops the focus scope + popup-stack entry + fires `on_dismiss`.
fn dismiss_live(rt: &mut Runtime, handle: &Handle) {
    rt.dismiss_popup(handle.id, PopupDismissReason::Programmatic);
}

/// The load-bearing band-aid-immune spy: the two LIVE depth counters must be
/// EQUAL. A mutation that pushes/pops one stack but not the other (PU-1 drops
/// `push_scope`; PU-2 drops `pop_scope`) flips one of these off by one and REDs.
fn assert_stacks_equal(rt: &Runtime, ctx: &str) {
    assert_eq!(
        rt.focus().scope_stack_depth(),
        rt.popup_stack_depth(),
        "{ctx}: focus scope_stack_depth() must equal popup_stack_depth() — a \
         mount that pushes the popup entry but not the focus scope (PU-1 drops \
         push_scope), or a dismiss that pops the popup entry but not the focus \
         scope (PU-2 drops pop_scope), breaks this cross-stack balance"
    );
}

// ════════════════════════════════════════════════════════════════════
// (1) EXAMPLE — single mount/dismiss moves both stacks by exactly 1 and
//     keeps them EQUAL at every observation.
// ════════════════════════════════════════════════════════════════════

#[test]
fn single_mount_dismiss_balances_both_stacks() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        assert_eq!(runtime.focus().scope_stack_depth(), 0);
        assert_eq!(runtime.popup_stack_depth(), 0);
        assert_stacks_equal(&runtime, "pre-mount");

        let handle = mount_live(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "mount pushes exactly one focus scope"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "mount pushes exactly one popup-stack entry"
        );
        assert_stacks_equal(&runtime, "post-mount");
        assert!(handle.is_mounted(&runtime));

        dismiss_live(&mut runtime, &handle);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "dismiss pops the focus scope"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "dismiss pops the popup entry"
        );
        assert_stacks_equal(&runtime, "post-dismiss");
        assert!(!handle.is_mounted(&runtime));
    });
}

// ════════════════════════════════════════════════════════════════════
// (1b) EXAMPLE — RE-MOUNT after dismiss re-balances both stacks.
//
//     PU-6 replacement for the pre-migration "double-mount idempotency"
//     coverage: a by-value `push_popup<W>` consumes the popup, so mounting
//     the SAME popup twice is impossible by construction. The scope-balance
//     intent that case guarded is preserved here as a re-mount-after-dismiss
//     assertion — a fresh popup mounts, dismisses, and a SECOND fresh popup
//     mounts + dismisses, with both live depth counters returning to their
//     balanced pre-mount / post-dismiss values across the whole cycle. A
//     PU-1 mount that leaks a scope or a PU-2 dismiss that fails to pop one
//     would leave a residual on the re-mount and flip the balance.
// ════════════════════════════════════════════════════════════════════

#[test]
fn remount_after_dismiss_rebalances_both_stacks() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // First mount/dismiss cycle.
        let first = mount_live(&mut runtime);
        assert_eq!(runtime.focus().scope_stack_depth(), 1);
        assert_eq!(runtime.popup_stack_depth(), 1);
        assert_stacks_equal(&runtime, "after first mount");
        assert!(first.is_mounted(&runtime));

        dismiss_live(&mut runtime, &first);
        assert_eq!(runtime.focus().scope_stack_depth(), 0);
        assert_eq!(runtime.popup_stack_depth(), 0);
        assert_stacks_equal(&runtime, "after first dismiss");
        assert!(!first.is_mounted(&runtime));

        // RE-MOUNT: a second fresh popup must push exactly one scope + entry
        // again (no residual leaked by the first cycle) and dismiss cleanly.
        let second = mount_live(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "re-mount after dismiss pushes exactly one focus scope (no residual)"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "re-mount after dismiss pushes exactly one popup-stack entry (no residual)"
        );
        assert_stacks_equal(&runtime, "after re-mount");
        assert!(second.is_mounted(&runtime));

        dismiss_live(&mut runtime, &second);
        assert_eq!(runtime.focus().scope_stack_depth(), 0);
        assert_eq!(runtime.popup_stack_depth(), 0);
        assert_stacks_equal(&runtime, "after re-mount dismiss");
        assert!(!second.is_mounted(&runtime));
    });
}

// ════════════════════════════════════════════════════════════════════
// (2) EXAMPLE — nested LIFO mount of two popups keeps the stacks EQUAL
//     and both reach depth 2, then unwinds to 0 in lockstep.
// ════════════════════════════════════════════════════════════════════

#[test]
fn nested_lifo_mount_dismiss_keeps_stacks_equal() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        let a = mount_live(&mut runtime);
        assert_stacks_equal(&runtime, "after mount A");
        assert_eq!(runtime.focus().scope_stack_depth(), 1);

        let b = mount_live(&mut runtime);
        assert_stacks_equal(&runtime, "after mount B");
        assert_eq!(runtime.focus().scope_stack_depth(), 2);
        assert_eq!(runtime.popup_stack_depth(), 2);

        // LIFO teardown: B (top) then A.
        dismiss_live(&mut runtime, &b);
        assert_stacks_equal(&runtime, "after dismiss B");
        assert_eq!(runtime.focus().scope_stack_depth(), 1);

        dismiss_live(&mut runtime, &a);
        assert_stacks_equal(&runtime, "after dismiss A");
        assert_eq!(runtime.focus().scope_stack_depth(), 0);
        assert_eq!(runtime.popup_stack_depth(), 0);
    });
}

// ════════════════════════════════════════════════════════════════════
// (3) EXAMPLE — double-dismiss is a no-op and does NOT underflow: after
//     a second dismiss of the same handle, the stacks stay EQUAL and do
//     not pop a sibling's scope. Guards against an over-eager PU-2 pop.
// ════════════════════════════════════════════════════════════════════

#[test]
fn double_dismiss_is_noop_no_underflow() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        let a = mount_live(&mut runtime);
        let b = mount_live(&mut runtime);
        assert_eq!(runtime.focus().scope_stack_depth(), 2);
        assert_stacks_equal(&runtime, "after mounting A,B");

        // Dismiss B (LIFO ok), then dismiss B AGAIN — second is a no-op.
        dismiss_live(&mut runtime, &b);
        dismiss_live(&mut runtime, &b);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "double-dismiss of B must not underflow into A's scope"
        );
        assert_stacks_equal(&runtime, "after double-dismiss B");

        dismiss_live(&mut runtime, &a);
        assert_eq!(runtime.focus().scope_stack_depth(), 0);
        assert_stacks_equal(&runtime, "after dismiss A");
    });
}

// ════════════════════════════════════════════════════════════════════
// (4) PROPERTY — random LIFO mount / dismiss-top sequence keeps the two
//     live depths EQUAL AT EVERY STEP, equal to the live mounted count,
//     never negative, and both return to 0 once every popup is dismissed.
// ════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, Debug)]
enum Op {
    Mount,
    DismissTop,
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![Just(Op::Mount), Just(Op::DismissTop)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(120))]

    /// PROPERTY — drive a random LIFO mount / dismiss-top op stream over a
    /// pool of distinct popups on the LIVE route. INVARIANT at every step:
    /// scope_stack_depth == popup_stack_depth == |live mounted set|. After
    /// draining all live popups, both depths return to 0.
    #[test]
    fn lifo_mount_dismiss_keeps_stacks_balanced(
        ops in prop::collection::vec(op_strategy(), 1..=16),
    ) {
        let depths = on_main(move || {
            let mut runtime = fresh_runtime();

            // LIFO stack of live handles.
            let mut live: Vec<Handle> = Vec::new();
            // (scope_depth, popup_depth, expected_live_len) after each op.
            let mut log: Vec<(usize, usize, usize)> = Vec::new();

            for op in &ops {
                match op {
                    Op::Mount => {
                        let h = mount_live(&mut runtime);
                        live.push(h);
                    }
                    Op::DismissTop => {
                        if let Some(h) = live.pop() {
                            dismiss_live(&mut runtime, &h);
                        }
                    }
                }
                log.push((
                    runtime.focus().scope_stack_depth(),
                    runtime.popup_stack_depth(),
                    live.len(),
                ));
            }

            // Drain everything still live (LIFO) and record the final state.
            while let Some(h) = live.pop() {
                dismiss_live(&mut runtime, &h);
            }
            let final_scope = runtime.focus().scope_stack_depth();
            let final_popup = runtime.popup_stack_depth();
            log.push((final_scope, final_popup, 0));
            log
        });

        for (i, (scope, popup, expect)) in depths.iter().enumerate() {
            // The load-bearing cross-stack balance spy: a mutation that drops
            // the mount push_scope (PU-1) or the dismiss pop_scope (PU-2) flips
            // one of these off by one and REDs here.
            prop_assert_eq!(scope, popup,
                "step {}: scope_stack_depth {} != popup_stack_depth {} — a mount \
                 that pushed the popup entry without the focus scope (PU-1 drops \
                 push_scope) or a dismiss that popped the popup entry without the \
                 focus scope (PU-2 drops pop_scope) breaks this balance",
                i, scope, popup);
            prop_assert_eq!(*scope, *expect,
                "step {}: live depth {} != expected mounted count {}", i, scope, expect);
        }
        // Last log entry is the post-drain state — both must be 0.
        let (fs, fp, _) = depths.last().copied().expect("non-empty log");
        prop_assert_eq!(fs, 0usize, "after draining all popups, scope stack must be empty");
        prop_assert_eq!(fp, 0usize, "after draining all popups, popup stack must be empty");
    }
}
