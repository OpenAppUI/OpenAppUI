//! [`MaybeSignal<T>`] — accept either a static value or a [`Signal<T>`].
//!
//! Used pervasively in widget
//! builders so users can pass plain values for static text / labels while
//! signals power reactive bits.
//!
//! Lives in openapp-signals so the per-state style
//! declaration in openapp-style can carry it; openapp-widget re-exports it.

use crate::{ReadSignal, Signal};
use std::rc::Rc;

/// Either a static value or a reactive [`Signal<T>`].
///
/// Widget constructors take `MaybeSignal<T>` for any user-supplied value
/// that *could* be reactive. A plain `T` is a static source (cheap clone on
/// read); a `Signal<T>` is a reactive source (subscribes the current scope
/// when read).
///
/// The type is opaque: its representation is private, so a new kind of
/// source is never a break. Build one with `.into()` (from a `T`, a
/// [`Signal<T>`] or a [`ReadSignal<T>`]), [`value`](Self::value),
/// [`signal`](Self::signal), [`computed`](Self::computed) or [`map`](Self::map).
///
/// The three `From` impls plus `From<&str> for MaybeSignal<String>` make the
/// builder ergonomic — `Text::new("hello")`, `Text::new(my_signal)`,
/// `Text::new(derived(..))`, and `Text::new(String::from("..."))` all compile.
///
/// # What each source does on a read
///
/// | Source | `get()` subscribes to | `peek()` subscribes? | Built by |
/// |---|---|---|---|
/// | static | nothing | no | a plain value, [`value`](Self::value) |
/// | signal | the cell it holds | no | a `Signal` / `ReadSignal` / [`derived`](crate::derived), [`signal`](Self::signal) |
/// | projection | the ORIGINAL source | no | [`map`](Self::map) over a signal or a projection |
/// | computed | whatever the closure reads | **yes** | [`computed`](Self::computed) |
///
/// The computed row is the one to know: it runs the caller's closure for
/// BOTH reads, so its `peek` is not a true peek — there is no ambient
/// "untrack" primitive to run a closure detached. A value read on a
/// peek-sensitive path (a layout pass reading a paint-only property, an
/// accessibility walk) must therefore be built with [`map`](Self::map), not
/// with `computed`.
///
/// # The reactive source is READ-ONLY
///
/// A signal source holds a [`ReadSignal<T>`], not a `Signal<T>`.
/// `MaybeSignal` is a pure READ path — every consumer calls
/// [`get`](Self::get) / [`peek`](Self::peek) and nothing writes — so holding
/// the read-only handle makes that structural rather than conventional, and it
/// is what lets a [`derived`](crate::derived) output (which is a
/// `ReadSignal<T>` by construction, finding N2) flow into every widget builder
/// unchanged. A writable `Signal<T>` converts with `.into()` /
/// [`Signal::read_only`](crate::Signal::read_only); the caller keeps
/// the write privilege on its own handle.
///
/// # `MaybeSignal<T>` is `!Send`
///
/// Because a signal source holds a [`ReadSignal<T>`] (which is `!Send`
/// via `PhantomData<*const T>`), `MaybeSignal<T>` is also `!Send`
/// even when `T: Send`. Cross-thread sends fail to compile; the
/// thread-affinity sentinel in `openapp-signals` is the runtime
/// belt-and-braces check.
///
/// ```compile_fail
/// use openapp_signals::MaybeSignal;
/// fn requires_send<T: Send>() {}
/// // FAILS to compile — `MaybeSignal<i32>` is `!Send` because a
/// // signal source holds a `!Send` handle.
/// requires_send::<MaybeSignal<i32>>();
/// ```
pub struct MaybeSignal<T: 'static>(Repr<T>);

/// The private representation of [`MaybeSignal`] (A25 stage b): every read
/// path below matches it here, at home, so a new kind of source is a private
/// change.
enum Repr<T: 'static> {
    /// A static value — never changes.
    Static(T),
    /// A reactive signal — reading subscribes the current scope.
    ///
    /// Read-only by construction: a `Signal<T>` coerces in through
    /// `From` / [`Signal::read_only`](crate::Signal::read_only), and
    /// a [`derived`](crate::derived) output arrives as one already.
    Signal(ReadSignal<T>),
    /// A reactive **computed** value — reading runs the closure, which
    /// subscribes the current scope via whatever signals it reads inside.
    ///
    /// This is the escape hatch for reactive values of a type that has no
    /// [`MemoEq`](crate::MemoEq) impl (so
    /// [`derived`](crate::derived) — whose memoization bound that is
    /// — cannot produce a handle for it). For a type you merely cannot name an
    /// equality for *here*, prefer
    /// [`derived_with_eq`](crate::derived_with_eq), which memoizes;
    /// this variant deliberately does not.
    /// The canonical case is `Paint` (openapp-paint), which is
    /// deliberately non-`PartialEq`: `container().background(MaybeSignal::computed(
    /// move || Paint::Solid(color_signal.get())))` gives a reactive background
    /// with no need to weaken `Paint`. No memoization happens here, which is
    /// sound because a widget's paint body only re-fires on the dirty edge the
    /// inner `signal.get()` records — the dedup `derived` performs would be
    /// redundant on this read path.
    Computed(Rc<dyn Fn() -> T>),
    /// A **projection** over another reactive value — what
    /// [`MaybeSignal::map`] produces.
    ///
    /// It holds two closures over the SAME source: one that reads it
    /// subscribing and one that does not. That is the whole difference from
    /// `Computed`, and it is the difference that matters:
    /// `get` registers the edge on the ORIGINAL cell (so a write to the source
    /// notifies in the SAME flush, with no intermediate node), while `peek`
    /// stays a true non-subscribing read.
    ///
    /// The payload is private, so this arm can only come from `map` — a
    /// hand-built pair could disagree with itself (a "peek" that subscribes),
    /// and there would be no way to tell from the outside.
    Mapped(MappedProjection<T>),
}

/// The payload of the projection arm — private on purpose.
///
/// Constructing one means supplying a subscribing read and a non-subscribing
/// read that must agree on the value and disagree on the tracking. Only
/// [`MaybeSignal::map`] can do that correctly, so only it builds one.
struct MappedProjection<T: 'static> {
    get: Rc<dyn Fn() -> T>,
    peek: Rc<dyn Fn() -> T>,
}

impl<T: 'static> Clone for MappedProjection<T> {
    /// Shares both closure allocations; never re-runs either.
    fn clone(&self) -> Self {
        Self {
            get: Rc::clone(&self.get),
            peek: Rc::clone(&self.peek),
        }
    }
}

impl<T: 'static> std::fmt::Debug for MappedProjection<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MappedProjection { .. }")
    }
}

/// Cloning a `MaybeSignal<T>` is CHEAP and never deep-copies a reactive cell —
/// each source clones only a value or a ref-counted handle:
///
/// - a static source clones the held `T` (the same clone
///   [`get`](Self::get) already performs on every read — no new cost class).
/// - a signal source clones the inner [`ReadSignal<T>`] handle, which
///   under the V2 token model bumps the backing cell's `Rc` and **shares** it
///   (never a snapshot): the clone and the original observe the SAME cell, so a
///   later write to that cell — through any handle — is seen by both. This is
///   what makes a cloned `MaybeSignal` still reactive.
/// - a computed source clones its `Rc<dyn Fn() -> T>`, sharing the one
///   closure allocation; a projection shares both of its closures.
///
/// Written by hand (rather than `#[derive(Clone)]`) so this shared-handle,
/// cheap-clone contract is documented at the impl site — the derive would
/// produce the same code but say nothing about it. The `T: Clone` bound is
/// honest: only the static source needs it (the reactive sources clone
/// ref-counted handles), but the type can hold one, so cloning the whole type
/// requires it.
/// Debug shows the value the handle reads NOW through [`MaybeSignal::peek`]
/// (no subscription), whatever the source — a label or title in a `{:?}`
/// diagnostic reads as its words.
impl<T: Clone + std::fmt::Debug + 'static> std::fmt::Debug for MaybeSignal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("MaybeSignal").field(&self.peek()).finish()
    }
}

impl<T: Clone + 'static> Clone for MaybeSignal<T> {
    fn clone(&self) -> Self {
        Self(match &self.0 {
            Repr::Static(v) => Repr::Static(v.clone()),
            // V2: `ReadSignal` is `Clone`, NOT `Copy` — `clone` bumps the
            // token `Rc` and SHARES the cell, so the clone stays reactive.
            Repr::Signal(s) => Repr::Signal(s.clone()),
            // Share the single closure allocation.
            Repr::Computed(f) => Repr::Computed(Rc::clone(f)),
            // Shares BOTH closures; the clone reads the same source cell.
            Repr::Mapped(p) => Repr::Mapped(p.clone()),
        })
    }
}

impl<T: Clone + 'static> MaybeSignal<T> {
    /// Read the current value.
    ///
    /// - A static source clones the held value.
    /// - A signal source reads from the underlying signal, which
    ///   subscribes the current [`SignalScope`](crate::SignalScope) for
    ///   re-runs on change.
    ///
    /// `T: Clone` is deliberate (do not relax to `Copy`; loses
    /// ergonomics for `String`).
    pub fn get(&self) -> T {
        match &self.0 {
            Repr::Static(v) => v.clone(),
            Repr::Signal(s) => s.get(),
            // Run the closure; its inner `.get()`s subscribe the current scope.
            Repr::Computed(f) => f(),
            // The SUBSCRIBING half — reads the original cell with `get`, so
            // the edge lands there and not on any intermediate node.
            Repr::Mapped(p) => (p.get)(),
        }
    }

    /// Read the current value **without** subscribing the current scope.
    ///
    /// - A static source clones the held value.
    /// - A signal source reads via [`Signal::peek`], which does NOT
    ///   register the current [`SignalScope`](crate::SignalScope) for re-runs.
    ///
    /// Mirrors [`Self::get`] but is the NON-subscribing read used where a
    /// re-subscription would be a latent reactivity bug — e.g. an
    /// `accessibility()` AX-tree walk that must read the value without
    /// re-subscribing the a11y pass (the LcdDisplay use). `T: Clone`
    /// is already required by this impl block and `Signal::peek` is
    /// `where T: Clone`, so this adds no new bound.
    pub fn peek(&self) -> T {
        match &self.0 {
            Repr::Static(v) => v.clone(),
            Repr::Signal(s) => s.peek(),
            // NOTE: unlike `Static`/`Signal`, a `Computed` arm cannot offer a
            // truly non-subscribing read — it runs the caller's closure, whose
            // inner `.get()`s subscribe the current scope (there is no ambient
            // "untrack" primitive to run it detached). This is acceptable: the
            // `Computed` arm exists for reactive *style* props (e.g. a paint
            // background), which are read via `get()` during paint and are not
            // on the `peek()`-sensitive a11y-walk path. A value that IS on a
            // peek-sensitive path must be built with [`map`](Self::map)
            // instead, which keeps this read honest.
            Repr::Computed(f) => f(),
            // The NON-SUBSCRIBING half — reads the original cell with `peek`,
            // so this is a true peek no matter how many projections deep.
            Repr::Mapped(p) => (p.peek)(),
        }
    }

    /// Project this value through `f`, keeping BOTH reads honest.
    ///
    /// The result's [`get`](Self::get) subscribes the ORIGINAL source and its
    /// [`peek`](Self::peek) does not — which is what separates this from
    /// `MaybeSignal::computed(move || f(src.get()))` (whose `peek` subscribes,
    /// because it can only run the one closure) and from
    /// `MaybeSignal::signal(derived(..))` (whose subscriber edge lands on the
    /// memo's own output cell, written at flush, so a write to the source
    /// notifies a flush late).
    ///
    /// Reach for it whenever a projected value is read on BOTH a subscribing
    /// and a non-subscribing path. The case that forced it into existence is a
    /// style's ink: paint must subscribe to it so a colour write repaints,
    /// while layout must peek it, because ink cannot change a measurement and
    /// a colour write that re-measures is a bug.
    ///
    /// # What each source maps to
    ///
    /// | Input | Output | `get` subscribes to | `peek` subscribes? |
    /// |---|---|---|---|
    /// | static | static (mapped eagerly, once) | nothing | no |
    /// | signal | projection | the source cell | no |
    /// | projection | projection (composed) | the original source | no |
    /// | computed | computed ([`is_computed`](Self::is_computed)) | whatever the closure reads | **yes** |
    ///
    /// The last row is an inheritance, not an oversight: a computed source never
    /// had a true peek, and wrapping it cannot invent one. Build the value
    /// with `map` from the start if you need that.
    ///
    /// # Equality
    ///
    /// `MaybeSignal` has no `PartialEq`/`MemoEq` impl and a projection does
    /// not add one. Two projections of the same signal through different
    /// closures are not comparable, and could not be: closures have no
    /// equality. This matches the computed source, so the type keeps ONE story
    /// rather than being comparable for some sources and not others.
    pub fn map<U: Clone + 'static>(self, f: impl Fn(T) -> U + 'static) -> MaybeSignal<U> {
        MaybeSignal(match self.0 {
            // No closure, no node, nothing to subscribe to: apply it now.
            Repr::Static(v) => Repr::Static(f(v)),
            Repr::Signal(s) => {
                let f = Rc::new(f);
                let (fg, fp) = (Rc::clone(&f), f);
                let (sg, sp) = (s.clone(), s);
                Repr::Mapped(MappedProjection {
                    get: Rc::new(move || fg(sg.get())),
                    peek: Rc::new(move || fp(sp.peek())),
                })
            }
            // Compose onto BOTH halves, so depth does not erode the peek.
            Repr::Mapped(p) => {
                let f = Rc::new(f);
                let (fg, fp) = (Rc::clone(&f), f);
                let (pg, pp) = (Rc::clone(&p.get), Rc::clone(&p.peek));
                Repr::Mapped(MappedProjection {
                    get: Rc::new(move || fg(pg())),
                    peek: Rc::new(move || fp(pp())),
                })
            }
            // Inherits `Computed`'s lack of a true peek — see the table.
            Repr::Computed(c) => Repr::Computed(Rc::new(move || f(c()))),
        })
    }
}

impl<T: 'static> MaybeSignal<T> {
    /// A static source: `value` never changes. The same as `value.into()`.
    pub fn value(value: T) -> Self {
        Self(Repr::Static(value))
    }

    /// A signal source over a read-only handle: reading subscribes to its
    /// cell. A writable `Signal<T>` converts with `.into()` or
    /// [`Signal::read_only`](crate::Signal::read_only).
    pub fn signal(signal: ReadSignal<T>) -> Self {
        Self(Repr::Signal(signal))
    }

    /// The held value of a static source; `None` for every reactive source.
    /// A pre-mount inspection read: a reactive source is evaluated by its
    /// consumer, never here.
    pub fn as_static(&self) -> Option<&T> {
        match &self.0 {
            Repr::Static(value) => Some(value),
            Repr::Signal(_) | Repr::Computed(_) | Repr::Mapped(_) => None,
        }
    }

    /// Take the held value of a static source, or hand back a reactive
    /// source unchanged (`Err`) for the caller to follow.
    pub fn into_static(self) -> Result<T, Self> {
        match self.0 {
            Repr::Static(value) => Ok(value),
            reactive @ (Repr::Signal(_) | Repr::Computed(_) | Repr::Mapped(_)) => {
                Err(Self(reactive))
            }
        }
    }

    /// Whether this is a computed source (built by [`computed`](Self::computed),
    /// or mapped from one): its [`peek`](Self::peek) runs the caller's closure
    /// and so SUBSCRIBES, and its value can change without any cell it names.
    /// A consumer on a peek-sensitive path, or one that caches by source, asks
    /// this instead of trusting `peek`.
    pub fn is_computed(&self) -> bool {
        matches!(self.0, Repr::Computed(_))
    }

    /// Build a reactive **computed** `MaybeSignal` from a closure.
    ///
    /// The closure re-runs on every [`get`](Self::get); reading it subscribes
    /// the current scope through whatever signals it touches inside. Use this
    /// for reactive values whose type has no [`MemoEq`](crate::MemoEq)
    /// impl and therefore cannot flow through
    /// [`derived`](crate::derived) — most notably
    /// `Paint` (openapp-paint):
    ///
    /// ```ignore
    /// let color = Signal::new(Color::rgb(0, 122, 255));
    /// container().background(MaybeSignal::computed(move || Paint::Solid(color.get())));
    /// ```
    pub fn computed(f: impl Fn() -> T + 'static) -> Self {
        Self(Repr::Computed(Rc::new(f)))
    }
}

impl<T: 'static> From<T> for MaybeSignal<T> {
    fn from(v: T) -> Self {
        Self(Repr::Static(v))
    }
}

impl<T: 'static> From<Signal<T>> for MaybeSignal<T> {
    fn from(s: Signal<T>) -> Self {
        // Narrowed to the read-only view: `MaybeSignal` never writes, and the
        // caller keeps its writable handle.
        Self(Repr::Signal(s.read_only()))
    }
}

impl<T: 'static> From<ReadSignal<T>> for MaybeSignal<T> {
    fn from(s: ReadSignal<T>) -> Self {
        Self(Repr::Signal(s))
    }
}

impl From<&str> for MaybeSignal<String> {
    fn from(s: &str) -> Self {
        Self(Repr::Static(s.to_string()))
    }
}

/// A concrete mounted widget is the constant case of a nullable anchor source.
impl From<openapp_geo::WidgetId> for MaybeSignal<Option<openapp_geo::WidgetId>> {
    fn from(id: openapp_geo::WidgetId) -> Self {
        Self(Repr::Static(Some(id)))
    }
}
