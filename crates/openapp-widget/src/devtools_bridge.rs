//! The DevTools **inspection bridge**.
//!
//! A DevTools pane is a widget living inside the SAME process as the inspected
//! window, but it holds no `&mut App`, so it cannot call the harness's `App`
//! inspection hooks (`set_headless_system_theme`, `take_frame_report`,
//! `ax_perform`, …). This module is the seam that lets DevTools drive the LIVE
//! inspected window and read back per-frame snapshots WITHOUT a feedback
//! loop: a DevTools pane pushes [`InspectRequest`]s onto a per-thread
//! queue and reads published snapshot cells; [`crate::WidgetApp`] drains the
//! queue at the TOP of each per-frame tick (before the inspected window's
//! [`Runtime::tick`](crate::Runtime)) and fills the snapshot cells at the END
//! of the frame (after paint), through the SAME runtime internals the harness
//! hooks use.
//!
//! # No feedback loop
//!
//! The bridge is plain thread-local cells — the same pattern the overlay
//! toggles (`set_layout_bounds_overlay_enabled` + `bump_devtools_overlay_epoch`)
//! already use. There are NO signals and NO subscriptions to inspected-window
//! state: a pane cannot subscribe to a signal it inspects (that would make the
//! inspector part of the inspected reactive graph). Snapshots are `Clone`
//! values handed out by copy; a reader never holds a reference into runtime
//! state.
//!
//! # Idle cost
//!
//! With no demand enabled the per-frame cost is one `Cell`/`HashSet` membership
//! check per publish kind plus an empty-`Vec` check for the request queue.
//! Every runtime touch is gated `#[cfg(feature = "devtools-bridge")]` (this
//! whole module is), so a release build without DevTools compiles none of it
//! and is byte-identical.
//!
//! # Feature gate
//!
//! Behind the `devtools-bridge` feature, which `openapp-devtools/widget-body`
//! turns on. The release build without DevTools never enables it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use openapp_geo::WidgetId;
use openapp_platform::input_trace::InputTrace;
use openapp_platform::{AxGesture, AxHit, AxTarget, FrameReport, NextWake, WindowId};
use openapp_style::{AccessibilityPreferences, Theme};

/// The ring depth [`frame_records`] retains — the last 120 inspected frames.
const FRAME_RING_CAP: usize = 120;

/// A request a DevTools pane makes of the LIVE inspected window, applied by
/// [`crate::WidgetApp`] at the top of the next per-frame tick through the SAME
/// runtime internals the harness `App` hooks drive. `window` fields name the
/// inspected window (`WindowId::MAIN` by default); a request must never target
/// the DevTools window itself (guarded in the apply path).
///
/// Beside the inspection requests, `Fault { .. }` arms fault injection and
/// `Record` / `Replay` capture and replay input traces.
#[derive(Clone, Debug)]
pub enum InspectRequest {
    /// Override (`Some`) the inspected windows' theme, or give back (`None`)
    /// each window's recorded theme intent (a window that followed the
    /// system follows it again) — "no override" is a value of
    /// its own, not a constant theme. `Some` drives the same `subscribe_theme`
    /// cascade `App::set_headless_system_theme` drives. Boxed: a `Theme` is
    /// hundreds of bytes and every other request is a few words, so the queue
    /// does not pay the theme's size per entry.
    SystemTheme(Option<Box<Theme>>),
    /// Override (`Some`) the process-global accessibility preferences, or
    /// clear the override (`None`) — the system's backend is never replaced,
    /// so clearing gives back what the user's system says
    /// (`openapp_style::__set_preferences_override`). The animation
    /// `reduce_motion` gate + the theme cascade's accessibility ingestion
    /// observe the flip within one frame.
    AccessibilityPrefs(Option<AccessibilityPreferences>),
    /// Flip `window`'s independent power-pause axis (freezes / resumes its
    /// animation + interval clocks) — `Runtime::set_power_paused`.
    PowerPaused {
        /// The inspected window.
        window: WindowId,
        /// `true` pauses (freezes animations + intervals), `false` resumes.
        paused: bool,
    },
    /// Flip `window`'s occlusion axis — `Runtime::set_occluded`, the exact
    /// production seam `WindowEvent::Occluded(bool)` reaches.
    Occluded {
        /// The inspected window.
        window: WindowId,
        /// `true` occludes (freezes animations), `false` reveals.
        occluded: bool,
    },
    /// Drive `window` through the SAME window-focus path
    /// [`crate::WidgetApp`] runs on `WindowEvent::Focused(bool)`: a
    /// `UiEvent::FocusGained` / `UiEvent::FocusLost` dispatched to the
    /// runtime (which re-solidifies / suspends the caret blink + focus ring).
    WindowFocused {
        /// The inspected window.
        window: WindowId,
        /// `true` dispatches `FocusGained`, `false` `FocusLost`.
        focused: bool,
    },
    /// Override (`Some`) `window`'s device scale, or clear the override
    /// (`None`) and give the window's own scale back — a layer over the
    /// window's provider or harness pin, never a replacement.
    ScaleOverride {
        /// The inspected window.
        window: WindowId,
        /// `Some(scale)` pins; `None` releases the pin (back to the provider).
        scale: Option<f32>,
    },
    /// Enqueue an inbound AccessKit action on `window`'s action router — the
    /// SAME inbound path a real VoiceOver / Voice Control gesture takes
    /// (`Runtime::ax_enqueue_action`). Routed on the next tick's step-1a drain.
    AxPerform {
        /// The inspected window.
        window: WindowId,
        /// Which published node the action targets.
        target: AxTarget,
        /// The action to route (Press / Focus / SetValue).
        action: AxGesture,
    },
    /// Turn the per-frame report demand on `window` on/off. While on, each
    /// inspected frame publishes a [`FrameRecord`] into the ring
    /// [`frame_records`] reads; the runtime frame probe is installed / removed
    /// to match.
    FrameReports {
        /// The inspected window.
        window: WindowId,
        /// `true` installs the probe + starts publishing; `false` stops.
        enabled: bool,
    },
    /// Request live owner/dependency metadata only while the Signal Graph is visible.
    SignalOwners {
        /// Explicit inspected window.
        window: WindowId,
        /// Start or release this pane's owner publication demand.
        enabled: bool,
    },
    /// Turn the published-AX-tree snapshot demand on `window` on/off. While on,
    /// each frame refreshes [`ax_snapshot`].
    AxSnapshot {
        /// The inspected window.
        window: WindowId,
        /// `true` starts refreshing the snapshot; `false` stops.
        enabled: bool,
    },
    /// Turn the tab-order / focused-widget snapshot demand on `window` on/off.
    /// While on, each frame refreshes [`tab_order`] + [`focused_widget`].
    TabOrder {
        /// The inspected window.
        window: WindowId,
        /// `true` starts refreshing; `false` stops.
        enabled: bool,
    },
    /// Arm (`start: Some(path)`) or stop-and-write (`start: None`) LIVE input
    /// recording on `window`. While armed, [`crate::WidgetApp`] appends every
    /// [`UiEvent`](openapp_platform::UiEvent) it dispatches to `window` (via
    /// `TraceEvent::from_ui_event`, clock-delta stamped) into a bridge-owned
    /// [`InputTrace`]; `start: None` writes the accumulated trace to the armed
    /// path (the SAME text format `InputTrace::parse` reads, so a live capture
    /// replays headless) and publishes it as [`last_trace`]. Never records the
    /// DevTools window's own events (the recorder is armed only on the inspected
    /// runtime).
    Record {
        /// The inspected window.
        window: WindowId,
        /// `Some(path)` arms recording writing to `path` on stop; `None` stops
        /// and writes.
        start: Option<PathBuf>,
    },
    /// Replay `trace`'s steps into `window` through the normal event entry, one
    /// per recorded clock delta (so replay is indistinguishable from real
    /// input). An EMPTY `trace` stops any in-flight replay (Cmd+.). Progress is
    /// published as [`replay_status`].
    Replay {
        /// The inspected window.
        window: WindowId,
        /// The trace to inject; empty stops the current replay.
        trace: InputTrace,
    },
    /// Arm / adjust / disarm one [`FaultRequest`] fault-injection knob
    /// on `window`. Applied INSIDE the inspected runtime's frame (the
    /// consuming one-shots are taken by [`take_frame_faults`] at the top of
    /// [`crate::WidgetApp`]'s per-window draw; `DelayAsync` / `DisarmAll` also
    /// drive the process-global main-thread drain hold at apply time). The
    /// armed set drives the Fault pane + the status-bar armed chip through
    /// [`armed_faults`]; a request must never target the DevTools window
    /// itself (guarded in the apply path, like every other request).
    Fault {
        /// The inspected window whose frame is perturbed.
        window: WindowId,
        /// The fault knob to arm / adjust / disarm.
        fault: FaultRequest,
    },
}

/// One fault-injection knob a DevTools Fault pane arms on the LIVE
/// inspected window, the live sibling of the headless
/// `HeadlessHarness::faults()` knobs. Each is applied INSIDE the inspected
/// runtime's frame (or, for [`Self::DelayAsync`] / [`Self::DisarmAll`], drives
/// the process-global main-thread drain hold), so a developer can ask "does my
/// UI recover from a dropped frame / a swallowed damage set / a stalled paint /
/// a delayed completion / a stale scale" against a real window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FaultRequest {
    /// Make the next `n` inspected frames skip their present (no paint, no
    /// published [`FrameRecord`]) while keeping the window dirty, so a later
    /// frame self-heals — the live analogue of the OS coalescing / dropping a
    /// `RedrawRequested`. `0` disarms.
    DropFrames(u32),
    /// Force the next inspected frame to repaint the WHOLE viewport (a single
    /// full-window damage rect, reported `full_clear == true`) — a compositor /
    /// driver forcing a mid-life full clear. One-shot (self-consumes after the
    /// frame).
    ForceFullClearNext,
    /// Swallow the next inspected frame's damage: it paints NOTHING (empty
    /// damage, the window shows stale pixels) while staying dirty, so the frame
    /// after self-heals — a frame whose damage was dropped on the way to the
    /// compositor. One-shot.
    SwallowDamageNext,
    /// Stall every inspected frame's paint by a real `std::thread::sleep`
    /// (`Some(d)`) until released (`None`) — a genuinely slow frame. Unlike the
    /// harness knob (a synthetic-clock advance), this is a REAL wall-clock
    /// stall, so a live frame's measured [`FrameRecord::duration`] carries it.
    SlowPaint(Option<Duration>),
    /// Paint the next inspected frame at a STALE device scale (`s`), then
    /// restore the real one on the following frame — a one-frame scale mismatch.
    StaleScaleNext(f32),
    /// Hold every posted main-thread completion for a wall-clock `d`
    /// (`Some(d)`), released by a real platform timer, or release immediately
    /// (`None`) — a delayed async completion. Drives
    /// `openapp_async::set_main_thread_drain_hold`.
    DelayAsync(Option<Duration>),
    /// Reset every knob on the window to its default and release any async
    /// hold — the pane's "Disarm all".
    DisarmAll,
}

/// A `Copy` snapshot of the faults currently armed on the inspected
/// window, read by the Fault pane (banner + per-knob DANGER dots) and the
/// status-bar armed chip. The default (every field off / `None`) is the
/// disarmed state; [`Self::is_armed`] and [`Self::armed_count`] drive the
/// ARMED banner.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ArmedFaults {
    /// Frames still owed a skipped present (`0` = not dropping).
    pub drop_frames: u32,
    /// A one-shot full-viewport clear is armed for the next frame.
    pub force_full_clear_next: bool,
    /// A one-shot damage swallow is armed for the next frame.
    pub swallow_damage_next: bool,
    /// The real per-frame paint stall, `None` when not stalling.
    pub slow_paint: Option<Duration>,
    /// A one-shot stale-scale pin armed for the next frame.
    pub stale_scale_next: Option<f32>,
    /// The async-completion hold, `None` when not holding.
    pub delay_async: Option<Duration>,
}

impl ArmedFaults {
    /// Whether ANY knob is armed (the ARMED banner + status chip predicate).
    #[must_use]
    pub fn is_armed(&self) -> bool {
        *self != Self::default()
    }

    /// How many distinct knobs are armed (the banner's "N faults perturbing…").
    #[must_use]
    pub fn armed_count(&self) -> usize {
        usize::from(self.drop_frames > 0)
            + usize::from(self.force_full_clear_next)
            + usize::from(self.swallow_damage_next)
            + usize::from(self.slow_paint.is_some())
            + usize::from(self.stale_scale_next.is_some())
            + usize::from(self.delay_async.is_some())
    }
}

/// The status of the LIVE input recording, read by the DevTools Input toolbar.
/// `None` when no recording is armed.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordingStatus {
    /// The path the trace will be written to on stop.
    pub path: PathBuf,
    /// The number of steps captured so far.
    pub steps: usize,
}

/// The progress of an in-flight replay, read by the DevTools Input toolbar.
/// `None` when no replay is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayStatus {
    /// The number of steps injected so far.
    pub step: usize,
    /// The total number of steps in the replayed trace.
    pub of: usize,
}

/// One inspected frame's report, as published into the ring [`frame_records`]
/// reads. The [`report`](Self::report) carries the runtime's probe facts
/// (events / signal writes / effects / layout / damage / AX builds) assembled
/// by the SAME `Runtime::take_frame_report` the harness drains; the
/// [`duration`](Self::duration) + [`wall_time`](Self::wall_time) are measured
/// by [`crate::WidgetApp`] around the frame.
///
/// The four `FrameReport` assembly fields the harness fills from its paint tee
/// / surface lifecycle (`paint_ops`, `full_clear`, and the harness frame index)
/// are NOT reachable from the bridge's in-process vantage point; the bridge
/// fills `frame_index` from the runtime's own frame counter and `wake` from the
/// wake the frame scheduled, and leaves `paint_ops` / `full_clear` at their
/// placeholder defaults. The probe facts — the fields a pane inspects — are
/// field-for-field the harness's, because they come from the one shared drain.
#[derive(Clone, Debug)]
pub struct FrameRecord {
    /// The per-frame report (probe facts + best-effort assembly fields).
    pub report: FrameReport,
    /// Wall-clock time [`crate::WidgetApp`] measured the inspected frame to
    /// take (real `Instant` elapsed around `Runtime::tick`, independent of any
    /// injected test clock).
    pub duration: Duration,
    /// The wall-clock instant the frame finished (real `Instant::now`).
    pub wall_time: Instant,
}

thread_local! {
    /// The inbound request queue. [`request`] pushes; [`drain_requests`] takes
    /// the whole batch at the top of a per-frame tick.
    static REQUESTS: RefCell<Vec<InspectRequest>> = const { RefCell::new(Vec::new()) };

    /// Windows whose per-frame report demand is on.
    static FRAME_REPORT_DEMAND: RefCell<HashSet<WindowId>> = RefCell::new(HashSet::new());
    /// Windows whose AX-snapshot demand is on.
    static AX_SNAPSHOT_DEMAND: RefCell<HashSet<WindowId>> = RefCell::new(HashSet::new());
    /// Windows whose tab-order / focused-widget demand is on.
    static TAB_ORDER_DEMAND: RefCell<HashSet<WindowId>> = RefCell::new(HashSet::new());

    /// The published frame-record ring (last [`FRAME_RING_CAP`]).
    static FRAME_RING: RefCell<VecDeque<FrameRecord>> = const { RefCell::new(VecDeque::new()) };
    /// The latest per-frame report the bridge drained, stashed so
    /// `App::take_frame_report` returns the SAME report the ring holds (the
    /// harness relies on this being the single drain when demand is on). The
    /// harness hook exists only in test-support builds, and so does the stash.
    #[cfg(any(test, feature = "__test-support"))]
    static FRAME_STASH: RefCell<HashMap<WindowId, FrameReport>> = RefCell::new(HashMap::new());

    /// The published AX-tree snapshot.
    static AX_SNAPSHOT: RefCell<Vec<AxHit>> = const { RefCell::new(Vec::new()) };
    /// The AX snapshot's revision — the same name and
    /// meaning as a model's `ModelReactivity::revision()`, without the type
    /// (openapp-widget carries no openapp-model edge, which keeps the two
    /// reactivity channels distinct). A reader of [`ax_snapshot`] under
    /// tracking re-runs when the published hits CHANGE, and
    /// the private revision counter advances exactly then — never on a frame that
    /// republishes the same tree. Minted lazily; its lifetime is the handle's.
    static AX_SNAPSHOT_REVISION: std::cell::OnceCell<openapp_signals::Signal<u64>> =
        const { std::cell::OnceCell::new() };
    /// The published tab order.
    static TAB_ORDER: RefCell<Vec<WidgetId>> = const { RefCell::new(Vec::new()) };
    /// The published focused widget.
    static FOCUSED: Cell<Option<WidgetId>> = const { Cell::new(None) };

    /// The armed LIVE input recorder, if any. Holds the accumulating
    /// [`InputTrace`], the output path, and the clock anchor for delta-stamping.
    static RECORDING: RefCell<Option<RecordingState>> = const { RefCell::new(None) };
    /// The most recently written trace (published on stop) — the "Replay last"
    /// source.
    static LAST_TRACE: RefCell<Option<InputTrace>> = const { RefCell::new(None) };
    /// The progress of the in-flight replay, `None` when idle.
    static REPLAY_STATUS: Cell<Option<ReplayStatus>> = const { Cell::new(None) };

    /// The armed fault-injection knobs per inspected window (plus the
    /// bridge-internal one-frame stale-scale restore). Empty (the idle
    /// contract) until a `Fault` request arms one; the per-frame drain consults
    /// it with a single map lookup.
    static FAULTS: RefCell<HashMap<WindowId, FaultState>> = RefCell::new(HashMap::new());
    /// Publication revision for the MAIN armed snapshot read by inspector
    /// chrome. Fault data stays exclusively in FAULTS; readers track change.
    static ARMED_FAULTS_REVISION: std::cell::OnceCell<openapp_signals::Signal<u64>> =
        const { std::cell::OnceCell::new() };
}

/// A window's armed faults plus the bridge-internal one-frame
/// stale-scale restore (the real scale captured when a `StaleScaleNext` pins,
/// applied at the start of the FOLLOWING frame so the pin lasts exactly one
/// frame — the live analogue of the harness `stale_scale_restore` field).
#[derive(Default)]
struct FaultState {
    /// The public armed snapshot.
    armed: ArmedFaults,
    /// The real device scale to restore next frame after a stale pin.
    stale_scale_restore: Option<f32>,
}

/// The faults to APPLY to one inspected frame, returned by
/// [`take_frame_faults`] after it consumes the one-shots + decrements the drop
/// counter. `crate::WidgetApp::draw` reads it once per drawn window.
pub(crate) struct FrameFaults {
    /// This frame skips its present (no paint, no published record).
    pub drop: bool,
    /// This frame forces a full-viewport repaint (reported `full_clear`).
    pub force_full_clear: bool,
    /// This frame swallows its damage (paints nothing, stays dirty).
    pub swallow_damage: bool,
    /// This frame's real paint stall, `None` when not stalling.
    pub slow_paint: Option<Duration>,
    /// The stale device scale to pin for THIS frame, `None` when not pinning.
    pub stale_scale: Option<f32>,
    /// The real device scale to restore at the START of THIS frame (from a
    /// prior frame's pin), `None` when nothing to restore.
    pub stale_scale_restore: Option<f32>,
}

/// The armed recorder's mutable state (bridge-internal).
struct RecordingState {
    /// The output path written on stop.
    path: PathBuf,
    /// The accumulating trace (header seeded at arm time).
    trace: InputTrace,
    /// The clock instant of the previously recorded event (for delta-stamping).
    last: Option<Instant>,
}

// ─── Public API (a DevTools pane's surface) ──────────────────────────────

/// Push an [`InspectRequest`] for the inspected window. Applied by
/// [`crate::WidgetApp`] at the top of the next per-frame tick.
#[cfg_attr(debug_assertions, inline(never))]
pub fn request(r: InspectRequest) {
    // `try_with`: a pane dropped while the thread tears down (its give-back
    // requests, card w5-128) has no frame left to apply them to.
    let _ = REQUESTS.try_with(|q| q.borrow_mut().push(r));
}

/// The published frame-record ring — the last [`FRAME_RING_CAP`] inspected
/// frames while `FrameReports` demand is on, oldest first. Empty with no demand
/// (the idle contract). A clone; the reader holds no runtime reference.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn frame_records() -> Vec<FrameRecord> {
    FRAME_RING.with(|r| r.borrow().iter().cloned().collect())
}

/// The published AX-tree snapshot (`ax_hits` order) while `AxSnapshot` demand
/// is on; empty otherwise. A clone. Read under tracking, the reader re-runs
/// when the published hits change.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn ax_snapshot() -> Vec<AxHit> {
    let _ = ax_snapshot_revision_signal().get();
    AX_SNAPSHOT.with(|s| s.borrow().clone())
}

#[cfg_attr(debug_assertions, inline(never))]
fn ax_snapshot_revision_signal() -> openapp_signals::Signal<u64> {
    AX_SNAPSHOT_REVISION.with(|cell| cell.get_or_init(|| openapp_signals::Signal::new(0)).clone())
}

/// Replace the published snapshot, publishing through the model boundary
/// only when the hits differ from the ones already published.
#[cfg_attr(debug_assertions, inline(never))]
fn replace_ax_snapshot(hits: Vec<AxHit>) {
    let changed = AX_SNAPSHOT.with(|s| {
        let mut s = s.borrow_mut();
        if *s == hits {
            return false;
        }
        *s = hits;
        true
    });
    if changed {
        ax_snapshot_revision_signal().update(|revision| *revision = revision.wrapping_add(1));
    }
}

/// The published tab order while `TabOrder` demand is on; empty otherwise. A
/// clone.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn tab_order() -> Vec<WidgetId> {
    TAB_ORDER.with(|s| s.borrow().clone())
}

/// The published focused widget while `TabOrder` demand is on; `None`
/// otherwise (or when nothing is focused).
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn focused_widget() -> Option<WidgetId> {
    FOCUSED.with(Cell::get)
}

/// The status of the armed LIVE input recording, or `None` when nothing is
/// being recorded. A clone; the reader holds no bridge reference.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn recording() -> Option<RecordingStatus> {
    RECORDING.with(|r| {
        r.borrow().as_ref().map(|s| RecordingStatus {
            path: s.path.clone(),
            steps: s.trace.steps.len(),
        })
    })
}

/// The most recently WRITTEN trace (published when a recording stops), or `None`
/// if nothing has been recorded on this thread — the "Replay last" source.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn last_trace() -> Option<InputTrace> {
    LAST_TRACE.with(|t| t.borrow().clone())
}

/// The progress of the in-flight replay, `None` when idle.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn replay_status() -> Option<ReplayStatus> {
    REPLAY_STATUS.with(Cell::get)
}

/// The faults currently armed on the inspected window
/// ([`WindowId::MAIN`], the single-window shell's inspected window), a `Copy`
/// snapshot. The Fault pane reads it for the ARMED banner + per-knob DANGER
/// dots, and the status bar for the armed chip. Default (disarmed) when nothing
/// is armed. A clone; the reader holds no bridge reference.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn armed_faults() -> ArmedFaults {
    let _ = armed_faults_revision_signal().get();
    FAULTS.with(|f| {
        f.borrow()
            .get(&WindowId::MAIN)
            .map(|s| s.armed)
            .unwrap_or_default()
    })
}

#[cfg_attr(debug_assertions, inline(never))]
fn armed_faults_revision_signal() -> openapp_signals::Signal<u64> {
    ARMED_FAULTS_REVISION.with(|cell| cell.get_or_init(|| openapp_signals::Signal::new(0)).clone())
}

/// Publish after releasing the map borrow, only when the snapshot that
/// armed_faults exposes changes. A foreign window or internal restore state
/// does not change that MAIN snapshot and must not wake its consumers.
fn mutate_faults<R>(
    window: WindowId,
    mutate: impl FnOnce(&mut HashMap<WindowId, FaultState>) -> R,
) -> R {
    // The thread-locals are named only in the non-generic fn below
    // (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut mutate = Some(mutate);
    let mut result = None;
    mutate_faults_dyn(window, &mut |map| {
        result = Some((Option::take(&mut mutate)
            .expect("mutate_faults_dyn runs its closure once"))(
            map
        ))
    });
    result.expect("mutate_faults_dyn ran its closure")
}

#[cfg_attr(debug_assertions, inline(never))]
fn mutate_faults_dyn(window: WindowId, mutate: &mut dyn FnMut(&mut HashMap<WindowId, FaultState>)) {
    let changed = FAULTS.with(|faults| {
        let mut map = faults.borrow_mut();
        let before = (window == WindowId::MAIN).then(|| {
            map.get(&window)
                .map(|state| state.armed)
                .unwrap_or_default()
        });
        mutate(&mut map);
        before.is_some_and(|before| {
            before
                != map
                    .get(&window)
                    .map(|state| state.armed)
                    .unwrap_or_default()
        })
    });
    if changed {
        // No reader means no publication work is needed. A future reader sees
        // current FAULTS directly and subscribes before the next mutation.
        ARMED_FAULTS_REVISION.with(|cell| {
            if let Some(revision) = cell.get() {
                revision.update(|value| *value = value.wrapping_add(1));
            }
        });
    }
}

/// Test-support: take the pending request batch (the next frame's drain) and
/// name each request by its variant — a witness pins that constructing the
/// tool queues NONE.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
#[must_use]
pub fn take_request_names_for_test() -> Vec<String> {
    drain_requests()
        .iter()
        .map(|r| {
            let debug = format!("{r:?}");
            debug
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

/// An inspected window's environment as it stands — what the DevTools
/// Environment pane shows on a row that holds no override.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowEnvironment {
    /// The device scale the window reports (an override included).
    pub scale: f32,
    /// Whether the window holds the platform's focus.
    pub focused: bool,
    /// Whether the window is occluded.
    pub occluded: bool,
    /// Whether the window's clocks are power-paused.
    pub power_paused: bool,
}

/// One actual widget reader and the derived inputs feeding that reader.
/// Opaque ids and copied names only: no owning signal handles or callbacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetSignalOwner {
    /// The actual live arena identity, scoped by the publication's window.
    pub widget: WidgetId,
    /// Actual widget type, not a source-file estimate.
    pub widget_type: &'static str,
    /// The name declared through the widget's accessibility capability.
    pub name: Option<String>,
    /// Direct widget subscription edges.
    pub signals: Vec<openapp_signals::SignalId>,
    /// Transitive live input → output dependencies feeding those edges.
    pub dependencies: Vec<(openapp_signals::SignalId, openapp_signals::SignalId)>,
}
#[derive(Default)]
struct PublishedWindow {
    environment: Option<WindowEnvironment>,
    owners_requested: bool,
    owners: Vec<WidgetSignalOwner>,
}

thread_local! {
    static ENVIRONMENTS: RefCell<std::collections::HashMap<WindowId, PublishedWindow>> =
        RefCell::new(std::collections::HashMap::new());
    static ENVIRONMENT_REVISION: std::cell::OnceCell<openapp_signals::Signal<u64>> =
        const { std::cell::OnceCell::new() };
}

#[cfg_attr(debug_assertions, inline(never))]
fn environment_revision_signal() -> openapp_signals::Signal<u64> {
    ENVIRONMENT_REVISION.with(|cell| cell.get_or_init(|| openapp_signals::Signal::new(0)).clone())
}

/// The published environment of `window`, `None` before its first publish.
/// Read under tracking, the reader re-runs when any published environment
/// changes — a snapshot, never a subscription to the inspected window.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn window_environment(window: WindowId) -> Option<WindowEnvironment> {
    let _ = environment_revision_signal().get();
    ENVIRONMENTS.with(|e| {
        e.borrow()
            .get(&window)
            .and_then(|record| record.environment)
    })
}

/// Publish `window`'s environment; change-guarded (an unchanged environment
/// wakes no reader). The revision write is DevTools' own bookkeeping, not the
/// inspected app's: it is made under the DevTools trace suppression, so the
/// inspector never records it — a Signal Backtrace tracking the
/// most recent write keeps showing the app's.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn publish_window_environment(window: WindowId, environment: WindowEnvironment) {
    let changed = ENVIRONMENTS.with(|e| {
        let mut records = e.borrow_mut();
        let record = records.entry(window).or_default();
        let changed = record.environment != Some(environment);
        record.environment = Some(environment);
        changed
    });
    if changed {
        let _devtools = openapp_trace::DevToolsScopeGuard::new();
        environment_revision_signal().update(|r| *r += 1);
    }
}

/// The requested window's actual live widget readers and transitive inputs.
/// Published by its runtime, filtered by its arena owner before any node cap.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn window_signal_owners(window: WindowId) -> Vec<WidgetSignalOwner> {
    let _ = environment_revision_signal().get();
    ENVIRONMENTS.with(|e| {
        e.borrow()
            .get(&window)
            .map_or_else(Vec::new, |record| record.owners.clone())
    })
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn set_signal_owner_demand(window: WindowId, enabled: bool) {
    let changed = ENVIRONMENTS.with(|e| {
        let mut records = e.borrow_mut();
        let record = records.entry(window).or_default();
        record.owners_requested = enabled;
        if !enabled && !record.owners.is_empty() {
            record.owners.clear();
            true
        } else {
            false
        }
    });
    if changed {
        let _devtools = openapp_trace::DevToolsScopeGuard::new();
        environment_revision_signal().update(|r| *r += 1);
    }
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn publish_signal_owners(window: WindowId, runtime: &crate::Runtime) {
    if !ENVIRONMENTS.with(|e| {
        e.borrow()
            .get(&window)
            .is_some_and(|record| record.owners_requested)
    }) {
        return;
    }
    let arena = runtime.arena();
    let mut ids: Vec<_> = arena
        .id_to_slot_for_test_support()
        .keys()
        .copied()
        .collect();
    ids.sort_by_key(|id| id.raw().get());
    let mut owners = Vec::new();
    let mut roots = Vec::new();
    for id in ids {
        let Some(widget) = arena.get(id) else {
            continue;
        };
        let mut signals: Vec<_> =
            openapp_signals::SignalRuntime::widget_edges_for(Some(window.raw().get()), id)
                .into_iter()
                .map(|(signal, _)| signal)
                .collect();
        signals.sort_by_key(|id| id.as_u64());
        signals.dedup();
        if signals.is_empty() {
            continue;
        }
        roots.extend(signals.iter().copied());
        owners.push(WidgetSignalOwner {
            widget: id,
            widget_type: widget.type_name(),
            name: arena.declared_ax_name(id).map(|name| name.peek()),
            signals,
            dependencies: Vec::new(),
        });
    }
    let dependencies = openapp_signals::SignalRuntime::signal_dependency_edges(&roots);
    for owner in &mut owners {
        let mut closure: HashSet<_> = owner.signals.iter().copied().collect();
        loop {
            let before = closure.len();
            for (input, output) in &dependencies {
                if closure.contains(output) {
                    closure.insert(*input);
                }
            }
            if closure.len() == before {
                break;
            }
        }
        owner.dependencies = dependencies
            .iter()
            .copied()
            .filter(|(_, output)| closure.contains(output))
            .collect();
    }
    let changed = ENVIRONMENTS.with(|e| {
        let mut records = e.borrow_mut();
        let Some(record) = records.get_mut(&window) else {
            return false;
        };
        if record.owners == owners {
            return false;
        }
        record.owners = owners;
        true
    });
    if changed {
        let _devtools = openapp_trace::DevToolsScopeGuard::new();
        environment_revision_signal().update(|r| *r += 1);
    }
}
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn forget_window_publication(window: WindowId) {
    let removed = ENVIRONMENTS.with(|e| e.borrow_mut().remove(&window).is_some());
    if removed {
        let _devtools = openapp_trace::DevToolsScopeGuard::new();
        environment_revision_signal().update(|r| *r += 1);
    }
}

// ─── Internal surface (driven by `crate::WidgetApp` per frame) ───────────

/// Take the whole pending request batch (top-of-frame drain).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn drain_requests() -> Vec<InspectRequest> {
    REQUESTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// Turn the per-frame report demand on `window` on/off.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn set_frame_reports_demand(window: WindowId, enabled: bool) {
    FRAME_REPORT_DEMAND.with(|d| {
        if enabled {
            d.borrow_mut().insert(window);
        } else {
            d.borrow_mut().remove(&window);
            // Stop publishing this window's records and drop its stash so a
            // later `App::take_frame_report` does not return a stale report.
            #[cfg(any(test, feature = "__test-support"))]
            FRAME_STASH.with(|s| {
                s.borrow_mut().remove(&window);
            });
        }
    });
}

/// Whether `window`'s per-frame report demand is on.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn frame_reports_demanded(window: WindowId) -> bool {
    FRAME_REPORT_DEMAND.with(|d| d.borrow().contains(&window))
}

/// Turn the AX-snapshot demand on `window` on/off.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn set_ax_snapshot_demand(window: WindowId, enabled: bool) {
    AX_SNAPSHOT_DEMAND.with(|d| {
        if enabled {
            d.borrow_mut().insert(window);
        } else {
            d.borrow_mut().remove(&window);
            replace_ax_snapshot(Vec::new());
        }
    });
}

/// Whether `window`'s AX-snapshot demand is on.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn ax_snapshot_demanded(window: WindowId) -> bool {
    AX_SNAPSHOT_DEMAND.with(|d| d.borrow().contains(&window))
}

/// Turn the tab-order / focused-widget demand on `window` on/off.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn set_tab_order_demand(window: WindowId, enabled: bool) {
    TAB_ORDER_DEMAND.with(|d| {
        if enabled {
            d.borrow_mut().insert(window);
        } else {
            d.borrow_mut().remove(&window);
            TAB_ORDER.with(|s| s.borrow_mut().clear());
            FOCUSED.with(|c| c.set(None));
        }
    });
}

/// Whether `window`'s tab-order / focused-widget demand is on.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn tab_order_demanded(window: WindowId) -> bool {
    TAB_ORDER_DEMAND.with(|d| d.borrow().contains(&window))
}

/// Push one inspected frame's [`FrameRecord`] into the ring (evicting the
/// oldest past [`FRAME_RING_CAP`]).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn push_frame_record(record: FrameRecord) {
    FRAME_RING.with(|r| {
        let mut r = r.borrow_mut();
        r.push_back(record);
        while r.len() > FRAME_RING_CAP {
            r.pop_front();
        }
    });
}

/// **Test-support — seed the frame-record ring directly.**
///
/// Pushes `record` through the SAME [`push_frame_record`] the per-frame publish
/// path uses, so a DevTools-pane test can drive the Frame pane's row rendering
/// against a KNOWN [`FrameRecord`] (an over-budget `duration`, a chosen
/// `report.events`) without racing a real wall-clock frame. This is not a pane
/// setter — the injected record lands in the very ring [`frame_records`] reads,
/// so the pane still renders it through its genuine production read path.
///
/// Gated behind `__test-support` (and `test`): a release DevTools build never
/// compiles it. Used by
/// `openapp-devtools/tests/behav/behav_du04_frame_pane.rs`.
#[cfg(any(test, feature = "__test-support"))]
pub fn push_frame_record_for_test(record: FrameRecord) {
    push_frame_record(record);
}

/// **Test-support — clear the frame-record ring.**
///
/// Empties the ring [`frame_records`] reads so a test starts from a known-empty
/// baseline before seeding it with [`push_frame_record_for_test`]. Gated behind
/// `__test-support` (and `test`).
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn clear_frame_records_for_test() {
    FRAME_RING.with(|r| r.borrow_mut().clear());
}

/// Stash the just-drained frame report so the harness's
/// `App::take_frame_report` returns the SAME report the ring holds.
#[cfg_attr(debug_assertions, inline(never))]
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn stash_frame_report(window: WindowId, report: FrameReport) {
    FRAME_STASH.with(|s| {
        s.borrow_mut().insert(window, report);
    });
}

/// Take (and clear) the stashed frame report for `window`, if the bridge
/// drained one this frame. Returns `None` when the bridge did not drain
/// `window`'s probe (no demand), so the harness falls back to its own drain.
#[cfg_attr(debug_assertions, inline(never))]
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn take_stashed_frame_report(window: WindowId) -> Option<FrameReport> {
    FRAME_STASH.with(|s| s.borrow_mut().remove(&window))
}

/// Publish the AX-tree snapshot for this frame.
pub(crate) fn publish_ax_snapshot(hits: Vec<AxHit>) {
    replace_ax_snapshot(hits);
}

/// Publish the tab order for this frame.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn publish_tab_order(order: Vec<WidgetId>) {
    TAB_ORDER.with(|s| *s.borrow_mut() = order);
}

/// Publish the focused widget for this frame.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn publish_focused_widget(focused: Option<WidgetId>) {
    FOCUSED.with(|c| c.set(focused));
}

/// Arm the LIVE input recorder writing to `path`, with the inspected window's
/// `size` + `scale` seeded into the trace header (so a live capture replays
/// headless at the right geometry). Replaces any prior armed recorder.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn arm_recording(path: PathBuf, size: openapp_geo::Size, scale: f32) {
    RECORDING.with(|r| {
        *r.borrow_mut() = Some(RecordingState {
            path,
            trace: InputTrace {
                window: size,
                scale,
                steps: Vec::new(),
            },
            last: None,
        });
    });
}

/// Append `event` to the armed recorder (a no-op if none is armed or the event
/// is not one the trace format carries), clock-delta stamped from the platform
/// clock — the SAME serializer the harness `OPENAPP_RECORD_INPUT` recorder uses.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn record_event(event: &openapp_platform::UiEvent) {
    use openapp_platform::input_trace::{TraceEvent, TraceStep};
    RECORDING.with(|r| {
        let mut slot = r.borrow_mut();
        let Some(state) = slot.as_mut() else { return };
        let Some(te) = TraceEvent::from_ui_event(event) else {
            return;
        };
        let now = openapp_platform::clock::now();
        let delta = match state.last {
            Some(prev) => now.saturating_duration_since(prev),
            None => Duration::ZERO,
        };
        state.trace.steps.push(TraceStep { delta, event: te });
        state.last = Some(now);
    });
}

/// Stop the armed recorder and return its `(path, trace)` for the caller to
/// write; also publishes the trace as [`last_trace`]. `None` if nothing armed.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn stop_recording() -> Option<(PathBuf, InputTrace)> {
    RECORDING.with(|r| {
        let state = r.borrow_mut().take()?;
        LAST_TRACE.with(|t| *t.borrow_mut() = Some(state.trace.clone()));
        Some((state.path, state.trace))
    })
}

/// Publish the in-flight replay progress (`None` clears it).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn set_replay_status(status: Option<ReplayStatus>) {
    REPLAY_STATUS.with(|c| c.set(status));
}

/// Record one [`FaultRequest`] into `window`'s armed set. The
/// process-global side effects (`DelayAsync` / `DisarmAll` driving the async
/// drain hold + the release timer) are the apply path's job in
/// `crate::WidgetApp`; this only mutates the armed STATE the pane + per-frame
/// drain read.
pub(crate) fn apply_fault(window: WindowId, fault: FaultRequest) {
    mutate_faults(window, |map| {
        let st = map.entry(window).or_default();
        match fault {
            FaultRequest::DropFrames(n) => st.armed.drop_frames = n,
            FaultRequest::ForceFullClearNext => st.armed.force_full_clear_next = true,
            FaultRequest::SwallowDamageNext => st.armed.swallow_damage_next = true,
            FaultRequest::SlowPaint(d) => st.armed.slow_paint = d,
            FaultRequest::StaleScaleNext(s) => st.armed.stale_scale_next = Some(s),
            FaultRequest::DelayAsync(d) => st.armed.delay_async = d,
            FaultRequest::DisarmAll => {
                st.armed = ArmedFaults::default();
                st.stale_scale_restore = None;
            }
        }
    });
}

/// Consume `window`'s per-frame faults for the frame about to draw:
/// take the one-shots (force-full-clear / swallow / stale-scale pin), apply any
/// pending stale-scale restore, and decrement the drop counter. `current_scale`
/// is the runtime's real device scale, captured as the restore target when a
/// stale pin fires so the pin lasts exactly one frame. Cheap (one map lookup)
/// for a window with no faults armed.
pub(crate) fn take_frame_faults(window: WindowId, current_scale: f32) -> FrameFaults {
    mutate_faults(window, |map| {
        let Some(st) = map.get_mut(&window) else {
            return FrameFaults {
                drop: false,
                force_full_clear: false,
                swallow_damage: false,
                slow_paint: None,
                stale_scale: None,
                stale_scale_restore: None,
            };
        };
        // Restore a prior frame's stale pin FIRST (so the pin lasted exactly the
        // one frame it was armed on), then read this frame's fresh pin.
        let stale_scale_restore = st.stale_scale_restore.take();
        let stale_scale = st.armed.stale_scale_next.take();
        if stale_scale.is_some() {
            st.stale_scale_restore = Some(current_scale);
        }
        let drop = if st.armed.drop_frames > 0 {
            st.armed.drop_frames -= 1;
            true
        } else {
            false
        };
        let force_full_clear = std::mem::take(&mut st.armed.force_full_clear_next);
        let swallow_damage = std::mem::take(&mut st.armed.swallow_damage_next);
        let slow_paint = st.armed.slow_paint;
        FrameFaults {
            drop,
            force_full_clear,
            swallow_damage,
            slow_paint,
            stale_scale,
            stale_scale_restore,
        }
    })
}

/// Fill a [`FrameRecord`]'s best-effort assembly fields (`frame_index` from the
/// runtime frame counter, `wake` from the wake the frame scheduled) on the
/// probe-drained report. `paint_ops` / `full_clear` are not reachable in the
/// in-process bridge and keep their placeholder defaults.
///
/// This is the SHARED assembly seam so the bridge's and the harness's
/// `frame_index` / `wake` filling cannot drift out of one function: the harness
/// fills the same two fields from its own frame counter + `about_to_wait` wake
/// on its clone of the report.
pub(crate) fn finish_frame_report(report: &mut FrameReport, frame_index: u64, wake: NextWake) {
    report.frame_index = frame_index;
    report.wake = wake;
}

#[cfg(test)]
mod armed_snapshot_publication_controls {
    use super::*;
    #[test]
    fn armed_snapshot_notifies_real_readers_for_state_changes_only() {
        openapp_test_worker::on_main(|| {
            use std::{cell::Cell, rc::Rc};
            apply_fault(WindowId::MAIN, FaultRequest::DisarmAll);
            let count = Rc::new(Cell::new(0));
            let seen = Rc::new(Cell::new(ArmedFaults::default()));
            let calls = count.clone();
            let output = seen.clone();
            let _effect = openapp_signals::guarded_root_effect(move || {
                output.set(armed_faults());
                calls.set(calls.get() + 1);
            });
            openapp_signals::SignalRuntime::flush();
            let initial = count.get();
            apply_fault(
                WindowId::MAIN,
                FaultRequest::SlowPaint(Some(Duration::from_millis(20))),
            );
            openapp_signals::SignalRuntime::flush();
            assert_eq!(count.get(), initial + 1);
            assert_eq!(seen.get().slow_paint, Some(Duration::from_millis(20)));
            apply_fault(
                WindowId::MAIN,
                FaultRequest::SlowPaint(Some(Duration::from_millis(20))),
            );
            let _ = take_frame_faults(WindowId::MAIN, 1.0);
            let foreign = WindowId::from_raw(std::num::NonZeroU64::new(601_991).unwrap());
            apply_fault(foreign, FaultRequest::ForceFullClearNext);
            let _ = take_frame_faults(foreign, 1.0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                count.get(),
                initial + 1,
                "equal writes, persistent reads and foreign faults do not notify"
            );
            apply_fault(WindowId::MAIN, FaultRequest::DisarmAll);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(count.get(), initial + 2);
            assert_eq!(seen.get(), ArmedFaults::default());
            apply_fault(WindowId::MAIN, FaultRequest::StaleScaleNext(2.0));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(count.get(), initial + 3);
            let frame = take_frame_faults(WindowId::MAIN, 1.0);
            assert_eq!(frame.stale_scale, Some(2.0));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                count.get(),
                initial + 4,
                "consuming a one-shot withdraws its armed snapshot"
            );
            assert_eq!(seen.get(), ArmedFaults::default());
            let restore = take_frame_faults(WindowId::MAIN, 1.0);
            assert_eq!(restore.stale_scale_restore, Some(1.0));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                count.get(),
                initial + 4,
                "internal scale restoration is not public armed state"
            );
        });
    }
    #[test]
    fn armed_snapshot_publication_survives_reader_scope_teardown_and_recreation() {
        openapp_test_worker::on_main(|| {
            use std::{cell::Cell, rc::Rc};
            // The first public read may lazily initialize the TLS signal under
            // a widget's scope. V2 keeps that signal alive through its owning
            // TLS handle after this computation scope is dropped.
            let first = openapp_signals::SignalScope::new();
            first.run(|| {
                let _ = armed_faults();
            });
            drop(first);
            assert!(armed_faults_revision_signal().is_alive());
            apply_fault(WindowId::MAIN, FaultRequest::DisarmAll);
            openapp_signals::SignalRuntime::flush();
            for _ in 0..2 {
                let scope = openapp_signals::SignalScope::new();
                let seen = Rc::new(Cell::new(ArmedFaults::default()));
                let output = seen.clone();
                let _effect = scope.run(|| {
                    openapp_signals::guarded_effect(move || {
                        output.set(armed_faults());
                    })
                });
                apply_fault(
                    WindowId::MAIN,
                    FaultRequest::SlowPaint(Some(Duration::from_millis(20))),
                );
                openapp_signals::SignalRuntime::flush();
                assert_eq!(seen.get().slow_paint, Some(Duration::from_millis(20)));
                drop(scope);
                apply_fault(WindowId::MAIN, FaultRequest::DisarmAll);
                openapp_signals::SignalRuntime::flush();
                assert!(armed_faults_revision_signal().is_alive());
                assert_eq!(armed_faults(), ArmedFaults::default());
                assert_eq!(
                    seen.get().slow_paint,
                    Some(Duration::from_millis(20)),
                    "retired reader computation must not run after its scope ends"
                );
            }
        });
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_requests_for_test() {
    let _ = take_request_names_for_test();
}
#[cfg(any(test, feature = "__test-support"))]
fn clear_frame_stash_for_test() {
    FRAME_STASH.with(|s| s.borrow_mut().clear());
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widget::devtools_bridge::requests",
        Affinity::OwnerThread,
        &["openapp_widget::devtools_bridge::REQUESTS"],
        reset_requests_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_widget::devtools_bridge::frames",
        Affinity::OwnerThread,
        &["openapp_widget::devtools_bridge::FRAME_RING"],
        clear_frame_records_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_widget::devtools_bridge::frame_stash",
        Affinity::OwnerThread,
        &["openapp_widget::devtools_bridge::FRAME_STASH"],
        clear_frame_stash_for_test,
    ))
}

/// Observe actual accumulated work and clear that measurement boundary.
#[cfg(any(test, feature = "__test-support"))]
pub fn take_frame_records_for_test() -> Vec<FrameRecord> {
    FRAME_RING
        .with(|r| std::mem::take(&mut *r.borrow_mut()))
        .into_iter()
        .collect()
}

#[cfg(test)]
#[test]
fn w606_registered_bridge_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        REQUESTS.with(|c| c.borrow_mut().push(InspectRequest::SystemTheme(None)));
        FRAME_RING.with(|c| {
            c.borrow_mut().push_back(FrameRecord {
                report: {
                    let mut v = FrameReport::new(23, openapp_platform::NextWake::Idle);
                    v.events = Vec::new();
                    v.signal_writes = 0;
                    v.effects_run = 0;
                    v.layout_solved = 0;
                    v.damage = Vec::new();
                    v.paint_ops = 0;
                    v.ax_builds = 0;
                    v.full_clear = false;
                    v.owes = openapp_platform::FrameDebt::default();
                    v
                },
                duration: Duration::from_millis(17),
                wall_time: Instant::now(),
            })
        });
        let observed = take_frame_records_for_test();
        assert_eq!(observed.len(), 1);
        assert_eq!(observed[0].report.frame_index, 23);
        FRAME_RING.with(|r| r.borrow_mut().extend(observed));
        stash_frame_report(
            WindowId::MAIN,
            FrameReport::new(24, openapp_platform::NextWake::Idle),
        );
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&[
                "openapp_widget::devtools_bridge::requests",
                "openapp_widget::devtools_bridge::frames",
                "openapp_widget::devtools_bridge::frame_stash",
            ])
            .unwrap();
        assert!(REQUESTS.with(|c| c.borrow().is_empty()));
        assert!(FRAME_RING.with(|c| c.borrow().is_empty()));
        assert!(
            take_stashed_frame_report(WindowId::MAIN).is_none(),
            "the frame stash reset clears the stashed report"
        );
    });
}
