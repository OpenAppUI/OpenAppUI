//! **CodeArea × hard-tab adoption** behavioral ship-gate
//! (`.tab_columns` → `LineShapeCache::set_tab_width` → openapp-text
//! `ParagraphOptions::tab_width`). Companion to the two tab gates already in
//! `code_area_scaffold_shipgate.rs`
//! (`tab_columns_aligns_hard_tabs_to_space_columns` +
//! `click_after_hard_tab_maps_to_the_tabbed_column`) — this file does NOT
//! duplicate them. It covers the interactions those two skip: editing/
//! selection byte-truth over tabs, h-scroll caret-follow past tabs,
//! highlighter + tab geometry coherence, `tab_columns(1)`, the hard-tab ↔
//! 4-space-`TAB`-insert mix, find/replace byte-addressing across a tab, the
//! seam-#5 a11y runs (a `\t` is ONE character + tabbed run geometry), and
//! PageDown column memory over tabs.
//!
//! House idioms honored: pixel probes are alpha-blend-aware; the two shape
//! sites the widget uses (paint vs geometry hit-test/caret_x) are exercised
//! through the same production funnel; AX geometry is read from the REAL
//! publish (`publish_full_ax_tree`), not an internal proxy. Every gate names
//! (in a comment) the product-code revert that REDs it (AP#18).
//!
//! THE feature under test lives in `code_area.rs`: `resolved_tab_width`
//! (columns × the font's space advance) and `shape_line`'s two-step
//! `set_tab_width` before every shape. The single revert that REDs almost
//! every geometry gate here: delete the
//! `self.shapes.borrow_mut().set_tab_width(tab_width);` line in
//! `CodeArea::shape_line` — the tab then falls back to Skia's default stop
//! (≈ one space) and paint/hit-test/caret_x/a11y all shift.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::Paragraph as _;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_text::{
    BytePos, HighlightSpan, LineShapeCache, ResolvedRunStyle, TextModel, TextStyle,
};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{code_area, code_area_shared, CodeArea};

// ── donor helpers (copied — test files cannot import each other) ─────────

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The editor ground (`defaults::code_area(..).background`, the
/// `surface` role) — computed from the token, never a literal.
fn editor_bg() -> [u8; 4] {
    rgba_of(openapp_style::defaults::code_area(&openapp_style::Theme::light()).background)
}
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// `Color` → the harness's `[r, g, b, a]` pixel.
fn rgba_of(c: openapp_paint::Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

/// Whether the caret bar paints inside the physical region. Card `w3-04`:
/// the caret is the TEXT INK (as in every editor), so its colour no longer
/// tells it from a glyph — the caret is what the BLINK changes. The region is
/// read in the shown phase and in the hidden phase (the runtime's own blink,
/// stepped on the synthetic clock), then the caret is shown again; any pixel
/// that differs is the bar.
fn caret_in(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
) -> bool {
    fn grab(
        h: &mut HeadlessHarness<WidgetApp>,
        (x0, y0): (u32, u32),
        (x1, y1): (u32, u32),
    ) -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                out.push(h.pixel_at(x, y));
            }
        }
        out
    }
    if !caret_phase(h, true) {
        return false; // nothing caret-bearing is focused: no bar anywhere
    }
    let shown = grab(h, (x0, y0), (x1, y1));
    if !caret_phase(h, false) {
        return false;
    }
    let hidden = grab(h, (x0, y0), (x1, y1));
    caret_phase(h, true);
    shown != hidden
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

fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

/// Mount any built CodeArea and settle three frames (paint commits
/// `last_bounds`, the hit-test/caret-cache anchor).
fn mount<M: TextModel + 'static>(area: CodeArea<M>) -> HeadlessHarness<WidgetApp> {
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

// w5-198: the local `caret_to_line_start` (click on the line, Home) is gone — callers use the harness's `click_at` + `press_key`.

/// Leftmost dark (glyph-ink) pixel x on physical row `row`, scanning from
/// just right of the gutter. `None` if the row is blank (all light).
fn ink_start(h: &mut HeadlessHarness<WidgetApp>, row: u32) -> Option<u32> {
    (24..700u32).find(|&x| {
        let p = h.pixel_at(x, row);
        p[0] < 180 && p[1] < 180 && p[2] < 180
    })
}

/// Menlo-13 space advance (px) — the tab-width unit `resolved_tab_width`
/// multiplies by the column count. Computed the SAME way the widget does
/// (`shape(" ")` on a plain style), so tolerances track the real metric.
fn space_advance() -> f32 {
    let style = TextStyle::plain(13.0, openapp_paint::Color::rgb(0, 0, 0))
        .with_font_family("Menlo".to_string());
    LineShapeCache::new(8)
        .shape(" ", &style, openapp_geo::LayoutDirection::Ltr)
        .intrinsic_size()
        .width
}

// ── 1. editing byte-truth over hard tabs ────────────────────────────────

/// Typing before AND immediately after a hard tab: a `\t` is one byte, and
/// the caret math (byte offsets) is unaffected by how wide the tab RENDERS.
/// Revert that REDs: any off-by-tab-columns in the model splice.
#[test]
fn typing_around_a_hard_tab_keeps_byte_truth() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tabc".to_string()));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let handle = area.handle();
    let mut h = mount(area);

    // Insert at the very start (before the tab).
    let _ = h.click_at(Point::new(60.0, line_y(0)));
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
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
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
        &*model.borrow(),
        "Z\tabc",
        "insert lands before the tab byte"
    );
    assert_eq!(handle.caret(), 1, "caret sits just before the tab (byte 1)");

    // Now BETWEEN the tab and 'a' (the tab is byte 1 after the Z insert).
    handle.set_caret(2);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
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
        &*model.borrow(),
        "Z\tQabc",
        "insert lands immediately after the tab byte"
    );
    assert_eq!(handle.caret(), 3, "caret advances one byte past the insert");
}

/// Backspace over a hard tab removes exactly ONE byte (the `\t`), never a
/// tab-columns'-worth of anything. Revert: expanding `\t` to spaces in the
/// buffer (it must stay a single byte — `TAB`-insert is the ONLY spaces
/// path) would make this delete a lone space.
#[test]
fn backspace_deletes_a_hard_tab_as_one_byte() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tX".to_string()));
    let area = code_area_shared(model.clone()).tab_columns(8);
    let handle = area.handle();
    let mut h = mount(area);

    h.click_at(Point::new(60.0, line_y(0))); // focus
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_caret(1); // between the tab and 'X'
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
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
        &*model.borrow(),
        "X",
        "backspace removes the single tab byte"
    );
    assert_eq!(handle.caret(), 0, "caret re-lands at line start");
}

/// A selection spanning hard tabs is a plain byte range; typing replaces
/// exactly it. Revert: selection/replace math that counted tab COLUMNS
/// instead of bytes.
#[test]
fn selection_across_hard_tabs_replaces_the_byte_range() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("a\tb\tc".to_string()));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let handle = area.handle();
    let mut h = mount(area);
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    handle.select(0..3); // "a\tb"
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        &handle.text().with(str::to_owned)[handle.selection().unwrap()],
        "a\tb",
        "range spans a tab"
    );
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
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
        &*model.borrow(),
        "Z\tc",
        "typing replaces the tab-spanning selection"
    );
}

// ── 2. h-scroll caret-follow past tabs ──────────────────────────────────

/// A long line PADDED by wide hard tabs: `End` must h-scroll so the
/// end-of-line caret stays on screen. Without tab-stop shaping the line
/// measures narrower, so a broken build could leave the caret *just*
/// off-screen; with `tab_columns(8)` the leading tabs make the true width
/// unmistakably past the 900px window. Revert (drop `set_tab_width`) shrinks
/// the measured width so `caret_x` under-reports and the follow can stall.
#[test]
fn caret_follow_scrolls_horizontally_past_hard_tabs() {
    let mut line = "\t\t\t".to_string();
    line.push_str(&(0..40).map(|i| format!("word{i} ")).collect::<String>());
    line.push_str("SENTINEL_END");
    let area = code_area(openapp_text::GapBuffer::from(line)).tab_columns(8);
    let mut h = mount(area);

    let _ = h.click_at(Point::new(60.0, line_y(0)));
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
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (60, 20)),
        "precondition: caret bar visible at the tab-indented line start"
    );

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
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
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // caret-follow sets scroll_x; paint self-heals the clamp
    assert!(
        caret_in(&mut h, (24, 0), (899, 20)),
        "End on a tab-padded long line must h-scroll so the caret stays visible"
    );
    // And the view genuinely scrolled (the left edge is no longer column 0):
    // the first on-screen ink is NOT the original line-start tab region.
    assert!(
        !caret_in(&mut h, (24, 0), (40, 20)),
        "the caret left the line-start region — the view scrolled right"
    );
}

// ── 3. highlighter + tab geometry coherence ─────────────────────────────

/// Mirror of `highlighter_metric_changing_tokens_do_not_drift_click_geometry`,
/// but the line is TAB-INDENTED. Both paint and the click→byte hit-test must
/// shape through the SAME `(tab_width, spans)` funnel; if either dropped the
/// tab width OR the spans, a click computed from the true geometry would
/// resolve to a shifted byte. Revert: drop `set_tab_width` in `shape_line`
/// (tab narrows → later bytes shift) OR shape a geometry path without spans.
#[test]
fn highlighted_tabbed_line_keeps_click_geometry() {
    let line = "\tlet keyword_here = 1";
    let kw = line.find("let").unwrap();
    let word = line.find("keyword_here").unwrap();
    // Oversize "let" (a per-run SIZE override — metric-changing even in the
    // monospace face, unlike bold).
    let big_let = move |_text: &str, _: usize, _: &openapp_style::Theme| {
        vec![HighlightSpan::new(
            kw..kw + 3,
            ResolvedRunStyle::default().with_size(Some(20.0)),
        )]
    };

    let style = TextStyle::plain(13.0, openapp_paint::Color::rgb(0, 0, 0))
        .with_font_family("Menlo".to_string());
    let tab_w = space_advance() * 4.0;

    // Reference geometry: the widget's exact shape (tab width THEN spans).
    let (x_word_mid, x_plain_mid) = {
        let mut cache = LineShapeCache::new(16);
        cache.set_tab_width(Some(tab_w));
        let spans = big_let(line, 0, &openapp_style::Theme::light());
        let big = cache.shape_highlighted(line, &spans, &style, openapp_geo::LayoutDirection::Ltr);
        cache.set_tab_width(Some(tab_w));
        let plain = cache.shape(line, &style, openapp_geo::LayoutDirection::Ltr);
        (
            big.caret_rect(BytePos(word + 4)).origin.x,
            plain.caret_rect(BytePos(word + 4)).origin.x,
        )
    };
    // Gate self-check: the oversized head must actually move later advances,
    // else the gate can't detect drift.
    assert!(
        (x_word_mid - x_plain_mid).abs() > 1.0,
        "gate self-check: the size override must change advances (hl {x_word_mid} vs plain {x_plain_mid})"
    );

    let area = code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from(line.to_string()),
    ))
    .tab_columns(4)
    .highlighter(big_let);
    let handle = area.handle();
    let mut h = mount(area);

    // Double-click mid-"keyword_here" at the HIGHLIGHTED-shaping x.
    // text_x = gutter(1-digit ≈ 24) + PAD_X 8 = 32.
    let pos = Point::new(32.0 + x_word_mid + 1.0, line_y(0));
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = pos;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let click_count: u8 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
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

    let sel = handle.selection().expect("double-click selects a word");
    assert_eq!(
        &handle.text().with(str::to_owned)[sel],
        "keyword_here",
        "click→byte on a highlighted TAB-indented line must resolve against the \
         (tab_width, spans) shaping — a shifted word means a geometry path dropped one"
    );
}

// ── 4. tab_columns(1) ───────────────────────────────────────────────────

/// `tab_columns(1)`: a hard tab advances to the next 1-column stop = one
/// space width, so `"\tX"` aligns its 'X' with `" X"` (a single leading
/// space). Control: `tab_columns(4)` does NOT (X lands at column 4).
/// Revert: `columns.max(1)` clamp removed and a 0 sneaking through, or the
/// space-advance multiply dropped.
#[test]
fn tab_columns_one_aligns_a_tab_with_a_single_space() {
    // "\tX" on line 0, " X" on line 1: at columns(1) their X ink aligns.
    let one = code_area(openapp_text::GapBuffer::from("\tX\n X".to_string())).tab_columns(1);
    let mut h1 = mount(one);
    let tab_x = ink_start(&mut h1, (0.5 * LH) as u32).expect("tab-line X painted");
    let space_x = ink_start(&mut h1, (1.5 * LH) as u32).expect("space-line X painted");
    assert!(
        tab_x.abs_diff(space_x) <= 2,
        "tab_columns(1): \\t must advance one column, aligning with a single space \
         (tab {tab_x}px vs space {space_x}px)"
    );

    // Control: at columns(4) the tab reaches column 4 — clearly NOT one space.
    let four = code_area(openapp_text::GapBuffer::from("\tX\n X".to_string())).tab_columns(4);
    let mut h4 = mount(four);
    let tab_x4 = ink_start(&mut h4, (0.5 * LH) as u32).expect("tab-line X painted");
    let space_x4 = ink_start(&mut h4, (1.5 * LH) as u32).expect("space-line X painted");
    assert!(
        tab_x4.abs_diff(space_x4) > 4,
        "control: tab_columns(4) must NOT align \\t with one space \
         (tab {tab_x4}px vs space {space_x4}px)"
    );
}

// ── 5. hard tabs ↔ 4-space TAB-insert mix ───────────────────────────────

/// The Tab KEY inserts spaces (`TAB` = 4 spaces) while a hard `\t` already
/// in the buffer renders at `tab_columns`. With `tab_columns(4)` the two
/// indent styles must land the following glyph at the SAME visual column:
/// a hard-tabbed line and a 4-space-indented line align. Revert: change the
/// `TAB` const width away from 4, or drop `set_tab_width` (the hard tab then
/// renders narrower than the 4 spaces and the columns diverge).
#[test]
fn hard_tab_and_four_space_tab_insert_align_at_columns_four() {
    // Both lines lead with the SAME glyph ('X') so the pixel compare is a
    // pure position test — different letters carry different left side
    // bearings and would add a few px of glyph-shape noise.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tX0\nX1".to_string()));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let mut h = mount(area);

    // Indent line 1 with the Tab KEY (inserts 4 spaces, NOT a hard tab).
    let _ = h.click_at(Point::new(60.0, line_y(1)));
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
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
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
    assert_eq!(
        &*model.borrow(),
        "\tX0\n    X1",
        "the Tab key inserts spaces; the buffer now mixes one hard tab and four spaces"
    );

    // The hard-tabbed 'X' (line 0) and the space-indented 'X' (line 1) must
    // ink at the same x (both column 4). The caret sits right before line 1's
    // 'X' and is the text ink (card w3-04): measure in its hidden blink phase.
    assert!(
        caret_phase(&mut h, false),
        "setup: the focused caret blinks"
    );
    let tab_x = ink_start(&mut h, (0.5 * LH) as u32).expect("line 0 'X' painted");
    let space_x = ink_start(&mut h, (1.5 * LH) as u32).expect("line 1 'X' painted");
    assert!(
        tab_x.abs_diff(space_x) <= 2,
        "a hard tab (columns 4) and a 4-space TAB insert must align the same glyph \
         (hard-tab 'X' {tab_x}px vs 4-space 'X' {space_x}px)"
    );
}

// ── 6. find/replace byte-addressing across a tabbed span ────────────────

/// Find/replace (the byte-range edit the findable seam performs) over a
/// buffer whose lines carry leading hard tabs: the byte offsets `text.find`
/// returns are unaffected by tab RENDERING, the replace lands, and the
/// spliced tabbed line STILL shapes with tab stops (the following glyph
/// stays at its column). Revert: an off-by-tab-width in the splice, or
/// `set_tab_width` dropped (the post-edit line's glyph column shifts).
#[test]
fn find_replace_across_a_tabbed_span_keeps_model_and_tab_geometry() {
    // Both lines lead with "\tX" (same first glyph) so the post-splice pixel
    // compare is a pure tab-stop position test.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "\tXalpha\n\tXbeta".to_string(),
    ));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let handle = area.handle();
    let mut h = mount(area);

    // "Find" the occurrence — its byte offset is past a tab AND a newline;
    // tab rendering must not perturb the byte math.
    let at = handle
        .text()
        .with(str::to_owned)
        .find("beta")
        .expect("target present");
    assert!(
        handle.replace(at..at + 4, "gamma").is_ok(),
        "replace the found span"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        &*model.borrow(),
        "\tXalpha\n\tXgamma",
        "the replacement lands byte-exactly"
    );
    assert_eq!(
        handle.caret(),
        at + 5,
        "caret rests at the end of the inserted text"
    );

    // Geometry survives the splice: line 1 re-shaped, but its leading 'X'
    // (after a hard tab) must still sit at column 4 — same x as line 0's 'X'.
    let x0 = ink_start(&mut h, (0.5 * LH) as u32).expect("line 0 'X' painted");
    let x1 = ink_start(&mut h, (1.5 * LH) as u32).expect("line 1 'X' painted");
    assert!(
        x0.abs_diff(x1) <= 2,
        "the spliced tabbed line must still render at tab stops (line0 X {x0}px vs line1 X {x1}px)"
    );
}

// ── 7. a11y runs of tabbed lines ────────────────────────────────────────

/// Seam #5 (browse-mode text): a hard `\t` is ONE grapheme — its
/// `character_lengths` entry is 1, and the lengths sum to the run's byte
/// length. Revert: `next_boundary` mishandling of `\t` (it must treat a tab
/// as a lone 1-byte grapheme) or a run built from expanded tabs.
#[test]
fn accessibility_character_lengths_count_a_hard_tab_as_one() {
    // Bare Widget call (no harness needed for the non-geometry legs — the
    // existing a11y shipgate's idiom).
    let area = code_area(openapp_text::GapBuffer::from("\tab\n\t\tc".to_string())).tab_columns(4);
    let content = Widget::accessibility_text(&area).expect("CodeArea publishes text semantics");
    assert_eq!(content.runs.len(), 2);
    assert_eq!(
        content.runs[0].text, "\tab\n",
        "run text keeps the tab and the break"
    );
    assert_eq!(
        content.runs[0].character_lengths,
        vec![1, 1, 1, 1],
        "tab=1, a=1, b=1, break=1 — a tab is a single character"
    );
    assert_eq!(
        content.runs[1].text, "\t\tc",
        "two leading tabs on the last line"
    );
    assert_eq!(
        content.runs[1].character_lengths,
        vec![1, 1, 1],
        "each tab is one character"
    );
    for run in &content.runs {
        assert_eq!(
            run.character_lengths
                .iter()
                .map(|&l| l as usize)
                .sum::<usize>(),
            run.text.len(),
            "character_lengths must sum to the run's byte length"
        );
    }
}

/// Seam #5 geometry leg (AXBoundsForRange source): the REAL publish's
/// TextRun for a tab-indented visible line reports per-character positions
/// that reflect the TAB WIDTH — the char after a leading `\t` sits ~4 space
/// advances in at `tab_columns(4)`, NOT ~1. Revert: drop `set_tab_width` in
/// `shape_line` (the a11y path shapes through it too) and the position
/// collapses toward one space.
#[test]
fn accessibility_run_geometry_reflects_tab_width() {
    let area = code_area_shared(openapp_text::SharedTextModel::new(
        openapp_text::GapBuffer::from("\tab\nplain".to_string()),
    ))
    .tab_columns(4);
    let h = mount(area);

    let update = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();

    // Find the TextRun node for the tab-indented line 0.
    let tab_run = update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .find(|(_, n)| n.value().is_some_and(|v| v.starts_with('\t')))
        .expect("the tab-indented line publishes a visible TextRun with geometry");
    let positions = tab_run
        .1
        .character_positions()
        .expect("visible run carries character_positions");
    assert!(
        positions.len() >= 2,
        "at least the tab and the following glyph"
    );

    let space = space_advance();
    // positions[0] = tab start (0); positions[1] = 'a', one tab-stop in.
    assert!(
        positions[1] > 2.0 * space,
        "the glyph after a hard tab must sit past a single space — tab_columns(4) \
         puts it ~4 spaces in (got {}px, one space ≈ {space}px)",
        positions[1]
    );
    assert!(
        (positions[1] - 4.0 * space).abs() < space,
        "the glyph after the tab lands ≈4 space advances in (got {}px, expected ≈{}px)",
        positions[1],
        4.0 * space
    );
}

// ── 8. PageDown / caret nav column memory over tabs ─────────────────────

/// PageDown/PageUp nav over a TAB-INDENTED buffer: the stride lands ~one
/// viewport down, and the caret's line-local x (column memory) round-trips
/// to the same within-line byte offset when every line is identically
/// tab-indented — `caret_x` (source x) and `caret_to_line_x` (x→byte on the
/// target) both walk tab-containing text through `shape_line`. Revert that
/// REDs it: break `page_lines()` (stride) or `caret_to_line_x` (the x→byte
/// snap), or panic in tab shaping during nav.
#[test]
fn page_down_preserves_column_across_tab_indented_lines() {
    // 100 identical tab-indented lines.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        (0..100).map(|_| "\tabcdef").collect::<Vec<_>>().join("\n"),
    ));
    let area = code_area_shared(model.clone()).tab_columns(4);
    let handle = area.handle();
    let mut h = mount(area);

    h.click_at(Point::new(60.0, line_y(0))); // focus
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_caret(2); // line 0, local offset 2 → between 'a' and 'b'
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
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

    // Type a marker; it must land at the SAME within-line column (after the
    // tab and 'a') on whatever line PageDown reached.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "!".into() }.build(),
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

    let text = model.borrow().to_string();
    let marked = text
        .lines()
        .position(|l| l.contains('!'))
        .expect("marker inserted");
    assert!(
        (25..=35).contains(&marked),
        "PageDown strides ~one viewport of tab-indented lines (landed on {marked})"
    );
    assert_eq!(
        text.lines().nth(marked).unwrap(),
        "\ta!bcdef",
        "the column (after the tab, between 'a' and 'b') is preserved across the page stride"
    );

    // And PageUp strides back up to a tab-indented line 0 (the caret moved
    // past the "!" it just typed, so the exact column differs — the point is
    // the upward stride reaches the top line).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::PageUp;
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
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "?".into() }.build(),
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
    let l0 = model
        .borrow()
        .to_string()
        .lines()
        .next()
        .unwrap()
        .to_string();
    assert!(
        l0.starts_with('\t') && l0.contains('?'),
        "PageUp must stride back to the tab-indented line 0 (got {l0:?})"
    );
}

// ── 9. tabbed caret bar geometry (pixel truth) ──────────────────────────

/// The caret BAR itself paints at the tabbed x: moving the caret from before
/// a hard tab (column 0) to after it must jump the bar right by roughly the
/// tab width, not one space. Pixel-level proof that paint's caret branch and
/// the shaped tab agree. Revert: drop `set_tab_width` in `shape_line` — the
/// bar barely moves (one space) instead of ~4 spaces.
#[test]
fn caret_bar_paints_at_the_tabbed_column() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("\tabc".to_string()));
    let area = code_area_shared(model).tab_columns(4);
    let handle = area.handle();
    let mut h = mount(area);

    // Caret at line start (byte 0, before the tab): bar hugs the gutter.
    let _ = h.click_at(Point::new(60.0, line_y(0)));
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
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (24, 0), (48, 20)),
        "precondition: caret bar at the pre-tab line start"
    );
    // Establish where the bar is NOT yet: past the tab stop.
    let space = space_advance();
    let tab_stop_x = 32.0 + 4.0 * space; // text_x(≈32) + 4 columns
    let probe_lo = (tab_stop_x - 6.0) as u32;
    let probe_hi = (tab_stop_x + 8.0) as u32;
    assert!(
        !caret_in(&mut h, (probe_lo, 0), (probe_hi, 20)),
        "precondition: no caret ink at the tab-stop column yet"
    );

    // Move the caret AFTER the tab (byte 1): the bar jumps a tab-stop right.
    handle.set_caret(1);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        caret_in(&mut h, (probe_lo, 0), (probe_hi, 20)),
        "the caret bar after a hard tab must paint ~4 space advances in (x≈{tab_stop_x}), \
         not one space — proving the caret geometry shapes with the tab width"
    );
    assert!(
        !caret_in(&mut h, (24, 0), (40, 20)),
        "the bar left the line-start region"
    );
    // The editor still paints its content (sanity: not a blank frame).
    assert!(
        h.region_has_non_background_pixel(24, 0, 200, 20, editor_bg(), 8),
        "the tabbed line still paints glyph ink"
    );
}
