//! Owned finite stdin/stdout fixture; blocking I/O is strictly outside ticks.
use crate::{
    framed::{FramedLocalClient, SubmitState},
    Command, Host,
};
use flare_core::{AccountId, CharacterId, ConnectionId, Vec3};
use flare_protocol::{
    decode_client, decode_snapshot,
    negotiation::{
        decode_offer, encode_offer, CAP_LEASE_POSE, CAP_LEASE_VIEW, CAP_OWNED_INPUT, OFFER_BYTES,
    },
    pipe_fixture::{self as contract, Report},
    record::{encode_record, read_fixture_record, RecordKind},
};
use std::io::{Read, Write};

fn core_pipe_offer(bytes: &[u8]) -> Result<[u8; OFFER_BYTES], String> {
    let mut offer = decode_offer(bytes).map_err(|e| format!("fixture negotiation: {e:?}"))?;
    // The finite lockstep pipe contract has only player input/control frames.
    // Do not announce optional ingress that this particular fixture lacks.
    if offer.required & (CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE) != 0 {
        return Err(
            "fixture negotiation: ownership extension unsupported by core pipe contract".into(),
        );
    }
    offer.optional &= !(CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE);
    encode_offer(offer).map_err(|e| format!("fixture negotiation: {e:?}"))
}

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
    run_segments(reader, writer, ticks, None)
}

pub fn run_reconnect(
    reader: &mut impl Read,
    writer: &mut impl Write,
    first: u64,
    second: u64,
) -> Result<Report, String> {
    run_segments(reader, writer, first, Some(second))
}

fn run_segments(
    reader: &mut impl Read,
    writer: &mut impl Write,
    ticks: u64,
    second: Option<u64>,
) -> Result<Report, String> {
    if !contract::valid_tick_limit(ticks)
        || second.is_some_and(|n| !contract::valid_reconnect_limits(ticks, n))
    {
        return Err("invalid pipe fixture tick limit".into());
    }
    let mut report = Report::default();
    let offer = read_fixture_record(reader, RecordKind::Negotiation)
        .map_err(|e| format!("fixture offer record: {e:?}"))?;
    report.bytes_in += offer.len();
    let offer = core_pipe_offer(&offer[4..])?;
    let mut host = Host::default()
        .with_reconnect_grace(if second.is_some() {
            contract::RECONNECT_GRACE
        } else {
            0
        })
        .map_err(|e| format!("fixture grace: {e:?}"))?;
    let result = (|| {
        // Identity and world come exclusively from the trusted fixture owner,
        // not from the offer or any peer command.
        let (mut endpoint, accepted) = host
            .admit_framed_fixture(
                &offer,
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
        let session = endpoint.session();
        let segment = |host: &mut Host,
                       endpoint: &mut FramedLocalClient,
                       reader: &mut _,
                       writer: &mut _,
                       report: &mut Report,
                       count,
                       prior,
                       gap|
         -> Result<(), String> {
            for index in 1..=count {
                let seq = prior + index;
                let tick = seq + gap;
                if index > 1 {
                    let control = if contract::resync(index) {
                        Command::Resync
                    } else {
                        Command::Acknowledge(tick - 1)
                    };
                    read_command(reader, endpoint, control, report)?;
                    report.controls += 1;
                }
                read_command(
                    reader,
                    endpoint,
                    Command::Input(contract::input(seq)),
                    report,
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
                let baseline = if index == 1 || contract::resync(index) {
                    None
                } else {
                    Some(tick - 1)
                };
                if snapshot.tick != tick
                    || snapshot.last_input != seq
                    || snapshot.baseline != baseline
                {
                    return Err("unexpected fixture baseline or input acknowledgement".into());
                }
                report.full += u64::from(baseline.is_none());
                report.delta += u64::from(baseline.is_some());
                send(writer, &record, report)?;
                report.ticks += 1;
            }
            if endpoint
                .finish_input()
                .map_err(|e| format!("fixture close: {e:?}"))?
            {
                return Err("unexpected pending fixture command".into());
            }
            Ok(())
        };
        segment(
            &mut host,
            &mut endpoint,
            reader,
            writer,
            &mut report,
            ticks,
            0,
            0,
        )?;
        if let Some(second) = second {
            host.disconnect_fixture(session)
                .map_err(|e| format!("fixture disconnect: {e:?}"))?;
            let position = host.world().entities()[&contract::OWN].position;
            for _ in 0..contract::RECONNECT_GAP {
                let step = host
                    .tick_once()
                    .map_err(|e| format!("fixture suspended tick: {e:?}"))?;
                if step.sent != 0 || step.movement_applied != 0 || step.expired != 0 {
                    return Err("unexpected suspended fixture activity".into());
                }
            }
            if host.world().entities()[&contract::OWN].position != position {
                return Err("suspended fixture position changed".into());
            }
            let offer = read_fixture_record(reader, RecordKind::Negotiation)
                .map_err(|e| format!("fixture resume offer: {e:?}"))?;
            report.bytes_in += offer.len();
            let offer = core_pipe_offer(&offer[4..])?;
            let (mut resumed, accepted) = host
                .resume_framed_fixture(
                    &offer,
                    session,
                    AccountId(1),
                    CharacterId(1),
                    ConnectionId(2),
                )
                .map_err(|e| format!("fixture resume: {e:?}"))?;
            if resumed.session() != session
                || host
                    .world()
                    .session(session)
                    .map(|s| (s.entity, s.connection))
                    != Some((contract::OWN, ConnectionId(2)))
            {
                return Err("fixture resumed identity mismatch".into());
            }
            let answer =
                encode_record(RecordKind::Negotiation, &accepted).map_err(|e| format!("{e:?}"))?;
            send(writer, &answer, &mut report)?;
            segment(
                &mut host,
                &mut resumed,
                reader,
                writer,
                &mut report,
                second,
                ticks,
                contract::RECONNECT_GAP,
            )?;
        }
        Ok(report)
    })();
    host.shutdown();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_protocol::{
        encode_client,
        negotiation::{decode_accept, Offer, CORE_CAPABILITIES},
    };
    use std::io::Cursor;

    #[test]
    fn finite_core_pipe_declines_optional_ownership_and_rejects_required_ownership() {
        let offer = Offer {
            optional: CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE,
            ..Offer::default()
        };
        let mut input =
            encode_record(RecordKind::Negotiation, &encode_offer(offer).unwrap()).unwrap();
        input.extend(
            encode_record(
                RecordKind::Client,
                &encode_client(Command::Input(contract::input(1))).unwrap(),
            )
            .unwrap(),
        );
        let mut output = Vec::new();
        let report = run(&mut Cursor::new(input), &mut output, 1).unwrap();
        assert_eq!(report.ticks, 1);
        let mut reader = Cursor::new(output);
        let answer = read_fixture_record(&mut reader, RecordKind::Negotiation).unwrap();
        assert_eq!(
            decode_accept(offer, &answer[4..]).unwrap().capabilities,
            CORE_CAPABILITIES
        );
        let snapshot = read_fixture_record(&mut reader, RecordKind::Server).unwrap();
        assert_eq!(decode_snapshot(&snapshot[4..]).unwrap().last_input, 1);

        let required = Offer {
            required: CORE_CAPABILITIES | CAP_OWNED_INPUT | CAP_LEASE_VIEW | CAP_LEASE_POSE,
            ..Offer::default()
        };
        let bytes =
            encode_record(RecordKind::Negotiation, &encode_offer(required).unwrap()).unwrap();
        let mut output = Vec::new();
        assert!(run(&mut Cursor::new(bytes), &mut output, 1).is_err());
        assert!(output.is_empty());
    }
}
