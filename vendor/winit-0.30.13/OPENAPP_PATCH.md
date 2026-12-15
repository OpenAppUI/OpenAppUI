# winit 0.30.13 — pinned Windows IME cursor overlay

Imported byte-for-byte from the locked crates.io package archive, SHA256
`a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d`. Upstream repository: https://github.com/rust-windowing/winit,
tag `v0.30.13`, package VCS commit `e9809ef54b18499bb4f2cac945719ecc2a61061b`. Original Apache-2.0 `LICENSE`,
package metadata and all archive files are retained.

Owner-approved Windows-port R11 correction (2026-10-09): only
`src/platform_impl/windows/ime.rs` changes. The plain `GCS_CURSORPOS` fallback
now converts UTF-16 code units to UTF-8 byte boundaries, flooring a split
surrogate to its scalar start and clamping oversized positions. The reviewed
private converter and 29 literal vectors are retained; an independent
UTF-16-prefix encode/truncate/decode oracle tests the actual vendored helper.
Negative IMM results still yield `None`; clause selection and IMM calls are
unchanged. The converter follows OpenApp's existing
`openapp-text/src/layout_types.rs::byte_for_utf16_units` rule without introducing
an OpenApp dependency into winit.

Original `ime.rs` SHA256: `fb98b36a12d98bacf7fa88e8444f5d85713d51110e9ada028ce5ca12677a7feb`.
Patched `ime.rs` SHA256: `c90a3378a836507a4f1df9fc1a8a99861ea792f846e5c06f925c51a0069da5c1`. The package-wide original/patched
hash ledger is `OPENAPP_VENDOR_ORIGIN.json`. No Cargo registry source edits or
winit version/feature upgrade form part of this overlay.

The copy is published as `openapp-winit`, and the workspace names it by
`package = "openapp-winit"`, so an application built from crates.io gets this
source too; `Cargo.toml` changes only the package name, description,
repository and the packaged files. The package is excluded from first-party
workspace membership. Run the explicit
vendored Windows `cursor_offset_tests` library tests in addition to the
OpenApp plat12 boundary/headless protocol checks. The latter alone cannot
exercise Win32's UTF-16 conversion. Real configured Japanese/Pinyin/emoji IME
and physical candidate-docking acceptance remain separate live requirements.
Remove the overlay only after a fixed upstream release is selected and the
same exact converter/protocol/integration gates are verified.

Actual vendor unit gate (Windows, original upstream manifest and lock):

```text
cargo test --offline --manifest-path vendor/winit-0.30.13/Cargo.toml --locked --lib --no-default-features --features rwh_06 cursor_offset_tests -- --nocapture
```
