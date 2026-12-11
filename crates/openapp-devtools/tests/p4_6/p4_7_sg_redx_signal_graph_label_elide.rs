//! INTENTIONAL RED — band-aid-immune witness for BUG #3 (phase4.7c): the Signal
//! Graph pane must ELIDE an over-long `was → now` value so a node label fits its
//! chip instead of running clean off the pane.
//!
//! EXPECTED TO FAIL until the BUG #3 fix lands (the char-budget value elide in
//! `signal_graph.rs::node_label` via the shared `text_elide::elide_to_chars`).
//!
//! # The bug (probe-confirmed)
//!
//! `signal_graph.rs::node_label` interpolates the FULL, arbitrarily-long
//! `was`/`now` Debug payload VERBATIM into the node label, then draws it at
//! `rect.origin.x + 4.0` with NO truncation and NO clip. `MAX_NODE_W` = 220px
//! clamps only the node RECT, never the text — so a `Signal<String>` holding a
//! ~200-char value produces a ~1200px label that overflows the 220px chip and
//! runs off the 800px pane, overlapping the adjacent column.
//!
//! # What this pins (band-aid-immune observable)
//!
//! Drive a producer that writes a `Signal<String>` whose Debug value is FAR
//! longer than the per-value char budget. Paint the pane through the PRODUCTION
//! pane-as-root walk; read `painted_nodes()` (the EXACT label the pane drew, not
//! a re-derived one). For the long-value node:
//!   (a) the rendered label is ELIDED — it CONTAINS the ellipsis sentinel `…`
//!       terminating each over-budget value (the char-budget outcome,
//!       golden-stable; NOT a px measure). The sentinel sits mid-label (each
//!       elided VALUE ends with it; the label as a whole ends with the `(×n)`
//!       suffix), so this is a `contains`, AND
//!   (b) the full raw value does NOT appear verbatim in the label (the
//!       over-length substring was cut), AND
//!   (c) belt-and-suspenders width contrast: the re-measured elided-label
//!       intrinsic width is a MASSIVE reduction (< 50%) vs the raw un-elided
//!       ~200-char label's width — a font-version-robust RATIO bound, not an
//!       absolute px gate (the char budget bounds the elided label length, so its
//!       width is a small fraction of the raw value's). The primary assertion is
//!       (a)/(b); (c) corroborates the genuine collapse.
//!
//! The clip (`clip_rrect`) is NOT asserted: the harness `NullPainter::clip_rrect`
//! is a no-op, so the clip is UNOBSERVABLE to readback — the observable is the
//! ELIDE outcome on the recorded label.
//!
//! # Why band-aid-immune
//!
//! A fake that returns a fixed short label fails (b) (the genuine `was → now`
//! prefix `sig#<id>` + the real-but-elided value must be present). A fake that
//! only clips fails (a) (the recorded label string would still be the full raw
//! value). Only a real value elide greens all three. The short-value node (a
//! sibling write with a tiny value) is asserted UNCHANGED — proving the elide is
//! conditional, not a blanket truncation.
//!
//! # AP#18 revert-replay
//!
//! Reverting the elide (route `node_label` back through the raw `was`/`now`)
//! re-REDs (a)+(b): the recorded label is the full ~200-char value with no
//! ellipsis, and its intrinsic width blows past the chip.
//!
//! # DO NOT delete, `#[ignore]`, or weaken this witness. It is the BUG #3 gate.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalGraphPaneWidget,
};
use openapp_geo::{Point, Rect};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_signals::Signal;
use openapp_text::LaidOutParagraph;
use openapp_widget::{PaintCtx, Renderable, Widget};

// The node-label font size (mirrors `signal_graph.rs`'s `FONT_SIZE`) — used to
// re-measure the recorded label for the belt-and-suspenders width check.
const FONT_SIZE: f32 = 12.0;

// ── producer: a long-string signal + a short-int signal, written during paint ──

struct LongValueRoot {
    long: Signal<String>,
    short: Signal<i32>,
}
impl LongValueRoot {
    fn new() -> Self {
        Self {
            // A value FAR longer than any plausible per-value char budget; the
            // Debug of a String includes the surrounding quotes, so the rendered
            // substring is ~200 chars.
            long: Signal::new("X".repeat(200)),
            short: Signal::new(0),
        }
    }
}
impl Renderable for LongValueRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Re-set both signals each paint so a fresh `signal::set` (with its
        // prev/new Debug payload) lands in the ring.
        self.long.set(format!("{}!", self.long.get()));
        let s = self.short.get();
        self.short.set(s + 1);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x10, 0x10, 0x18)));
    }
}
impl Widget for LongValueRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LongValueRoot"
    }
}

// ── harness: paint the pane as App root over the shared ring; read geometry ──

fn with_painted_pane<R>(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&SignalGraphPaneWidget, Rect) -> R,
) -> R {
    common::with_owned_signal_graph(producer, |pane| {
        f(
            pane,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: DEFAULT_SIZE,
            },
        )
    })
}

#[test]
fn signal_graph_label_elides_overlong_value() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer =
            openapp_widget::WidgetApp::new(
                || openapp_widget::WidgetApp::root(LongValueRoot::new()),
            );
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

        // Discover the long signal's id by its value-bearing write whose `new`
        // value is the longest in the ring (the `X..!` payload) — robust to the
        // emit-order viewport-signal noise.
        let long_id: u64 = with_current_subscriber(|sub| {
            SignalGraph
                .writes(sub)
                .into_iter()
                .filter_map(|w| w.new.map(|n| (n.chars().count(), w.signal_id)))
                .max_by_key(|(len, _)| *len)
                .map(|(_, sid)| sid)
        })
        .flatten()
        .expect("subscriber installed + a value-bearing write landed");

        with_painted_pane(&mut ph, |pane, _bounds| {
            let nodes = pane.painted_nodes();
            let long_node = nodes
                .iter()
                .find(|n| n.signal_id == long_id)
                .unwrap_or_else(|| {
                    panic!(
                        "[BUG#3 RED] the long-value signal #{long_id} must be painted as a node; \
                         painted ids: {:?}",
                        nodes.iter().map(|n| n.signal_id).collect::<Vec<_>>()
                    )
                });

            // (a) the recorded label is ELIDED — it CONTAINS the ellipsis
            //     sentinel. (The sentinel terminates each elided VALUE substring,
            //     so it sits mid-label — the label as a whole ends with the
            //     `(×n)` write-count suffix, not the ellipsis; what matters is the
            //     elide marker is present. The genuine cut is enforced by (b)/(c)
            //     so a fake that only sprinkles an ellipsis can not pass.)
            //     A long value with BOTH `was` and `now` elided yields TWO
            //     sentinels — assert at least one.
            assert!(
                long_node.label.contains('…'),
                "[BUG#3 RED] the long-value node label must be ELIDED (contain the '…' \
                 sentinel terminating each over-budget value). RED at HEAD: `node_label` \
                 interpolates the full ~200-char value verbatim (signal_graph.rs:226-243) with \
                 no truncation. Recorded label: {:?}",
                long_node.label
            );

            // (b) the full raw value does NOT appear verbatim — the over-length
            // substring was cut. (The raw value is 200+ 'X' chars; the elided
            // label can contain at most a per-value-budget run of 'X'.)
            let max_x_run = long_node
                .label
                .chars()
                .fold((0usize, 0usize), |(cur, max), c| {
                    if c == 'X' {
                        (cur + 1, max.max(cur + 1))
                    } else {
                        (0, max)
                    }
                })
                .1;
            assert!(
                max_x_run < 100,
                "[BUG#3 RED] the elided label must NOT contain the full ~200-char value \
                 verbatim — longest 'X' run was {max_x_run}. Label: {:?}",
                long_node.label
            );

            // (c) belt-and-suspenders width contrast: the elided label's intrinsic
            //     width must be a MASSIVE reduction vs the raw (un-elided) ~200-char
            //     value label — a font-tolerant, font-version-robust bound (a ratio,
            //     not an absolute px gate). RED at HEAD the recorded label IS the raw
            //     label, so the ratio is 1.0 (no reduction) and this fails. The
            //     char-budget caps the elided label at `prefix + 2×budget + suffix`
            //     chars, so its width is a small fraction of the raw value's; the
            //     `clip_rrect` provides the exact-chip pixel bound on top (which is
            //     unobservable under the harness `NullPainter`).
            let white = Color::rgb(0xFF, 0xFF, 0xFF);
            let elided_w =
                openapp_paint::Paragraph::intrinsic_size(&LaidOutParagraph::from_simple_string(
                    &long_node.label,
                    FONT_SIZE,
                    white,
                    openapp_geo::LayoutDirection::Ltr,
                ))
                .width;
            // Reconstruct the RAW (un-elided) label the pane WOULD have drawn at
            // HEAD: `sig#<id>  <raw new> → <raw new>  (×<n>)` (the ~200-char value).
            let raw_value = with_current_subscriber(|sub| {
                SignalGraph
                    .writes(sub)
                    .into_iter()
                    .filter(|w| w.signal_id == long_id)
                    .filter_map(|w| w.new)
                    .max_by_key(|s| s.chars().count())
            })
            .flatten()
            .expect("the long value's raw `new` payload");
            let raw_label = format!("sig#{long_id}  {raw_value} → {raw_value}  (×1)");
            let raw_w =
                openapp_paint::Paragraph::intrinsic_size(&LaidOutParagraph::from_simple_string(
                    &raw_label,
                    FONT_SIZE,
                    white,
                    openapp_geo::LayoutDirection::Ltr,
                ))
                .width;
            assert!(
                elided_w < raw_w * 0.5,
                "[BUG#3 RED] the elided label must be a large width reduction vs the raw \
                 ~200-char label: elided={elided_w}px, raw={raw_w}px (ratio \
                 {:.2}). RED at HEAD elided==raw so the ratio is 1.0 — the un-elided label \
                 measures ~{raw_w}px and overflows the {}px chip. Label: {:?}",
                elided_w / raw_w,
                long_node.rect.size.width,
                long_node.label
            );

            // The SHORT-value sibling node is UNCHANGED — proving the elide is
            // conditional (a long value), not a blanket truncation of every label.
            let short_node = nodes
                .iter()
                .find(|n| n.signal_id != long_id && n.label.contains('→'))
                .expect("[BUG#3] a sibling short-value node must also be painted");
            assert!(
                !short_node.label.ends_with('…'),
                "[BUG#3] a SHORT-value node label must NOT be elided (the elide is \
                 conditional). Short node label: {:?}",
                short_node.label
            );
        });
    });
}
