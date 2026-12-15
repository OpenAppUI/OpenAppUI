//! W-42.1 WITNESS — Mapped re-emits inner changes with **identical** `{start,
//! len}`; Chained offsets `m2` changes by the live `m1.len()` and re-emits `m1`
//! changes **verbatim**.
//! Card: p5m-42 (docs/build/phase5.0-Model/p5m-42-mapped-chained-list-models.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-42.1).
//!
//! Observable (band-aid-immune, AP#15) — **two real ordered captured-change
//! buffers**, each filled by a real `subscribe`d listener through the real proxy
//! re-emit path, asserted element-by-element on the actual `{start, len}` /
//! `{from, to, len}` payloads — never a return value / bool / proxy flag.
//!
//!   1. **Mapped verbatim buffer.** Wrap an inner `i32` model in
//!      `MappedListModel::new(inner, |x: &i32| x.to_string())` (a real
//!      `M::Item != U` projection, `i32 -> String`). `subscribe` to the MAPPED
//!      proxy, cloning each `&ListChange` into the buffer. Drive an inner
//!      `Inserted{start:2,len:3}` plus a `Removed`, an `Updated`, and a `Moved`
//!      (full variant coverage). Assert the mapped buffer holds **exactly** those
//!      changes with **identical** `{start, len}` (and verbatim `Moved`),
//!      element-by-element — AND `item(k)` over the mapped proxy returns the
//!      **projected** content (`Some("…")`, the actual `F`-applied value, not a
//!      default).
//!
//!   2. **Chained boundary-offset buffer.** Build
//!      `ChainedListModel::new(Rc::new(m1), Rc::new(m2))` where `m1.len() == 4`.
//!      `subscribe` to the CHAINED proxy, capturing into a second buffer. Drive an
//!      **m1** `Inserted{start:1,len:2}` and an **m2** `Inserted{start:0,len:3}`.
//!      Assert the chained buffer holds, in order: the m1 change **verbatim**
//!      (`Inserted{start:1,len:2}`) and the m2 change **offset by `m1.len()`**
//!      (`Inserted{start:0+4,len:3}` == `Inserted{start:4,len:3}`), element-by-
//!      element. Cross-check `item(4)` over the chained proxy returns m2's row 0
//!      (the boundary is positionally correct).
//!
//! Wrong-fixes this catches (per the card §4 is_red matrix):
//!   - **Chained forgetting the `m1.len()` offset** (re-emits m2's `{start:0}`
//!     as `{start:0}`) → the m2 buffer entry asserts `{start:4}` and fails.
//!   - **Chained using a stale/constant offset** (hardcoded `0` or a captured-at-
//!     construction `m1.len()` that ignores live growth) → boundary `start`
//!     wrong (the dedicated live-growth case below pins this).
//!   - **Mapped dropping a change** (re-emit `match` misses a variant, e.g.
//!     swallows `Moved`) → mapped buffer too short / missing the `Moved`.
//!   - **Mapped duplicating a change** (double-fire) → mapped buffer too long.
//!   - **Mapped translating instead of forwarding** (applies an offset it should
//!     not) → the `{start, len}` no longer matches the inner change identically.
//!
//! A bool / return-value band-aid cannot simultaneously satisfy *Mapped
//! identical-payload-and-count* AND *Chained offset-by-exactly-`m1.len()` on the
//! boundary entry*.
//!
//! is_red = true (conceptual) — GREEN against the correct wiring (Mapped forwards
//! verbatim; Chained offsets m2 by the live `m1.len()`, m1 verbatim), RED under
//! each named wrong-fix above.
//!
//! Greening mechanism (traced end-to-end to the observable):
//!   - **Mapped:** `MappedListModel::new` calls `inner.subscribe(listener)` where
//!     `listener` clones the `&ListChange` and `notify`s it through the proxy's
//!     own registry (DD-42a/f). On the inner `Inserted{start:2,len:3}` the inner
//!     notify (p5m-02 DD5 registration-order) fires this listener synchronously →
//!     it forwards the IDENTICAL change into the proxy registry → the witness
//!     downstream listener captures `Inserted{start:2,len:3}` verbatim. `item(k)`
//!     (DD-42b) routes `inner.item(k).map(&F)` → the projected `Some("…")`.
//!   - **Chained:** `ChainedListModel::new` subscribes to both halves. The m1
//!     listener forwards verbatim (DD-42d) → buffer gets `Inserted{start:1,len:2}`.
//!     The m2 listener reads `self.m1.len()` (live == 4) at re-emit time, builds
//!     `Inserted{start: change.start + 4, len: change.len}`, and `notify`s it →
//!     buffer gets `Inserted{start:4,len:3}`. `item(4)` (DD-42d split arithmetic)
//!     routes to `m2.item(4 - 4) = m2.item(0)` → m2's row-0 content.
//!
//! In-test fixture (greenfield, self-contained): to drive real inner mutations —
//! including a `Moved`, which `VecModel` (p5m-03) does not emit — without
//! depending on p5m-03's landing order, the witness uses a tiny hand-written
//! `impl ListModel` (`TestList`) holding a `Vec<i32>` plus the public
//! `#[doc(hidden)]` `ListSubstrate` (which owns the real `Notifier<ListChange>`).
//! Its `push`/`insert`/`remove`/`update`/`mv` helpers build the exact
//! `ListChange{start,len}` / `Moved{from,to,len}` and `emit` them through the
//! genuine `notify` body. This is the §4-specified fixture.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{
    ChainedListModel, ListChange, ListModel, MappedListModel, Notifier, Subscription,
};

/// A minimal hand-written `ListModel` fixture: a `Vec<i32>` backing plus the
/// real p5m-01 substrate. Each mutator computes the exact `{start, len}` (or
/// `{from, to, len}` for `mv`) from live state and emits it through the genuine
/// `Notifier::notify`. `subscribe` delegates to the substrate, so a proxy's
/// `new()` subscribes through the real seam and the proxy re-emit fires on the
/// real notify path.
struct TestList {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

impl TestList {
    fn from(items: Vec<i32>) -> Self {
        TestList {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }
    }

    /// Append one row; emits `Inserted { start: old_len, len: 1 }`.
    #[allow(dead_code)]
    fn push(&self, value: i32) {
        let start = self.rows.borrow().len();
        self.rows.borrow_mut().push(value);
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }

    /// Insert `len` consecutive rows starting at `start`; emits a single
    /// `Inserted { start, len }`.
    fn insert_run(&self, start: usize, values: &[i32]) {
        let mut rows = self.rows.borrow_mut();
        for (k, v) in values.iter().enumerate() {
            rows.insert(start + k, *v);
        }
        let len = values.len();
        drop(rows);
        self.notifier.notify(&ListChange::Inserted { start, len });
    }

    /// Remove one row at `index`; emits `Removed { start: index, len: 1 }`.
    fn remove(&self, index: usize) {
        self.rows.borrow_mut().remove(index);
        self.notifier.notify(&ListChange::Removed {
            start: index,
            len: 1,
        });
    }

    /// Replace the row at `index`; emits `Updated { start: index, len: 1 }`.
    fn update(&self, index: usize, value: i32) {
        self.rows.borrow_mut()[index] = value;
        self.notifier.notify(&ListChange::Updated {
            start: index,
            len: 1,
        });
    }

    /// Move one row from `from` to `to`; emits `Moved { from, to, len: 1 }`.
    /// (Backing reorder kept faithful so `item()` stays consistent, though the
    /// witness asserts the emitted payload, not the backing order, for `Moved`.)
    fn mv(&self, from: usize, to: usize) {
        let mut rows = self.rows.borrow_mut();
        let v = rows.remove(from);
        rows.insert(to, v);
        drop(rows);
        self.notifier
            .notify(&ListChange::Moved { from, to, len: 1 });
    }
}

impl ListModel for TestList {
    type Item = i32;

    fn len_untracked(&self) -> usize {
        self.rows.borrow().len()
    }

    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for TestList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

/// W-42.1 part 1 — Mapped re-emits every inner change VERBATIM (identical
/// `{start, len}`, verbatim `Moved`), and `item()` returns the projected value.
#[test]
fn mapped_re_emits_inner_changes_verbatim_and_projects_item() {
    // Inner model with 5 rows. The projection `i32 -> String` exercises a real
    // `M::Item != U` map (so a band-aid that forwards the inner item type would
    // not even type-check at the buffer).
    let inner = TestList::from(vec![10, 20, 30, 40, 50]);
    let mapped = MappedListModel::new(inner, |x: &i32| x.to_string());

    // The Mapped verbatim buffer — the band-aid-immune observable.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = mapped.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Drive a full variant sweep on the INNER model. Mapped owns its inner BY
    // VALUE (DD-42e), so the witness reaches it through the proxy's
    // `#[doc(hidden)]` test accessor `inner_ref_for_test()` (the same
    // `_for_test` convention `ListSubstrate` uses; never advertised v0.1
    // surface). Each mutation fires the inner notify → the proxy's verbatim
    // re-emit closure → the buffer.
    drive_inner_mapped(&mapped);

    // The exact ordered inner change stream we drove (see `drive_inner_mapped`):
    //   Inserted { start: 2, len: 3 }
    //   Removed  { start: 1, len: 1 }
    //   Updated  { start: 0, len: 1 }
    //   Moved    { from: 3, to: 0, len: 1 }
    let expected_verbatim = vec![
        ListChange::Inserted { start: 2, len: 3 },
        ListChange::Removed { start: 1, len: 1 },
        ListChange::Updated { start: 0, len: 1 },
        ListChange::Moved {
            from: 3,
            to: 0,
            len: 1,
        },
    ];

    // Count: no dropped variant, no double-fire.
    assert_eq!(
        buf.borrow().len(),
        expected_verbatim.len(),
        "Mapped must re-emit exactly the inner changes (no drop, no duplicate)"
    );

    // Element-by-element identical payloads — a translation (offset) or a missing
    // variant fails HERE, on the actual `{start, len}` / `{from, to, len}`.
    for (k, want) in expected_verbatim.iter().enumerate() {
        assert_eq!(
            &buf.borrow()[k],
            want,
            "Mapped change #{k} must be re-emitted VERBATIM (identical payload)"
        );
    }
    assert_eq!(
        *buf.borrow(),
        expected_verbatim,
        "the Mapped buffer must equal the inner change stream verbatim, in order"
    );

    // `item()` returns the PROJECTED content — the real `F`-applied String, not a
    // default. After the scripted mutations the inner rows are a known sequence;
    // we assert the projected value at a couple of positions.
    //
    // Backing after the sweep (see `drive_inner_mapped`): start [10,20,30,40,50]
    //   insert_run(2,[60,70,80]) -> [10,20,60,70,80,30,40,50]
    //   remove(1)                -> [10,60,70,80,30,40,50]
    //   update(0,99)             -> [99,60,70,80,30,40,50]
    //   mv(3,0)                  -> [80,99,60,70,30,40,50]
    assert_eq!(
        mapped.item(0),
        Some("80".to_string()),
        "item(0) must be the F-applied projection of the inner row, not a default"
    );
    assert_eq!(
        mapped.item(1),
        Some("99".to_string()),
        "item(1) must be the projected value of the updated inner row"
    );
    assert_eq!(mapped.len(), 7, "Mapped len mirrors the inner len");
    assert_eq!(mapped.item(7), None, "out-of-range maps to None");
}

/// Drive the scripted inner-change sweep on a Mapped proxy via its
/// `#[doc(hidden)]` `inner_ref_for_test()` accessor (Mapped owns its inner by
/// value, DD-42e).
fn drive_inner_mapped<F: Fn(&i32) -> String>(mapped: &MappedListModel<TestList, String, F>) {
    let inner = mapped.inner_ref_for_test();
    inner.insert_run(2, &[60, 70, 80]); // Inserted { start: 2, len: 3 }
    inner.remove(1); // Removed { start: 1, len: 1 }
    inner.update(0, 99); // Updated { start: 0, len: 1 }
    inner.mv(3, 0); // Moved { from: 3, to: 0, len: 1 }
}

/// W-42.1 part 2 — Chained re-emits m1 verbatim and offsets m2 by the live
/// `m1.len()`; the boundary `item()` is positionally correct.
#[test]
fn chained_re_emits_m1_verbatim_and_offsets_m2_by_m1_len() {
    // m1 has 4 rows; m2 has 3. The boundary sits at chained index 4.
    let m1 = Rc::new(TestList::from(vec![0, 1, 2, 3])); // m1.len() == 4
    let m2 = Rc::new(TestList::from(vec![100, 200, 300]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    // The Chained boundary-offset buffer — the band-aid-immune observable.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = chained.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Drive an m1 change (verbatim) then an m2 change (offset by the live
    // m1.len()). The m1 insert grows m1 from 4 to 6, so the offset applied to
    // the subsequent m2 change is the LIVE 6 — asserted against `m1.len()` read
    // after the m1 mutation, not a hardcoded constant.
    m1.insert_run(1, &[8, 9]); // m1 Inserted { start: 1, len: 2 } -> verbatim
    m2.insert_run(0, &[400, 500, 600]); // m2 Inserted { start: 0, len: 3 }

    let live_offset = m1.len(); // == 6
    assert_eq!(live_offset, 6, "m1 grew to 6 after the verbatim insert");

    // The m2 change we drove was `Inserted { start: M2_START, len: 3 }`; the
    // chained view must re-emit it at `M2_START + live_offset`.
    const M2_START: usize = 0;
    let m2_expected_start = M2_START + live_offset; // 0 + 6 == 6

    // Ordered expected: m1 verbatim, then m2 offset by the LIVE m1.len().
    let expected = vec![
        ListChange::Inserted { start: 1, len: 2 }, // m1 verbatim
        ListChange::Inserted {
            start: m2_expected_start, // m2 offset by live m1.len() == 6
            len: 3,
        },
    ];

    assert_eq!(
        buf.borrow().len(),
        2,
        "Chained must re-emit exactly the two inner changes (one per half)"
    );
    assert_eq!(
        buf.borrow()[0],
        ListChange::Inserted { start: 1, len: 2 },
        "the m1 change must be re-emitted VERBATIM"
    );
    assert_eq!(
        buf.borrow()[1],
        ListChange::Inserted {
            start: m2_expected_start,
            len: 3
        },
        "the m2 change must be re-emitted OFFSET by the live m1.len() ({live_offset})"
    );
    assert_eq!(
        *buf.borrow(),
        expected,
        "the Chained buffer must equal [m1 verbatim, m2 offset by m1.len()], in order"
    );

    // Cross-check the boundary `item()`: at chained index == m1.len(), the first
    // row of m2 is returned (the split is positionally correct).
    let split = m1.len(); // 6
    assert_eq!(
        chained.len(),
        m1.len() + m2.len(),
        "len == m1.len()+m2.len()"
    );
    assert_eq!(
        chained.item(split - 1),
        m1.item(split - 1),
        "the last m1 position routes to m1"
    );
    assert_eq!(
        chained.item(split),
        m2.item(0),
        "the boundary index (== m1.len()) routes to m2's row 0"
    );
    assert_eq!(
        chained.item(split),
        Some(400),
        "m2's row 0 after the insert is 400 — the boundary item content is correct"
    );
}

/// W-42.1 part 2 (offset liveness) — the m2 offset is read LIVE at re-emit time,
/// NOT frozen at construction. Catches a captured-at-construction `m1.len()`.
#[test]
fn chained_m2_offset_is_read_live_not_frozen_at_construction() {
    // At construction m1.len() == 4. A wrong-fix that captures the offset here
    // would forever offset m2 by 4.
    let m1 = Rc::new(TestList::from(vec![0, 1, 2, 3])); // len 4 at construction
    let m2 = Rc::new(TestList::from(vec![100]));
    let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));

    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub: Subscription = chained.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Grow m1 AFTER construction so the live length diverges from the
    // construction-time value (4 -> 7).
    m1.push(4); // verbatim Inserted { start: 4, len: 1 }
    m1.push(5); // verbatim Inserted { start: 5, len: 1 }
    m1.push(6); // verbatim Inserted { start: 6, len: 1 }
    assert_eq!(m1.len(), 7, "m1 grew to 7 post-construction");

    // Now drive an m2 change. Its offset MUST be the live 7, not the frozen 4.
    m2.update(0, 999); // m2 Updated { start: 0, len: 1 } -> offset by live 7

    let last = buf.borrow().last().cloned().expect("m2 change re-emitted");
    assert_eq!(
        last,
        ListChange::Updated { start: 7, len: 1 },
        "the m2 offset must be the LIVE m1.len() (7), not the construction-time value (4)"
    );

    // And the boundary item() also tracks the live split.
    assert_eq!(
        chained.item(7),
        m2.item(0),
        "the live split routes chained index 7 to m2 row 0"
    );
}
