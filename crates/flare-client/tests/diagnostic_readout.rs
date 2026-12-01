use flare_client::diagnostic_readout::{FixtureJson, FixtureReadout};
use flare_client::diagnostics::Diagnostics;
use flare_core::EntityId;
use flare_protocol::{
    decode_snapshot,
    record::{RecordDecoder, RecordKind},
};
use flare_sync::ApplyStatus;
use std::{process::Command, time::Duration};

#[test]
fn empty_report_marks_absence_in_both_formats() {
    let report = Diagnostics::default().report(Duration::ZERO).unwrap();
    let text = FixtureReadout(&report).to_string();
    assert!(text.contains("Synthetic fixture only | no engine, renderer or network"));
    assert!(text.contains("Virtual frame interval: not observed"));
    assert!(text.contains("Local age since acceptance (not RTT): not observed"));
    assert!(text.contains("PRESENTATION: not observed"));
    let json = FixtureJson(&report).to_string();
    assert!(json.starts_with("{\"schema_version\":1,\"scope\":\"local_synthetic_client_fixture\""));
    assert!(json.contains("\"frame_interval_us\":null,\"frame_work_us\":null"));
    assert!(json.contains("\"snapshot_age_local_us\":null,\"last_accepted_tick\":null"));
    assert!(json.contains("\"presentation\":null"));
    assert!(!json.contains('\n'));
}

#[test]
fn report_distinguishes_observed_zero_and_defensive_json_nonfinite_values() {
    let mut d = Diagnostics::default();
    d.snapshot(Duration::ZERO, 1, 42, ApplyStatus::Applied)
        .unwrap();
    let mut report = d.report(Duration::ZERO).unwrap();
    let json = FixtureJson(&report).to_string();
    assert!(json.contains("\"snapshot_age_local_us\":0,\"last_accepted_tick\":1"));
    assert!(json.contains("\"encoded_application_bytes_estimate\":42"));
    report.corrections.max_distance = f32::NAN;
    report.corrections.max_visual_jump = f32::INFINITY;
    let json = FixtureJson(&report).to_string();
    assert!(json.contains("\"max_distance\":null,\"max_visual_jump\":null"));
    assert!(!json.contains("NaN"));
}

fn invoke(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_flare-client-fixture"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn actual_fixture_outputs_readable_report_and_single_json_document() {
    let human = invoke(&[]);
    assert!(human.status.success());
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.contains("FLAREMP // LOCAL CLIENT DIAGNOSTICS"));
    assert!(text.contains("Applied 4 | stale 0 | missing baseline 0 | invalid 0"));
    assert!(text.contains("Virtual frame interval: 3 samples"));
    assert!(text.contains("LOCAL ENTITY INSPECTOR (accepted synthetic view, tick 4)"));
    let machine = invoke(&["--diagnostics-json"]);
    assert!(machine.status.success());
    let text = String::from_utf8(machine.stdout).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(text.starts_with("{\"schema_version\":1"));
    assert!(text.contains("\"applied\":4"));
    assert!(text.contains("\"blended\":1"));
    assert!(text.contains("\"visible\":1"));
    assert!(!text.contains("LOCAL ENTITY INSPECTOR"));
    assert!(text.trim_end().ends_with('}'));
}

#[test]
fn help_and_invalid_options_do_not_run_the_fixture() {
    let help = invoke(&["--help"]);
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(text.contains("--diagnostics-json"));
    assert!(text.contains("--asset-view"));
    assert!(text.contains("--asset-view-stream"));
    assert!(!text.contains("predicted_x"));
    for args in [&["--unknown"][..], &["--diagnostics-json", "--help"][..]] {
        let invalid = invoke(args);
        assert_eq!(invalid.status.code(), Some(2));
        assert!(invalid.stdout.is_empty());
        assert!(String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("Usage:"));
    }
}

#[test]
fn asset_view_mode_emits_only_one_complete_binary_record() {
    let result = invoke(&["--asset-view"]);
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout.len(), 87);
    let full = decode_snapshot(&result.stdout).unwrap();
    assert_eq!(full.tick, 4);
    assert_eq!(full.baseline, None);
    assert_eq!(full.last_input, 0);
    assert!(full.removes.is_empty());
    assert_eq!(full.upserts.len(), 2);
    assert_eq!(full.upserts[0].id, EntityId(2));
    assert_eq!(full.upserts[1].id, EntityId(4));
    assert!(full.upserts[0].position.x > 0.0);
    assert!(full.upserts[1].position.x > 10.0);
}

#[test]
fn asset_view_stream_mode_emits_four_canonical_records_after_fixture_work() {
    let result = invoke(&["--asset-view-stream"]);
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout.len(), 4 * 91);
    let mut decoder = RecordDecoder::new(RecordKind::Server);
    let mut offset = 0;
    for tick in 1..=4 {
        let progress = decoder.push(&result.stdout[offset..]).unwrap();
        assert_eq!(progress.consumed, 91);
        offset += progress.consumed;
        let payload = progress.payload.unwrap();
        let snapshot = decode_snapshot(&payload).unwrap();
        assert_eq!(snapshot.tick, tick);
        assert_eq!(snapshot.baseline, None);
        assert_eq!(snapshot.last_input, 0);
        assert!(snapshot.removes.is_empty());
        assert_eq!(snapshot.upserts.len(), 2);
        assert_eq!(snapshot.upserts[0].id, EntityId(2));
        assert_eq!(snapshot.upserts[1].id, EntityId(4));
    }
    assert_eq!(offset, result.stdout.len());
    decoder.finish().unwrap();
    let single = invoke(&["--asset-view"]);
    assert!(single.status.success());
    assert_eq!(&result.stdout[3 * 91 + 4..], single.stdout.as_slice());
}
