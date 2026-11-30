use flare_protocol::{
    encode_client,
    negotiation::{encode_offer, Offer},
    pipe_fixture as contract,
    record::{encode_record, RecordKind},
    ClientMessage,
};
use std::io::Cursor;

fn transcript(ticks: u64) -> Vec<u8> {
    segment_transcript(ticks, 0)
}

#[test]
fn input_cut_does_not_apply_final_view_or_acknowledge_latest_input() {
    use flare_protocol::record::read_fixture_record;
    for ticks in [1, 16, 17, 31] {
        let expected = transcript(ticks);
        let mut server_output = Vec::new();
        let server =
            flare_server::pipe_fixture::run(&mut Cursor::new(&expected), &mut server_output, ticks)
                .unwrap();
        let mut stream = Cursor::new(&server_output);
        read_fixture_record(&mut stream, RecordKind::Negotiation).unwrap();
        for _ in 1..ticks {
            read_fixture_record(&mut stream, RecordKind::Server).unwrap();
        }
        let prefix = stream.position() as usize;
        let withheld = server_output.len() - prefix;
        let final_full = ticks == 1 || contract::resync(ticks);
        assert_eq!(withheld, if final_full { 91 } else { 66 });
        let mut diagnostic = Vec::new();
        let mut output = Vec::new();
        assert_eq!(
            flare_client::pipe_fixture::run_input_cut_first(
                &mut Cursor::new(&server_output[..prefix]),
                &mut output,
                &mut diagnostic,
                ticks
            )
            .unwrap_err(),
            "input-cut fixture barrier released without supervisor termination"
        );
        assert_eq!(output, expected);
        assert_eq!(diagnostic, format!("pipe_fixture_input_cut_ready ticks={} full={} delta={} inputs={} controls={} bytes_in={} bytes_out={}\n", ticks-1, server.full-u64::from(final_full), server.delta-u64::from(!final_full), ticks, ticks-1, prefix, server.bytes_in).as_bytes());
        diagnostic.clear();
        assert!(flare_client::pipe_fixture::run_input_cut_first(
            &mut Cursor::new(&server_output[..prefix - 1]),
            &mut Vec::new(),
            &mut diagnostic,
            ticks
        )
        .is_err());
        assert!(diagnostic.is_empty());
    }
}

#[test]
fn crash_barrier_keeps_exact_unacknowledged_cut_and_never_returns_success() {
    let ticks = 17;
    let expected = transcript(ticks);
    let mut server_output = Vec::new();
    let server =
        flare_server::pipe_fixture::run(&mut Cursor::new(&expected), &mut server_output, ticks)
            .unwrap();
    let mut normal_output = Vec::new();
    let report = flare_client::pipe_fixture::run_first(
        &mut Cursor::new(&server_output),
        &mut normal_output,
        ticks,
    )
    .unwrap();
    assert_eq!(report.controls, ticks - 1);
    assert_eq!(report.bytes_in, server.bytes_out);
    for release in [None, Some(0)] {
        let mut input = server_output.clone();
        if let Some(byte) = release {
            input.push(byte);
        }
        let mut output = Vec::new();
        let mut diagnostic = Vec::new();
        let result = flare_client::pipe_fixture::run_crash_first(
            &mut Cursor::new(input),
            &mut output,
            &mut diagnostic,
            ticks,
        );
        assert_eq!(
            result.unwrap_err(),
            "crash fixture barrier released without supervisor termination"
        );
        assert_eq!(output, expected);
        assert_eq!(
            diagnostic,
            format!("pipe_fixture_crash_ready {report}\n").as_bytes()
        );
    }
    // A partial final view cannot reach the verified fault barrier.
    server_output.pop();
    let mut diagnostic = Vec::new();
    assert!(flare_client::pipe_fixture::run_crash_first(
        &mut Cursor::new(server_output),
        &mut Vec::new(),
        &mut diagnostic,
        ticks
    )
    .is_err());
    assert!(diagnostic.is_empty());
}

fn segment_transcript(ticks: u64, prior: u64) -> Vec<u8> {
    let mut bytes = encode_record(
        RecordKind::Negotiation,
        &encode_offer(Offer::default()).unwrap(),
    )
    .unwrap();
    let mut append = |message| {
        bytes.extend(encode_record(RecordKind::Client, &encode_client(message).unwrap()).unwrap())
    };
    let gap = if prior == 0 {
        0
    } else {
        contract::RECONNECT_GAP
    };
    for index in 1..=ticks {
        if index > 1 {
            append(if contract::resync(index) {
                ClientMessage::Resync
            } else {
                ClientMessage::Acknowledge(prior + index + gap - 1)
            });
        }
        append(ClientMessage::Input(contract::input(prior + index)));
    }
    bytes
}

#[test]
fn replacement_client_reconstructs_same_world_after_suspended_ticks() {
    use flare_protocol::{decode_snapshot, record::read_fixture_record};
    for (first, second) in [(1, 1), (16, 17), (31, 35)] {
        let original = segment_transcript(first, 0);
        let replacement = segment_transcript(second, first);
        let mut input = original.clone();
        input.extend(&replacement);
        let mut output = Vec::new();
        let server = flare_server::pipe_fixture::run_reconnect(
            &mut Cursor::new(input),
            &mut output,
            first,
            second,
        )
        .unwrap();
        let mut stream = Cursor::new(output);
        let mut client_output = Vec::new();
        let a =
            flare_client::pipe_fixture::run_first(&mut stream, &mut client_output, first).unwrap();
        assert_eq!(client_output, original);
        assert_eq!(stream.position() as usize, a.bytes_in);
        let mut second_stream = stream.clone();
        read_fixture_record(&mut second_stream, RecordKind::Negotiation).unwrap();
        let record = read_fixture_record(&mut second_stream, RecordKind::Server).unwrap();
        let snapshot = decode_snapshot(&record[4..]).unwrap();
        assert_eq!(snapshot.baseline, None);
        assert_eq!(snapshot.tick, first + 1 + contract::RECONNECT_GAP);
        assert_eq!(snapshot.last_input, first + 1);
        client_output.clear();
        let b =
            flare_client::pipe_fixture::run_resumed(&mut stream, &mut client_output, first, second)
                .unwrap();
        assert_eq!(client_output, replacement);
        assert_eq!(server.ticks, a.ticks + b.ticks);
        assert_eq!(server.full, a.full + b.full);
        assert_eq!(server.delta, a.delta + b.delta);
        assert_eq!(server.controls, a.controls + b.controls);
        assert_eq!(server.bytes_in, a.bytes_out + b.bytes_out);
        assert_eq!(server.bytes_out, a.bytes_in + b.bytes_in);
    }
}

#[test]
fn missing_or_incompatible_replacement_offer_does_not_emit_a_new_view() {
    let first = transcript(17);
    let mut expected = Vec::new();
    flare_server::pipe_fixture::run(&mut Cursor::new(&first), &mut expected, 17).unwrap();
    let invalid = Offer {
        minimum_version: 2,
        maximum_version: 2,
        ..Offer::default()
    };
    let mut incompatible = first.clone();
    incompatible
        .extend(encode_record(RecordKind::Negotiation, &encode_offer(invalid).unwrap()).unwrap());
    for input in [first, incompatible] {
        let mut output = Vec::new();
        assert!(flare_server::pipe_fixture::run_reconnect(
            &mut Cursor::new(input),
            &mut output,
            17,
            1
        )
        .is_err());
        assert_eq!(output, expected);
    }
    assert!(flare_server::pipe_fixture::run_reconnect(
        &mut Cursor::new([]),
        &mut Vec::new(),
        3600,
        1
    )
    .is_err());
}

#[test]
fn server_and_independent_client_transcripts_match_exact_records_and_reports() {
    for ticks in [1, 16, 17, 35, 120] {
        let expected = transcript(ticks);
        let mut server_output = Vec::new();
        let server =
            flare_server::pipe_fixture::run(&mut Cursor::new(&expected), &mut server_output, ticks)
                .unwrap();
        let mut client_output = Vec::new();
        let client = flare_client::pipe_fixture::run(
            &mut Cursor::new(&server_output),
            &mut client_output,
            ticks,
        )
        .unwrap();
        assert_eq!(client_output, expected);
        assert_eq!(server.ticks, ticks);
        assert_eq!(server.full, 1 + ticks / 17);
        assert_eq!(server.delta, ticks - server.full);
        assert_eq!(server.inputs, ticks);
        assert_eq!(server.controls, ticks - 1);
        assert_eq!(client.ticks, server.ticks);
        assert_eq!(client.full, server.full);
        assert_eq!(client.delta, server.delta);
        assert_eq!(client.inputs, server.inputs);
        assert_eq!(client.controls, server.controls);
        assert_eq!(client.bytes_in, server.bytes_out);
        assert_eq!(client.bytes_out, server.bytes_in);
        assert_eq!(server.bytes_out, server_output.len());
        assert_eq!(client.bytes_out, expected.len());
    }
}

#[test]
fn finite_fixture_rejects_incomplete_or_wrong_phase_streams() {
    let mut output = Vec::new();
    assert!(flare_server::pipe_fixture::run(&mut Cursor::new([]), &mut output, 0).is_err());
    assert!(output.is_empty());
    let correct = transcript(2);
    let mut complete = Vec::new();
    flare_server::pipe_fixture::run(&mut Cursor::new(&correct), &mut complete, 2).unwrap();
    let mut one_tick = Vec::new();
    flare_server::pipe_fixture::run(&mut Cursor::new(transcript(1)), &mut one_tick, 1).unwrap();
    // EOF before the second input finishes cannot advance another tick.
    assert!(flare_server::pipe_fixture::run(
        &mut Cursor::new(&correct[..correct.len() - 1]),
        &mut output,
        2
    )
    .is_err());
    assert_eq!(output, one_tick);
    let mut wrong = transcript(1);
    wrong.truncate(24); // accepted fixture offer, then the wrong phase
    wrong.extend(
        encode_record(
            RecordKind::Client,
            &encode_client(ClientMessage::Resync).unwrap(),
        )
        .unwrap(),
    );
    output.clear();
    assert!(flare_server::pipe_fixture::run(&mut Cursor::new(wrong), &mut output, 1).is_err());
    assert_eq!(output.len(), 20); // acceptance only, no snapshot
    assert!(flare_client::pipe_fixture::run(
        &mut Cursor::new(&complete[..complete.len() - 1]),
        &mut Vec::new(),
        2
    )
    .is_err());
    complete.push(0);
    assert!(
        flare_client::pipe_fixture::run(&mut Cursor::new(complete), &mut Vec::new(), 2).is_err()
    );
}
