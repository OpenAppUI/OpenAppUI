//! Repackage one validated TTC member for native decoders that accept only index zero.
//! The existing ttf-parser validates the container; glyph/metric table payloads stay intact.
use ttf_parser::RawFace;

pub(super) fn standalone(bytes: &[u8], index: u32) -> Option<Vec<u8>> {
    let face = RawFace::parse(bytes, index).ok()?;
    let offset_at = 12usize.checked_add((index as usize).checked_mul(4)?)?;
    let at = u32::from_be_bytes(
        bytes
            .get(offset_at..offset_at.checked_add(4)?)?
            .try_into()
            .ok()?,
    ) as usize;
    let mut out = bytes.get(at..at.checked_add(12)?)?.to_vec();
    let directory_len =
        12usize.checked_add(usize::from(face.table_records.len()).checked_mul(16)?)?;
    out.resize(directory_len, 0);
    // Invalid overlapping table claims must not amplify input into an
    // unbounded allocation. A real member fits within its collection plus
    // this directory and at most three padding bytes per table.
    let max_len = bytes
        .len()
        .checked_add(directory_len)?
        .checked_add(usize::from(face.table_records.len()).checked_mul(3)?)?;
    let mut head = None;
    for (number, record) in face.table_records.into_iter().enumerate() {
        let start = record.offset as usize;
        let data = bytes.get(start..start.checked_add(record.length as usize)?)?;
        let offset = u32::try_from(out.len()).ok()?;
        let end = out.len().checked_add(data.len())?;
        let padded = end.checked_add(3)? & !3;
        u32::try_from(padded).ok()?;
        if padded > max_len {
            return None;
        }
        out.extend_from_slice(data);
        out.resize(padded, 0);
        let entry = 12 + number * 16;
        out[entry..entry + 4].copy_from_slice(&record.tag.to_bytes());
        out[entry + 4..entry + 8].copy_from_slice(&record.check_sum.to_be_bytes());
        out[entry + 8..entry + 12].copy_from_slice(&offset.to_be_bytes());
        out[entry + 12..entry + 16].copy_from_slice(&record.length.to_be_bytes());
        if record.tag.to_bytes() == *b"head" {
            if data.len() < 12 {
                return None;
            }
            head = Some(offset as usize + 8);
        }
    }
    // OpenType head.checksumAdjustment is ignored in a TTC but required once
    // its member becomes a standalone SFNT: zero it, sum, then subtract.
    let head = head?;
    out[head..head + 4].fill(0);
    let sum = out.chunks_exact(4).fold(0u32, |sum, bytes| {
        sum.wrapping_add(u32::from_be_bytes(
            bytes.try_into().expect("four-byte checksum word"),
        ))
    });
    out[head..head + 4].copy_from_slice(&0xb1b0_afbau32.wrapping_sub(sum).to_be_bytes());
    Some(out)
}
