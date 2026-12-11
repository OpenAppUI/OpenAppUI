//! Real continuous native field reads retain the same accepted MAX owner.
#[cfg(test)]
mod tests {
    use crate::rich_doc_area::preedit_cache::PreeditPublication;
    use openapp_geo::{
        space::{Local, Rect},
        Size,
    };
    use openapp_paint::{Color, Paint};
    use openapp_platform::{UiEvent, WindowId};
    use openapp_text::{
        Affinity, BytePos, DocCaret, DocFieldKind, DocObjectRenderer, DocSelection, DocTextEdit,
        ObjectMeasureCtx, ResolvedDocAddress, RichDocModel, RunEdit, SharedRichDocModel,
    };
    use openapp_widget::{Styled as _, WidgetApp};
    use std::{
        any::{Any, TypeId},
        cell::Cell,
        rc::Rc,
    };
    const GREEN: Color = Color::rgb(15, 140, 50);
    struct Marker;
    struct Renderer(Rc<Cell<usize>>);
    impl DocObjectRenderer for Renderer {
        fn layout_key(&self) -> (TypeId, u64) {
            (TypeId::of::<Self>(), u64::MAX)
        }
        fn measure(&self, payload: &dyn Any, _: &ObjectMeasureCtx) -> Size {
            assert!(
                payload.is::<Marker>(),
                "native field never reaches opaque measure"
            );
            self.0.set(self.0.get() + 1);
            Size {
                width: 20.0,
                height: 20.0,
            }
        }
        fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
            assert!(payload.is::<Marker>());
            Some(0.0)
        }
        fn describe(&self, payload: &dyn Any) -> String {
            assert!(payload.is::<Marker>());
            "marker".into()
        }
        fn paint(
            &self,
            payload: &dyn Any,
            ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            bounds: Rect<Local>,
        ) {
            assert!(payload.is::<Marker>());
            ctx.painter
                .fill_rect(bounds, &Paint::Solid(Color::rgb(25, 50, 210)));
        }
    }
    #[test]
    fn continuous_native_field_queries_keep_same_max_owner_and_actual_question_ink() {
        openapp_widgets_testkit::on_main(|| {
            openapp_text::install_default_text_model_registry_factory();
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "before ");
            let start = model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret::start(),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let at = model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block: 0,
                        pos: BytePos(7),
                    },
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let (after, field_id) = model
                .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
                .unwrap();
            let (after, _) = model
                .insert_object_selection(after, Rc::new(Marker))
                .unwrap();
            let end = model
                .edit_text(after, DocTextEdit::Insert(" tail"))
                .unwrap();
            assert_eq!(
                model.edit_runs(
                    DocSelection::new(end.caret).with_anchor(Some(start)),
                    RunEdit::Color(Some(GREEN))
                ),
                Some(true)
            );
            let original = model.full_text();
            let field_payload = model.object_at_address(at).unwrap().1;
            let block = model.block(0).id();
            let shared = SharedRichDocModel::new(model);
            let revision = shared.revision();
            let measures = Rc::new(Cell::new(0));
            let area = crate::rich_doc_area_shared(shared.clone())
                .font_size(36.0)
                .paged(false)
                .object_renderer(Renderer(measures.clone()));
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 900.0,
                height: 500.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            for _ in 0..3 {
                h.tick();
            }
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            h.tick_until_idle();
            let selected = handle.edit_state();
            let marked = "é ".to_owned();
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: marked.clone(),
                cursor: Some((marked.len(), marked.len())),
            });
            h.tick_until_idle();
            let wrap = handle.preedit_wrap_width(handle.layout_bounds.get().unwrap().size.width);
            let PreeditPublication::Accepted {
                prepared: before, ..
            } = handle.current_preedit_read(wrap)
            else {
                panic!("actual accepted continuous field composition")
            };
            assert_eq!(before.shaped.text_byte_len(), original.len() + marked.len());
            assert_eq!(before.shaped.placeholder_rects().len(), 2);
            assert!(
                measures.get() > 0,
                "ordinary MAX renderer actually participates in the native request"
            );
            let measured = measures.get();
            let fragments = handle.block_rects(block);
            assert_eq!(fragments.len(), 1);
            assert_eq!(
                measures.get(),
                measured,
                "pure continuous block query must not remeasure or replace the accepted MAX source"
            );
            let PreeditPublication::Accepted {
                prepared: after, ..
            } = handle.current_preedit_read(wrap)
            else {
                panic!("pure continuous query preserves current native admission")
            };
            assert!(Rc::ptr_eq(&before, &after));
            let ax = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree();
            let field = &ax
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == accesskit::Role::TextRun && node.value() == Some("?")
                })
                .expect("actual isolated no-print-context native field")
                .1;
            assert_eq!(field.character_lengths(), &[1]);
            assert_eq!(
                field.description(),
                Some("Page information unavailable in this view")
            );
            let bounds = field.bounds().expect(
                "same current native field geometry remains admitted after the public query",
            );
            let frame = h.snapshot();
            let width = frame.width() as usize;
            let mut ink = 0;
            for y in (bounds.y0.ceil() as usize + 2)..(bounds.y1.floor() as usize).saturating_sub(2)
            {
                for x in
                    (bounds.x0.ceil() as usize + 2)..(bounds.x1.floor() as usize).saturating_sub(2)
                {
                    let rgba = &frame.rgba()[4 * (y * width + x)..4 * (y * width + x) + 4];
                    if rgba
                        .iter()
                        .copied()
                        .zip([GREEN.r(), GREEN.g(), GREEN.b(), 255])
                        .all(|(a, b)| a.abs_diff(b) <= 6)
                    {
                        ink += 1;
                    }
                }
            }
            assert!(
                ink > 8,
                "actual continuous semantic field keeps its native source-colored question glyph"
            );
            assert_eq!(measures.get(), measured);
            assert_eq!(shared.revision(), revision);
            assert_eq!(shared.borrow_untracked().full_text(), original);
            openapp_widgets_testkit::dump(&mut h, "f6b-native-continuous-field-query-owner")
                .unwrap();
            h.dispatch_event(&UiEvent::ImeCommit { text: marked });
            h.tick_until_idle();
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), selected);
            assert!(!handle.undo());
            let (id, payload) = shared.borrow_untracked().object_at_address(at).unwrap();
            assert_eq!(id, field_id);
            assert!(Rc::ptr_eq(&payload, &field_payload));
            assert_eq!(shared.borrow_untracked().full_text(), original);
        });
    }
}
