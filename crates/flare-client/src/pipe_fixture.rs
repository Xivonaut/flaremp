//! Independent client of a finite original local process fixture.
//! No world owner, network listener, credential or actual game integration.
use crate::ResumedPresentation;
use flare_core::{advance_position, EntityKind, Vec3};
use flare_protocol::{
    decode_snapshot, encode_client,
    negotiation::{decode_accept, encode_offer, Offer},
    pipe_fixture::{self as contract, Report},
    record::{encode_record, read_fixture_record, RecordKind},
    ClientMessage,
};
use std::io::{Read, Write};

fn send(
    writer: &mut impl Write,
    kind: RecordKind,
    payload: &[u8],
    report: &mut Report,
) -> Result<(), String> {
    let record = encode_record(kind, payload).map_err(|e| format!("{e:?}"))?;
    writer
        .write_all(&record)
        .and_then(|()| writer.flush())
        .map_err(|e| format!("fixture output: {:?}", e.kind()))?;
    report.bytes_out += record.len();
    Ok(())
}

fn command(
    writer: &mut impl Write,
    message: ClientMessage,
    report: &mut Report,
) -> Result<(), String> {
    let payload = encode_client(message).map_err(|e| format!("{e:?}"))?;
    send(writer, RecordKind::Client, &payload, report)
}

pub fn run(reader: &mut impl Read, writer: &mut impl Write, ticks: u64) -> Result<Report, String> {
    run_segment(reader, writer, ticks, 0, Finish::Eof)
}

pub fn run_first(
    reader: &mut impl Read,
    writer: &mut impl Write,
    ticks: u64,
) -> Result<Report, String> {
    run_segment(reader, writer, ticks, 0, Finish::Return)
}

/// Explicit owned-fixture fault barrier. The active presentation remains in
/// this call until the supervising process terminates the client. Returning
/// from the barrier is always a failure, even when the input closes cleanly.
pub fn run_crash_first(
    reader: &mut impl Read,
    writer: &mut impl Write,
    diagnostics: &mut impl Write,
    ticks: u64,
) -> Result<Report, String> {
    run_segment(reader, writer, ticks, 0, Finish::AwaitStop(diagnostics))
}

/// Inject a cut after the last input has been sent but before its resulting
/// view has been read. Only the owned supervisor may withhold that view.
pub fn run_input_cut_first(
    reader: &mut impl Read,
    writer: &mut impl Write,
    diagnostics: &mut impl Write,
    ticks: u64,
) -> Result<Report, String> {
    run_segment(
        reader,
        writer,
        ticks,
        0,
        Finish::AwaitInputStop(diagnostics),
    )
}

pub fn run_resumed(
    reader: &mut impl Read,
    writer: &mut impl Write,
    prior: u64,
    ticks: u64,
) -> Result<Report, String> {
    if !contract::valid_reconnect_limits(prior, ticks) {
        return Err("invalid pipe fixture reconnect limits".into());
    }
    run_segment(reader, writer, ticks, prior, Finish::Eof)
}

enum Finish<'a> {
    Eof,
    Return,
    AwaitStop(&'a mut dyn Write),
    AwaitInputStop(&'a mut dyn Write),
}

fn run_segment(
    reader: &mut impl Read,
    writer: &mut impl Write,
    ticks: u64,
    prior: u64,
    mut finish: Finish<'_>,
) -> Result<Report, String> {
    if !contract::valid_tick_limit(ticks)
        || (!matches!(finish, Finish::Eof) && ticks == contract::MAX_PIPE_FIXTURE_TICKS)
    {
        return Err("invalid pipe fixture tick limit".into());
    }
    let mut report = Report::default();
    let offer = Offer::default();
    send(
        writer,
        RecordKind::Negotiation,
        &encode_offer(offer).map_err(|e| format!("{e:?}"))?,
        &mut report,
    )?;
    let accept = read_fixture_record(reader, RecordKind::Negotiation)
        .map_err(|e| format!("fixture accept record: {e:?}"))?;
    decode_accept(offer, &accept[4..]).map_err(|e| format!("fixture accept: {e:?}"))?;
    report.bytes_in += accept.len();
    let mut presentation: Option<ResumedPresentation> = None;
    let mut expected_position = Vec3::default();
    // Original deterministic motion oracle, not a persisted client view.
    for seq in 1..=prior {
        expected_position = advance_position(expected_position, contract::input(seq))
            .map_err(|e| format!("{e:?}"))?;
    }
    let gap = if prior == 0 {
        0
    } else {
        contract::RECONNECT_GAP
    };
    for index in 1..=ticks {
        let seq = prior + index;
        let tick = seq + gap;
        if index > 1 {
            let control = if contract::resync(index) {
                ClientMessage::Resync
            } else {
                ClientMessage::Acknowledge(tick - 1)
            };
            command(writer, control, &mut report)?;
            report.controls += 1;
        }
        let input = contract::input(seq);
        expected_position =
            advance_position(expected_position, input).map_err(|e| format!("{e:?}"))?;
        if let Some(p) = &mut presentation {
            p.predictor
                .predict(input)
                .map_err(|e| format!("fixture prediction: {e:?}"))?;
        }
        command(writer, ClientMessage::Input(input), &mut report)?;
        report.inputs += 1;
        if index == ticks {
            if let Finish::AwaitInputStop(diagnostics) = &mut finish {
                // The last sent input is not reconciled: if a presentation
                // exists, exactly one prediction remains pending.
                if let Some(p) = &presentation {
                    if p.predictor.pending_count() != 1
                        || p.predictor.acknowledged_sequence() != seq - 1
                        || p.predictor.position() != expected_position
                    {
                        return Err("unexpected input-cut prediction state".into());
                    }
                } else if index != 1 {
                    return Err("input-cut presentation missing".into());
                }
                writeln!(diagnostics, "pipe_fixture_input_cut_ready {report}")
                    .and_then(|()| diagnostics.flush())
                    .map_err(|e| format!("fixture input-cut output: {:?}", e.kind()))?;
                let _ = reader.read(&mut [0; 1]);
                return Err(
                    "input-cut fixture barrier released without supervisor termination".into(),
                );
            }
        }
        let record = read_fixture_record(reader, RecordKind::Server)
            .map_err(|e| format!("fixture snapshot record: {e:?}"))?;
        let snapshot =
            decode_snapshot(&record[4..]).map_err(|e| format!("fixture snapshot: {e:?}"))?;
        let baseline = if index == 1 || contract::resync(index) {
            None
        } else {
            Some(tick - 1)
        };
        if snapshot.tick != tick || snapshot.last_input != seq || snapshot.baseline != baseline {
            return Err("unexpected fixture snapshot tick, baseline or acknowledgement".into());
        }
        if let Some(p) = &mut presentation {
            if !p.view.apply(&snapshot) {
                return Err("fixture view rejected snapshot".into());
            }
            let own = *p
                .view
                .entity(contract::OWN)
                .ok_or("fixture own entity missing")?;
            let correction = p
                .predictor
                .reconcile(own, snapshot.tick, snapshot.last_input)
                .map_err(|e| format!("fixture reconciliation: {e:?}"))?;
            if correction.dimension_changed
                || correction.distance != 0.0
                || correction.replayed != 0
            {
                return Err("unexpected fixture prediction correction".into());
            }
            p.scene
                .sync(&p.view)
                .map_err(|e| format!("fixture interpolation: {e:?}"))?;
        } else {
            presentation = Some(
                ResumedPresentation::from_full_snapshot(contract::OWN, &snapshot)
                    .map_err(|e| format!("fixture first view: {e:?}"))?,
            );
        }
        let p = presentation.as_ref().expect("accepted initial view");
        let own = p
            .view
            .entity(contract::OWN)
            .ok_or("fixture own entity missing")?;
        let remote = p
            .view
            .entity(contract::REMOTE)
            .ok_or("fixture remote entity missing")?;
        if p.view.entities_sorted().map(|e| e.len()) != Some(2)
            || own.dimension != 0
            || own.kind != EntityKind::Player
            || own.position != expected_position
            || remote.dimension != 0
            || remote.kind != EntityKind::Object
            || remote.position != contract::REMOTE_POSITION
            || p.predictor.position() != own.position
            || p.predictor.pending_count() != 0
            || p.predictor.acknowledged_sequence() != seq
            || p.scene.track_count() != 1
            || p.scene
                .track(contract::REMOTE)
                .ok_or("fixture remote track missing")?
                .sample_at(tick, 0.0)
                .map_err(|e| format!("{e:?}"))?
                != remote.position
        {
            return Err("fixture authoritative view or presentation mismatch".into());
        }
        report.bytes_in += record.len();
        report.full += u64::from(baseline.is_none());
        report.delta += u64::from(baseline.is_some());
        report.ticks += 1;
    }
    // Only the final client waits for server EOF. The intermediate client
    // exits after its exact final view; the trusted supervisor changes pipes.
    let mut extra = [0; 1];
    match finish {
        Finish::Eof
            if reader
                .read(&mut extra)
                .map_err(|e| format!("fixture EOF: {:?}", e.kind()))?
                != 0 =>
        {
            return Err("unexpected bytes after final fixture snapshot".into());
        }
        Finish::AwaitStop(diagnostics) => {
            // The last view has been applied but never application-ACKed;
            // unlike the graceful mode this child does not return its report.
            writeln!(diagnostics, "pipe_fixture_crash_ready {report}")
                .and_then(|()| diagnostics.flush())
                .map_err(|e| format!("fixture crash barrier output: {:?}", e.kind()))?;
            let _ = reader.read(&mut extra);
            return Err("crash fixture barrier released without supervisor termination".into());
        }
        Finish::AwaitInputStop(_) => return Err("input-cut fixture barrier not reached".into()),
        _ => {}
    }
    Ok(report)
}
