# IME trace fixtures

Each `*.imetrace` file is a raw OS IME event stream in the
`openapp-ime-trace v1` line format (see the `openapp_platform::ime_trace`
module docs). `tests/pixel_ime_trace_replay.rs` replays **every** file in
this directory through the production winit→UiEvent translation into two
lockstep `HeadlessHarness`es (plaintext + password field) and asserts the
dual-harness visual oracle — no per-fixture code and no golden PNGs, so
adding coverage for a new input method is *just dropping a file here*.

## Capturing a real trace

The six seed fixtures are **synthetic** — hand-written to model the known
event shapes of Kotoeri, Pinyin, 2-Set Korean, dead keys, cancel/empty-commit
and mid-composition teardown. They exercise the harness honestly, but the
point of the format is to replace/augment them with **real captures**:

1. Build any example app with a focusable text field
   (`cargo run -p text-playground` works).
2. Run it with capture armed:
   `OPENAPP_IME_TRACE=/tmp/kotoeri_live.imetrace cargo run -p text-playground`
3. Switch the system input source to the IME under test, click the field,
   and type a short script (a couple of conversions, one cancel, one
   input-source switch mid-composition).
4. Quit. Copy the file here (any name, `.imetrace`), replace the header
   comment with real provenance (date, macOS version, input source), and run
   `cargo nextest run -p openapp-widgets -E 'binary(pixel_ime_trace_replay)'`.

A trace that ends mid-composition is fine — the replay settles it with the
`Disabled` teardown path and still asserts quiescence.

## Constraints

IME-only streams (no `TextInput`/keys/mouse lines exist in v1): the replay's
model oracle is "final text == concatenation of the `commit` payloads", which
holds because IME commits insert at the caret and nothing else moves it.
Oversize (>1 MiB) preedits are legal in a trace — the replay routes them
through the same cap/truncation arm production takes — but the truncation
side-channel event is main-side only, so keep pathological stress fixtures
out of this directory (the cap has its own witnesses in `openapp-platform`).
