//! `#[derive(ModelRow)]` on a struct whose field names COLLIDE after the derive's
//! PascalCase normalization (`pascal_variant`, openapp-model-derive/src/lib.rs:173-191
//! splits on `_` and drops empty segments, so `_hidden` and `hidden` both become
//! the variant `Hidden`).
//!
//! Both field names are legal Rust and legal struct fields. The derive must
//! reject the pair with a TARGETED diagnostic naming the collision, rather than
//! emitting an enum with two identical variants and letting the user decode a
//! raw `E0428 the name 'Hidden' is defined multiple times` (plus its `E0004`
//! non-exhaustive-match cascade) pointing into generated tokens they cannot see.
//!
//! Same defect shape as `derive_row_raw_ident` — two independent normalizations
//! of one identifier that disagree, with no collision check between them.

use openapp_model::ModelRow;

#[derive(ModelRow)]
struct Collides {
    hidden: u32,
    _hidden: u32,
}

fn main() {}
