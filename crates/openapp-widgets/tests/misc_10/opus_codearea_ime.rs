//! Inline IME preedit behavior for the **CodeArea scaffold**
//! (`ImeComposition` / `ImeCommit` arms + the caret-line preedit paint —
//! `code_area.rs` ~L1791-1963 for the paint, ~L2272-2300 for the event
//! arms). The runtime owns composition lifecycle and delivers canonical edits
//! through CodeArea's document adapter. Committed text
//! becomes a real edit through `edit()`; the composition preedit renders
//! INLINE on the caret line (composed-string substitution, underline,
//! bar anchored at the IME cursor WITHIN the preedit) while the model
//! stays untouched.
//!
//! Gates here (behavioral — model text, painted pixels — never internals):
//! composition damages only the caret line (distant-line byte-identity);
//! the IME cursor byte-range moves the caret bar within the preedit;
//! commit replaces an active selection (replace_target); composition on
//! the LAST line; multibyte preedit over multibyte line context (byte-slice
//! safety); empty-commit pinned (Ignored + preedit cleared); empty preedit
//! = composition reset (line restored); clicking settles composition at its
//! original position without moving stale preedit; read-only composition renders but
//! commit must not mutate; and the model never contains preedit text at any
//! composition step.
//!
//! Helpers (buffer/strip/key/cmd/shift/harness_over/WIN/LH) are COPIED from
//! `code_area_scaffold_shipgate.rs` — test files cannot import each other.
//! Each test names the product-code revert that RE-REDs it (AP#18 idiom).

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

// ── copied helpers ─────────────────────────────────────────────────────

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

/// Row of physical pixels at `y`, for frame-difference assertions.
fn strip(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Vec<[u8; 4]> {
    (0..(WIN.width as u32))
        .step_by(8)
        .map(|x| h.pixel_at(x, y))
        .collect()
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

#[allow(dead_code)]
fn cmd() -> Modifiers {
    Modifiers::NONE.with_cmd(true)
}

// ── local helpers ──────────────────────────────────────────────────────

/// Physical y of the vertical mid-row of text line `n` (line-0-centered).
fn row(n: usize) -> u32 {
    ((n as f32 + 0.5) * LH) as u32
}

/// Leftmost x of the caret bar on the row at physical `y`, if the bar is
/// painted. Card `w3-04`: the caret is the TEXT INK (as in every editor), so
/// its colour no longer tells it from a glyph or the black preedit underline —
/// the bar is what the BLINK changes on that row: the row is read in the
/// shown and the hidden phase (the runtime's own blink, stepped on the
/// synthetic clock), then the caret is shown again.
fn caret_bar_x(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Option<u32> {
    let width = WIN.width as u32;
    if !caret_phase(h, true) {
        return None;
    }
    let shown: Vec<[u8; 4]> = (0..width).map(|x| h.pixel_at(x, y)).collect();
    if !caret_phase(h, false) {
        return None;
    }
    let hidden: Vec<[u8; 4]> = (0..width).map(|x| h.pixel_at(x, y)).collect();
    caret_phase(h, true);
    (0..width).find(|&x| shown[x as usize] != hidden[x as usize])
}

/// Advance the synthetic clock one blink phase at a time until the focused
/// caret's blink phase is `want` (a fresh edit holds the first toggle, so it
/// may take two). `false` when nothing caret-bearing is focused.
fn caret_phase(h: &mut HeadlessHarness<WidgetApp>, want: bool) -> bool {
    fn phase(h: &HeadlessHarness<WidgetApp>) -> Option<bool> {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)?
            .focused_caret_visible_for_test()
    }
    for _ in 0..8 {
        match phase(h) {
            None => return false,
            Some(v) if v == want => return true,
            Some(_) => {
                let _ = h.advance(std::time::Duration::from_millis(600));
            }
        }
    }
    phase(h) == Some(want)
}

// w5-198: the local `caret_to_line_start` (click on the line, Home) is gone — callers use the harness's `click_at` + `press_key`.

// ── gates ──────────────────────────────────────────────────────────────

/// The `ImeComposition` arm damages only the caret-line band
/// (`damage_edit_band(line, false)`), and the composed-string substitution
/// (paint ~L1796-1816) paints the preedit inline there. REDs on: removing
/// the composed_holder block (caret line stops changing) — the distant-line
/// arm is the negative control that keeps the caret-line assert honest.
#[test]
fn composition_repaints_caret_line_only_distant_lines_byte_identical() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(8)));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let base_caret = strip(&mut h, row(0));
    let base_distant = strip(&mut h, row(6)); // 6 lines away — clear of ±1 overscan

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "にほんご";
        let __w606_input_2 = Some((12, 12));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };

    assert_ne!(
        base_caret,
        strip(&mut h, row(0)),
        "the preedit must render inline on the caret line"
    );
    assert_eq!(
        base_distant,
        strip(&mut h, row(6)),
        "a distant line's pixels must be byte-identical — composition damages only the caret band"
    );
    assert!(
        !model.borrow().to_string().contains("にほんご"),
        "composition must not touch the model"
    );
}

/// The caret bar sits at the IME cursor WITHIN the preedit
/// (paint ~L1937-1942: `local + cursor.end.min(pre_len)`). A 9-byte ASCII
/// preedit with cursor at (0,0) anchors the bar at the preedit START; at
/// (9,9) at its END — the bar must move right. REDs on reverting that
/// branch to the plain `caret - range.start` (bar wouldn't budge).
#[test]
fn preedit_cursor_byte_range_moves_the_caret_bar() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(4)));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "abcdefghi";
        let __w606_input_2 = Some((0, 0));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    let x_start = caret_bar_x(&mut h, row(0)).expect("caret bar visible at preedit start");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "abcdefghi";
        let __w606_input_2 = Some((9, 9));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    let x_end = caret_bar_x(&mut h, row(0)).expect("caret bar visible at preedit end");

    assert!(
        x_end > x_start + 20,
        "cursor (9,9) must anchor the bar well right of cursor (0,0): start={x_start} end={x_end}"
    );
}

/// `cursor: None` anchors the bar at the preedit END (`unwrap_or(pre_len)`);
/// `Some((0,0))` at the START. Negative control for the cursor branch's
/// None arm. REDs if the `.unwrap_or(pre_len)` fallback becomes
/// `unwrap_or(0)` (bar would collapse to the start).
#[test]
fn preedit_cursor_none_anchors_bar_at_the_end() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(4)));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "abcdefghi";
        let __w606_input_2 = Some((0, 0));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    let x_start = caret_bar_x(&mut h, row(0)).expect("bar at start for (0,0)");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "abcdefghi";
        let __w606_input_2 = None;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    let x_none = caret_bar_x(&mut h, row(0)).expect("bar visible for cursor None");

    assert!(
        x_none > x_start + 20,
        "cursor None must anchor the bar at the preedit END, not the start: start={x_start} none={x_none}"
    );
}

/// `ImeCommit` inserts through `edit(self.replace_target(), text)`, and
/// `replace_target` returns the SELECTION range when one is live — so a
/// commit over a selection REPLACES it. REDs if `replace_target` stops
/// consulting `selection_range` (commit would insert beside the selection).
#[test]
fn commit_replaces_an_active_selection() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Select the leading "line " (5 graphemes) of line 0.
    for _ in 0..5 {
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
    }
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "漢字".into(),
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
        model.borrow().to_string().lines().next().unwrap(),
        "漢字0 of the demo buffer",
        "commit must replace the live selection, not insert alongside it"
    );
}

/// Composition on the buffer's LAST line (no trailing '\n') — the paint
/// slices `text[..local]`/`text[local..]` off `line_range(last)`; an
/// off-by-one at the buffer end would panic or drop the preedit. REDs if
/// the composed_holder block regresses on the final line's geometry.
#[test]
fn composition_renders_on_the_last_line() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let mut h = harness_over(model.clone());
    let last = 4;
    let _ = h.click_at(Point::new(60.0, row(last) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let base = strip(&mut h, row(last));
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "さいご";
        let __w606_input_2 = Some((9, 9));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };

    assert_ne!(
        base,
        strip(&mut h, row(last)),
        "preedit must render on the last line"
    );
    assert!(
        caret_bar_x(&mut h, row(last)).is_some(),
        "the composition caret bar must paint on the last line"
    );
    assert_eq!(
        *model.borrow(),
        buffer(5),
        "last-line composition must not touch the model"
    );
}

/// Multibyte preedit inserted into MULTIBYTE line context, caret parked
/// mid-line on a real grapheme boundary (ArrowRight is grapheme-correct).
/// The composed-string substitution does `&text[..local] + pre + &text[local..]`:
/// if `local` were ever a non-char-boundary byte the slice would PANIC.
/// This is the byte-slice-safety gate. REDs if composed_holder starts
/// slicing by char-count instead of the caret's byte offset.
#[test]
fn multibyte_preedit_over_multibyte_line_context() {
    // 2-byte Greek letters: αβγδε → boundaries at bytes 0,2,4,6,8,10.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("αβγδε tail".to_string()));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Move 3 graphemes in → byte offset 6 (a valid boundary, mid-multibyte-run).
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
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
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let base = strip(&mut h, row(0));
    // If the paint sliced by char-count this compose call would panic the tick.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "日本語";
        let __w606_input_2 = Some((9, 9));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };

    assert_ne!(
        base,
        strip(&mut h, row(0)),
        "multibyte preedit must render in multibyte context"
    );
    assert_eq!(
        *model.borrow(),
        "αβγδε tail",
        "composition must not touch the multibyte model"
    );
}

/// Empty commit (`text: ""`) SHOULD drop the preedit and restore the
/// caret line, mirroring `ImeComposition{""}` (which passes — see
/// `empty_preedit_composition_resets_and_restores_the_line`).
///
/// BUG (product): the `ImeCommit` arm clears the preedit STATE
/// (`*self.preedit.borrow_mut() = None`) but then `return Ignored` BEFORE
/// raising any damage — no `damage_edit_band`, no `full_damage` bump, and
/// `Ignored` skips the `post_dispatch_damage` tail. So the stale preedit
/// (glyphs + caret parked at the composition cursor) lingers on screen
/// until the NEXT unrelated repaint. The sibling `ImeComposition{""}` arm
/// clears the same state AND calls `damage_edit_band`, hence restores
/// correctly — the asymmetry is the proof. Pixel repro: after an empty
/// commit over an "みらい"/cursor(9,9) composition, the caret bar is still
/// at the preedit-end x (~72) with preedit glyphs painted, instead of the
/// bare line-0 text + caret at the line-start x (~32). Fix = have the
/// empty-commit path damage the caret line (or fall through to the
/// composition-reset damage) before returning. Un-ignore once fixed.
#[test]
fn empty_commit_is_ignored_and_clears_the_preedit() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(4)));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let quiet = strip(&mut h, row(0));
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "みらい";
        let __w606_input_2 = Some((9, 9));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    assert_ne!(
        quiet,
        strip(&mut h, row(0)),
        "precondition: the preedit is painted"
    );

    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        quiet,
        strip(&mut h, row(0)),
        "an empty commit must clear the preedit and restore the caret line"
    );
    assert_eq!(
        *model.borrow(),
        buffer(4),
        "an empty commit must not mutate the model"
    );
}

/// Empty PREEDIT (`ImeComposition { preedit: "" }`) is the contract's
/// "composition reset" → clear (`None`). The caret line must repaint back
/// to its pre-composition pixels. REDs if the arm stops mapping an empty
/// preedit to `None` (a wedged empty composition would keep repainting the
/// stale run / mis-anchor the bar).
#[test]
fn empty_preedit_composition_resets_and_restores_the_line() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(4)));
    let mut h = harness_over(model);
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let quiet = strip(&mut h, row(0));
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "へんかん";
        let __w606_input_2 = Some((12, 12));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    assert_ne!(
        quiet,
        strip(&mut h, row(0)),
        "precondition: preedit painted"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "";
        let __w606_input_2 = None;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    assert_eq!(
        quiet,
        strip(&mut h, row(0)),
        "an empty-preedit composition must reset and restore the caret line"
    );
}

/// Clicking commits the preedit at its original location before moving the caret.
/// Compare the destination line against its caret-only baseline, then verify
/// model placement and suppression of the trailing platform commit.
#[test]
fn click_elsewhere_commits_preedit_without_migrating_it() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(6)));
    let mut h = harness_over(model.clone());

    // Baseline: line 2 focused, caret present, NO composition.
    h.click_at(Point::new(60.0, row(2) as f32));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let line2_caret_only = strip(&mut h, row(2));

    // Compose on line 0, then click back onto line 2 (same column).
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let resets = std::rc::Rc::new(std::cell::Cell::new(0));
    let sink = resets.clone();
    h.app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn()> =
                    std::rc::Rc::new(move || sink.set(sink.get() + 1));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeReset => {
                        callback();
                        true
                    }
                    _ => true,
                })
            }),
        ));
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "aaaaaa";
        let __w606_input_2 = Some((6, 6));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    h.click_at(Point::new(60.0, row(2) as f32));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let line2_after = strip(&mut h, row(2));

    assert_eq!(
        line2_caret_only, line2_after,
        "the clicked line has no stale preedit"
    );
    let expected = format!("aaaaaa{}", buffer(6));
    assert_eq!(
        *model.borrow(),
        expected,
        "commit at the original caret before moving"
    );
    assert_eq!(
        resets.get(),
        1,
        "click ends one composition and tells the platform once"
    );
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "aaaaaa".into(),
        });
        h.tick()
    };
    assert_eq!(
        *model.borrow(),
        expected,
        "late commit must not insert at the new caret"
    );
    assert_eq!(resets.get(), 1, "late commit must not reset again");
}

/// Read-only composition: the preedit MAY render, but `ImeCommit` funnels
/// through `edit()`, whose `if self.read_only { return; }` guard (L1057)
/// blocks the mutation. Pins actual: model unchanged after a commit. REDs
/// if that read-only guard in `edit()` is removed.
#[test]
fn read_only_composition_renders_but_commit_does_not_mutate() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let area = code_area_shared(model.clone()).read_only(true);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once({
            let a = std::cell::RefCell::new(Some(area));
            move || WidgetApp::root(a.borrow_mut().take().unwrap())
        });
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
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Composition itself is not guarded by read_only — it may paint.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "ロック";
        let __w606_input_2 = Some((9, 9));
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let preedit: &str = __w606_input_1;
        let cursor: Option<(usize, usize)> = __w606_input_2;
        {
            let _ = h.dispatch_event(&UiEvent::ImeComposition {
                preedit: preedit.to_string(),
                cursor,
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
    };
    // The load-bearing pin: a COMMIT must not mutate a read-only model.
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "字".into() });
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
        *model.borrow(),
        buffer(3),
        "read-only must reject the IME commit (the edit() read_only guard)"
    );
}

/// The model must NEVER contain preedit text — poll it across a growing
/// composition (the CJK candidate-narrowing sequence), then confirm the
/// COMMIT is the only thing that reaches the model. REDs if the
/// `ImeComposition` arm ever writes the preedit into the model.
#[test]
fn model_never_contains_preedit_during_composition() {
    let original = buffer(4);
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(original.clone()));
    let mut h = harness_over(model.clone());
    let _ = h.click_at(Point::new(60.0, row(0) as f32));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // CJK-only fragments — none can be a substring of the ASCII buffer, so
    // `!contains` is a meaningful "the preedit didn't leak into the model".
    for (pre, cur) in [
        ("に", (3usize, 3usize)),
        ("にほ", (6, 6)),
        ("にほん", (9, 9)),
        ("日本語", (9, 9)),
    ] {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = pre;
            let __w606_input_2 = Some(cur);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let preedit: &str = __w606_input_1;
            let cursor: Option<(usize, usize)> = __w606_input_2;
            {
                let _ = h.dispatch_event(&UiEvent::ImeComposition {
                    preedit: preedit.to_string(),
                    cursor,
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
        };
        assert!(
            !model.borrow().to_string().contains(pre),
            "model must not contain preedit fragment {pre:?} during composition"
        );
        assert_eq!(
            *model.borrow(),
            original,
            "composition step must leave the model byte-identical"
        );
    }

    // Only the commit reaches the model.
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "日本".into(),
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
    assert!(
        model.borrow().to_string().contains("日本"),
        "the commit — and only the commit — mutates the model"
    );
    assert!(
        !model.borrow().to_string().contains("にほん"),
        "the preedit string must never survive into the model"
    );
}
