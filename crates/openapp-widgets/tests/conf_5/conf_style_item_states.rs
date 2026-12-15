//! ===========================================================================
//! **Item hosts — a state on ONE item is painted on THAT item (styleable-
//! adoption family 4).**
//! ===========================================================================
//!
//! A tab bar, a breadcrumb, a list, a table, a tree, Miller columns, a menu and
//! a toast queue each paint MANY items themselves: the items are host-painted
//! or prepared detached, so the runtime's HOVERED / ACTIVE / DISABLED bits land
//! on the HOST node, never on an item. Family 4 gives every such host ONE
//! `StyleSlots` resolved PER ITEM (the SegmentedControl split): the pointer
//! rungs paint on the item under the pointer, a model-disabled item takes the
//! one disabled token, and every host resolves its items through ONE shared
//! item resolver — the same one its geometry preparation reads, so a row's
//! prepared text and its painted band cannot come from two decisions.
//!
//! Items are found through the accessibility tree (the roster's `items`
//! datum names the AX role each item publishes) — never through hand-coded
//! geometry. An item host whose items publish no node is itself a finding: an
//! assistive technology cannot reach those items either.
//!
//! # Arms
//!
//! * `a_hover_on_an_item_stays_inside_that_item` — real input: the pointer
//!   moves from outside the widget onto item 1; every pixel that changes lies
//!   inside item 1 (plus the ring halo).
//! * `every_model_disabled_item_takes_the_one_token` — the roster's
//!   `model_disabled` twin disables its LAST item through the model; inside
//!   that item, every content pixel is the enabled twin's pixel composited at
//!   the stock disabled factor over the item's ground.
//! * `every_item_host_resolves_its_items_through_the_one_item_resolver` —
//!   source presence (the AP#15 idiom): each host's production source calls
//!   `ItemSurfaces::resolve(`.
//!
//! Each detector has a discriminator control below.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;

use openapp_a11y::AxRole;
use openapp_geo::Rect;
use openapp_platform::headless::HeadlessHarness;
use openapp_style::{defaults, Theme};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, Toast, ToastQueue};

use crate::common::on_main;
use crate::style_support::overlay::{center, locate, mount, mount_with, HALO, PARK};
use crate::style_support::roster::roster;
use crate::style_support::scan::{production_lines, widgets_src};

// ─────────────────────────────────────────────────────────────────────────────
// FIXTURES
// ─────────────────────────────────────────────────────────────────────────────

/// How a probe finds a host's items.
#[derive(Clone, Copy)]
enum Items {
    /// The AX role each item publishes (the roster's `items` datum).
    Ax(AxRole),
    /// An OVERLAY's items, which the AX lookup does not enumerate
    /// (`Runtime::ax_hits`: the overlay-producer layer has no clickable
    /// identity): the frame with the overlay installed is diffed against the
    /// same app without it, and each vertical band of changed rows is one
    /// item (stacked pills), bottom to top.
    Overlay,
}

/// One item host under test.
struct Host {
    name: &'static str,
    type_name: &'static str,
    build: fn() -> Box<dyn Widget>,
    customize: fn(WidgetApp) -> WidgetApp,
    /// Runs after the mount: an overlay that animates in is given its time.
    settle: fn(&mut HeadlessHarness<WidgetApp>),
    items: Items,
}

/// The roster's item hosts, plus the toast queue: an app OVERLAY, which the
/// roster can only paint as a leaf (`ToastProbe`) — a leaf takes no input, so
/// the queue is mounted here the way the overlay sweep mounts it.
fn hosts() -> Vec<Host> {
    let mut v: Vec<Host> = roster()
        .into_iter()
        .filter_map(|c| {
            Some(Host {
                name: c.name,
                type_name: c.type_name,
                build: c.build,
                customize: |app| app,
                settle: |_| {},
                items: Items::Ax(c.items?),
            })
        })
        .collect();
    v.push(Host {
        name: "Toast (two pills)",
        type_name: "Button",
        build: || Box::new(button("host")),
        customize: |app| {
            let queue = ToastQueue::new();
            queue.push(Toast::info("first toast"));
            queue.push(Toast::success("second toast"));
            {
                let detached_app = app;
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(
                    receiving_window,
                    openapp_widget::OverlayOrigin::Window,
                    move || queue,
                )
            }
        },
        // The pills slide in on the injectable clock (the overlay sweep's
        // `open_toast` drive).
        settle: |h| {
            for _ in 0..4 {
                let _ = h.advance(std::time::Duration::from_millis(200));
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            }
        },
        items: Items::Overlay,
    });
    v
}

/// The published bounds of every `role` node, in document order. For a host
/// whose items are ordinary widgets (a toolbar's buttons) only the nodes
/// inside the host count.
fn items_of(h: &HeadlessHarness<WidgetApp>, role: AxRole, host: Option<Rect>) -> Vec<Rect> {
    h.find(openapp_platform::query::Query::role(role, None))
        .into_ax()
        .into_iter()
        .filter_map(|hit| hit.bounds)
        .filter(|b| host.is_none_or(|r| contains(grow(r, 1.0), *b)))
        .filter(|b| b.size.width > 0.0 && b.size.height > 0.0)
        .collect()
}

/// `r` grown by `by` on every side.
fn grow(r: Rect, by: f32) -> Rect {
    Rect::new(
        r.origin.x - by,
        r.origin.y - by,
        r.size.width + 2.0 * by,
        r.size.height + 2.0 * by,
    )
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height
}

/// One frame: RGBA, its width in physical px, and the logical→physical scale.
struct Frame {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    scale: f32,
}

fn frame(h: &mut HeadlessHarness<WidgetApp>) -> Frame {
    let (width, height) = h.physical_size();
    let scale = width as f32 / crate::style_support::overlay::WIN.width;
    Frame {
        rgba: h.framebuffer_rgba(),
        width,
        height,
        scale,
    }
}

impl Frame {
    fn px(&self, x: u32, y: u32) -> [u8; 3] {
        let o = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[o], self.rgba[o + 1], self.rgba[o + 2]]
    }

    /// `r` (logical) as a physical pixel range, clamped to the frame.
    fn range(&self, r: Rect) -> (u32, u32, u32, u32) {
        let s = self.scale;
        let x0 = (r.origin.x * s).max(0.0).floor() as u32;
        let y0 = (r.origin.y * s).max(0.0).floor() as u32;
        let x1 = (((r.origin.x + r.size.width) * s).ceil() as u32).min(self.width);
        let y1 = (((r.origin.y + r.size.height) * s).ceil() as u32).min(self.height);
        (x0, y0, x1, y1)
    }
}

/// Pixels that differ between two frames OUTSIDE `keep` (logical): the count
/// and their logical bounding box.
fn changed_outside(a: &Frame, b: &Frame, keep: Rect) -> (usize, Option<Rect>) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (kx0, ky0, kx1, ky1) = a.range(keep);
    let mut n = 0;
    let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..a.height {
        for x in 0..a.width {
            if x >= kx0 && x < kx1 && y >= ky0 && y < ky1 {
                continue;
            }
            if a.px(x, y) != b.px(x, y) {
                n += 1;
                lo_x = lo_x.min(x);
                lo_y = lo_y.min(y);
                hi_x = hi_x.max(x + 1);
                hi_y = hi_y.max(y + 1);
            }
        }
    }
    let bbox = (n > 0).then(|| {
        let s = a.scale;
        Rect::new(
            lo_x as f32 / s,
            lo_y as f32 / s,
            (hi_x - lo_x) as f32 / s,
            (hi_y - lo_y) as f32 / s,
        )
    });
    (n, bbox)
}

/// The items an overlay adds: every maximal run of rows in which `with`
/// differs from `bare`, as a logical box spanning that run's changed columns —
/// bottom-most first.
fn changed_bands(bare: &Frame, with: &Frame) -> Vec<Rect> {
    let mut bands = Vec::new();
    let mut run: Option<(u32, u32, u32)> = None; // (first row, min x, max x)
    let s = with.scale;
    let close = |bands: &mut Vec<Rect>, (y0, x0, x1): (u32, u32, u32), y1: u32| {
        bands.push(Rect::new(
            x0 as f32 / s,
            y0 as f32 / s,
            (x1 + 1 - x0) as f32 / s,
            (y1 - y0) as f32 / s,
        ));
    };
    for y in 0..with.height {
        let xs: Vec<u32> = (0..with.width)
            .filter(|&x| bare.px(x, y) != with.px(x, y))
            .collect();
        match (xs.first(), xs.last(), run) {
            (Some(&lo), Some(&hi), Some((y0, x0, x1))) => run = Some((y0, x0.min(lo), x1.max(hi))),
            (Some(&lo), Some(&hi), None) => run = Some((y, lo, hi)),
            (None, _, Some(r)) => {
                close(&mut bands, r, y);
                run = None;
            }
            _ => {}
        }
    }
    if let Some(r) = run {
        close(&mut bands, r, with.height);
    }
    bands.reverse();
    bands
}

fn fmt(r: Rect) -> String {
    format!(
        "{:.0}×{:.0} at ({:.0}, {:.0})",
        r.size.width, r.size.height, r.origin.x, r.origin.y
    )
}

fn mount_host(theme: &Theme, host: &Host) -> HeadlessHarness<WidgetApp> {
    let mut h = mount_with(theme, host.build, host.customize);
    (host.settle)(&mut h);
    {
        let __w606_receiver = &mut h;
        let __w606_position = PARK;
        let _ = __w606_receiver.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = __w606_receiver.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_receiver.tick();
            }
        };
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

// ─────────────────────────────────────────────────────────────────────────────
// ARM 1 — a pointer state on an item stays inside that item
// ─────────────────────────────────────────────────────────────────────────────

/// The item the pointer is moved onto.
const PROBE_ITEM: usize = 1;

#[test]
fn a_hover_on_an_item_stays_inside_that_item() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let mut out = Vec::new();
        for host in hosts() {
            let mut h = mount_host(&theme, &host);
            let rest = frame(&mut h);
            let items = match host.items {
                Items::Ax(role) => items_of(&h, role, locate(&h, host.type_name)),
                Items::Overlay => {
                    let mut bare = mount_with(&theme, host.build, |app| app);
                    (host.settle)(&mut bare);
                    {
                        let __w606_receiver = &mut bare;
                        let __w606_position = PARK;
                        let _ = __w606_receiver.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove::new(__w606_position)
                                .build(),
                        );
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = __w606_receiver.now();
                            for _ in 0..__w606_frame_count {
                                let _ = __w606_receiver.tick();
                            }
                        };
                    };
                    changed_bands(&frame(&mut bare), &rest)
                }
            };
            if items.len() <= PROBE_ITEM {
                out.push(match host.items {
                    Items::Ax(role) => format!(
                        "{}: publishes {} `{role:?}` item node(s) — an item host's items must \
                         each publish one (an assistive technology cannot reach them either), \
                         so this probe cannot find item {PROBE_ITEM}",
                        host.name,
                        items.len(),
                    ),
                    Items::Overlay => format!(
                        "{}: the overlay shows {} item(s) — item {PROBE_ITEM} not found",
                        host.name,
                        items.len()
                    ),
                });
                continue;
            }
            let target = items[PROBE_ITEM];
            {
                let __w606_receiver = &mut h;
                let __w606_position = center(target);
                let _ = __w606_receiver.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_receiver.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.tick();
                    }
                };
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let hovered = frame(&mut h);
            let (n, bbox) = changed_outside(&rest, &hovered, grow(target, HALO));
            if n > 0 {
                out.push(format!(
                    "{}: hovering item {PROBE_ITEM} ({}) changed {n} px OUTSIDE it (bounds {}) — \
                     a pointer state belongs to the ONE item under the pointer, resolved per \
                     item (the SegmentedControl split), never washed over the whole host",
                    host.name,
                    fmt(target),
                    bbox.map(fmt).unwrap_or_default()
                ));
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} item host(s) paint a pointer state outside the item under the pointer:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// ARM 2 — a model-disabled item takes the one disabled token
// ─────────────────────────────────────────────────────────────────────────────

/// The stock disabled factor — the ONE theme token every stock pack and the
/// runtime layer read (w3-03).
fn stock_disabled_factor(theme: &Theme) -> f32 {
    defaults::disabled_opacity(theme)
}

/// A pixel is CONTENT (text, glyph) when it stands this far from the ground in
/// its most distant channel — AA fringes carry too little signal to estimate.
const CONTENT_DELTA: i32 = 64;
/// The estimate may drift by glyph AA and 8-bit rounding.
const FACTOR_TOLERANCE: f32 = 0.08;

/// The item's ground: the most common colour inside `r` of the ENABLED frame.
fn ground(f: &Frame, r: Rect) -> [u8; 3] {
    let (x0, y0, x1, y1) = f.range(r);
    let mut counts: std::collections::HashMap<[u8; 3], usize> = std::collections::HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            *counts.entry(f.px(x, y)).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|(c, n)| (*n, *c))
        .map(|(c, _)| c)
        .unwrap_or([0, 0, 0])
}

/// The factor a disabled frame applies to the enabled frame's content inside
/// `r`: the median over content pixels of `(disabled − ground) / (enabled −
/// ground)` in each pixel's most distant channel. `None` when the enabled item
/// shows no content pixel.
fn applied_factor(enabled: &Frame, disabled: &Frame, r: Rect) -> Option<f32> {
    let g = ground(enabled, r);
    let (x0, y0, x1, y1) = enabled.range(r);
    let mut ts = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let (e, d) = (enabled.px(x, y), disabled.px(x, y));
            let ch = (0..3)
                .max_by_key(|&i| (e[i] as i32 - g[i] as i32).abs())
                .unwrap();
            let de = e[ch] as i32 - g[ch] as i32;
            if de.abs() < CONTENT_DELTA {
                continue;
            }
            ts.push((d[ch] as i32 - g[ch] as i32) as f32 / de as f32);
        }
    }
    if ts.is_empty() {
        return None;
    }
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(ts[ts.len() / 2])
}

#[test]
fn every_model_disabled_item_takes_the_one_token() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = Theme::light();
        let token = stock_disabled_factor(&theme);
        let mut out = Vec::new();
        for case in roster() {
            let (Some(role), Some((enabled, twin))) = (case.items, case.model_disabled) else {
                continue;
            };
            let mut he = mount(&theme, enabled);
            {
                let __w606_receiver = &mut he;
                let __w606_position = PARK;
                let _ = __w606_receiver.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_receiver.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.tick();
                    }
                };
            };
            let mut hd = mount(&theme, twin);
            {
                let __w606_receiver = &mut hd;
                let __w606_position = PARK;
                let _ = __w606_receiver.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(__w606_position).build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = __w606_receiver.now();
                    for _ in 0..__w606_frame_count {
                        let _ = __w606_receiver.tick();
                    }
                };
            };
            let be = locate(&he, case.type_name);
            let ie = items_of(&he, role, be);
            let id = items_of(&hd, role, locate(&hd, case.type_name));
            let (Some(&last), Some(&last_d)) = (ie.last(), id.last()) else {
                out.push(format!(
                    "{}: publishes no `{role:?}` item node — the disabled item cannot be found",
                    case.name
                ));
                continue;
            };
            assert_eq!(
                (ie.len(), last),
                (id.len(), last_d),
                "{}: the model-disabled twin must lay out the same items",
                case.name
            );
            let (fe, fd) = (frame(&mut he), frame(&mut hd));
            match applied_factor(&fe, &fd, last) {
                None => out.push(format!(
                    "{}: the enabled item {} shows no content pixel to measure",
                    case.name,
                    fmt(last)
                )),
                Some(t) if (t - token).abs() > FACTOR_TOLERANCE => out.push(format!(
                    "{}: the model-disabled item ({}) paints its content at ×{t:.2} of the \
                     enabled twin — expected the ONE disabled token ×{token:.2} (an item the \
                     model disables is dimmed like a disabled control: the same token, as an \
                     inline layer on that item)",
                    case.name,
                    fmt(last)
                )),
                Some(_) => {}
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} item host(s) do not dim a model-disabled item by the one token:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// ARM 3 — one item resolver
// ─────────────────────────────────────────────────────────────────────────────

/// Every item host of the family and the precedent it generalises.
const ITEM_HOST_FILES: &[&str] = &[
    "segmented_control/mod.rs",
    "tab_panel.rs",
    "breadcrumb.rs",
    "list_view.rs",
    "table_view.rs",
    "tree/widget.rs",
    "column_view.rs",
    "menu_widget.rs",
    "command_palette.rs",
    "toast.rs",
];

/// The call every item host's production source makes.
const ITEM_RESOLVER: &str = "ItemSurfaces::resolve(";

fn calls_the_item_resolver(src: &str) -> bool {
    production_lines(src)
        .iter()
        .any(|(_, l)| l.contains(ITEM_RESOLVER))
}

#[test]
fn every_item_host_resolves_its_items_through_the_one_item_resolver() {
    let offenders: Vec<String> = ITEM_HOST_FILES
        .iter()
        .filter(|rel| {
            let text = fs::read_to_string(widgets_src().join(rel))
                .unwrap_or_else(|e| panic!("{rel}: {e}"));
            !calls_the_item_resolver(&text)
        })
        .map(|rel| {
            format!(
                "{rel}: never calls `{ITEM_RESOLVER}..)` — its item states are resolved by \
                 hand, so its paint and its geometry preparation can disagree and a caller's \
                 `.hover_style` / `.selected_style` reaches only what this file chose to read"
            )
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "{} item host(s) bypass the one item resolver:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DISCRIMINATOR CONTROLS
// ─────────────────────────────────────────────────────────────────────────────

fn synthetic(width: u32, height: u32, fill: [u8; 3]) -> Frame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        rgba.extend_from_slice(&[fill[0], fill[1], fill[2], 255]);
    }
    Frame {
        rgba,
        width,
        height,
        scale: 1.0,
    }
}

fn set(f: &mut Frame, x: u32, y: u32, c: [u8; 3]) {
    let o = (y as usize * f.width as usize + x as usize) * 4;
    f.rgba[o..o + 3].copy_from_slice(&c);
}

#[test]
fn the_outside_change_detector_sees_only_what_leaves_the_item() {
    let a = synthetic(20, 20, [200, 200, 200]);
    let mut inside = synthetic(20, 20, [200, 200, 200]);
    set(&mut inside, 5, 5, [0, 0, 0]);
    let keep = Rect::new(4.0, 4.0, 4.0, 4.0);
    assert_eq!(
        changed_outside(&a, &inside, keep).0,
        0,
        "a change inside is not outside"
    );
    let mut outside = synthetic(20, 20, [200, 200, 200]);
    set(&mut outside, 15, 15, [0, 0, 0]);
    let (n, bbox) = changed_outside(&a, &outside, keep);
    assert_eq!(n, 1, "a change outside is counted");
    assert_eq!(bbox, Some(Rect::new(15.0, 15.0, 1.0, 1.0)));
}

#[test]
fn the_factor_estimator_reads_the_layer_it_is_given() {
    let ground_c = [240, 240, 240];
    let ink = [20, 20, 20];
    let mut enabled = synthetic(10, 10, ground_c);
    for x in 0..4 {
        set(&mut enabled, x, 0, ink);
    }
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    // Same frame → ×1.
    let same = applied_factor(&enabled, &enabled, r).unwrap();
    assert!((same - 1.0).abs() < 1e-6, "{same}");
    // Content composited at 0.5 over the ground → ×0.5.
    let mut half = synthetic(10, 10, ground_c);
    for x in 0..4 {
        set(&mut half, x, 0, [130, 130, 130]);
    }
    let t = applied_factor(&enabled, &half, r).unwrap();
    assert!((t - 0.5).abs() < 0.01, "{t}");
    // No content → None.
    assert_eq!(
        applied_factor(&half, &half, Rect::new(5.0, 5.0, 4.0, 4.0)),
        None
    );
}

#[test]
fn the_resolver_detector_reads_production_code_only() {
    assert!(calls_the_item_resolver(
        "fn paint() {\n    let look = ItemSurfaces::resolve(&self.slots, &pack, psr, item);\n}\n"
    ));
    assert!(!calls_the_item_resolver(
        "// ItemSurfaces::resolve( is the one resolver\nfn paint() {}\n"
    ));
    assert!(!calls_the_item_resolver(
        "fn paint() { resolve_style_slots(a, b, c, d, e); }\n"
    ));
}

#[test]
fn every_item_datum_names_a_host_the_arms_mount() {
    let names: Vec<&str> = roster()
        .iter()
        .filter(|c| c.items.is_some())
        .map(|c| c.name)
        .collect();
    for want in [
        "TabPanel",
        "Breadcrumb",
        "ListView",
        "TableView",
        "Tree",
        "ColumnView",
        "Menu",
        "Toolbar",
    ] {
        assert!(
            names.contains(&want),
            "the roster lost the `items` datum of {want}"
        );
    }
}

#[test]
fn the_overlay_band_finder_splits_stacked_items() {
    let bare = synthetic(10, 12, [200, 200, 200]);
    let mut with = synthetic(10, 12, [200, 200, 200]);
    for y in [1, 2] {
        set(&mut with, 3, y, [0, 0, 0]);
    }
    for y in [6, 7, 8] {
        set(&mut with, 5, y, [0, 0, 0]);
    }
    assert_eq!(
        changed_bands(&bare, &with),
        vec![Rect::new(5.0, 6.0, 1.0, 3.0), Rect::new(3.0, 1.0, 1.0, 2.0)]
    );
    assert!(changed_bands(&bare, &bare).is_empty());
}
