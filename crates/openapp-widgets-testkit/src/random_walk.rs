//! **Seeded random-walk smoke driver with per-step invariants.**
//!
//! [`random_walk`] drives a mounted [`HeadlessHarness`] through `steps` pseudo-
//! random input gestures generated from a `seed` (a tiny in-crate xorshift PRNG,
//! no new dependency), checking a fixed set of [`Invariants`] after every step.
//! The [`WalkReport`] it returns carries the seed AND the exact step script, so
//! a failure replays deterministically with [`replay_steps`] against a fresh
//! mount.
//!
//! The invariants (per step):
//!
//! 1. **no panic** — each step + its checks run inside
//!    [`std::panic::catch_unwind`]; a panic is reported as the failing step
//!    rather than aborting the walk;
//! 2. **convergence** — [`HeadlessHarness::tick_until_idle`] settles the
//!    reactive cascade the step left behind (a widget that repaints every frame
//!    never idles and fails here with its id, via the `tick_until_idle` panic);
//! 3. **bounds sane** — every `bounds_snapshot` rect is finite and within the
//!    live window inflated by [`Invariants::bounds_tolerance`] (slack for
//!    legitimately-off-viewport scroll content);
//! 4. **AX applies** — the runtime's `publish_full_ax_tree` applies to a live
//!    [`ConsumerHarness`] (the AccessKit
//!    consumer that reproduces the VoiceOver process crash as a catchable
//!    failure);
//! 5. **repaint confinement** (opt-out via
//!    [`Invariants::repaint_confinement`]) — the step is wrapped in
//!    [`HeadlessHarness::assert_repaint_confined`].
//!
//! The walk forces the OS reduce-motion preference ON at the start (so a timed
//! animation cannot keep `tick_until_idle` from converging — the convergence
//! invariant pins the *reactive* cascade, not animation playback); the
//! `ReduceMotion` step kind still flips it during the walk.

use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_geo::{Point, Size};
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;

use crate::consumer_apply::ConsumerHarness;

// ─── Public step / invariant / report surface ──────────────────────────────

/// One generated / replayable input step.
#[derive(Clone, Debug)]
pub enum Step {
    /// A single left click at logical `(x, y)`.
    Click { x: f32, y: f32 },
    /// A left-button drag from `(fx, fy)` to `(tx, ty)`.
    Drag { fx: f32, fy: f32, tx: f32, ty: f32 },
    /// One wheel/trackpad scroll step at `(x, y)` with logical delta.
    Scroll { x: f32, y: f32, dx: f32, dy: f32 },
    /// Type a short ASCII string (one keystroke per char).
    Type(String),
    /// Press one navigation/whitespace key.
    Press(PressKey),
    /// A Cmd-chord over a single character (`a`/`c`/`v`/`z`).
    Chord(char),
    /// An input-method composition update.
    Compose(String),
    /// An input-method commit.
    Commit(String),
    /// Resize the window to `(w, h)` logical points.
    Resize { w: f32, h: f32 },
    /// Flip the system theme (`true` = dark, `false` = light).
    ThemeDark(bool),
    /// Flip the OS reduce-motion preference.
    ReduceMotion(bool),
}

impl Step {
    /// Whether this step is a plain (non-drag) left click. (The planted-
    /// invariant witness counts these to locate the "Nth click" step the walk
    /// caught.)
    pub fn is_click(&self) -> bool {
        matches!(self, Step::Click { .. })
    }
}

/// The navigation/whitespace keys the walk presses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressKey {
    /// Tab.
    Tab,
    /// Enter.
    Enter,
    /// Escape.
    Escape,
    /// Backspace.
    Backspace,
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
}

impl PressKey {
    fn to_key(self) -> Key {
        match self {
            PressKey::Tab => Key::Tab,
            PressKey::Enter => Key::Enter,
            PressKey::Escape => Key::Escape,
            PressKey::Backspace => Key::Backspace,
            PressKey::ArrowLeft => Key::ArrowLeft,
            PressKey::ArrowRight => Key::ArrowRight,
            PressKey::ArrowUp => Key::ArrowUp,
            PressKey::ArrowDown => Key::ArrowDown,
        }
    }

    const ALL: [PressKey; 8] = [
        PressKey::Tab,
        PressKey::Enter,
        PressKey::Escape,
        PressKey::Backspace,
        PressKey::ArrowLeft,
        PressKey::ArrowRight,
        PressKey::ArrowUp,
        PressKey::ArrowDown,
    ];
}

/// Which per-step invariants the walk enforces.
#[derive(Clone, Copy, Debug)]
pub struct Invariants {
    /// Wrap each step in [`HeadlessHarness::assert_repaint_confined`].
    pub repaint_confined: bool,
    /// Slack (logical px) the widget-bounds-within-window check allows for
    /// legitimately-off-viewport scroll content.
    pub bounds_tolerance: f32,
}

impl Invariants {
    /// Every invariant on, repaint confinement strict.
    pub fn all() -> Self {
        Self {
            repaint_confined: true,
            bounds_tolerance: 1.0,
        }
    }

    /// Set repaint-confinement enforcement (opt-out for walks that legitimately
    /// repaint widely — resize / theme flips / popups).
    pub fn repaint_confinement(mut self, on: bool) -> Self {
        self.repaint_confined = on;
        self
    }

    /// Set the bounds-within-window slack (logical px).
    pub fn bounds_tolerance(mut self, tol: f32) -> Self {
        self.bounds_tolerance = tol;
        self
    }
}

impl Default for Invariants {
    fn default() -> Self {
        Self::all()
    }
}

/// The record a walk (or replay) produces: the seed, the exact step script, and
/// the first invariant violation (if any).
#[derive(Clone, Debug)]
pub struct WalkReport {
    /// The seed the script was generated from (`0` for a bare
    /// [`replay_steps`]).
    pub seed: u64,
    /// The exact step script (the FULL generated script, even past a failure —
    /// so a failing report replays to the same step).
    pub steps: Vec<Step>,
    /// The index into [`Self::steps`] of the step whose invariant check failed,
    /// if any.
    pub failed_step: Option<usize>,
    /// A human-readable description of the failure, if any.
    pub failure: Option<String>,
}

impl WalkReport {
    /// Whether the walk completed with no invariant violation.
    pub fn passed(&self) -> bool {
        self.failed_step.is_none()
    }
}

// ─── PRNG (xorshift64*, no new dependency) ──────────────────────────────────

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // A zero state is a fixed point of xorshift; force it non-zero.
        Rng(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A value in `0..n` (`n` must be non-zero).
    fn below(&mut self, n: u32) -> u32 {
        (self.next_u64() % n as u64) as u32
    }

    /// A value in `[lo, hi)`.
    fn f32_in(&mut self, lo: f32, hi: f32) -> f32 {
        let t = (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64);
        lo + (hi - lo) * t as f32
    }
}

// ─── Script generation ──────────────────────────────────────────────────────

// Weighted step-kind table (cumulative). Clicks dominate so a walk exercises
// hit-testing heavily; the rarer kinds (compose/commit/resize/env flips) still
// appear.
const W_CLICK: u32 = 26;
const W_DRAG: u32 = 10;
const W_SCROLL: u32 = 10;
const W_TYPE: u32 = 16;
const W_PRESS: u32 = 16;
const W_CHORD: u32 = 6;
const W_COMPOSE: u32 = 4;
const W_COMMIT: u32 = 4;
const W_RESIZE: u32 = 4;
const W_THEME: u32 = 4;
const W_MOTION: u32 = 4;
const W_TOTAL: u32 = W_CLICK
    + W_DRAG
    + W_SCROLL
    + W_TYPE
    + W_PRESS
    + W_CHORD
    + W_COMPOSE
    + W_COMMIT
    + W_RESIZE
    + W_THEME
    + W_MOTION;

const CHORD_CHARS: [char; 4] = ['a', 'c', 'v', 'z'];

/// A printable-ASCII character in the `' '..='~'` band.
fn ascii_char(rng: &mut Rng) -> char {
    let c = 0x20 + rng.below(0x5F) as u8; // 0x20..=0x7E
    c as char
}

fn ascii_string(rng: &mut Rng, max_len: u32) -> String {
    let len = 1 + rng.below(max_len);
    (0..len).map(|_| ascii_char(rng)).collect()
}

/// Generate one step against a window of `win` logical points.
fn gen_step(rng: &mut Rng, win: Size) -> Step {
    // Coordinates stay within the window so a click lands on whatever widget
    // sits under it (uniform over the whole surface, edges included).
    let px = |rng: &mut Rng| rng.f32_in(0.0, win.width);
    let py = |rng: &mut Rng| rng.f32_in(0.0, win.height);

    let mut pick = rng.below(W_TOTAL);
    let mut take = |w: u32| {
        if pick < w {
            true
        } else {
            pick -= w;
            false
        }
    };

    if take(W_CLICK) {
        Step::Click {
            x: px(rng),
            y: py(rng),
        }
    } else if take(W_DRAG) {
        Step::Drag {
            fx: px(rng),
            fy: py(rng),
            tx: px(rng),
            ty: py(rng),
        }
    } else if take(W_SCROLL) {
        Step::Scroll {
            x: px(rng),
            y: py(rng),
            dx: rng.f32_in(-40.0, 40.0),
            dy: rng.f32_in(-40.0, 40.0),
        }
    } else if take(W_TYPE) {
        Step::Type(ascii_string(rng, 3))
    } else if take(W_PRESS) {
        Step::Press(PressKey::ALL[rng.below(PressKey::ALL.len() as u32) as usize])
    } else if take(W_CHORD) {
        Step::Chord(CHORD_CHARS[rng.below(CHORD_CHARS.len() as u32) as usize])
    } else if take(W_COMPOSE) {
        Step::Compose(ascii_string(rng, 3))
    } else if take(W_COMMIT) {
        Step::Commit(ascii_string(rng, 3))
    } else if take(W_RESIZE) {
        // ±20% of the INITIAL window, so the window oscillates around its start
        // instead of shrinking / growing without bound across a long walk.
        Step::Resize {
            w: (win.width * rng.f32_in(0.8, 1.2)).max(32.0),
            h: (win.height * rng.f32_in(0.8, 1.2)).max(32.0),
        }
    } else if take(W_THEME) {
        Step::ThemeDark(rng.below(2) == 1)
    } else {
        Step::ReduceMotion(rng.below(2) == 1)
    }
}

fn generate(seed: u64, steps: u32, win: Size) -> Vec<Step> {
    let mut rng = Rng::new(seed);
    (0..steps).map(|_| gen_step(&mut rng, win)).collect()
}

// ─── Step execution ─────────────────────────────────────────────────────────

fn apply_step(h: &mut HeadlessHarness<WidgetApp>, step: &Step) {
    match step {
        Step::Click { x, y } => {
            let _ = h.click_at(Point::new(*x, *y));
        }
        Step::Drag { fx, fy, tx, ty } => {
            let _ = h.drag(Point::new(*fx, *fy), Point::new(*tx, *ty), 3);
        }
        Step::Scroll { x, y, dx, dy } => {
            let _ = h.scroll_at(Point::new(*x, *y), *dx, *dy);
        }
        Step::Type(s) => h.type_str(s),
        Step::Press(k) => {
            let _ = h.press_key(k.to_key());
        }
        Step::Chord(c) => {
            let _ = h.chord(Modifiers::CMD, Key::Character(c.to_string()));
        }
        Step::Compose(s) => {
            let _ = h.compose(s, None);
        }
        Step::Commit(s) => {
            let _ = h.commit(s);
        }
        Step::Resize { w, h: hh } => h.resize(Size {
            width: *w,
            height: *hh,
        }),
        Step::ThemeDark(dark) => {
            let theme = if *dark {
                openapp_style::Theme::dark()
            } else {
                openapp_style::Theme::light()
            };
            h.env().set_system_theme(theme);
        }
        Step::ReduceMotion(reduce) => {
            h.env().set_reduce_motion(*reduce);
        }
    }
}

fn exec_step(h: &mut HeadlessHarness<WidgetApp>, step: &Step, inv: Invariants) {
    if inv.repaint_confined {
        h.assert_repaint_confined(|h| apply_step(h, step));
    } else {
        apply_step(h, step);
    }
}

// ─── Invariant checks ───────────────────────────────────────────────────────

fn check_invariants(
    h: &mut HeadlessHarness<WidgetApp>,
    consumer: &mut ConsumerHarness,
    inv: Invariants,
) -> Result<(), String> {
    // (2) convergence — settle the reactive cascade the step left behind.
    // `tick_until_idle` PANICS on a widget that never idles; that panic is
    // caught by the walk's per-step `catch_unwind` and reported as this step.
    let _ = h.tick_until_idle();

    // (3) bounds — every laid-out widget rect finite and within the live window
    // (inflated by the scroll-content tolerance).
    let win = h.size();
    let tol = inv.bounds_tolerance;
    for (id, r) in h.annotations().bounds {
        let finite = r.origin.x.is_finite()
            && r.origin.y.is_finite()
            && r.size.width.is_finite()
            && r.size.height.is_finite();
        if !finite {
            return Err(format!("widget {id:?} reports a NON-FINITE bound {r:?}"));
        }
        if r.origin.x < -tol
            || r.origin.y < -tol
            || r.origin.x + r.size.width > win.width + tol
            || r.origin.y + r.size.height > win.height + tol
        {
            return Err(format!(
                "widget {id:?} bound {r:?} lies outside the {win:?} window \
                 (tolerance {tol})"
            ));
        }
    }

    // (4) AX — the published full tree applies to the live AccessKit consumer.
    let update = crate::main_runtime(h)
        .publish_full_ax_tree()
        .into_accesskit();
    if let Err(e) = consumer.apply(update) {
        return Err(format!(
            "published AX tree did not apply to the consumer: {e}"
        ));
    }

    Ok(())
}

// ─── Driver ─────────────────────────────────────────────────────────────────

fn run_script(
    h: &mut HeadlessHarness<WidgetApp>,
    seed: u64,
    steps: Vec<Step>,
    inv: Invariants,
) -> WalkReport {
    // Suppress timed animations for the whole walk so the convergence invariant
    // measures the reactive cascade, not animation playback. (`ReduceMotion`
    // steps may flip it during the walk; a subsequent step that starts an
    // animation would then be the one that fails convergence — a real finding,
    // reported with its step index.)
    h.env().set_reduce_motion(true);
    let _ = h.tick_until_idle();

    // Seed the AX consumer from the initial full tree; each step then APPLIES
    // the newly-published full tree through it.
    let mut consumer = ConsumerHarness::seed(
        crate::main_runtime(h)
            .publish_full_ax_tree()
            .into_accesskit(),
    );

    let mut report = WalkReport {
        seed,
        steps,
        failed_step: None,
        failure: None,
    };

    for i in 0..report.steps.len() {
        let step = report.steps[i].clone();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            exec_step(h, &step, inv);
            check_invariants(h, &mut consumer, inv)
        }));
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(msg)) => {
                report.failed_step = Some(i);
                report.failure = Some(msg);
                break;
            }
            Err(panic) => {
                let msg = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("<non-string panic payload>")
                    .to_string();
                report.failed_step = Some(i);
                report.failure = Some(format!("panicked: {msg}"));
                break;
            }
        }
    }

    report
}

/// **Drive a seeded random walk over `h`, checking `inv` every step.**
///
/// Generates `steps` pseudo-random gestures from `seed` against `h`'s window,
/// executes each, and checks the [`Invariants`] after it. Returns a
/// [`WalkReport`] carrying the seed and the exact script; on the first invariant
/// violation [`WalkReport::failed_step`] names the step and
/// [`WalkReport::failure`] describes it. Replay the report's
/// [`steps`](WalkReport::steps) with [`replay_steps`] to reproduce.
pub fn random_walk(
    h: &mut HeadlessHarness<WidgetApp>,
    seed: u64,
    steps: u32,
    inv: Invariants,
) -> WalkReport {
    let script = generate(seed, steps, h.size());
    run_script(h, seed, script, inv)
}

/// **Replay a recorded step script over `h`, checking `inv` every
/// step.**
///
/// The deterministic-reproduction half of [`random_walk`]: feeds `steps` to the
/// SAME executor + invariant checks (no PRNG), so a [`WalkReport`] from a failed
/// walk replays to the same [`WalkReport::failed_step`] against a fresh mount.
pub fn replay_steps(
    h: &mut HeadlessHarness<WidgetApp>,
    steps: &[Step],
    inv: Invariants,
) -> WalkReport {
    run_script(h, 0, steps.to_vec(), inv)
}
