//! Fixtures record callback counts locally, but native geometry comes only
//! from the harness's actual backend observation, read after painting.
#![allow(dead_code)]
use openapp_geo::Rect;
use openapp_paint::{test_support::NativeFillProbe, Color};
use std::{
    cell::{Cell, Ref, RefCell},
    collections::HashMap,
    rc::Rc,
};

#[derive(Clone)]
pub struct NativeRects(Rc<RectState>);
struct RectState {
    probe: NativeFillProbe,
    color: Color,
    clipped: bool,
    calls: Cell<usize>,
    cache: RefCell<Vec<Rect>>,
}
impl NativeRects {
    pub fn new(color: Color, clipped: bool) -> Self {
        Self(Rc::new(RectState {
            probe: NativeFillProbe::default(),
            color,
            clipped,
            calls: Cell::new(0),
            cache: RefCell::new(Vec::new()),
        }))
    }
    pub fn probe(&self) -> NativeFillProbe {
        self.0.probe.clone()
    }
    /// The closed callback records only that it ran; no coordinates escape it.
    pub fn record_call(&self) {
        self.0.calls.set(self.0.calls.get() + 1);
    }
    pub fn borrow(&self) -> Ref<'_, Vec<Rect>> {
        let records = self.0.probe.records();
        let rects: Vec<_> = records
            .iter()
            .filter(|fill| fill.color == self.0.color)
            .map(|fill| {
                if self.0.clipped {
                    fill.clipped_rect()
                        .expect("expected fixture marker is entirely clipped")
                } else {
                    fill.rect
                }
            })
            .collect();
        assert_eq!(rects.len(), self.0.calls.get(), "every callback must issue exactly one actual marker fill; consume records after the tick");
        *self.0.cache.borrow_mut() = rects;
        self.0.cache.borrow()
    }
}

pub struct NativeTaggedRects {
    probe: NativeFillProbe,
    tags: RefCell<Vec<&'static str>>,
    cache: RefCell<HashMap<&'static str, Rect>>,
}
impl Default for NativeTaggedRects {
    fn default() -> Self {
        Self {
            probe: NativeFillProbe::default(),
            tags: RefCell::new(Vec::new()),
            cache: RefCell::new(HashMap::new()),
        }
    }
}
impl NativeTaggedRects {
    pub fn probe(&self) -> NativeFillProbe {
        self.probe.clone()
    }
    pub fn record_call(&self, tag: &'static str) {
        self.tags.borrow_mut().push(tag);
    }
    pub fn borrow(&self) -> Ref<'_, HashMap<&'static str, Rect>> {
        let records = self.probe.records();
        let fills: Vec<_> = records
            .iter()
            .filter(|fill| fill.color == Color::rgb(20, 160, 90))
            .collect();
        let tags = self.tags.borrow();
        assert_eq!(
            fills.len(),
            tags.len(),
            "tagged callback order must match actual backend marker draws"
        );
        let mut cache = self.cache.borrow_mut();
        cache.clear();
        for (tag, fill) in tags.iter().zip(fills) {
            cache.insert(
                *tag,
                fill.clipped_rect()
                    .expect("tagged fixture marker is entirely clipped"),
            );
        }
        drop(cache);
        self.cache.borrow()
    }
}
