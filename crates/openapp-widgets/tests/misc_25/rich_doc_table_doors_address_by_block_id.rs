//! Every table door on `RichDocAreaHandle` addresses its table one way, by the
//! `BlockId` that `insert_table` returns: no door takes a block index, none
//! acts on an implicit "current" table, the live cell reports its table by id,
//! and setting cell properties has one spelling.

use crate::public_baseline::lines;

#[test]
fn every_table_door_takes_the_table_block_id() {
    let mut failures = Vec::new();
    for line in lines()
        .iter()
        .filter(|line| line.starts_with("openapp::RichDocAreaHandle::"))
    {
        let name = line
            .trim_start_matches("openapp::RichDocAreaHandle::")
            .split(':')
            .next()
            .unwrap_or_default();
        let table_door = name.contains("table") || name.contains("cell");
        if table_door && (line.contains("block: usize") || line.contains("index: usize")) {
            failures.push(format!("{name} addresses its table by block index: {line}"));
        }
        if name == "set_table_cell_props" {
            failures.push(format!(
                "a second spelling of set_table_cell_properties: {line}"
            ));
        }
        if name == "set_table_header_rows" && !line.contains("table: openapp::BlockId") {
            failures.push(format!(
                "set_table_header_rows acts on an implicit table: {line}"
            ));
        }
        if (name == "active_cell" || name == "active_cell_signal")
            && !line.contains("(openapp::BlockId, openapp::CellAddr)")
        {
            failures.push(format!("{name} reports its table by block index: {line}"));
        }
    }
    assert!(
        failures.is_empty(),
        "table doors mix addressing:\n{}",
        failures.join("\n")
    );
}
