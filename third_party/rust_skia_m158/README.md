# rust-skia m158 for OpenApp

rust-skia master `a94a0ae41716877790cd1885586d4e7fc8ee7367` (crates 0.158.0,
unreleased), which pins Skia at `rust-skia/skia` `b1265d0e67d5c7012be712a1758ef4268468a886`
(milestone 158). It replaces `../rust_skia_openapp` (0.97.2, Skia m148).

Unlike the 0.97.2 vendor, nothing here is linked in front of a prebuilt Skia.
OpenApp builds Skia itself, from the pinned source with the patches below
applied (`scripts/skia_prebuilt.py build-source`), and packages the
result as rust-skia binary-cache archives. The C++ binding wrappers listed
below are compiled into those archives with rust-skia's own bindings.

## Crates

`skia-bindings`, `skia-safe` and `skia-wgpu`, copied from the rust-skia commit.
Manifests differ only in: workspace keys spelled out, `skia-svg-macros` from
crates.io, the `skia-icon` example dev dependency dropped, and the published
names `openapp-skia-bindings`, `openapp-skia-safe` and `openapp-skia-wgpu`
(each crate names its siblings by `package = ...`, so code still says
`skia_safe` and `skia_bindings`). The workspace names them the same way, so an
application built from crates.io gets these sources, not rust-skia's.

The prebuilt archives are keyed on the rust-skia commit's first 20 hex digits.
`skia-bindings` `build_support/cargo.rs` pins it as `RUST_SKIA_COMMIT` (upstream
reads it from `.cargo_vcs_info.json`, which `cargo package` rewrites with the
packaging repository's commit), and `build_support/binary_cache/env.rs`
downloads from the OpenAppUI release `skia-binaries-<version>` by default.
`SKIA_BINARIES_URL` still overrides it.

Default features: `skia-bindings` and `skia-safe` default to `binary-cache`,
`embed-icudtl` and `textlayout` (rust-skia: `pdf`, and `jpeg` for `skia-safe`), and
`skia-wgpu` takes the bindings' defaults. That is the CPU archive OpenApp publishes
for every platform, so each crate built on its own, as `cargo publish` verifies it,
asks for an archive that exists. OpenApp itself names its features explicitly.

OpenApp changes:

- `skia-safe` `core/document.rs`: `Document::try_begin_page`, which keeps the
  document on a native null page.
- `skia-safe` `docs/pdf_document.rs`: `pdf::try_new_document` and
  `Metadata::description`, through `C_OpenApp_PDF_MakeDocument` (patch 0006).
- `skia-safe` `modules/paragraph/paragraph.rs`: `layout_with_first_line_indent`,
  `ink_bounds`, `placeholder_slots`, `paint_lines`.
- `skia-safe` `modules/paragraph/paragraph_cache.rs`: `set_total_byte_limit`,
  `total_byte_limit`, `total_bytes_used` (patch 0012).
- `skia-bindings` `src/openapp_paragraph_{layout,ink,slots,cache}.cpp`, registered in
  `build_support/skia_bindgen.rs` under `textlayout`. Bindgen skips skparagraph's
  private headers they include (`modules/skparagraph/src/`) and declares the opaque
  `ParagraphImpl` that public `ParagraphCache.h` names.
- `skia-bindings` `build_support/dawn.rs`: `SKIA_DAWN_DOWNLOAD=1` lets a source build
  (`SKIA_SOURCE_DIR`) download the pinned Dawn headers and generator packages that the
  `wgpu` feature needs; `build-source` sets it for `wgpu` feature sets.
- `skia-bindings` `build.rs`: a missing archive stops the build instead of starting
  a full build, which would fetch and build unpatched Skia. Offline builds from
  `SKIA_SOURCE_DIR` (how `build-source` builds the archives) are unchanged.
- `skia-wgpu` and `skia-safe`: the two bridge fixes from the Graphite spike,
  also proposed upstream (memoryless MSAA attachments with an
  `ExpandResolveTexture` load; memory for mapped ranges on a lost device).
- `skia-safe` `gpu/graphite/context_options.rs`: `internal_multisample_count` and
  `set_internal_multisample_count`, with `graphite::SampleCount`, so a client can turn
  Graphite's own multisampling off (OpenApp's compositor does). Also for upstream.
- `skia-wgpu` `Cargo.toml`: `wgpu` without its default features (only `std` and
  `wgsl`), so the application's choice of wgpu backends stands; OpenApp's
  compositor builds only Metal and Vulkan. Also for upstream.

## Skia patches (`patches/`, apply in order to the pinned Skia)

| Patch | Origin |
|---|---|
| 0001 first-line indent | `first-line-indent-upstream.patch`, rebased: m158 passes soft-hyphen and ellipsis state to `TextWrapper::lookAhead`, and the tests moved. |
| 0002 text-blob source | `paragraph-textblob-source-upstream.patch`, unchanged. |
| 0003 line painting | `paragraph-line-paint-upstream.patch`, unchanged. |
| 0004 native fidelity tests | `paragraph-native-fidelity-tests-upstream.patch`, unchanged. |
| 0005 exact physical PDF media | `pdf-exact-physical-media-pinned.patch`, unchanged. |
| 0006 PDF /Description | ported from the patched sources in `native-pdf-3f465e`. Like rust-skia's `C_SkPDF_MakeDocument`, `C_OpenApp_PDF_MakeDocument` supplies Skia's JPEG decoder and encoder, which m158 requires to create a PDF. |
| 0007 soft-hyphen minimum width | new, for upstream: with `setRenderSoftHyphens(true)` the single-run fast path no longer reports the whole word as the minimum intrinsic width. |
| 0008 empty-line height override | new, for upstream: an empty paragraph with a height override is as tall as a line with text (it was a pixel short from double rounding). |
| 0009 soft-hyphen visit | new, for upstream: at a soft-hyphen line break, `Paragraph::visit` reports one glyph for the soft hyphen (the hidden U+00AD glyph left the line's text blob). |
| 0010 soft-hyphen placement | new, for upstream: the hyphen of a soft-hyphen break sits at its own run's trailing edge (right of a Latin word in a right-to-left paragraph), not at the line end like an ellipsis. |
| 0011 soft hyphen before a long rest | new, for upstream: when the rest of a word after a soft hyphen is too long for a line, the line breaks at the soft hyphen instead of filling it with the rest's first letters. |
| 0012 paragraph cache byte limit | `paragraph-cache-byte-limit-pinned.patch` from the 0.97.2 vendor, rebased (include lines only). `ParagraphCache::setTotalByteLimit` and friends; OpenApp sets 2 MiB per font collection. |
| 0013 CoreText glyph memo | `coretext-glyph-memo-pinned.patch` from the 0.97.2 vendor, unchanged. macOS only. |

Dropped on the move to m158:

- `upstream-bidi-placeholder-order-backport.patch`: in m158 (it reverse-applies).
- `paragraph-cache-font-diagnostics-*`: merged upstream (Skia change 1397896);
  m158's `ParagraphCache` caches the unresolved glyphs and code points.
- `paragraph-discretionary-hyphen-pinned.patch`: m158 renders soft hyphens
  itself (`Cluster::isSoftHyphen`, `ParagraphStyle::setRenderSoftHyphens`, which
  OpenApp's paragraph styles turn on); patch 0007 fixes its minimum width.
- `metal-synchronous-compile-pinned.patch`: the m158 fork compiles Metal
  shaders synchronously on macOS 10.15 and later (`GrMtlUtil.mm`).
- The Vulkan API-version extension (`openapp_vulkan_context.cpp`): m158's
  `gpu::vk::BackendContext::new_builder` takes `max_api_version` and applies
  it during native context creation.
