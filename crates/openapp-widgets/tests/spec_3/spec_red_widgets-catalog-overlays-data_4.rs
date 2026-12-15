//! HARD-RED architecture-conformance guards for the `widgets-catalog-overlays-data#4` audit chunk.
//!
//! Every finding in this chunk has `status: missing` — the documented symbol is ABSENT from the
//! owning source file today. Per the red-spec protocol these are SOURCE-PRESENCE tests: we read the
//! target `src/` file via `CARGO_MANIFEST_DIR` and assert the documented signature/type substring is
//! present. They COMPILE today, FAIL today (symbol absent), and turn GREEN when the feature is added
//! to the source per docs/WIDGETS.md.
//!
//! Mechanism note: we deliberately do NOT call the nonexistent symbols in compiling code (that would
//! break the whole crate's test build). Source-presence is the mandated mechanism for `missing`.

use std::fs;

fn breadcrumb_src() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/breadcrumb.rs"))
        .expect("breadcrumb.rs must be readable")
}

fn disclosure_group_src() -> String {
    fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/disclosure_group.rs"
    ))
    .expect("disclosure_group.rs must be readable")
}

/// Collapse all ASCII whitespace runs to single spaces so signature assertions are robust to
/// formatting (line wraps, multiple spaces). Keeps substring matching meaningful.
fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// SPEC-RED: Breadcrumb::on_drop builder — ARCH docs/WIDGETS.md §39 L1645
//
// WIDGETS.md §39 documents:
//   pub fn on_drop(self, handler: impl Fn(usize, &T, &DragPayload) + 'static) -> Self;
// Today breadcrumb.rs has no `on_drop` method and no `DragPayload` reference (Breadcrumb is
// leaf-shaped). Greens when the documented drag-onto-segment drop handler is added.
// Owner ruling #1 (audit 2026-09, A6-15): the drag-onto-segment drop is the
// `dropped() -> Event<SegmentDrop<T>>` one-shot (index + segment + payload),
// never an `on_drop(closure)` builder. Same source-presence idiom, inverted.
#[test]
fn breadcrumb_dropped_event_accessor_exists() {
    let src = norm(&breadcrumb_src());
    assert!(
        src.contains("pub fn dropped(&self) -> Event<SegmentDrop<T>>"),
        "WIDGETS.md §39 (ruling #1) requires the Breadcrumb::dropped() Event accessor; not found in breadcrumb.rs"
    );
    assert!(
        src.contains("pub struct SegmentDrop<T>") && src.contains("pub payload: DragPayload"),
        "WIDGETS.md §39: the SegmentDrop payload carries the DragPayload; absent in breadcrumb.rs"
    );
    assert!(
        !src.contains("pub fn on_drop("),
        "WIDGETS.md §39 (ruling #1): no `on_drop(closure)` builder may survive in breadcrumb.rs"
    );
}

// SPEC-RED: BreadcrumbSeparator enum — ARCH docs/WIDGETS.md §39 L1648-1652
//
// WIDGETS.md §39 documents a public enum:
//   pub enum BreadcrumbSeparator { Chevron, Slash, Custom(Box<dyn Fn() -> Box<dyn Widget>>) }
// plus a `.separator(self, separator: BreadcrumbSeparator) -> Self` builder.
// Today the separator is a hardcoded '>' chevron and no such enum exists. Greens when the enum and
// its variants are introduced.
#[test]
fn breadcrumb_separator_enum_with_variants_exists() {
    let src = norm(&breadcrumb_src());
    assert!(
        src.contains("enum BreadcrumbSeparator"),
        "WIDGETS.md §39 requires a public enum BreadcrumbSeparator; not found in breadcrumb.rs"
    );
    assert!(
        src.contains("Chevron"),
        "WIDGETS.md §39 BreadcrumbSeparator must have a Chevron variant; not found in breadcrumb.rs"
    );
    assert!(
        src.contains("Slash"),
        "WIDGETS.md §39 BreadcrumbSeparator must have a Slash variant; not found in breadcrumb.rs"
    );
    assert!(
        src.contains("Custom"),
        "WIDGETS.md §39 BreadcrumbSeparator must have a Custom(...) variant; not found in breadcrumb.rs"
    );
    // The documented separator builder must also exist to select the variant.
    assert!(
        src.contains("pub fn separator"),
        "WIDGETS.md §39 requires Breadcrumb::separator(self, BreadcrumbSeparator) builder; not found in breadcrumb.rs"
    );
}

// SPEC-RED: Breadcrumb segments are DropTarget-wired drop targets — ARCH docs/WIDGETS.md §39 L1657 (ARCHITECTURE.md §3.7)
//
// WIDGETS.md §39 State Model: "Each segment is also a drop target ... routing through `DropTarget`
// from ARCHITECTURE.md §3.7." Today breadcrumb.rs `children()` is a no-op (leaf-shaped) and there is
// no DropTarget impl / per-segment drop wiring. Greens when per-segment DropTarget routing lands.
#[test]
fn breadcrumb_segments_route_through_droptarget() {
    // The mount installs the one typed declaration, which resolves the
    // actual segment.
    let file = syn::parse_file(&breadcrumb_src()).unwrap();
    struct Wiring {
        drops: usize,
        declarations: usize,
    }
    impl<'a> syn::visit::Visit<'a> for Wiring {
        fn visit_expr_method_call(&mut self, c: &'a syn::ExprMethodCall) {
            self.drops += usize::from(c.method == "drop_target");
            syn::visit::visit_expr_method_call(self, c);
        }
        fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
            if matches!(&*c.func,syn::Expr::Path(p) if p.path.segments.iter().any(|s|s.ident=="DropDecl") && p.path.segments.last().is_some_and(|s|s.ident=="new"))
            {
                self.declarations += 1;
            }
            syn::visit::visit_expr_call(self, c);
        }
    }
    let mut wiring = Wiring {
        drops: 0,
        declarations: 0,
    };
    syn::visit::Visit::visit_file(&mut wiring, &file);
    assert_eq!(
        (wiring.drops, wiring.declarations),
        (1, 1),
        "breadcrumb segment routing needs its one mounted typed reception"
    );
}

// SPEC, INVERTED: the expanded state has ONE binding, the `Signal<bool>` that
// `new(label, expanded)` takes. No `expanded(Signal<bool>)` builder rebinds it
// and no `default_expanded(bool)` builder writes the caller's signal at
// construction (three overlapping inputs for one bit of app state).
#[test]
fn disclosure_group_binds_its_expanded_signal_once() {
    let src = norm(&disclosure_group_src());
    assert!(
        !src.contains("pub fn expanded("),
        "DisclosureGroup must not rebind its expanded signal through an `expanded(..)` builder"
    );
    assert!(
        !src.contains("pub fn default_expanded"),
        "DisclosureGroup must not write the caller's expanded signal from a `default_expanded(..)` builder"
    );
}

// SPEC, INVERTED by owner ruling #1 (audit 2026-09, A6-15): NO
// `DisclosureGroup::on_toggle(impl Fn(bool))` builder — toggling writes the
// bound `expanded` Signal, which IS the change channel (`expanded_signal()`).
#[test]
fn disclosure_group_has_no_on_toggle_builder_per_owner_ruling_1() {
    let src = norm(&disclosure_group_src());
    assert!(
        !src.contains("pub fn on_toggle"),
        "owner ruling #1: DisclosureGroup must NOT expose an `on_toggle(..)` callback builder — \
         observe the bound `expanded` Signal with an `effect`; found in disclosure_group.rs"
    );
    assert!(
        src.contains("pub fn expanded_signal"),
        "owner ruling #1: `expanded_signal()` is the toggle's change channel; absent in disclosure_group.rs"
    );
}

// SPEC-RED: DisclosureGroup::icon(Icon) builder — ARCH docs/WIDGETS.md §40 L1693
//
// WIDGETS.md §40 documents:
//   pub fn icon(self, icon: Icon) -> Self;   // optional leading icon
// Today the disclosure chevron glyph is hardcoded and there is no leading-icon builder. Greens when
// `icon(Icon)` is added.
#[test]
fn disclosure_group_icon_builder_exists() {
    let src = norm(&disclosure_group_src());
    assert!(
        src.contains("pub fn icon"),
        "WIDGETS.md §40 requires DisclosureGroup::icon(self, Icon) builder; not found in disclosure_group.rs"
    );
}

// SPEC-RED: DisclosureGroup::animate(bool) builder (default true) — ARCH docs/WIDGETS.md §40 L1695
//
// WIDGETS.md §40 documents:
//   pub fn animate(self, animate: bool) -> Self;   // default true
// Today animation is always-on; there is no caller-facing animate(bool) toggle. Greens when added.
#[test]
fn disclosure_group_animate_builder_exists() {
    let src = norm(&disclosure_group_src());
    assert!(
        src.contains("pub fn animate"),
        "WIDGETS.md §40 requires DisclosureGroup::animate(self, bool) builder; not found in disclosure_group.rs"
    );
}

// SPEC-RED: DisclosureGroup::header_widget(impl Widget) builder — ARCH docs/WIDGETS.md §40 L1697
//
// WIDGETS.md §40 documents:
//   pub fn header_widget(self, w: impl Widget) -> Self;   // override default text header
// Today the header is label-text-only; the only widget-setting builder is `body(...)`. There is no
// `header_widget`. Greens when the documented override builder is added.
#[test]
fn disclosure_group_header_widget_builder_exists() {
    let src = norm(&disclosure_group_src());
    assert!(
        src.contains("pub fn header_widget"),
        "WIDGETS.md §40 requires DisclosureGroup::header_widget(self, impl Widget) builder; not found in disclosure_group.rs"
    );
}
