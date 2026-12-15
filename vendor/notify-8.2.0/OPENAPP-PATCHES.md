# notify 8.2.0 native directory-watch correction

The registry version and license are unchanged. Original file hashes and the
local changed-file list are in OPENAPP-PATCHES.json. src/kqueue.rs carries the
correction; Cargo.toml publishes the copy as `openapp-notify` (name,
description, repository, packaging excludes), which the workspace and
`openapp-notify-debouncer-full` name by `package = "openapp-notify"`, so an
application built from crates.io gets this source, not the upstream crate.

OpenApp uses the supported native kqueue transport on macOS after direct
FSEvents probes missed immediate local writes. The backend now subscribes to
existing direct files for nonrecursive directory roots, reconciles all newly
created children, and retires stale inode descriptors before re-arming atomic
replacements. It publishes events after registration, retains separate explicit
root intent within the same registry for overlapping unwatch, and removes
registered descriptors even after a tree disappears from disk. A queued
delete or rename event for a path whose watch a membership refresh already
retired is a no-op, not a `WatchNotFound` error.

The existing notify event loop, debouncer, main-thread bridge and signals remain
the owners. No polling, fallback watcher, application policy or public OpenApp
API is added. macOS directory behavior is covered by unchanged hot-reload tests
and native initial-file/replacement/batched-child/depth/unwatch/subtree controls.
Native kqueue consumes descriptors for watched entries; it does not scan files
on a timer. Windows and Linux keep their native backends.
