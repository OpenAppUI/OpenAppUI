use openapp_geo::space::{Committed, Point, Rect};
use openapp_platform::{EventResult, Modifiers, MouseButton};
use openapp_widget::{EventCtx, Widget};
use std::{cell::Cell, rc::Rc};

fn release(widget: &dyn Widget, pos: Point<Committed>) -> EventResult {
    let scope = openapp_signals::SignalScope::new();
    let mut interception = openapp_widget::InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
    let result = widget.handle(
        &mut ctx,
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    openapp_signals::SignalRuntime::flush();
    result
}

#[test]
fn chip_and_inline_group_dismiss_use_their_actual_offset_owner() {
    crate::common::on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            for (x, y) in [(0.0, 0.0), (100.0, 200.0)] {
                let mut chip = openapp_widgets::chip("A").removable(true);
                let removed = Rc::new(Cell::new(0));
                let count = removed.clone();
                let _sub = chip
                    .removed()
                    .subscribe(move |_| count.set(count.get() + 1));
                let bounds = Rect::new(x, y, 100.0, 30.0);
                let mut geo = openapp_widgets_testkit::FixtureGeometry::default();
                geo.prepare(&mut chip, bounds);
                assert_eq!(
                    release(&chip, Point::new(x + 85.0, y + 15.0)),
                    EventResult::Handled
                );
                assert_eq!(
                    removed.get(),
                    1,
                    "standalone dismiss must follow committed allocation origin"
                );

                let group =
                    openapp_widgets::chip_group(openapp_signals::Signal::new(vec![String::from(
                        "A",
                    )]))
                    .chip_builder(|label| openapp_widgets::chip(label.clone()).removable(true));
                let removed = Rc::new(Cell::new(0));
                let count = removed.clone();
                let _sub = group
                    .removed()
                    .subscribe(move |_| count.set(count.get() + 1));
                let group = openapp_widgets_testkit::strip_fixture::MountedStrip::new(group);
                group.paint(Rect::<Committed>::new(x, y, 300.0, 60.0));
                let r = group.inspect(|group| group.chip_rects_for_test()[0]);
                let pos = Point::<Committed>::new(
                    x + r.origin.x + r.size.width - 15.0,
                    y + r.origin.y + r.size.height * 0.5,
                );
                group.dispatch(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                assert_eq!(
                    group.dispatch(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE
                        }
                        .build()
                    ),
                    EventResult::Handled
                );
                openapp_signals::SignalRuntime::flush();
                assert_eq!(
                    removed.get(),
                    1,
                    "actual mounted dismiss follows the group offset"
                );
            }
        })
    });
}
