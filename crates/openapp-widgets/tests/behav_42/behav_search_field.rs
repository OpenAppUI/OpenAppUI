//! Launch-widgets heat, lane A — the search field (`search_field`), driven
//! through the production frame: keys, clicks and accessibility gestures in,
//! the app's query `Signal`, the published AX tree and the pixels out.
//!
//! - typing writes the query live; an app write shows in the field;
//! - `.debounce(d)` coalesces a burst of keystrokes into ONE write after `d`;
//! - Escape clears a non-empty query (focus stays), then releases focus;
//! - the clear button (a click, or its own AX press) clears and refocuses;
//! - the clear button is absent while the query is empty (paint + AX);
//! - right-to-left mirrors the magnifier (leading = right) and the clear
//!   button (trailing = left);
//! - Enter fires `submitted` with the query;
//! - AX: one `SearchField` node whose value is the query, the catalog
//!   placeholder as its hint, and the focus reported on it.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{AxGesture, AxHit, AxTarget, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::{column, search_field, text_field_bound, SearchField};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 120.0,
};
/// The field's width (a fixed box, so the strips below are well inside it).
const FIELD_W: f32 = 300.0;
/// The end strips the magnifier / clear button live in, inset past the border.
const STRIP: f32 = 22.0;
const INSET: f32 = 4.0;

struct Bench {
    h: HeadlessHarness<WidgetApp>,
}

/// A window holding `field` (at `FIELD_W`) above a second text field, in
/// `direction`, ticked three frames.
fn bench(field: SearchField, direction: LayoutDirection) -> Bench {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let other = text_field_bound(Signal::new(String::new())).build();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column()
                .gap(8.0)
                .child(field.width(openapp_widget::Dimension::Px(FIELD_W)))
                .child(other),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    for _ in 0..3 {
        let _ = h.tick();
    }
    Bench { h }
}

impl Bench {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let _ = self.h.tick();
        }
    }

    /// The search field's arena id.
    fn field(&self) -> WidgetId {
        *self
            .h
            .find(Query::of::<SearchField>())
            .first()
            .map(|m| &m.owner)
            .expect("a SearchField is mounted")
    }

    /// The search field's published node.
    fn node(&self) -> AxHit {
        let id = self.field();
        self.h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.widget_id() == Some(id))
            .expect("the search field publishes a node")
    }

    /// The clear button's published item, if any.
    fn clear_item(&self) -> Option<AxHit> {
        let id = self.field();
        self.h
            .ax_hits()
            .into_iter()
            .find(|hit| matches!(hit.target, AxTarget::Item { owner, .. } if owner == id))
    }

    /// Whether AT is told the search field has focus (keyboard focus sits on
    /// its suppressed text part; the node AT sees is the field's).
    fn ax_focus_on_field(&mut self) -> bool {
        let id = self.field();
        let rt = self
            .h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        rt.publish_full_ax_tree().into_accesskit().focus == accesskit::NodeId(id.raw().get())
    }

    /// Whether every pixel of the horizontal strip `[x0, x0 + STRIP)` across
    /// the field's middle third is the same colour (within `tol`) — no glyph.
    fn strip_is_blank(&mut self, x0: f32) -> bool {
        let b = self
            .h
            .widget_bounds(self.field())
            .expect("the field is laid out");
        let (y0, y1) = (
            b.origin.y + b.size.height / 3.0,
            b.origin.y + b.size.height * 2.0 / 3.0,
        );
        let first = self.h.pixel_at_logical(x0 + 0.5, y0 + 0.5);
        let mut y = y0 + 0.5;
        while y < y1 {
            let mut x = x0 + 0.5;
            while x < x0 + STRIP {
                let p = self.h.pixel_at_logical(x, y);
                if p.iter().zip(first.iter()).any(|(a, b)| a.abs_diff(*b) > 24) {
                    return false;
                }
                x += 1.0;
            }
            y += 1.0;
        }
        true
    }

    /// The field's left / right end strips' origins.
    fn ends(&self) -> (f32, f32) {
        let b = self
            .h
            .widget_bounds(self.field())
            .expect("the field is laid out");
        (
            b.origin.x + INSET,
            b.origin.x + b.size.width - INSET - STRIP,
        )
    }
}

#[test]
fn search_field_typing_writes_the_query_and_an_app_write_shows() {
    on_main(|| {
        let query = Signal::new(String::new());
        let mut b = bench(search_field(query.clone()), LayoutDirection::Ltr);
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        assert!(b.ax_focus_on_field(), "Tab lands on the search field");
        b.h.type_str("rust");
        b.frames(1);
        assert_eq!(query.get(), "rust", "typing writes the query live");
        query.set("swift".to_string());
        b.frames(2);
        assert_eq!(
            b.node().node.value.as_deref(),
            Some("swift"),
            "an app write shows in the field (its AX value)"
        );
    });
}

#[test]
fn search_field_debounce_coalesces_a_burst_into_one_write() {
    on_main(|| {
        let query = Signal::new(String::new());
        let writes = Rc::new(Cell::new(0_u32));
        let seen = Rc::clone(&writes);
        let watched = query.clone();
        let _watch = openapp_signals::guarded_root_effect(move || {
            let _ = watched.get();
            seen.set(seen.get() + 1);
        });
        let mut b = bench(
            search_field(query.clone()).debounce(Duration::from_millis(300)),
            LayoutDirection::Ltr,
        );
        let before = writes.get();
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        b.h.type_str("kotlin");
        b.frames(1);
        let _ = b.h.advance(Duration::from_millis(200));
        assert_eq!(query.get(), "", "inside the window nothing is written");
        let _ = b.h.advance(Duration::from_millis(200));
        b.frames(1);
        assert_eq!(
            query.get(),
            "kotlin",
            "after the window the query is the burst's last text"
        );
        assert_eq!(
            writes.get() - before,
            1,
            "the burst of six keystrokes is ONE write"
        );
    });
}

#[test]
fn search_field_escape_clears_then_releases_focus() {
    on_main(|| {
        let query = Signal::new(String::new());
        let mut b = bench(search_field(query.clone()), LayoutDirection::Ltr);
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        b.h.type_str("go");
        b.frames(1);
        let _ = b.h.press_key(Key::Escape);
        b.frames(1);
        assert_eq!(query.get(), "", "the first Escape clears the query");
        assert!(
            b.ax_focus_on_field(),
            "focus stays on the field after the clearing Escape"
        );
        let _ = b.h.press_key(Key::Escape);
        b.frames(1);
        assert_eq!(
            b.h.focused_widget(),
            None,
            "Escape on an empty field releases focus"
        );
    });
}

#[test]
fn search_field_the_clear_button_clears_and_refocuses() {
    on_main(|| {
        let query = Signal::new(String::new());
        let mut b = bench(search_field(query.clone()), LayoutDirection::Ltr);
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        b.h.type_str("zig");
        b.frames(1);
        // Focus leaves for the next field.
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        assert!(
            !b.ax_focus_on_field(),
            "precondition: focus is on the next field"
        );
        let item = b
            .clear_item()
            .expect("a non-empty query shows the clear button");
        assert_eq!(
            item.node.role,
            AxRole::Button,
            "the clear button is a button"
        );
        assert_eq!(
            item.announced_label.as_deref(),
            Some("Clear search"),
            "named from the catalog"
        );
        let _ = b.h.click_hit(&item);
        b.frames(1);
        assert_eq!(
            query.get(),
            "",
            "a click on the clear button clears the query"
        );
        assert!(b.ax_focus_on_field(), "and focus returns to the field");

        // The same through the button's own accessibility press.
        b.h.type_str("odin");
        b.frames(1);
        let item = b.clear_item().expect("the clear button is back");
        let pressed =
            b.h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .ax_enqueue_action(item.target, AxGesture::Press);
        assert!(pressed, "the clear button's press routes");
        b.frames(2);
        assert_eq!(
            query.get(),
            "",
            "an AX press on the clear button clears the query"
        );
        assert!(b.ax_focus_on_field(), "and focus is on the field");
    });
}

#[test]
fn search_field_the_clear_button_is_absent_while_empty() {
    on_main(|| {
        let query = Signal::new(String::new());
        let mut b = bench(search_field(query.clone()), LayoutDirection::Ltr);
        let (_, trailing) = b.ends();
        assert!(
            b.clear_item().is_none(),
            "an empty query publishes no clear button"
        );
        assert!(
            b.strip_is_blank(trailing),
            "an empty query paints nothing at the trailing end"
        );
        query.set("nim".to_string());
        b.frames(2);
        assert!(
            b.clear_item().is_some(),
            "a non-empty query publishes the clear button"
        );
        assert!(
            !b.strip_is_blank(trailing),
            "a non-empty query paints the clear button at the trailing end"
        );
        query.set(String::new());
        b.frames(2);
        assert!(
            b.clear_item().is_none(),
            "cleared again: no clear button node"
        );
        assert!(
            b.strip_is_blank(trailing),
            "cleared again: nothing painted at the trailing end"
        );
    });
}

#[test]
fn search_field_rtl_mirrors_the_magnifier_and_the_clear_button() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let query = Signal::new(String::new());
            let mut b = bench(search_field(query.clone()), direction);
            let (left, right) = b.ends();
            let (leading, trailing) = if direction.is_rtl() {
                (right, left)
            } else {
                (left, right)
            };
            assert!(
                !b.strip_is_blank(leading),
                "{direction:?}: the magnifier inks the leading end"
            );
            assert!(
                b.strip_is_blank(trailing),
                "{direction:?}: the empty field's trailing end is blank"
            );
            query.set("c".to_string());
            b.frames(2);
            let field = b.h.widget_bounds(b.field()).expect("laid out");
            let mid = field.origin.x + field.size.width / 2.0;
            let item = b.clear_item().expect("the clear button");
            let bounds = item.bounds.expect("the clear button has bounds");
            let centre = bounds.origin.x + bounds.size.width / 2.0;
            assert_eq!(
                centre > mid,
                !direction.is_rtl(),
                "{direction:?}: the clear button sits at the trailing end ({centre} vs mid {mid})"
            );
            assert!(
                !b.strip_is_blank(trailing),
                "{direction:?}: the clear button inks the trailing end"
            );
        }
    });
}

#[test]
fn search_field_enter_fires_submitted_with_the_query() {
    on_main(|| {
        let query = Signal::new(String::new());
        let field = search_field(query.clone());
        let got: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&got);
        let _sub = field
            .submitted()
            .subscribe(move |q| sink.borrow_mut().push(q.clone()));
        let mut b = bench(field, LayoutDirection::Ltr);
        let _ = b.h.press_key(Key::Tab);
        b.frames(1);
        b.h.type_str("ruby");
        let _ = b.h.press_key(Key::Enter);
        b.frames(1);
        assert_eq!(
            *got.borrow(),
            vec!["ruby".to_string()],
            "Enter submits the query once"
        );
    });
}

#[test]
fn search_field_publishes_one_search_node_with_the_query_and_the_catalog_hint() {
    on_main(|| {
        let query = Signal::new("elixir".to_string());
        let b = bench(search_field(query.clone()), LayoutDirection::Ltr);
        let node = b.node();
        assert_eq!(node.node.role, AxRole::SearchField, "the field's role");
        assert_eq!(
            node.node.value.as_deref(),
            Some("elixir"),
            "its value is the query"
        );
        let empty = bench(
            search_field(Signal::new(String::new())),
            LayoutDirection::Ltr,
        );
        assert_eq!(
            empty.node().node.state.placeholder.as_deref(),
            Some("Search"),
            "the default hint is the catalog's"
        );
        let text_inputs =
            b.h.ax_hits()
                .into_iter()
                .filter(|hit| hit.node.role == AxRole::TextField)
                .count();
        assert_eq!(
            text_inputs, 1,
            "the embedded text part publishes no second text node (only the other field does)"
        );
    });
}

#[test]
fn search_field_framedumps_light_dark_rtl() {
    on_main(|| {
        for (mode, dark, direction) in [
            ("light", false, LayoutDirection::Ltr),
            ("dark", true, LayoutDirection::Ltr),
            ("rtl", false, LayoutDirection::Rtl),
        ] {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    column()
                        .gap(12.0)
                        .child(
                            search_field(Signal::new(String::new()))
                                .width(openapp_widget::Dimension::Px(FIELD_W)),
                        )
                        .child(
                            search_field(Signal::new("rust".to_string()))
                                .width(openapp_widget::Dimension::Px(FIELD_W)),
                        ),
                )
            })
            .theme(Signal::new(if dark {
                Theme::dark()
            } else {
                Theme::light()
            }));
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            for _ in 0..3 {
                let _ = h.tick();
            }
            let _ = h.press_key(Key::Tab);
            for _ in 0..2 {
                let _ = h.tick();
            }
            let dump = openapp_widgets_testkit::dump(&mut h, &format!("search_field/{mode}"))
                .expect("frame dump");
            assert!(dump.directory.exists(), "{mode}: dumped for the LOOK");
        }
    });
}
