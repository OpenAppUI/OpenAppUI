//! Card `w7-01c` (RED-first) — every event arm has a producer.
//!
//! An arm exists because an event reaches it. The census
//! (support/w701c_event_arm_census.rs) derives the producer set from the source
//! — the variants and field values that the event loop's entries (the winit
//! `ApplicationHandler` impl, the `about_to_wait` drains) and the runtime's
//! `dispatch_*` doors construct, over every host's `cfg` branch — and checks
//! every arm over `UiEvent` / `Key` / `MouseButton` / `ScrollPhase` in
//! openapp-widget and openapp-widgets against it. Every dead arm is red by
//! `file:line` with the producer rule it fails.
//!
//! Two arms with the stage-a keep-out split (the files Codex batches 7 / 8 own;
//! closer w7-01). The census — produced variants, field domains, findings — is
//! written to `target/style-axes-evidence/w7-01c/census.txt` on every run; the
//! control arm (`conf_w701c_census_control`) pins what it must find.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use super::conf_w701a_every_stored_builder_argument_has_a_reader::BATCH_FILES;
use super::w701c_event_arm_census as census;

fn census_with_evidence() -> census::Census {
    let run = census::run();
    let mut text = format!(
        "w7-01c census: {} of {} fns produce, {} variants produced, {} arms, {} dead\nproduced: {}\n",
        run.producers, run.fns, run.produced.len(), run.arms, run.findings.len(),
        run.produced.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    for (variant, who) in &run.producers_of {
        text.push_str(&format!(
            "variant {variant}: {}\n",
            who.iter().cloned().collect::<Vec<_>>().join(" | ")
        ));
    }
    for ((variant, field), domain) in &run.domains {
        let d = match domain {
            census::Domain::Open => "OPEN".to_string(),
            census::Domain::Closed(set) => set.iter().cloned().collect::<Vec<_>>().join(" "),
        };
        text.push_str(&format!("domain {variant}.{field}: {d}\n"));
        for who in run
            .openers
            .get(&(variant.clone(), field.clone()))
            .into_iter()
            .flatten()
        {
            text.push_str(&format!("  opened by {who}\n"));
        }
    }
    for finding in &run.findings {
        text.push_str(&format!("DEAD {}\n", finding.display()));
    }
    let dir = census::root().join("target/style-axes-evidence/w7-01c");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("census.txt"), text).unwrap();
    run
}

fn assert_reached(batch: bool) {
    let run = census_with_evidence();
    assert!(
        run.produced.len() > 15 && run.arms > 300,
        "precondition: the census sees the producers and the arms ({} variants, {} arms)",
        run.produced.len(),
        run.arms
    );
    let dead: Vec<String> = run
        .findings
        .iter()
        .filter(|f| BATCH_FILES.contains(&f.file.as_str()) == batch)
        .map(census::Finding::display)
        .collect();
    assert!(dead.is_empty(),
        "{} event arm(s) no production event can reach — the event loop, the drains and the runtime's dispatch never produce what the arm needs (w7-01c: an arm exists because an event reaches it, or it goes):\n{}",
        dead.len(), dead.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=w7-01c — every arm over UiEvent / Key / MouseButton / ScrollPhase in openapp-widget / openapp-widgets, outside the batch-7/8 files, names a variant and values that the producers (the winit ApplicationHandler entries, the about_to_wait drains, Runtime::dispatch_*; every host's cfg branch) construct; precondition: the census sees > 15 produced variants and > 300 arms
#[test]
fn every_event_arm_has_a_producer() {
    assert_reached(false);
}

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=source-arm; mechanism=w7-01c — the same census over the files Codex batches 7 / 8 edit; closes with w7-01 after those batches land
#[test]
fn every_event_arm_in_the_batch_files_has_a_producer() {
    assert_reached(true);
}
