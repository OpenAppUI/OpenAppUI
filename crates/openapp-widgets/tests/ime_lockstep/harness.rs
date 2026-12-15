//! **Sequential lockstep differential** — the shared visual oracle for the
//! IME trace-replay witness (`pixel_ime_trace_replay.rs`) and the
//! framedump-lockstep fuzz (`fuzz_ime_framedump_lockstep.rs`).
//!
//! # The oracle
//!
//! One IME event stream is driven through TWO passes, each in a fresh
//! [`HeadlessHarness`], with per-step framebuffers recorded:
//!
//! * the **MAIN pass** receives every event (preedits, commits, cancels,
//!   `ImeDisabled`);
//! * the **REFERENCE pass** receives ONLY the `ImeCommit`s — at every step
//!   index it is the ground-truth picture of "the same field with the same
//!   committed text and no composition in flight". It still TICKS at the
//!   steps whose events it skips, so frame/caret phase stays comparable
//!   step-for-step.
//!
//! The passes are SEQUENTIAL — never two live apps — because focus, the
//! platform IME facade, and the text-model registries are process-global
//! singletons: two concurrently-mounted `WidgetApp`s cross-talk (empirically:
//! the second window's field renders nothing while its model updates). The
//! same constraint shapes every existing golden (`render_frame` builds a
//! fresh harness per frame); this module just extends it to whole streams.
//!
//! Two invariants follow, and together they pin the visual half of the IME
//! pipeline with ZERO golden files — which is what lets arbitrary future
//! user-captured traces drop in as fixtures without blessing new scenes:
//!
//! * **While composing** (machine `Composing`, plaintext field): the MAIN
//!   frame MUST DIFFER from the reference frame at the same step inside the
//!   field band — preedit glyphs + composition underline are visible ink.
//!   Re-REDs on the campaign's headline P1 (invisible preedit).
//! * **At quiescence** (machine `Idle` after a commit / cancel / disable):
//!   the frames MUST BE IDENTICAL and both models MUST equal the
//!   concatenated commits — any stale preedit glyph, leaked underline
//!   fragment, missed repaint, or caret desync is a pixel diff here.
//!
//! For a **password** field the while-composing arm inverts: marked text is
//! suppressed, so the frames must stay identical even mid-composition (the
//! secure-field IME hardening, asserted at the framebuffer).
//!
//! Band-aid-immune: assertions read raw framebuffers and the production
//! `ImeStateMachine` state — never paint-call proxies or source strings.
//!
//! A failing step writes both passes' frames under the one dump policy,
//! `OPENAPP_DUMP_DIR/ime-lockstep/` (LOOK-able; U5-15 S1 — was the opt-in
//! `OPENAPP_IME_PIXEL_DUMP_DIR` per-step hatch).

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_field, TextFieldHandle};

// ── on_main singleton-worker serializer (verbatim house idiom) ─────────────

pub use openapp_widgets_testkit::on_main;

// ── tunables (mirror pixel_ime_preedit_underline.rs) ────────────────────────

/// Harness window. Small keeps per-step framebuffer reads cheap for the fuzz.
pub const WIN: Size = Size {
    width: 320.0,
    height: 96.0,
};

/// Per-channel delta above which a pixel counts as "changed" (AA noise floor).
const DELTA: i32 = 40;

/// Minimum changed-pixel count a visible preedit (glyphs + underline) must
/// produce vs the committed-only reference. Real ink is hundreds of pixels;
/// AA drift is ~0.
const INK_MIN: u32 = 25;

/// Maximum changed-pixel count tolerated where frames must MATCH (quiescence,
/// or a password field mid-composition). Matched builds + matched tick counts
/// render deterministically; anything above this is real leaked ink.
const NOISE_MAX: u32 = 0;

/// Ticks after every step, in BOTH passes (event or not) — keeps phase
/// comparable step-for-step.
const TICKS_PER_STEP: u64 = 2;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

// ── per-pass driver ──────────────────────────────────────────────────────────

struct Side {
    h: HeadlessHarness<WidgetApp>,
    handle: TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
}

fn build_side(password: bool) -> Side {
    // The with_capacity + leaked-handle idiom quarantines the String
    // reference-model's documented pointer-keyed composition sidecar from
    // allocator reuse across cases on the shared worker thread (see
    // fuzz_ime_e2e_pipeline_invariants.rs for the full rationale).
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        String::with_capacity(2048),
    )))
    .password(password);
    let handle = builder.handle();
    std::mem::forget(handle.clone());
    let field = builder.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(field));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    Side { h, handle }
}

fn field_rect(side: &Side) -> Rect {
    let id: WidgetId = side.handle.widget_id().expect("field minted a WidgetId");
    side.h.widget_bounds(id).expect("field laid out")
}

/// Write a failing step's two frames (MAIN, REFERENCE) under the one dump
/// policy and name them for the assertion message. Called only from failing
/// assertion messages, so a passing run writes nothing.
fn dump_pair(ctx: &str, main: &StepFrame, reference: &StepFrame) -> String {
    let dir = openapp_platform::headless::dump_dir("ime-lockstep");
    let slug: String = ctx
        .chars()
        .take(60)
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let mut written = Vec::new();
    for (pass, step) in [("main", main), ("reference", reference)] {
        let path = dir.join(format!("{slug}_{pass}.png"));
        if openapp_paint::test_support::golden::write_png(
            &path,
            WIN.width as u32,
            WIN.height as u32,
            &step.frame,
        )
        .is_ok()
        {
            written.push(path.display().to_string());
        }
    }
    format!("frames: {written:?}")
}

/// One recorded step of a pass.
struct StepFrame {
    frame: Vec<u8>,
    /// Model text after the step (both passes record it).
    model: String,
    /// MAIN pass only: was the machine `Composing` after this step?
    composing: bool,
}

/// Drive one pass. `full` selects the MAIN pass (all events) vs the
/// REFERENCE pass (`ImeCommit`s only — but ticking at every step).
fn run_pass(events: &[UiEvent], password: bool, full: bool) -> (Vec<StepFrame>, Rect) {
    let mut side = build_side(password);
    let rect = field_rect(&side);
    {
        let __w606_input_0 = &mut side;
        let __w606_input_1 = rect;
        let side: &mut Side = __w606_input_0;
        let rect: Rect = __w606_input_1;

        let c = openapp_geo::space::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let _ = side.h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: c,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = side.h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: c,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        side.h.tick();
    };
    let mut steps = Vec::with_capacity(events.len());
    for ev in events {
        if full || matches!(ev, UiEvent::ImeCommit { .. }) {
            let _ = side.h.dispatch_event(ev);
        }
        {
            let __w606_frame_count: u64 = TICKS_PER_STEP;
            let _ = side.h.now();
            for _ in 0..__w606_frame_count {
                let _ = side.h.tick();
            }
        };
        let composing = full
            && matches!(
                side.h.app().runtime(WindowId::MAIN).unwrap().ime_state(),
                ImeState::Composing { .. }
            );
        steps.push(StepFrame {
            frame: side.h.framebuffer_rgba(),
            model: side.handle.text().with(str::to_owned),
            composing,
        });
    }
    (steps, rect)
}

/// Count pixels inside `band` whose max per-channel delta exceeds [`DELTA`],
/// plus the bounding box of the changed region (`(x0, y0, x1, y1)`, exclusive
/// max) — the box localizes a failure (a caret-wide strip vs a text-band
/// smear) without needing the PNGs.
fn changed_in_band(
    a: &[u8],
    b: &[u8],
    width: u32,
    band: Rect,
) -> (u32, Option<(u32, u32, u32, u32)>) {
    assert_eq!(a.len(), b.len(), "framebuffer sizes must match");
    let row = width as usize * 4;
    let x0 = band.origin.x.max(0.0) as usize;
    let x1 = (band.origin.x + band.size.width) as usize;
    let y0 = band.origin.y.max(0.0) as usize;
    let y1 = (band.origin.y + band.size.height) as usize;
    let mut n = 0u32;
    let mut bb: Option<(u32, u32, u32, u32)> = None;
    for y in y0..y1.min(a.len() / row) {
        for x in x0..x1.min(row / 4) {
            let o = y * row + x * 4;
            let d = (0..3)
                .map(|c| (a[o + c] as i32 - b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > DELTA {
                n += 1;
                let (px, py) = (x as u32, y as u32);
                bb = Some(match bb {
                    None => (px, py, px + 1, py + 1),
                    Some((a0, b0, a1, b1)) => {
                        (a0.min(px), b0.min(py), a1.max(px + 1), b1.max(py + 1))
                    }
                });
            }
        }
    }
    (n, bb)
}

// ── the oracle ───────────────────────────────────────────────────────────────

/// Is `ev` a composition-terminal event (commit / OS teardown / the
/// empty-preedit cancel shape)? Quiescence is asserted after these.
fn is_terminal(ev: &UiEvent) -> bool {
    match ev {
        UiEvent::ImeCommit { .. } | UiEvent::ImeDisabled => true,
        UiEvent::ImeComposition { preedit, .. } => preedit.is_empty(),
        _ => false,
    }
}

/// Drive `events` through both passes and assert the full oracle. Appends an
/// `ImeDisabled` settle when the stream ends mid-composition (a capture that
/// quit mid-session still ends at an asserted quiescent point).
///
/// Call from inside [`on_main`].
pub fn assert_lockstep_oracle(label: &str, events: &[UiEvent], password: bool) {
    openapp_widget::animation::set_reduce_motion_for_test(true);
    install_defaults();

    let label = format!("{label}/{}", if password { "password" } else { "plain" });

    // Settle: both passes run the identical (possibly extended) step list.
    let mut evs: Vec<UiEvent> = events.to_vec();
    evs.push(UiEvent::ImeDisabled);

    let (main_steps, rect_main) = run_pass(&evs, password, true);
    let (ref_steps, rect_ref) = run_pass(&evs, password, false);
    assert_eq!(
        rect_main, rect_ref,
        "[{label}] matched builds must lay out identically"
    );

    let mut committed = String::new();
    for (i, ev) in evs.iter().enumerate() {
        if let UiEvent::ImeCommit { text } = ev {
            committed.push_str(text);
        }
        let m = &main_steps[i];
        let r = &ref_steps[i];
        let ctx = format!("{label} step {i} ({ev:?})");

        if password {
            // Secure-field contract (the 02a951a22 hardening): the runtime
            // DISABLES the IME for a focused password field, so every IME
            // event — preedit AND commit — must leave NO trace: the model
            // stays empty on both passes and the window never differs from
            // the (equally IME-deaf) reference. Any divergence is a leak.
            assert_eq!(
                m.model, "",
                "[{ctx}] password field accepted IME input into the model (secure fields \
                 must drop IME events entirely)"
            );
            let full_win = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: WIN,
            };
            let (changed, bbox) = changed_in_band(&m.frame, &r.frame, WIN.width as u32, full_win);
            // NOISE_MAX is a tunable tolerance knob currently 0, which trips the lint.
            #[allow(clippy::absurd_extreme_comparisons)]
            let within_noise = changed <= NOISE_MAX;
            assert!(
                within_noise,
                "[{ctx}] password field leaked composition ink: {changed} changed pixels \
                 at {bbox:?} (secure fields must not render marked text or committed IME \
                 input); {}",
                dump_pair(&ctx, m, r)
            );
            continue;
        }

        if m.composing {
            let (changed, bbox) = changed_in_band(&m.frame, &r.frame, WIN.width as u32, rect_main);
            assert!(
                changed >= INK_MIN,
                "[{ctx}] preedit is INVISIBLE: only {changed} changed pixels at {bbox:?} vs \
                 the committed-only reference (expected >= {INK_MIN} — preedit glyphs + \
                 underline); {}",
                dump_pair(&ctx, m, r)
            );
        } else if is_terminal(ev) {
            // Quiescence: models equal the concatenated commits; windows
            // pixel-identical.
            assert_eq!(
                m.model, committed,
                "[{ctx}] MAIN model must equal the concatenated commits"
            );
            assert_eq!(
                r.model, committed,
                "[{ctx}] REFERENCE model must equal the concatenated commits"
            );
            let full_win = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: WIN,
            };
            let (changed, bbox) = changed_in_band(&m.frame, &r.frame, WIN.width as u32, full_win);
            // NOISE_MAX is a tunable tolerance knob currently 0, which trips the lint.
            #[allow(clippy::absurd_extreme_comparisons)]
            let within_noise = changed <= NOISE_MAX;
            assert!(
                within_noise,
                "[{ctx}] stale composition ink at quiescence: {changed} pixels differ from \
                 the committed-only reference at {bbox:?} (leaked preedit/underline or missed \
                 repaint; {})",
                dump_pair(&ctx, m, r)
            );
        }
    }
}
