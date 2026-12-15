# notify-debouncer-full 0.7.0: built on OpenApp's notify copy

Imported from the locked crates.io package archive; `archive_sha256` in
OPENAPP_VENDOR_ORIGIN.json is the archive's hash. Upstream repository:
https://github.com/notify-rs/notify. Original licences and package files are
retained.

The only change is `Cargo.toml`: the package is published as
`openapp-notify-debouncer-full` and its `notify` dependency is OpenApp's patched
copy, `openapp-notify` (`../notify-8.2.0`, see its OPENAPP-PATCHES.md). Without
it, an application built from crates.io would link the unpatched `notify` next
to OpenApp's copy, and the debouncer would watch through the unpatched one.
No source file differs from upstream.
