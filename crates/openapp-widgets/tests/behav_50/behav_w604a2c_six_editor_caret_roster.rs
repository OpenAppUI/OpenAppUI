//! **w6-04a2c — the caret campaign over all six editors, from one roster.**
//!
//! TextField, TextArea, RichTextField, RichTextArea, CodeArea and
//! RichDocArea — each the window's only editor, mounted, focused, holding
//! text — answer the caret campaign's four witnesses through the runtime's
//! production doors:
//!
//! 1. **The blink sliver:** a blink step through the live paint gate
//!    (`advance_live`) paints a frame, its damage holds a thin sliver inside
//!    the editor, and the editor's pixels change.
//! 2. **IME anchor == painted caret:** the rect the runtime hands the input
//!    method (`focused_caret_window_rect`) is the bar the editor painted —
//!    the diff of the frame with the caret's blink `visible` on vs off.
//! 3. **w3-36 — the blink under a popup:** with a non-modal (`Accessory`)
//!    popup open over the window, the focused editor keeps blinking (leg 1
//!    again).
//! 4. **w3-33 — the focus rect:** the node the accessibility tree reports
//!    focused is the editor's own node, and its bounds are the editor's box.
//! 5. **One edit document:** the testkit probe's caret rect
//!    (`EditorProbe::caret_local_rect`, read on the MOUNTED editor) placed at
//!    the editor's origin is the rect the runtime's caret view answers the
//!    input method — the probe and the mount read the editor's ONE
//!    `edit_document()`.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::space::{Local, Rect as LocalRect};
use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::{Frame, HeadlessHarness};
use openapp_platform::WindowId;
use openapp_text::{
    DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, PopupFocus, Widget, WidgetApp};
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text, text_area, text_field,
    Accessible as _, CodeArea, RichDocArea, RichTextArea, RichTextField, TextArea, TextField,
};
use openapp_widgets_testkit::{on_main, EditorProbeExt as _};

const WIN: Size = Size {
    width: 360.0,
    height: 120.0,
};
const BLINK: Duration = Duration::from_millis(600);
const TEXT: &str = "   typo";
const EDITORS: [&str; 6] = [
    "TextField",
    "TextArea",
    "RichTextField",
    "RichTextArea",
    "CodeArea",
    "RichDocArea",
];

fn editor(kind: usize) -> Box<dyn Widget> {
    match kind {
        0 => Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(TEXT)))
                .accessibility_label("Editor")
                .build(),
        ),
        1 => Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(TEXT)))
                .accessibility_label("Editor")
                .build(),
        ),
        2 => Box::new(
            rich_text_field(StyledString::with_text(TEXT, RichStyle::plain()))
                .accessibility_label("Editor")
                .build(),
        ),
        3 => Box::new(
            rich_text_area(StyledString::with_text(TEXT, RichStyle::plain()))
                .accessibility_label("Editor")
                .build(),
        ),
        4 => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            TEXT,
        )))),
        _ => {
            let mut m = RichDocModel::new();
            m.insert_text(DocCaret::start(), TEXT);
            Box::new(rich_doc_area_shared(SharedRichDocModel::new(m)))
        }
    }
}

/// The editor `kind` mounted alone and focused: the harness and its id.
fn focused(kind: usize) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    openapp_text::install_default_text_model_registry_factory();
    let mut h = {
        let __w606_mount_app = WidgetApp::new(move || WidgetApp::root(editor(kind)));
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
    let id = *h
        .tab_order()
        .first()
        .unwrap_or_else(|| panic!("{}: nothing focusable", EDITORS[kind]));
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(id));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, id)
}

/// Leg 5: the probe's caret rect on the MOUNTED editor `kind` (widget-local).
fn probe_caret_local_rect(
    h: &HeadlessHarness<WidgetApp>,
    kind: usize,
    id: WidgetId,
) -> Option<LocalRect<Local>> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = rt.arena();
    let editor = arena
        .get(id)
        .unwrap_or_else(|| panic!("{}: not mounted", EDITORS[kind]));
    let any = editor as &dyn std::any::Any;
    let rect = match kind {
        0 => any
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .map(|e| e.probe().caret_local_rect()),
        1 => any
            .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
            .map(|e| e.probe().caret_local_rect()),
        2 => any
            .downcast_ref::<RichTextField<StyledString>>()
            .map(|e| e.probe().caret_local_rect()),
        3 => any
            .downcast_ref::<RichTextArea<StyledString>>()
            .map(|e| e.probe().caret_local_rect()),
        4 => any
            .downcast_ref::<CodeArea<EditHistory<openapp_text::GapBuffer>>>()
            .map(|e| e.probe().caret_local_rect()),
        _ => any
            .downcast_ref::<RichDocArea>()
            .map(|e| e.probe().caret_local_rect()),
    };
    rect.unwrap_or_else(|| {
        panic!(
            "{}: the mounted node is a `{}`",
            EDITORS[kind],
            editor.type_name()
        )
    })
}

/// The window's pixels inside `r`.
fn region(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> Vec<u8> {
    let f = h.snapshot();
    let mut out = Vec::new();
    for y in
        (r.origin.y.max(0.0) as u32)..((r.origin.y + r.size.height).min(f.height() as f32) as u32)
    {
        for x in
            (r.origin.x.max(0.0) as u32)..((r.origin.x + r.size.width).min(f.width() as f32) as u32)
        {
            out.extend_from_slice(&f.pixel(x, y));
        }
    }
    out
}

/// Legs 1 / 3: two blink steps through the live gate, each a painted frame
/// whose damage holds a thin sliver inside the editor and whose pixels move.
fn blink_findings(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId, leg: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(field) = h.widget_bounds(id) else {
        return vec![format!("{leg}: the editor is not laid out")];
    };
    let _ = h.advance_live(BLINK);
    for step in 0..2 {
        let before = region(h, field);
        let frame = h.advance_live(BLINK);
        if !frame.painted {
            out.push(format!(
                "{leg}, blink {step}: the live gate painted no frame (wake {:?})",
                frame.wake
            ));
            continue;
        }
        let damage = h.last_damage_rects();
        let sliver = damage.iter().any(|d| {
            d.size.width <= 6.0
                && d.origin.x >= field.origin.x - 0.5
                && d.origin.x + d.size.width <= field.origin.x + field.size.width + 0.5
                && d.origin.y + d.size.height > field.origin.y
                && d.origin.y < field.origin.y + field.size.height
        });
        if !sliver {
            out.push(format!("{leg}, blink {step}: no caret sliver inside the editor {field:?} in the damage {damage:?}"));
        }
        if region(h, field) == before {
            out.push(format!(
                "{leg}, blink {step}: the editor's pixels did not change — a frozen caret"
            ));
        }
    }
    out
}

/// The painted caret bar: the bbox (window, logical) of the diff of the
/// frame with the caret's blink `visible` on vs off.
fn painted_caret(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Option<Rect> {
    let visible = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arena()
        .caret_view_for(id, |v| v.visible_writer_for_test())?;
    let frame = |h: &mut HeadlessHarness<WidgetApp>, on: bool| -> Frame {
        visible(on);
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .mark_window_paint_dirty_for_test();
        h.faults().force_full_clear_next();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.snapshot()
    };
    let on = frame(h, true);
    let off = frame(h, false);
    visible(true);
    on.diff(&off).bbox_logical()
}

#[test]
fn the_caret_campaign_holds_over_the_six_editors() {
    on_main(|| {
        let mut findings = Vec::new();
        for (kind, name) in EDITORS.iter().enumerate() {
            // Leg 1 — the blink sliver.
            let (mut h, id) = focused(kind);
            findings.extend(blink_findings(
                &mut h,
                id,
                &format!("{name} [blink sliver]"),
            ));

            // Leg 2 — the IME anchor is the painted caret.
            let anchor = h
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .focused_caret_window_rect_for_test();
            match (anchor, painted_caret(&mut h, id)) {
                (Some(a), Some(p)) => {
                    let x_ok = (a.origin.x - p.origin.x).abs() <= 1.0;
                    let y_ok = a.origin.y < p.origin.y + p.size.height
                        && p.origin.y < a.origin.y + a.size.height;
                    let w_ok = (a.size.width - p.size.width).abs() <= 1.0;
                    if !(x_ok && y_ok && w_ok) {
                        findings.push(format!(
                            "{name} [IME anchor]: the anchor {a:?} is not the painted caret {p:?}"
                        ));
                    }
                }
                (a, p) => findings.push(format!(
                    "{name} [IME anchor]: anchor {a:?}, painted caret {p:?} — both must exist"
                )),
            }

            // Leg 5 — the probe reads the mounted view's document.
            match (anchor, probe_caret_local_rect(&h, kind, id), h.widget_bounds(id)) {
                (Some(a), Some(p), Some(b)) => {
                    let (x, y) = (b.origin.x + p.origin.x, b.origin.y + p.origin.y);
                    if (a.origin.x - x).abs() > 0.5 || (a.origin.y - y).abs() > 0.5 || (a.size.height - p.size.height).abs() > 0.5 {
                        findings.push(format!(
                            "{name} [one document]: the probe's caret rect {p:?} at the editor's origin {:?} is not the caret view's anchor {a:?}",
                            b.origin
                        ));
                    }
                }
                (a, p, b) => findings.push(format!("{name} [one document]: anchor {a:?}, probe rect {p:?}, editor box {b:?} — all must exist")),
            }

            // Leg 4 — w3-33: the focused AX node is the editor's, with its box.
            let ax_focus = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .publish_full_ax_tree()
                .into_accesskit()
                .focus;
            if ax_focus != accesskit::NodeId(id.raw().get()) {
                findings.push(format!(
                    "{name} [focus rect]: the AX focus is {ax_focus:?}, not the editor's node"
                ));
            } else {
                let hit = h
                    .ax_hits()
                    .into_iter()
                    .find(|hit| hit.widget_id() == Some(id));
                let same = match (hit.as_ref().and_then(|hit| hit.bounds), h.widget_bounds(id)) {
                    (Some(a), Some(b)) => {
                        (a.origin.x - b.origin.x).abs()
                            + (a.origin.y - b.origin.y).abs()
                            + (a.size.width - b.size.width).abs()
                            + (a.size.height - b.size.height).abs()
                            <= 1.0
                    }
                    _ => false,
                };
                if !same {
                    findings.push(format!(
                        "{name} [focus rect]: the focused node's bounds {:?} are not the editor's box {:?}",
                        hit.and_then(|hit| hit.bounds),
                        h.widget_bounds(id)
                    ));
                }
            }

            // Leg 3 — w3-36: the blink under a non-modal popup.
            let (mut h, id) = focused(kind);
            let popup = Popup::new(text("a non-modal popup"))
                .anchor(PopupAnchor::window_center())
                .focus_role(PopupFocus::Accessory);
            let _ = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .push_popup(popup, OverlayOrigin::Window);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if h.focused_widget() != Some(id) {
                findings.push(format!("{name} [popup blink]: the popup took the focus"));
            }
            findings.extend(blink_findings(&mut h, id, &format!("{name} [popup blink]")));
        }
        assert!(
            findings.is_empty(),
            "w6-04a2c — the caret campaign over the six editors:\n  {}",
            findings.join("\n  ")
        );
    });
}
