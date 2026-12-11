//! Occlusion is a lifecycle state, not a failed drawable allocation.
use super::FrameOutcome;

pub(super) enum Acquisition {
    Ready(wgpu::SurfaceTexture),
    Deferred(FrameOutcome),
}

pub(super) fn acquired(
    result: wgpu::CurrentSurfaceTexture,
    retries: &mut u32,
    configured: &mut bool,
    recreate: &mut bool,
) -> Result<Acquisition, String> {
    use wgpu::CurrentSurfaceTexture as Status;
    let reason = match result {
        Status::Suboptimal(texture) => {
            *configured = false;
            *retries = 0;
            return Ok(Acquisition::Ready(texture));
        }
        Status::Success(texture) => {
            *retries = 0;
            return Ok(Acquisition::Ready(texture));
        }
        Status::Occluded => {
            // macOS can report this before the first visible frame, while
            // minimized, or while another window covers us. Visibility events
            // restart drawing; never exhaust the failure budget while hidden.
            *retries = 0;
            log::debug!("Metal surface occluded; waiting for visibility");
            return Ok(Acquisition::Deferred(FrameOutcome::Suspended));
        }
        Status::Lost => {
            *recreate = true;
            "Lost"
        }
        Status::Outdated => {
            *configured = false;
            "Outdated"
        }
        Status::Timeout => "Timeout",
        other => return Err(format!("Metal surface acquisition: {other:?}")),
    };
    *retries += 1;
    if *retries > 120 {
        return Err(format!(
            "Metal surface acquisition failed after 120 retries; last status: {reason}"
        ));
    }
    log::debug!("Metal surface acquisition retry {retries}: {reason}");
    Ok(Acquisition::Deferred(FrameOutcome::Retry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::CurrentSurfaceTexture as Status;

    #[test]
    fn occlusion_never_exhausts_retries_or_reconfigures_surface() {
        let (mut retries, mut configured, mut recreate) = (119, true, false);
        for _ in 0..1000 {
            assert!(matches!(
                acquired(
                    Status::Occluded,
                    &mut retries,
                    &mut configured,
                    &mut recreate
                ),
                Ok(Acquisition::Deferred(FrameOutcome::Suspended))
            ));
        }
        assert_eq!(retries, 0);
        assert!(configured);
        assert!(!recreate);
        assert!(matches!(
            acquired(
                Status::Timeout,
                &mut retries,
                &mut configured,
                &mut recreate
            ),
            Ok(Acquisition::Deferred(FrameOutcome::Retry))
        ));
        assert_eq!(retries, 1);
    }

    #[test]
    fn actual_failures_are_bounded_and_report_the_last_status() {
        let (mut retries, mut configured, mut recreate) = (0, true, false);
        for _ in 0..120 {
            assert!(matches!(
                acquired(
                    Status::Timeout,
                    &mut retries,
                    &mut configured,
                    &mut recreate
                ),
                Ok(Acquisition::Deferred(FrameOutcome::Retry))
            ));
        }
        let error = acquired(Status::Lost, &mut retries, &mut configured, &mut recreate)
            .err()
            .unwrap();
        assert!(error.contains("Lost"));
        assert!(recreate);
        retries = 0;
        assert!(acquired(
            Status::Outdated,
            &mut retries,
            &mut configured,
            &mut recreate
        )
        .is_ok());
        assert!(!configured);
    }
}
