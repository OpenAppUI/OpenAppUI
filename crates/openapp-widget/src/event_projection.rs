//! Private exhaustive event reconstruction at an actual coordinate crossing.
//! This is deliberately not a public arbitrary-space conversion API.
use openapp_geo::space::Point;
use openapp_platform::UiEvent;

pub(crate) fn map_positions<S, T>(
    event: &UiEvent<S>,
    mut convert: impl FnMut(Point<S>) -> Point<T>,
) -> UiEvent<T> {
    match event {
        UiEvent::MouseDown {
            pos,
            button,
            modifiers,
            click_count,
        } => UiEvent::MouseDown {
            pos: convert(*pos),
            button: *button,
            modifiers: *modifiers,
            click_count: *click_count,
        },
        UiEvent::MouseUp {
            pos,
            button,
            modifiers,
        } => UiEvent::MouseUp {
            pos: convert(*pos),
            button: *button,
            modifiers: *modifiers,
        },
        UiEvent::MouseMove { pos, modifiers } => UiEvent::MouseMove {
            pos: convert(*pos),
            modifiers: *modifiers,
        },
        UiEvent::Scroll {
            pos,
            delta_x,
            delta_y,
            modifiers,
            phase,
        } => UiEvent::Scroll {
            pos: convert(*pos),
            delta_x: *delta_x,
            delta_y: *delta_y,
            modifiers: *modifiers,
            phase: *phase,
        },
        UiEvent::Magnify {
            pos,
            delta,
            modifiers,
        } => UiEvent::Magnify {
            pos: convert(*pos),
            delta: *delta,
            modifiers: *modifiers,
        },
        UiEvent::Rotate {
            pos,
            delta,
            modifiers,
            phase,
        } => UiEvent::Rotate {
            pos: convert(*pos),
            delta: *delta,
            modifiers: *modifiers,
            phase: *phase,
        },
        UiEvent::FileHovered { paths, pos } => UiEvent::FileHovered {
            paths: paths.clone(),
            pos: convert(*pos),
        },
        UiEvent::FileDrop { paths, pos } => UiEvent::FileDrop {
            paths: paths.clone(),
            pos: convert(*pos),
        },
        UiEvent::InternalDragStarted {
            source,
            payload_type_id,
            pos,
        } => UiEvent::InternalDragStarted {
            source: *source,
            payload_type_id: *payload_type_id,
            pos: convert(*pos),
        },
        UiEvent::InternalDragOver {
            pos,
            payload_type_id,
        } => UiEvent::InternalDragOver {
            pos: convert(*pos),
            payload_type_id: *payload_type_id,
        },
        UiEvent::InternalDrop {
            source,
            payload_type_id,
            pos,
        } => UiEvent::InternalDrop {
            source: *source,
            payload_type_id: *payload_type_id,
            pos: convert(*pos),
        },
        UiEvent::ModifiersChanged { modifiers } => UiEvent::ModifiersChanged {
            modifiers: *modifiers,
        },
        UiEvent::MouseEnter => UiEvent::MouseEnter,
        UiEvent::MouseLeave => UiEvent::MouseLeave,
        UiEvent::PointerCancelled => UiEvent::PointerCancelled,
        UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
        } => UiEvent::KeyDown {
            key: key.clone(),
            modifiers: *modifiers,
            repeat: *repeat,
        },
        UiEvent::KeyUp { key, modifiers } => UiEvent::KeyUp {
            key: key.clone(),
            modifiers: *modifiers,
        },
        UiEvent::TextInput { text } => UiEvent::TextInput { text: text.clone() },
        UiEvent::ImeComposition { preedit, cursor } => UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: *cursor,
        },
        UiEvent::ImeCommit { text } => UiEvent::ImeCommit { text: text.clone() },
        UiEvent::ImeCompositionTruncated {
            original_len,
            truncated_len,
        } => UiEvent::ImeCompositionTruncated {
            original_len: *original_len,
            truncated_len: *truncated_len,
        },
        UiEvent::ImeDisabled => UiEvent::ImeDisabled,
        UiEvent::ImeModelCommitted => UiEvent::ImeModelCommitted,
        UiEvent::ImeModelPreeditChanged => UiEvent::ImeModelPreeditChanged,
        UiEvent::Resize { new_size } => UiEvent::Resize {
            new_size: *new_size,
        },
        UiEvent::FocusGained => UiEvent::FocusGained,
        UiEvent::FocusLost => UiEvent::FocusLost,
        UiEvent::FileHoveredCancelled => UiEvent::FileHoveredCancelled,
        UiEvent::InternalDragCancelled => UiEvent::InternalDragCancelled,
        // UiEvent is exhaustive: a new variant is a compile error here, so it
        // joins this reconstruction and its census before delivery; never
        // copy an unknown window-valued payload into a committed/local event.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::space::{Committed, Local, Window};
    use openapp_platform::{Modifiers, MouseButton};

    #[test]
    fn actual_committed_localize_preserves_metadata_and_subtracts_one_origin() {
        crate::runtime::tests_support::on_main(|| {
            let geometry = crate::GeometryBounds::default();
            geometry.bind(
                openapp_signals::Signal::new(Some(openapp_geo::space::Rect::<Committed>::new(
                    10.0, 20.0, 80.0, 60.0,
                )))
                .read_only(),
            );
            let event: UiEvent<Committed> = openapp_platform::input_recipe::MouseDown {
                pos: Point::new(17.0, 29.0),
                button: MouseButton::Right,
                modifiers: Modifiers::NONE,
                click_count: 3,
            }
            .build();
            let local: UiEvent<Local> = geometry.localize(&event);
            match local {
                UiEvent::MouseDown {
                    pos,
                    button,
                    click_count,
                    ..
                } => {
                    assert_eq!(pos, Point::new(7.0, 9.0));
                    assert_eq!(button, MouseButton::Right);
                    assert_eq!(click_count, 3);
                    assert!(geometry.local().unwrap().contains(pos));
                    assert_eq!(geometry.to_committed(pos), Point::new(17.0, 29.0));
                }
                other => panic!("unexpected localized variant: {other:?}"),
            }
            let key: UiEvent<Committed> = openapp_platform::input_recipe::TextInput {
                text: "確定".into(),
            }
            .build();
            assert!(
                matches!(geometry.localize(&key), UiEvent::TextInput { text } if text == "確定")
            );
        });
    }

    #[test]
    fn private_projection_converts_once_and_preserves_nonspatial_payloads() {
        let input: UiEvent<Window> = UiEvent::Scroll {
            pos: Point::new(3.0, 5.0),
            delta_x: -2.5,
            delta_y: 8.5,
            modifiers: Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        };
        let mut calls = 0;
        let output: UiEvent<Committed> = map_positions(&input, |point| {
            calls += 1;
            Point::new(point.x + 10.0, point.y + 20.0)
        });
        assert_eq!(calls, 1);
        match output {
            UiEvent::Scroll {
                pos,
                delta_x,
                delta_y,
                phase,
                ..
            } => {
                assert_eq!(pos, Point::new(13.0, 25.0));
                assert_eq!(delta_x, -2.5);
                assert_eq!(delta_y, 8.5);
                assert_eq!(phase, openapp_platform::ScrollPhase::Moved);
            }
            other => panic!("wrong projection: {other:?}"),
        }
        let input: UiEvent<Committed> = UiEvent::ImeComposition {
            preedit: "候補".into(),
            cursor: Some((0, 3)),
        };
        let output: UiEvent<Local> = map_positions(&input, |_| {
            panic!("nonspatial payload must not ask for coordinates")
        });
        assert!(
            matches!(output, UiEvent::ImeComposition { preedit, cursor } if preedit == "候補" && cursor == Some((0, 3)))
        );
    }

    #[test]
    fn visual_rect_reads_current_bound_direction_without_preparation() {
        crate::runtime::tests_support::on_main(|| {
            let geometry = crate::GeometryBounds::default();
            let bounds = openapp_signals::Signal::new(Some(
                openapp_geo::space::Rect::<Committed>::new(50.0, 60.0, 100.0, 80.0),
            ));
            let direction = openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr);
            crate::GeometryMount::bounds(&geometry).bind(crate::GeometryBinding::detached(
                bounds.read_only(),
                direction.read_only(),
            ));
            let local = openapp_geo::space::Rect::<Local>::new(7.0, 11.0, 20.0, 13.0);
            assert_eq!(
                geometry.visual(geometry.local().unwrap(), local),
                openapp_geo::space::Rect::new(7.0, 11.0, 20.0, 13.0)
            );
            direction.set(openapp_geo::LayoutDirection::Rtl);
            assert_eq!(
                geometry.visual(geometry.local().unwrap(), local),
                openapp_geo::space::Rect::new(73.0, 11.0, 20.0, 13.0)
            );
        });
    }
}
