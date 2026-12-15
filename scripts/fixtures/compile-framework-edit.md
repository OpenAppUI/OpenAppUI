# Framework edit used by the compile benchmark

`compile-framework-edit.patch` replays existing implementation changes from:

- `b7f5e5b39e3924a7cbd650efa82662b5efc43735`: retained rendering coverage and
  editor keyboard handling, including the paint crate's unit-test changes.
- `db077db13eb5c33665ccc30f9f3824c64816ae2c`: layout memo freshness and baseline
  measurement in the widget runtime.

The fixture changes 10 files across `openapp-paint`, `openapp-widget`, and
`openapp-widgets`: 173 added and 34 removed lines. It reaches downstream crates,
examples, integration tests, and library unit tests. It contains executable
implementation changes, not timestamp touches or comment-only edits.

`scripts/bench_compile.py` starts from the fixed code, reverses the patch to warm
the pre-edit cache, then reapplies it before measuring the entire workspace.
Both configurations replay the same implementation edit, restoring their own
exact post-edit source. `runtime.rs` also contains the independent scope-adapter
optimization in the final candidate.
The independent `test-compile-optimization.patch` fixture selects the old/new
worker implementation, runtime scope adapter and test profile. The edit fixture
is never committed in its reversed state. The runner restores it if warming fails.

If these functions change, replace the fixture with another substantial,
compilable framework edit and remeasure both configurations. The runner rejects
a patch that cannot be reversed cleanly. Do not shrink the fixture to a small
leaf-crate edit to improve the reported result.
