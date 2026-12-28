//! The shared DevTools **pane kit** (Graphite Rail + Inspector).
//!
//! The one HEADER/ROW/SECTION vocabulary of the DevTools panes, so every
//! pane's header band, row pitch, hover / selection wash, section label and
//! empty state read identically (no pane hand-paints its own header + rows
//! with drifting metrics). Every helper is a thin wrapper over
//! the confirmed [`openapp_paint::Painter`] trait
//! (`fill_rect`/`fill_rrect`/`fill_path`/`stroke_rrect`/`draw_paragraph`) plus
//! [`openapp_text::LaidOutParagraph`]; all lengths are LOGICAL px.
//!
//! It REUSES [`chrome_fallback::paint_pane_surface`](crate::inner::chrome_fallback::paint_pane_surface) +
//! [`chrome_fallback::paint_chip`](crate::inner::chrome_fallback::paint_chip) (re-exported here — never duplicated) and
//! the `devtools_palette` tokens (`RAIL`, `SURFACE_SUNKEN`,
//! `SUCCESS`, `FOCUS_RING`, `ROW_ZEBRA` among them).
//!
//! **Reactive-by-design.** The kit paints STATIC chrome (bands, rules, washes,
//! labels). Interactive controls in a header/toggle slot are REAL widgets bound
//! to `Signal`s (`switch().value(..)`, `segmented_control(..)`, `Slider::new`),
//! composed by the pane — never callbacks and never painted by the kit.
//!
//! **Metrics (SPEC "Pane kit").** header 28 · row 22 (dense 18) · kv 22 ·
//! toggle 30 · tree 20 · section 24 px; text inset x = +10; tree indent 16 px.
//! Helpers paint into the `rect` they are given; a pane lays rows out at the
//! matching pitch and hit-tests them through their current owner-bound geometry.

use std::cell::RefCell;
use std::collections::HashMap;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Paint, PathBuilder, Stroke};
use openapp_text::{FontWeight, LaidOutParagraph};
use openapp_widget::PaintCtx;

use crate::inner::devtools_palette as dp;

// Re-export the two shared chrome primitives so panes reach the whole kit via
// one path (`pane_kit::{paint_pane_surface, paint_chip}`) — NOT duplicated.
pub use crate::inner::chrome_fallback::{paint_chip, paint_pane_surface};

// ─── Kit metrics (logical px) ─────────────────────────────────────────────

/// Header band height.
pub const HEADER_HEIGHT: f32 = 28.0;
/// Comfortable row pitch (list/kv rows).
pub const ROW_HEIGHT: f32 = 22.0;
/// Dense row pitch (the console log / hop panes — matches the shipped
/// `event_log` `ROW_HEIGHT`).
pub const ROW_HEIGHT_DENSE: f32 = 18.0;
/// Key/value row pitch.
pub const KV_ROW_HEIGHT: f32 = 22.0;
/// Toggle row height (fits the `Switch` pill).
pub const TOGGLE_ROW_HEIGHT: f32 = 30.0;
/// Tree row pitch.
pub const TREE_ROW_HEIGHT: f32 = 20.0;
/// Section band height.
pub const SECTION_HEIGHT: f32 = 24.0;

/// Left text inset shared by every helper.
pub const INSET: f32 = 10.0;
/// Per-level indent for [`tree_row`].
pub const TREE_INDENT: f32 = 16.0;

/// Title font size (SemiBold).
const TITLE_SIZE: f32 = 13.0;
/// Body / value / row text size.
const BODY_SIZE: f32 = 13.0;
/// Key / subtitle / section-label size.
const LABEL_SIZE: f32 = 11.0;
/// kv key size.
const KEY_SIZE: f32 = 12.0;
/// Fixed key-column x (right edge of the kv key column).
const KV_VALUE_X: f32 = 130.0;
/// Selected-row accent bar width.
const ACCENT_BAR_W: f32 = 2.0;
/// Focus ring stroke width.
const FOCUS_RING_W: f32 = 2.0;

/// The clear gap (logical px) the kit leaves at the RIGHT edge of
/// every row/kv/tree content rect. Elision fits the drawn glyphs inside
/// `rect.width - INSET - ROW_RIGHT_PAD`, so an over-long string is truncated
/// with an ellipsis and its last glyph never reaches the pane edge. A pane
/// never has to remember to elide — the
/// kit does it centrally.
pub const ROW_RIGHT_PAD: f32 = 8.0;

/// The gap (logical px) the header collision rule keeps between the
/// (possibly-elided) title and the reserved right-hand actions zone, so the
/// title's last glyph never abuts a chip.
const HEADER_ACTION_GAP: f32 = 8.0;

/// Measure the laid-out width (logical px) of `text` rendered at `size`.
/// The width is font-metrics-derived (the same `LaidOutParagraph` the kit draws
/// with), so the measured value and the painted glyph extent agree.
pub(crate) fn measured_width(text: &str, size: f32, weight: Option<FontWeight>) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let para = match weight {
        Some(w) => LaidOutParagraph::from_simple_string_weighted(
            text,
            size,
            dp::TEXT_PRIMARY,
            w,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        ),
        None => LaidOutParagraph::from_simple_string(
            text,
            size,
            dp::TEXT_PRIMARY,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        ),
    };
    // `caret_rect(end).origin.x` is PARAGRAPH-LOCAL — the x the caret sits at
    // after the last glyph, i.e. the laid-out text width (the `header`
    // subtitle-placement idiom).
    openapp_paint::Paragraph::intrinsic_size(&para)
        .width
        .max(0.0)
}

/// Elide `text` (rendered at `size` px, optional `weight`) so
/// its laid-out width fits within `avail` logical px, appending an ellipsis when
/// (and only when) it is truncated.
///
/// * If `text` already fits `avail` it is returned unchanged (no ellipsis).
/// * Otherwise the longest grapheme prefix whose width — with the ellipsis
///   appended — still fits `avail` is returned, ending in `…`. If the ellipsis itself does not fit, the result is empty; `avail <= 0` yields the
///   empty string. TOTAL: every input returns, no panic.
///
/// This is the ONE place the kit turns "text wider than its rect" into a bounded
/// draw; `row` / `kv_row` / `tree_row` call it so no pane can forget.
/// Width is measured, not char-counted,
/// so the last glyph lands `≥ ROW_RIGHT_PAD` px inside the pane edge regardless
/// of the string's glyph mix.
pub fn elide_to_width(text: &str, size: f32, avail: f32) -> String {
    elide_to_width_weighted(text, size, None, avail)
}

/// Texts kept elided at once; past it the memo restarts rather than grow.
const ELIDED_LIMIT: usize = 1_024;

/// What [`elide_to_width`] answered, by size, weight and room, then by text. A
/// text too long for its row is measured again for every character it loses,
/// and a pane shows the same rows on every frame.
#[derive(Default)]
struct Elided {
    /// The installed fonts the widths were measured with.
    fonts: u64,
    /// Texts kept, over every look.
    texts: usize,
    by_look: HashMap<(u32, Option<FontWeight>, u32), HashMap<String, String>>,
}

thread_local! {
    static ELIDED: RefCell<Elided> = RefCell::default();
}

/// [`elide_to_width`] with an explicit `weight` (SemiBold titles measure a hair
/// wider than the Regular body, so the header collision rule measures with the
/// weight it draws).
#[cfg_attr(debug_assertions, inline(never))]
fn elide_to_width_weighted(
    text: &str,
    size: f32,
    weight: Option<FontWeight>,
    avail: f32,
) -> String {
    let key = (size.to_bits(), weight, avail.to_bits());
    let fonts = openapp_text::font_install_generation();
    ELIDED.with_borrow_mut(|kept| {
        if kept.fonts != fonts || kept.texts >= ELIDED_LIMIT {
            *kept = Elided {
                fonts,
                ..Elided::default()
            };
        }
        let kept_at_key = kept.by_look.entry(key).or_default();
        if let Some(shown) = kept_at_key.get(text) {
            return shown.clone();
        }
        let mut style = openapp_text::TextStyle::plain(size, dp::TEXT_PRIMARY);
        if let Some(weight) = weight {
            style.weight = weight;
        }
        let shown = openapp_text::TextLayoutEngine::new().elide_to_width(
            text,
            &style,
            avail,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        kept_at_key.insert(text.to_owned(), shown.clone());
        kept.texts += 1;
        shown
    })
}

/// The absolute x the header title's last glyph reaches once the
/// collision rule has elided it to fit left of an `actions_width`-wide right
/// zone in `rect`. The witness asserts this is `≤ rect.max_x - actions_width`
/// (title and actions never intersect).
pub fn header_title_extent<S>(rect: Rect<S>, title: &str, actions_width: f32) -> f32 {
    let avail = header_title_avail(rect, actions_width);
    let shown = elide_to_width_weighted(title, TITLE_SIZE, Some(FontWeight::SemiBold), avail);
    rect.origin.x + INSET + measured_width(&shown, TITLE_SIZE, Some(FontWeight::SemiBold))
}

/// Per-row visual state passed to [`row`]. `Default` = a plain even row (no
/// wash, no selection, comfortable pitch).
#[derive(Debug, Clone, Copy, Default)]
pub struct RowState {
    /// Pointer is over the row → paint the [`dp::SURFACE_HOVER`] wash.
    pub hover: bool,
    /// Row is selected → [`dp::ACCENT_MUTED`] wash + a 2px [`dp::ACCENT`] left
    /// bar (state is never color-only: bar + wash + text-lift).
    pub selected: bool,
    /// Odd row in a zebra table → the [`dp::ROW_ZEBRA`] wash (off by default;
    /// on for the Frame / AX tables).
    pub zebra_odd: bool,
    /// Dense pitch (18px) rather than comfortable (22px) — selects the nominal
    /// height the text is vertically centred within.
    pub dense: bool,
}

/// Vertically-centre a `text_height`-tall text block in a `row_height`-tall
/// row, returning the block's TOP y offset from the row top.
fn vcenter(row_height: f32, text_height: f32) -> f32 {
    ((row_height - text_height) * 0.5).max(0.0)
}

/// Paint a pane HEADER band into `rect`: a 28px [`dp::SURFACE_ELEVATED`] fill,
/// a 13px SemiBold [`dp::TEXT_PRIMARY`] `title` at x = +10 / y = +6, an
/// optional 11px [`dp::TEXT_SECONDARY`] `subtitle` 8px after the title, and a
/// 1px [`dp::HAIRLINE_STRONG`] bottom rule. Interactive header actions
/// (segmented-control switches, chips) are REAL widgets the pane composes over
/// this band — the kit paints only the static chrome.
pub fn header(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, title: &str, subtitle: Option<&str>) {
    header_with_actions(ctx, rect, title, subtitle, 0.0);
}

/// The logical px available for the header title before it must elide: the band
/// width minus the left inset, the reserved `actions_width`, and a right gap
/// (the collision gap when actions are present, else the pane's own right pad).
fn header_title_avail<S>(rect: Rect<S>, actions_width: f32) -> f32 {
    let right_pad = if actions_width > 0.0 {
        HEADER_ACTION_GAP
    } else {
        ROW_RIGHT_PAD
    };
    (rect.size.width - INSET - actions_width.max(0.0) - right_pad).max(0.0)
}

/// A [`header`] variant that reserves `actions_width` logical px on
/// the RIGHT of the band for the pane's own action controls (chips /
/// segmented-control switches the pane composes over the band) and ELIDES the
/// `title` so its glyphs stop `HEADER_ACTION_GAP` px short of that zone.
///
/// This is the ONE collision mechanism for every pane (so chips never paint
/// over the title): the kit — not each pane — measures the title, lays
/// the actions from the right edge, and shortens the title when they would
/// overlap. Panes with a header action pass their action-strip width here; a
/// title that fits is drawn in full. `actions_width == 0.0` is exactly
/// [`header`] (title elided only to the pane's own right pad).
pub fn header_with_actions(
    ctx: &mut PaintCtx<'_>,
    rect: Rect<Committed>,
    title: &str,
    subtitle: Option<&str>,
    actions_width: f32,
) {
    ctx.painter
        .fill_rect(rect, &Paint::Solid(dp::SURFACE_ELEVATED));

    // V1 collision rule: elide the title to the room left of the actions zone.
    let avail = header_title_avail(rect, actions_width);
    let shown = elide_to_width_weighted(title, TITLE_SIZE, Some(FontWeight::SemiBold), avail);
    let title_para = LaidOutParagraph::from_simple_string_weighted(
        &shown,
        TITLE_SIZE,
        dp::TEXT_PRIMARY,
        FontWeight::SemiBold,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &title_para,
        Point::new(rect.origin.x + INSET, rect.origin.y + 6.0),
    );

    if let Some(sub) = subtitle {
        // Place the subtitle after the (elided) title's laid-out width, and
        // elide it to whatever room remains before the actions zone so it, too,
        // never laps a chip.
        let title_w = openapp_paint::Paragraph::intrinsic_size(&title_para)
            .width
            .max(0.0);
        let sub_x = rect.origin.x + INSET + title_w + 8.0;
        let sub_avail = ((rect.origin.x + rect.size.width)
            - if actions_width > 0.0 {
                actions_width + HEADER_ACTION_GAP
            } else {
                ROW_RIGHT_PAD
            }
            - sub_x)
            .max(0.0);
        if sub_avail > 0.0 {
            let sub_shown = elide_to_width(sub, LABEL_SIZE, sub_avail);
            let sub_para = LaidOutParagraph::from_simple_string(
                &sub_shown,
                LABEL_SIZE,
                dp::TEXT_SECONDARY,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&sub_para, Point::new(sub_x, rect.origin.y + 8.0));
        }
    }

    // 1px bottom hairline rule.
    ctx.painter.fill_rect(
        Rect {
            origin: Point::new(rect.origin.x, rect.origin.y + rect.size.height - 1.0),
            size: Size {
                width: rect.size.width,
                height: 1.0,
            },
        },
        &Paint::Solid(dp::HAIRLINE_STRONG),
    );
}

/// Paint a list ROW of `text` into `rect` with the given [`RowState`]. Paint
/// order (bottom→top): the zebra wash, the hover wash, the selected wash + a
/// 2px [`dp::ACCENT`] left bar, then the 13px [`dp::TEXT_PRIMARY`] text at
/// x = +10 vertically centred.
pub fn row(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, text: &str, state: RowState) {
    if state.zebra_odd {
        ctx.painter.fill_rect(rect, &Paint::Solid(dp::ROW_ZEBRA));
    }
    if state.hover {
        ctx.painter
            .fill_rect(rect, &Paint::Solid(dp::SURFACE_HOVER));
    }
    if state.selected {
        ctx.painter.fill_rect(rect, &Paint::Solid(dp::ACCENT_MUTED));
        ctx.painter.fill_rect(
            Rect {
                origin: rect.origin,
                size: Size {
                    width: ACCENT_BAR_W,
                    height: rect.size.height,
                },
            },
            &Paint::Solid(dp::ACCENT),
        );
    }

    let nominal = if state.dense {
        ROW_HEIGHT_DENSE
    } else {
        ROW_HEIGHT
    };
    // V2 — elide to the content rect so an over-long row never runs off the card.
    let avail = (rect.size.width - INSET - ROW_RIGHT_PAD).max(0.0);
    let shown = elide_to_width(text, BODY_SIZE, avail);
    let para = LaidOutParagraph::from_simple_string(
        &shown,
        BODY_SIZE,
        dp::TEXT_PRIMARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &para,
        Point::new(
            rect.origin.x + INSET,
            rect.origin.y + vcenter(nominal.min(rect.size.height.max(nominal)), para.height()),
        ),
    );
}

/// Paint a KEY / VALUE row: a 12px [`dp::TEXT_SECONDARY`] `key` at x = +10 and
/// a 13px [`dp::TEXT_PRIMARY`] `value` at the fixed key-column x = +130. The
/// Frame-detail + AX-node inspector workhorse.
pub fn kv_row(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, key: &str, value: &str) {
    // V2 — elide the key to its column (up to the value column x) and the value
    // to the rest of the content rect, so neither runs into the other or the card.
    let key_avail = (KV_VALUE_X - INSET - 6.0).max(0.0);
    let key_shown = elide_to_width(key, KEY_SIZE, key_avail);
    let key_para = LaidOutParagraph::from_simple_string(
        &key_shown,
        KEY_SIZE,
        dp::TEXT_SECONDARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    let ky = rect.origin.y
        + vcenter(
            KV_ROW_HEIGHT.min(rect.size.height.max(KV_ROW_HEIGHT)),
            key_para.height(),
        );
    ctx.painter
        .draw_paragraph(&key_para, Point::new(rect.origin.x + INSET, ky));
    let val_avail = (rect.size.width - KV_VALUE_X - ROW_RIGHT_PAD).max(0.0);
    let val_shown = elide_to_width(value, BODY_SIZE, val_avail);
    let val_para = LaidOutParagraph::from_simple_string(
        &val_shown,
        BODY_SIZE,
        dp::TEXT_PRIMARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &val_para,
        Point::new(
            rect.origin.x + KV_VALUE_X,
            rect.origin.y
                + vcenter(
                    KV_ROW_HEIGHT.min(rect.size.height.max(KV_ROW_HEIGHT)),
                    val_para.height(),
                ),
        ),
    );
}

/// Paint a TOGGLE row's static chrome: a 13px [`dp::TEXT_PRIMARY`] `label` at
/// x = +10 vertically centred in the 30px row. The reactive control (a
/// `Switch`/`segmented_control`/`Slider` bound to a `Signal`) is a real widget
/// the pane right-aligns over this row (kit paints only the label).
pub fn toggle_row(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, label: &str) {
    let para = LaidOutParagraph::from_simple_string(
        label,
        BODY_SIZE,
        dp::TEXT_PRIMARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &para,
        Point::new(
            rect.origin.x + INSET,
            rect.origin.y
                + vcenter(
                    TOGGLE_ROW_HEIGHT.min(rect.size.height.max(TOGGLE_ROW_HEIGHT)),
                    para.height(),
                ),
        ),
    );
}

/// The DISCLOSURE zone of a [`tree_row`] painted into `rect` at `level`: the
/// band (full row height) around the chevron, from 4px before its apex to the
/// label's start. A tree pane hit-tests its expand / collapse click here, so
/// the click target is the chevron the row paints.
pub fn tree_disclosure_rect<S>(rect: Rect<S>, level: u16) -> Rect<S> {
    let apex_x = rect.origin.x + INSET + f32::from(level) * TREE_INDENT;
    Rect::<S> {
        origin: Point::<S>::new(apex_x - 4.0, rect.origin.y),
        size: Size {
            width: 4.0 + 14.0,
            height: rect.size.height,
        },
    }
}

/// Paint a TREE row at `level` indentation: for a node with children
/// (`disclosure` = `Some(expanded)`) an 8px filled disclosure chevron
/// (pointing right when collapsed, down when expanded) whose apex sits at
/// x = +10 + `level`·16; a leaf (`None`) paints no chevron, its label at the
/// same place a parent's sits. The 13px `label` starts 14px after the apex. A
/// `selected` row gets the [`dp::ACCENT_MUTED`] wash; a `keyboard_focused` row
/// gets a 2px [`dp::FOCUS_RING`] stroke (focus ≠ selection). `trailing`, when
/// present, is drawn 11px [`dp::TEXT_SECONDARY`] right-aligned (a badge / bounds
/// summary).
// D-07 — was `expanded: bool`: every row painted a chevron, a leaf button
// included.
#[allow(clippy::too_many_arguments)]
pub fn tree_row(
    ctx: &mut PaintCtx<'_>,
    rect: Rect<Committed>,
    level: u16,
    disclosure: Option<bool>,
    label: &str,
    trailing: Option<&str>,
    selected: bool,
    keyboard_focused: bool,
) {
    if selected {
        ctx.painter.fill_rect(rect, &Paint::Solid(dp::ACCENT_MUTED));
    }

    let indent = INSET + f32::from(level) * TREE_INDENT;
    let cy = rect.origin.y + rect.size.height * 0.5;
    let apex_x = rect.origin.x + indent;
    // 8px filled triangle. Collapsed → points right (apex on the right);
    // expanded → points down (apex at the bottom). The INVARIANT the witness
    // pins is the apex x = rect.x + inset + level·16 (the indent), not the
    // glyph shape.
    let s = 8.0;
    if let Some(expanded) = disclosure {
        let path = if expanded {
            PathBuilder::new()
                .move_to(Point::new(apex_x, cy - s * 0.25))
                .line_to(Point::new(apex_x + s, cy - s * 0.25))
                .line_to(Point::new(apex_x + s * 0.5, cy + s * 0.5))
                .close()
                .build()
        } else {
            PathBuilder::new()
                .move_to(Point::new(apex_x, cy - s * 0.5))
                .line_to(Point::new(apex_x, cy + s * 0.5))
                .line_to(Point::new(apex_x + s * 0.75, cy))
                .close()
                .build()
        };
        ctx.painter
            .fill_path(&path, &Paint::Solid(dp::TEXT_SECONDARY));
    }

    // V2 — elide the label to the room between the chevron and the trailing
    // badge (or the card right pad), so a deep-path label never runs off the row.
    let label_x = apex_x + 14.0;
    let trailing_w = trailing
        .map(|tr| measured_width(tr, LABEL_SIZE, None) + 8.0)
        .unwrap_or(0.0);
    let label_avail = ((rect.origin.x + rect.size.width) - INSET - trailing_w - label_x).max(0.0);
    let label_shown = elide_to_width(label, BODY_SIZE, label_avail);
    let label_para = LaidOutParagraph::from_simple_string(
        &label_shown,
        BODY_SIZE,
        dp::TEXT_PRIMARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &label_para,
        Point::new(
            label_x,
            rect.origin.y
                + vcenter(
                    TREE_ROW_HEIGHT.min(rect.size.height.max(TREE_ROW_HEIGHT)),
                    label_para.height(),
                ),
        ),
    );

    if let Some(tr) = trailing {
        let tr_para = LaidOutParagraph::from_simple_string(
            tr,
            LABEL_SIZE,
            dp::TEXT_SECONDARY,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        let tr_w = openapp_paint::Paragraph::intrinsic_size(&tr_para).width;
        ctx.painter.draw_paragraph(
            &tr_para,
            Point::new(
                rect.origin.x + rect.size.width - INSET - tr_w,
                rect.origin.y
                    + vcenter(
                        TREE_ROW_HEIGHT.min(rect.size.height.max(TREE_ROW_HEIGHT)),
                        tr_para.height(),
                    ),
            ),
        );
    }

    if keyboard_focused {
        ctx.painter.stroke_rrect(
            rect,
            4.0,
            &Paint::Solid(dp::FOCUS_RING),
            &Stroke::default().with_width(FOCUS_RING_W),
        );
    }
}

/// Paint a SECTION divider band into `rect`: a 1px [`dp::HAIRLINE`] top rule
/// and an 11px UPPERCASE [`dp::TEXT_SECONDARY`] (NOT tertiary — keeps AA)
/// `label` at x = +10.
pub fn section(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, label: &str) {
    ctx.painter.fill_rect(
        Rect {
            origin: rect.origin,
            size: Size {
                width: rect.size.width,
                height: 1.0,
            },
        },
        &Paint::Solid(dp::HAIRLINE),
    );
    let upper = label.to_uppercase();
    let para = LaidOutParagraph::from_simple_string(
        &upper,
        LABEL_SIZE,
        dp::TEXT_SECONDARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &para,
        Point::new(
            rect.origin.x + INSET,
            rect.origin.y
                + vcenter(
                    SECTION_HEIGHT.min(rect.size.height.max(SECTION_HEIGHT)),
                    para.height(),
                ),
        ),
    );
}

/// Paint a centred EMPTY-STATE into `rect`: a 13px [`dp::TEXT_SECONDARY`]
/// `headline` horizontally centred, and an 11px [`dp::TEXT_TERTIARY`] `hint`
/// 4px below it, also centred. Panes call this instead of leaving a blank surface.
pub fn empty_state(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, headline: &str, hint: &str) {
    let cx = rect.origin.x + rect.size.width * 0.5;
    let head_para = LaidOutParagraph::from_simple_string(
        headline,
        BODY_SIZE,
        dp::TEXT_SECONDARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    let head_w = openapp_paint::Paragraph::intrinsic_size(&head_para).width;
    let head_h = head_para.height();
    let hint_para = LaidOutParagraph::from_simple_string(
        hint,
        LABEL_SIZE,
        dp::TEXT_TERTIARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    let hint_w = openapp_paint::Paragraph::intrinsic_size(&hint_para).width;

    // Stack the two lines vertically centred as a block.
    let block_h = head_h + 4.0 + hint_para.height();
    let top = rect.origin.y + vcenter(rect.size.height, block_h);
    ctx.painter
        .draw_paragraph(&head_para, Point::new(cx - head_w * 0.5, top));
    ctx.painter.draw_paragraph(
        &hint_para,
        Point::new(cx - hint_w * 0.5, top + head_h + 4.0),
    );
}

/// Center a chrome chip label using the inspector's fixed text direction.
pub(crate) fn chip_label(
    ctx: &mut PaintCtx<'_>,
    rect: Rect<Committed>,
    label: &str,
    color: openapp_paint::Color,
) {
    let para = LaidOutParagraph::from_simple_string(
        label,
        11.0,
        color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    let width = openapp_paint::Paragraph::intrinsic_size(&para).width;
    ctx.painter.draw_paragraph(
        &para,
        Point::new(
            rect.origin.x + (rect.size.width - width).max(0.0) * 0.5,
            rect.origin.y + (rect.size.height - para.height()).max(0.0) * 0.5,
        ),
    );
}

#[cfg(test)]
#[path = "../../tests/behav/lower_crates_l29_elision.rs"]
mod lower_crates_tests;
