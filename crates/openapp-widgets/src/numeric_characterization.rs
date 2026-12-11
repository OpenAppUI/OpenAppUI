//! Shared pre-migration behavior witnesses, expanded inside each control module.
macro_rules! numeric_characterization {
    ($make:expr) => {
        #[test]
        fn numeric_invalid_domain_has_shared_fallback() {
            crate::test_worker::on_main(|| {
                for (min, max) in [(f32::NAN, 7.0), (4.0, f32::INFINITY)] {
                    let c = ($make)().range(min, max);
                    assert_eq!((c.min, c.max), (0.0, 1.0));
                }
            });
        }
        #[test]
        fn numeric_extreme_finite_domain_has_finite_fraction() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(f32::MIN, f32::MAX);
                assert_eq!(c.fraction_of(0.0), 0.5);
                assert_eq!(c.fraction_of(f32::MAX), 1.0);
            });
        }
        #[test]
        fn numeric_domain_endpoints_and_clamping() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(-2.0, 8.0);
                assert_eq!(c.clamp_quantize(-100.0), -2.0);
                assert_eq!(c.clamp_quantize(100.0), 8.0);
                assert_eq!(c.clamp_quantize(3.0), 3.0);
            });
        }
        #[test]
        fn numeric_step_is_anchored_at_minimum() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(1.0, 10.0).step(2.0);
                assert_eq!(c.clamp_quantize(2.0), 3.0);
                assert_eq!(c.clamp_quantize(9.9), 9.0);
                assert_eq!(c.clamp_quantize(10.0), 10.0);
                assert_eq!(c.clamp_quantize(4.1), 5.0);
            });
        }
        #[test]
        fn numeric_invalid_steps_remain_continuous() {
            crate::test_worker::on_main(|| {
                for step in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                    let c = ($make)().range(0.0, 10.0).step(step);
                    assert_eq!(c.clamp_quantize(3.25), 3.25);
                }
            });
        }
        #[test]
        fn numeric_nonfinite_raw_values_are_total() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(-2.0, 8.0);
                assert_eq!(c.clamp_quantize(f32::NAN), -2.0);
                assert_eq!(c.clamp_quantize(f32::NEG_INFINITY), -2.0);
                assert_eq!(c.clamp_quantize(f32::INFINITY), 8.0);
            });
        }
        #[test]
        fn numeric_reversed_and_degenerate_domains() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(8.0, -2.0);
                assert_eq!(c.clamp_quantize(100.0), 8.0);
                let c = ($make)().range(4.0, 4.0);
                assert_eq!(c.clamp_quantize(-10.0), 4.0);
                assert_eq!(c.fraction_of(4.0), 0.0);
            });
        }
        #[test]
        fn numeric_fraction_endpoints_midpoint_and_poisoned_value() {
            crate::test_worker::on_main(|| {
                let c = ($make)().range(-2.0, 8.0);
                assert_eq!(c.fraction_of(-2.0), 0.0);
                assert_eq!(c.fraction_of(3.0), 0.5);
                assert_eq!(c.fraction_of(8.0), 1.0);
                assert_eq!(c.fraction_of(f32::NAN), 0.0);
            });
        }
    };
}
pub(crate) use numeric_characterization;
