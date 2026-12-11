//! `TranslationArgs::set_number` takes every primitive number an app counts
//! with, and its bound is nameable from the umbrella.
//!
//! The defect this pins: the sealed bound was implemented for `i64`, `u64` and
//! `f64` only, so `set_number("n", items.len())`, an `i32` and a bare integer
//! literal (which defaults to `i32`) did not compile — and the bound itself was
//! absent from the umbrella, so generic app code could not name it.
//!
//! Invariant: a value of any primitive integer or float type sets the same
//! argument as the widest type of its family (signed → `i64`, unsigned →
//! `u64`, float → `f64`).

use openapp_i18n::TranslationArgs;

fn arg(f: impl FnOnce(&mut TranslationArgs)) -> TranslationArgs {
    let mut args = TranslationArgs::new();
    f(&mut args);
    args
}

#[test]
fn every_primitive_integer_and_float_sets_a_number() {
    let items = ["a", "b", "c"];
    let unsigned = arg(|a| {
        a.set_number("n", 3_u64);
    });
    for (what, got) in [
        (
            "usize (a len)",
            arg(|a| {
                a.set_number("n", items.len());
            }),
        ),
        (
            "u8",
            arg(|a| {
                a.set_number("n", 3_u8);
            }),
        ),
        (
            "u16",
            arg(|a| {
                a.set_number("n", 3_u16);
            }),
        ),
        (
            "u32",
            arg(|a| {
                a.set_number("n", 3_u32);
            }),
        ),
    ] {
        assert_eq!(got, unsigned, "{what} sets the unsigned number argument");
    }

    let signed = arg(|a| {
        a.set_number("n", -3_i64);
    });
    for (what, got) in [
        (
            "integer literal",
            arg(|a| {
                a.set_number("n", -3);
            }),
        ),
        (
            "i8",
            arg(|a| {
                a.set_number("n", -3_i8);
            }),
        ),
        (
            "i16",
            arg(|a| {
                a.set_number("n", -3_i16);
            }),
        ),
        (
            "i32",
            arg(|a| {
                a.set_number("n", -3_i32);
            }),
        ),
        (
            "isize",
            arg(|a| {
                a.set_number("n", -3_isize);
            }),
        ),
    ] {
        assert_eq!(got, signed, "{what} sets the signed number argument");
    }

    let float = arg(|a| {
        a.set_number("n", 1.5_f64);
    });
    assert_eq!(
        arg(|a| {
            a.set_number("n", 1.5_f32);
        }),
        float,
        "f32 sets the float argument"
    );
    assert_eq!(
        arg(|a| {
            a.set_number("n", 1.5);
        }),
        float,
        "a float literal sets the float argument"
    );
}

#[test]
fn the_bound_is_named_on_the_umbrella() {
    let api = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt"),
    )
    .expect("read the umbrella API baseline");
    assert!(
        api.lines()
            .any(|l| l.starts_with("openapp::ArgNumber: trait")),
        "`openapp::ArgNumber` (the bound of set_number) must be nameable on the umbrella"
    );
    let set_number = api
        .lines()
        .find(|l| l.starts_with("openapp::TranslationArgs::set_number:"))
        .expect("set_number is on the umbrella");
    assert!(
        set_number.contains("impl openapp::ArgNumber"),
        "set_number's bound must print as the umbrella path, got: {set_number}"
    );
}
