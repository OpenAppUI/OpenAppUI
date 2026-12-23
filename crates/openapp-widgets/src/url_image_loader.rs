//! Async URL image loader substrate — an [`ImageHash`]-keyed **bounded**
//! registry mapping an [`ImageSource`] to an owning
//! [`Signal<UrlImageState>`] handle, plus the worker-offload kick that
//! fetches the encoded bytes off the main thread and decodes them **on the main
//! thread at arrival**.
//!
//! The registry, the state enum, and the kick/arrive/decode pipeline live here;
//! the `Image` / `Avatar` `Url` paint paths read [`url_image_state`] each frame.
//!
//! # The pattern
//!
//! The shape: *"`ImageSource::Url` loader — fetch bytes on
//! the worker, decode on the MAIN thread (skia handles are `!Send`), publish
//! through a Signal (the spell-check-worker / asset-hot-reload pattern)."* This
//! module is a faithful re-instantiation of the two in-tree precedents:
//!
//! - `openapp-text`'s spell-check worker (`spawn_blocking` → `main_thread_post`,
//!   where **no `Signal` crosses** — only `Send` values ride the marshaled
//!   closure), and
//! - `openapp-style`'s asset hot-reload pump ("the channel carries **bytes**,
//!   decode on the main thread because the `!Send` skia handle cannot cross").
//!
//! # Threading + `!Send`
//!
//! The registry is a main-thread `thread_local!` because every value is a
//! `Signal<UrlImageState>` (main-thread-pinned, `!Send`) and one of the states
//! carries an [`openapp_paint::Image`] (a `!Send` skia handle). A worker fetches
//! only `Send` bytes; the marshaled closure carries `Send` values home (the
//! `[u8; 32]` key + a `Result<Vec<u8>, String>`); the decode + the keyed
//! `Signal::set` run on the main thread inside `arrive`.
//!
//! # Lifetime: reclaimable cells + a byte budget (signals-v2)
//!
//! Each entry's cell is minted via plain [`Signal::new`]; under the V2 token
//! model the OWNING HANDLE stored in the entry is the reclaim anchor: the
//! registry is the SOLE retainer of the cell (avatar.rs / image.rs re-resolve
//! by key inline in paint and hold no `Signal` field), so removing the entry
//! from the map drops the last handle and reclaims the cell (deferred to the
//! end of the next `SignalRuntime::flush`) — no immortal per-URL leak.
//!
//! The registry is bounded by a **decoded-byte budget**
//! ([`URL_IMAGE_DEFAULT_BYTE_BUDGET`], default 64 MiB), NOT an entry count
//! (owner amendment A2 — the memory guarantee is a number the owner picks, not a
//! function of image dimensions). After every insert and every
//! transition-to-`Ready`, `evict_to_budget` drops the least-recently-touched
//! **evictable** entries until the total decoded footprint is within budget.
//!
//! ## Eviction predicate (deterministic, refetch-free on the automatic path)
//!
//! An entry is AUTO-evictable iff it has **zero widget subscribers**
//! ([`SignalRuntime::signal_widget_subscriber_count`] `== 0`) **and** is not a
//! genuinely in-flight fetch (`in_flight` is `None`). Because a terminal `Ready`/`Failed`
//! entry always carries `in_flight: None` (both are set together in
//! `arrive`), this is exactly the amendment's *"zero-widget-subscriber AND
//! (terminal OR not in flight)"* with the redundant `terminal` disjunct folded out.
//! Consequences:
//!
//! - a live-subscribed entry (a painting widget holds the signal-side edge) is
//!   NEVER auto-evicted — no freeze, no refetch, no thrash;
//! - genuinely in-flight `Loading` entries are exempt so fetched bytes are never
//!   wasted;
//! - dead terminal entries and never-kicked `Loading` entries (spawner-absent /
//!   non-`Url` sources, for which `spawn_kick` returns `false`) age out.
//!
//! The registry is therefore soft-bounded by the live working set plus a budget
//! of dead decoded bytes.
//!
//! ## SET-THEN-DROP (the eviction procedure)
//!
//! Per victim, OUTSIDE the registry borrow: (1) remove the entry into a `Vec`
//! inside the borrow, then release it — so the large `Ready(Image)` payload
//! `Drop` and the `set`-time subscriber enqueue never run under the registry
//! `RefCell`; (2) `sig.set(Loading)` — synchronously enqueues any
//! subscribers onto `PENDING_WIDGET_DIRTY` (propagation runs at `set` time,
//! after the graph borrow releases) and drops the decoded payload; (3) drop the
//! owning handle — the last-handle drop reclaims the cell (deferred to the end
//! of the next `SignalRuntime::flush`). Graveyard reclaim never touches
//! `PENDING_WIDGET_DIRTY`, so a subscriber woken in step (2) survives the
//! reclaim and self-heals on repaint (re-resolve → re-mint → re-kick; one fetch
//! round-trip). The automatic path only ever evicts zero-subscriber entries, so
//! step (2) is a no-op wake there; it earns its keep on the EXPLICIT
//! [`url_image_evict`] / [`url_image_clear`] APIs, whose whole point is to evict
//! live entries.
//!
//! # Where the decoded pixels are actually freed (A2 verification)
//!
//! The registry's byte budget bounds THE REGISTRY's retention of decoded bytes.
//! It is **not** the sole owner of the pixels once a widget has painted: the
//! `Avatar`/`Image` `Url` paint paths draw through
//! [`openapp_paint::Painter::draw_image_cached`], whose per-window
//! [`openapp_paint::ImageCache`] (an LRU bounded independently at
//! [`DEFAULT_IMAGE_CACHE_BUDGET_BYTES`](openapp_paint::DEFAULT_IMAGE_CACHE_BUDGET_BYTES) = 256 MiB per window) stores a **clone**
//! of the decoded [`openapp_paint::Image`] on first paint. An
//! [`openapp_paint::Image`] wraps a refcounted `skia_safe::Image` handle, so a
//! clone shares the same pixel allocation; the pixels are freed only when the
//! LAST reference drops. Thus, for an image a widget has painted, the true
//! freeing point is when BOTH (a) the registry entry is disposed (this module)
//! AND (b) the per-window `ImageCache` evicts that key (its own 256-entry LRU)
//! or the owning `WindowPainterState` drops. Evicting a registry entry drops the
//! registry's reference deterministically and unblocks (a); the paint-side cache
//! bounds (b) on its own. There is no THIRD retainer: neither `Avatar` nor
//! `Image` holds a `Signal` field or a decoded-`Image` field across frames.
//!
//! # No per-frame decode
//!
//! Decode happens EXACTLY ONCE, in `arrive`, at byte arrival, on the main
//! thread. Thereafter the state holds a ready [`openapp_paint::Image`] handle;
//! paint frames read the state and draw the handle — they never re-decode.
//!
//! # Contract: [`url_image_state`] is a PAINT-read surface
//!
//! [`url_image_state`] returns the CURRENT [`UrlImageState`] by value; the
//! internal `.get()` under a widget paint's tracking scope IS the subscription
//! mechanism (unchanged). No bare `Signal<UrlImageState>` escapes the module, so
//! no stashed handle clone can co-own a cell past its eviction and defeat the
//! byte budget (the stale-retainer class is removed structurally). Calling [`url_image_state`]
//! inside a `computed`/`derived` body is UNSUPPORTED: a computation dependency
//! is invisible to the widget-subscriber eviction predicate, so eviction would
//! strand the memo. No in-tree computed consumer exists; re-dirtying computation
//! subscribers before dispose would be needed if one ever appears.

use std::cell::RefCell;
use std::collections::HashMap;

use openapp_paint::{Image, ImageHash, ImageSource};
use openapp_signals::{Signal, SignalRuntime};

/// Default decoded-byte budget for the registry: **64 MiB** of decoded RGBA
/// pixels held across all entries (owner amendment A2). Overridable in tests via
/// `set_byte_budget_for_test`. This bounds the registry's retention only; the
/// per-window paint cache bounds painted pixels separately (see the module doc's
/// A2 verification section).
pub const URL_IMAGE_DEFAULT_BYTE_BUDGET: usize = 64 * 1024 * 1024;

/// Nominal per-entry cost floor toward the byte budget (**4 KiB**).
///
/// A `Loading` or `Failed` entry decodes to **zero** pixels
/// (`UrlImageState::decoded_bytes` returns `0`), yet it is NOT free: it owns a
/// live `DisposableSignal` cell (in the signal graph), its `Entry`, and a
/// `HashMap` slot. Charging each entry `max(decoded_bytes, FLOOR)` toward the
/// budget makes that real cost honest, so unboundedly many *distinct* FAILED (or
/// never-kicked) URLs create genuine budget pressure and trip eviction — without
/// the floor a stream of distinct failing URLs each reports 0 bytes, the total
/// never rises, and the registry grows without bound (a counterexample to
/// the no-unbounded-leaks guarantee). The 4 KiB figure is a small constant chosen
/// to dominate the fixed per-entry overhead while staying negligible against any
/// real decoded image under the 64 MiB default budget.
pub const URL_IMAGE_ENTRY_COST_FLOOR: usize = 4096;

/// Bound on the AUTO-eviction exemption an *in-flight* entry enjoys,
/// measured in `Registry::clock` ticks of registry activity since the entry
/// was last touched.
///
/// An in-flight entry is normally exempt from auto eviction so a live fetch's
/// bytes are not thrown away mid-transfer. But if `arrive` NEVER runs — a
/// worker that hangs with no `Request::timeout`, or a spawner torn down before
/// it drives the arrival — that exemption would be PERMANENT and the entry would
/// pin its cell forever. This bounds it: once an in-flight entry has aged past
/// this many clock ticks without resolving (each new request/transition bumps
/// the clock, so age accrues precisely as new work pushes budget pressure), it
/// rejoins the eviction-eligible set under the SAME zero-subscriber predicate.
///
/// **`openapp_net` timeout interaction:** in normal operation `Request::timeout`
/// guarantees every fetch resolves — success or a
/// transport error — within the timeout, so `arrive` fires and clears
/// `in_flight` long before this age is reached. The aged-out path is a backstop
/// for the pathological no-timeout hang, never the steady-state path. Evicting a
/// still-hung entry is safe: a late `arrive` for the (now absent) key is a
/// strict no-op (REORDER), and a still-subscribed widget self-heals on its next
/// paint (re-mint + re-kick).
pub const URL_IMAGE_IN_FLIGHT_EVICT_AGE: u64 = 256;

/// The published state of one keyed URL image load.
///
/// `Debug` is REQUIRED: the loader always publishes via `Signal::set`, whose
/// value-carrying inherent form is selected only when the payload is
/// `Debug`. [`openapp_paint::Image`] and `String` are both `Debug`, so the
/// derive holds; `Clone` backs `Signal::get`.
#[derive(Clone, Debug)]
pub enum UrlImageState {
    /// Not yet resolved — a widget paints its loading fallback (Avatar:
    /// deterministic-color + initials; Image: no-op surface). This is ALSO the
    /// spawner-absent synchronous fallback state.
    Loading,
    /// Decoded and ready to paint. Carries the main-thread-decoded handle.
    Ready(Image),
    /// Terminal failure — a transport error, a non-2xx HTTP status, or a decode
    /// failure. Carries a human string (never a foreign `NetError`), which keeps
    /// the widget layer free of net's error type and collapses the two failure
    /// domains a widget treats identically. A widget paints the same fallback as
    /// [`UrlImageState::Loading`].
    Failed(String),
}

impl UrlImageState {
    /// Approximate decoded-byte footprint of this state — `width * height * 4`
    /// (RGBA) for [`UrlImageState::Ready`], `0` for `Loading`/`Failed`.
    ///
    /// The `w * h * 4` figure is the same approximation
    /// [`Image::from_encoded_bytes_capped`] uses for its decoded-size cap; it is
    /// exact for any real decoded image (a placeholder / undecoded surface
    /// reports `0`, correctly contributing nothing to the budget).
    fn decoded_bytes(&self) -> usize {
        match self {
            UrlImageState::Ready(img) => (img.width() as usize)
                .saturating_mul(img.height() as usize)
                .saturating_mul(4),
            UrlImageState::Loading | UrlImageState::Failed(_) => 0,
        }
    }
}

/// One registry entry: the owning handle for the cell, plus the eviction
/// bookkeeping.
/// Keeps a currently bound reactive image live without registering stale
/// widget subscriptions on every source it previously displayed.
pub(crate) struct UrlImageLease {
    _live: std::rc::Rc<()>,
}

struct Entry {
    live_readers: std::rc::Rc<()>,
    /// The sole owning handle of the backing cell. Dropping it (map removal on
    /// eviction, or process teardown) reclaims the cell.
    signal: Signal<UrlImageState>,
    /// Monotone recency stamp (from [`Registry::clock`]) bumped on every
    /// request and every state transition — the min-`last_touch` entry is the
    /// eviction victim.
    last_touch: u64,
    /// The fetch this entry waits for ([`spawn_kick`]), until [`arrive`]
    /// resolves it; the result of any other fetch is not this entry's. An
    /// in-flight entry is exempt from AUTO eviction so fetched bytes are not
    /// wasted. `None` for terminal (`Ready`/`Failed`) entries and for
    /// never-kicked `Loading` entries (spawner-absent / non-`Url`).
    in_flight: Option<u64>,
    /// Cached decoded footprint of the entry's current state
    /// ([`UrlImageState::decoded_bytes`]). Maintained at every transition so the
    /// budget total is a pure map fold with no signal reads.
    bytes: usize,
}

/// The bounded registry.
struct Registry {
    map: HashMap<ImageHash, Entry>,
    /// Monotone recency clock; incremented on every touch, stamped into
    /// [`Entry::last_touch`].
    clock: u64,
    /// Fetches started so far. A key can have several running at once (a
    /// reload starts one while an older one runs), told apart by this number.
    fetches: u64,
    /// Decoded-byte budget; eviction drives the total under this.
    byte_budget: usize,
}

impl Default for Registry {
    fn default() -> Self {
        Registry {
            map: HashMap::new(),
            clock: 0,
            fetches: 0,
            byte_budget: URL_IMAGE_DEFAULT_BYTE_BUDGET,
        }
    }
}

thread_local! {
    /// Main-thread bounded registry: one owning `Signal` handle per
    /// distinct source content hash, byte-budget-bounded. `thread_local!` (not a
    /// `Mutex`-guarded global) because the values are `!Send` `Signal`s that
    /// cannot satisfy the `Send` a global `Mutex` would demand. Read/written
    /// only on the main thread.
    static URL_IMAGE_REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
}

/// Return the `Signal<UrlImageState>` for `src`, kicking exactly one fetch the
/// first time a given key is requested. INTERNAL — no bare `Signal` escapes the
/// module (see [`url_image_state`], the public paint-read surface).
///
/// Dedup is map presence: because the registry is single-threaded, "insert the
/// entry" and "kick the fetch" happen with no interleaving, so a present key
/// means the fetch was already kicked. A present key also bumps `last_touch`
/// (recency for eviction ordering).
fn signal_for(src: &ImageSource) -> Signal<UrlImageState> {
    let signal = source_entry(src, false).0;
    request_url_image(src);
    signal
}

#[cfg_attr(debug_assertions, inline(never))]
fn source_entry(src: &ImageSource, retain: bool) -> (Signal<UrlImageState>, Option<UrlImageLease>) {
    let key = ImageHash::from_source(src);
    // DEDUP: a present key was already minted-and-kicked; return its Signal and
    // bump its recency stamp.
    if let Some(sig) = URL_IMAGE_REGISTRY.with(|r| {
        let mut reg = r.borrow_mut();
        reg.clock += 1;
        let now = reg.clock;
        reg.map.get_mut(&key).map(|entry| {
            entry.last_touch = now;
            (
                entry.signal.clone(),
                retain.then(|| UrlImageLease {
                    _live: entry.live_readers.clone(),
                }),
            )
        })
    }) {
        return sig;
    }
    // First request for this key: mint a RECLAIMABLE Loading cell (the registry
    // entry holds the owning handle; dropping it on eviction reclaims the cell).
    // Under the retired `new_process_global` the cell would be immortal — a
    // per-URL leak this bounded registry removes.
    let owner = Signal::new(UrlImageState::Loading);
    let sig = owner.clone();
    // Kick the fetch (spawner-gated); `in_flight` is `Some` iff a fetch actually
    // spawned, gating this entry out of AUTO eviction while it is in flight.
    // An Image binding observes metadata during construction, but the app
    // chooses its executor after building the tree. Its first layout starts
    // the request. Ordinary public loader reads retain their eager behavior.
    let in_flight = if retain { None } else { spawn_kick(key, src) };
    let live_readers = std::rc::Rc::new(());
    let lease = retain.then(|| UrlImageLease {
        _live: live_readers.clone(),
    });
    URL_IMAGE_REGISTRY.with(|r| {
        let mut reg = r.borrow_mut();
        reg.clock += 1;
        let now = reg.clock;
        reg.map.insert(
            key,
            Entry {
                live_readers,
                signal: owner,
                last_touch: now,
                in_flight,
                bytes: 0, // Loading carries no decoded bytes
            },
        );
    });
    // An insert can push the registry over budget (a fresh Loading entry adds 0
    // bytes, but the pressure may already exist from prior Ready entries).
    evict_to_budget();
    (sig, lease)
}

/// The public paint-read surface: the CURRENT [`UrlImageState`] for `src`.
///
/// Reading it inside a widget paint (under the paint-read tracking scope)
/// subscribes that widget to the loader cell — the loader's arrival `set` then
/// wakes and repaints the widget with no callback. The first read for a key
/// mints the cell and kicks exactly one fetch. Returns by value: no `Signal`
/// handle escapes, so no stashed copy can outlive an eviction and panic. See the
/// module-level *Contract* section — do NOT call this inside a `computed` body.
pub fn url_image_state(src: &ImageSource) -> UrlImageState {
    signal_for(src).get()
}

/// Effect-owned image bindings retain exactly their current URL entry. The
/// effect dependency changes with the source; dropping its lease permits
/// eviction without a lifetime-long widget subscription to old sources.
pub(crate) fn leased_url_image_state(src: &ImageSource) -> (UrlImageState, UrlImageLease) {
    let (signal, lease) = source_entry(src, true);
    (signal.get(), lease.expect("retained source entry"))
}

/// Start a bound Image's still-pending source with the currently installed
/// executor. No signal write occurs here; completion is posted to a later
/// frame. The source entry owns request identity and deduplication.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn request_url_image(src: &ImageSource) {
    if !matches!(src, ImageSource::Url(_)) || !openapp_async::spawner_installed() {
        return;
    }
    let key = ImageHash::from_source(src);
    let kick = URL_IMAGE_REGISTRY.with(|r| {
        r.borrow().map.get(&key).is_some_and(|entry| {
            entry.in_flight.is_none() && matches!(entry.signal.peek(), UrlImageState::Loading)
        })
    });
    if kick {
        let in_flight = spawn_kick(key, src);
        URL_IMAGE_REGISTRY.with(|r| {
            if let Some(entry) = r.borrow_mut().map.get_mut(&key) {
                entry.in_flight = in_flight;
            }
        });
    }
}

/// Spawner-gated worker kick: fetch `src`'s bytes off the main thread and land
/// them through [`arrive`]`(key, fetch, ..)` on the SAME registered cell (resolved by
/// `key`, never a captured handle). Shared by the first-load path and
/// [`invalidate`]'s re-kick.
///
/// Returns the fetch's number iff one was actually spawned (a spawner is
/// installed AND `src` is a `Url`). `None` leaves the entry `Loading` with no
/// fetch in flight — the R8 sync fallback, and eligible for eviction as a
/// dead entry (never a wasted in-flight fetch, because none was kicked).
#[cfg_attr(debug_assertions, inline(never))]
fn spawn_kick(key: ImageHash, src: &ImageSource) -> Option<u64> {
    // R8 guard: only kick when a spawner is installed on this thread.
    if openapp_async::spawner_installed() {
        if let Some(url) = url_str(src) {
            let req = openapp_net::Request::get(url);
            let fetch = URL_IMAGE_REGISTRY.with(|r| {
                let mut reg = r.borrow_mut();
                reg.fetches += 1;
                reg.fetches
            });
            openapp_async::spawn_blocking(move || {
                // WORKER (or synchronous under `noop_spawner`). `fetch_blocking`
                // is the spec's entry for callers already on a worker: `file://`
                // is served natively, `http(s)://` routes through the installed
                // `HttpClient`. A completed exchange is `Ok` (4xx/5xx included),
                // so a non-2xx status collapses to a terminal failure here.
                let out: Result<Vec<u8>, String> = match openapp_net::fetch_blocking(&req) {
                    Ok(resp) if resp.is_success() => Ok(resp.into_body()),
                    Ok(resp) => Err(format!("HTTP {}", resp.status())),
                    // REDACT: never interpolate `NetError::Display` — its
                    // `InvalidUrl` arm and the `file_scheme` `Io` message embed
                    // the raw `url::Url` (query + fragment + userinfo). Collapse
                    // to a fixed per-variant phrase so no URL secret reaches the
                    // widget-visible `Failed` state.
                    Err(e) => Err(net_error_redacted(&e)),
                };
                // Marshal home carrying ONLY `Send` values: the key (`[u8; 32]`)
                // and the `Result<Vec<u8>, String>`. The `!Send` `Signal` is
                // never captured — it is resolved on the main thread in `arrive`.
                openapp_async::main_thread_post(move || arrive(key, fetch, out));
            });
            return Some(fetch);
        }
    }
    None
}

/// Explicitly reload a URL image: reset the registered cell to `Loading` and
/// re-kick the fetch, REUSING the same cell so a widget subscribed to the prior
/// handle recovers (`Failed` → `Loading` → `Ready`).
///
/// - **Present key** — reset the EXISTING cell to `Loading` (live subscribers
///   see the `Failed` → `Loading` transition), re-kick, and record the new
///   `in_flight` + `last_touch`. The re-kick's `arrive` resolves the cell by
///   `key`, so it lands on the SAME cell. A fetch that was already running is
///   superseded: its result is dropped, also when it finishes last.
/// - **Absent key** — behave like a first request (mint `Loading` + kick) by
///   delegating to `signal_for`, so `invalidate` is total and never silently
///   no-ops on an unseen source (or a source evicted under budget pressure).
#[cfg_attr(debug_assertions, inline(never))]
pub fn invalidate(src: &ImageSource) {
    let key = ImageHash::from_source(src);
    // Reset + re-kick the present cell, recording in_flight + recency. The signal
    // handle is captured under the borrow but `set` runs after it releases.
    let existing =
        URL_IMAGE_REGISTRY.with(|r| r.borrow().map.get(&key).map(|entry| entry.signal.clone()));
    match existing {
        Some(sig) => {
            let in_flight = spawn_kick(key, src);
            URL_IMAGE_REGISTRY.with(|r| {
                let mut reg = r.borrow_mut();
                reg.clock += 1;
                let now = reg.clock;
                if let Some(entry) = reg.map.get_mut(&key) {
                    entry.in_flight = in_flight;
                    entry.last_touch = now;
                    entry.bytes = 0; // reset to Loading
                }
            });
            // Reset AFTER releasing the borrow: `set` drops the prior payload and
            // propagates the `Failed`/`Ready` → `Loading` edge to subscribers.
            sig.set(UrlImageState::Loading);
        }
        None => {
            // Absent: first-request semantics (mint `Loading` + kick).
            let _ = signal_for(src);
        }
    }
}

/// Evict `src`'s entry unconditionally — in-flight included — regardless of
/// subscribers or budget. Returns `true` iff an entry was present and removed.
///
/// Use for app-level invalidation of a single image (a rotated avatar, a
/// replaced asset). A later `arrive` for the evicted key is a strict no-op
/// (the REORDER lookup finds the key absent). A still-subscribed victim
/// self-heals: SET-THEN-DROP wakes it, and its next repaint re-resolves →
/// re-mints → re-kicks.
#[cfg_attr(debug_assertions, inline(never))]
pub fn url_image_evict(src: &ImageSource) -> bool {
    let key = ImageHash::from_source(src);
    let sig = URL_IMAGE_REGISTRY.with(|r| r.borrow_mut().map.remove(&key).map(|e| e.signal));
    match sig {
        Some(sig) => {
            // SET-THEN-DROP, outside the registry borrow.
            sig.set(UrlImageState::Loading);
            drop(sig); // last owning handle — reclaims the cell
            true
        }
        None => false,
    }
}

/// Purge EVERY registered URL-image entry (app-level: logout, account switch,
/// avatar rotation). Each entry is torn down SET-THEN-DROP, so any subscribed
/// widget is woken and self-heals on its next paint.
#[cfg_attr(debug_assertions, inline(never))]
pub fn url_image_clear() {
    let signals: Vec<Signal<UrlImageState>> = URL_IMAGE_REGISTRY.with(|r| {
        // drain() empties the map inside the borrow; the handles are torn down
        // after the borrow releases.
        r.borrow_mut().map.drain().map(|(_, e)| e.signal).collect()
    });
    for sig in signals {
        sig.set(UrlImageState::Loading);
        drop(sig); // last owning handle — reclaims the cell
    }
}

/// Drive the registry's total decoded-byte footprint back within budget by
/// evicting the least-recently-touched EVICTABLE entries.
///
/// Called after every insert ([`signal_for`]) and every transition-to-`Ready`
/// ([`arrive`]) — the two events that can push the total up. See the module doc
/// for the predicate and the SET-THEN-DISPOSE procedure.
/// The budget cost charged for one entry: `max(decoded_bytes, FLOOR)`.
///
/// [`Entry::bytes`] holds the entry's TRUE decoded footprint (`0` for
/// `Loading`/`Failed`); the floor lifts every entry to at least
/// [`URL_IMAGE_ENTRY_COST_FLOOR`] so zero-pixel entries still count toward the
/// budget. The stored `bytes` is left un-floored so
/// [`url_image_decoded_bytes_for_test`] reports honest decoded pixels.
fn entry_budget_cost(e: &Entry) -> usize {
    e.bytes.max(URL_IMAGE_ENTRY_COST_FLOOR)
}

/// Whether an entry may be AUTO-evicted on the in-flight axis.
///
/// A terminal (`!in_flight`) entry is always eligible. An in-flight entry is
/// exempt UNLESS its exemption has lapsed: it has aged past
/// [`URL_IMAGE_IN_FLIGHT_EVICT_AGE`] clock ticks without resolving, or no spawner
/// is installed to drive its arrival (a defensive backstop — in practice
/// `in_flight` is only set when a spawner WAS installed at kick time, so this
/// disjunct fires only if the spawner was later torn down). The zero-subscriber
/// half of the predicate is applied separately by the caller.
fn in_flight_evictable(e: &Entry, now: u64, spawner_installed: bool) -> bool {
    if e.in_flight.is_none() {
        return true;
    }
    !spawner_installed || now.saturating_sub(e.last_touch) >= URL_IMAGE_IN_FLIGHT_EVICT_AGE
}

#[cfg_attr(debug_assertions, inline(never))]
fn evict_to_budget() {
    // `spawner_installed` is read OUTSIDE the registry borrow (it probes the
    // async thread-local, a different cell from the registry).
    let spawner_installed = openapp_async::spawner_installed();
    // Phase 1 — decide victims inside the registry borrow. `signal_widget_
    // subscriber_count` borrows the SIGNAL graph (a different `RefCell` from
    // the registry), so calling it here does not re-enter this borrow. The
    // victims' handles are removed from the map but their teardown (`set` +
    // handle drop, which touch the graph and drop the payload) is deferred to
    // phase 2, OUTSIDE this borrow (drop-reentrancy discipline).
    let victims: Vec<Signal<UrlImageState>> = URL_IMAGE_REGISTRY.with(|r| {
        let mut reg = r.borrow_mut();
        let budget = reg.byte_budget;
        let now = reg.clock;
        // Budget total charges each entry `max(decoded_bytes, FLOOR)` (P1-1), so
        // zero-pixel Loading/Failed entries create pressure too.
        let mut total: usize = reg.map.values().map(entry_budget_cost).sum();
        if total <= budget {
            return Vec::new();
        }
        // Evictable candidates: zero widget subscribers AND eligible on the
        // in-flight axis. `in_flight_evictable` folds the amendment's
        // "(terminal OR !in_flight)" disjunct together with the P2-2 BOUNDED
        // exemption (an in-flight entry aged past the exemption, or with no
        // spawner to drive its arrival, rejoins the set). Oldest `last_touch`
        // first.
        let mut candidates: Vec<(u64, ImageHash, usize)> = reg
            .map
            .iter()
            .filter(|(_, e)| {
                std::rc::Rc::strong_count(&e.live_readers) == 1
                    && in_flight_evictable(e, now, spawner_installed)
                    && SignalRuntime::signal_widget_subscriber_count(&e.signal) == 0
            })
            .map(|(k, e)| (e.last_touch, *k, entry_budget_cost(e)))
            .collect();
        candidates.sort_by_key(|(last_touch, _, _)| *last_touch);

        let mut out = Vec::new();
        for (_, key, cost) in candidates {
            if total <= budget {
                break;
            }
            if let Some(entry) = reg.map.remove(&key) {
                total = total.saturating_sub(cost);
                out.push(entry.signal);
            }
        }
        out
    });
    // Phase 2 — SET-THEN-DROP each victim outside the registry borrow.
    for sig in victims {
        sig.set(UrlImageState::Loading);
        drop(sig); // last owning handle — reclaims the cell
    }
}

/// Map a transport [`NetError`](openapp_net::NetError) to a FIXED, URL-free
/// failure string for the widget-visible [`UrlImageState::Failed`] state.
///
/// The failure string is derived from the variant ALONE — never from
/// `NetError::Display`, whose payload embeds the raw `url::Url` (with its query,
/// fragment, and userinfo) in the `InvalidUrl` arm and the `file_scheme` `Io`
/// message. Interpolating it would plant a URL secret into the public,
/// widget-readable `Failed` state, contradicting the `net` trace ring, which is
/// structurally redacted to the variant name. This mirrors that redaction: a
/// fixed phrase per kind, carrying no payload at all.
///
/// `NetError` is `#[non_exhaustive]`; the `_` arm keeps any future variant
/// redacted by default (URL-free is the fail-safe).
fn net_error_redacted(e: &openapp_net::NetError) -> String {
    use openapp_net::NetError;
    match e {
        NetError::InvalidUrl { .. } => "invalid url",
        NetError::InvalidRequest { .. } => "invalid request",
        NetError::UnsupportedScheme { .. } => "unsupported scheme",
        NetError::Connect { .. } => "connect failed",
        NetError::Timeout => "transfer timed out",
        NetError::Io { .. } => "i/o error",
        NetError::TooLarge { .. } => "response too large",
        NetError::Protocol { .. } => "protocol error",
        NetError::NoClient => "no http client",
        NetError::Encoding { .. } => "encoding error",
        _ => "load failed",
    }
    .to_string()
}

/// Extract the URL string from a [`ImageSource::Url`]; `None` for every other
/// variant (only `Url` sources route through the loader's fetch).
fn url_str(src: &ImageSource) -> Option<String> {
    src.as_url().map(|u| u.as_str().to_string())
}

/// Main-thread arrival: decode the fetched bytes ONCE and resolve the keyed
/// signal.
///
/// Runs on the main thread (a `main_thread_post` closure drains there), so
/// [`Image::from_encoded_bytes`] legally constructs the `!Send` skia handle.
/// This is the ONLY decode of these bytes — paint frames thereafter read the
/// `Ready` handle, never re-decode (the F-5 no-per-frame-decode property).
///
/// # REORDER — lookup before decode
///
/// Look the key up FIRST. If it is absent (the entry was evicted mid-flight,
/// e.g. by [`url_image_evict`]/[`url_image_clear`] or budget pressure that
/// dropped an out-of-flight sibling), return immediately: NO decode, NO
/// resurrection. Only a present key is decoded and set — so an evicted key never
/// re-materialises, and a wasted main-thread decode under eviction is avoided.
#[cfg_attr(debug_assertions, inline(never))]
fn arrive(key: ImageHash, fetch: u64, out: Result<Vec<u8>, String>) {
    // REORDER: resolve the cell by key BEFORE decoding. Absent → the entry was
    // evicted; waiting for another fetch → a reload replaced this one. Either
    // way, drop the bytes on the floor.
    let waiting = URL_IMAGE_REGISTRY.with(|r| {
        r.borrow()
            .map
            .get(&key)
            .filter(|entry| entry.in_flight == Some(fetch))
            .map(|entry| entry.signal.clone())
    });
    let Some(sig) = waiting else { return };
    // Present: decode exactly once.
    let state = match out {
        Ok(bytes) => match Image::from_encoded_bytes(&bytes) {
            Ok(img) => UrlImageState::Ready(img),
            Err(e) => UrlImageState::Failed(e.to_string()),
        },
        Err(msg) => UrlImageState::Failed(msg),
    };
    let bytes = state.decoded_bytes();
    // Record the terminal transition (in_flight cleared, recency + footprint
    // updated) BEFORE the set, so the entry reflects the terminal state when
    // eviction next inspects it.
    URL_IMAGE_REGISTRY.with(|r| {
        let mut reg = r.borrow_mut();
        reg.clock += 1;
        let now = reg.clock;
        if let Some(entry) = reg.map.get_mut(&key) {
            entry.in_flight = None;
            entry.last_touch = now;
            entry.bytes = bytes;
        }
    });
    // Publish after releasing the borrow (the replaced payload drops here, not
    // under the registry `RefCell`).
    sig.set(state);
    // A transition-to-Ready can push the registry over budget.
    evict_to_budget();
}

/// Test-support: the number of distinct keys currently registered.
///
/// Backs the dedup witness's structural assertion (two same-key requests keep
/// the registry at one entry). Gated so it adds no stable public surface.
#[cfg(any(test, feature = "__test-support"))]
pub fn url_image_registry_len_for_test() -> usize {
    URL_IMAGE_REGISTRY.with(|r| r.borrow().map.len())
}

/// Test-support: the registry's current total decoded-byte footprint (the sum
/// of every entry's cached `UrlImageState::decoded_bytes`). Backs the
/// byte-budget leak gate.
#[cfg(any(test, feature = "__test-support"))]
pub fn url_image_decoded_bytes_for_test() -> usize {
    URL_IMAGE_REGISTRY.with(|r| r.borrow().map.values().map(|e| e.bytes).sum())
}

/// Test-support: override the decoded-byte budget and immediately drive the
/// registry within it. Lets a witness force eviction at a tractable scale
/// without allocating 64 MiB of pixels.
#[cfg(any(test, feature = "__test-support"))]
pub fn set_byte_budget_for_test(bytes: usize) {
    URL_IMAGE_REGISTRY.with(|r| r.borrow_mut().byte_budget = bytes);
    evict_to_budget();
}

/// Test-support: reset the registry to empty (disposing every cell) AND restore
/// the default byte budget, so a `#[test]` sharing the process-singleton worker
/// thread starts from a clean, default-budget registry regardless of what ran
/// before it.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn reset_for_test() {
    url_image_clear();
    URL_IMAGE_REGISTRY.with(|r| {
        let mut reg = r.borrow_mut();
        reg.clock = 0;
        reg.byte_budget = URL_IMAGE_DEFAULT_BYTE_BUDGET;
    });
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    registry.register(openapp_trace::__test_reset::Reset::new(
        "openapp_widgets::url_image_loader",
        openapp_trace::__test_reset::Affinity::OwnerThread,
        &["openapp_widgets::url_image_loader::URL_IMAGE_REGISTRY"],
        reset_for_test,
    ))
}

#[cfg(test)]
#[test]
fn w606_registered_url_registry_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        let source = ImageSource::Bytes(std::sync::Arc::from(&b"fixture"[..]));
        let _ = url_image_state(&source);
        URL_IMAGE_REGISTRY.with(|c| {
            let mut registry = c.borrow_mut();
            registry.clock = 23;
            registry.byte_budget = 17;
            assert!(!registry.map.is_empty());
        });
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_widgets::url_image_loader"])
            .unwrap();
        URL_IMAGE_REGISTRY.with(|c| {
            let state = c.borrow();
            assert!(state.map.is_empty());
            assert_eq!(state.clock, 0);
            assert_eq!(state.byte_budget, URL_IMAGE_DEFAULT_BYTE_BUDGET);
        });
    });
}
