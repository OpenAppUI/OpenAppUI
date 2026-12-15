//! Native 4× lifecycle evidence recorder; consumer assertions live in the sweep.
#![forbid(unsafe_code)]
use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{
    Accessible, ChildSlot, OwnSize, PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetApp,
};
use openapp_widgets::{column, container, modal_dialog, tab_panel, text, Styled};
use openapp_widgets_testkit::{on_main, MountSpec};
const SIZE: Size = Size {
    width: 360.0,
    height: 220.0,
};
fn panel(label: &str, color: Color) -> Box<dyn Widget> {
    Box::new(
        container()
            .background(color)
            .body(text(label).accessibility_label(label)),
    )
}
fn tabs(active: Signal<usize>) -> Box<dyn Widget> {
    Box::new(
        tab_panel(active)
            .tab(
                0usize,
                "First",
                panel("FIRST ACTIVE BODY", Color::rgb(246, 206, 128)),
            )
            .tab(
                1usize,
                "Second",
                panel("SECOND ACTIVE BODY", Color::rgb(151, 212, 241)),
            ),
    )
}
fn mount(root: impl FnOnce() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    openapp_widgets_testkit::mount(MountSpec::new(SIZE).scale_factor(4.0), root)
}
fn capture(h: &mut HeadlessHarness<WidgetApp>, name: &str, trace: &openapp_trace::TestSubscriber) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/codex-batch6/w6-03b/frames");
    let dump = openapp_widgets_testkit::dump::dump_with_traces(h, &root.join(name), Some(trace))
        .expect("complete lifecycle frame dump");
    println!("W603_LOOK {name}: {}", dump.directory.display());
}
struct DropHost {
    child: ChildSlot,
    drop: Signal<bool>,
}
impl Renderable for DropHost {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if self.drop.get() {
            if let Some(id) = self.child.id() {
                ctx.queue_drop(id);
            }
        }
    }
}
impl Widget for DropHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.id());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.child.realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
}
#[test]
fn native_four_scale_tab_modal_popup_and_drop_frames() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let trace = openapp_trace::TestSubscriber::install();
        let active = Signal::new(0usize);
        let selected = active.clone();
        let mut h = mount(move || tabs(selected));
        capture(&mut h, "tab-first", trace.subscriber());
        active.set(1);
        h.tick_until_idle();
        capture(&mut h, "tab-second", trace.subscriber());
        drop(h);
        let open = Signal::new(true);
        let mut h = mount(move || {
            Box::new(
                column()
                    .child(tabs(Signal::new(0usize)))
                    .child(modal_dialog(
                        open,
                        panel("MODAL OVER HIDDEN TAB", Color::rgb(169, 218, 172)),
                    )),
            )
        });
        capture(&mut h, "modal-hidden-tab", trace.subscriber());
        drop(h);
        let mut h = mount(|| tabs(Signal::new(0usize)));
        let window = h.window_id();
        let popup = h.app().runtime(window).unwrap().scope_run(|| {
            openapp_widget::Popup::new(panel("POPUP OVER HIDDEN TAB", Color::rgb(217, 180, 230)))
        });
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);
        h.tick_until_idle();
        capture(&mut h, "popup-hidden-tab", trace.subscriber());
        drop(h);
        let drop_child = Signal::new(false);
        let trigger = drop_child.clone();
        let mut h = mount(move || {
            Box::new(DropHost {
                drop: trigger,
                child: ChildSlot::deferred(panel("CHILD BEFORE DROP", Color::rgb(239, 169, 160))),
            })
        });
        let id = h
            .find(openapp_platform::query::Query::label("CHILD BEFORE DROP"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        capture(&mut h, "drop-live", trace.subscriber());
        drop_child.set(true);
        h.tick(); // Parent queues the drop BEFORE its child paint.
        let arena = h.app().runtime(h.window_id()).unwrap().arena();
        println!(
            "W603_LOOK pending child {id:?}: {:?}, inherited {:?}",
            arena.state(id),
            arena.visibility(id)
        );
        drop(arena);
        capture(&mut h, "drop-pending", trace.subscriber());
        h.tick();
        capture(&mut h, "drop-severed", trace.subscriber());
    });
}
