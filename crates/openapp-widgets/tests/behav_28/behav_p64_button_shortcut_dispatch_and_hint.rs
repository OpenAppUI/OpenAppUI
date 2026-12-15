//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! button-extras (card p64-16, the `.shortcut(Shortcut)` builder: the
//! `shortcut: Option<Shortcut>` field threaded into BOTH a `KeyDown`-match
//! accelerator-dispatch arm in `Button::handle` AND a right-aligned hint
//! paragraph in `Button::paint`).
//!
//! # What this pins (band-aid-immune, BEHAVIORAL — TWO independent arms)
//!
//! WIDGETS.md / the catalog `button-extras` row specifies a keyboard
//! shortcut on `Button`: a `.shortcut(Shortcut)` consuming builder where the
//! stored `openapp_platform::Shortcut` (a `{ modifiers, key }` pair —
//! `crates/openapp-platform/src/shortcut.rs:45`, re-exported from the
//! platform lib at `lib.rs:103` and the umbrella `openapp` at `lib.rs:343`)
//! has TWO self-managed effects, both of which this file drives through the
//! GENUINE production path — NEVER a return-value / config-getter / trace /
//! `NextWake` proxy:
//!
//! ## ARM 1 — DISPATCH (the headline, a spy `Cell<bool>` the prod path flips)
//!
//! When a `UiEvent::KeyDown { key, modifiers, repeat: false }`
//! (`crates/openapp-platform/src/event.rs:137` — `KeyDown` carries BOTH the
//! `key` and the `modifiers`) is dispatched through the production
//! `Widget::handle` (`crates/openapp-widgets/src/button.rs:1636`) and it
//! MATCHES the button's stored `Shortcut { modifiers, key }`, the button
//! fires its registered `on_click` closure — the SAME closure the `MouseUp`
//! click arm fires (`button.rs:1720-1723`). The observable is a spy
//! `Cell<bool>` the user's `on_click` flips: a matching `⌘S` KeyDown flips it
//! `true`; a NON-matching KeyDown (a bare `S` with no `⌘`) does NOT. That
//! negative arm is what makes this band-aid-immune — a `handle` that fired
//! `on_click` on EVERY KeyDown (the lazy band-aid) would flip the spy on the
//! non-matching event too, and this test asserts it stays `false`.
//!
//! There is NO accelerator getter / registry on `Button` to proxy against
//! (no app accelerator registry exists in the framework today — `Shortcut`
//! is presentation-only at the menu layer). The observable is the genuine
//! side effect of the production `handle` path: the user closure ran.
//!
//! ## ARM 2 — HINT RENDER (corroborating MockPainter op-stream differential)
//!
//! When painted through the production `Renderable::paint`, a button WITH a
//! shortcut draws the shortcut hint glyph string (`sc.to_string()` → "⌘S")
//! as an ADDITIONAL right-aligned `LaidOutParagraph::from_simple_string`
//! label — the EXACT precedent the menu renderer already ships at
//! `crates/openapp-widgets/src/menu_widget.rs:318-330`. The observable is the
//! MockPainter op-stream (the captured vector `DrawParagraph` records):
//!
//!   - a button WITHOUT a shortcut paints exactly ONE paragraph (its label);
//!   - a button WITH a shortcut paints exactly ONE MORE (label + hint); AND
//!   - that EXTRA paragraph's captured `intrinsic_size` equals the intrinsic
//!     size of an INDEPENDENTLY-shaped `sc.to_string()` ("⌘S") paragraph —
//!     pinning that the extra ink is genuinely the SHORTCUT GLYPHS, not an
//!     unrelated decoration. (The MockPainter records `DrawParagraph
//!     { origin, intrinsic_size }`, not the text, so the shaped-intrinsic
//!     match is the band-aid-immune way to identify the hint paragraph
//!     without a string proxy — `mock.rs:74`.)
//!
//! # Why these are band-aid-immune
//!
//! ARM 1's spy `Cell<bool>` is the real downstream effect (the user closure
//! ran via the production dispatch), and the negative (non-matching) arm
//! forecloses the "fire on every KeyDown" band-aid. ARM 2 reads the recorded
//! op-stream and pins the hint paragraph by its SHAPED intrinsic size, not a
//! return value or a getter — a `paint` that stored the field but drew no
//! hint leaves `with_shortcut_paragraph_count == without_shortcut_count` →
//! re-RED, and a `paint` that drew SOME extra paragraph of the wrong text
//! fails the shaped-intrinsic match → re-RED.
//!
//! # Why this is RED on `main` right now (the gap)
//!
//! There is NO `shortcut: Option<Shortcut>` field and NO `Button::shortcut(..)`
//! builder anywhere under `crates/openapp-widgets/src` — only a STALE doc
//! comment at `crates/openapp-widgets/src/button.rs:51` naming the deferred
//! "`Shortcut` type" (the type ALREADY EXISTS — the comment is wrong).
//! `Button::handle` (`button.rs:1636`) has NO `KeyDown` arm at all (its match
//! handles only `MouseUp`/`MouseDown`, falling to `_ => Ignored`), and
//! `Button::paint` draws only the single label paragraph (no hint). So
//! `Button::new(..).shortcut(..)` does not resolve — this file fails to
//! COMPILE against `main`, which is RED for the right reason: the spec'd
//! public surface genuinely does not exist yet. Once p64-16 adds the
//! `shortcut: Option<Shortcut>` field + the `.shortcut()` builder + the
//! `KeyDown`-match dispatch arm in `handle` (firing `on_click` on a
//! non-repeat modifier+key match) + the right-aligned hint paragraph in
//! `paint`, this file compiles and both arms flip GREEN. (`Shortcut` is
//! already re-exported from `openapp_platform`, so no widgets-crate re-export
//! is required — the witness imports it from the platform crate directly.)
//!
//! # AP#18 revert-replay (verified by the execution maker)
//!
//! - Revert the `handle` `KeyDown`-shortcut arm (drop back to `_ => Ignored`
//!   for `KeyDown`) → ARM 1's matching `⌘S` no longer flips the spy → re-RED.
//! - Revert the `paint` hint paragraph (draw only the label) → ARM 2's
//!   `with == without + 1` count differential collapses to `with == without`
//!   → re-RED.
//!
//! # Greenability trace
//!
//! p64-16 wires `Button { shortcut: Option<Shortcut> }` + the
//! `.shortcut(Shortcut) -> Self` builder + a `KeyDown { key, modifiers,
//! repeat } if !repeat && matches the stored Shortcut` arm in
//! `Widget::handle` firing the same `on_click` (`button.rs:1720-1723`)
//! + a right-aligned `sc.to_string()` hint paragraph in `Renderable::paint`
//! (the menu_widget.rs:318-330 precedent). ARM 1 is reached by the dispatch
//! arm; ARM 2 by the paint hint — RED-for-right-reason AND
//! structurally-greenable by exactly that named card.
//!
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT weaken/invert the
//! assertions. It is an executable acceptance gate for the button-extras
//! `.shortcut()` wiring. Flip it GREEN only by landing the real p64-16
//! production code.
//!
//! Registry:
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry).
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-target
//! cd $WORKTREE
//! cargo test -p openapp-widgets --test behav_p64_button_shortcut_dispatch_and_hint
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Platform, Size};
use openapp_paint::Paragraph;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::SignalScope;
use openapp_text::LaidOutParagraph;
use openapp_widget::{EventCtx, InterceptionStack, UiEvent, Widget};
use openapp_widgets::Button;

use common::{on_main, paint_into_mock};

/// The button label both arms use. Distinct from the shortcut glyphs ("⌘S")
/// so the hint paragraph's shaped intrinsic size cannot accidentally collide
/// with the label paragraph's.
const LABEL: &str = "Save Changes";

/// Build the `⌘S` shortcut the witness pins (Cmd held + the `S` character).
fn cmd_s() -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character("S".into()))
}

/// Drive ONE `UiEvent` through the real production `Widget::handle`
/// path (no harness queue) inside a live `SignalScope` — the established
/// bare-`EventCtx` idiom (see `behav_p64_text_selectable_drag_highlights.rs`
/// / `behav_p5_3_list_view.rs`).
fn dispatch(scope: &SignalScope, button: &Button, e: &UiEvent<openapp_geo::space::Committed>) {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    let _ = button.handle(&mut ctx, e);
}

// ── ARM 1 — a matching shortcut KeyDown fires on_click; a non-match does not.

#[test]
fn matching_shortcut_keydown_fires_on_click_nonmatch_does_not() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Spy `Cell` the user's `on_click` flips — the genuine downstream
            // effect of the production dispatch path.
            let fired = Rc::new(Cell::new(false));
            let fired_for_closure = Rc::clone(&fired);

            let button = Button::new(LABEL).shortcut(cmd_s());
            let _sub_button_clicked = button
                .clicked()
                .subscribe(move |_| fired_for_closure.set(true));

            // A NON-matching KeyDown first: the same `S` key but WITHOUT the
            // `⌘` modifier. A correct shortcut-dispatch arm must NOT fire —
            // this forecloses the "fire on every KeyDown" band-aid.
            let non_match = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("S".into()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &non_match);
            assert!(
                !fired.get(),
                "a bare `S` KeyDown (no ⌘) must NOT fire the button's \
                 `on_click` — only the registered `⌘S` accelerator matches. \
                 A `handle` that fired on EVERY KeyDown is the band-aid this \
                 negative arm forecloses. (gap: Button::handle button.rs:1636 \
                 has no KeyDown arm at all on `main`.)",
            );

            // The MATCHING `⌘S` KeyDown: must flip the spy via the production
            // dispatch arm firing the same `on_click` the MouseUp arm fires
            // (button.rs:1720-1723).
            let matching = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("S".into()),
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &matching);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "a matching `⌘S` KeyDown dispatched through the production \
                 `Widget::handle` (button.rs:1636) MUST fire the \
                 registered `on_click` (the same closure the MouseUp arm \
                 fires, button.rs:1720-1723) — the spy `Cell` stayed false, \
                 so the shortcut-dispatch arm is not wired. This is the \
                 button-extras `.shortcut()` accelerator gap (p64-16).",
            );
        });
    });
}

// ── ARM 2 — a shortcut button paints exactly one MORE paragraph (the hint),
//    and that extra paragraph is the shaped `sc.to_string()` ("⌘S") glyphs. ──

#[test]
fn shortcut_button_paints_hint_paragraph_matching_glyph_string() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Generous bounds so the right-aligned hint has room to land
            // (the menu hint is anchored to `bounds.size.width`).
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 400.0,
                    height: 48.0,
                },
            };

            // Baseline: NO shortcut → only the label paragraph.
            let plain = Button::new(LABEL);
            let plain_mock = paint_into_mock(&plain, bounds);
            let plain_paragraphs = plain_mock.paragraph_calls().count();
            assert_eq!(
                plain_paragraphs, 1,
                "a Button with NO shortcut must paint exactly its single \
                 label paragraph (got {plain_paragraphs}); this is the \
                 baseline the hint differential measures against.",
            );

            // With the `⌘S` shortcut → label paragraph + hint paragraph.
            let sc = cmd_s();
            let with = Button::new(LABEL).shortcut(sc.clone());
            let with_mock = paint_into_mock(&with, bounds);
            let with_count = with_mock.paragraph_calls().count();

            // (1) Strictly one MORE paragraph than the no-shortcut baseline —
            // the hint. A `paint` that stored the field but drew no hint
            // leaves `with_count == plain_paragraphs` → re-RED.
            assert_eq!(
                with_count,
                plain_paragraphs + 1,
                "a Button WITH a shortcut must paint exactly ONE MORE \
                 paragraph than the same button without one (the right-aligned \
                 `{}` hint — the menu_widget.rs:318-330 precedent): expected \
                 {} got {with_count}. The hint paragraph is not being painted, \
                 so the `.shortcut()` paint wiring is absent.",
                sc,
                plain_paragraphs + 1,
            );

            // (2) The EXTRA paragraph is genuinely the shaped `sc.to_string()`
            // glyphs ("⌘S"), pinned by matching its captured `intrinsic_size`
            // against an INDEPENDENTLY-shaped reference paragraph — the
            // band-aid-immune way to identify the hint without a text proxy
            // (MockPainter records origin+intrinsic_size, not the string).
            // The hint paints the HOST rendering (`Display` is platform-aware
            // since plat-08: "Super+S"-style off macOS); the macOS rendering pins
            // the glyphs on every host.
            let glyphs = sc.to_string();
            assert_eq!(
                sc.display_for(Platform::MacOs),
                "⌘S",
                "sanity: the ⌘S shortcut renders as the macOS glyph string",
            );
            let hint_ref = LaidOutParagraph::from_simple_string(
                &glyphs,
                13.0,
                openapp_paint::Color::rgba(0, 0, 0, 0xFF),
                openapp_geo::LayoutDirection::Ltr,
            );
            let hint_intrinsic = hint_ref.intrinsic_size();
            assert!(
                hint_intrinsic.width > 0.0 && hint_intrinsic.height > 0.0,
                "sanity: the shaped `⌘S` hint reference must have a non-zero \
                 intrinsic size (got {hint_intrinsic:?}) so the match below is \
                 meaningful",
            );

            let eps = 0.5_f32;
            let matched_hint = with_mock.paragraph_calls().any(|(_, sz)| {
                (sz.width - hint_intrinsic.width).abs() <= eps
                    && (sz.height - hint_intrinsic.height).abs() <= eps
            });
            assert!(
                matched_hint,
                "the extra paragraph a shortcut Button paints must be the \
                 SHAPED `{glyphs}` hint glyphs — none of the recorded \
                 DrawParagraph intrinsic sizes matched an independently-shaped \
                 `{glyphs}` paragraph ({hint_intrinsic:?}). The button is \
                 either not painting the hint or painting the wrong text; \
                 either way the `.shortcut()` hint wiring (the \
                 menu_widget.rs:318-330 `draw_paragraph(sc.to_string())` \
                 precedent) is absent.",
            );
        });
    });
}
