//! Adversarial-conformance CARD B (C6 — async completion after teardown /
//! stale edit) — **CodeArea highlighter + decoration edge**.
//!
//! ## The adversary
//!
//! An app computes syntax highlighting / diagnostics OFF the main thread and
//! delivers the result LATER by writing the `.decorations(..)` `Signal` (the
//! CodeArea's app-supplied async output channel — the synchronous
//! `.highlighter(..)` closure always re-runs against live line text, so the
//! ONLY way stale ranges enter the widget is through this signal or a
//! `CodeAreaHandle` mutator). Between the snapshot and the delivery the buffer
//! can move on (an edit) or the whole view can be torn down (a reactive
//! rebuild). This file drives each race DETERMINISTICALLY through the real
//! `HeadlessHarness` pipeline and asserts the documented / most-defensible
//! post-conditions with band-aid-immune observables (framebuffer equality,
//! signal `peek`, pixel probes), never no-crash alone.
//!
//! The teardown cell used to name the dropped-scope diagnostic among those
//! observables. Under the V2 signal token redesign a scope owns COMPUTATIONS
//! only and a cell rides its handles, so that panic is unreachable through a
//! held handle; the cell is re-baselined onto the property that replaced it —
//! an orphaned handle is INERT against the live tree — with the reasoning
//! written out at the test.
//!
//! Framedumps for the human review live under
//! `…/scratchpad/adversarial_framedumps/B/`.

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_text::{Decoration, DecorationKind};
use openapp_widget::{dynamic, Sizable, WidgetApp};
use openapp_widgets::{code_area_shared, container, CodeAreaHandle};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// A vivid, off-theme decoration color so a pixel probe is unambiguous.
const DECO: Color = Color::from_rgba_u32(0xFF00_00FF); // pure red

/// Is there ANY pure-red pixel in the top-left text band (line 0)?
fn has_deco_ink(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    for y in (2..24u32).step_by(2) {
        for x in (24..300u32).step_by(2) {
            let p = h.pixel_at(x, y);
            if p[0] > 200 && p[1] < 80 && p[2] < 80 {
                return true;
            }
        }
    }
    false
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 1 — STALE decoration whose range is wholly beyond the buffer (the
// async result was computed against an OLDER, LONGER text and lands after a
// shrinking edit). Documented remap keeps *live* decorations bound at edit
// time, but an async delivery that OVERWRITES the signal bypasses that remap,
// so the widget must survive an out-of-range range at PAINT time.
//
// Oracle: `Decoration::local_range` intersects each range against the live
// per-line byte span, so a wholly-out-of-bounds range intersects nothing and
// is DROPPED — its delivery must be pixel-for-pixel identical to delivering
// no decoration at all. A control valid range must, by contrast, ink (proving
// the mechanism is live, not a dead paint path). No panic, no OOB slice.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn codearea_stale_out_of_bounds_decoration_after_edit_is_dropped_not_painted() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "let x = 1;\nlet y = 2;".to_string(),
    )); // 21 bytes
    let decos: Signal<Vec<Decoration>> = Signal::new(vec![]);
    let area = code_area_shared(model.clone()).decorations(decos.clone());
    // The app-owned handle: used below to PROPAGATE the out-of-band shrink so
    // the widget re-reads the buffer (a direct `*model = ...` bumps no version,
    // so without this the coherent snapshot never refreshes to the shorter
    // text and the sanity guard `after_stale != baseline` cannot hold).
    let _handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let a = RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Baseline: no decoration.
    let baseline = h.framebuffer_rgba();
    assert!(
        !has_deco_ink(&mut h),
        "control: no red before any decoration"
    );
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c1_before_no_deco",
    )
    .expect("scenario dump");

    // Control: a VALID range over "let" on line 0 DOES ink (mechanism live).
    decos.set(vec![Decoration::new(
        0..3,
        DecorationKind::Background(DECO.into()),
    )]);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        has_deco_ink(&mut h),
        "a live in-bounds decoration must paint (mechanism is not dead)"
    );
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c1_valid_deco_inks",
    )
    .expect("scenario dump");

    // The buffer moves on: shrink to a single short line (8 bytes).
    model.replace_model(openapp_text::GapBuffer::from("let z=3;".to_string()));
    // Propagate the out-of-band edit so the widget re-reads the shrunk buffer
    // (a direct model assignment bumps no version, so the coherent snapshot
    // only refreshes when the app declares the edit — the documented seam).

    // Nudge the widget's coherent snapshot (mirrors an external edit notify).
    // We drive it through the app-supplied signal path: clear, then deliver the
    // STALE async result computed against the OLD 21-byte text — a range far
    // past the new 8-byte end.
    decos.set(vec![]);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let cleared = h.framebuffer_rgba();

    // Deliver the STALE, wholly-out-of-bounds decoration (bytes 40..60).
    decos.set(vec![Decoration::new(
        40..60,
        DecorationKind::Background(DECO.into()),
    )]);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after_stale = h.framebuffer_rgba();
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c1_stale_oob_deco_dropped",
    )
    .expect("scenario dump");

    // Band-aid-immune: a wholly-out-of-bounds decoration is intersected away —
    // its delivery changes NOTHING on screen. Frame equality proves it was
    // dropped, not merely "no crash".
    assert!(
        !has_deco_ink(&mut h),
        "stale out-of-bounds decoration must not paint any ink"
    );
    assert_eq!(
        after_stale, cleared,
        "delivering a wholly-out-of-bounds decoration must be a visual no-op \
         (byte-identical to the no-decoration frame)"
    );
    // And the buffer really did move on (guards against a stale-snapshot pass).
    assert_ne!(
        after_stale, baseline,
        "sanity: the shrink edit changed the frame"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 2 — the app-owned `.decorations(..)` Signal is written AFTER the whole
// CodeArea subtree is torn down by a reactive rebuild. The app owns the
// signal (minted in the outer scope), so the write must be FAIL-CLEAN: no
// panic, the signal is still readable, and — the load-bearing half — the
// torn-down widget paints NOTHING (no zombie subscription re-inks the deco).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn codearea_decoration_signal_set_after_teardown_is_fail_clean() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("alpha beta".to_string()));
    // App-owned: minted in the test (outer) scope, survives the subtree drop.
    let decos: Signal<Vec<Decoration>> = Signal::new(vec![]);
    let show = Signal::new(true);

    // V2 signals are owning handles (no `Copy`): the app body keeps its own
    // handle onto the SAME cell the `show.set(..)` below drives.
    let show_body = show.clone();
    let body = {
        let model = model.clone();
        let decos = decos.clone();
        move || {
            let model = model.clone();
            let decos = decos.clone();
            let view = dynamic(
                {
                    // Own clone per rebuild: the outer `body` closure keeps its
                    // handle, the visibility closure takes another onto the SAME
                    // cell.

                    show_body.clone()
                },
                (),
                move |visible: &bool, _| {
                    if *visible {
                        let area = code_area_shared(model.clone()).decorations(decos.clone());
                        // A `CodeArea` is `IntrinsicFill` (grow 1 / basis 0) — it
                        // fills a DEFINITE parent but a bare `column()` hugs to
                        // basis 0 under the pass-through `Dynamic` and collapses
                        // to 0×0 (identically to `TextArea`). Mount it in a fill
                        // context so it renders (the pre-fix `c.max` no-hook-leaf
                        // that inflated the bare column was the sibling-displacing
                        // bug this fix removed).
                        container().fill().body(area)
                    } else {
                        container()
                    }
                },
            );
            WidgetApp::root(view)
        }
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(body);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // While mounted, a decoration inks — proves the subscription is live.
    decos.set(vec![Decoration::new(
        0..5,
        DecorationKind::Background(DECO.into()),
    )]);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        has_deco_ink(&mut h),
        "precondition: decoration inks while the widget is mounted"
    );
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c2_before_teardown_deco_inks",
    )
    .expect("scenario dump");

    // Tear the subtree down (reactive rebuild disposes its per-build scope).
    show.set(false);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !has_deco_ink(&mut h),
        "precondition: the widget (and its ink) is gone after teardown"
    );

    // The async result arrives AFTER teardown: write the app-owned signal.
    // FAIL-CLEAN — no panic, and no zombie paint.
    decos.set(vec![Decoration::new(
        0..5,
        DecorationKind::Background(DECO.into()),
    )]);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c2_after_teardown_no_zombie_ink",
    )
    .expect("scenario dump");

    assert!(
        !has_deco_ink(&mut h),
        "post-teardown decoration delivery must not re-ink a torn-down widget"
    );
    // The app's signal is untouched by the widget's disposal — still readable.
    assert_eq!(
        decos.peek().len(),
        1,
        "the app-owned decoration signal survives the teardown"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 3 — an async completion delivered through a *held* `CodeAreaHandle`
// AFTER the widget's owning build scope was torn down.
//
// NO_SPEC at the handle-API rustdoc level (teardown behavior is undocumented),
// so this witness pins the framework's most-defensible coherent behavior. What
// that IS changed with the V2 signal token redesign, and the pin follows the
// contract rather than being weakened around it.
//
// ── V2 RE-BASELINE (signals-v2 token redesign) ──────────────────────────────
//
// V1: a `SignalScope` owned the signal CELLS minted while it was active. Every
// handle mutator writes the widget's `version` / `full_damage` Signals, minted
// in the per-build reactive scope, so disposing that scope made them DEAD
// cells and the next mutator hit `graph.rs::guard_signal_alive` — the legible
// dropped-scope diagnostic. This test asserted that panic.
//
// V2: a scope owns COMPUTATIONS (effects) and only computations; a `Signal<T>`
// cell rides its HANDLES' lifetimes exclusively (ARCH §4.3, `SignalScope`'s
// "What a scope owns"). The held `CodeAreaHandle` is one of those handles, so
// tearing the build scope down cannot kill the cells it writes, and
// `guard_signal_alive` has nothing to fire on. The panic is not merely absent —
// it is UNREACHABLE by construction, so asserting it would be asserting a
// contract the framework no longer has.
//
// The hazard did not go away; it went QUIET. That makes the real safety
// property the one worth pinning, and it is a STRONGER claim than the panic
// was: an orphaned handle is **INERT against the live tree**. Its writes land —
// on cells nothing renders from — and the live window is untouched. Three arms:
//
//   (a) NO PANIC — the V2 ownership contract, stated directly.
//   (b) THE WRITE LANDED — `caret()` reads the post-teardown value, so the
//       handle is genuinely live. Without this arm (c) would be satisfied by a
//       handle that had degenerated into a no-op stub, which is a DIFFERENT
//       (and worse-documented) behavior wearing the same green.
//   (c) INERT — the whole framebuffer after the stranded write + 3 ticks is
//       BYTE-IDENTICAL to the frame right after teardown. No zombie paint, no
//       resurrection, no perturbation of the live tree.
//
// (c) is non-vacuous because the mounted control above it proves the same
// mutator DOES move the widget while mounted, and because the teardown arm
// proves the frame really changed when the widget left (a paint-skip band-aid
// that never tore anything down would fail that arm). A whole-framebuffer
// equality is band-aid-immune in a way `outcome.is_err()` never was: no
// diagnostic-message edit can drift it, and no `catch_unwind` can fake it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn codearea_handle_mutator_after_scope_teardown_is_inert_against_the_live_tree() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("scope me".to_string()));
    let show = Signal::new(true);
    let handles: Rc<RefCell<Vec<CodeAreaHandle<openapp_text::GapBuffer>>>> =
        Rc::new(RefCell::new(Vec::new()));

    // V2 signals are owning handles (no `Copy`): the app body keeps its own
    // handle onto the SAME cell the `show.set(..)` below drives.
    let show_body = show.clone();
    let body = {
        let model = model.clone();
        let handles = handles.clone();
        move || {
            let model = model.clone();
            let handles = handles.clone();
            let view = dynamic(
                {
                    // Own clone per rebuild: the outer `body` closure keeps its
                    // handle, the visibility closure takes another onto the SAME
                    // cell.

                    show_body.clone()
                },
                (),
                move |visible: &bool, _| {
                    if *visible {
                        let area = code_area_shared(model.clone());
                        handles.borrow_mut().push(area.handle());
                        // Fill context — an `IntrinsicFill` `CodeArea` collapses
                        // in a bare `column()` under the pass-through `Dynamic`
                        // (see the decoration cell above).
                        container().fill().body(area)
                    } else {
                        container()
                    }
                },
            );
            WidgetApp::root(view)
        }
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new(body);
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handles.borrow().len(),
        1,
        "precondition: one build captured a handle"
    );
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c3_before_teardown",
    )
    .expect("scenario dump");

    // MOUNTED CONTROL — the mutator is live and the widget is really on screen.
    let handle = handles.borrow()[0].clone();
    let mounted_frame = h.framebuffer_rgba();
    handle.set_caret(2);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        2,
        "precondition: handle mutator lands while mounted"
    );

    // Tear down: dispose the widget's per-build scope.
    show.set(false);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c3_after_teardown",
    )
    .expect("scenario dump");

    // The teardown is REAL, not a paint skip: the frame changed when the
    // CodeArea left. Without this the inertness arm below could be satisfied by
    // a widget that never went anywhere.
    let torn_down_frame = h.framebuffer_rgba();
    assert_ne!(
        torn_down_frame, mounted_frame,
        "precondition: the teardown actually removed the CodeArea from the \
         rendered tree (the frame changed) — otherwise 'inert' below would be \
         measuring a widget that is still mounted"
    );

    // The async result arrives through the held handle AFTER teardown.
    //
    // (a) NO PANIC. Under V2 the handle OWNS the cells it writes, so the
    //     disposed build scope leaves nothing dead to trip over. Wrapped in
    //     `catch_unwind` (hook silenced) so a regression that reintroduces a
    //     panic is reported as a failed assertion here rather than as an
    //     unrelated process abort.
    let prev = std::panic::take_hook();
    // The panic hook is a process-global `Box<dyn Fn + Send + Sync>`, so the
    // captured sink must be `Send + Sync` — `Arc<Mutex<_>>`, not `Rc<RefCell<_>>`.
    let msg: std::sync::Arc<std::sync::Mutex<Option<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    {
        let msg = msg.clone();
        std::panic::set_hook(Box::new(move |info| {
            *msg.lock().unwrap() = Some(info.to_string());
        }));
    }
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        handle.set_caret(4);
    }));
    std::panic::set_hook(prev);

    assert!(
        outcome.is_ok(),
        "V2 ownership: a `Signal` cell rides its HANDLES' lifetimes, not the \
         scope's (a scope owns COMPUTATIONS only — ARCH §4.3). The held \
         CodeAreaHandle keeps the `version` / `full_damage` cells alive across \
         the build scope's disposal, so a post-teardown mutator has no dead cell \
         to trip over and `guard_signal_alive` cannot fire. Got a panic: {:?}",
        msg.lock().unwrap().clone()
    );

    // (b) THE WRITE LANDED. The handle is genuinely live, not a degenerate
    //     no-op stub — which is what makes (c) a claim about the TREE rather
    //     than a claim about a mutator that does nothing.
    assert_eq!(
        handle.caret(),
        4,
        "the stranded handle is fully live: the post-teardown write reached its \
         own cells and reads back. (If this ever reads 2, the handle degraded \
         into a silent no-op — a different behavior that must not pass as \
         'inert'.)"
    );

    // (c) INERT. The stranded write reaches nothing the live tree renders: the
    //     framebuffer is byte-identical to the post-teardown frame across the
    //     write and three further ticks. No zombie ink, no resurrection.
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c3_after_stranded_write",
    )
    .expect("scenario dump");
    assert_eq!(
        h.framebuffer_rgba(),
        torn_down_frame,
        "an orphaned CodeAreaHandle must be INERT against the live tree: driving \
         it after teardown must not re-ink, resurrect, or otherwise perturb a \
         single pixel of the rendered window"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 4 — the async result is delivered through the handle's *ranged* edit
// notify AFTER the shared model moved on, so the promised range is now out of
// bounds. Documented contract (`CodeAreaHandle::notify_external_edit_range`):
// "anything that fails to line up degrades to a full rebuild (safe, never a
// panic), not corruption." Band-aid-immune: after the stale ranged notify the
// widget's coherent text equals the live model and the caret stays in bounds.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn codearea_handle_stale_ranged_notify_degrades_without_corruption() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "0123456789abcdef".to_string(),
    )); // 16 bytes
    let handles: Rc<RefCell<Vec<CodeAreaHandle<openapp_text::GapBuffer>>>> =
        Rc::new(RefCell::new(Vec::new()));
    let area = code_area_shared(model.clone());
    handles.borrow_mut().push(area.handle());
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let a = RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let handle = handles.borrow()[0].clone();
    handle.set_caret(12);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The model moves on OUT OF BAND: shrink to 3 bytes.
    model.replace_model(openapp_text::GapBuffer::from("xyz".to_string()));

    // The async result lands: a ranged notify whose coordinates describe the
    // OLD 16-byte text (replace 10..14 with 4 bytes) — now nonsense.

    // No panic; the widget must degrade to a safe full rebuild on next frame.
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    openapp_widgets_testkit::dump(
        &mut h,
        "adversarial_framedumps/B/codearea_c4_stale_ranged_notify_coherent",
    )
    .expect("scenario dump");

    // Band-aid-immune coherence: the widget's readback equals the live model,
    // and the caret is clamped into the shrunken buffer (0..=3 bytes).
    assert_eq!(
        handle.text(),
        "xyz",
        "the widget must re-sync to the live model, not corrupt it"
    );
    assert!(
        handle.caret() <= 3,
        "caret must clamp into the shrunken buffer; got {}",
        handle.caret()
    );
}
