//! Phase 7 — E5 (Surface-lost recovery, AP#13 lifecycle) — D6 kind-3 COVERAGE SEAM.
//!
//! ┌──────────────────────────────────────────────────────────────────────────┐
//! │  GREEN-ON-MAIN COVERAGE SEAM  (is_red = false — NOT an INTENTIONAL RED)     │
//! └──────────────────────────────────────────────────────────────────────────┘
//!
//! This file is a **D6 kind-3 coverage seam** (`docs/build/phase7-MetalGPU/
//! ENTRIES.md` §D6 — binding), the honest witness kind for a genuinely
//! GPU-on-screen behavior that **cannot be witnessed headless** (no live GPU +
//! on-screen window in a planning agent). The live display-sleep /
//! monitor-disconnect recovery — `CAMetalLayer::nextDrawable()` returns `nil`
//! ⇒ the layer is recreated ⇒ the next frame paints ⇒ the prior frame's content
//! is acceptably lost (ARCHITECTURE.md:2794-2799 / §7.7) — requires a live GPU
//! and an on-screen window, so it is **named as a live-Mac execution gate** (see
//! "LIVE-MAC EXECUTION GATE" below), NOT faked as a behavioral RED (honesty over
//! coverage theater, §D6 closing line).
//!
//! ## What this seam covers (the unit-testable LIFECYCLE logic)
//!
//! E5 has TWO factorable pure-logic pieces that are unit-testable with ZERO GPU.
//! The sibling file `tests/p7_e5_metal_surface_lost_recreate_predicate_seam.rs`
//! pins the stateless *predicate* (`should_recreate_layer(Option) -> bool`).
//! THIS file pins the two STATEFUL pieces that the predicate alone does not — the
//! pieces modelled EXACTLY on the shipping `RasterSurface::needs_full_clear`
//! arm/consume machinery (`crates/openapp-paint/src/skia/surface.rs:42`,
//! armed at :78/:132, consumed-once at :150 `take_needs_full_clear`, asserted at
//! `surface.rs:240-242`):
//!
//!   1. **The recreate ARM/CONSUME one-shot flag.** A `nil`-drawable during
//!      `present` ARMS a "needs-recreate" flag; the next frame's acquire CONSUMES
//!      it exactly once (returns `true` the first time, `false` thereafter), then
//!      it re-arms only on the next nil. This mirrors `take_needs_full_clear`'s
//!      `std::mem::replace(&mut flag, false)` consume-once precisely (one nil ⇒
//!      one recreate, never a per-frame recreate thrash).
//!   2. **The OPEN → LOST → RECREATED → OPEN lifecycle state machine**, driven
//!      over **≥3 full cycles** so a maker cannot land a one-shot-only or
//!      stuck-state machine that recovers once then wedges.
//!
//! The REAL OBSERVABLE asserted here is the consumed `bool` / the lifecycle
//! `enum` STATE read through an explicit accessor — never a return-value proxy,
//! never a trace-as-proxy. The arm/consume flag exposes its armed state through a
//! non-consuming peek (`needs_recreate()` — the `#[doc(hidden)] __for_test`
//! analogue, mirroring `RasterSurface::needs_full_clear()` at `surface.rs:158`)
//! and its one-shot drain through `take_needs_recreate()` (the
//! `take_needs_full_clear` analogue). The nil condition is injected as a **plain
//! `bool`** (`drawable_was_nil`) — NO GPU, NO `MTLDevice`, NO `CAMetalLayer` is
//! ever constructed (exactly as the E3 fallback test injects device-init as
//! `Option<Device>`, and as `drawable_size_px` in the E4 seam is pure
//! arithmetic).
//!
//! ───────────────────────────────────────────────────────────────────────────
//! WHY GREEN AND NOT RED (greenability honesty)
//! ───────────────────────────────────────────────────────────────────────────
//! Phase-7 PLANNING witnesses do NOT enable the `metal` / `gpu-metal` feature
//! (they assert the *absence* of Metal wiring), so the production lifecycle
//! types cannot be imported here without pulling Metal into the dep graph. Per
//! §D6 kind-3, a coverage seam ships a **mutation-resistant GREEN reference
//! implementation** of the unit-testable logic — the `RecreateArm` one-shot flag
//! and the `LayerLifecycle` state machine below — pinning the exact arm/consume
//! contract + transition table the production code must satisfy. When E5 lands
//! `crates/openapp-paint/src/skia/metal_painter.rs` (D6 kind-3 → production),
//! the production recreate-arm MUST be the `take_needs_full_clear` shape (set on
//! nil-drawable at present, consumed once at the next acquire) and the production
//! lifecycle MUST follow this transition table; the maker re-points the live
//! behavior through the LIVE-MAC EXECUTION GATE below. This file stays GREEN
//! throughout — it is the algebraic + state-machine contract; the live gate is
//! the on-screen proof.
//!
//! GAP (production mechanism absent on `f69f518bc` — re-derived against the
//! worktree, which == `main`):
//!   * `MetalSkiaPainter`                               — absent (grep across
//!     `crates/*/src` for `MetalSkiaPainter|nextDrawable|surface_lost|
//!     recreate_layer|should_recreate` returns ZERO).
//!   * `crates/openapp-paint/src/skia/metal_painter.rs` — does not exist.
//!   * No surface-lost recovery exists ANYWHERE in production source. The
//!     softbuffer present path has zero recovery: `present()` errors are dropped
//!     via `let _ = buffer.present()` at
//!     `crates/openapp-paint/src/skia/painter.rs:1039` and `:1043`, and
//!     `buffer_mut()` failure only warns + returns at
//!     `crates/openapp-platform/src/app.rs:1005-1011`.
//!   * The contract IS documented at `docs/ARCHITECTURE.md:2794-2799`
//!     ("Surface-lost recovery. Both backends survive surface loss — Metal:
//!     nextDrawable() returning nil triggers a full layer recreation. Next frame
//!     paints; previous frame content is lost.") but is **pure prose with no
//!     code** — this seam is the executable form of that prose contract.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! MUTATIONS THAT FLIP THIS SEAM RED (mutation-resistance, AP#15)
//! ───────────────────────────────────────────────────────────────────────────
//! Modelled on `surface.rs:240-242`. The load-bearing mutants:
//!
//!   * **ARM/CONSUME — drop the one-shot reset.** If `take_needs_recreate`
//!     stops clearing the flag (e.g. `fn take_needs_recreate(&mut self) -> bool
//!     { self.armed }` — peek-not-drain), the consume returns `true` twice and
//!     `consume_once_then_false` FAILS RED.
//!   * **ARM/CONSUME — always-true.** `fn take_needs_recreate(&mut self) ->
//!     bool { true }` recreates the layer EVERY frame (thrash, the perf E5/E1
//!     exist to avoid) — `idle_acquire_does_not_arm` FAILS RED (a non-nil
//!     present must NOT arm).
//!   * **ARM/CONSUME — always-false.** `fn take_needs_recreate(&mut self) ->
//!     bool { false }` NEVER recreates — after a display sleep the window stays
//!     permanently black (the AP#13 bug E5 fixes) — `consume_once_then_false`'s
//!     first-`true` assertion FAILS RED.
//!   * **LIFECYCLE — collapse a transition.** If `on_nil_drawable` is mutated to
//!     keep the state `Open` (no `Lost`), or `on_recreated` to stay `Lost`, or
//!     the `Recreated → Open` paint step is dropped, the
//!     `lifecycle_three_full_cycles` transition asserts FAIL RED. If the machine
//!     is made one-shot (recovers once then wedges in `Open`/`Recreated`), the
//!     ≥3-cycle loop FAILS RED on cycle 2.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! LIVE-MAC EXECUTION GATE (the on-screen behavior this seam CANNOT cover)
//! ───────────────────────────────────────────────────────────────────────────
//! This seam pins the *decision + lifecycle state*; it cannot prove the
//! *recovery actually paints on screen*. The E5 card MUST carry an
//! execution-time live-Mac verification gate (precedent: the phase5.0-a11y
//! live-VoiceOver probe — exit-code captured DIRECTLY, never through a
//! `tail`/pipe):
//!
//!   GATE E5-LIVE — On a real Mac with a Metal window open:
//!     1. Open an OpenApp window (Metal backend, `Backend::Auto` ⇒ Metal).
//!     2. Force `nextDrawable()` to return `nil`: put the display to sleep
//!        (`pmset displaysleepnow`) OR disconnect/sleep the external monitor the
//!        window lives on. (The lifecycle moves Open → Lost; the recreate-arm
//!        is set during the nil present.)
//!     3. Wake the display / reconnect the monitor. (The next acquire CONSUMES
//!        the arm once, recreates the layer: Lost → Recreated; the frame paints:
//!        Recreated → Open.)
//!     4. ASSERT (probe exit 0): the next frame paints a fresh, correct frame —
//!        the layer was recreated, no permanent black window, no crash, no
//!        per-frame recreate thrash; the prior frame's content being lost is
//!        acceptable per ARCH §7.7. Repeat the sleep/wake ≥3 times to prove the
//!        live machine recovers every cycle (mirrors `lifecycle_three_full_cycles`).
//!   The probe captures `$?` DIRECTLY (NOT via a pipe) and exits non-zero on a
//!   black/stale/crashed/thrashing post-wake frame.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! Registry: docs/build/phase7-MetalGPU/INDEX.md  (entry E5; card per the INDEX).
//! This is a GREEN coverage seam, NOT an intentional RED — it does not carry the
//! INTENTIONAL-RED banner and is exempt from the RED-registry, but it IS an E5
//! kind-3 coverage seam the INDEX's RED-test registry should reference alongside
//! its named LIVE-MAC EXECUTION GATE E5-LIVE (the stateless-predicate half is
//! `tests/p7_e5_metal_surface_lost_recreate_predicate_seam.rs`).
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the
//! consume-once / lifecycle-transition assertions to make a future
//! always-true/always-false/peek-not-drain/one-shot mutation survive. When the
//! production recreate-arm + lifecycle land (E5), keep this seam GREEN; if the
//! production behavior diverges from this contract, the divergence is a BUG in
//! production, not in this seam.
#![forbid(unsafe_code)]

// ===========================================================================
// Reference implementation 1 — the recreate ARM/CONSUME one-shot flag.
//
// Modelled EXACTLY on `RasterSurface::needs_full_clear` (the shipping
// arm/consume machinery at `crates/openapp-paint/src/skia/surface.rs`):
//   * armed by `arm_if_nil(drawable_was_nil: bool)` — set when a `nil`
//     drawable is observed during present (the `needs_full_clear = true`
//     analogue at surface.rs:78/:132). The nil condition is injected as a
//     PLAIN BOOL — no GPU, no CAMetalDrawable.
//   * consumed-once by `take_needs_recreate()` via the same
//     `std::mem::replace(&mut flag, false)` idiom as `take_needs_full_clear`
//     (surface.rs:150) — the next acquire recreates exactly once.
//   * peeked non-consuming by `needs_recreate()` — the `#[doc(hidden)]
//     __for_test`-style accessor exposing the REAL armed bool (the
//     `needs_full_clear()` peek analogue at surface.rs:158), so the witness
//     asserts the genuine STATE, not a return-value proxy.
//
// This is the algebraic contract the production
// `MetalSkiaPainter`'s recreate-arm (E5) MUST satisfy. It is metal-free on
// purpose — the planning seam asserts the arm/consume logic without pulling
// any Metal types into the dep graph (Phase-7 witnesses do not enable `metal`).
// ===========================================================================

/// One-shot "the Metal layer must be recreated before the next paint" flag.
///
/// Reference for the E5 production recreate-arm. The arm is set when a `nil`
/// drawable is observed during present (`drawable_was_nil == true`), consumed
/// exactly once at the next acquire, and re-armed only on the next nil — the
/// `take_needs_full_clear` consume-once contract.
struct RecreateArm {
    armed: bool,
}

impl RecreateArm {
    /// A freshly-opened layer needs no recreation.
    fn new() -> Self {
        Self { armed: false }
    }

    /// Observe the result of a `present`: arm the recreate flag iff the
    /// acquired drawable was `nil` (`drawable_was_nil == true`). A successful
    /// present (`false`) leaves the flag untouched — it must NOT clear a flag
    /// armed by a PRIOR nil that has not yet been consumed (set-on-nil only,
    /// the `needs_full_clear = true` shape at surface.rs:78/:132).
    fn arm_if_nil(&mut self, drawable_was_nil: bool) {
        if drawable_was_nil {
            self.armed = true;
        }
    }

    /// **The REAL observable (non-consuming peek).** The `#[doc(hidden)]
    /// __for_test` analogue — exposes the genuine armed `bool` so the witness
    /// asserts STATE, not a proxy (the `needs_full_clear()` peek at
    /// surface.rs:158). Production keeps this `pub(crate)` + a `#[doc(hidden)]`
    /// accessor exactly like `RasterSurface`.
    fn needs_recreate(&self) -> bool {
        self.armed
    }

    /// **Consume-once.** Return whether a recreate is pending AND atomically
    /// clear the flag — the `std::mem::replace(&mut flag, false)` idiom of
    /// `take_needs_full_clear` (surface.rs:150). One nil ⇒ one recreate; a
    /// second consume without an intervening nil returns `false`.
    fn take_needs_recreate(&mut self) -> bool {
        std::mem::replace(&mut self.armed, false)
    }
}

// ===========================================================================
// Reference implementation 2 — the OPEN→LOST→RECREATED→OPEN lifecycle.
//
// The AP#13 lifecycle state machine. The live display-sleep/monitor-disconnect
// recovery cannot be witnessed headless (it needs a live GPU + on-screen
// window — GATE E5-LIVE), but the STATE TRANSITIONS are pure logic and ARE
// unit-testable. Precedent: the platform-level
// `seam_lifecycle_monitor_swap_reinit.rs` (run_synthetic-driven) and the
// paint-level `__sa48_*_for_test` analogue that bypasses softbuffer.
// ===========================================================================

/// The recoverable-surface lifecycle. A `nil` drawable moves a live layer to
/// `Lost`; the recreate moves it to `Recreated`; the first successful paint
/// after recreation moves it back to `Open`. Reference for the E5 production
/// lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerState {
    /// The layer is live and presenting normally.
    Open,
    /// `nextDrawable()` returned `nil` — the layer is unusable and must be
    /// recreated before the next paint.
    Lost,
    /// The layer has been recreated (drop + rebuild the CAMetalLayer); the next
    /// frame may paint into a fresh drawable.
    Recreated,
}

/// Drives the E5 surface-lost lifecycle. Reference for the production state
/// machine the per-window Metal backend (E2) owns.
struct LayerLifecycle {
    state: LayerState,
}

impl LayerLifecycle {
    /// A newly-attached layer starts `Open`.
    fn new() -> Self {
        Self {
            state: LayerState::Open,
        }
    }

    /// **The REAL observable.** Read the current lifecycle state (the
    /// `#[doc(hidden)] __for_test`-style accessor). The witness asserts this
    /// genuine enum value, never a return-value/trace proxy.
    fn state(&self) -> LayerState {
        self.state
    }

    /// A `nil` drawable was observed during present: a live (`Open`) layer is
    /// now `Lost`. Idempotent if already `Lost`; a nil during `Recreated` (a
    /// re-loss before the recovery frame painted) also drops to `Lost`.
    fn on_nil_drawable(&mut self) {
        self.state = LayerState::Lost;
    }

    /// The layer was recreated. Only a `Lost` layer can transition to
    /// `Recreated` — recreating an `Open` layer would be a spurious recreate
    /// (the thrash mutation). Returns whether a recreate actually happened.
    fn on_recreated(&mut self) -> bool {
        if self.state == LayerState::Lost {
            self.state = LayerState::Recreated;
            true
        } else {
            false
        }
    }

    /// A frame painted successfully. A `Recreated` layer returns to `Open`
    /// (recovery complete); an already-`Open` layer stays `Open` (normal
    /// steady-state paint). Painting while `Lost` is a contract violation the
    /// caller must avoid (it must recreate first) — modelled as a no-op that
    /// leaves `Lost` so the next assertion catches the misuse.
    fn on_painted(&mut self) {
        match self.state {
            LayerState::Recreated => self.state = LayerState::Open,
            LayerState::Open => {}
            LayerState::Lost => {} // contract violation: must recreate first.
        }
    }
}

// ===========================================================================
// Seam test 1 — ARM/CONSUME one-shot (mirrors surface.rs:240-242 EXACTLY).
// ===========================================================================

/// **E5 kind-3 coverage seam (arm/consume one-shot).** Mirrors the
/// `take_needs_full_clear` consume-once assertions at `surface.rs:240-242`: a
/// nil-drawable present arms the recreate flag; the consume returns `true`
/// EXACTLY ONCE then `false`. The REAL observable is the armed bool read
/// through `needs_recreate()` (peek) + the `take_needs_recreate()` drain — NOT
/// a return-value proxy.
///
/// Mutation-resistance: a peek-not-drain `take` (drop the one-shot reset)
/// returns `true` twice and fails the second-`false` assert; an always-false
/// `take` fails the first-`true` assert (the AP#13 permanent-black bug).
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=RecreateArm arm-on-nil + take consume-once (mirrors take_needs_full_clear surface.rs:150/:240-242) — kills always-true/always-false/peek-not-drain mutants; live recovery is GATE E5-LIVE
#[test]
fn consume_once_then_false() {
    let mut arm = RecreateArm::new();
    // A fresh layer needs no recreation.
    assert!(
        !arm.needs_recreate(),
        "E5: a freshly-opened layer must NOT be armed for recreate"
    );

    // A `nil`-drawable present (the bool is the injected nil condition — no GPU)
    // arms the flag.
    arm.arm_if_nil(true);
    assert!(
        arm.needs_recreate(),
        "E5: a nil drawable during present must ARM the recreate flag \
         (the needs_full_clear=true analogue at surface.rs:78/:132)"
    );

    // Consume-once (the surface.rs:240-242 contract, byte-for-byte):
    assert!(
        arm.take_needs_recreate(),
        "E5: first take returns true — the next acquire recreates the layer"
    );
    assert!(
        !arm.needs_recreate(),
        "E5: flag cleared after take (one-shot reset, std::mem::replace idiom)"
    );
    assert!(
        !arm.take_needs_recreate(),
        "E5: second take returns false — one nil ⇒ exactly ONE recreate, never \
         a per-frame recreate thrash (the take_needs_full_clear consume-once)"
    );
}

/// **E5 kind-3 coverage seam (idle does not arm).** A successful present
/// (non-nil drawable) must NOT arm the recreate flag — otherwise the layer
/// would be recreated every single frame (the perf-killing thrash E5/E1 exist
/// to avoid). Kills the `arm_if_nil` always-arm mutation and the always-true
/// `take`.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=RecreateArm non-nil present leaves flag clear — kills always-arm / always-true-take thrash mutant
#[test]
fn idle_acquire_does_not_arm() {
    let mut arm = RecreateArm::new();
    // Many successful (non-nil) presents in a row.
    for _ in 0..8 {
        arm.arm_if_nil(false);
        assert!(
            !arm.needs_recreate(),
            "E5: a non-nil present must NEVER arm the recreate flag — recreating \
             the layer every frame is the thrash mutation E5 prevents"
        );
        assert!(
            !arm.take_needs_recreate(),
            "E5: with no nil observed, take must return false every frame"
        );
    }
}

/// **E5 kind-3 coverage seam (re-arm after consume).** After a nil ⇒ consume ⇒
/// recreate cycle, a SUBSEQUENT nil must re-arm (the recovery is not one-shot
/// for the lifetime of the layer — every display sleep re-arms). Pins that the
/// `std::mem::replace` reset leaves the flag re-armable, exactly like
/// `needs_full_clear` re-arming on a resize realloc (surface.rs:255 "resize
/// realloc must re-arm the flag").
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=RecreateArm re-arms on a later nil after a consume — kills a permanently-latched-clear mutant (one recovery for the layer's life)
#[test]
fn rearms_on_subsequent_nil() {
    let mut arm = RecreateArm::new();

    // First sleep/wake cycle.
    arm.arm_if_nil(true);
    assert!(arm.take_needs_recreate(), "first nil ⇒ first recreate");
    assert!(!arm.needs_recreate(), "consumed");

    // A later, second display sleep must re-arm.
    arm.arm_if_nil(true);
    assert!(
        arm.needs_recreate(),
        "E5: a SUBSEQUENT nil (a second display sleep) must re-arm — recovery is \
         per-event, not one-shot for the layer's lifetime"
    );
    assert!(arm.take_needs_recreate(), "second nil ⇒ second recreate");
    assert!(!arm.needs_recreate(), "consumed again");
}

// ===========================================================================
// Seam test 2 — OPEN→LOST→RECREATED→OPEN lifecycle over ≥3 full cycles.
// ===========================================================================

/// **E5 kind-3 coverage seam (lifecycle, ≥3 cycles).** Drives the AP#13
/// lifecycle Open → Lost → Recreated → Open over THREE full cycles, asserting
/// the genuine `LayerState` enum at every transition. The ≥3-cycle loop is the
/// load-bearing part: a one-shot machine that recovers once then wedges fails
/// on cycle 2; a collapsed transition (nil-keeps-Open, recreate-keeps-Lost, or
/// the paint step dropped) fails the corresponding per-step assert.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=LayerLifecycle Open→Lost→Recreated→Open over ≥3 cycles reading the real enum — kills collapsed-transition + one-shot-then-wedged mutants; live sleep/wake recovery is GATE E5-LIVE
#[test]
fn lifecycle_three_full_cycles() {
    let mut lc = LayerLifecycle::new();
    assert_eq!(
        lc.state(),
        LayerState::Open,
        "E5: a freshly-attached layer starts Open"
    );

    for cycle in 1..=3 {
        // Open → Lost: a nil drawable during present (display sleep / monitor
        // disconnect). The nil is the injected condition — no GPU.
        lc.on_nil_drawable();
        assert_eq!(
            lc.state(),
            LayerState::Lost,
            "E5 cycle {cycle}: a nil drawable must move the layer Open → Lost"
        );

        // Lost → Recreated: the next acquire consumes the recreate-arm and
        // rebuilds the CAMetalLayer.
        let recreated = lc.on_recreated();
        assert!(
            recreated,
            "E5 cycle {cycle}: a Lost layer must actually recreate (on_recreated \
             returns true) — an always-false here is the permanent-black bug"
        );
        assert_eq!(
            lc.state(),
            LayerState::Recreated,
            "E5 cycle {cycle}: after recreate the layer is Recreated, not still Lost"
        );

        // Recreated → Open: the first frame paints into the fresh drawable;
        // the prior frame's content is acceptably lost (ARCH §7.7).
        lc.on_painted();
        assert_eq!(
            lc.state(),
            LayerState::Open,
            "E5 cycle {cycle}: the recovery frame paints, returning the layer to \
             Open — recovery is COMPLETE, the machine is ready for the next loss \
             (a one-shot machine wedges here and fails the next cycle)"
        );
    }
}

/// **E5 kind-3 coverage seam (no spurious recreate of a live layer).** An
/// `Open` (live, presenting) layer must NOT recreate — `on_recreated` returns
/// `false` and leaves the state `Open`. Pins the thrash guard at the lifecycle
/// level (complement of `idle_acquire_does_not_arm` at the arm level): only a
/// genuinely Lost layer recreates. Kills a mutant that recreates unconditionally.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=LayerLifecycle on_recreated is a no-op (returns false) while Open — kills an unconditional-recreate thrash mutant
#[test]
fn open_layer_does_not_spuriously_recreate() {
    let mut lc = LayerLifecycle::new();
    assert_eq!(lc.state(), LayerState::Open);

    // Calling recreate on a live Open layer is a no-op (the layer is fine).
    let recreated = lc.on_recreated();
    assert!(
        !recreated,
        "E5: an Open (live) layer must NOT recreate — on_recreated returns false. \
         Recreating a live layer every frame is the thrash mutation."
    );
    assert_eq!(
        lc.state(),
        LayerState::Open,
        "E5: a spurious recreate attempt must leave the live layer Open"
    );

    // A normal steady-state paint keeps it Open.
    lc.on_painted();
    assert_eq!(
        lc.state(),
        LayerState::Open,
        "E5: a steady-state paint of an Open layer keeps it Open"
    );
}

/// **E5 kind-3 coverage seam (re-loss before the recovery frame).** If a second
/// `nil` arrives while the layer is `Recreated` but has not yet painted (a
/// monitor flapping fast), the layer drops back to `Lost` and must recreate
/// again before painting — it must NOT silently paint a stale `Recreated`
/// drawable. Pins the lifecycle handles a loss in the `Recreated` window.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=LayerLifecycle nil during Recreated → Lost again → recreate again → paint → Open — kills a mutant that loses the loss between recreate and the recovery paint
#[test]
fn reloss_before_recovery_frame_recreates_again() {
    let mut lc = LayerLifecycle::new();

    lc.on_nil_drawable();
    assert_eq!(lc.state(), LayerState::Lost);
    assert!(lc.on_recreated());
    assert_eq!(lc.state(), LayerState::Recreated);

    // A second loss BEFORE the recovery frame painted.
    lc.on_nil_drawable();
    assert_eq!(
        lc.state(),
        LayerState::Lost,
        "E5: a nil during the Recreated window must drop back to Lost — the \
         fresh drawable was itself lost before it could paint"
    );

    // It must recreate again, then paint, then be Open.
    assert!(
        lc.on_recreated(),
        "E5: the re-lost layer must recreate again"
    );
    lc.on_painted();
    assert_eq!(
        lc.state(),
        LayerState::Open,
        "E5: after the second recreate the recovery frame paints and the layer \
         is Open — the loss was not silently dropped"
    );
}
