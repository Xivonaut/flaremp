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
    if !contract::valid_tick_limit(ticks) {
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
    for tick in 1..=ticks {
        if tick > 1 {
            let control = if contract::resync(tick) {
                ClientMessage::Resync
            } else {
                ClientMessage::Acknowledge(tick - 1)
            };
            command(writer, control, &mut report)?;
            report.controls += 1;
        }
        let input = contract::input(tick);
        expected_position =
            advance_position(expected_position, input).map_err(|e| format!("{e:?}"))?;
        if let Some(p) = &mut presentation {
            p.predictor
                .predict(input)
                .map_err(|e| format!("fixture prediction: {e:?}"))?;
        }
        command(writer, ClientMessage::Input(input), &mut report)?;
        report.inputs += 1;
        let record = read_fixture_record(reader, RecordKind::Server)
            .map_err(|e| format!("fixture snapshot record: {e:?}"))?;
        let snapshot =
            decode_snapshot(&record[4..]).map_err(|e| format!("fixture snapshot: {e:?}"))?;
        let baseline = if tick == 1 || contract::resync(tick) {
            None
        } else {
            Some(tick - 1)
        };
        if snapshot.tick != tick || snapshot.last_input != tick || snapshot.baseline != baseline {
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
            || p.predictor.acknowledged_sequence() != tick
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
    // The finite server exits after its final snapshot. An extra byte is not
    // accepted as a second stream or a continuation of this fixture.
    let mut extra = [0; 1];
    if reader
        .read(&mut extra)
        .map_err(|e| format!("fixture EOF: {:?}", e.kind()))?
        != 0
    {
        return Err("unexpected bytes after final fixture snapshot".into());
    }
    Ok(report)
}
