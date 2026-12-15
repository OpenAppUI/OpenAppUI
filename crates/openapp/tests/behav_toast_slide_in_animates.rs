//! **Connected-path pixel witness — a Toast overlay SLIDES IN (eases
//! through intermediate x positions) and SETTLES at its resting rect,
//! and the progression happens on an OTHERWISE-IDLE window with ZERO
//! signal writes between frames — under the ENGAGED partial-repaint
//! runtime.**
//!
//! # The architecture this pins (§43 animation-hardening card: Toast)
//!
//! The toast slide-in is an `Animated<f32>` (`toast.rs` ~707) armed at
//! toast-show (`ActiveToast::new` → `animate_to(target_x)`) and read via
//! `.peek()` in the overlay paint (`ToastQueue::paint` ~1212). That read
//! path is SAFE by architecture — but the SAFETY is load-bearing on TWO
//! runtime arms that a future refactor could quietly drop, freezing the
//! slide mid-tween:
//!
//! 1. **The overlay pass runs on EVERY frame — including idle-skip
//!    frames.** On a skip frame everything except the clear + widget
//!    walk still runs (the overlay pass repaints itself), so the moving
//!    pill keeps advancing. (MUTATION-TESTED CORRECTION: the
//!    `overlays.is_empty()` idle-skip arm at `runtime.rs` ~14067 is NOT
//!    load-bearing for the slide — forcing `idle_skip = true` on every
//!    frame leaves this witness green. That arm's real job is EXPIRY
//!    erasure — pinned by `expired_toast_pixels_are_erased_on_an_idle_
//!    window` below.)
//! 2. **The animation wake.** `WidgetApp::about_to_wait` keeps waking
//!    frames while `has_active_animations()` and feeds the (clamped)
//!    wall-clock delta into `advance_animations`, so the `Animated<f32>`
//!    interpolates forward tick-by-tick with no external signal writes.
//!    (The harness self-ticks, so the wake DECISION is pinned separately:
//!    `behav_wake_next_trace_event::needs_redraw_is_true_while_an_
//!    animation_is_live`.)
//!
//! What this witness genuinely kills (by-hand mutation verified): the
//! ease-to-snap class — collapsing `SLIDE_IN_DURATION` (or reduce-motion
//! leaking into the default path) REDs arm (a)'s ≥2-intermediate-positions
//! requirement; and any regression that stops the settled pill painting
//! its resting rect.
//!
//! # Why this is not covered by the existing toast tests
//!
//! - `openapp-widgets/tests/v22_toast_painted_pixel.rs` and
//!   `toast_slide_in_pause_on_occluded.rs` drive an ISOLATED `Runtime`
//!   (or a bare `ToastQueue`) with EXPLICIT `advance_animations(delta)`
//!   injections against a hand-built Skia surface — they never go
//!   through `WidgetApp` → `HeadlessHarness` → the engaged
//!   partial-repaint idle-skip gate, and they never prove the slide
//!   advances with ZERO signal writes across real wall-clock ticks.
//! - `openapp/tests/v23_p4_12_fix1_toast_real_button_click_paints.rs`
//!   drives the full harness but only asserts the RESTING pixel painted
//!   after a single `advance(250ms)` — it never observes an INTERMEDIATE
//!   position, and it fast-forwards with one explicit `advance`, so it
//!   does not exercise the real-cadence, idle-window progression.
//!
//! This witness closes that gap end-to-end.
//!
//! # The observable
//!
//! For the default `BottomTrailing` anchor in an 800×600 window the
//! toast pill's LEFT-edge x slides from `800` (fully off-screen-right)
//! to the resting `800 - 320 - 16 = 464`. The pill fills its 320×56 rect
//! with the toast-kind background tint (distinct from the window clear),
//! so the LEFTMOST pill pixel on the toast-band row IS the slide
//! observable. We scan that row every tick of a real ~20ms cadence loop
//! and collect the distinct leftmost-pill-x positions:
//!
//! - **(a) intermediate** — across the cadence loop the pill is observed
//!   at ≥2 DISTINCT intermediate x positions strictly between the
//!   off-screen start and the resting edge (proving it EASES, not snaps).
//! - **(b) settle** — a deadline loop ticks until the leftmost pill pixel
//!   reaches the resting left edge (~464) and stays there.
//! - **(c) idle-window pin** — every tick in the cadence loop is a bare
//!   `tick()` with NO signal writes between frames; the ONLY state change
//!   driving the pixels is the live tween. If the window idle-skipped
//!   (the `overlays.is_empty()` arm), the pixels would never move and (a)
//!   would collect a single frozen position → RED.
//!
//! # RE-PINNED (`fill_ref` capture) — fixture race, not a behavior change
//!
//! The pill-fill reference used to be "the first pixel at the pill's
//! resting-centre column that differs from the window clear". That condition
//! is met the instant ANY part of the sliding pill reaches that column —
//! including its shadow blend, its ~3px white card edge, and its 1px
//! anti-aliased transition — so whether the capture lands on the fringe or on
//! the interior depends entirely on how much wall-clock time elapsed between
//! the click and the first sample, i.e. on host load.
//!
//! A fringe capture is fatal downstream: the AA blend's exact value tracks the
//! pill's SUB-PIXEL PHASE (observed `[105,105,107]`, `[80,80,83]`,
//! `[204,204,205]` on consecutive frames of a single run), so once the pill
//! moves, `leftmost_pill_x` matches nothing, the settle `break` becomes
//! unreachable, and the cadence loop spins to its 8s deadline having recorded
//! exactly one intermediate — the centre column itself. That is precisely the
//! observed failure: `observed intermediate positions {624}`, with 624 being
//! `resting_left_x() + TOAST_WIDTH / 2`.
//!
//! Reproduced deterministically at BOTH this commit and its parent by
//! shortening the fixture cadence (`fill_ref` captured as `[252,252,252,255]`,
//! an AA fringe, and as `[255,255,255,255]`, the white card edge, against a
//! true interior fill of `[51,51,54,255]`). Pre-existing; unrelated to the
//! animation queue-and-arm (a probe confirmed this test queues ZERO
//! animations) and to the `ToastQueue` first-viewport re-anchor (a probe
//! confirmed it runs once over ZERO visible toasts, before the click pushes).
//!
//! **Nothing was weakened.** `solid_pill_fill` takes the colour of the LONGEST
//! contiguous non-backdrop run on the probe row, which only the interior fill
//! can supply (every impostor band is ≤3px; the fill spans ~310px). Every
//! observable — (a) ≥2 distinct intermediates, (b) settle at the resting edge,
//! (c) zero signal writes between frames — is unchanged, and the loop now
//! starts with MORE of the slide ahead of it than the old capture left.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use openapp::{button, column, install_thread_local_queue, Point, Toast, ToastQueue, WidgetApp};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton};
use openapp_widget::animation::set_reduce_motion_for_test;

// ---------------------------------------------------------------------------
// Single-threaded worker — the main-thread-pinned signals runtime +
// !Send HeadlessHarness require every harness op on ONE thread. The
// workspace-root `tests/common/on_main.rs` is not reachable from
// `crates/openapp/tests/*`, so we replicate the singleton-worker idiom
// inline (same shape as `behav_sidebar_toggle_animates.rs`).
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ── Geometry (mirrors `ToastQueue`'s public slot constants) ────────────
const TOAST_WIDTH: f32 = ToastQueue::TOAST_WIDTH; // 320
const TOAST_HEIGHT: f32 = ToastQueue::TOAST_HEIGHT; // 56
/// The stock toast margin (card `padding-defaults`: the stock pack over the
/// spacing ramp — `16` at the stock ramp the harness runs).
fn toast_margin() -> f32 {
    openapp::defaults::toast_margin(&openapp::SpacingScale::baseline())
}

/// Resting left-edge x for slot-0 in an 800-wide viewport:
/// `800 - 320 - 16 = 464`.
fn resting_left_x() -> f32 {
    800.0 - TOAST_WIDTH - toast_margin()
}

/// Probe row — the vertical center of the resting slot-0 rect. For the
/// `BottomTrailing` anchor the slide is horizontal, so this row is fixed
/// throughout the tween:
/// `slot_y = 600 - 16 - 56 = 528`; center `528 + 56/2 = 556`.
fn probe_y() -> f32 {
    600.0 - toast_margin() - TOAST_HEIGHT + TOAST_HEIGHT / 2.0 // 556
}

/// A single-click "Show toast" button sits top-left, well clear of the
/// bottom-right toast band, so it never pollutes the pill-edge scan.
/// `column()` default: the button lands near the origin; (30, 20) is
/// inside its rect.
const BUTTON_CLICK: Point = Point::new(30.0, 20.0);

/// Scan the probe row for the LEFTMOST x whose pixel matches the toast
/// pill's fill reference. Returns `None` when no pill pixel is present
/// (the pill is fully off-screen-right, or paint was skipped). The scan
/// covers the whole viewport width so a mid-flight pill anywhere in the
/// right half is caught.
fn leftmost_pill_x<A: openapp_platform::App>(
    harness: &mut HeadlessHarness<A>,
    fill_ref: [u8; 4],
) -> Option<u32> {
    (0..800u32).find(|&x| harness.pixel_at_logical(x as f32, probe_y()) == fill_ref)
}

/// Minimum contiguous same-colour run on the probe row that can only be the
/// pill's SOLID INTERIOR fill. The pill's leading edge is, in order:
/// backdrop → a ~1px shadow blend → a ~3px WHITE card edge → a 1px
/// anti-aliased transition → the solid fill (measured on this fixture:
/// `[245,245,247] · [215,215,215] · [255,255,255]×3 · [105,105,107] ·
/// [51,51,54]…`). Every non-fill band is ≤3 columns wide; the fill spans
/// ~310. 24 is an order of magnitude clear of the widest impostor.
const MIN_SOLID_RUN: u32 = 24;

/// The colour of the LONGEST contiguous non-backdrop same-colour run on the
/// probe row, or `None` while no run reaches [`MIN_SOLID_RUN`].
///
/// **Why not "the first pixel at the pill's centre column that differs from
/// the backdrop".** That was this fixture's original capture, and it is a
/// RACE: the condition "≠ backdrop" is satisfied the instant ANY part of the
/// sliding pill reaches the sampled column — including the shadow blend, the
/// white card edge, and the 1px anti-aliased transition. Whether the sample
/// lands on the fringe or on the interior depends purely on how much
/// wall-clock time elapsed between the click and the first sample, i.e. on
/// host load. Capturing a fringe colour poisons every later
/// `leftmost_pill_x` lookup: the AA blend's exact value is a function of the
/// pill's SUB-PIXEL PHASE (observed `[105,105,107]`, `[80,80,83]`,
/// `[204,204,205]` on consecutive frames of one run), so once the pill moves
/// the lookup matches nothing, the settle `break` is unreachable, and the
/// cadence loop spins to its 8s deadline reporting a single intermediate —
/// the exact shape of the observed failure (`observed intermediate positions
/// {624}`, 624 being the centre column itself). Reproduced deterministically
/// at BOTH this commit and its parent by shortening the fixture cadence
/// (`fill_ref` captured as `[252,252,252,255]` — an AA fringe — and
/// `[255,255,255,255]` — the white card edge).
///
/// A longest-run scan cannot be fooled by any of them, needs no knowledge of
/// the pill's palette, and is immune to the message glyphs (which only break
/// the fill into runs — the longest surviving run is still the fill).
fn solid_pill_fill<A: openapp_platform::App>(
    harness: &mut HeadlessHarness<A>,
    window_clear: [u8; 4],
) -> Option<[u8; 4]> {
    let row: Vec<[u8; 4]> = (0..800u32)
        .map(|x| harness.pixel_at_logical(x as f32, probe_y()))
        .collect();
    let mut best: Option<(u32, [u8; 4])> = None;
    let mut run_len = 0u32;
    for x in 0..row.len() {
        if row[x] == window_clear {
            run_len = 0;
            continue;
        }
        run_len = if x > 0 && row[x] == row[x - 1] {
            run_len + 1
        } else {
            1
        };
        if best.map(|(n, _)| run_len > n).unwrap_or(true) {
            best = Some((run_len, row[x]));
        }
    }
    best.filter(|(n, _)| *n >= MIN_SOLID_RUN).map(|(_, c)| c)
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-pixel-witness; mechanism=Toast::show arms the slide-in Animated<f32>; on an OTHERWISE-IDLE engaged-partial-repaint window (ZERO signal writes between frames) the overlays-never-idle-skip arm + has_active_animations wake keep the frame repainting, so the pill eases through ≥2 distinct intermediate x positions and settles at the resting rect instead of freezing/snapping
#[test]
fn toast_slide_in_eases_and_settles_on_an_idle_window() {
    on_main(|| {
        // Real easing (NOT reduce-motion snap). This is also the
        // non-vacuity lever: `set_reduce_motion_for_test(true)` collapses
        // the tween to an instantaneous jump to `target_x`, so the
        // intermediate-position assertion below goes RED.
        set_reduce_motion_for_test(false);

        // ── Build the app through the PUBLIC surface. The ToastQueue is
        //    installed BOTH as a runtime overlay (so the runtime drives
        //    tick/paint) AND as the thread-local default (so a bare
        //    `Toast::show()` resolves to it). Both handles share one
        //    backing `Rc<RefCell<..>>`. ─────────────────────────────
        let queue = ToastQueue::new();
        install_thread_local_queue(queue.clone());

        let queue_for_click = queue.clone();
        let body = || {
            WidgetApp::root(column().child({
                let __w = button("Show toast");
                __w.clicked().listen(move |_| {
                    // Fired from inside the runtime's dispatch → animation scope,
                    // so the freshly-minted slide-in `Animated<f32>` registers
                    // with the per-window animation registry (`animate_to` there
                    // requires a live scope, exactly like real app usage).
                    // A long-lived toast: the cadence + settle loops below run on
                    // REAL wall-clock deadlines (4s + 8s) — under host load the
                    // default 4s auto-dismiss can fire before the final resting
                    // probes, so the center pixel catches the pill mid-dismiss
                    // (the observed load flake). This witness pins slide-IN;
                    // auto-dismiss has its own witnesses.
                    let _ = Toast::info("hello")
                        .duration(Duration::from_secs(600))
                        .show();
                    let _ = &queue_for_click; // keep the handle alive in the closure
                });
                __w
            }))
        };

        let app = {
            let detached_app = WidgetApp::new_once(body);
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, openapp::OverlayOrigin::Window, {
                let presenter = queue.clone();
                move || presenter
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // Window-clear reference: a known-empty pixel on the toast-band
        // row (far left, where no pill ever rests — the pill's leftmost
        // resting x is 464). Used both as the pill-distinctness guard and
        // as the "no toast painted here" sentinel.
        let window_clear = harness.pixel_at_logical(20.0, probe_y());

        // ── Fire the toast via a REAL synthetic click on the button.
        //    The click routes through the runtime's `dispatch_event`,
        //    which wraps the closure body in the animation scope. ─────
        let mods = Modifiers::default();
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        // One tick so the click's toast push reaches the queue and the
        // first overlay solve arms the tween.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert_eq!(
            queue.visible_count(),
            1,
            "the button click must have pushed exactly one visible toast \
             (click missed at {BUTTON_CLICK:?}?); got {}",
            queue.visible_count(),
        );

        // ── The pill fill reference (FIXTURE step, not the observable).
        //
        // HARDENED — this capture used to be "the first pixel at the pill's
        // resting-centre column that differs from the backdrop", which is a
        // host-load race: it accepts the pill's shadow blend, its white card
        // edge, and its sub-pixel-phase-dependent AA fringe just as readily as
        // the interior fill, and a fringe capture makes the settle `break`
        // below permanently unreachable. See `solid_pill_fill` for the full
        // mechanism + the deterministic reproduction. We now take the colour
        // of the LONGEST contiguous non-backdrop run on the probe row, which
        // only the interior fill can supply.
        //
        // We cannot use an explicit `advance` for the load-bearing loop (that
        // would defeat the idle-window pin), but driving real-cadence frames
        // until the pill is far enough in to expose a solid run is a fixture
        // step. It also strictly HELPS the observable: the loop below starts
        // with more of the slide still ahead of it than the old capture left.
        let mut fill_ref: Option<[u8; 4]> = None;
        {
            let deadline = Instant::now() + Duration::from_secs(4);
            while fill_ref.is_none() {
                fill_ref = solid_pill_fill(&mut harness, window_clear);
                if fill_ref.is_some() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "fixture guard: the toast never painted a solid {MIN_SOLID_RUN}px fill \
                     run into the viewport within the deadline — the slide-in never \
                     advanced (idle-skip freeze?)"
                );
                harness.advance(Duration::from_millis(20));
            }
        }
        let fill_ref = fill_ref.expect("fill reference captured above");
        assert_ne!(
            fill_ref, window_clear,
            "fixture guard: the toast pill fill must differ from the window clear color"
        );

        // ─────────────────────────────────────────────────────────────
        // (a) + (c): drive REAL ~20ms cadence with ZERO signal writes
        // between frames. Each iteration is a bare `tick()` — the ONLY
        // thing that can move the pill is the live `Animated<f32>` tween
        // repainting through the overlay loop (which never idle-skips
        // because `overlays` is non-empty). Collect the DISTINCT leftmost
        // pill-x positions observed strictly between off-screen-right and
        // the resting edge.
        //
        // The slide is ~250ms (`ActiveToast::SLIDE_IN_DURATION`); the
        // `about_to_wait` clamp caps a per-tick delta at ~67ms, so a
        // ~20ms cadence gives ~12+ frames across the tween — many
        // intermediate samples. We keep ticking until the pill settles or
        // the deadline hits, recording every distinct intermediate x.
        // ─────────────────────────────────────────────────────────────
        let resting = resting_left_x().round() as u32;
        // The leftmost SOLID-fill column sits a few px inside the true
        // left edge (edge anti-aliasing / a corner-radius chamfer make
        // the first 1–5 px of the pill AA-blended, so they don't
        // exact-match `fill_ref`). Treat "arrived" as within this band of
        // the geometric resting edge, and require an intermediate to be
        // meaningfully further out so the settled frame is never
        // miscounted as intermediate.
        const SETTLE_BAND: u32 = 8;
        let mut intermediates: BTreeSet<u32> = BTreeSet::new();
        let deadline = Instant::now() + Duration::from_secs(8);
        // The loop exits ONLY by arriving at the resting band (`break`) —
        // any other outcome trips the deadline panic, so reaching the code
        // after the loop is itself the settle proof (arm (b)).
        loop {
            if let Some(x) = leftmost_pill_x(&mut harness, fill_ref) {
                // "Intermediate" = clearly right of the resting band (the
                // pill has not yet arrived) and inside the viewport.
                if x > resting + SETTLE_BAND + 4 && x < 799 {
                    intermediates.insert(x);
                }
                if x <= resting + SETTLE_BAND {
                    break;
                }
            }
            assert!(
                Instant::now() < deadline,
                "the slide never settled at the resting left edge {resting}; \
                 observed intermediate positions {intermediates:?} — the tween \
                 stalled (idle-window frames not repainting the overlay?)"
            );
            // ZERO signal writes here — a bare frame-cadence step. This is
            // the idle-window pin: the pixels advance ONLY because the
            // live overlay tween keeps the frame repainting.
            harness.advance(Duration::from_millis(20));
        }

        assert!(
            intermediates.len() >= 2,
            "the toast must EASE through the slide, not snap: expected ≥2 DISTINCT \
             intermediate pill left-edge x positions strictly between off-screen-right \
             and the resting edge {resting}, but observed {n} distinct: {intermediates:?}. \
             With reduce-motion snap (or a frozen idle-skip), the pill jumps straight to \
             the resting edge and this set collapses to <2.",
            n = intermediates.len(),
        );

        // ── (b): the slide SETTLED at the resting rect (proven by the
        //    loop having exited via `break`, not the deadline panic).
        //    Confirm the resting left edge holds and the pill center
        //    paints the fill (it did not overshoot / vanish). ─────────
        let settled_left =
            leftmost_pill_x(&mut harness, fill_ref).expect("pill present at the resting position");
        assert!(
            settled_left <= resting + SETTLE_BAND,
            "settled pill left edge must sit at the resting edge ~{resting} (±{SETTLE_BAND}); \
             got {settled_left}"
        );
        let resting_center =
            harness.pixel_at_logical(resting_left_x() + TOAST_WIDTH / 2.0, probe_y());
        assert_eq!(
            resting_center, fill_ref,
            "the settled toast must paint its fill at the resting center; got {resting_center:?}"
        );
    });
}

/// **Expiry-erase pin — the by-hand mutation killer for the engaged
/// idle-skip gate's `overlays.is_empty()` arm (`runtime.rs` ~14067).**
///
/// Mutation testing showed the SLIDE witness above does NOT depend on
/// that arm: on a skip frame everything except the clear + widget walk
/// still runs — the overlay pass repaints itself — so the slide survives
/// even a forced always-skip. The arm's real job is EXPIRY: a toast can
/// expire with NO signal write (the gate comment says exactly this), an
/// EXPIRED toast paints NOTHING, and without the skip-disabling arm the
/// idle window never runs the clearing frame — the dead pill's pixels
/// would linger forever. Dropping the arm makes THIS test fail (the fill
/// never leaves the band).
#[test]
fn expired_toast_pixels_are_erased_on_an_idle_window() {
    on_main(|| {
        // Snap-in (reduce motion): the observable here is expiry-ERASE,
        // not the tween — the slide has its own witness above.
        set_reduce_motion_for_test(true);

        let queue = ToastQueue::new();
        install_thread_local_queue(queue.clone());
        let queue_for_click = queue.clone();
        let body = || {
            WidgetApp::root(column().child({
                let __w = button("Show toast");
                __w.clicked().listen(move |_| {
                    // Short-lived: the 300ms wall-clock timer expires inside
                    // the bounded idle loop below. (Generous DEADLINES make
                    // host load a delay, never a flake — the assertion
                    // direction is "eventually erased".)
                    let _ = Toast::info("bye")
                        .duration(Duration::from_millis(300))
                        .show();
                    let _ = &queue_for_click;
                });
                __w
            }))
        };
        let app = {
            let detached_app = WidgetApp::new_once(body);
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, openapp::OverlayOrigin::Window, {
                let presenter = queue.clone();
                move || presenter
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );
        let window_clear = harness.pixel_at_logical(20.0, probe_y());

        let mods = Modifiers::default();
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: BUTTON_CLICK,
                button: MouseButton::Left,
                modifiers: mods,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert_eq!(
            queue.visible_count(),
            1,
            "the click must push one visible toast"
        );

        // Snap-in puts the pill at rest at once; wait (bounded) for its fill.
        let deadline = Instant::now() + Duration::from_secs(4);
        let fill_ref = loop {
            harness.advance(Duration::from_millis(10));
            let px = harness.pixel_at_logical(resting_left_x() + TOAST_WIDTH / 2.0, probe_y());
            if px != window_clear {
                break px;
            }
            assert!(
                Instant::now() < deadline,
                "fixture: the snapped-in pill never appeared at the resting rect"
            );
        };

        // Idle past expiry: bare frame-cadence steps only (zero signal writes
        // between frames — the toast expires purely on the frame-clock timer).
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            harness.advance(Duration::from_millis(10));
            let px = harness.pixel_at_logical(resting_left_x() + TOAST_WIDTH / 2.0, probe_y());
            if px == window_clear {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "expired toast pixels were never ERASED on the idle window — \
                 the frame idle-skipped with a resident overlay (was the \
                 `overlays.is_empty()` idle-skip arm dropped?); center still {px:?}"
            );
        }
        assert!(
            leftmost_pill_x(&mut harness, fill_ref).is_none(),
            "no pill-fill pixels may remain anywhere on the toast band after expiry"
        );
        assert_eq!(
            queue.visible_count(),
            0,
            "the queue must have expired the toast"
        );
    });
}
