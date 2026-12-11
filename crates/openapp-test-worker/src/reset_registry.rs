//! Declared test-state resets. Callback access stays inside this registry.
//! Registration order is dependency order. A reset preflights the complete
//! selection before calling anything, so refusal cannot partially clear state.
use std::{
    fmt,
    thread::{self, ThreadId},
};

#[derive(Default)]
struct LifetimeOwners {
    owners: std::collections::BTreeMap<&'static str, (usize, &'static str)>,
    resetting: bool,
}
fn lifetimes() -> &'static std::sync::Mutex<LifetimeOwners> {
    static OWNERS: std::sync::OnceLock<std::sync::Mutex<LifetimeOwners>> =
        std::sync::OnceLock::new();
    OWNERS.get_or_init(|| std::sync::Mutex::new(LifetimeOwners::default()))
}

/// Owned fixture/service lifetime that blocks resets through every composition.
/// Hold it through teardown; the last guard for an owner removes that owner.
#[must_use]
pub struct Lifetime {
    owner: &'static str,
}
impl Lifetime {
    /// Enter an actual owned lifetime. Merely registering callbacks cannot bypass it.
    pub fn enter(owner: &'static str, reason: &'static str) -> Self {
        assert!(!owner.is_empty(), "a reset lifetime must name its owner");
        let mut owners = lifetimes()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        assert!(
            !owners.resetting,
            "owned lifetime {owner} cannot enter during a process reset"
        );
        let entry = owners.owners.entry(owner).or_insert((0, reason));
        entry.0 = entry
            .0
            .checked_add(1)
            .expect("reset lifetime count overflow");
        Self { owner }
    }
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        let mut owners = lifetimes()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let entry = owners
            .owners
            .get_mut(self.owner)
            .expect("reset lifetime owner disappeared");
        entry.0 -= 1;
        if entry.0 == 0 {
            owners.owners.remove(self.owner);
        }
    }
}

/// Where the declared state may be reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affinity {
    /// Process state protected by its owner can be reset on any thread.
    AnyThread,
    /// Thread-local or framework state belongs to the registry's creating thread.
    OwnerThread,
}

/// One owner's actual callback and the slots it restores.
/// The callback is private; callers cannot bypass registry preflight.
pub struct Reset {
    id: &'static str,
    affinity: Affinity,
    slots: &'static [&'static str],
    callback: fn(),
}
impl Reset {
    /// Declare a callback from its owning crate's `register_resets` function.
    pub const fn new(
        id: &'static str,
        affinity: Affinity,
        slots: &'static [&'static str],
        callback: fn(),
    ) -> Self {
        Self {
            id,
            affinity,
            slots,
            callback,
        }
    }
    /// Stable module-qualified declaration identity.
    pub fn id(&self) -> &'static str {
        self.id
    }
    /// State slots restored by the callback, including transitive effects.
    pub fn slots(&self) -> &'static [&'static str] {
        self.slots
    }
    /// Declared thread ownership.
    pub fn affinity(&self) -> Affinity {
        self.affinity
    }
}

/// Refusal names the declaration or lifecycle guard that blocked the reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Registering another callback under this identity would hide an owner.
    DuplicateId(&'static str),
    /// A requested declaration was never registered in this feature world.
    UnknownId(String),
    /// The selected thread-local owner belongs to another thread.
    WrongThread(&'static str),
    /// Live fixture/service ownership prevents a safe reset.
    Busy {
        guard: &'static str,
        reason: &'static str,
    },
    /// A declaration cannot describe anonymous state.
    EmptyDeclaration(&'static str),
}
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "duplicate test reset declaration {id}"),
            Self::UnknownId(id) => write!(f, "unregistered test reset declaration {id}"),
            Self::WrongThread(id) => write!(f, "test reset {id} belongs to another thread"),
            Self::Busy { guard, reason } => write!(f, "test reset refused by {guard}: {reason}"),
            Self::EmptyDeclaration(id) => write!(f, "test reset {id} must name its affected slots"),
        }
    }
}
impl std::error::Error for Refused {}

struct Guard {
    id: &'static str,
    check: fn() -> Option<&'static str>,
}

/// A declared process-wide quiescence fence: `begin` refuses with
/// `(owner, reason)` or marks a reset running until `end`.
struct Fence {
    id: &'static str,
    begin: fn() -> Result<(), (&'static str, &'static str)>,
    end: fn(),
}

/// A composed set of reset declarations, bound to its creating worker/clock scope.
/// It does not reset automatically on construction, registration or drop.
pub struct Registry {
    owner: ThreadId,
    resets: Vec<Reset>,
    guards: Vec<Guard>,
    fences: Vec<Fence>,
}
impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}
impl Registry {
    /// Compose this registry on the thread that owns the fixture state.
    pub fn new() -> Self {
        Self {
            owner: thread::current().id(),
            resets: Vec::new(),
            guards: Vec::new(),
            fences: Vec::new(),
        }
    }
    /// Register one owner. Duplicate ids and empty slot declarations are refused.
    pub fn register(&mut self, reset: Reset) -> Result<(), Refused> {
        if self.resets.iter().any(|old| old.id == reset.id) {
            return Err(Refused::DuplicateId(reset.id));
        }
        if reset.id.is_empty()
            || reset.slots.is_empty()
            || reset.slots.iter().any(|slot| slot.is_empty())
        {
            return Err(Refused::EmptyDeclaration(reset.id));
        }
        self.resets.push(reset);
        Ok(())
    }
    /// Add an owner's quiescence check. Every guard runs before any callback.
    pub fn guard(
        &mut self,
        id: &'static str,
        check: fn() -> Option<&'static str>,
    ) -> Result<(), Refused> {
        if self.guards.iter().any(|old| old.id == id) {
            return Err(Refused::DuplicateId(id));
        }
        self.guards.push(Guard { id, check });
        Ok(())
    }
    /// Read declarations in their dependency order; callback access remains private.
    pub fn declarations(&self) -> &[Reset] {
        &self.resets
    }
    /// Reset a named measurement/state selection through the same preflight flow.
    /// This preserves narrow measurement boundaries without exposing callbacks.
    pub fn reset_selected(&self, ids: &[&str]) -> Result<(), Refused> {
        for id in ids {
            if !self.resets.iter().any(|reset| reset.id == *id) {
                return Err(Refused::UnknownId((*id).to_owned()));
            }
        }
        self.run(|reset| ids.contains(&reset.id))
    }
    fn run(&self, selected: impl Fn(&Reset) -> bool) -> Result<(), Refused> {
        for reset in self.resets.iter().filter(|reset| selected(reset)) {
            if reset.affinity == Affinity::OwnerThread && self.owner != thread::current().id() {
                return Err(Refused::WrongThread(reset.id));
            }
        }
        struct ResetLease;
        impl Drop for ResetLease {
            fn drop(&mut self) {
                lifetimes()
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .resetting = false;
            }
        }
        let _lease = {
            let mut owners = lifetimes()
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some((&guard, &(_, reason))) = owners.owners.iter().next() {
                return Err(Refused::Busy { guard, reason });
            }
            if owners.resetting {
                return Err(Refused::Busy {
                    guard: "reset_registry::running",
                    reason: "another process reset is running",
                });
            }
            owners.resetting = true;
            ResetLease
        };
        // Declared fences (a published crate's own lifetime table) run after the
        // worker's own lease and before any guard or callback; each begun fence
        // ends on every return path, refusal and callback panic included.
        struct FenceLease<'a>(Vec<&'a Fence>);
        impl Drop for FenceLease<'_> {
            fn drop(&mut self) {
                for fence in self.0.iter().rev() {
                    (fence.end)();
                }
            }
        }
        let mut lease = FenceLease(Vec::new());
        for fence in &self.fences {
            if let Err((guard, reason)) = (fence.begin)() {
                return Err(Refused::Busy { guard, reason });
            }
            lease.0.push(fence);
        }
        for guard in &self.guards {
            if let Some(reason) = (guard.check)() {
                return Err(Refused::Busy {
                    guard: guard.id,
                    reason,
                });
            }
        }
        for reset in self.resets.iter().filter(|reset| selected(reset)) {
            (reset.callback)();
        }
        Ok(())
    }
}

/// Adapt a published crate's std-only reset declaration, as its `#[doc(hidden)]
/// __test_resets()` returns it — `(id, owner_thread, slots, callback)` resets
/// and `(id, begin, end)` fences — e.g.
/// `declare(&mut registry, openapp_platform::__test_resets())`. Resets register
/// in order with the same duplicate/empty refusals as [`Registry::register`];
/// a fence shared by several crates (same id) is kept once.
#[allow(clippy::type_complexity)] // spelled out: the reviewed API admits no public alias
pub fn declare(
    registry: &mut Registry,
    (resets, fences): (
        Vec<(&'static str, bool, &'static [&'static str], fn())>,
        Vec<(
            &'static str,
            fn() -> Result<(), (&'static str, &'static str)>,
            fn(),
        )>,
    ),
) -> Result<(), Refused> {
    for (id, owner_thread, slots, callback) in resets {
        let affinity = if owner_thread {
            Affinity::OwnerThread
        } else {
            Affinity::AnyThread
        };
        registry.register(Reset::new(id, affinity, slots, callback))?;
    }
    for (id, begin, end) in fences {
        if !registry.fences.iter().any(|fence| fence.id == id) {
            registry.fences.push(Fence { id, begin, end });
        }
    }
    Ok(())
}

/// Reset the composed process state after fixture/runtime teardown.
/// Thread and quiescence refusal is checked before the first callback runs.
pub fn reset_process_state(registry: &Registry) -> Result<(), Refused> {
    registry.run(|_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static FIRST: AtomicUsize = AtomicUsize::new(0);
    static SECOND: AtomicUsize = AtomicUsize::new(0);
    static LIVE: AtomicBool = AtomicBool::new(false);
    // Also safe under cargo test's concurrent unit-test runner.
    pub(super) static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn clear_first() {
        FIRST.store(0, Ordering::SeqCst);
    }
    fn clear_second() {
        SECOND.store(0, Ordering::SeqCst);
    }
    fn wrong_replacement() {
        FIRST.store(999, Ordering::SeqCst);
    }
    fn live_guard() -> Option<&'static str> {
        LIVE.load(Ordering::SeqCst).then_some("fixture is live")
    }
    fn registry() -> Registry {
        let mut r = Registry::new();
        r.register(Reset::new(
            "test::first",
            Affinity::AnyThread,
            &["FIRST"],
            clear_first,
        ))
        .unwrap();
        r.register(Reset::new(
            "test::second",
            Affinity::OwnerThread,
            &["SECOND"],
            clear_second,
        ))
        .unwrap();
        r
    }
    #[test]
    fn contaminated_slots_are_observed_clear_after_the_composed_reset() {
        let _serial = SERIAL.lock().unwrap();
        FIRST.store(11, Ordering::SeqCst);
        SECOND.store(22, Ordering::SeqCst);
        reset_process_state(&registry()).unwrap();
        assert_eq!(FIRST.load(Ordering::SeqCst), 0);
        assert_eq!(SECOND.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn duplicate_registration_cannot_replace_the_real_callback() {
        let _serial = SERIAL.lock().unwrap();
        let mut r = registry();
        assert_eq!(
            r.register(Reset::new(
                "test::first",
                Affinity::AnyThread,
                &["FIRST"],
                wrong_replacement
            )),
            Err(Refused::DuplicateId("test::first"))
        );
        FIRST.store(17, Ordering::SeqCst);
        reset_process_state(&r).unwrap();
        assert_eq!(FIRST.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn wrong_thread_refusal_happens_before_even_an_any_thread_callback() {
        let _serial = SERIAL.lock().unwrap();
        FIRST.store(31, Ordering::SeqCst);
        SECOND.store(42, Ordering::SeqCst);
        let r = registry();
        let result = thread::spawn(move || reset_process_state(&r))
            .join()
            .unwrap();
        assert_eq!(result, Err(Refused::WrongThread("test::second")));
        assert_eq!(FIRST.load(Ordering::SeqCst), 31);
        assert_eq!(SECOND.load(Ordering::SeqCst), 42);
    }
    #[test]
    fn live_guard_refusal_is_named_and_does_not_partially_clear_state() {
        let _serial = SERIAL.lock().unwrap();
        let mut r = registry();
        r.guard("test::live", live_guard).unwrap();
        FIRST.store(53, Ordering::SeqCst);
        SECOND.store(64, Ordering::SeqCst);
        LIVE.store(true, Ordering::SeqCst);
        let refused = reset_process_state(&r);
        LIVE.store(false, Ordering::SeqCst);
        assert_eq!(
            refused,
            Err(Refused::Busy {
                guard: "test::live",
                reason: "fixture is live"
            })
        );
        assert_eq!(FIRST.load(Ordering::SeqCst), 53);
        assert_eq!(SECOND.load(Ordering::SeqCst), 64);
        reset_process_state(&r).unwrap();
        assert_eq!(FIRST.load(Ordering::SeqCst), 0);
        assert_eq!(SECOND.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn unknown_selection_is_refused_before_a_known_owner_can_run() {
        let _serial = SERIAL.lock().unwrap();
        let r = registry();
        FIRST.store(75, Ordering::SeqCst);
        SECOND.store(86, Ordering::SeqCst);
        assert_eq!(
            r.reset_selected(&["test::first", "test::typo"]),
            Err(Refused::UnknownId("test::typo".to_owned()))
        );
        assert_eq!(FIRST.load(Ordering::SeqCst), 75);
        assert_eq!(SECOND.load(Ordering::SeqCst), 86);
        r.reset_selected(&["test::first"]).unwrap();
        assert_eq!(FIRST.load(Ordering::SeqCst), 0);
        assert_eq!(SECOND.load(Ordering::SeqCst), 86);
    }
}

#[cfg(test)]
mod declared_fences {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    static CLEARED: AtomicUsize = AtomicUsize::new(0);
    static HELD: AtomicBool = AtomicBool::new(false);
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static ENDS: AtomicUsize = AtomicUsize::new(0);
    fn clear() {
        assert!(
            RUNNING.load(Ordering::SeqCst),
            "callbacks run inside the fence"
        );
        CLEARED.fetch_add(1, Ordering::SeqCst);
    }
    fn begin() -> Result<(), (&'static str, &'static str)> {
        if HELD.load(Ordering::SeqCst) {
            return Err(("crate::owner", "a declared lifetime is live"));
        }
        RUNNING.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn end() {
        RUNNING.store(false, Ordering::SeqCst);
        ENDS.fetch_add(1, Ordering::SeqCst);
    }
    type Declarations = (
        Vec<(&'static str, bool, &'static [&'static str], fn())>,
        Vec<(
            &'static str,
            fn() -> Result<(), (&'static str, &'static str)>,
            fn(),
        )>,
    );
    fn decl(id: &'static str) -> Declarations {
        (
            vec![(id, true, &["crate::SLOT"], clear)],
            vec![("crate::fence", begin, end)],
        )
    }
    #[test]
    fn a_declaration_registers_its_resets_and_one_shared_fence() {
        let _serial = super::tests::SERIAL.lock().unwrap();
        let mut r = Registry::new();
        declare(&mut r, decl("crate::a")).unwrap();
        declare(&mut r, decl("crate::b")).unwrap();
        assert_eq!(
            r.declarations()
                .iter()
                .map(|d| (d.id(), d.affinity()))
                .collect::<Vec<_>>(),
            [
                ("crate::a", Affinity::OwnerThread),
                ("crate::b", Affinity::OwnerThread)
            ]
        );
        assert_eq!(r.fences.len(), 1, "the shared fence is kept once");
        assert_eq!(
            declare(&mut r, decl("crate::a")),
            Err(Refused::DuplicateId("crate::a"))
        );
        let (before, ends) = (CLEARED.load(Ordering::SeqCst), ENDS.load(Ordering::SeqCst));
        reset_process_state(&r).unwrap();
        assert_eq!(CLEARED.load(Ordering::SeqCst) - before, 2);
        assert_eq!(
            ENDS.load(Ordering::SeqCst) - ends,
            1,
            "the fence ends after the callbacks"
        );
        assert!(!RUNNING.load(Ordering::SeqCst));
    }
    #[test]
    fn a_held_fence_refuses_by_owner_before_any_callback() {
        let _serial = super::tests::SERIAL.lock().unwrap();
        let mut r = Registry::new();
        declare(&mut r, decl("crate::c")).unwrap();
        HELD.store(true, Ordering::SeqCst);
        let before = CLEARED.load(Ordering::SeqCst);
        let refused = r.reset_selected(&["crate::c"]);
        HELD.store(false, Ordering::SeqCst);
        assert_eq!(
            refused,
            Err(Refused::Busy {
                guard: "crate::owner",
                reason: "a declared lifetime is live"
            })
        );
        assert_eq!(CLEARED.load(Ordering::SeqCst), before);
        r.reset_selected(&["crate::c"]).unwrap();
        assert_eq!(CLEARED.load(Ordering::SeqCst), before + 1);
    }
    #[test]
    fn an_empty_declaration_is_refused_like_a_direct_registration() {
        let mut r = Registry::new();
        assert_eq!(
            declare(&mut r, (vec![("crate::empty", false, &[], clear)], vec![])),
            Err(Refused::EmptyDeclaration("crate::empty"))
        );
    }
}

#[cfg(test)]
mod reset_entry_race_control {
    use super::*;
    static ENTER_REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    fn callback() {
        let refused = std::thread::spawn(|| {
            std::panic::catch_unwind(|| {
                Lifetime::enter("race::late-owner", "must not enter a running reset")
            })
            .is_err()
        })
        .join()
        .unwrap();
        ENTER_REFUSED.store(refused, std::sync::atomic::Ordering::SeqCst);
    }
    #[test]
    fn a_new_owned_lifetime_cannot_enter_between_preflight_and_callback() {
        let _serial = super::tests::SERIAL.lock().unwrap();
        let mut registry = Registry::new();
        registry
            .register(Reset::new(
                "race::callback",
                Affinity::AnyThread,
                &["race::slot"],
                callback,
            ))
            .unwrap();
        reset_process_state(&registry).unwrap();
        assert!(
            ENTER_REFUSED.load(std::sync::atomic::Ordering::SeqCst),
            "a new owner entered a reset after quiescence preflight"
        );
    }
}
