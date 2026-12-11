//! Integration tests for the `BoxConstraints` re-export.
//!
//! Verifies the `openapp-layout` re-exported surface produces identical
//! results to `openapp_geo::BoxConstraints` (the canonical home post
//! P0.2). Per the P1.7 card §"Tests required (Phase 1 only)" four
//! tests:
//!
//! - `box_constraints_re_export_round_trips` — re-exported path
//!   produces identical results to `openapp_geo::BoxConstraints`.
//! - `box_constraints_clamps_finite` — well-formed `[10..100]` clamps.
//! - `box_constraints_handles_infinity` — `f32::INFINITY` clamps to
//!   `max`.
//! - `box_constraints_handles_nan` — `f32::NAN` sanitizes to `min`.

use openapp_geo::Size;
use openapp_layout::BoxConstraints;

mod tests {
    use super::*;

    #[test]
    fn box_constraints_re_export_round_trips() {
        // Re-exported path: openapp_layout::BoxConstraints.
        let from_layout = BoxConstraints {
            min: Size {
                width: 10.0,
                height: 10.0,
            },
            max: Size {
                width: 100.0,
                height: 100.0,
            },
        };
        // Direct path: openapp_geo::BoxConstraints.
        let from_geo = openapp_geo::BoxConstraints {
            min: Size {
                width: 10.0,
                height: 10.0,
            },
            max: Size {
                width: 100.0,
                height: 100.0,
            },
        };
        // The re-export is the same type, so these are by-value
        // identical and `constrain` produces identical output for any
        // input.
        let probe = Size {
            width: 50.0,
            height: 200.0,
        };
        assert_eq!(from_layout.constrain(probe), from_geo.constrain(probe));
        let probe2 = Size {
            width: -3.0,
            height: f32::NAN,
        };
        assert_eq!(from_layout.constrain(probe2), from_geo.constrain(probe2));
    }

    #[test]
    fn box_constraints_clamps_finite() {
        let c = BoxConstraints {
            min: Size {
                width: 10.0,
                height: 10.0,
            },
            max: Size {
                width: 100.0,
                height: 100.0,
            },
        };
        // 50 in range → 50.
        assert_eq!(
            c.constrain(Size {
                width: 50.0,
                height: 50.0
            }),
            Size {
                width: 50.0,
                height: 50.0
            }
        );
        // 200 above max → 100.
        assert_eq!(
            c.constrain(Size {
                width: 200.0,
                height: 200.0
            }),
            Size {
                width: 100.0,
                height: 100.0
            }
        );
        // 5 below min → 10.
        assert_eq!(
            c.constrain(Size {
                width: 5.0,
                height: 5.0
            }),
            Size {
                width: 10.0,
                height: 10.0
            }
        );
    }

    #[test]
    fn box_constraints_handles_infinity() {
        let c = BoxConstraints {
            min: Size {
                width: 5.0,
                height: 5.0,
            },
            max: Size {
                width: 100.0,
                height: 50.0,
            },
        };
        // +∞ on width clamps to max width (100).
        let out = c.constrain(Size {
            width: f32::INFINITY,
            height: 25.0,
        });
        assert_eq!(out.width, 100.0);
        assert_eq!(out.height, 25.0);
        // +∞ on height clamps to max height (50).
        let out = c.constrain(Size {
            width: 25.0,
            height: f32::INFINITY,
        });
        assert_eq!(out.width, 25.0);
        assert_eq!(out.height, 50.0);
    }

    #[test]
    fn box_constraints_handles_nan() {
        let c = BoxConstraints {
            min: Size {
                width: 5.0,
                height: 5.0,
            },
            max: Size {
                width: 100.0,
                height: 100.0,
            },
        };
        // NaN sanitizes to 0.0 then clamps up to min (5.0).
        let out = c.constrain(Size {
            width: f32::NAN,
            height: 50.0,
        });
        assert_eq!(out.width, 5.0);
        assert_eq!(out.height, 50.0);
        // Both axes NaN → both clamp to min.
        let out = c.constrain(Size {
            width: f32::NAN,
            height: f32::NAN,
        });
        assert_eq!(out, c.min);
    }
}
