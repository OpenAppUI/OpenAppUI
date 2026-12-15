# Taffy 0.14.0 — OpenApp patch: recursive dispatch boundary

**Status: in use.** This copy of Taffy 0.14.0 is published as `openapp-taffy`,
and the workspace names it by `package = "openapp-taffy"`, so every OpenApp build,
including an application that takes OpenApp from crates.io, lays out with it.
`Cargo.toml` changes only the package name, description, repository and the
packaged files.

## Why

Deep widget trees recurse through Taffy's `compute_layout_with_measure`. On
Windows the compiler-expanded recursive frames were large enough that a
depth-1000 tree overflowed the deep-tree test's worker stack. Outlining the
recursive container dispatch from the terminal leaf measurement keeps each
recursive frame small.

## What changes

The implementation deltas are confined to `src/tree/taffy_tree.rs`:

- the inherent `TaffyView::compute_child_layout` dispatch is `inline(never)` on
  Windows and `inline(always)` elsewhere;
- the leaf arm's style/context lookup and measurement callback move, unchanged,
  into an extracted `measure_leaf` helper with the same Windows / non-Windows
  inlining split.

The trait forwarder, cached-layout semantics, the flex/grid/hidden/leaf
algorithms, measurement order and rounding are unchanged. No stack limit, safe
depth, package version or feature changes. `src/compute/flexbox.rs` is
byte-identical to upstream.

## The gate

`tests/misc_8/seam_resource_deep_widget_tree.rs` builds, lays out and paints a
depth-1000 tree (1,001 arena nodes) on an explicitly sized 2.5 MiB
(2,621,440-byte) worker thread. It runs in the workspace test suite; the patch
stays only while that test passes with it, and it is removed once an upstream
Taffy release (or a replacement) passes the same test unpatched.

## Provenance

The 67 original extraction entries, including Cargo's local `.cargo-ok` marker,
match the per-file hashes in `OPENAPP_VENDOR_ORIGIN.json`; only the Rust source
listed above differs. The root lock identifies the crates.io Taffy 0.14.0 archive
SHA256 `639627c87f43b9181c811f40a6296409e093a17bc761214cba3c15df74f86b99`.
Cargo's package VCS metadata identifies commit
`77f385683c1d698c91a23a259f87fdddf26925fb` of https://github.com/DioxusLabs/taffy.
The original package include list omitted LICENSE; the MIT `LICENSE` here comes
from that exact upstream commit
(https://raw.githubusercontent.com/DioxusLabs/taffy/77f385683c1d698c91a23a259f87fdddf26925fb/LICENSE).
Preserve its copyright and permission notice when redistributing.

## Reproducing or removing it

To reproduce from the original extracted bytes: verify the 67-file ledger, apply
`OPENAPP.patch` from this directory, then copy this LICENSE and the OpenApp
provenance and patch documents. Reversing `OPENAPP.patch` restores the original
Rust source byte for byte.

The root manifest excludes this third-party package from first-party workspace
membership. Its published `Cargo.toml`, `Cargo.toml.orig` and own `Cargo.lock`
are unchanged.
