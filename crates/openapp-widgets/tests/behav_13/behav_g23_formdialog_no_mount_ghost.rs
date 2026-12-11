//! **G23 — no stale in-tree ghost copy after a modal mounts (the "second
//! scrim-dimmed copy" finding).**
//!
//! A `dynamic(visible, ..)`-mounted FormDialog is BUILT one frame before
//! the modal reconcile mounts it: on that swap frame the fresh subtree is
//! still an ordinary in-tree child (not yet detach-pruned / overlay-managed),
//! so it paints ONCE at its in-tree box (the stack-centered strip). From the
//! mount frame on, the subtree leaves the normal walk — and at HEAD nothing
//! ever damages the region that swap frame painted, so the stale pixels
//! linger in the persistence store as a scrim-dimmed GHOST copy of the form
//! (title/label/field fragments floating above the card — the CoWriter Page
//! Setup observation, framedump-confirmed).
//!
//! GREEN once `Runtime::mount_modal` marks the mounting modal paint-dirty
//! (the MOUNT twin of `unmount_modal`'s dismiss-frame scrim erase): its
//! `bounds_prev` — the in-tree box the ghost was painted in — enters the
//! mount frame's damage set and the base walk repaints the content clean.
//!
//! Oracle: REAL PIXELS (HeadlessHarness raster). After open + settle, a
//! horizontal strip ABOVE the card (inside the swap-frame in-tree strip, on
//! nothing but scrim-over-background) must be COLOR-UNIFORM; the ghost's
//! title/label/field fragments break uniformity. Band-aid-immune: the
//! assertion knows no theme colors — only that the strip is uniform.
//!
//! Isolation: the ONLY `HeadlessHarness` in this file (nextest runs each
//! `#[test]` in its own process — the single-live-harness rule).

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Alignment, Size};
use openapp_signals::Signal;
use openapp_widget::{dynamic, Sizable, Widget, WidgetApp};
use openapp_widgets::{
    container, stack, FormDialog, FormError, FormField, FormFieldKind, FormFields,
};

use common::on_main;

const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 800.0,
};

/// The CoWriter page-setup shape (7 fields — tall enough that the fit card
/// leaves a scrim band above it where the swap-frame ghost lands).
struct PageFields {
    margin_top: Signal<Option<f64>>,
    margin_bottom: Signal<Option<f64>>,
    margin_left: Signal<Option<f64>>,
    margin_right: Signal<Option<f64>>,
    page_size: Signal<String>,
    page_size_options: Signal<Vec<String>>,
    columns: Signal<String>,
    columns_options: Signal<Vec<String>>,
}

impl FormFields for PageFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        let margin = |value: &Signal<Option<f64>>| {
            FormFieldKind::number(value.clone())
                .with_min(0.0)
                .with_max(5.0)
                .with_step(0.25)
        };
        vec![
            FormField::new(
                "Page size",
                FormFieldKind::select(self.page_size.clone(), self.page_size_options.clone()),
                true,
            ),
            FormField::new("Top margin (in)", margin(&self.margin_top), true),
            FormField::new("Bottom margin (in)", margin(&self.margin_bottom), true),
            FormField::new("Left margin (in)", margin(&self.margin_left), true),
            FormField::new("Right margin (in)", margin(&self.margin_right), true),
            FormField::new(
                "Columns",
                FormFieldKind::select(self.columns.clone(), self.columns_options.clone()),
                true,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn page_fields() -> PageFields {
    PageFields {
        margin_top: Signal::new(Some(1.0)),
        margin_bottom: Signal::new(Some(1.0)),
        margin_left: Signal::new(Some(1.0)),
        margin_right: Signal::new(Some(1.0)),
        page_size: Signal::new("Letter (8.5 × 11 in)".to_string()),
        page_size_options: Signal::new(vec![
            "Letter (8.5 × 11 in)".to_string(),
            "A4 (210 × 297 mm)".to_string(),
        ]),
        columns: Signal::new("1 Column".to_string()),
        columns_options: Signal::new(vec!["1 Column".to_string(), "2 Columns".to_string()]),
    }
}

#[test]
fn no_stale_in_tree_ghost_above_the_card_after_mount() {
    on_main(|| {
        let visible: Signal<bool> = Signal::new(false);
        let app = WidgetApp::new({
            let visible = visible.clone();
            move || {
                let dialog_holder = dynamic(visible.clone(), (), {
                    let visible = visible.clone();
                    move |open: &bool, _| -> Box<dyn Widget> {
                        if *open {
                            FormDialog::new(visible.clone(), page_fields())
                                .title("Page Setup")
                                .into_boxed_widget()
                        } else {
                            container().width(0.0).height(0.0).into_boxed_widget()
                        }
                    }
                })
                .hug();
                WidgetApp::root(
                    stack()
                        .align(Alignment::Center)
                        .child(container().fill())
                        .child(dialog_holder),
                )
            }
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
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
        visible.set(true);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.settle(Duration::from_millis(16), 60);

        // A horizontal strip well ABOVE the card (the fit card for this form
        // tops out below y≈60 even with generous slack) crossing the
        // stack-centered in-tree strip the swap frame painted into
        // (x ≈ 315..685). Steady-state it shows nothing but the scrim over
        // the uniform background — every pixel must equal the strip's first.
        let y = 20.0_f32;
        let reference = h.pixel_at_logical(215.0, y);
        let mut mismatches = Vec::new();
        let mut x = 215.0_f32;
        while x <= 785.0 {
            let p = h.pixel_at_logical(x, y);
            let diff = p
                .iter()
                .zip(reference.iter())
                .any(|(a, b)| a.abs_diff(*b) > 2);
            if diff {
                mismatches.push((x, p));
            }
            x += 5.0;
        }
        assert!(
            mismatches.is_empty(),
            "the scrim band above the card must be COLOR-UNIFORM after the \
             modal mounts — non-uniform pixels are the stale in-tree ghost \
             copy the swap frame painted (and nothing erased): reference \
             {reference:?}, mismatches at {mismatches:?}"
        );
    });
}
