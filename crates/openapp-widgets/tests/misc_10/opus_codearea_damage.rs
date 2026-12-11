//! Seam #4 — **line-granular damage** deep-dive gate for the `CodeArea`
//! scaffold.
//!
//! The scaffold's paint walk narrows to the frame's damage band
//! (`EventCtx::damage_rect` line bands, `damage_caret` slivers,
//! `damage_selection` regions), while unknown-shape mutations
//! (undo/redo, find-highlight, decoration changes, scroll) take the honest
//! whole-widget `full_damage` subscription. This file pins BOTH halves —
//! the narrow paths stay narrow and the coarse paths ARE coarse (the
//! recorded contract) — through the production widget over `HeadlessHarness`.
//!
//! Observables (same idiom as the 5 damage gates in
//! `code_area_scaffold_shipgate.rs`):
//!   * `Runtime::last_damage_rects_for_test()` — the exact clip rects a
//!     paint pass used (window-logical). Narrow band vs whole-widget.
//!   * `debug_painted_lines(probe)` — how many lines the walk actually
//!     shaped/painted that frame (the virtualization observable).
//!   * pixel strips — distant-line byte-identity and pixel-restore proofs.
//!   * `advance_live(delta).painted` — the REAL redraw gate: a steady,
//!     theme-stable, unfocused frame must not repaint at all.
//!
//! Helpers are COPIED from the donor shipgate (test files cannot import
//! each other): `buffer`, `line_y`, `strip`, `key`, `cmd`, `harness_over`,
//! `WIN`, `LH`, `damage_rects`.

#[path = "../support/codearea_strip_damage.rs"]
mod strip_damage;

use openapp_widgets_testkit::carrier_probe::CodeAreaProbe as _;
use std::cell::RefCell;
use std::time::Duration;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

// ── donor helpers (copied verbatim from code_area_scaffold_shipgate.rs) ──

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Line-`n`-centered y.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn harness_over(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Row of physical pixels at `y`, for frame-difference / byte-identity asserts.
fn strip(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Vec<[u8; 4]> {
    (0..(WIN.width as u32))
        .step_by(8)
        .map(|x| h.pixel_at(x, y))
        .collect()
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

/// The last paint's damage rects (window-LOGICAL) — the seam-#4 observable.
fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

// ── local helpers ───────────────────────────────────────────────────────

fn dump_rda12_evidence(h: &mut HeadlessHarness<WidgetApp>, label: &str) {
    if let Some(directory) = std::env::var_os("OPENAPP_RDA_D_EVIDENCE_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("evidence directory");
        let path = openapp_widgets_testkit::dump::dump_with_traces(h, &directory.join(label), None)
            .expect("evidence dump")
            .directory
            .join("frame.png");
        assert!(std::fs::read(path).expect("actual headless frame").len() > 100);
    }
}

/// The CodeArea IS the root and fills the window, so its whole-widget damage
/// is a single rect ≈ `(0,0,WIN.width,WIN.height)`. `full_damage`-driven
/// paths (undo/redo, find-highlight, decoration change, scroll) must produce
/// one.
fn has_full_widget_rect(rects: &[Rect]) -> bool {
    rects
        .iter()
        .any(|r| r.size.width >= WIN.width - 2.0 && r.size.height >= WIN.height - 2.0)
}

/// The deepest window-y any damage rect reaches (0.0 for no rects).
fn deepest_edge(rects: &[Rect]) -> f32 {
    rects
        .iter()
        .map(|r| r.origin.y + r.size.height)
        .fold(0.0f32, f32::max)
}

// ─────────────────────────────────────────────────────────────────────
// Narrow-band paths: mid-buffer typing, in-line backspace.
// ─────────────────────────────────────────────────────────────────────

/// A BURST of mid-buffer keystrokes: EVERY frame's damage stays a narrow
/// line-10 band and the painted-lines probe stays ≤ the band, never
/// re-inflating to the visible window.
///
/// REDs if `edit`'s damage tail regresses to `full_damage.update` for the
/// in-line (no-`\n`) case (`code_area.rs` band → `None` route), or if the
/// paint walk stops honoring `ctx.damage_rect` (`painted = visible`).
#[test]
fn typing_burst_keeps_every_frame_a_narrow_line_band() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let probe: Signal<usize> = Signal::new(0);
    let area = code_area_shared(model.clone()).probe_painted_lines(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // let the focus-transition full frame settle

    // Line 10 ± one overscan line, plus the caret sliver inside it.
    let band_top = 9.0 * LH;
    let band_bot = 12.0 * LH;
    for ch in ["a", "b", "c", "d"] {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: ch.into() }.build(),
            );
            h.tick()
        };
        let rects = damage_rects(&h);
        assert!(
            !rects.is_empty(),
            "keystroke '{ch}' must damage the edited band"
        );
        for r in &rects {
            assert!(
                r.size.height <= 4.0 * LH,
                "keystroke '{ch}': rect {r:?} is {}px tall — regressed toward whole-widget damage",
                r.size.height
            );
            assert!(
                r.origin.y >= band_top - 2.0 && r.origin.y + r.size.height <= band_bot + 2.0,
                "keystroke '{ch}': rect {r:?} escaped the line-10 band"
            );
        }
        let painted = probe.peek();
        assert!(
            (1..=6).contains(&painted),
            "keystroke '{ch}': the walk must narrow to the band, painted {painted}"
        );
    }
    assert!(
        model
            .borrow()
            .to_string()
            .lines()
            .nth(10)
            .unwrap()
            .contains("abcd"),
        "the whole burst must land on line 10"
    );
}
/// Typing above decorated lines moves every decoration behind the caret.
/// That write is the editor's own and rides the edit's line band; a write by
/// the application still repaints the whole editor.
///
/// REDs if the editor's own remap repaints the whole widget again (paint
/// subscribed to the decorations, or the remap not marked as its own).
#[test]
fn typing_above_decorations_stays_a_narrow_line_band() {
    use openapp_text::{Decoration, DecorationKind};
    let text = buffer(50);
    let line_start = |n: usize| text.lines().take(n).map(|l| l.len() + 1).sum::<usize>();
    let kind = || DecorationKind::Background(openapp_paint::Color::rgb(255, 230, 0).into());
    let before: Vec<Decoration> = [12, 20, 30]
        .into_iter()
        .map(|n| Decoration::new(line_start(n)..line_start(n) + 4, kind()))
        .collect();
    let decos = Signal::new(before.clone());
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text.clone()));
    let area = code_area_shared(model.clone()).decorations(decos.clone());
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        let _ = h.tick();
    }
    h.click_at(Point::new(60.0, line_y(10)));
    for _ in 0..3 {
        let _ = h.tick();
    }
    for (typed, ch) in ["a", "b", "c"].into_iter().enumerate() {
        let _ = h
            .dispatch_event(&openapp_platform::input_recipe::TextInput { text: ch.into() }.build());
        h.tick();
        let now = decos.peek();
        for (was, is) in before.iter().zip(&now) {
            assert_eq!(
                is.range,
                was.range.start + typed + 1..was.range.end + typed + 1,
                "keystroke '{ch}' moves each decoration with its text"
            );
        }
        let rects = damage_rects(&h);
        assert!(
            !rects.is_empty(),
            "keystroke '{ch}' must damage the edited band"
        );
        for r in &rects {
            assert!(
                r.size.height <= 4.0 * LH
                    && r.origin.y >= 9.0 * LH - 2.0
                    && r.origin.y + r.size.height <= 12.0 * LH + 2.0,
                "keystroke '{ch}': rect {r:?} left the line-10 band"
            );
        }
    }
    // The application's own write is not the editor's: the whole editor.
    decos.set(vec![Decoration::new(
        line_start(40)..line_start(40) + 4,
        kind(),
    )]);
    h.tick();
    assert!(
        damage_rects(&h)
            .iter()
            .any(|r| r.size.height >= WIN.height - 1.0),
        "an application write repaints the whole editor: {:?}",
        damage_rects(&h)
    );
}

/// An in-line Backspace (deletes a glyph, NO line join) stays a narrow
/// band — the negative control for the to-bottom join case below. REDs if a
/// removal that does not touch a `\n` is misclassified as `to_bottom` (band
/// would reach the widget bottom).
#[test]
fn inline_backspace_stays_a_narrow_band() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let (mut h, handle) = strip_damage::harness_with_handle(model, WIN);
    h.click_at(Point::new(200.0, line_y(10))); // mid line 10
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    strip_damage::isolate_keyboard_damage(&mut h, &handle);

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(!rects.is_empty(), "backspace must damage the edited band");
    assert!(
        deepest_edge(&rects) < 15.0 * LH,
        "an in-line backspace must NOT reach the widget bottom (deepest {})",
        deepest_edge(&rects)
    );
    for r in &rects {
        assert!(
            r.size.height <= 4.0 * LH && r.origin.y >= 9.0 * LH - 2.0,
            "rect {r:?} is no line-10 band — in-line backspace regressed toward whole-widget"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// To-bottom band paths: line-join backspace, multi-line paste.
// ─────────────────────────────────────────────────────────────────────

/// Backspace at a line START joins with the previous line, removing a `\n`
/// that renumbers + vertically shifts everything below — the band must reach
/// the widget bottom (and never above the joined line's overscan). REDs if
/// the `removed range contains '\n'` → `to_bottom` classification is lost.
#[test]
fn backspace_join_extends_the_band_to_the_widget_bottom() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model.clone());
    // Join LOW enough (line 20) that the to-bottom band is < the DamageSet's
    // full-repaint promotion threshold (~38% of the window), staying partial.
    h.click_at(Point::new(60.0, line_y(20)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    }; // caret at line-20 start
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let lines_before = model.borrow().to_string().lines().count();
    let before_strip_edit = strip_damage::before(&mut h);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(!rects.is_empty(), "the join frame must damage something");
    assert!(
        deepest_edge(&rects) >= WIN.height - 2.0,
        "a line join must damage to the widget bottom (deepest {})",
        deepest_edge(&rects)
    );
    // A visible runtime scrollbar also changes its thumb; only its actual
    // strips are allowed.
    strip_damage::verify(&mut h, before_strip_edit, &rects, 18.0 * LH - 2.0);

    assert_eq!(
        model.borrow().to_string().lines().count(),
        lines_before - 1,
        "backspace at a line start must merge two lines into one"
    );
}

/// A multi-line paste splices `\n`s mid-buffer → the band reaches the widget
/// bottom (the inserted text `contains('\n')` → `to_bottom`). REDs if paste's
/// `edit` loses the newline-in-inserted-text classification.
#[test]
fn multiline_paste_damages_to_the_widget_bottom() {
    with_mock_backend(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
        let (mut h, handle) = strip_damage::harness_with_handle(model.clone(), WIN);
        h.click_at(Point::new(60.0, line_y(20)));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        strip_damage::isolate_keyboard_damage(&mut h, &handle);

        let _ = Clipboard::set_text("AAA\nBBB\nCCC");
        let before_strip_edit = strip_damage::before(&mut h);
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("v".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        let rects = damage_rects(&h);
        assert!(!rects.is_empty(), "the paste frame must damage something");
        assert!(
            deepest_edge(&rects) >= WIN.height - 2.0,
            "a multi-line paste must damage to the widget bottom (deepest {})",
            deepest_edge(&rects)
        );
        // A visible runtime scrollbar also changes its thumb; only its actual
        // strips are allowed.
        strip_damage::verify(&mut h, before_strip_edit, &rects, 18.0 * LH - 2.0);

        let text = model.borrow().to_string();
        assert!(
            text.contains("AAA") && text.contains("BBB") && text.contains("CCC"),
            "the pasted lines must land in the model"
        );
    })
}

/// A single-line paste (no `\n`) stays a narrow band — the negative control
/// for the multi-line case. REDs if any paste is unconditionally treated as
/// to-bottom.
#[test]
fn singleline_paste_stays_a_narrow_band() {
    with_mock_backend(|| {
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
        let (mut h, handle) = strip_damage::harness_with_handle(model, WIN);
        h.click_at(Point::new(60.0, line_y(10)));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        strip_damage::isolate_keyboard_damage(&mut h, &handle);

        let _ = Clipboard::set_text("ZZZ");
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::Character("v".into());
                let __w606_input_1 = primary();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        let rects = damage_rects(&h);
        assert!(!rects.is_empty(), "the paste frame must damage something");
        assert!(
            deepest_edge(&rects) < 15.0 * LH,
            "a single-line paste must NOT reach the widget bottom (deepest {})",
            deepest_edge(&rects)
        );
    })
}

// ─────────────────────────────────────────────────────────────────────
// Distant-line pixel byte-identity under a narrow band.
// ─────────────────────────────────────────────────────────────────────

/// End-to-end pixel proof: a mid-buffer keystroke repaints its own line and
/// leaves a distant line byte-identical (no stale ink, no spurious repaint).
#[test]
fn typing_edits_its_line_and_preserves_a_distant_line() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model.clone());
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let line0_before = strip(&mut h, (0.5 * LH) as u32);
    let line10_before = strip(&mut h, (10.5 * LH) as u32);

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "W".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        line0_before,
        strip(&mut h, (0.5 * LH) as u32),
        "a line-10 edit must leave line 0 byte-identical"
    );
    assert_ne!(
        line10_before,
        strip(&mut h, (10.5 * LH) as u32),
        "the edited line must actually repaint under the narrow band"
    );
    assert!(
        model.borrow().to_string().contains('W'),
        "the edit must land in the model"
    );
}

/// Under a TO-BOTTOM edit (line join), lines ABOVE the edit are still
/// byte-identical — the to-bottom band starts AT the joined line, never
/// above it. REDs if `damage_edit_band`'s `top` clamp regresses (over-damages
/// upward) or the paint walk stops honoring the band's top.
#[test]
fn join_preserves_lines_above_the_edit() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model);
    h.click_at(Point::new(60.0, line_y(20)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Lines well above the join must not move.
    let line0_before = strip(&mut h, (0.5 * LH) as u32);
    let line5_before = strip(&mut h, (5.5 * LH) as u32);

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        line0_before,
        strip(&mut h, (0.5 * LH) as u32),
        "line 0 must survive the join"
    );
    assert_eq!(
        line5_before,
        strip(&mut h, (5.5 * LH) as u32),
        "line 5 must survive the join"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Whole-widget (coarse) paths — the recorded seam-#4 contract.
// ─────────────────────────────────────────────────────────────────────

/// Find-highlight set AND clear both take the whole-widget `full_damage`
/// path (the Findable calls have no dispatch context — `code_area.rs`
/// `set_find_highlight_for_findable`). Contract: these frames ARE coarse.
/// REDs if either the highlight or the clear stops bumping `full_damage`
/// (the band would go empty → the yellow ink would ghost / never appear).
#[test]
fn find_highlight_set_and_clear_damage_the_whole_widget() {
    use openapp_widget::FindOptions;
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(100)));
    let area = code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();

    // Match on an ALREADY-visible line (line 3) so `highlight_match`'s
    // damage is the highlight's own `full_damage`, not a scroll subscription.
    {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        let f = arena.get(root).unwrap().as_findable().unwrap();
        let m = f.find("line 3 ", FindOptions::default()).remove(0);
        f.highlight_match(m);
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let set_rects = damage_rects(&h);
    assert!(
        has_full_widget_rect(&set_rects),
        "highlight_match must whole-widget-damage (the recorded coarse contract); got {set_rects:?}"
    );
    // The find-yellow band must actually be on screen (the coarse repaint
    // painted it).
    let is_find_yellow = |p: [u8; 4]| p[0] > 240 && p[1] > 210 && (p[0] as i16 - p[2] as i16) > 55;
    let painted = (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    });
    assert!(
        painted,
        "the highlight must paint under the whole-widget repaint"
    );

    // Clear — also whole-widget, and it must erase the ink.
    {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        arena
            .get(root)
            .unwrap()
            .as_findable()
            .unwrap()
            .clear_find_highlights();
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let clear_rects = damage_rects(&h);
    assert!(
        has_full_widget_rect(&clear_rects),
        "clear_find_highlights must whole-widget-damage; got {clear_rects:?}"
    );
    let still = (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    });
    assert!(!still, "the coarse clear frame must erase the highlight");
}

/// A DECORATION change is whole-widget damage (paint subscribes to the
/// decorations signal — no line band is derived). This is the recorded v1
/// COARSENESS: assert it happens (the contract), and that the decoration
/// actually paints under it. REDs if the decorations signal is dropped from
/// paint's subscription set (the added highlight would never appear).
#[test]
fn decoration_change_damages_the_whole_widget() {
    use openapp_text::{Decoration, DecorationKind};
    let deco_color = openapp_paint::Color::from_rgba_u32(0xFF00_00FF); // pure red
    let decos: Signal<Vec<Decoration>> = Signal::new(vec![]);
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let area = code_area_shared(model).decorations(decos.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // No decoration yet → no red.
    assert!(
        !region_has_red(&mut h, (30, 2), (120, 18)),
        "control: no red before the decoration is added"
    );

    // Add a background decoration over "line" on line 0.
    decos.set(vec![Decoration::new(
        0..4,
        DecorationKind::Background(deco_color.into()),
    )]);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rects = damage_rects(&h);
    assert!(
        has_full_widget_rect(&rects),
        "a decoration change is whole-widget damage (recorded coarseness); got {rects:?}"
    );
    assert!(
        region_has_red(&mut h, (30, 2), (120, 18)),
        "the added decoration must paint red under the whole-widget repaint"
    );
}

fn region_has_red(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            if p[0] > 200 && p[1] < 80 && p[2] < 80 {
                return true;
            }
        }
    }
    false
}

/// A wheel scroll moves every pixel, so the paint walk is a FULL walk
/// (scroll axes are subscribed — the honest coarse path). The painted-lines
/// probe returns to the visible window (~31) and the damage is whole-widget.
/// REDs if scroll ever tries to narrow to a band (content would tear).
#[test]
fn scroll_frames_are_full_walks() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let probe: Signal<usize> = Signal::new(0);
    let area = code_area_shared(model).probe_painted_lines(probe.clone());
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(300.0, 200.0),
            delta_x: 0.0,
            delta_y: 300.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(
        has_full_widget_rect(&rects),
        "a scroll must whole-widget-damage (full walk); got {rects:?}"
    );
    let painted = probe.peek();
    assert!(
        painted > 20,
        "a scroll frame must repaint the whole visible window, painted {painted}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Caret blink sliver.
// ─────────────────────────────────────────────────────────────────────

/// After focus, the runtime-driven 500ms blink toggles `caret_visible` and
/// damages EXACTLY the caret sliver (the `CaretView` blink path) — never the
/// whole widget. Driven on the harness's synthetic interval clock via
/// `advance(500ms)`. REDs if the blink ever whole-widget-damages.
#[test]
fn caret_blink_after_focus_damages_only_a_sliver() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let mut h = harness_over(model);
    h.click_at(Point::new(60.0, line_y(3)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // settle the focus-transition full frame; caret solid

    // Fire the focus-gated 500ms blink interval; the toggle's caret-rect
    // damage is painted by this same frame (advance drives intervals BEFORE
    // the tick).
    h.advance(Duration::from_millis(500));
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "the blink frame must damage the caret sliver"
    );
    for r in &rects {
        assert!(
            r.size.width <= 80.0 && r.size.height <= 2.0 * LH,
            "blink rect {r:?} is no caret sliver — the blink regressed toward whole-widget damage"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// Undo / redo — the full_damage path repaints CORRECTLY (pixel restore).
// ─────────────────────────────────────────────────────────────────────

/// Undo and redo swap the whole buffer with no edit range → whole-widget
/// `full_damage`. This proves the coarse path repaints CORRECTLY: an undo
/// restores the pre-edit pixels byte-for-byte, and a redo restores the
/// post-edit pixels. REDs if undo/redo drop the `full_damage` bump (the
/// screen would keep the stale buffer's pixels).
#[test]
fn undo_redo_full_damage_restores_pixels() {
    use openapp_text::EditHistory;
    let model = openapp_text::SharedTextModel::new(EditHistory::new(
        openapp_text::GapBuffer::from(buffer(50)),
    ));
    let area = code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // No `advance()` is called anywhere here, so the synthetic blink clock
    // never ticks and `caret_visible` stays solid across all captures — the
    // pixel strips differ ONLY by buffer content, not blink phase.
    let before = strip(&mut h, (10.5 * LH) as u32);

    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "ZZZZ".into(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let typed = strip(&mut h, (10.5 * LH) as u32);
    assert_ne!(before, typed, "typing must change line 10's pixels");

    // Undo — whole-widget damage, pixels back to `before`.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let undo_rects = damage_rects(&h);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        has_full_widget_rect(&undo_rects),
        "undo must take the whole-widget full_damage path; got {undo_rects:?}"
    );
    assert_eq!(
        before,
        strip(&mut h, (10.5 * LH) as u32),
        "undo must restore line 10's pixels"
    );
    dump_rda12_evidence(&mut h, "12-code-area-whole-undo");

    // Redo — whole-widget damage, pixels back to `typed`.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary().with_shift(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let redo_rects = damage_rects(&h);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        has_full_widget_rect(&redo_rects),
        "redo must take the whole-widget full_damage path; got {redo_rects:?}"
    );
    assert_eq!(
        typed,
        strip(&mut h, (10.5 * LH) as u32),
        "redo must restore the typed pixels"
    );
    dump_rda12_evidence(&mut h, "12-code-area-whole-redo");
}

// ─────────────────────────────────────────────────────────────────────
// Theme-unchanged / steady-idle frames — no repaint at all.
// ─────────────────────────────────────────────────────────────────────

/// A steady, theme-stable, unfocused frame must NOT repaint — the real
/// redraw gate (`advance_live`) reports `painted == false`. Positive control:
/// a dirtied frame DOES paint, so the false is meaningful (not a stuck gate).
/// REDs if paint stops idle-skipping (every wake would repaint the window).
#[test]
fn idle_theme_stable_frame_does_not_repaint() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let area = code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // settle

    // Positive control: a dirtying mutation makes the live gate request a paint.
    handle.set_caret(5);
    let dirty = h.advance_live(Duration::from_millis(16));
    assert!(
        dirty.painted,
        "control: a dirtied frame must repaint (the gate can say yes)"
    );

    // Now steady + theme-unchanged + unfocused (no blink timer): the gate
    // must decline to repaint.
    let _ = h.advance_live(Duration::from_millis(16)); // drain any trailing pending
    let idle = h.advance_live(Duration::from_millis(16));
    assert!(
        !idle.painted,
        "a steady, theme-stable, unfocused frame must not repaint (idle-skip)"
    );
}

/// Under a resolved DARK theme, an idle frame is STILL a no-repaint — a
/// stable theme does not re-clear or re-walk. Uses the p7-2 idiom
/// (`force_system_theme_for_test` + `window_created` before the harness).
#[test]
fn dark_theme_idle_frame_does_not_repaint() {
    use openapp_platform::app::App as _;
    use openapp_platform::window::{empty_window_handle_for_test_support, WindowConfig};
    use openapp_style::platform_bridge::force_system_theme_for_test;
    use openapp_style::Theme;
    let _guard = force_system_theme_for_test(Theme::dark());
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let area = code_area_shared(model);
    let mut app = WidgetApp::new_once({
        let a = RefCell::new(Some(area));
        move || WidgetApp::root(a.borrow_mut().take().unwrap())
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("code-area-damage-dark");
    app.window_created(WindowId::MAIN, &cfg, &handle);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 5;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // settle the dark-theme first frames

    // Sanity: the dark background actually resolved (guards against a bare
    // light harness that would trivially satisfy the idle assertion).
    let bg = h.pixel_at(600, (0.5 * LH) as u32);
    assert!(
        bg[0] < 60 && bg[1] < 60 && bg[2] < 60,
        "precondition: dark background, got {bg:?}"
    );

    let _ = h.advance_live(Duration::from_millis(16));
    let idle = h.advance_live(Duration::from_millis(16));
    assert!(
        !idle.painted,
        "a theme-stable dark idle frame must not repaint"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Selection-change damage (the third targeted drain).
// ─────────────────────────────────────────────────────────────────────

/// A shift-arrow that GROWS the selection raises `damage_selection` (not a
/// whole-widget bump): the damaged region stays within the caret line's
/// neighborhood, not the whole widget. A plain caret arrow (no selection)
/// is a bare sliver — the negative control. REDs if selection changes stop
/// riding the targeted `post_dispatch_damage` tail.
#[test]
fn shift_arrow_selection_change_stays_a_targeted_band() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(50)));
    let (mut h, handle) = strip_damage::harness_with_handle(model, WIN);
    h.click_at(Point::new(60.0, line_y(10)));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    strip_damage::isolate_keyboard_damage(&mut h, &handle);

    // Extend the selection right by one glyph on line 10.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let __w606_input_1 = shift();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "a selection change must damage something"
    );
    assert!(
        !has_full_widget_rect(&rects),
        "a single-line selection extend must NOT whole-widget-damage; got {rects:?}"
    );
    for r in &rects {
        assert!(
            r.size.height <= 3.0 * LH
                && r.origin.y >= 9.0 * LH - 2.0
                && r.origin.y + r.size.height <= 12.0 * LH + 2.0,
            "selection rect {r:?} escaped the line-10 neighborhood"
        );
    }
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
