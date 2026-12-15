# Bundled TEST fonts (Windows-port Wave 1, dev-05; faces added by dev-05b / linux-port ldev-04)

Ten unhinted Noto faces, Copyright 2022 The Noto Project Authors, licensed under the
SIL Open Font License 1.1 (`OFL.txt` alongside; identical in all three upstream
releases):

| File | Family registered as | Upstream release |
|------|----------------------|------------------|
| `NotoSans-Regular.ttf`, `-Bold`, `-Italic`, `-BoldItalic` | `OpenAppTest` | Noto Sans v2.015 |
| `NotoSerif-Regular.ttf`, `-Bold`, `-Italic`, `-BoldItalic` | `OpenAppTestSerif` | Noto Serif v2.015 |
| `NotoSansMono-Regular.ttf`, `-Bold` | `OpenAppTestMono` | Noto Sans Mono v2.014 (latest; no italic upstream) |

Source: the `notofonts/latin-greek-cyrillic` GitHub releases (`NotoSans-v2.015`,
`NotoSerif-v2.015`, `NotoSansMono-v2.014`), `unhinted/ttf/` in each zip. The Regular
sans face is byte-identical to the one dev-05 bundled (SHA-256 `f3961a9c…b0e8`).

They are compiled into `openapp-text` ONLY under `any(test, feature = "test-support")`
(see `src/test_font.rs`) and installed with the platform UI, serif and monospace family
names aliased onto the matching family, so text METRICS and SHAPING in tests are
determined by these files rather than by the host's CoreText / DirectWrite / fontconfig
font manager, and bold / italic / monospace / "a different family" requests get real
faces. Rasterisation still differs per OS (hinting/AA), which is why text-bearing goldens
use a per-pixel tolerance band rather than byte-exact compare. Opt out for one test
process with `OPENAPP_TEST_FONT=system`. Not part of any shipped binary.

STIXTwoText-Italic.otf is the selected face for the G257 fractional native composition oracle. Its SIL Open Font License is retained in OFL-STIX2.txt.
