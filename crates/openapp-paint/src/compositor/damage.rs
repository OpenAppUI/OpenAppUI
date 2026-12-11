//! Conservative physical-pixel damage and ordered backdrop dependencies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl Region {
    pub fn full(size: (u32, u32)) -> Self {
        Self {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        }
    }
    pub fn empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
    pub fn area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
    pub fn union(self, other: Self) -> Self {
        if self.empty() {
            return other;
        }
        if other.empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width)
                .min(other.x + other.width)
                .saturating_sub(x),
            height: (self.y + self.height)
                .min(other.y + other.height)
                .saturating_sub(y),
        }
    }
    pub fn expand(self, radius: u32, size: (u32, u32)) -> Self {
        if self.empty() {
            return self;
        }
        let x = self.x.saturating_sub(radius);
        let y = self.y.saturating_sub(radius);
        Self {
            x,
            y,
            width: self
                .x
                .saturating_add(self.width)
                .saturating_add(radius)
                .min(size.0)
                .saturating_sub(x),
            height: self
                .y
                .saturating_add(self.height)
                .saturating_add(radius)
                .min(size.1)
                .saturating_sub(y),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Filter {
    pub output: Region,
    pub radius: u32,
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Dependency {
    Begin {
        opacity: f32,
        material: Option<Filter>,
    },
    Viewport {
        id: u64,
        output: Region,
    },
    Material(Filter),
    End,
}
pub(super) struct Damage {
    pub output: Region,
    pub work: Region,
}
pub(super) fn propagate(ops: &[Dependency], changed: &[u64], size: (u32, u32)) -> Damage {
    let mut current = Region::default();
    let mut stack = Vec::new();
    let mut support = 0u32;
    let filtered = |damage: Region, filter: Filter| {
        damage.expand(filter.radius, size).intersect(filter.output)
    };
    for op in ops {
        match *op {
            Dependency::Begin { opacity, material } => {
                let root = material.map_or(Region::default(), |f| {
                    support = support.saturating_add(f.radius);
                    filtered(current, f)
                });
                stack.push((current, opacity));
                current = root;
            }
            Dependency::Viewport { id, output } if changed.contains(&id) => {
                current = current.union(output)
            }
            Dependency::Material(filter) => {
                support = support.saturating_add(filter.radius);
                current = current.union(filtered(current, filter));
            }
            Dependency::End => {
                let (parent, opacity) = stack.pop().expect("validated groups");
                current = if opacity > 0. {
                    parent.union(current)
                } else {
                    parent
                };
            }
            _ => (),
        }
    }
    // Reconstruct earlier content in an expanded workspace. Only output damage
    // is copied back: no filter ever samples the previous retained final frame.
    Damage {
        output: current,
        work: current.expand(support, size),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chained_filters_and_group_scope_expand_damage() {
        let a = Region {
            x: 30,
            y: 30,
            width: 4,
            height: 4,
        };
        let f = Filter {
            output: Region::full((100, 100)),
            radius: 6,
        };
        let ops = [
            Dependency::Viewport { id: 1, output: a },
            Dependency::Material(f),
            Dependency::Begin {
                opacity: 0.5,
                material: Some(f),
            },
            Dependency::End,
        ];
        let d = propagate(&ops, &[1], (100, 100));
        assert_eq!(d.output, a.expand(12, (100, 100)));
        assert_eq!(d.work, a.expand(24, (100, 100)));
        let ops = [
            Dependency::Viewport { id: 1, output: a },
            Dependency::Begin {
                opacity: 1.,
                material: None,
            },
            Dependency::Material(f),
            Dependency::End,
        ];
        assert_eq!(propagate(&ops, &[1], (100, 100)).output, a);
    }
    #[test]
    fn invisible_group_and_unrelated_request_have_no_output_damage() {
        let ops = [
            Dependency::Begin {
                opacity: 0.,
                material: None,
            },
            Dependency::Viewport {
                id: 1,
                output: Region::full((10, 10)),
            },
            Dependency::End,
        ];
        assert!(propagate(&ops, &[1], (10, 10)).output.empty());
        assert!(propagate(&ops, &[99], (10, 10)).work.empty());
    }
}
