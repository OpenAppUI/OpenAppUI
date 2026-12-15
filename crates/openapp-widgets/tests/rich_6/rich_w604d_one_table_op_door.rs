//! **w6-04d — one door per table operation, and every one of them undoes.**
//!
//! `RichDocArea` had two public doors for every table structure op: the
//! widget's own methods (no undo snapshot, `()` result, no validation, no caret
//! clamp / spell invalidation) and the handle's mirrors (one undo step, `bool`,
//! hardened). The user-reachable consequence: the CELL-mode `Alt+Shift` chords
//! (insert a row or a column, delete a row or a column) went through the widget door, so a
//! KEYBOARD table edit could not be undone.
//!
//! The rule: ONE body per op (the handle's semantics — validate, FT-9 refusal
//! during a live edit of that table, model op, caret clamp + damage + spell, a
//! result); the handle is the one public door; the built-in border drags reach
//! the same body unrecorded inside their own single-undo bracket; the widget
//! keeps no mirror.
//!
//! The per-op contract on the remaining door (one undo step each, FT-9 scoped
//! to the edited table, resizes ungated) is pinned by
//! `rich_doc_area_handle_table_ops_shipgate` in this family.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::any::Any;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// The table block (block 0 = leading paragraph, block 2 = trailing paragraph).
const TABLE: usize = 1;

fn mount() -> (
    openapp_text::SharedRichDocModel,
    HeadlessHarness<WidgetApp>,
    RichDocAreaHandle,
    WidgetId,
) {
    let model = {
        let mut m = RichDocModel::new();
        m.insert_table_block(DocCaret::start(), 2, 2);
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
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
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (model, h, handle, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn shape(model: &openapp_text::SharedRichDocModel) -> (u32, u32) {
    let m = model.borrow();
    let t = m.block(TABLE).as_table().expect("block 1 is a table");
    (t.rows(), t.cols())
}

/// Enter CELL mode on the table with active cell (0, 0): click the cell (TEXT
/// mode), then Esc (CELL mode — `editing_table` set, no live text edit).
fn enter_cell_mode(h: &mut HeadlessHarness<WidgetApp>, root: WidgetId) {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(TABLE, 0, 0))
        .expect("cell (0,0) published");
    let pos = Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ── (2) each CELL-mode chord is undone by ONE undo step ─────────────────────

#[test]
fn every_cell_mode_table_chord_is_undone_by_one_undo_step() {
    for (chord, key, after) in [
        ("Alt+Shift+Down (insert row below)", Key::ArrowDown, (3, 2)),
        ("Alt+Shift+Up (insert row above)", Key::ArrowUp, (3, 2)),
        ("Alt+Shift+Right (insert column)", Key::ArrowRight, (2, 3)),
        ("Alt+Shift+Left (insert column)", Key::ArrowLeft, (2, 3)),
        ("Alt+Shift+Backspace (delete row)", Key::Backspace, (1, 2)),
        ("Alt+Shift+Delete (delete column)", Key::Delete, (2, 1)),
    ] {
        let (model, mut h, handle, root) = mount();
        enter_cell_mode(&mut h, root);
        let before = shape(&model);
        assert_eq!(before, (2, 2), "{chord}: precondition 2×2");
        let undo_before = with_area(&h, root, |a| a.undo_len_for_test());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = key;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE.with_alt(true).with_shift(true),
                        repeat: false,
                    }
                    .build(),
                );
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
        assert_eq!(shape(&model), after, "{chord}: the chord edited the table");
        assert_eq!(
            with_area(&h, root, |a| a.undo_len_for_test()) - undo_before,
            1,
            "{chord}: the keyboard table edit recorded exactly ONE undo step"
        );
        assert!(handle.undo(), "{chord}: one undo step applied");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            shape(&model),
            before,
            "{chord}: ONE undo restores the pre-chord table"
        );
    }
}

// ── (1) AP#15 source arm: one body per table operation ──────────────────────

const MODEL_OPS: &[&str] = &[
    "insert_row",
    "insert_col",
    "delete_row",
    "delete_col",
    "resize_col",
    "resize_row",
    "set_table_columns_px",
];
const PUBLIC_DOORS: &[&str] = &[
    "insert_table_row",
    "insert_table_col",
    "delete_table_row",
    "delete_table_col",
    "resize_table_col",
    "resize_table_row",
];
#[derive(Default)]
struct TableDoors {
    ops: std::collections::BTreeMap<String, usize>,
    doors: std::collections::BTreeMap<String, usize>,
    wrong_public_owner: bool,
}
fn only_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("test")
            || (attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Path>()
                    .is_ok_and(|path| path.is_ident("test")))
    })
}
impl<'ast> syn::visit::Visit<'ast> for TableDoors {
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if !only_test(&module.attrs) {
            syn::visit::visit_item_mod(self, module);
        }
    }
    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if only_test(&function.attrs) {
            return;
        }
        let name = function.sig.ident.to_string();
        if matches!(function.vis, syn::Visibility::Public(_))
            && (PUBLIC_DOORS.contains(&name.as_str()) || name == "set_table_columns_px")
        {
            *self.doors.entry(name).or_default() += 1;
            self.wrong_public_owner = true;
        }
        syn::visit::visit_item_fn(self, function);
    }
    fn visit_item_impl(&mut self, owner: &'ast syn::ItemImpl) {
        if only_test(&owner.attrs) {
            return;
        }
        let handle = owner.trait_.is_none()
            && matches!(owner.self_ty.as_ref(),syn::Type::Path(path)
            if path.qself.is_none() && path.path.is_ident("RichDocAreaHandle"));
        for item in &owner.items {
            if let syn::ImplItem::Fn(function) = item {
                if only_test(&function.attrs) {
                    continue;
                }
                let name = function.sig.ident.to_string();
                if matches!(function.vis, syn::Visibility::Public(_))
                    && (PUBLIC_DOORS.contains(&name.as_str()) || name == "set_table_columns_px")
                {
                    *self.doors.entry(name).or_default() += 1;
                    self.wrong_public_owner |= !handle;
                }
                self.visit_block(&function.block);
            } else {
                syn::visit::visit_impl_item(self, item);
            }
        }
    }
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let name = call.method.to_string();
        if MODEL_OPS.contains(&name.as_str()) {
            *self.ops.entry(name).or_default() += 1;
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}
fn table_doors(source: &str) -> TableDoors {
    let mut doors = TableDoors::default();
    syn::visit::Visit::visit_file(
        &mut doors,
        &syn::parse_file(source).expect("table operation source parses"),
    );
    doors
}

#[test]
fn every_table_operation_has_one_body_and_one_public_door() {
    let src =
        rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/rich_doc_area.rs"))
            .expect("read rich_doc_area.rs");
    let actual = table_doors(&src);
    for op in MODEL_OPS {
        assert_eq!(
            actual.ops.get(*op).copied().unwrap_or(0),
            1,
            "model operation {op} must have one production body"
        );
    }
    for door in PUBLIC_DOORS {
        assert_eq!(
            actual.doors.get(*door).copied().unwrap_or(0),
            1,
            "handle door {door} must have one public body"
        );
    }
    assert!(
        !actual.wrong_public_owner,
        "the handle is the sole public table-operation owner"
    );
    assert!(
        !actual.doors.contains_key("set_table_columns_px"),
        "set_table_columns_px stays private to the drag operation"
    );
}

#[test]
fn table_door_census_keeps_duplicate_production_bodies_and_rejects_wrong_owners() {
    let source = r#"
        impl RichDocAreaHandle {pub fn resize_table_row(&self){model.resize_row(1,2.0);}}
        #[cfg(test)] mod native_fixture {fn resize(){model.resize_row(1,2.0);}}
        fn harmless(){let text="model.resize_row(1,2.0)";}
        // model.resize_row(1,2.0)
    "#;
    let actual = table_doors(source);
    assert_eq!(actual.ops.get("resize_row"), Some(&1));
    assert_eq!(actual.doors.get("resize_table_row"), Some(&1));
    assert!(!actual.wrong_public_owner);
    let duplicate = table_doors(&format!("{source} fn other(){{model.resize_row(1,2.0);}}"));
    assert_eq!(
        duplicate.ops.get("resize_row"),
        Some(&2),
        "another production body must remain a duplicate"
    );
    let wrong = table_doors(&source.replace("impl RichDocAreaHandle", "impl RichDocArea"));
    assert!(
        wrong.wrong_public_owner,
        "the widget cannot recover a second public operation door"
    );
    let mixed = table_doors(
        r#"#[cfg(any(test,feature="production"))] mod mixed {fn body(){model.resize_row(1,2.0);}}"#,
    );
    assert_eq!(
        mixed.ops.get("resize_row"),
        Some(&1),
        "mixed production/test scopes must stay audited"
    );
}
