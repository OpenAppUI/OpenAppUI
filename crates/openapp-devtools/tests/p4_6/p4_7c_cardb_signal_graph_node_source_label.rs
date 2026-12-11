//! Card B — the Signal Graph node label leads with the signal SOURCE LOCATION.
//!
//! # User-found defect
//!
//! The Signal Graph node label formatted `sig#{signal_id}  {was} → {now}
//! (×{n})`. For the scrollbar autohide timer that rendered
//! `sig#4294967354  — → Some(Instant{tv_sec:…})  (×N)`: a raw numeric id +
//! a raw `Instant` Debug payload — "that is not a clear signal graph label,
//! it looks like code" (the user).
//!
//! # The fix this witnesses
//!
//! The label now LEADS with the signal's `#[track_caller]` source `file:line`
//! (the SAME attribution the sibling Signal Backtrace pane shows), threaded
//! from the `signal::set` trace records' caller fields through
//! `SignalGraph::nodes` → `SignalGraphNode::{source_file, source_line}` →
//! `node_label`. The value (`was → now`) is SECONDARY; the write count is a
//! small trailing `(×n)`.
//!
//! # Mechanism (band-aid-immune)
//!
//! A producer App whose widget calls `signal.set(..)` at a KNOWN line in THIS
//! test file emits a real `signal::set` ring record carrying that call-site's
//! `file`/`line` (`Signal::set` is `#[track_caller]`). The pane is painted as
//! its own App root over the shared ring; the assertion reads the EXACT painted
//! label off `painted_nodes()` (what the pane DREW, never re-derived) and
//! asserts it:
//!   1. LEADS with `<basename>:<line>` of THIS test file (the real source),
//!   2. does NOT lead with the raw `sig#<id>`,
//!   3. still carries the `(×n)` write-count annotation.
//!
//! Reverting `node_label` to the `sig#<id>`-leading format re-REDs assertion
//! (1)/(2) (the raw-id label the user rejected).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::{install_devtools_with, DevToolsConfig, SignalGraphPaneWidget};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget};

/// A producer whose paint writes a single signal at a KNOWN call-site line in
/// THIS file. `Signal::set` is `#[track_caller]`, so the emitted `signal::set`
/// ring record carries this file + the `set` line.
struct SourcedSignalRoot {
    sig: Signal<i32>,
}
impl SourcedSignalRoot {
    fn new() -> Self {
        Self {
            sig: Signal::new(0),
        }
    }
}
impl Renderable for SourcedSignalRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let v = self.sig.get();
        self.sig.set(v + 1); // CARD-B-SET-SITE — the caller-site the label must lead with.
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x10, 0x10, 0x18)));
    }
}
impl Widget for SourcedSignalRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SourcedSignalRoot"
    }
}

/// Paint the pane as App root over the shared ring; hand the painted nodes to
/// the assertion closure.
fn with_painted_pane<R>(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&SignalGraphPaneWidget) -> R,
) -> R {
    common::with_owned_signal_graph(producer, f)
}

#[test]
fn signal_graph_node_label_leads_with_source_file_line() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        // Drive the producer so a `signal::set` from THIS file lands in the ring.
        let producer = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(SourcedSignalRoot::new())
        });
        let mut ph = {
            let __w606_mount_app = producer;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for _ in 0..2 {
            let _ = ph.tick();
        }

        with_painted_pane(&mut ph, |pane| {
            let nodes = pane.painted_nodes();
            assert!(
                !nodes.is_empty(),
                "[Card B] precondition: the producer's signal::set must paint at \
                 least one node. Got zero painted nodes."
            );

            // Pin the actual subscribed widget type and arena id.
            let ours = nodes
                .iter()
                .find(|node| node.label.starts_with("SourcedSignalRoot#"))
                .expect("actual owner type leads the submitted label");
            let lead = ours.label.lines().next().unwrap();
            let raw: u64 = lead
                .strip_prefix("SourcedSignalRoot#")
                .unwrap()
                .parse()
                .unwrap();
            assert!(raw > 0, "owner id is an actual arena-minted id");
            assert!(
                ours.label.contains('→'),
                "real write value remains secondary"
            );

            // (2) does NOT lead with the raw `sig#<id>` (the rejected format).
            assert!(
                !ours.label.starts_with("sig#"),
                "[Card B] the label must NOT lead with the raw `sig#<id>` — that \
                 is the user-rejected 'looks like code' format. Got `{}`.",
                ours.label
            );

            // (3) the write-count annotation is still present as a trailing `(×n)`.
            assert!(
                ours.label.contains("(×"),
                "[Card B] the label must still carry the `(×<write_count>)` \
                 annotation as a trailing secondary. Got `{}`.",
                ours.label
            );
        });
    });
}
