//! `#[derive(ModelRow)]` with a malformed `#[column(..)]` field attribute: an
//! unknown key is rejected with a targeted error at the key's own span, naming
//! the keys the attribute accepts.

use openapp_model::ModelRow;

#[derive(ModelRow)]
struct Person {
    #[column(sortabel)]
    name: String,
}

fn main() {}
