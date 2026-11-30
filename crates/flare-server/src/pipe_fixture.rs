//! Owned finite stdin/stdout fixture; blocking I/O is strictly outside ticks.
use crate::{
    framed::{FramedLocalClient, SubmitState},
    Command, Host,
};
use flare_core::{AccountId, CharacterId, ConnectionId, Vec3};
use flare_protocol::{
    decode_client, decode_snapshot,
    pipe_fixture::{self as contract, Report},
    record::{encode_record, read_fixture_record, RecordKind},
};
use std::io::{Read, Write};

fn read_command(
    reader: &mut impl Read,
    endpoint: &mut FramedLocalClient,
    expected: Command,
    report: &mut Report,
) -> Result<(), String> {
    let record = read_fixture_record(reader, RecordKind::Client)
        .map_err(|e| format!("client fixture record: {e:?}"))?;
    let command =
        decode_client(&record[4..]).map_err(|e| format!("client fixture frame: {e:?}"))?;
    if command != expected {
        return Err("unexpected fixture command or sequence".into());
    }
    let progress = endpoint
        .push_client_bytes(&record)
        .map_err(|e| format!("local framed admission: {e:?}"))?;
    if progress.consumed != record.len() || progress.state != SubmitState::Submitted {
        return Err("fixture mailbox did not accept one exact record".into());
    }
    report.bytes_in += record.len();
    Ok(())
}

fn send(writer: &mut impl Write, bytes: &[u8], report: &mut Report) -> Result<(), String> {
    writer
        .write_all(bytes)
        .and_then(|()| writer.flush())
        .map_err(|e| format!("fixture output: {:?}", e.kind()))?;
    report.bytes_out += bytes.len();
    Ok(())
}

pub fn run(reader: &mut impl Read, writer: &mut impl Write, ticks: u64) -> Result<Report, String> {
    if !contract::valid_tick_limit(ticks) {
        return Err("invalid pipe fixture tick limit".into());
    }
    let mut report = Report::default();
    let offer = read_fixture_record(reader, RecordKind::Negotiation)
        .map_err(|e| format!("fixture offer record: {e:?}"))?;
    report.bytes_in += offer.len();
    let mut host = Host::default();
    let result = (|| {
        // Identity and world come exclusively from the trusted fixture owner,
        // not from the offer or any peer command.
        let (mut endpoint, accepted) = host
            .admit_framed_fixture(
                &offer[4..],
                AccountId(1),
                ConnectionId(1),
                CharacterId(1),
                0,
                Vec3::default(),
            )
            .map_err(|e| format!("fixture negotiation: {e:?}"))?;
        if host.world().session(endpoint.session()).map(|s| s.entity) != Some(contract::OWN)
            || host
                .spawn_fixture_object(0, contract::REMOTE_POSITION)
                .map_err(|e| format!("{e:?}"))?
                != contract::REMOTE
        {
            return Err("unexpected fixture entity allocation".into());
        }
        host.spawn_fixture_object(1, contract::REMOTE_POSITION)
            .map_err(|e| format!("{e:?}"))?;
        let answer =
            encode_record(RecordKind::Negotiation, &accepted).map_err(|e| format!("{e:?}"))?;
        send(writer, &answer, &mut report)?;
        for tick in 1..=ticks {
            if tick > 1 {
                let control = if contract::resync(tick) {
                    Command::Resync
                } else {
                    Command::Acknowledge(tick - 1)
                };
                read_command(reader, &mut endpoint, control, &mut report)?;
                report.controls += 1;
            }
            read_command(
                reader,
                &mut endpoint,
                Command::Input(contract::input(tick)),
                &mut report,
            )?;
            report.inputs += 1;
            // The sole world writer never performs pipe I/O inside tick_once.
            let step = host
                .tick_once()
                .map_err(|e| format!("fixture tick: {e:?}"))?;
            if step.tick != tick
                || step.rejected != 0
                || step.sent != 1
                || step.movement_applied != 1
                || step.backpressure != 0
            {
                return Err("unexpected authoritative fixture tick outcome".into());
            }
            let record = endpoint
                .try_receive_record()
                .map_err(|e| format!("fixture snapshot: {e:?}"))?;
            let snapshot = decode_snapshot(&record[4..]).map_err(|e| format!("{e:?}"))?;
            let baseline = if tick == 1 || contract::resync(tick) {
                None
            } else {
                Some(tick - 1)
            };
            if snapshot.tick != tick || snapshot.last_input != tick || snapshot.baseline != baseline
            {
                return Err("unexpected fixture baseline or input acknowledgement".into());
            }
            report.full += u64::from(baseline.is_none());
            report.delta += u64::from(baseline.is_some());
            send(writer, &record, &mut report)?;
            report.ticks += 1;
        }
        if endpoint
            .finish_input()
            .map_err(|e| format!("fixture close: {e:?}"))?
        {
            return Err("unexpected pending fixture command".into());
        }
        Ok(report)
    })();
    host.shutdown();
    result
}
