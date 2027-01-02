# Desktop application

This application is its own Cargo workspace. Its framework is
pinned to one Git commit, which brings every other dependency with it; it does
not inherit configuration or use relative paths into an OpenApp checkout. The generated
Rust toolchain matches the pinned framework revision. Access to the
framework Git repository is required. Commit the generated Cargo.lock after
the first successful build.

Run `cargo run`, `cargo check`, and `cargo test` in this directory. Enable asset
hot reload with `cargo run --features hot-reload`. The framework's native build
prerequisites and compatible Skia archive are still required; the template does
not substitute an unqualified upstream archive or disable native checks.

For native packaging, install cargo-packager (`cargo install cargo-packager
--locked`) and run `cargo packager --release`. The manifest supplies the same
application identity to the runtime and packager. Cargo-packager uses the host's
supported package formats and requires their native packaging tools. Configure
product description, replace the starter author, and configure publisher, icons
and signing before distributing. Packaging
is local; these commands do not upload or publish the application.

The generated program deliberately uses the framework's existing event, layout,
and application APIs. Add domain state outside replaceable view bodies as the
application grows. Use the same pinned framework revision when updating patches.

The logo is declared with `app_asset!`: missing files fail compilation, and
`cargo test` checks decoding. `cargo test --release` also checks that the release
asset source uses embedded bytes. Image sources created this way use the existing
file watcher in debug builds when hot reload is enabled; SVG icons decode from
the embedded bytes through the existing icon decoder.

The generated release profile follows the pinned framework revision: optimization
level 3, thin LTO, one codegen unit and stripped symbols at the current revision.
Cargo does not inherit these settings from a Git dependency's workspace. Expect
longer release compilation than debug builds; use debug builds for iteration.
For profiling with symbols, override stripping locally rather than shipping a
second build profile by default.
