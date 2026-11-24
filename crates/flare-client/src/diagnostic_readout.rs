//! Human and machine-readable output for the original headless client fixture.
//! No renderer, real game integration, transport or telemetry upload.
use crate::diagnostics::{DiagnosticReport, Percentiles};
use std::{fmt, time::Duration};

/// The fixture's frame intervals are virtual; work is caller-measured elapsed local
/// presentation work and encoded bytes are application codec-size estimates.
pub struct FixtureReadout<'a>(pub &'a DiagnosticReport);

fn duration_ms(value: Option<Duration>) -> String {
    value.map_or_else(
        || "not observed".into(),
        |v| format!("{:.3} ms", v.as_secs_f64() * 1000.0),
    )
}

fn percentile_line(
    f: &mut fmt::Formatter<'_>,
    name: &str,
    metric: Option<Percentiles>,
) -> fmt::Result {
    if let Some(p) = metric {
        writeln!(
            f,
            "  {name}: {} samples | P50 {} | P95 {} | P99 {} | max {}",
            p.samples,
            duration_ms(Some(p.p50)),
            duration_ms(Some(p.p95)),
            duration_ms(Some(p.p99)),
            duration_ms(Some(p.max))
        )
    } else {
        writeln!(f, "  {name}: not observed")
    }
}

impl fmt::Display for FixtureReadout<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let report = self.0;
        writeln!(f, "FLAREMP // LOCAL CLIENT DIAGNOSTICS")?;
        writeln!(f, "Synthetic fixture only | no engine, renderer or network")?;
        writeln!(f, "FRAME TIMING (not FPS)")?;
        percentile_line(f, "Virtual frame interval", report.frame_interval)?;
        percentile_line(f, "Elapsed local presentation work", report.frame_work)?;
        writeln!(f, "SNAPSHOTS (application codec-size estimate)")?;
        let s = report.snapshots;
        writeln!(
            f,
            "  Applied {} | stale {} | missing baseline {} | invalid {} | estimated bytes {}",
            s.applied, s.stale, s.missing_baseline, s.invalid, s.encoded_bytes
        )?;
        match report.last_accepted_tick {
            Some(tick) => writeln!(f, "  Last accepted source tick: {tick}")?,
            None => writeln!(f, "  Last accepted source tick: not observed")?,
        }
        writeln!(
            f,
            "  Local age since acceptance (not RTT): {}",
            duration_ms(report.snapshot_age)
        )?;
        let c = report.corrections;
        writeln!(f, "CORRECTIONS (synthetic position units)")?;
        writeln!(f, "  Blended {} | snapped {} | unchanged {} | max distance {:.3} | max display jump {:.3}", c.blended, c.snapped, c.unchanged, c.max_distance, c.max_visual_jump)?;
        if let Some(p) = report.presentation {
            writeln!(f, "PRESENTATION (last recorded frame)")?;
            writeln!(f, "  Pending inputs {} | display residual {:.3} | remote tracks {} | target delay {} ticks", p.pending_inputs, p.residual_distance, p.remote_tracks, p.remote_delay_ticks)?;
            let s = p.stream;
            writeln!(f, "  Placeholders: desired {} | visible {} | retiring {} | pending {} | in-flight {} | ready {} | failed {} | slots {}", s.desired, s.visible, s.retiring, s.pending, s.inflight, s.ready, s.failed, s.slots)?;
        } else {
            writeln!(f, "PRESENTATION: not observed")?;
        }
        writeln!(
            f,
            "  Slot backpressure frames: {}",
            report.slot_backpressure_frames
        )
    }
}

/// A versioned single-line JSON representation, with no payloads or identifiers.
/// Formatting does not modify the diagnostic state or open any output destination.
pub struct FixtureJson<'a>(pub &'a DiagnosticReport);

struct JsonDuration(Option<Duration>);
impl fmt::Display for JsonDuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(value) => write!(f, "{}", value.as_micros()),
            None => f.write_str("null"),
        }
    }
}

struct JsonPercentiles(Option<Percentiles>);
impl fmt::Display for JsonPercentiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(p) => write!(
                f,
                "{{\"samples\":{},\"p50\":{},\"p95\":{},\"p99\":{},\"max\":{}}}",
                p.samples,
                p.p50.as_micros(),
                p.p95.as_micros(),
                p.p99.as_micros(),
                p.max.as_micros()
            ),
            None => f.write_str("null"),
        }
    }
}

struct JsonDistance(f32);
impl fmt::Display for JsonDistance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_finite() && self.0 >= 0.0 {
            write!(f, "{}", self.0)
        } else {
            f.write_str("null")
        }
    }
}

impl fmt::Display for FixtureJson<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let report = self.0;
        write!(f,"{{\"schema_version\":1,\"scope\":\"local_synthetic_client_fixture\",\"frame_interval_source\":\"virtual_caller_timestamps\",\"frame_work_source\":\"elapsed_local_presentation_work\",\"frame_interval_us\":{},\"frame_work_us\":{},\"snapshot_age_local_us\":{},\"last_accepted_tick\":",JsonPercentiles(report.frame_interval),JsonPercentiles(report.frame_work),JsonDuration(report.snapshot_age))?;
        match report.last_accepted_tick {
            Some(tick) => write!(f, "{tick}")?,
            None => f.write_str("null")?,
        }
        let s = report.snapshots;
        write!(f,",\"snapshots\":{{\"applied\":{},\"stale\":{},\"missing_baseline\":{},\"invalid\":{},\"encoded_application_bytes_estimate\":{}}}",s.applied,s.stale,s.missing_baseline,s.invalid,s.encoded_bytes)?;
        let c = report.corrections;
        write!(f,",\"corrections\":{{\"blended\":{},\"snapped\":{},\"unchanged\":{},\"max_distance\":{},\"max_visual_jump\":{}}},\"presentation\":",c.blended,c.snapped,c.unchanged,JsonDistance(c.max_distance),JsonDistance(c.max_visual_jump))?;
        if let Some(p) = report.presentation {
            let s = p.stream;
            write!(f,"{{\"pending_inputs\":{},\"residual_distance\":{},\"remote_tracks\":{},\"target_delay_ticks\":{},\"stream\":{{\"desired\":{},\"visible\":{},\"retiring\":{},\"pending\":{},\"inflight\":{},\"ready\":{},\"failed\":{},\"slots\":{}}}}}",p.pending_inputs,JsonDistance(p.residual_distance),p.remote_tracks,p.remote_delay_ticks,s.desired,s.visible,s.retiring,s.pending,s.inflight,s.ready,s.failed,s.slots)?;
        } else {
            f.write_str("null")?;
        }
        write!(
            f,
            ",\"slot_backpressure_frames\":{}}}",
            report.slot_backpressure_frames
        )
    }
}
