//! Std-only test-reset declarations (public API audit A1, decision 3).
//!
//! A published crate declares its owned test-state resets here and hands them
//! out as plain std data from its `#[doc(hidden)] __test_resets()`; the
//! workspace-only `openapp-test-worker` adapts that data into its guarded
//! registry (`openapp_test_worker::reset_registry::declare`). No published
//! signature names a test-worker type, so the test worker stays `publish =
//! false` and depends on nothing. Workspace-only and outside semver (P10):
//! compiled under `__test-support` only.
//!
//! This crate is the floor every reset-owning crate already depends on, so it
//! also owns the one process-wide `Lifetime` table: a live fixture or restore
//! guard anywhere in the graph blocks every composed reset, whichever crates a
//! registry declared, because every crate's declaration carries `LIFETIMES`.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Where the declared state may be reset (mirrors the registry's affinity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affinity {
    /// Process state protected by its owner can be reset on any thread.
    AnyThread,
    /// Thread-local or framework state belongs to the registry's creating thread.
    OwnerThread,
}

/// One owner's callback and the slots it restores.
#[derive(Clone, Copy, Debug)]
pub struct Reset {
    id: &'static str,
    affinity: Affinity,
    slots: &'static [&'static str],
    callback: fn(),
}
impl Reset {
    /// Declare a callback from its owning module's `register_resets` function.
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
}

/// Collecting a declaration never refuses; the adapting registry checks
/// duplicate ids and empty slot lists when it composes the declarations.
pub type Refused = std::convert::Infallible;

/// The collector a module's `register_resets` fills.
#[derive(Default)]
pub struct Resets {
    resets: Vec<Reset>,
}
impl Resets {
    /// Record one owner; validation belongs to the adapting registry.
    pub fn register(&mut self, reset: Reset) -> Result<(), Refused> {
        self.resets.push(reset);
        Ok(())
    }
}

/// One std-only reset: `(id, owner_thread, slots, callback)`.
pub type Declaration = (&'static str, bool, &'static [&'static str], fn());
/// A process-wide quiescence fence: `(id, begin, end)`. `begin` either refuses
/// with `(owner, reason)` or marks a reset as running until `end`.
pub type Fence = (
    &'static str,
    fn() -> Result<(), (&'static str, &'static str)>,
    fn(),
);
/// A crate's complete declaration: its resets plus the fences that guard them.
pub type Declarations = (Vec<Declaration>, Vec<Fence>);

/// Collect one crate's resets into std-only data, fenced by `LIFETIMES`.
pub fn declarations(register: impl FnOnce(&mut Resets) -> Result<(), Refused>) -> Declarations {
    let mut collected = Resets::default();
    let Ok(()) = register(&mut collected);
    let resets = collected
        .resets
        .into_iter()
        .map(|r| {
            (
                r.id,
                r.affinity == Affinity::OwnerThread,
                r.slots,
                r.callback,
            )
        })
        .collect();
    (resets, vec![LIFETIMES])
}

struct Owners {
    owners: BTreeMap<&'static str, (usize, &'static str)>,
    resetting: bool,
}
static OWNERS: Mutex<Owners> = Mutex::new(Owners {
    owners: BTreeMap::new(),
    resetting: false,
});
fn owners() -> std::sync::MutexGuard<'static, Owners> {
    OWNERS.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Owned fixture/service lifetime that blocks resets through every composition.
/// Hold it through teardown; the last guard for an owner removes that owner.
#[must_use]
pub struct Lifetime {
    owner: &'static str,
}
impl Lifetime {
    /// Enter an actual owned lifetime. Merely declaring callbacks cannot bypass it.
    pub fn enter(owner: &'static str, reason: &'static str) -> Self {
        assert!(!owner.is_empty(), "a reset lifetime must name its owner");
        let mut owners = owners();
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
        let mut owners = owners();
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

fn begin_reset() -> Result<(), (&'static str, &'static str)> {
    let mut owners = owners();
    if let Some((&owner, &(_, reason))) = owners.owners.iter().next() {
        return Err((owner, reason));
    }
    if owners.resetting {
        return Err((LIFETIMES.0, "another process reset is running"));
    }
    owners.resetting = true;
    Ok(())
}
fn end_reset() {
    owners().resetting = false;
}

/// The process-wide lifetime fence every crate's declaration carries.
pub const LIFETIMES: Fence = (
    "openapp_trace::__test_reset::lifetimes",
    begin_reset,
    end_reset,
);
