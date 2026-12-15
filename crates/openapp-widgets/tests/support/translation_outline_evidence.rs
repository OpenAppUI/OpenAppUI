//! Opt-in evidence only. No value produced here participates in the oracle.
use super::StockCapture;
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
fn hash(bytes: &[u8]) -> Result<String, String> {
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("hash stdin unavailable")?
        .write_all(bytes)
        .map_err(|e| e.to_string())?;
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("evidence SHA-256 failed".into());
    }
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    let digest = text
        .split_whitespace()
        .next()
        .ok_or("empty evidence digest")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("malformed evidence SHA-256".into());
    }
    Ok(digest.to_owned())
}

fn leg(root: &Path, capture: &StockCapture) -> Result<serde_json::Value, String> {
    let frame = &capture.frame;
    if frame.actual.len() != frame.omitted.len() || frame.canonical.len() != frame.omitted.len() {
        return Err("evidence frame lengths differ".into());
    }
    let delta = |pixels: &[u8]| {
        pixels
            .iter()
            .zip(&frame.omitted)
            .flat_map(|(a, b)| (i16::from(*a) - i16::from(*b)).to_le_bytes())
            .collect::<Vec<_>>()
    };
    let actual_delta = delta(&frame.actual);
    let canonical_delta = delta(&frame.canonical);
    if actual_delta != canonical_delta {
        return Err("evidence actual/canonical signed component deltas differ".into());
    }
    let nonzero_channels = actual_delta
        .chunks_exact(2)
        .filter(|pair| pair[0] != 0 || pair[1] != 0)
        .count();
    let key = format!("{:?}-{}", capture.recipe, capture.evidence_placement);
    // Labels only; they never select an oracle branch or expected geometry.
    if !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err("unsafe evidence label".into());
    }
    let first = root.join(&key);
    let save = match std::fs::create_dir(&first) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error.to_string()),
    };
    let mut files = Vec::new();
    for (name, bytes) in [
        ("actual", &frame.actual),
        ("omitted", &frame.omitted),
        ("canonical", &frame.canonical),
    ] {
        let digest = hash(bytes)?;
        let mut entry = serde_json::json!({"kind":name,"raw_sha256":digest,"bytes":bytes.len()});
        if save {
            let raw = first.join(format!("{name}.rgba"));
            let png = first.join(format!("{name}.png"));
            std::fs::write(&raw, bytes).map_err(|e| e.to_string())?;
            {
                let __w606_input_0 = &png;
                let __w606_input_1 = frame.size;
                let __w606_input_2 = bytes;
                let path: &Path = __w606_input_0;
                let size: (u32, u32) = __w606_input_1;
                let bytes: &[u8] = __w606_input_2;
                openapp_paint::test_support::golden::write_png(path, size.0, size.1, bytes)
                    .map_err(|e| e.to_string())
            }?;
            entry["raw_path"] = serde_json::json!(raw);
            entry["png_path"] = serde_json::json!(png);
            entry["png_sha256"] =
                serde_json::json!(hash(&std::fs::read(&png).map_err(|e| e.to_string())?)?);
        }
        files.push(entry);
    }
    if save {
        std::fs::write(first.join("component.delta.i16le"), &actual_delta)
            .map_err(|e| e.to_string())?;
    }
    Ok(
        serde_json::json!({"recipe":format!("{:?}",capture.recipe),"placement":capture.evidence_placement,
        "owner":format!("{:?}",capture.owner),"owner_identity":format!("{:?}",capture.identity),
        "committed_owner":format!("{:?}",capture.committed_owner),"native_owner":format!("{:?}",capture.native_owner),
        "size":frame.size,"wash_present":capture.wash_present,"component_clipped":frame.component_clipped,
        "submissions":format!("{:?}",frame.submitted),"raw_states":frame.raw_states,
        "relevant_ink":format!("{:?}",frame.relevant_ink),
        "actual_equals_canonical":frame.actual==frame.canonical,"component_delta_equal":true,
        "signed_delta_sha256":hash(&actual_delta)?,"nonzero_component_channels":nonzero_channels,
        "first_placement_images":save,"files":files}),
    )
}
pub(super) fn record(
    a: &StockCapture,
    b: &StockCapture,
    verdict: &Result<(), String>,
) -> Result<(), String> {
    let Some(path) = std::env::var_os("OPENAPP_RECONCILE_OUTLINE_EVIDENCE") else {
        return Ok(());
    };
    let root = std::path::PathBuf::from(path);
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let record = serde_json::json!({"schema":1,"sequence":sequence,
        "comparison":match verdict {Ok(())=>"pass",Err(_)=>"fail"},"error":verdict.as_ref().err(),
        "origin":leg(&root,a)?,"placed":leg(&root,b)?});
    let path = root.join(format!("checkpoint-{sequence:05}.json"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
