//! **Misuse-legibility witness** — a wrong-arena `insert_dyn` under a FOREIGN
//! build session must fail LEGIBLY at the insert instead of hanging forever.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG (root-caused this session)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Building a reactive node whose build closure adopts a child —
//! `dynamic(|| 0u32, |_| row().child(test_box(60.0, 40.0)))` — and then inserting
//! it into a Runtime's arena while a DIFFERENT `detached_build(|| ..)` session is
//! ambient:
//!
//! ```ignore
//! let tree = dynamic(|| 0u32, |_| row().child(test_box(60.0, 40.0)));
//! let mut rt = Runtime::new(WindowId::MAIN);
//! let (id, _h) = detached_build(|| rt.arena_mut().insert_dyn(Box::new(tree)));
//! rt.set_root(id);
//! rt.layout(Size { width: 200.0, height: 200.0 }); // <-- HANGS FOREVER
//! ```
//!
//! **Mechanism (verified by instrumentation, NOT assumed).** The `insert_dyn`
//! funnel drains into the Runtime's arena, but the child-adoption boundary
//! (`inline_buf::adopt_at_construction`) targets the AMBIENT
//! `current_build_arena()` — which `detached_build` set to a fresh THROWAWAY
//! arena. The throwaway is borrowable (the in-funnel value-box fallback never
//! engages), so `row().child(test_box(..))` self-inserts the `TestBox` into the
//! throwaway's INDEPENDENT id-space (id 1 there). The `Row` — resident in the
//! Runtime's arena, where id 1 is the `Row` ITSELF — stores that foreign id 1 as
//! its child. Instrumented dump of the Runtime arena after the insert:
//!
//! ```text
//! rt_arena id=1 -> Row      children=[WidgetId(1)]   <-- Row is its OWN child
//! rt_arena id=2 -> Dynamic  children=[WidgetId(1)]
//! ```
//!
//! `rt.layout()` then walks Dynamic(2) → Row(1) → child 1 = Row(1) → child 1 =
//! Row(1) → … forever. Silent hang, no output.
//!
//! ROOT CAUSE: `insert_dyn` ran on arena A while a DIFFERENT arena B was the
//! ambient build-arena cx. The fix (`WidgetArena::insert_dyn`, a pointer-compare
//! guard at the funnel entry) panics LEGIBLY on that mismatch — the WRONG-session
//! twin of the already-legible NO-session panic in
//! `inline_buf::panic_outside_build_session`.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  PRE-FIX RED EVIDENCE (a `should_panic` cannot "fail by hanging" — bounded)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A `should_panic`/catch witness is useless as a RED while the pre-fix code
//! HANGS. So the pre-fix RED was demonstrated by running THIS witness binary
//! with the `insert_dyn` guard REVERTED, under a 60s watchdog, and confirming it
//! produced NO result (the `Ok(id)` arm reaches `layout`, whose walk never
//! returns on the cross-arena cycle):
//!
//! ```text
//! running 1 test
//! test wrong_arena_insert_under_detached_build_fails_legibly ...
//! >>> WATCHDOG KILLED after 60s (HANG CONFIRMED)   (perl-alarm(60) SIGKILL)
//! ```
//!
//! With the fix applied the insert panics at the guard (arena.rs) BEFORE
//! reaching `layout` — the `catch_unwind` catches the diagnostic and this test
//! passes:
//!
//! ```text
//! test wrong_arena_insert_under_detached_build_fails_legibly ... ok
//! test result: ok. 1 passed; 0 failed
//! ```
//!
//! AP#18 revert-replay (armed by construction): revert the `insert_dyn` guard →
//! the `catch_unwind` sees `Ok(id)` (no panic) → the witness falls into the
//! `set_root` + `layout` arm and HANGS on the cross-arena cycle (bounded-verified
//! above). Re-apply → GREEN.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::panic::{catch_unwind, AssertUnwindSafe};

use common::{on_main, test_box};
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::build_arena::detached_build;
use openapp_widget::{dynamic, Runtime};
use openapp_widgets::row;

/// A distinctive fragment of the wrong-arena diagnostic (arena.rs). Stable
/// across re-wordings of the surrounding prose.
const DIAGNOSTIC_FRAGMENT: &str = "while a DIFFERENT arena's build session is active";

#[test]
fn wrong_arena_insert_under_detached_build_fails_legibly() {
    on_main(|| {
        let tree = dynamic(openapp_signals::derived(|| 0u32), (), |_, _| {
            row().child(test_box(60.0, 40.0))
        });
        let mut rt = Runtime::new(WindowId::MAIN);

        // The wrong-arena insert: the funnel drains rt's arena while a FOREIGN
        // `detached_build` throwaway arena is the ambient cx. With the guard in
        // place this panics at the insert; without it, it silently returns a
        // corrupt (cycle-forming) id.
        let inserted = catch_unwind(AssertUnwindSafe(|| {
            detached_build(|| rt.arena_mut().insert_dyn(Box::new(tree)).0)
        }));

        match inserted {
            Err(payload) => {
                // Post-fix: legible panic. Assert the diagnostic fragment (NOT
                // merely "it panicked") so a band-aid panic elsewhere can't
                // false-green this witness.
                let msg = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("<non-string panic payload>");
                assert!(
                    msg.contains(DIAGNOSTIC_FRAGMENT),
                    "wrong-arena insert must panic with the misuse diagnostic \
                     (fragment {DIAGNOSTIC_FRAGMENT:?}); got: {msg}"
                );
            }
            Ok(id) => {
                // Pre-fix (guard reverted): the insert silently corrupted the
                // tree. Completing the repro HANGS on the cross-arena cycle —
                // this arm is the bounded-hang RED (see the header transcript).
                // If `layout` ever RETURNS, the corruption produced a
                // non-cyclic-but-still-wrong tree; fail loudly rather than
                // pass — the guard is still missing.
                rt.set_root(id);
                rt.layout(Size {
                    width: 200.0,
                    height: 200.0,
                });
                panic!(
                    "wrong-arena insert did NOT fail legibly: `insert_dyn` returned \
                     a corrupt id and `layout` returned instead of hanging — the \
                     misuse guard in `WidgetArena::insert_dyn` is missing"
                );
            }
        }
    });
}
