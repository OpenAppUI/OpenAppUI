# Selection preview benchmark

This standalone workspace measures the production `AggregateBinding` API without
pulling the UI renderer or the framework's test-only dependencies into a timing
binary. It keeps `Eq`-only keys and uses the same source checkout as the caller.

```sh
cargo run --release --locked --manifest-path benchmarks/selection-edit/Cargo.toml
```

Each case selects the last K rows out of N `(u32, u32)` records. It reports the
median of five batches, after one warm-up preview, plus session creation and the
first preview after reversing the rows. Selector calls are counted in a separate
const-specialized run; timing runs contain no counter increment. Cancellation is
checked after each batch. No renderer, frame scheduling, or field text parsing is
included, so these are algorithm measurements rather than UI latency guarantees.

Linux x86_64, Rust 1.96, release `opt-level=3`, 2026-11-08. Baseline framework
commit: `4a140709819f0f5edb1946f374d235dab0cf8a6d`; run the same harness with
that version of `aggregate_binding.rs` to reproduce the before measurement.
The position-cache results below were recorded at `dc21c0b80d`, before the
further snapshot-reuse change measured in the second section.

| Rows / selected | Before preview (µs) | Cached preview (µs) | Before key calls | Cached key calls |
| --- | ---: | ---: | ---: | ---: |
| 100 / 1 | 1.601 | 0.939 | 600 | 6 |
| 1,000 / 100 | 902.571 | 7.944 | 570,300 | 600 |
| 10,000 / 1,000 | 91,693.724 | 74.954 | 57,003,000 | 6,000 |

For the largest case, session creation changed from 29,473 to 14,044 µs;
the first preview after reversing rows changed from 18,879 to 787 µs.
Creation and invalidated hints still fall back to linear key searches. The
optimization targets repeated previews, not arbitrary collection indexing.
Whole-row snapshots still follow `SignalBinding`'s existing ownership semantics;
expensive row clones may therefore dominate applications with larger payloads.

The cache contains only candidate positions for captured keys. Each lookup
validates the key against the current row, and a failed validation searches the
current collection. Missing keys are searched again on later reads. Values are
never cached, and no extra editable signal, hash-key requirement, persistent
registry, or history owner is introduced. The signal tests cover lookup budgets,
reorder/insertion/deletion, missing identities, conflict refusal, and undo/redo.

## Payload snapshot benchmark

```sh
cargo run --release --locked --manifest-path benchmarks/selection-edit/Cargo.toml --bin payload
```

This second executable selects 100 of 1,000 rows, each carrying a 1 KiB heap
payload. It exercises both direct previews and the uniform widget binding,
which adds projection and write-result handling. Nine batches of 100 previews
are timed; collection reads are counted in a separate pass. Both compared
versions include the position cache above. The before revision is
`dc21c0b80d`; the optimization reuses the already-verified post-write snapshot
and returns the known change result to widget bindings.

| Path | Before (µs/preview) | After (µs/preview) | Collection reads before → after |
| --- | ---: | ---: | ---: |
| Direct session preview | 1,103.462 | 987.602 | 7 → 6 |
| Uniform widget binding | 1,510.509 | 1,242.334 | 12 → 9 |

The widget-binding case is about 18% faster in this run and reads 25% fewer
collection reads (each returns an owned snapshot). The read-count reduction is deterministic; absolute timings
vary with allocation costs and row shape. The post-write value still comes from
the owner, preserving normalization, write-refusal checks and history contents.
No optimistic-conflict check is removed. This benchmark excludes text parsing,
layout and painting.

## Repeated values and empty selections

```sh
cargo run --release --locked --manifest-path benchmarks/selection-edit/Cargo.toml --bin payload -- --no-op
```

The same 1,000-row, 1 KiB payload fixture can repeatedly request the already
previewed value. Comparing revision `84d1044f71` with the no-op shortcut:

| Path | Before (µs/preview) | After (µs/preview) | Collection reads before → after |
| --- | ---: | ---: | ---: |
| Direct repeated preview | 291.985 | 146.069 | 4 → 2 |
| Uniform binding repeated write (control) | 73.131 | 73.799 | 1 → 1 |

`replace` still validates the expected value before recognizing a no-op. It then
returns that owned snapshot instead of entering the setter and reading again.
The widget binding already skips equal writes; its unchanged control result is
expected. Session completion and external conflicts still reject repeated values.

An empty `AggregateBinding::set` also now returns before accessing the collection;
a regression test requires zero collection reads and no owner-writer invocation.
This avoids cloning a collection that cannot contain any selected rows, while
leaving nonempty-selection edits on the existing binding path.

## Cloning edit handles

```sh
cargo run --release --locked --manifest-path benchmarks/selection-edit/Cargo.toml --bin handles
```

An aggregate edit previously owned a duplicate original-value vector in addition
to the session's immutable original snapshot. Deriving `Clone` copied that entire
vector for every handle passed to a callback or widget. Aggregate edits now use
the session's original snapshot directly, so each handle clone shares its owner.
This also removes one redundant collection read at session creation.

Comparing revision `574a97a9ec` against the shared-snapshot implementation, with
1,000 selected 1 KiB property values and 100 handle clones per batch:

| Measurement | Before | After |
| --- | ---: | ---: |
| Property payload clones per handle | 1,000 | 0 |
| Median time for 100 handle clones | 25,536.919 µs | 0.210 µs |

Timing is the median of nine batches, with payload-copy counting in a separate
const-specialized pass. The very small after timing represents reference-count
operations near timer precision; the stable result is eliminating all property
copies. This does not measure complete widget construction. Clones still share
completion/errors, and relative previews, cancel and history use the same
original values even after the first handle is dropped.
