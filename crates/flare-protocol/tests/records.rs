use flare_core::Input;
use flare_protocol::{
    decode_client, encode_client,
    negotiation::{
        decode_accept, decode_offer, encode_accept, encode_offer, negotiate, Accepted,
        NegotiationError, Offer, CAP_RESYNC, CORE_CAPABILITIES,
    },
    record::{encode_record, RecordDecoder, RecordError, RecordKind},
    ClientMessage, MAX_FRAME_BYTES,
};

#[test]
fn negotiation_selects_only_implemented_version_and_capabilities() {
    let offer = Offer {
        minimum_version: 1,
        maximum_version: u16::MAX,
        optional: 1 << 31,
        ..Offer::default()
    };
    let bytes = encode_offer(offer).unwrap();
    assert_eq!(decode_offer(&bytes), Ok(offer));
    let framed_offer = encode_record(RecordKind::Negotiation, &bytes).unwrap();
    let mut stream = RecordDecoder::new(RecordKind::Negotiation);
    assert_eq!(stream.push(&framed_offer[..3]).unwrap().payload, None);
    let decoded = stream.push(&framed_offer[3..]).unwrap().payload.unwrap();
    assert_eq!(decode_offer(&decoded), Ok(offer));
    let accepted = negotiate(offer).unwrap();
    assert_eq!(
        accepted,
        Accepted {
            version: 1,
            capabilities: CORE_CAPABILITIES
        }
    );
    let bytes = encode_accept(accepted).unwrap();
    assert_eq!(decode_accept(offer, &bytes), Ok(accepted));
    let framed_accept = encode_record(RecordKind::Negotiation, &bytes).unwrap();
    let decoded = stream.push(&framed_accept).unwrap().payload.unwrap();
    assert_eq!(decode_accept(offer, &decoded), Ok(accepted));
    let flexible = Offer {
        required: 0,
        optional: CORE_CAPABILITIES,
        ..Offer::default()
    };
    assert_eq!(negotiate(flexible), Ok(accepted));
}

#[test]
fn incompatible_offers_and_noncanonical_negotiation_fail_closed() {
    for (offer, error) in [
        (
            Offer {
                minimum_version: 2,
                maximum_version: 2,
                ..Offer::default()
            },
            NegotiationError::NoCommonVersion,
        ),
        (
            Offer {
                required: CORE_CAPABILITIES | (1 << 31),
                ..Offer::default()
            },
            NegotiationError::UnsupportedRequiredCapability,
        ),
        (
            Offer {
                required: CORE_CAPABILITIES & !CAP_RESYNC,
                ..Offer::default()
            },
            NegotiationError::MissingCoreCapability,
        ),
        (
            Offer {
                minimum_version: 0,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
        (
            Offer {
                minimum_version: 2,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
        (
            Offer {
                optional: CAP_RESYNC,
                ..Offer::default()
            },
            NegotiationError::InvalidOffer,
        ),
    ] {
        assert_eq!(negotiate(offer), Err(error));
    }
    let offer = Offer::default();
    let original = encode_offer(offer).unwrap();
    for length in 0..original.len() {
        assert_eq!(
            decode_offer(&original[..length]),
            Err(NegotiationError::Length)
        );
    }
    for index in [0, 4, 5, 6, 7] {
        let mut invalid = original;
        invalid[index] ^= 1;
        assert_eq!(decode_offer(&invalid), Err(NegotiationError::Header));
    }
    let mut accept = encode_accept(negotiate(offer).unwrap()).unwrap();
    accept[8] = 2;
    assert_eq!(
        decode_accept(offer, &accept),
        Err(NegotiationError::InvalidAccept)
    );
    accept[8] = 1;
    accept[12] ^= CAP_RESYNC as u8;
    assert_eq!(
        decode_accept(offer, &accept),
        Err(NegotiationError::InvalidAccept)
    );
    accept[10] = 1;
    assert_eq!(decode_accept(offer, &accept), Err(NegotiationError::Header));
}

#[test]
fn records_accept_every_split_and_emit_only_one_coalesced_payload() {
    let message = ClientMessage::Input(Input {
        sequence: 1,
        x: 1.0,
        y: 0.0,
    });
    let payload = encode_client(message).unwrap();
    let record = encode_record(RecordKind::Client, &payload).unwrap();
    for split in 0..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::Client);
        let first = decoder.push(&record[..split]).unwrap();
        assert_eq!(first.consumed, split);
        assert_eq!(first.payload, None);
        let second = decoder.push(&record[split..]).unwrap();
        assert_eq!(second.consumed, record.len() - split);
        assert_eq!(decode_client(&second.payload.unwrap()), Ok(message));
        assert_eq!(decoder.finish(), Ok(()));
        assert_eq!(decoder.push(&[]), Err(RecordError::Closed));
    }
    let ack = encode_client(ClientMessage::Acknowledge(9)).unwrap();
    let second = encode_record(RecordKind::Client, &ack).unwrap();
    let mut both = record.clone();
    both.extend(&second);
    let mut decoder = RecordDecoder::new(RecordKind::Client);
    let first = decoder.push(&both).unwrap();
    assert_eq!(first.consumed, record.len());
    assert_eq!(first.payload, Some(payload));
    let second = decoder.push(&both[first.consumed..]).unwrap();
    assert_eq!(second.payload, Some(ack));
    assert_eq!(decoder.finish(), Ok(()));
}

#[test]
fn decoder_rejects_invalid_lengths_before_payload_allocation_and_partial_eof() {
    for (kind, length) in [
        (RecordKind::Client, 0),
        (RecordKind::Client, 23),
        (RecordKind::Client, 25),
        (RecordKind::Server, 36),
        (RecordKind::Server, (MAX_FRAME_BYTES + 1) as u32),
        (RecordKind::Negotiation, 19),
        (RecordKind::Server, u32::MAX),
    ] {
        let mut decoder = RecordDecoder::new(kind);
        assert_eq!(
            decoder.push(&length.to_le_bytes()),
            Err(RecordError::Length)
        );
        assert_eq!(decoder.push(&[]), Err(RecordError::Closed));
        assert_eq!(decoder.finish(), Err(RecordError::Closed));
    }
    let record = encode_record(
        RecordKind::Client,
        &encode_client(ClientMessage::Resync).unwrap(),
    )
    .unwrap();
    for length in 1..record.len() {
        let mut decoder = RecordDecoder::new(RecordKind::Client);
        assert_eq!(decoder.push(&record[..length]).unwrap().payload, None);
        assert_eq!(decoder.finish(), Err(RecordError::Truncated));
        assert_eq!(decoder.push(&record), Err(RecordError::Closed));
    }
    let bytes = vec![0; MAX_FRAME_BYTES];
    let record = encode_record(RecordKind::Server, &bytes).unwrap();
    let mut decoder = RecordDecoder::new(RecordKind::Server);
    let mut emitted = 0;
    for chunk in record.chunks(17) {
        let progress = decoder.push(chunk).unwrap();
        if let Some(payload) = progress.payload {
            assert_eq!(payload, bytes);
            emitted += 1;
        }
        assert_eq!(progress.consumed, chunk.len());
    }
    assert_eq!(emitted, 1);
    assert_eq!(decoder.finish(), Ok(()));
}
