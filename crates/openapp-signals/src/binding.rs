use crate::signal::SignalSetFallback as _;
use std::rc::Rc;

use crate::{ReadSignal, Signal};
use std::hash::{Hash, Hasher};

/// Writes a projected value back into its source value.
type Setter<T, U> = Rc<dyn Fn(&mut T, U)>;

/// Identity of a writable endpoint, independent of its current value.
/// Clones share identity. Whole-signal bindings share their signal identity;
/// separately constructed projections have distinct identities. Retain and clone
/// a projected binding when multiple hosts must share lifecycle ownership.
#[derive(Clone, Debug)]
pub struct SignalBindingId(BindingIdentity);
#[derive(Clone, Debug)]
enum BindingIdentity {
    Signal(crate::SignalId),
    Accessor(Rc<()>),
}
impl PartialEq for SignalBindingId {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (BindingIdentity::Signal(a), BindingIdentity::Signal(b)) => a == b,
            (BindingIdentity::Accessor(a), BindingIdentity::Accessor(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}
impl Eq for SignalBindingId {}
impl Hash for SignalBindingId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(&self.0).hash(state);
        match &self.0 {
            BindingIdentity::Signal(id) => id.hash(state),
            BindingIdentity::Accessor(token) => Rc::as_ptr(token).hash(state),
        }
    }
}

/// A writable view of a signal value, including a field of a larger value.
///
/// A binding owns access to its source; it owns no separate reactive cell.
/// Reads resolve the current source synchronously, and writes update that source
/// directly. There is no derived cache, bridge effect, or reconciliation step.
/// Use [`Signal::project`] to bind a field and [`From<Signal<T>>`] for a whole
/// value. Retained observers can track [`Self::get`] normally.
///
/// Bindings are owning handles with the same reactive-scope lifetime as their
/// source. Cloning a binding aliases the source rather than copying its value.
///
/// A binding is an INPUT type: a widget takes one to write the app's state.
/// What a widget hands back out is [`Self::read_only`] (owned
/// or bound state goes out read-only).
pub struct SignalBinding<T: 'static> {
    id: SignalBindingId,
    get: Rc<dyn Fn() -> T>,
    peek: Rc<dyn Fn() -> T>,
    write: Rc<dyn Fn(T) -> bool>,
    /// The original read-only source for a whole-value binding; None for a projection.
    whole: Option<ReadSignal<T>>,
    begin: Option<Rc<dyn Fn() -> Option<SignalEdit<T>>>>,
}

impl<T: 'static> Clone for SignalBinding<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            get: self.get.clone(),
            peek: self.peek.clone(),
            write: self.write.clone(),
            whole: self.whole.clone(),
            begin: self.begin.clone(),
        }
    }
}

impl<T: 'static> SignalBinding<T> {
    /// Stable endpoint identity; cloning preserves it, projecting creates a new one.
    pub fn id(&self) -> SignalBindingId {
        self.id.clone()
    }

    /// Bind a read-only source through its owner's explicit write operation.
    ///
    /// Reads always use `source`, synchronously and with normal tracking. `write`
    /// must update that source through its owner and return whether it changed;
    /// false may also reject an unavailable edit. This creates no reactive cell
    /// and records no history itself: the owner defines write semantics.
    pub fn with_writer(
        source: impl Into<ReadSignal<T>>,
        write: impl Fn(T) -> bool + 'static,
    ) -> Self
    where
        T: Clone,
    {
        let source = source.into();
        let tracked = source.clone();
        let untracked = source.clone();
        let mut binding =
            Self::with_accessors(move || tracked.get(), move || untracked.peek(), write);
        binding.whole = Some(source);
        binding
    }

    /// Bind an owner's live accessors without a mirrored signal or derived cache.
    /// `get` must track the owner's dependencies; `peek` must not track them.
    /// Both read the latest value synchronously. `write` updates that same owner
    /// and returns whether it changed (false also permits refusal). Callbacks
    /// must release data borrows before publishing changes or invoking user code.
    pub fn with_accessors(
        get: impl Fn() -> T + 'static,
        peek: impl Fn() -> T + 'static,
        write: impl Fn(T) -> bool + 'static,
    ) -> Self {
        Self {
            id: SignalBindingId(BindingIdentity::Accessor(Rc::new(()))),
            get: Rc::new(get),
            peek: Rc::new(peek),
            write: Rc::new(write),
            whole: None,
            begin: None,
        }
    }

    /// Supply synchronous gesture ownership. None rejects a competing gesture.
    /// The returned edit owns preview writes and must commit on release or cancel
    /// on teardown. Ordinary writes to this binding stay independent.
    pub fn with_edit(mut self, begin: impl Fn() -> Option<SignalEdit<T>> + 'static) -> Self {
        self.begin = Some(Rc::new(begin));
        self
    }

    /// Begin a gesture before its first write. Plain bindings retain their normal
    /// write semantics; bindings with an owner can coalesce and roll back previews.
    ///
    /// `None` means the owner refused the gesture: write nothing and leave the
    /// control idle. A binding made from a signal, [`Self::with_writer`] or
    /// [`Self::with_accessors`] never refuses; only a binding given gesture
    /// ownership with [`Self::with_edit`] can, and so can its projections. For
    /// example, the undo-recording binding of an `EditStore` (`EditStore::binding`)
    /// refuses while a transaction is open, and
    /// [`present_or`](SignalBinding::present_or) refuses while the optional
    /// value is absent.
    pub fn begin_edit(&self) -> Option<SignalEdit<T>> {
        match &self.begin {
            Some(begin) => begin(),
            None => Some(SignalEdit::new(self.clone(), |_| {})),
        }
    }

    /// Invoke the owner's writer. Unlike `set_if_changed`, this does not
    /// compare values first and supports payloads without PartialEq. The owner
    /// may refuse the write (for example, an item removed from a collection).
    pub fn set(&self, value: T) {
        (self.write)(value);
    }

    /// Read the current value and track the underlying signal dependency.
    pub fn get(&self) -> T {
        (self.get)()
    }

    /// Read the current value without tracking a dependency.
    pub fn peek(&self) -> T {
        (self.peek)()
    }
}

impl<T: Clone + PartialEq + 'static> SignalBinding<T> {
    /// Write only an effective change, returning whether the source was written.
    /// Equality and projection code run outside reactive graph borrows.
    pub fn set_if_changed(&self, value: T) -> bool {
        if self.peek() == value {
            return false;
        }
        (self.write)(value)
    }

    /// Modify a snapshot, then apply the changed field to the current source.
    ///
    /// An unchanged snapshot or a panic performs no write-back; nested writes
    /// remain intact. A changed snapshot replaces nested writes to this field,
    /// while preserving changes to sibling fields in the source. No graph borrow
    /// is held while `update` runs.
    pub fn update_if_changed(&self, update: impl FnOnce(&mut T)) -> bool {
        let before = self.peek();
        let mut next = before.clone();
        update(&mut next);
        if next == before {
            return false;
        }
        self.set_if_changed(next)
    }

    /// A read-only view of the bound value: the source's own
    /// read-only source when this binding wraps a whole value, otherwise
    /// a tracked derived view of the projected field (one derived node in the
    /// active scope, recomputed when the source changes). Never a writer.
    #[track_caller]
    pub fn read_only(&self) -> ReadSignal<T> {
        if let Some(whole) = &self.whole {
            return whole.clone();
        }
        let source = self.clone();
        crate::derived_with_eq(|a: &T, b: &T| a == b, move || source.get())
    }

    /// Project a writable field without allocating another reactive value.
    ///
    /// `get` reads the field and `set` replaces that field in a source snapshot.
    /// These functions must describe the same field: reading after writing must
    /// return the written value, and writing must preserve unrelated fields.
    /// Keep projection functions pure. Writes apply to the latest parent value,
    /// including any sibling writes made earlier in the same event.
    pub fn project<U: Clone + PartialEq + 'static>(
        &self,
        get: impl Fn(&T) -> U + 'static,
        set: impl Fn(&mut T, U) + 'static,
    ) -> SignalBinding<U> {
        self.project_erased(Rc::new(get), Rc::new(set))
    }
    /// Build a projection using erased getter and setter callbacks.
    fn project_erased<U: Clone + PartialEq + 'static>(
        &self,
        get: Rc<dyn Fn(&T) -> U>,
        set: Setter<T, U>,
    ) -> SignalBinding<U> {
        let begin = self.begin.clone().map(|begin| {
            let get = get.clone();
            let set = set.clone();
            Rc::new(move || {
                let get = get.clone();
                let set = set.clone();
                begin().map(|mut edit| SignalEdit {
                    binding: edit.binding.project_erased(get.clone(), set.clone()),
                    finish: edit.finish.take(),
                })
            }) as Rc<dyn Fn() -> Option<SignalEdit<U>>>
        });
        let tracked = self.clone();
        let untracked = self.clone();
        let writer = self.clone();
        let tracked_get = get.clone();
        SignalBinding {
            id: SignalBindingId(BindingIdentity::Accessor(Rc::new(()))),
            get: Rc::new(move || tracked_get(&tracked.get())),
            peek: Rc::new(move || get(&untracked.peek())),
            write: Rc::new(move |value| writer.update_if_changed(|parent| set(parent, value))),
            whole: None,
            begin,
        }
    }
}

impl<T: Clone + PartialEq + 'static> Signal<Vec<T>> {
    /// A writable logical item address; see SignalBinding::item_by_key for
    /// uniqueness, absence, and lifecycle semantics.
    pub fn item_by_key<K: Clone + Eq + 'static>(
        &self,
        key: K,
        key_of: impl Fn(&T) -> K + 'static,
    ) -> SignalBinding<Option<T>> {
        SignalBinding::from(self.clone()).item_by_key(key, key_of)
    }
}

impl<T: Clone + PartialEq + 'static> SignalBinding<Vec<T>> {
    /// Address one logical item by immutable key, resolving against the latest
    /// collection on every read/write. This allocates no item signal or index.
    /// Missing or duplicate keys read as None and refuse writes and new gestures.
    /// Writes never insert/delete items or change their keys; structural changes
    /// belong to the collection owner. Lookup is O(collection length).
    ///
    /// Keys must not be reused for different entities. Restoring the same entity
    /// through undo makes this logical address present again. This is not a
    /// revocable editing session: use the registering scope and SignalEdit lease
    /// for callbacks/gestures. In particular, a remove/reinsert between flushes
    /// cannot be detected by an observer of a freely writable vector.
    pub fn item_by_key<K: Clone + Eq + 'static>(
        &self,
        key: K,
        key_of: impl Fn(&T) -> K + 'static,
    ) -> SignalBinding<Option<T>> {
        let key_of = Rc::new(key_of);
        let lookup = Rc::new(move |items: &Vec<T>| {
            let mut matches = items
                .iter()
                .enumerate()
                .filter(|(_, item)| key_of(item) == key);
            let first = matches.next().map(|(index, _)| index);
            if matches.next().is_some() {
                None
            } else {
                first
            }
        });
        let read = lookup.clone();
        let item = self.project(
            move |items| read(items).map(|index| items[index].clone()),
            move |items, value| {
                let (Some(index), Some(value)) = (lookup(items), value) else {
                    return;
                };
                // Reuse the same unique-key lookup to reject identity changes:
                // replacing this slot must leave it the unique addressed slot.
                let previous = std::mem::replace(&mut items[index], value);
                if lookup(items) != Some(index) {
                    items[index] = previous;
                }
            },
        );
        item.guard_presence()
    }
}

impl<T: Clone + PartialEq + 'static> SignalBinding<Option<T>> {
    /// Present an absent optional value using an explicit display-only fallback.
    /// Writes update Some only: they never manufacture a missing value. Presence
    /// is still observable through the original binding. The owner should retire
    /// or disable the missing control; the fallback also makes teardown reads safe.
    /// New gestures are refused synchronously while absent. Owner-specific gesture
    /// semantics and expired-writer rejection survive this projection.
    pub fn present_or(&self, fallback: T) -> SignalBinding<T> {
        self.guard_presence().project(
            move |value| value.clone().unwrap_or_else(|| fallback.clone()),
            |value, next| {
                if let Some(value) = value {
                    *value = next;
                }
            },
        )
    }

    // Guard the existing projected lease factory, rather than create another
    // transaction mechanism. Check both sides of acquisition: a custom owner
    // may change presence while acquiring its lease.
    /// Guard access through the binding presence predicate.
    fn guard_presence(&self) -> Self {
        let source = self.clone();
        self.clone().with_edit(move || {
            source.peek()?;
            let edit = source.begin_edit()?;
            edit.binding().peek()?;
            Some(edit)
        })
    }
}

/// A synchronous editing lease. Drop cancels; commit ends one user gesture.
/// Cloned preview bindings must reject writes after the lease has ended.
#[must_use = "dropping an edit cancels it"]
pub struct SignalEdit<T: 'static> {
    binding: SignalBinding<T>,
    finish: Option<Box<dyn FnOnce(bool)>>,
}
impl<T: 'static> SignalEdit<T> {
    /// Construct a lease; finish receives true on commit and false on cancellation.
    pub fn new(binding: SignalBinding<T>, finish: impl FnOnce(bool) + 'static) -> Self {
        let active = Rc::new(std::cell::Cell::new(true));
        let writable = active.clone();
        let write = binding.write.clone();
        let binding = SignalBinding {
            id: SignalBindingId(BindingIdentity::Accessor(Rc::new(()))),
            get: binding.get.clone(),
            peek: binding.peek.clone(),
            write: Rc::new(move |value| writable.get() && write(value)),
            whole: binding.whole.clone(),
            begin: None,
        };
        Self {
            binding,
            finish: Some(Box::new(move |commit| {
                active.set(false);
                finish(commit);
            })),
        }
    }
    /// The writer authorized for this gesture only.
    pub fn binding(&self) -> &SignalBinding<T> {
        &self.binding
    }
    /// Commit and release ownership.
    pub fn commit(mut self) {
        if let Some(finish) = self.finish.take() {
            finish(true);
        }
    }
    /// Cancel and release ownership.
    pub fn cancel(self) {
        drop(self);
    }
}
impl<T: Clone + PartialEq + 'static> SignalEdit<T> {
    /// Project the authorized writer, retaining the same ownership lease.
    pub fn project<U: Clone + PartialEq + 'static>(
        mut self,
        get: impl Fn(&T) -> U + 'static,
        set: impl Fn(&mut T, U) + 'static,
    ) -> SignalEdit<U> {
        SignalEdit {
            binding: self.binding.project(get, set),
            finish: self.finish.take(),
        }
    }
}
impl<T: 'static> Drop for SignalEdit<T> {
    fn drop(&mut self) {
        if let Some(finish) = self.finish.take() {
            finish(false);
        }
    }
}

impl<T: Clone + 'static> From<Signal<T>> for SignalBinding<T> {
    fn from(source: Signal<T>) -> Self {
        let id = SignalBindingId(BindingIdentity::Signal(source.id()));
        let mut binding = Self::with_writer(source.read_only(), move |value| {
            source.set(value);
            true
        });
        binding.id = id;
        binding
    }
}

impl<T: Clone + 'static> From<&Signal<T>> for SignalBinding<T> {
    fn from(source: &Signal<T>) -> Self {
        source.clone().into()
    }
}
impl<T: 'static> From<&SignalBinding<T>> for SignalBinding<T> {
    fn from(source: &SignalBinding<T>) -> Self {
        source.clone()
    }
}

impl<T: Clone + PartialEq + 'static> Signal<T> {
    /// Bind a writable field of this signal without creating a second cell.
    ///
    /// Reads are synchronous and tracked; writes replace only the selected field
    /// of the latest parent value. See [`SignalBinding::project`] for the
    /// projection contract. Unlike a derived signal, this view needs no settlement
    /// before an imperative read or write.
    pub fn project<U: Clone + PartialEq + 'static>(
        &self,
        get: impl Fn(&T) -> U + 'static,
        set: impl Fn(&mut T, U) + 'static,
    ) -> SignalBinding<U> {
        SignalBinding::from(self.clone()).project(get, set)
    }
}

/// Bind a total, named field path without a second writable signal.
///
/// The source expression is evaluated once. Reads and writes use
/// [`Signal::project`], so writes preserve the current values of sibling fields.
/// Optional parents and collection indexing deliberately require an explicit
/// projection with application-defined missing-value behavior.
///
/// ```standalone_crate
/// # use openapp_signals as openapp;
/// use openapp::{field, Signal};
/// #[derive(Clone, PartialEq)]
/// struct Point { x: i32, y: i32 }
/// let point = Signal::new(Point { x: 1, y: 2 });
/// field!(point, x).set_if_changed(3);
/// assert_eq!(point.peek().y, 2);
/// ```
#[macro_export]
macro_rules! field {
    ($source:expr, $($field:ident).+ $(,)?) => {{
        let source = &$source;
        source.project(
            |parent| parent.$($field).+.clone(),
            |parent, value| parent.$($field).+ = value,
        )
    }};
}
