//! `ChromeJsonFileSubscriber` + [`install_chrome_json_file`] +
//! [`ChromeJsonFileHandle`] (RAII Drop): the Chrome trace-JSON file export.
//!
//! # What this module ships
//!
//! A [`Subscriber`](openapp_trace::Subscriber) that serializes the live trace
//! stream to **Chrome's Trace Event Format** — newline-delimited JSON, one
//! `TraceEvent` object per line, no enclosing array, no trailing comma — so
//! Perfetto / Speedscope / `chrome://tracing` can load the artifact directly.
//! CRATES.md L333: "If Perfetto can't load the output, the output is wrong."
//!
//! Records emit on:
//! - **`SpanExit`** — the matching buffered `SpanEnter` is collapsed into ONE
//!   `"X"` complete event carrying `ts` (µs) + `dur` (µs) + `id` (hex `SpanId`).
//! - **`Event`** — ONE `"i"` instant line (`ts`, no `dur`/`id`).
//!
//! `SpanEnter` is buffered per-`SpanId` until its matching `SpanExit` arrives.
//!
//! # Off-thread writer (cost posture / channel-poll)
//!
//! JSON serialization costs ~1µs per event. The main-thread `on_trace` body
//! only string-builds one line and pushes it onto a `std::sync::mpsc::Sender`;
//! a **background writer thread** owns a 64 KB `BufWriter` over the target file
//! (or stdout), drains the channel on a **100ms `recv_timeout` poll** (the
//! channel-poll shape), and flushes **every 100ms or on shutdown**. A
//! write/flush `io::Error` is logged via `log::warn!` (the production
//! `log` use that motivates the manifest dep) and the writer continues — a
//! failed trace write must NEVER panic the inspected app.
//!
//! # RAII (CRATES.md L303)
//!
//! [`ChromeJsonFileHandle`] owns the writer thread's `JoinHandle` + the channel
//! `Sender`. Its `Drop` (a) drops the `Sender` (signalling shutdown via channel
//! disconnect), and (b) joins the writer thread so the final 64 KB buffer is
//! **flushed to disk before the handle drops** — the artifact is COMPLETE at
//! the drop point, not merely on the next 100ms timer tick.
//!
//! # Composition ("install both")
//!
//! [`install_chrome_json_file`] installs the ChromeJson subscriber into the
//! single global trace slot via [`openapp_trace::set_subscriber`] and
//! **captures the prior subscriber** (the `Option` return). The ChromeJson
//! subscriber forwards each `Trace` to that prior subscriber FIRST, so
//! installing the file dump after `install_devtools` does NOT clobber the
//! in-window inspector — both sinks observe every frame.
//!
//! # `log` dependency choice (Step 2)
//!
//! `log` is added as a plain (un-gated) production dependency on
//! `openapp-devtools/Cargo.toml` (the framework already depends on `log`).
//! `log` is already in every
//! sibling crate's graph workspace-wide, so the un-gated form adds no new
//! transitive crate; the un-gated form matches the plain-dep documentation at
//! CRATES.md L315.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufWriter, Write as _};
use std::marker::PhantomData;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;
use std::time::Duration;

use super::redact::RedactedFieldValue;

use openapp_trace::{
    set_subscriber, take_subscriber_if_current, SpanId, Subscriber, SubscriberIdentity, Trace,
};

/// Flush cadence of the background writer ("flushed every 100ms or on
/// Drop"). Also the `recv_timeout` poll window — the channel-poll shape.
const FLUSH_INTERVAL: Duration = Duration::from_millis(100);

/// Writer `BufWriter` capacity ("writes through a 64 KB buffer").
const WRITE_BUFFER_BYTES: usize = 64 * 1024;

// ─── ChromeJsonFileSubscriber ───────────────────────────────────────────

/// A [`Subscriber`](openapp_trace::Subscriber) that serializes the trace
/// stream to Chrome's Trace Event Format and feeds it to a background writer
/// thread (one wire-format JSON line per record).
///
/// Construct + install via [`install_chrome_json_file`]; the returned
/// [`ChromeJsonFileHandle`] owns the writer thread and flushes on Drop.
///
/// # Wire format (committed)
///
/// Newline-delimited JSON, one `TraceEvent` object per line, no enclosing
/// array, no trailing comma. Fields: `name` / `cat` / `ph` / `ts` (µs) / `dur`
/// (µs, `"X"` only) / `pid:1` / `tid:1` / `args` / `id` (hex `SpanId`, `"X"`
/// only). `SpanEnter`+`SpanExit` collapse to one `"X"` complete event; `Event`
/// becomes an `"i"` instant.
#[must_use = "Dropping this tracing owner removes or restores its subscriber; retain it for the tracing session"]
pub struct ChromeJsonFileSubscriber {
    /// Buffered open spans, keyed by `SpanId`. An entry is inserted on
    /// `SpanEnter` and popped on the matching `SpanExit` to form one `"X"`
    /// complete event. Spans never closed (no matching exit) are simply
    /// dropped — the inspected app may exit mid-span.
    open_spans: HashMap<SpanId, OpenSpan>,
    /// Channel to the background writer thread. Each `on_trace` pushes the
    /// rendered JSON line (no trailing newline; the writer appends `\n`).
    lifecycle: Arc<FileSinkLifecycle>,
    /// The prior subscriber displaced from the global slot at install time.
    /// Each `Trace` is forwarded here FIRST so the ChromeJson dump composes
    /// with (rather than clobbers) an installed DevTools/other subscriber
    /// (the "install both" composition).
    prior: Option<Box<dyn Subscriber + Send>>,
}

// One lifecycle is shared by the owner and its possibly displaced subscriber.
// Retiring a non-current sink disconnects its writer while its prior-forwarding
// chain remains intact. No Subscriber trait extension is needed.
struct FileSinkLifecycle {
    sender: Mutex<Option<Sender<String>>>,
    retired: AtomicBool,
}
impl FileSinkLifecycle {
    fn retire(&self) {
        self.retired.store(true, Ordering::Release);
        self.sender.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}
#[cfg(any(test, feature = "__test-support"))]
static JOINED_WRITERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// One buffered `SpanEnter`, retained until its `SpanExit` collapses it into a
/// `"X"` complete event.
struct OpenSpan {
    name: &'static str,
    /// Span-entry wall clock (ns); divided to µs for the `ts` field.
    wall_time_ns: u64,
    /// Pre-rendered `args` object body (JSON, including the surrounding
    /// braces) captured at `SpanEnter` time — the borrowed `fields` slice
    /// lives only on the emitter's stack, so we serialize it immediately.
    args_json: String,
}

impl ChromeJsonFileSubscriber {
    fn new(lifecycle: Arc<FileSinkLifecycle>, prior: Option<Box<dyn Subscriber + Send>>) -> Self {
        Self {
            open_spans: HashMap::new(),
            lifecycle,
            prior,
        }
    }

    /// Push one rendered line to the writer thread. A send failure means the
    /// writer thread has gone (e.g. it panicked); we drop the line silently —
    /// a dead trace sink must never panic the inspected app.
    fn emit_line(&self, line: String) {
        if let Some(sender) = self
            .lifecycle
            .sender
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = sender.send(line);
        }
    }
}

impl Subscriber for ChromeJsonFileSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        if self.lifecycle.retired.load(Ordering::Acquire) {
            if let Some(prior) = self.prior.as_mut() {
                prior.on_trace(trace);
            }
            return;
        }
        // Every sink, including the displaced subscriber, reads the same redacted
        // view. Capture Debug once, before changing any retained sink state.
        match trace {
            Trace::SpanEnter {
                id,
                parent,
                name,
                fields,
                wall_time_ns,
            } => {
                let fields: Vec<_> = fields
                    .iter()
                    .map(|(key, value)| (*key, RedactedFieldValue::from_borrowed(key, value)))
                    .collect();
                let args_json = render_args(&fields);
                self.open_spans.insert(
                    id,
                    OpenSpan {
                        name,
                        wall_time_ns,
                        args_json,
                    },
                );
                if let Some(prior) = self.prior.as_mut() {
                    let borrowed: Vec<_> = fields
                        .iter()
                        .map(|(key, value)| (*key, value.borrowed()))
                        .collect();
                    prior.on_trace(Trace::SpanEnter {
                        id,
                        parent,
                        name,
                        fields: &borrowed,
                        wall_time_ns,
                    });
                }
            }
            Trace::SpanExit { id, duration_ns } => {
                if let Some(open) = self.open_spans.remove(&id) {
                    let line = render_complete_event(&open, id, duration_ns);
                    self.emit_line(line);
                }
                if let Some(prior) = self.prior.as_mut() {
                    prior.on_trace(Trace::SpanExit { id, duration_ns });
                }
            }
            Trace::Event {
                name,
                parent,
                fields,
                wall_time_ns,
            } => {
                let fields: Vec<_> = fields
                    .iter()
                    .map(|(key, value)| (*key, RedactedFieldValue::from_borrowed(key, value)))
                    .collect();
                let line = render_instant_event(name, &fields, wall_time_ns);
                self.emit_line(line);
                if let Some(prior) = self.prior.as_mut() {
                    let borrowed: Vec<_> = fields
                        .iter()
                        .map(|(key, value)| (*key, value.borrowed()))
                        .collect();
                    prior.on_trace(Trace::Event {
                        name,
                        parent,
                        fields: &borrowed,
                        wall_time_ns,
                    });
                }
            }
        }
    }
}

impl Drop for ChromeJsonFileSubscriber {
    fn drop(&mut self) {
        self.lifecycle.retire();
        // Only an emptied slot (the identity-checked owner removal / explicit
        // clear) restores prior. An externally installed newer sink remains
        // untouched.
        if !openapp_trace::is_active() {
            if let Some(prior) = self.prior.take() {
                drop(set_subscriber(prior));
            }
        }
        // Without a trait downcast, retired file subscribers remain bounded
        // forwarding hops, as the coordinator ruling permits.
    }
}

// ─── Wire-format serialization (§15.4) ──────────────────────────────────

/// Derive the `cat` field from the trace name prefix per the
/// wire-format table. **Total over all prefixes** (incl. the
/// `async::*` family and any future prefix): an unlisted prefix falls through
/// to the default `"runtime"` — it never panics.
fn category_for(name: &str) -> &'static str {
    // The family is keyed on the segment before the first `::` (or the whole
    // name when there is no `::`).
    let prefix = name.split("::").next().unwrap_or(name);
    match prefix {
        // "runtime": the core render/dispatch families. The bare-name `frame`
        // span also lands here (its prefix is the whole word "frame").
        "frame" | "signal" | "paint" | "layout" | "accesskit" | "widget" | "event" | "drag" => {
            "runtime"
        }
        // "animation": animation::tick + ime::compose.
        "animation" => "animation",
        // "system": wake::next + ime::set_cursor_area.
        "wake" => "system",
        // `ime::*` splits across animation (compose) and system
        // (set_cursor_area) per the §15.4 table; disambiguate on the full
        // second segment.
        "ime" => match name {
            "ime::compose" => "animation",
            "ime::set_cursor_area" => "system",
            _ => "runtime",
        },
        // Default — total over `async::*` and every future/unlisted prefix
        // (D3: never panic on an unlisted prefix).
        _ => "runtime",
    }
}

/// Escape a string for embedding inside a JSON double-quoted string.
use super::json_writer::escape as json_escape;
fn render_field_value(v: &RedactedFieldValue, out: &mut String) {
    super::json_writer::value(v.as_owned(), out);
}

/// Render the `args` object body — the `{ "k": v, ... }` JSON object built
/// from the borrowed `fields` slice. Always a well-formed object (possibly
/// empty `{}`) so every record carries an `args` key.
fn render_args(fields: &[(&'static str, RedactedFieldValue)]) -> String {
    let mut out = String::from("{");
    for (i, (k, v)) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        json_escape(k, &mut out);
        out.push_str("\":");
        render_field_value(v, &mut out);
    }
    out.push('}');
    out
}

/// Serialize a collapsed span (`SpanEnter`+`SpanExit`) to ONE `"X"`
/// complete-event line (no trailing newline; the writer appends it).
fn render_complete_event(open: &OpenSpan, id: SpanId, duration_ns: u64) -> String {
    let mut line = String::with_capacity(128);
    line.push_str("{\"name\":\"");
    json_escape(open.name, &mut line);
    line.push_str("\",\"cat\":\"");
    line.push_str(category_for(open.name));
    line.push_str("\",\"ph\":\"X\",\"ts\":");
    let _ = write!(line, "{}", open.wall_time_ns / 1000);
    line.push_str(",\"dur\":");
    let _ = write!(line, "{}", duration_ns / 1000);
    line.push_str(",\"pid\":1,\"tid\":1,\"id\":\"0x");
    let _ = write!(line, "{:x}", id.as_u64());
    line.push_str("\",\"args\":");
    line.push_str(&open.args_json);
    line.push('}');
    line
}

/// Serialize an `Event` to ONE `"i"` instant-event line (no `dur`/`id`; no
/// trailing newline).
fn render_instant_event(
    name: &str,
    fields: &[(&'static str, RedactedFieldValue)],
    wall_time_ns: u64,
) -> String {
    let mut line = String::with_capacity(128);
    line.push_str("{\"name\":\"");
    json_escape(name, &mut line);
    line.push_str("\",\"cat\":\"");
    line.push_str(category_for(name));
    line.push_str("\",\"ph\":\"i\",\"ts\":");
    let _ = write!(line, "{}", wall_time_ns / 1000);
    line.push_str(",\"pid\":1,\"tid\":1,\"args\":");
    line.push_str(&render_args(fields));
    line.push('}');
    line
}

// ─── Background writer thread (§13.3 channel-poll, §15.4 64 KB / 100ms) ──

/// The write target: a real file, or process stdout when the path is `"-"`.
enum WriteTarget {
    File(std::fs::File),
    Stdout,
}

impl io::Write for WriteTarget {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            WriteTarget::File(f) => f.write(buf),
            WriteTarget::Stdout => io::stdout().write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            WriteTarget::File(f) => f.flush(),
            WriteTarget::Stdout => io::stdout().flush(),
        }
    }
}

/// The writer loop: drain `rx` on a 100ms `recv_timeout` poll, flushing the
/// 64 KB `BufWriter` every interval and on shutdown (channel disconnect). A
/// write/flush `io::Error` is logged via `log::warn!` and swallowed so a
/// failing sink never panics the inspected app.
fn writer_loop(rx: Receiver<String>, target: WriteTarget) {
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER_BYTES, target);
    loop {
        match rx.recv_timeout(FLUSH_INTERVAL) {
            Ok(line) => {
                if let Err(e) = writeln!(writer, "{line}") {
                    log::warn!("ChromeJsonFileSubscriber: trace write failed: {e}");
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // 100ms cadence flush — make buffered records visible on disk
                // even while the inspected app keeps running.
                if let Err(e) = writer.flush() {
                    log::warn!("ChromeJsonFileSubscriber: periodic flush failed: {e}");
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                // Shutdown: the handle dropped the Sender. Drain any records
                // that raced in before the disconnect, then final-flush and
                // exit so the on-disk artifact is COMPLETE (the RAII contract
                // the handle's Drop joins on).
                while let Ok(line) = rx.try_recv() {
                    if let Err(e) = writeln!(writer, "{line}") {
                        log::warn!("ChromeJsonFileSubscriber: trace write failed: {e}");
                    }
                }
                if let Err(e) = writer.flush() {
                    log::warn!("ChromeJsonFileSubscriber: final flush failed: {e}");
                }
                return;
            }
        }
    }
}

// ─── install_chrome_json_file + ChromeJsonFileHandle ────────────────────

/// Install the Chrome JSON file subscriber. `path` can be a file or `-` for
/// stdout. Buffered (64 KB) and flushed every 100ms or on Drop by a background
/// thread fed via channel-poll.
///
/// Returns a [`ChromeJsonFileHandle`]; **keep it alive** for as long as you
/// want the dump running. Dropping it stops the writer thread and flushes the
/// buffer to disk (the RAII stop+flush contract).
///
/// # Composition ("install both")
///
/// The prior subscriber (e.g. an installed `install_devtools` inspector) is
/// captured and each `Trace` is forwarded to it, so installing the file dump
/// does NOT clobber the in-window inspector — both sinks observe every record.
///
/// # Failure posture
///
/// If the file cannot be opened, the subscriber routes to stdout rather than
/// panicking (a `log::warn!` records the fallback) — a tracing sink must never
/// abort the inspected app.
pub fn install_chrome_json_file<P: AsRef<Path>>(path: P) -> ChromeJsonFileHandle {
    let path = path.as_ref();
    let target = if path.as_os_str() == "-" {
        WriteTarget::Stdout
    } else {
        match std::fs::File::create(path) {
            Ok(f) => WriteTarget::File(f),
            Err(e) => {
                log::warn!(
                    "install_chrome_json_file: could not create {}: {e}; routing to stdout",
                    path.display()
                );
                WriteTarget::Stdout
            }
        }
    };

    let (tx, rx) = mpsc::channel::<String>();
    let join = std::thread::Builder::new()
        .name("openapp-chrome-json-writer".into())
        .spawn(move || writer_loop(rx, target))
        .expect("failed to spawn ChromeJson writer thread");

    // §15.6 "install both": capture the prior subscriber BEFORE installing the
    // real one so we can forward to it. `set_subscriber` returns the displaced
    // occupant; install a throwaway no-op to extract it, then install our real
    // subscriber holding `prior`. All slot access is single-threaded (ARCH
    // §15.2), so no `dispatch` races these two swaps; the no-op is never the
    // live subscriber for any emit.
    let prior = set_subscriber(Box::new(NullForward));
    let lifecycle = Arc::new(FileSinkLifecycle {
        sender: Mutex::new(Some(tx)),
        retired: AtomicBool::new(false),
    });
    let subscriber = Box::new(ChromeJsonFileSubscriber::new(lifecycle.clone(), prior));
    let identity = SubscriberIdentity::of(subscriber.as_ref());
    let _null = set_subscriber(subscriber);

    ChromeJsonFileHandle {
        writer: Some(join),
        identity,
        lifecycle,
        _install_thread: PhantomData,
    }
}

/// A no-op placeholder briefly installed during the install-then-attach-prior
/// swap in [`install_chrome_json_file`]. It is never the live subscriber by
/// the time the function returns.
struct NullForward;
impl Subscriber for NullForward {
    fn on_trace(&mut self, _trace: Trace<'_>) {}
}

/// RAII handle for an installed Chrome JSON file dump. Holds the background
/// writer thread; its `Drop` stops the writer (drops the channel `Sender` by
/// way of the subscriber being torn down) and joins the thread so the final
/// 64 KB buffer is flushed before the handle drops (CRATES.md L303).
#[must_use = "Dropping this tracing owner removes or restores its subscriber; retain it for the tracing session"]
pub struct ChromeJsonFileHandle {
    /// The writer thread's join handle. `None` after Drop has joined it.
    writer: Option<JoinHandle<()>>,
    identity: SubscriberIdentity,
    lifecycle: Arc<FileSinkLifecycle>,
    _install_thread: PhantomData<*const ()>,
}
impl ChromeJsonFileHandle {
    /// Test-only observation of successful writer joins, across both drop paths.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn joined_writer_count_for_test() -> u64 {
        JOINED_WRITERS.load(Ordering::Acquire)
    }
}

impl Drop for ChromeJsonFileHandle {
    fn drop(&mut self) {
        // A subscriber already destroyed by an external replacement retired
        // this lifecycle; its stale address must never remove a new occupant.
        if !self.lifecycle.retired.load(Ordering::Acquire) {
            drop(take_subscriber_if_current(self.identity));
        }
        self.lifecycle.retire(); // also disconnect when retained inside a newer prior
        if let Some(join) = self.writer.take() {
            let joined = join.join().is_ok();
            #[cfg(any(test, feature = "__test-support"))]
            if joined {
                JOINED_WRITERS.fetch_add(1, Ordering::Release);
            }
            #[cfg(not(any(test, feature = "__test-support")))]
            let _ = joined;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/p4_7/lower_crates_l4_export_parity.rs"]
mod lower_crates_tests;
