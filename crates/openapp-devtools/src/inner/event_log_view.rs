//! The ONE Event Log projection and its human rendering.
//!
//! # One projection, two readers
//!
//! [`visible_records`] is what the Event Log shows (before its search box) and
//! what the status bar counts: the inspected app's activity
//! ([`TraceFilter::UserEventsOnly`]), minus the dispatch companion the input
//! rows fold in (`event::dispatch.handled_by`), minus pointer motion and the
//! framework's own signal writes unless the [log setting](event_log_setting)
//! shows them. The status bar and the log both go through it, so they cannot
//! disagree.
//!
//! # Pointer motion
//!
//! Motion is a `runtime::dispatch_event` of a `mouse_move` / `mouse_enter` /
//! `mouse_leave` / `pointer_cancelled`, and the hover repaints it causes: a
//! `runtime::mark_paint_dirty` emitted after a motion dispatch of the same
//! window and before that window's next frame. The setting is one
//! process-wide DevTools choice (hidden by default), held by whoever shows
//! the log or the count and released with the last of them.
//!
//! # Framework signals
//!
//! A `signal::set` whose cell the framework minted AND whose write the
//! framework made (mount bookkeeping, focus, scroll extents, window size, the
//! DevTools bridge's own revision, an `Event`'s backing cell) is the
//! framework's activity, not the app's: hidden by default, shown by the same
//! setting's second toggle. A site is the framework's when it lies in an
//! `openapp` / `openapp-*` crate's `src/` or in the Rust standard library
//! ([`is_framework_site`]). A write the app made, or to a cell the app
//! minted, always shows.
//!
//! # Retention
//!
//! The log reads [`Activity`], not the trace ring. The ring is a window onto
//! the last 10,000 records of everything — an animating app fills it with
//! render instrumentation in about a tenth of a second — so rows read from it
//! vanished as they appeared. [`Activity`] keeps, in append order and with
//! the ring's append identities, only what the Event Log and the Hit Test
//! panes read: every Event that is not render instrumentation, the
//! non-motion `event::dispatch` spans with their phase and `widget::handle`
//! spans, and (as an index, not records) each widget's type and accessible
//! name. Motion is classified as each record arrives, while the frame
//! boundaries it needs are still at hand. What is hidden by default (motion,
//! the framework's own signal writes) is kept in a tier of its own, so it
//! cannot evict what people did.
//!
//! # Rows for people
//!
//! [`RowContext::row_text`] renders a record as `   1234.5 ms  input
//! mouse_down → claimed by Button "Save"`: session-relative milliseconds,
//! widgets by type and accessible name (from the ring's own records), signals
//! by their mint and write sites, values without `Some(..)` / `Instant {..}`
//! noise. [`RowContext::export_record`] is the structured JSON record the
//! Export button writes.
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use openapp_signals::{Signal, SignalScope};
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind, TraceRecord};

use super::subscriber::{DevToolsSubscriber, TraceFilter};

/// The input dispatch record (one per dispatched `UiEvent`).
const DISPATCH: &str = "runtime::dispatch_event";
/// The dispatch companion naming the widget that claimed the event — folded
/// into its input row, never a row of its own.
const HANDLED_BY: &str = "event::dispatch.handled_by";
/// The pseudo-state repaint (hover / press / focus) — motion when a motion
/// dispatch caused it.
const REPAINT: &str = "runtime::mark_paint_dirty";
/// The `event_kind`s that are pointer motion.
const MOTION_KINDS: [&str; 4] = [
    "mouse_move",
    "mouse_enter",
    "mouse_leave",
    "pointer_cancelled",
];
/// How far past an input record the row looks for its dispatch and claim.
const DISPATCH_LOOKAHEAD: usize = 4096;

// ── D-11: the pointer-motion setting ────────────────────────────────────────

thread_local! {
    static LOG_SETTING: RefCell<Weak<EventLogSetting>> =
        const { RefCell::new(Weak::new()) };
}

/// What the Event Log (and its count) shows beyond the app's own activity:
/// pointer motion and the framework's own signal writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LogShown {
    /// Pointer motion and the hover repaints it causes.
    pub(crate) motion: bool,
    /// Signal writes the framework made to cells it minted.
    pub(crate) framework: bool,
}

/// The Event Log's two opt-ins, shared by the Event Log panes and the status
/// bar; see the module docs.
pub(crate) struct EventLogSetting {
    motion: Signal<bool>,
    framework: Signal<bool>,
    // Its own provenance: the first holder's build scope must not own a
    // setting later holders share. The last holder releases both.
    _scope: SignalScope,
}

impl EventLogSetting {
    /// The pointer-motion choice as a signal (its header toggle binds to it).
    pub(crate) fn motion_signal(&self) -> Signal<bool> {
        self.motion.clone()
    }

    /// The framework-signals choice as a signal (its header toggle binds to it).
    pub(crate) fn framework_signal(&self) -> Signal<bool> {
        self.framework.clone()
    }

    /// What is shown — a tracked read of both choices.
    pub(crate) fn shown(&self) -> LogShown {
        LogShown {
            motion: self.motion.get(),
            framework: self.framework.get(),
        }
    }

    /// What is shown — an untracked read (for a projection run inside a
    /// reader that tracks the setting itself).
    pub(crate) fn shown_untracked(&self) -> LogShown {
        LogShown {
            motion: self.motion.peek(),
            framework: self.framework.peek(),
        }
    }
}

/// The live setting, created (both hidden) when nothing holds one.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn event_log_setting() -> Rc<EventLogSetting> {
    if let Some(existing) = LOG_SETTING.with(|weak| weak.borrow().upgrade()) {
        return existing;
    }
    let _guard = openapp_trace::DevToolsScopeGuard::new();
    let scope = SignalScope::new();
    let (motion, framework) = scope.run(|| (Signal::new(false), Signal::new(false)));
    let setting = Rc::new(EventLogSetting {
        motion,
        framework,
        _scope: scope,
    });
    LOG_SETTING.with(|weak| *weak.borrow_mut() = Rc::downgrade(&setting));
    setting
}

/// What is shown (a tracked read); nothing extra while nothing holds the
/// setting.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn event_log_shown() -> LogShown {
    LOG_SETTING
        .with(|weak| weak.borrow().upgrade())
        .map(|setting| setting.shown())
        .unwrap_or_default()
}

// ── The projection ──────────────────────────────────────────────────────────

fn field<'r>(record: &'r TraceRecord, key: &str) -> Option<&'r OwnedFieldValue> {
    record.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn field_u64(record: &TraceRecord, key: &str) -> Option<u64> {
    match field(record, key)? {
        OwnedFieldValue::U64(n) => Some(*n),
        OwnedFieldValue::I64(n) => u64::try_from(*n).ok(),
        _ => None,
    }
}

fn field_str<'r>(record: &'r TraceRecord, key: &str) -> Option<&'r str> {
    match field(record, key)? {
        OwnedFieldValue::Str(s) | OwnedFieldValue::Debug(s) => Some(s.as_str()),
        _ => None,
    }
}

/// Whether a source file is the framework's: inside an `openapp` /
/// `openapp-*` crate's `src/` (a workspace path, a git / registry checkout),
/// or the Rust standard library (`/rustc/<hash>/library/…`).
pub(crate) fn is_framework_site(file: &str) -> bool {
    let mut before = None;
    for (at, part) in file.split(['/', '\\']).enumerate() {
        if at < 2 && part == "rustc" {
            return true;
        }
        match before {
            Some("library") if matches!(part, "core" | "std" | "alloc") => return true,
            Some(dir) if part == "src" && (dir == "openapp" || dir.starts_with("openapp-")) => {
                return true;
            }
            _ => before = Some(part),
        }
    }
    false
}

/// Whether `record` is a `signal::set` whose write site is the framework's.
fn is_framework_write(record: &TraceRecord) -> bool {
    record.kind == TraceKind::Event
        && record.name == "signal::set"
        && field_str(record, "file").is_some_and(is_framework_site)
}

/// Whether the cell a framework write (`record`) went to is one the framework
/// minted (module docs). A cell whose mint site is no longer known counts by
/// its write site, so as the framework's.
fn is_framework_cell(record: &TraceRecord) -> bool {
    field_u64(record, "signal")
        .and_then(openapp_signals::SignalRuntime::mint_site)
        .is_none_or(|site| is_framework_site(site.file()))
}

fn is_motion_dispatch(record: &TraceRecord) -> bool {
    record.kind == TraceKind::Event
        && record.name == DISPATCH
        && field_str(record, "event_kind").is_some_and(|kind| MOTION_KINDS.contains(&kind))
}

/// The Event Log's records, oldest first, with their append identities — the
/// rows the log shows before its search box and the number the status bar
/// counts. See the module docs.
pub(crate) fn visible_records(
    sub: &DevToolsSubscriber,
    devtools_window: u64,
    shown: LogShown,
) -> impl Iterator<Item = (usize, &TraceRecord)> {
    sub.activity().entries().filter_map(move |entry| {
        let record = entry.record.as_ref();
        (entry.listed
            && record.origin_window.raw() != devtools_window
            && (shown.motion || !(entry.hover_repaint || entry.motion))
            && (shown.framework || !(entry.framework_write && is_framework_cell(record))))
        .then_some((entry.sequence, record))
    })
}

// ── D-15: what the Event Log and the Hit Test panes keep ───────────────────

/// Open dispatch spans tracked at once; past it (exits lost) the tracking
/// restarts rather than grow.
const OPEN_SPAN_LIMIT: usize = 4_096;
/// Widgets named at once; past it the index restarts rather than grow.
const NAME_LIMIT: usize = 65_536;

/// One kept record, with the ring's append identity.
#[derive(Clone)]
pub(crate) struct ActivityEntry {
    pub(crate) sequence: usize,
    pub(crate) record: Arc<TraceRecord>,
    /// A `runtime::mark_paint_dirty` that followed a motion dispatch of its
    /// window before that window's next frame: hover feedback.
    pub(crate) hover_repaint: bool,
    /// What the log's projection asks of every kept record on every read,
    /// answered once when the record arrives: whether the log could show it
    /// at all (an event some window emitted, not a `handled_by` companion),
    listed: bool,
    /// whether it is a pointer motion dispatch,
    motion: bool,
    /// and whether it is a signal write from the framework's own source.
    framework_write: bool,
}

/// What the ring says about one widget: its type and accessible name.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct WidgetName {
    type_name: Option<String>,
    label: Option<String>,
}

/// The records the Event Log and the Hit Test panes read, kept apart from
/// the ring (module docs, "Retention"). Fed every record the ring takes, by
/// [`DevToolsSubscriber`]. Each tier keeps up to the ring's configured
/// capacity: the foreground tier (what the log shows by default) fills only
/// as fast as people act; the background tier (pointer motion, the
/// framework's own signal writes — about 230 a second in an animating
/// widget-showcase) cannot evict it.
#[derive(Clone)]
pub(crate) struct Activity {
    /// Records kept per tier.
    capacity: usize,
    /// What the log shows by default, and the dispatch spans behind it.
    foreground: VecDeque<ActivityEntry>,
    /// Pointer motion, its hover repaints, and the framework's own signal
    /// writes — shown only on request, so kept in their own tier.
    background: VecDeque<ActivityEntry>,
    /// The kept dispatch and handle spans not yet exited.
    open: HashSet<SpanId>,
    /// Per window: whether its latest dispatch was pointer motion, with no
    /// frame started since.
    after_motion: HashMap<u64, bool>,
    /// `(window, widget)` → type and accessible name. Shared with snapshots.
    names: Arc<HashMap<(u64, u64), WidgetName>>,
}

/// Whether a dispatch span is pointer motion (its `kind` field).
fn is_motion_dispatch_span(record: &TraceRecord) -> bool {
    field_str(record, "kind")
        .is_some_and(|kind| matches!(kind, "mouse_move" | "mouse_enter" | "mouse_leave"))
}

impl Activity {
    /// Empty, keeping up to `capacity` records per tier.
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            foreground: VecDeque::new(),
            background: VecDeque::new(),
            open: HashSet::new(),
            after_motion: HashMap::new(),
            names: Arc::default(),
        }
    }

    /// Take note of `record`, the ring's append number `sequence`.
    pub(crate) fn note(&mut self, sequence: usize, record: &Arc<TraceRecord>) {
        let origin = record.origin_window.raw();
        self.note_name(origin, record);
        let mut hover_repaint = false;
        let keep = match record.kind {
            TraceKind::SpanEnter => {
                if record.name == "frame" {
                    self.after_motion.remove(&origin);
                }
                // A dispatch (not motion: a long wiggle must not evict a
                // click; the ring still holds recent motion), its phase
                // spans and the handle spans inside them.
                let inside = record
                    .parent
                    .is_some_and(|parent| self.open.contains(&parent));
                let keep = if record.name == "event::dispatch" {
                    !is_motion_dispatch_span(record)
                } else {
                    inside
                        && (record.name.starts_with("event::dispatch::")
                            || record.name == "widget::handle")
                };
                if keep {
                    if self.open.len() >= OPEN_SPAN_LIMIT {
                        self.open.clear();
                    }
                    self.open.extend(record.id);
                }
                keep
            }
            TraceKind::SpanExit => record.id.is_some_and(|id| self.open.remove(&id)),
            TraceKind::Event => {
                if record.name == DISPATCH {
                    self.after_motion.insert(origin, is_motion_dispatch(record));
                }
                if record.name == REPAINT {
                    hover_repaint = self.after_motion.get(&origin).copied().unwrap_or(false);
                }
                !super::subscriber::is_render_pipeline_instrumentation_name(&record.name)
            }
        };
        if !keep {
            return;
        }
        let motion = is_motion_dispatch(record);
        let framework_write = is_framework_write(record);
        let background = hover_repaint || motion || framework_write;
        let tier = if background {
            &mut self.background
        } else {
            &mut self.foreground
        };
        if tier.len() >= self.capacity {
            tier.pop_front();
        }
        tier.push_back(ActivityEntry {
            sequence,
            record: Arc::clone(record),
            hover_repaint,
            // No window is numbered 0, so the filter leaves none out here.
            listed: TraceFilter::UserEventsOnly { devtools_window: 0 }.matches(record)
                && record.name != HANDLED_BY,
            motion,
            framework_write,
        });
    }

    fn note_name(&mut self, origin: u64, record: &TraceRecord) {
        let Some(widget) = field_u64(record, "widget") else {
            return;
        };
        let type_name = field_str(record, "type_name").filter(|t| !t.is_empty());
        let label = field_str(record, "label").filter(|l| !l.is_empty());
        if type_name.is_none() && label.is_none() {
            return;
        }
        let key = (origin, widget);
        let unchanged = self.names.get(&key).is_some_and(|name| {
            type_name.is_none_or(|t| name.type_name.as_deref() == Some(t))
                && label.is_none_or(|l| name.label.as_deref() == Some(l))
        });
        if unchanged {
            return;
        }
        let names = Arc::make_mut(&mut self.names);
        if names.len() >= NAME_LIMIT && !names.contains_key(&key) {
            names.clear();
        }
        let entry = names.entry(key).or_default();
        if let Some(t) = type_name {
            entry.type_name = Some(t.to_string());
        }
        if let Some(l) = label {
            entry.label = Some(l.to_string());
        }
    }

    /// The ring folded another `mouse_move` into the record `sequence`:
    /// keep the same count.
    pub(crate) fn refold(&mut self, sequence: usize, folded: &Arc<TraceRecord>) {
        for tier in [&mut self.foreground, &mut self.background] {
            if let Some(entry) = tier.back_mut().filter(|e| e.sequence == sequence) {
                entry.record = Arc::clone(folded);
            }
        }
    }

    /// Forget everything (the log was cleared).
    pub(crate) fn clear(&mut self) {
        *self = Self::with_capacity(self.capacity);
    }

    /// The kept records, oldest first.
    pub(crate) fn entries(&self) -> impl Iterator<Item = &ActivityEntry> {
        self.entries_from(0)
    }

    /// The kept records from append number `sequence` on, oldest first.
    pub(crate) fn entries_from(&self, sequence: usize) -> impl Iterator<Item = &ActivityEntry> {
        let from = |tier: &VecDeque<ActivityEntry>| tier.partition_point(|e| e.sequence < sequence);
        let mut fore = self.foreground.range(from(&self.foreground)..).peekable();
        let mut back = self.background.range(from(&self.background)..).peekable();
        std::iter::from_fn(move || match (fore.peek(), back.peek()) {
            (Some(f), Some(b)) if b.sequence < f.sequence => back.next(),
            (Some(_), _) => fore.next(),
            (None, _) => back.next(),
        })
    }

    /// The kept record with append number `sequence`.
    pub(crate) fn record_at(&self, sequence: usize) -> Option<&TraceRecord> {
        [&self.foreground, &self.background]
            .into_iter()
            .find_map(|tier| {
                let i = tier.partition_point(|e| e.sequence < sequence);
                tier.get(i)
                    .filter(|e| e.sequence == sequence)
                    .map(|e| e.record.as_ref())
            })
    }

    /// The append number of the oldest kept record (`next` when none is).
    pub(crate) fn oldest_sequence(&self, next: usize) -> usize {
        let fore = self.foreground.front().map(|e| e.sequence);
        let back = self.background.front().map(|e| e.sequence);
        fore.into_iter().chain(back).min().unwrap_or(next)
    }

    /// The type and accessible name the ring gave widget `id` of window
    /// `origin`.
    fn name_of(&self, origin: u64, id: u64) -> WidgetName {
        self.names.get(&(origin, id)).cloned().unwrap_or_default()
    }
}

// ── Rows for people ─────────────────────────────────────────────────────────

/// Renders records of one ring as rows and export records.
pub(crate) struct RowContext<'a> {
    sub: &'a DevToolsSubscriber,
}

impl<'a> RowContext<'a> {
    pub(crate) fn new(sub: &'a DevToolsSubscriber) -> Self {
        Self { sub }
    }

    /// Milliseconds from the session start to `record`.
    fn t_ms(&self, record: &TraceRecord) -> f64 {
        record
            .wall_time_ns
            .saturating_sub(self.sub.session_start_ns()) as f64
            / 1e6
    }

    /// The row the Event Log shows for the record with identity `sequence`.
    pub(crate) fn row_text(&self, sequence: usize, record: &TraceRecord) -> String {
        format!(
            "{} ms  {}",
            time_column(self.t_ms(record)),
            self.summary(sequence, record)
        )
    }

    /// One structured JSON record (the Export button's unit): session time,
    /// kind, name, the human summary, and the fields as an object of typed
    /// values.
    pub(crate) fn export_record(&self, sequence: usize, record: &TraceRecord) -> String {
        let kind = match record.kind {
            TraceKind::SpanEnter => "SpanEnter",
            TraceKind::SpanExit => "SpanExit",
            TraceKind::Event => "Event",
        };
        let mut seen = Vec::new();
        let fields = record
            .fields
            .iter()
            .filter(|(k, _)| {
                let first = !seen.contains(k);
                seen.push(k.clone());
                first
            })
            .map(|(k, v)| format!("\"{}\":{}", json_escape(k), json_value(v)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"seq\":{sequence},\"t_ms\":{},\"kind\":\"{kind}\",\"name\":\"{}\",\"window\":{},\"summary\":\"{}\",\"fields\":{{{fields}}}}}",
            json_number(self.t_ms(record)),
            json_escape(&record.name),
            record.origin_window.raw(),
            json_escape(&self.summary(sequence, record)),
        )
    }

    fn summary(&self, sequence: usize, record: &TraceRecord) -> String {
        match record.name.as_str() {
            DISPATCH => self.input_summary(sequence, record),
            "signal::set" => self.signal_summary(record),
            REPAINT => format!("repaint {}", self.widget_ref(record, "widget")),
            HANDLED_BY => format!("claimed by {}", self.claimer(record)),
            _ => self.generic_summary(record),
        }
    }

    /// `input mouse_up → claimed by Button "Save"`: the event, the widget it
    /// hit, and which widget claimed it, that the runtime took the press
    /// (`→ pressed`: an unclaimed left press the runtime holds on the widget
    /// it hit until the release — its press state repaints that widget), or
    /// that nothing did (`→ not handled`).
    fn input_summary(&self, sequence: usize, record: &TraceRecord) -> String {
        let kind = field_str(record, "event_kind").unwrap_or("event");
        let mut text = format!("input {kind}");
        if let Some(n) = field_u64(record, "coalesced").filter(|n| *n > 1) {
            text.push_str(&format!(" ×{n}"));
        }
        let origin = record.origin_window;
        let mut dispatch = None;
        let mut target = None;
        let mut claimed = None;
        let mut ended = false;
        // The widgets this dispatch repainted (its press / focus arms) — a
        // press the runtime took repaints its target.
        let mut repainted = Vec::new();
        for next in self
            .sub
            .activity()
            .entries_from(sequence + 1)
            .take(DISPATCH_LOOKAHEAD)
            .map(|e| e.record.as_ref())
        {
            if next.origin_window != origin {
                continue;
            }
            if next.kind == TraceKind::Event && next.name == DISPATCH {
                break;
            }
            if next.kind == TraceKind::Event && next.name == REPAINT {
                repainted.extend(field_u64(next, "widget"));
                continue;
            }
            if ended {
                // Past the dispatch: only its repaints matter now.
                continue;
            }
            match dispatch {
                None if next.kind == TraceKind::SpanEnter && next.name == "event::dispatch" => {
                    dispatch = next.id;
                    target = field_u64(next, "target");
                }
                Some(span)
                    if next.kind == TraceKind::Event
                        && next.name == HANDLED_BY
                        && next.parent == Some(span) =>
                {
                    claimed = Some(next);
                    break;
                }
                Some(span) if next.kind == TraceKind::SpanExit && next.id == Some(span) => {
                    ended = true;
                }
                _ => {}
            }
        }
        let origin = origin.raw();
        let target_name = target.map(|id| self.widget_name(origin, id));
        match (claimed, target) {
            (Some(claim), _) => {
                let claimer = self.claimer(claim);
                match target_name {
                    Some(hit) if hit != claimer => {
                        text.push_str(&format!(" on {hit} → claimed by {claimer}"))
                    }
                    _ => text.push_str(&format!(" → claimed by {claimer}")),
                }
            }
            (None, Some(hit)) if ended => {
                let outcome = if kind == "mouse_down" && repainted.contains(&hit) {
                    "pressed"
                } else {
                    "not handled"
                };
                text.push_str(&format!(
                    " on {} → {outcome}",
                    target_name.unwrap_or_default()
                ));
            }
            (None, Some(_)) => text.push_str(&format!(" on {}", target_name.unwrap_or_default())),
            (None, None) => {}
        }
        text
    }

    /// The widget a `handled_by` companion names: its own `widget` /
    /// `type_name` / `label` fields, else the `widget::handle` span it points
    /// at.
    fn claimer(&self, claim: &TraceRecord) -> String {
        let origin = claim.origin_window.raw();
        if let Some(id) = field_u64(claim, "widget") {
            return self.widget_name(origin, id);
        }
        let span = field_u64(claim, "handled_by");
        let handle = self
            .sub
            .activity()
            .entries()
            .map(|e| e.record.as_ref())
            .find(|r| {
                r.kind == TraceKind::SpanEnter
                    && r.name == "widget::handle"
                    && r.id.map(|id| id.as_u64()) == span
            });
        match handle.and_then(|h| field_u64(h, "widget")) {
            Some(id) => self.widget_name(origin, id),
            None => "a widget".to_string(),
        }
    }

    /// `signal grid.rs:10 = true (was false) · set at src/grid.rs:42`.
    fn signal_summary(&self, record: &TraceRecord) -> String {
        let id = field_u64(record, "signal");
        let ident = match id.and_then(openapp_signals::SignalRuntime::mint_site) {
            Some(site) => format!("signal {}:{}", short_path(site.file()), site.line()),
            // The slot index (low 32 bits of the key), not the versioned key.
            None => id.map_or_else(
                || "signal".to_string(),
                |id| format!("signal #{}", id & 0xffff_ffff),
            ),
        };
        let value = |key| field(record, key).map(|v| self.human_value(v));
        let mut text = match (value("new"), value("prev")) {
            (Some(new), Some(prev)) => format!("{ident} = {new} (was {prev})"),
            (Some(new), None) => format!("{ident} = {new}"),
            _ => format!("{ident} written"),
        };
        if let (Some(file), Some(line)) = (field_str(record, "file"), field_u64(record, "line")) {
            text.push_str(&format!(" · set at {}:{line}", short_path(file)));
        }
        text
    }

    /// `name  key=value, …` — the source location of the emit is dropped
    /// (it is framework code), widget ids resolve to names.
    fn generic_summary(&self, record: &TraceRecord) -> String {
        let fields: Vec<String> = record
            .fields
            .iter()
            .filter(|(k, _)| !matches!(k.as_str(), "file" | "line" | "type_name" | "label"))
            .map(|(k, v)| match k.as_str() {
                "widget" | "target" => format!("{k}={}", self.widget_ref(record, k)),
                _ => format!("{k}={}", self.human_value(v)),
            })
            .collect();
        if fields.is_empty() {
            record.name.clone()
        } else {
            format!("{}  {}", record.name, fields.join(", "))
        }
    }

    /// The widget a record's `key` field names, by type and label.
    fn widget_ref(&self, record: &TraceRecord, key: &str) -> String {
        let Some(id) = field_u64(record, key) else {
            return "a widget".to_string();
        };
        let origin = record.origin_window.raw();
        // The record's own `type_name` (when it names this widget) wins.
        if key == "widget" {
            if let Some(type_name) = field_str(record, "type_name").filter(|t| !t.is_empty()) {
                let label = self.name_of(origin, id).label;
                return format_widget(type_name, label.as_deref(), id);
            }
        }
        self.widget_name(origin, id)
    }

    fn widget_name(&self, origin: u64, id: u64) -> String {
        let name = self.name_of(origin, id);
        match name.type_name {
            Some(type_name) => format_widget(&type_name, name.label.as_deref(), id),
            None => format!("widget #{id}"),
        }
    }

    fn name_of(&self, origin: u64, id: u64) -> WidgetName {
        self.sub.activity().name_of(origin, id)
    }

    fn human_value(&self, value: &OwnedFieldValue) -> String {
        match value {
            OwnedFieldValue::Debug(text) => self.human_debug(text),
            OwnedFieldValue::Str(text) => text.clone(),
            OwnedFieldValue::F64(n) => format!("{n}"),
            OwnedFieldValue::I64(n) => format!("{n}"),
            OwnedFieldValue::U64(n) => format!("{n}"),
            OwnedFieldValue::Bool(b) => format!("{b}"),
        }
    }

    /// A `Debug` rendering for people: `Some(x)` reads `x`, `None` reads
    /// `none`, and an `Instant { .. }` reads as a session time.
    fn human_debug(&self, text: &str) -> String {
        let mut text = text.trim();
        while let Some(inner) = text.strip_prefix("Some(").and_then(|t| t.strip_suffix(')')) {
            text = inner.trim();
        }
        if text == "None" {
            return "none".to_string();
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("Instant {") {
            out.push_str(&rest[..at]);
            let body_start = at + "Instant {".len();
            let Some(close) = rest[body_start..].find('}') else {
                rest = &rest[at..];
                break;
            };
            let body = &rest[body_start..body_start + close];
            match instant_trace_ns(body) {
                Some(ns) => {
                    let ms = (ns - i128::from(self.sub.session_start_ns())) as f64 / 1e6;
                    out.push_str(&format!("t={ms:.1} ms"));
                }
                None => out.push_str("an instant"),
            }
            rest = &rest[body_start + close + 1..];
        }
        out.push_str(rest);
        out
    }
}

/// A row's time, right-aligned in a nine-digit column. The pad is FIGURE
/// SPACE (U+2007, a digit's width), not an ASCII space: the rows are set in a
/// proportional font, where a space is narrower than a digit and `31.4 ms`
/// would start right of `694.1 ms`'s column.
fn time_column(ms: f64) -> String {
    let digits = format!("{ms:.1}");
    let pad = 9usize.saturating_sub(digits.chars().count());
    let mut column: String = std::iter::repeat_n('\u{2007}', pad).collect();
    column.push_str(&digits);
    column
}

fn format_widget(type_name: &str, label: Option<&str>, id: u64) -> String {
    match label {
        Some(label) => format!("{type_name} \"{label}\""),
        None => format!("{type_name} #{id}"),
    }
}

/// The last two components of a source path (`src/grid.rs`).
fn short_path(path: &str) -> &str {
    let mut cut = path.len();
    for _ in 0..2 {
        match path[..cut].rfind(['/', '\\']) {
            Some(i) => cut = i,
            None => return path,
        }
    }
    &path[cut + 1..]
}

/// Nanoseconds in an `Instant` `Debug` body: `tv_sec: S, tv_nsec: N`
/// (macOS, Linux) or `t: <Duration>` (Windows).
fn instant_body_ns(body: &str) -> Option<i128> {
    let number_after = |key: &str| -> Option<i128> {
        let at = body.find(key)? + key.len();
        let digits: String = body[at..]
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    };
    if let (Some(sec), Some(nsec)) = (number_after("tv_sec:"), number_after("tv_nsec:")) {
        return Some(sec * 1_000_000_000 + nsec);
    }
    let at = body.find("t:")? + 2;
    let duration = body[at..].trim().trim_end_matches(',').trim();
    let (number, unit) =
        duration.split_at(duration.find(|c: char| !(c.is_ascii_digit() || c == '.'))?);
    let value: f64 = number.parse().ok()?;
    let scale = match unit.trim() {
        "s" => 1e9,
        "ms" => 1e6,
        "µs" | "us" => 1e3,
        "ns" => 1.0,
        _ => return None,
    };
    Some((value * scale) as i128)
}

/// Place an `Instant` `Debug` body on the trace clock, by reading a fresh
/// `Instant` on both clocks.
fn instant_trace_ns(body: &str) -> Option<i128> {
    let value = instant_body_ns(body)?;
    let now = std::time::Instant::now();
    let now_debug = format!("{now:?}");
    let now_body = now_debug.strip_prefix("Instant {")?.strip_suffix('}')?;
    let now_ns = instant_body_ns(now_body)?;
    Some(i128::from(openapp_trace::__instant_ns(now)) - (now_ns - value))
}

use super::json_writer::{escaped as json_escape, number as json_number};
fn json_value(value: &OwnedFieldValue) -> String {
    let mut out = String::new();
    super::json_writer::value(value, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framework_sites_are_the_openapp_crates_and_the_standard_library() {
        for file in [
            "crates/openapp-widget/src/mount_bound.rs",
            "/Users/me/.cargo/git/checkouts/openapp-1/abc/crates/openapp-widgets/src/focus.rs",
            "/home/me/.cargo/registry/src/index/openapp-signals-0.2.0/src/lazy_event.rs",
            "crates/openapp/src/lib.rs",
            "/rustc/90b35a6239c3d8bdabc530a6a0816f7ff89a0aaf/library/core/src/ops/function.rs",
            "C:\\rustc\\abc\\library\\core\\src\\ops\\function.rs",
        ] {
            assert!(is_framework_site(file), "{file} is the framework's");
        }
        for file in [
            "src/grid.rs",
            "examples/ledger/src/grid.rs",
            "crates/openapp-devtools/tests/p4_8/d04_event_log_for_humans.rs",
            "/Users/me/Ledger/src/main.rs",
            "/Users/me/openapp-notes/notes.rs",
        ] {
            assert!(!is_framework_site(file), "{file} is the app's");
        }
    }

    #[test]
    fn row_times_pad_with_figure_spaces_to_one_column() {
        assert_eq!(
            time_column(31.42),
            "\u{2007}\u{2007}\u{2007}\u{2007}\u{2007}31.4"
        );
        assert_eq!(time_column(694.1), "\u{2007}\u{2007}\u{2007}\u{2007}694.1");
        assert_eq!(time_column(1_234_567.0), "1234567.0");
        assert_eq!(
            time_column(31.4).chars().count(),
            time_column(694.1).chars().count()
        );
    }

    #[test]
    fn short_path_keeps_the_last_two_components() {
        assert_eq!(short_path("examples/ledger/src/grid.rs"), "src/grid.rs");
        assert_eq!(short_path("grid.rs"), "grid.rs");
        assert_eq!(short_path("src/grid.rs"), "src/grid.rs");
    }

    #[test]
    fn instant_bodies_parse_on_every_platform_shape() {
        assert_eq!(
            instant_body_ns(" tv_sec: 5, tv_nsec: 7 "),
            Some(5_000_000_007)
        );
        assert_eq!(instant_body_ns(" t: 1.5s "), Some(1_500_000_000));
        assert_eq!(instant_body_ns(" t: 250ms "), Some(250_000_000));
        assert_eq!(instant_body_ns(" nothing "), None);
    }
}
