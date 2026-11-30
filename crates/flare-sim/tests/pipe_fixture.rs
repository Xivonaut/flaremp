use flare_protocol::{
    encode_client,
    negotiation::{encode_offer, Offer},
    pipe_fixture as contract,
    record::{encode_record, RecordKind},
    ClientMessage,
};
use std::io::Cursor;

fn transcript(ticks: u64) -> Vec<u8> {
    let mut bytes = encode_record(
        RecordKind::Negotiation,
        &encode_offer(Offer::default()).unwrap(),
    )
    .unwrap();
    let mut append = |message| {
        bytes.extend(encode_record(RecordKind::Client, &encode_client(message).unwrap()).unwrap())
    };
    for tick in 1..=ticks {
        if tick > 1 {
            append(if contract::resync(tick) {
                ClientMessage::Resync
            } else {
                ClientMessage::Acknowledge(tick - 1)
            });
        }
        append(ClientMessage::Input(contract::input(tick)));
    }
    bytes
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
